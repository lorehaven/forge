//! Sharing: links to a set, and what someone with a link may do (look, and copy into their own library).

use folio_core::wire::{Copied, SharedSet};
use quench_http::prelude::{Path, Response, delete, get, http::StatusCode, post};

use super::authz::Access;
use super::{created, failed, forbidden, found, guard, missing, ok, problem};
use crate::store::{cards, materials, quiz, sets, shares};

/// A new link to a set.
#[post("/api/v1/sets/{set}/shares")]
pub async fn create(access: Access, Path(set): Path<String>) -> Response {
    if let Err(r) = guard(&access, &set, true).await {
        return r;
    }
    match shares::create(access.who(), &set).await {
        Ok(s) => created(&s),
        Err(e) => failed(&e),
    }
}

/// The live links of a set.
#[get("/api/v1/sets/{set}/shares")]
pub async fn list(access: Access, Path(set): Path<String>) -> Response {
    if let Err(r) = guard(&access, &set, true).await {
        return r;
    }
    match shares::list(&set).await {
        Ok(l) => ok(&l),
        Err(e) => failed(&e),
    }
}

/// Stops a link working.
#[delete("/api/v1/shares/{token}")]
pub async fn revoke(access: Access, Path(token): Path<String>) -> Response {
    if !access.can_write() {
        return forbidden();
    }
    found(shares::revoke(access.who(), &token).await, "link")
}

/// What a link points to, or why it does not work.
async fn target(access: &Access, token: &str) -> Result<(String, String), Response> {
    if !access.can_read() {
        return Err(forbidden());
    }
    match shares::resolve(token).await {
        Ok(Some(t)) => Ok(t),
        Ok(None) => Err(problem(
            StatusCode::NOT_FOUND,
            "This link does not work any more.",
            "",
        )),
        Err(e) => Err(failed(&e)),
    }
}

/// The set behind a link.
#[get("/api/v1/shared/{token}")]
pub async fn view(access: Access, Path(token): Path<String>) -> Response {
    let (set, owner) = match target(&access, &token).await {
        Ok(t) => t,
        Err(r) => return r,
    };
    match sets::detail(&set, false).await {
        Ok(Some(mut detail)) => {
            // The person looking sees what was made, not how the sources were read.
            for s in &mut detail.sources {
                s.error.clear();
            }
            let mine = owner == access.who();
            ok(&SharedSet {
                token,
                owner,
                detail,
                mine,
            })
        }
        Ok(None) => missing("set"),
        Err(e) => failed(&e),
    }
}

/// A material of the shared set.
#[get("/api/v1/shared/{token}/materials/{material}")]
pub async fn material(access: Access, Path((token, material)): Path<(String, String)>) -> Response {
    let (set, _) = match target(&access, &token).await {
        Ok(t) => t,
        Err(r) => return r,
    };
    match materials::get(&set, &material).await {
        Ok(Some(m)) => ok(&m),
        Ok(None) => missing("material"),
        Err(e) => failed(&e),
    }
}

/// The questions of a quiz of the shared set.
#[get("/api/v1/shared/{token}/materials/{material}/questions")]
pub async fn questions(
    access: Access,
    Path((token, material)): Path<(String, String)>,
) -> Response {
    let (set, _) = match target(&access, &token).await {
        Ok(t) => t,
        Err(r) => return r,
    };
    match quiz::browse(&set, &material).await {
        Ok(q) => ok(&q),
        Err(e) => failed(&e),
    }
}

/// The cards of the shared set, as they were made: their schedule is the owner's, so it is not shown.
#[get("/api/v1/shared/{token}/cards")]
pub async fn cards_of(access: Access, Path(token): Path<String>) -> Response {
    let (set, _) = match target(&access, &token).await {
        Ok(t) => t,
        Err(r) => return r,
    };
    match cards::list(&set).await {
        Ok(mut list) => {
            for c in &mut list {
                c.reps = 0;
                c.lapses = 0;
                c.interval = 0;
                c.due.clear();
                c.is_due = false;
            }
            ok(&list)
        }
        Err(e) => failed(&e),
    }
}

/// Copies the shared set into the caller's library.
#[post("/api/v1/shared/{token}/copy")]
pub async fn copy(access: Access, Path(token): Path<String>) -> Response {
    if !access.can_write() {
        return forbidden();
    }
    if let Err(r) = target(&access, &token).await {
        return r;
    }
    match shares::copy(&token, access.who()).await {
        Ok(id) => created(&Copied { id }),
        Err(e) => failed(&e),
    }
}

pub fn register_routes() {
    let _ = create as fn(_, _) -> _;
    let _ = list as fn(_, _) -> _;
    let _ = revoke as fn(_, _) -> _;
    let _ = view as fn(_, _) -> _;
    let _ = material as fn(_, _) -> _;
    let _ = questions as fn(_, _) -> _;
    let _ = cards_of as fn(_, _) -> _;
    let _ = copy as fn(_, _) -> _;
}
