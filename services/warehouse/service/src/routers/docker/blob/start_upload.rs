use crate::domain::docker_error;
use crate::routers::docker::access::Token;
use crate::routers::docker::{blob_exists, holdings, repository_path, validate_digest};
use quench_core::uuid::Uuid;
use quench_http::prelude::{Path, Query, Response, http::StatusCode, post};
use quench_serde::Deserialize;
use quench_starter::http::domain::error;

#[derive(Debug, Deserialize)]
pub struct MountQuery {
    pub mount: Option<String>,
    pub from: Option<String>,
}

#[post("/v2/{name:.*}/blobs/uploads/")]
pub async fn handle(
    Path(name): Path<String>,
    Query(query): Query<MountQuery>,
    token: Token,
) -> Response {
    if repository_path(&name).is_none() {
        return error::response(
            StatusCode::BAD_REQUEST,
            docker_error::NAME_UNKNOWN,
            "invalid repository name",
        );
    }

    if let (Some(digest), Some(from)) = (&query.mount, &query.from) {
        if !validate_digest(digest) {
            return error::response(
                StatusCode::BAD_REQUEST,
                error::UNSUPPORTED,
                "invalid digest",
            );
        }

        // Refused quietly: the client then uploads the blob, as it would if it were not in the registry.
        let may_mount = !token.held_only(&name, "push")
            || token.may_pull(from) && holdings::holds(from, digest).await;
        if may_mount && blob_exists(digest).await {
            holdings::record(&name, digest).await;
            return Response::new(StatusCode::CREATED)
                .header("location", format!("/v2/{name}/blobs/{digest}"))
                .header("docker-content-digest", digest);
        }
    }

    start_regular_upload(name).await
}

async fn start_regular_upload(name: String) -> Response {
    let uuid = Uuid::new_v4().to_string();

    let Some(repo_path) = repository_path(&name) else {
        return error::response(
            StatusCode::BAD_REQUEST,
            docker_error::NAME_UNKNOWN,
            "invalid repository name",
        );
    };
    let upload_dir = repo_path.join("_uploads");

    if tokio::fs::create_dir_all(&upload_dir).await.is_err() {
        return error::response(
            StatusCode::INTERNAL_SERVER_ERROR,
            error::UNSUPPORTED,
            "internal server error",
        );
    }

    let file_path = upload_dir.join(&uuid);

    if tokio::fs::File::create(&file_path).await.is_err() {
        return error::response(
            StatusCode::INTERNAL_SERVER_ERROR,
            error::UNSUPPORTED,
            "internal server error",
        );
    }

    Response::new(StatusCode::ACCEPTED)
        .header("location", format!("/v2/{name}/blobs/uploads/{uuid}"))
        .header("docker-upload-uuid", &uuid)
        .header("range", "0-0")
}

pub fn register_routes() {
    let _ = handle as fn(_, _, _) -> _;
}
