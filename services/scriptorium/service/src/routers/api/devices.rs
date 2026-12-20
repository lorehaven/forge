//! Devices: a person's phones and readers, what each holds, and the sync the app on a device calls.

use crate::domain::devices::{self, Queued};
use crate::routers::api::{ApiError, OptionalClaims, actor, can, json_error, json_ok};
use quench_auth::domain::jwt::JwtConfig;
use quench_db::prelude::Db;
use quench_http::prelude::{Inject, Json, Path, Response, delete, get, http::StatusCode, post};
use scriptorium_core::{NewDevice, QueueBook, SyncRequest};

fn refuse() -> Response {
    json_error(StatusCode::FORBIDDEN, "no read access here")
}

fn no_device() -> Response {
    json_error(StatusCode::NOT_FOUND, "no such device")
}

#[get("/api/v1/devices")]
pub async fn list(
    Inject(db): Inject<Db>,
    OptionalClaims(claims): OptionalClaims,
    Inject(config): Inject<JwtConfig>,
) -> Result<Response, ApiError> {
    if !can(claims.as_ref(), &config, "read") {
        return Ok(refuse());
    }
    Ok(json_ok(&devices::list(&db, &actor(claims.as_ref())).await?))
}

/// Registers a device. The app on a device calls it once, the first time it runs; the web can too.
#[post("/api/v1/devices")]
pub async fn create(
    Json(body): Json<NewDevice>,
    Inject(db): Inject<Db>,
    OptionalClaims(claims): OptionalClaims,
    Inject(config): Inject<JwtConfig>,
) -> Result<Response, ApiError> {
    if !can(claims.as_ref(), &config, "read") {
        return Ok(refuse());
    }
    Ok(
        match devices::create(&db, &actor(claims.as_ref()), &body).await? {
            Ok(device) => json_ok(&device),
            Err(refused) => json_error(StatusCode::BAD_REQUEST, refused.text()),
        },
    )
}

#[get("/api/v1/devices/{id}")]
pub async fn read(
    Path(id): Path<String>,
    Inject(db): Inject<Db>,
    OptionalClaims(claims): OptionalClaims,
    Inject(config): Inject<JwtConfig>,
) -> Result<Response, ApiError> {
    if !can(claims.as_ref(), &config, "read") {
        return Ok(refuse());
    }
    Ok(devices::detail(&db, &actor(claims.as_ref()), &id)
        .await?
        .map_or_else(no_device, |detail| json_ok(&detail)))
}

#[delete("/api/v1/devices/{id}")]
pub async fn remove(
    Path(id): Path<String>,
    Inject(db): Inject<Db>,
    OptionalClaims(claims): OptionalClaims,
    Inject(config): Inject<JwtConfig>,
) -> Result<Response, ApiError> {
    if !can(claims.as_ref(), &config, "read") {
        return Ok(refuse());
    }
    Ok(
        if devices::delete(&db, &actor(claims.as_ref()), &id).await? {
            Response::new(StatusCode::NO_CONTENT)
        } else {
            no_device()
        },
    )
}

/// Puts a book on the device's queue.
#[post("/api/v1/devices/{id}/books")]
pub async fn queue(
    Path(id): Path<String>,
    Json(body): Json<QueueBook>,
    Inject(db): Inject<Db>,
    OptionalClaims(claims): OptionalClaims,
    Inject(config): Inject<JwtConfig>,
) -> Result<Response, ApiError> {
    if !can(claims.as_ref(), &config, "read") {
        return Ok(refuse());
    }
    Ok(
        match devices::queue(&db, &actor(claims.as_ref()), &id, &body).await? {
            Queued::NoDevice => no_device(),
            Queued::NoBook => json_error(StatusCode::NOT_FOUND, "no such book"),
            Queued::NoFormat => json_error(
                StatusCode::BAD_REQUEST,
                "the book has no file in a format this device can have",
            ),
            Queued::Done(holding) => json_ok(&*holding),
        },
    )
}

/// Takes a book off the device (or off its queue).
#[delete("/api/v1/devices/{id}/books/{book}")]
pub async fn unqueue(
    Path((id, book)): Path<(String, String)>,
    Inject(db): Inject<Db>,
    OptionalClaims(claims): OptionalClaims,
    Inject(config): Inject<JwtConfig>,
) -> Result<Response, ApiError> {
    if !can(claims.as_ref(), &config, "read") {
        return Ok(refuse());
    }
    Ok(
        if devices::unqueue(&db, &actor(claims.as_ref()), &id, &book).await? {
            Response::new(StatusCode::NO_CONTENT)
        } else {
            json_error(StatusCode::NOT_FOUND, "the device does not have that book")
        },
    )
}

/// What the app on a device calls to say what it holds; the answer says what to fetch and what to delete.
#[post("/api/v1/devices/{id}/sync")]
pub async fn sync(
    Path(id): Path<String>,
    Json(body): Json<SyncRequest>,
    Inject(db): Inject<Db>,
    OptionalClaims(claims): OptionalClaims,
    Inject(config): Inject<JwtConfig>,
) -> Result<Response, ApiError> {
    if !can(claims.as_ref(), &config, "read") {
        return Ok(refuse());
    }
    Ok(devices::sync(&db, &actor(claims.as_ref()), &id, &body)
        .await?
        .map_or_else(no_device, |reply| json_ok(&reply)))
}

/// Each of the person's devices and whether it has this book.
#[get("/api/v1/books/{id}/devices")]
pub async fn of_book(
    Path(id): Path<String>,
    Inject(db): Inject<Db>,
    OptionalClaims(claims): OptionalClaims,
    Inject(config): Inject<JwtConfig>,
) -> Result<Response, ApiError> {
    if !can(claims.as_ref(), &config, "read") {
        return Ok(refuse());
    }
    Ok(json_ok(
        &devices::of_book(&db, &actor(claims.as_ref()), &id).await?,
    ))
}

pub fn register_routes() {
    let _ = list as fn(_, _, _) -> _;
    let _ = create as fn(_, _, _, _) -> _;
    let _ = read as fn(_, _, _, _) -> _;
    let _ = remove as fn(_, _, _, _) -> _;
    let _ = queue as fn(_, _, _, _, _) -> _;
    let _ = unqueue as fn(_, _, _, _) -> _;
    let _ = sync as fn(_, _, _, _, _) -> _;
    let _ = of_book as fn(_, _, _, _) -> _;
}
