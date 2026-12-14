use crate::docker_token::DockerClaims;
use crate::middleware::auth::scope_allows;
use crate::routers::docker::registry::storage::list_repositories;
use crate::routers::docker::token::CATALOG_SCOPE;
use quench_core::async_trait;
use quench_http::prelude::{
    FromRequest, HttpError, Query, Request, Response, get, http::StatusCode,
};
use quench_serde::{Deserialize, Serialize};

#[derive(Debug, Deserialize, Default)]
pub struct CatalogQuery {
    n: Option<usize>,
    last: Option<String>,
}

#[derive(Serialize)]
struct CatalogResponse {
    repositories: Vec<String>,
}

/// The scope of the caller's registry token; `None` when authentication is off.
#[derive(Debug)]
pub struct TokenScope(Option<String>);

#[async_trait]
impl FromRequest for TokenScope {
    async fn from_request(req: &mut Request) -> Result<Self, HttpError> {
        Ok(Self(
            req.extensions()
                .get::<DockerClaims>()
                .map(|claims| claims.scope.clone()),
        ))
    }
}

impl TokenScope {
    fn may_list(&self, repository: &str) -> bool {
        self.0.as_deref().is_none_or(|scope| {
            scope.split_whitespace().any(|entry| entry == CATALOG_SCOPE)
                || scope_allows(scope, repository, "pull")
        })
    }
}

/// The repositories the caller may pull, a page at a time.
#[get("/v2/_catalog")]
pub async fn handle(query: Query<CatalogQuery>, scope: TokenScope) -> Response {
    let query = query.0;

    let n = query.n.unwrap_or(100);
    let last = query.last;

    let mut repos = list_repositories();
    repos.retain(|repo| scope.may_list(repo));

    let start = last
        .as_ref()
        .and_then(|l| repos.iter().position(|r| r == l))
        .map_or(0, |i| i + 1);

    let page: Vec<String> = repos.into_iter().skip(start).take(n).collect();

    let mut response = Response::json(
        StatusCode::OK,
        &CatalogResponse {
            repositories: page.clone(),
        },
    )
    .unwrap_or_else(|_| Response::new(StatusCode::INTERNAL_SERVER_ERROR));

    if page.len() == n
        && let Some(last_item) = page.last()
    {
        let link = format!("</v2/_catalog?n={n}&last={last_item}>; rel=\"next\"");
        response = response.header("link", link);
    }

    response
}

pub fn register_routes() {
    let _ = handle as fn(_, _) -> _;
}
