//! Per-repository grants: what they open, and that blobs and manifests, stored once for all repositories, do not let them
//! reach past the repository named.

// The storage root is a process-wide setting, so its guard is held for a whole test.
#![allow(clippy::future_not_send, clippy::significant_drop_tightening)]

use crate::support;

use quench_auth::domain::auth::{Permissions, Role, User};
use quench_http::endpoint::Endpoint;
use quench_http::http::{Method, StatusCode};
use quench_http::prelude::wrap;
use std::sync::Arc;
use warehouse_service::docker_token::{DockerClaims, DockerTokenConfig};
use warehouse_service::middleware::auth::WarehouseAuth;
use warehouse_service::routers::docker;
use warehouse_service::routers::docker::token::granted_scope;
use warehouse_service::utils::sha256::sha256_hex;

const SECRET_CONTENT: &[u8] = b"team-b layer";

fn user(actions: &[&str]) -> User {
    let mut permissions = Permissions::new();
    permissions.insert(
        "warehouse".to_string(),
        actions.iter().map(|a| (*a).to_string()).collect(),
    );
    User::new(
        "dana".to_string(),
        "pw".to_string(),
        vec![Role::User],
        permissions,
        None,
    )
    .expect("build user")
}

fn digest_of(content: &[u8]) -> String {
    format!("sha256:{}", sha256_hex(content))
}

struct Registry {
    app: Arc<dyn Endpoint>,
    container: Arc<quench_http::di::Container>,
    config: DockerTokenConfig,
    // Held for the test's length: it points the registry at a directory of its own.
    storage: support::WithDockerStorageRoot,
}

impl Registry {
    async fn new() -> Self {
        let storage = support::WithDockerStorageRoot::new();
        let config = {
            let _guard = support::secret_env_lock()
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            quench_core::env::set("DOCKER_TOKEN_SECRET", "repository-grants-test-secret");
            DockerTokenConfig::init(
                "warehouse".to_string(),
                "https://warehouse.test/token".to_string(),
                true,
            )
        };
        docker::register_routes();
        let container = support::container_builder().build().await.unwrap();
        let (app, container) = support::app(container);
        let app = wrap(app, WarehouseAuth::new(config.clone()));
        Self {
            app,
            container,
            config,
            storage,
        }
    }

    /// The token `/token` would hand `user` for `scopes`.
    fn token(&self, user: &User, scopes: &str) -> String {
        let now = usize::try_from(quench_core::time::Time::now().timestamp()).unwrap();
        let claims = DockerClaims {
            sub: user.username.clone(),
            service: "warehouse".to_string(),
            scope: granted_scope(Some(scopes), Some(user)),
            iat: now,
            exp: now + 300,
        };
        format!("Bearer {}", self.config.encode(&claims).expect("encode"))
    }

    async fn call(
        &self,
        token: &str,
        method: Method,
        path: &str,
        body: &[u8],
    ) -> (StatusCode, String) {
        let request = support::raw_req(
            method,
            path,
            &[("authorization", token)],
            body,
            &self.container,
        );
        let response = self.app.call(request).await;
        let status = response.status();
        let (_, body) = support::parts(response).await;
        (status, String::from_utf8_lossy(body.as_ref()).into_owned())
    }

    /// Uploads a blob into `repository`; the status of the completing request.
    async fn push_blob(&self, token: &str, repository: &str, content: &[u8]) -> StatusCode {
        let start = support::raw_req(
            Method::POST,
            &format!("/v2/{repository}/blobs/uploads/"),
            &[("authorization", token)],
            b"",
            &self.container,
        );
        let response = self.app.call(start).await;
        let status = response.status();
        if status != StatusCode::ACCEPTED {
            return status;
        }
        let (headers, _) = support::parts(response).await;
        let location = headers.get("location").unwrap().to_str().unwrap();
        let path = format!("{location}?digest={}", digest_of(content));
        self.call(token, Method::PUT, &path, content).await.0
    }

    /// An image of one layer, tagged `v1`; the manifest's digest.
    async fn push_image(&self, token: &str, repository: &str, layer: &[u8]) -> String {
        assert_eq!(
            self.push_blob(token, repository, layer).await,
            StatusCode::CREATED
        );
        let manifest = manifest_of(layer);
        let path = format!("/v2/{repository}/manifests/v1");
        let (status, body) = self
            .call(token, Method::PUT, &path, manifest.as_bytes())
            .await;
        assert_eq!(status, StatusCode::CREATED, "{body}");
        digest_of(manifest.as_bytes())
    }
}

fn manifest_of(layer: &[u8]) -> String {
    format!(
        r#"{{"schemaVersion":2,"mediaType":"application/vnd.oci.image.manifest.v1+json","layers":[{{"digest":"{}","size":{}}}]}}"#,
        digest_of(layer),
        layer.len()
    )
}

const BOTH: &str = "repository:team-a/app:pull,push repository:team-b/app:pull,push";

#[quench_test::test]
fn a_repository_grant_opens_that_repository_and_marks_it_limited() {
    let puller = user(&["repository:team-a/app:read"]);
    assert_eq!(
        granted_scope(Some(BOTH), Some(&puller)),
        "repository:team-a/app:pull held-only:team-a/app:pull"
    );
    let pusher = user(&["repository:team-a/app:write"]);
    assert_eq!(
        granted_scope(Some(BOTH), Some(&pusher)),
        "repository:team-a/app:pull,push held-only:team-a/app:pull,push"
    );
}

#[quench_test::test]
fn a_repository_grant_on_top_of_the_blanket_read_limits_only_the_push() {
    let both = user(&["read", "repository:team-a/app:write"]);
    assert_eq!(
        granted_scope(Some(BOTH), Some(&both)),
        "repository:team-a/app:pull,push held-only:team-a/app:push repository:team-b/app:pull"
    );
}

#[quench_test::test]
fn a_repository_grant_never_covers_every_repository() {
    let named_star = user(&["repository:*:write"]);
    assert_eq!(
        granted_scope(Some("repository:*:pull,push"), Some(&named_star)),
        ""
    );
}

#[quench_test::test]
fn the_catalog_of_a_repository_grant_is_its_repositories() {
    let puller = user(&["repository:team-a/app:read", "repository:team-a/app:write"]);
    let listed = "repository:team-a/app:pull held-only:team-a/app:pull";
    assert_eq!(granted_scope(None, Some(&puller)), listed);
    assert_eq!(
        granted_scope(Some("registry:catalog:*"), Some(&puller)),
        listed
    );
}

#[quench_test::test]
async fn a_pusher_to_one_repository_can_push_and_pull_an_image_there() {
    let registry = Registry::new().await;
    let token = registry.token(&user(&["repository:team-a/app:write"]), BOTH);

    let manifest = registry.push_image(&token, "team-a/app", b"mine").await;

    for path in [
        "/v2/team-a/app/manifests/v1".to_string(),
        format!("/v2/team-a/app/manifests/{manifest}"),
        format!("/v2/team-a/app/blobs/{}", digest_of(b"mine")),
        "/v2/team-a/app/tags/list".to_string(),
    ] {
        let (status, body) = registry.call(&token, Method::GET, &path, b"").await;
        assert_eq!(status, StatusCode::OK, "{path}: {body}");
    }
    assert_eq!(
        registry.push_blob(&token, "team-b/app", b"mine").await,
        StatusCode::FORBIDDEN
    );
}

#[quench_test::test]
async fn another_repository_s_content_cannot_be_read_or_taken_through_a_granted_one() {
    let registry = Registry::new().await;
    let writer = registry.token(&user(&["write"]), BOTH);
    let secret_manifest = registry
        .push_image(&writer, "team-b/app", SECRET_CONTENT)
        .await;
    let secret_blob = digest_of(SECRET_CONTENT);

    let token = registry.token(&user(&["repository:team-a/app:write"]), BOTH);
    for (method, path) in [
        (Method::GET, format!("/v2/team-a/app/blobs/{secret_blob}")),
        (Method::HEAD, format!("/v2/team-a/app/blobs/{secret_blob}")),
        (
            Method::GET,
            format!("/v2/team-a/app/manifests/{secret_manifest}"),
        ),
        (
            Method::DELETE,
            format!("/v2/team-a/app/manifests/{secret_manifest}"),
        ),
    ] {
        let (status, _) = registry.call(&token, method.clone(), &path, b"").await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{method} {path}");
    }

    // A mount from a repository they may not pull starts an ordinary upload instead.
    let mount = format!("/v2/team-a/app/blobs/uploads/?mount={secret_blob}&from=team-b/app");
    let (status, _) = registry.call(&token, Method::POST, &mount, b"").await;
    assert_eq!(status, StatusCode::ACCEPTED);

    // Neither naming the content in a manifest nor finishing an upload without it gets hold of it.
    let (status, body) = registry
        .call(
            &token,
            Method::PUT,
            "/v2/team-a/app/manifests/stolen",
            manifest_of(SECRET_CONTENT).as_bytes(),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(body.contains("MANIFEST_BLOB_UNKNOWN"), "{body}");

    let start = support::raw_req(
        Method::POST,
        "/v2/team-a/app/blobs/uploads/",
        &[("authorization", &token)],
        b"",
        &registry.container,
    );
    let (headers, _) = support::parts(registry.app.call(start).await).await;
    let location = headers.get("location").unwrap().to_str().unwrap();
    let (status, _) = registry
        .call(
            &token,
            Method::PUT,
            &format!("{location}?digest={secret_blob}"),
            b"",
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let path = format!("/v2/team-a/app/blobs/{secret_blob}");
    let (status, _) = registry.call(&token, Method::GET, &path, b"").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[quench_test::test]
async fn a_blob_can_be_mounted_from_a_repository_that_may_be_pulled() {
    let registry = Registry::new().await;
    let writer = registry.token(&user(&["write"]), BOTH);
    registry
        .push_image(&writer, "team-b/app", SECRET_CONTENT)
        .await;
    let blob = digest_of(SECRET_CONTENT);

    let token = registry.token(
        &user(&["repository:team-a/app:write", "repository:team-b/app:read"]),
        BOTH,
    );
    let mount = format!("/v2/team-a/app/blobs/uploads/?mount={blob}&from=team-b/app");
    let (status, _) = registry.call(&token, Method::POST, &mount, b"").await;
    assert_eq!(status, StatusCode::CREATED);

    let path = format!("/v2/team-a/app/blobs/{blob}");
    let (status, _) = registry.call(&token, Method::GET, &path, b"").await;
    assert_eq!(status, StatusCode::OK);
}

#[quench_test::test]
async fn what_was_pushed_before_holdings_were_noted_is_found_through_its_tags() {
    let registry = Registry::new().await;
    let writer = registry.token(&user(&["write"]), BOTH);
    let manifest = registry.push_image(&writer, "team-a/app", b"old").await;
    let links = registry.storage.dir.path().join("team-a/app/_links");
    std::fs::remove_dir_all(links).unwrap();

    let token = registry.token(&user(&["repository:team-a/app:read"]), BOTH);
    for path in [
        format!("/v2/team-a/app/manifests/{manifest}"),
        format!("/v2/team-a/app/blobs/{}", digest_of(b"old")),
    ] {
        let (status, _) = registry.call(&token, Method::GET, &path, b"").await;
        assert_eq!(status, StatusCode::OK, "{path}");
    }
}

#[quench_test::test]
async fn deleting_with_a_repository_grant_leaves_the_manifest_for_the_others_that_hold_it() {
    let registry = Registry::new().await;
    let writer = registry.token(&user(&["write"]), BOTH);
    let manifest = registry.push_image(&writer, "team-a/app", b"base").await;
    registry.push_image(&writer, "team-b/app", b"base").await;

    let token = registry.token(&user(&["repository:team-a/app:write"]), BOTH);
    let path = format!("/v2/team-a/app/manifests/{manifest}");
    let (status, _) = registry.call(&token, Method::DELETE, &path, b"").await;
    assert_eq!(status, StatusCode::ACCEPTED);
    let (status, _) = registry.call(&token, Method::GET, &path, b"").await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let other = format!("/v2/team-b/app/manifests/{manifest}");
    let (status, _) = registry.call(&writer, Method::GET, &other, b"").await;
    assert_eq!(status, StatusCode::OK);
}
