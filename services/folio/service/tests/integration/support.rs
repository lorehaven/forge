//! Shared setup for the tests that need a real Postgres, and a way to call the API without a network.
//!
//! Skipped unless `FOLIO_TEST_DATABASE_URL` is set. The tests make sets of their own (owners `test-*`) and delete them
//! afterwards.
//!
//! ```bash
//! docker run --rm -d --name folio-test-pg -e POSTGRES_PASSWORD=postgres -p 55435:5432 pgvector/pgvector:pg18
//! cargo run -p foundry -- apply --catalog services/foundry/service/migrations \
//!     --database-url postgres://postgres:postgres@127.0.0.1:55435/postgres --install folio
//! FOLIO_TEST_DATABASE_URL=postgres://postgres:postgres@127.0.0.1:55435/postgres cargo test -p folio
//! ```

use folio_service::upload::max_upload;
use folio_service::{routers, store};
use quench_auth::domain::jwt::{Claims, JwtConfig};
use quench_core::bytes::Bytes;
use quench_db::prelude::Db;
use quench_http::di::{Container, ContainerBuilder};
use quench_http::endpoint::Endpoint;
use quench_http::extract::BodyLimit;
use quench_http::http::{HeaderMap, HeaderValue, Method, StatusCode, Uri};
use quench_http::request::Request;
use quench_serde::{Deserialize, json};
use std::sync::Arc;

/// The database the tests use, if one is set.
pub fn url() -> Option<String> {
    std::env::var("FOLIO_TEST_DATABASE_URL")
        .ok()
        .filter(|u| !u.trim().is_empty())
}

/// Connects the store (once per process) to the test database.
pub async fn connect(url: &str) {
    store::init(Db::connect(url).await.expect("connects")).expect("store");
}

/// Calls the routes in-process.
pub struct Api {
    endpoint: Arc<dyn Endpoint>,
    container: Arc<Container>,
}

impl Api {
    /// With `enforced` the API checks the claims it is given; without, as in development, everyone is `dev` and may do
    /// everything.
    pub async fn new(enforced: bool) -> Self {
        routers::api::register_routes();
        let mut config = JwtConfig::for_tests();
        config.auth_enabled = enforced;
        let container = ContainerBuilder::new()
            .provide(config)
            .provide(BodyLimit(max_upload()))
            .build()
            .await
            .expect("container");
        Self {
            endpoint: quench_starter::http::discover_and_mount("/"),
            container: Arc::new(container),
        }
    }

    /// A request as `who` with `scope` (a space-separated list of grants), or as nobody when `who` is `None`.
    pub async fn call(
        &self,
        method: Method,
        path: &str,
        who: Option<(&str, &str)>,
        body: Option<(&str, Vec<u8>)>,
    ) -> (StatusCode, String) {
        let mut headers = HeaderMap::new();
        let bytes = body.map_or_else(Bytes::new, |(content_type, bytes)| {
            headers.insert("content-type", HeaderValue::from_str(content_type).unwrap());
            Bytes::from(bytes)
        });
        let mut request = Request::new(
            method,
            path.parse::<Uri>().unwrap(),
            headers,
            quench_http::body::InboundBody::from_bytes(bytes),
            self.container.clone(),
        );
        if let Some((name, scope)) = who {
            request.extensions_mut().insert(Claims::for_audiences(
                name.to_string(),
                vec!["folio".to_string()],
                scope.to_string(),
                None,
                3600,
            ));
        }
        let response = self.endpoint.call(request).await.into_inner();
        let status = response.status;
        let body = response.body.collect_limited(usize::MAX).await.unwrap();
        (status, String::from_utf8_lossy(&body).into_owned())
    }

    /// As `who` with every grant.
    pub async fn get(&self, who: &str, path: &str) -> (StatusCode, String) {
        self.call(Method::GET, path, Some((who, "folio:write")), None)
            .await
    }

    pub async fn delete(&self, who: &str, path: &str) -> (StatusCode, String) {
        self.call(Method::DELETE, path, Some((who, "folio:write")), None)
            .await
    }

    /// Sends `value` as JSON.
    pub async fn send<B: quench_serde::Serialize>(
        &self,
        method: Method,
        who: &str,
        path: &str,
        value: &B,
    ) -> (StatusCode, String) {
        self.call(
            method,
            path,
            Some((who, "folio:write")),
            Some(("application/json", json::to_string(value).into_bytes())),
        )
        .await
    }

    pub async fn post<B: quench_serde::Serialize>(
        &self,
        who: &str,
        path: &str,
        value: &B,
    ) -> (StatusCode, String) {
        self.send(Method::POST, who, path, value).await
    }

    pub async fn put<B: quench_serde::Serialize>(
        &self,
        who: &str,
        path: &str,
        value: &B,
    ) -> (StatusCode, String) {
        self.send(Method::PUT, who, path, value).await
    }

    /// A file as an upload to a set.
    pub async fn upload(
        &self,
        who: &str,
        set: &str,
        name: &str,
        content_type: &str,
        data: &[u8],
    ) -> (StatusCode, String) {
        let boundary = "X-FOLIO-TEST";
        let mut body = format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{name}\"\r\nContent-Type: {content_type}\r\n\r\n"
        )
        .into_bytes();
        body.extend_from_slice(data);
        body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
        self.call(
            Method::POST,
            &format!("/api/v1/sets/{set}/sources"),
            Some((who, "folio:write")),
            Some((&format!("multipart/form-data; boundary={boundary}"), body)),
        )
        .await
    }
}

/// The answer's body as `T`.
pub fn read<T: Deserialize>(body: &str) -> T {
    json::from_str(body).unwrap_or_else(|e| panic!("{e}: {body}"))
}
