//! The library: sets, their sources, the materials made from them, and the flashcards.

use folio_core::text::clip;
use folio_core::wire::{
    CardForm, MaterialRequest, Me, Passage, ReviewForm, SetForm, SourceForm, SourceText,
};
use forge_docs::fetch;
use quench_http::prelude::{Json, Path, Response, delete, get, http::StatusCode, post, put};

use super::authz::Access;
use super::{created, failed, forbidden, found, guard, missing, no_content, ok, problem};
use crate::store::{cards, materials, quiz, sets, sources};
use crate::upload::Incoming;
use crate::worker;

/// Text pasted into a source may be this long.
const MAX_TEXT: usize = 2_000_000;

/// Who is signed in and whether they may add sets.
#[get("/api/v1/me")]
pub async fn me(access: Access) -> Response {
    ok(&Me {
        name: access.who().to_string(),
        write: access.can_write(),
    })
}

/// The caller's sets.
#[get("/api/v1/sets")]
pub async fn list(access: Access) -> Response {
    if !access.can_read() {
        return forbidden();
    }
    match sets::list(access.who()).await {
        Ok(list) => ok(&list),
        Err(e) => failed(&e),
    }
}

/// A new, empty set.
#[post("/api/v1/sets")]
pub async fn create(access: Access, Json(form): Json<SetForm>) -> Response {
    if !access.can_write() {
        return forbidden();
    }
    match sets::create(access.who(), &form).await {
        Ok(info) => created(&info),
        Err(e) => failed(&e),
    }
}

/// A set with its sources and materials.
#[get("/api/v1/sets/{set}")]
pub async fn detail(access: Access, Path(set): Path<String>) -> Response {
    if let Err(r) = guard(&access, &set, false).await {
        return r;
    }
    match sets::detail(&set, true).await {
        Ok(Some(d)) => ok(&d),
        Ok(None) => missing("set"),
        Err(e) => failed(&e),
    }
}

/// Renames a set.
#[put("/api/v1/sets/{set}")]
pub async fn rename(
    access: Access,
    Path(set): Path<String>,
    Json(form): Json<SetForm>,
) -> Response {
    if let Err(r) = guard(&access, &set, true).await {
        return r;
    }
    found(sets::update(access.who(), &set, &form).await, "set")
}

/// Removes a set and everything in it.
#[delete("/api/v1/sets/{set}")]
pub async fn remove(access: Access, Path(set): Path<String>) -> Response {
    if let Err(r) = guard(&access, &set, true).await {
        return r;
    }
    found(sets::delete(access.who(), &set).await, "set")
}

// ---------------------------------------------------------------------------------------------
// Sources
// ---------------------------------------------------------------------------------------------

/// A file becomes a source (the `file` field of a multipart body).
#[post("/api/v1/sets/{set}/sources")]
pub async fn upload(
    access: Access,
    Path(set): Path<String>,
    Incoming(upload): Incoming,
) -> Response {
    if let Err(r) = guard(&access, &set, true).await {
        return r;
    }
    let upload = match upload {
        Ok(u) => u,
        Err(refused) => return problem(refused.status, &refused.message, ""),
    };
    let new = sources::New {
        name: &clip(&upload.name, 200),
        kind: "file",
        mime: &upload.mime,
        url: "",
        data: upload.data,
    };
    match sources::add(&set, new).await {
        Ok(info) => {
            let _ = sets::touch(&set).await;
            worker::wake();
            created(&info)
        }
        Err(e) => failed(&e),
    }
}

/// Pasted text or a web address becomes a source.
#[post("/api/v1/sets/{set}/source-text")]
pub async fn add_text(
    access: Access,
    Path(set): Path<String>,
    Json(form): Json<SourceForm>,
) -> Response {
    if let Err(r) = guard(&access, &set, true).await {
        return r;
    }
    let value = form.value.trim();
    let (kind, name, url, data) = match form.kind.as_str() {
        "url" => {
            if !fetch::is_public_url(value) {
                return problem(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Use the address of a public web page, starting with https://",
                    "value",
                );
            }
            let name = if form.name.trim().is_empty() {
                value
            } else {
                form.name.trim()
            };
            ("url", clip(name, 200), value.to_string(), Vec::new())
        }
        "text" => {
            if value.chars().count() < 20 {
                return problem(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Paste some text (at least a sentence).",
                    "value",
                );
            }
            if value.len() > MAX_TEXT {
                return problem(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "That is too much text for one source.",
                    "value",
                );
            }
            let name = if form.name.trim().is_empty() {
                clip(value.lines().next().unwrap_or("Notes"), 60)
            } else {
                clip(form.name.trim(), 200)
            };
            ("text", name, String::new(), value.as_bytes().to_vec())
        }
        _ => {
            return problem(
                StatusCode::UNPROCESSABLE_ENTITY,
                "A source is a file, some text or a web address.",
                "kind",
            );
        }
    };
    let new = sources::New {
        name: &name,
        kind,
        mime: if kind == "text" {
            "text/plain"
        } else {
            "text/html"
        },
        url: &url,
        data,
    };
    match sources::add(&set, new).await {
        Ok(info) => {
            let _ = sets::touch(&set).await;
            worker::wake();
            created(&info)
        }
        Err(e) => failed(&e),
    }
}

/// Removes a source.
#[delete("/api/v1/sets/{set}/sources/{source}")]
pub async fn remove_source(
    access: Access,
    Path((set, source)): Path<(String, String)>,
) -> Response {
    if let Err(r) = guard(&access, &set, true).await {
        return r;
    }
    found(sources::delete(&set, &source).await, "source")
}

/// Puts a source that failed back in the queue.
#[post("/api/v1/sets/{set}/sources/{source}/retry")]
pub async fn retry_source(access: Access, Path((set, source)): Path<(String, String)>) -> Response {
    if let Err(r) = guard(&access, &set, true).await {
        return r;
    }
    match sources::retry(&set, &source).await {
        Ok(true) => {
            worker::wake();
            no_content()
        }
        Ok(false) => problem(
            StatusCode::CONFLICT,
            "Only a source that failed can be read again.",
            "",
        ),
        Err(e) => failed(&e),
    }
}

/// The text of a source, in passages.
#[get("/api/v1/sets/{set}/sources/{source}/text")]
pub async fn source_text(access: Access, Path((set, source)): Path<(String, String)>) -> Response {
    if let Err(r) = guard(&access, &set, false).await {
        return r;
    }
    let info = match sources::get(&set, &source).await {
        Ok(Some(i)) => i,
        Ok(None) => return missing("source"),
        Err(e) => return failed(&e),
    };
    match sources::chunks(&set, std::slice::from_ref(&source)).await {
        Ok(chunks) => ok(&SourceText {
            info,
            passages: chunks
                .into_iter()
                .map(|c| Passage {
                    locator: c.locator,
                    text: c.content,
                })
                .collect(),
        }),
        Err(e) => failed(&e),
    }
}

// ---------------------------------------------------------------------------------------------
// Materials
// ---------------------------------------------------------------------------------------------

/// Asks for a material to be made; it is queued, and the worker makes it.
#[post("/api/v1/sets/{set}/materials")]
pub async fn make(
    access: Access,
    Path(set): Path<String>,
    Json(request): Json<MaterialRequest>,
) -> Response {
    if let Err(r) = guard(&access, &set, true).await {
        return r;
    }
    match materials::create(&set, &request.kind, request.count, &request.sources).await {
        Ok(info) => {
            let _ = sets::touch(&set).await;
            worker::wake();
            created(&info)
        }
        Err(e) => failed(&e),
    }
}

/// Asks for every kind of material to be made from the set's documents, or made again; the worker starts when the
/// documents are read.
#[post("/api/v1/sets/{set}/generate")]
pub async fn generate_all(access: Access, Path(set): Path<String>) -> Response {
    if let Err(r) = guard(&access, &set, true).await {
        return r;
    }
    match materials::generate_all(&set).await {
        Ok(list) => {
            let _ = sets::touch(&set).await;
            worker::wake();
            created(&list)
        }
        Err(e) => failed(&e),
    }
}

/// A material with its body.
#[get("/api/v1/sets/{set}/materials/{material}")]
pub async fn material(access: Access, Path((set, material)): Path<(String, String)>) -> Response {
    if let Err(r) = guard(&access, &set, false).await {
        return r;
    }
    match materials::get(&set, &material).await {
        Ok(Some(m)) => ok(&m),
        Ok(None) => missing("material"),
        Err(e) => failed(&e),
    }
}

/// Makes a material again.
#[post("/api/v1/sets/{set}/materials/{material}/regenerate")]
pub async fn regenerate(access: Access, Path((set, material)): Path<(String, String)>) -> Response {
    if let Err(r) = guard(&access, &set, true).await {
        return r;
    }
    match materials::regenerate(&set, &material).await {
        Ok(true) => {
            worker::wake();
            no_content()
        }
        Ok(false) => problem(
            StatusCode::CONFLICT,
            "A material that is being made cannot be made again yet.",
            "",
        ),
        Err(e) => failed(&e),
    }
}

/// Removes a material, with its cards or questions.
#[delete("/api/v1/sets/{set}/materials/{material}")]
pub async fn remove_material(
    access: Access,
    Path((set, material)): Path<(String, String)>,
) -> Response {
    if let Err(r) = guard(&access, &set, true).await {
        return r;
    }
    found(materials::delete(&set, &material).await, "material")
}

/// The questions of a quiz, answers shown.
#[get("/api/v1/sets/{set}/materials/{material}/questions")]
pub async fn questions(access: Access, Path((set, material)): Path<(String, String)>) -> Response {
    if let Err(r) = guard(&access, &set, false).await {
        return r;
    }
    match quiz::browse(&set, &material).await {
        Ok(q) => ok(&q),
        Err(e) => failed(&e),
    }
}

// ---------------------------------------------------------------------------------------------
// Cards
// ---------------------------------------------------------------------------------------------

/// Every card of a set.
#[get("/api/v1/sets/{set}/cards")]
pub async fn cards_of(access: Access, Path(set): Path<String>) -> Response {
    if let Err(r) = guard(&access, &set, false).await {
        return r;
    }
    match cards::list(&set).await {
        Ok(list) => ok(&list),
        Err(e) => failed(&e),
    }
}

/// The cards to study now.
#[get("/api/v1/sets/{set}/study")]
pub async fn study(access: Access, Path(set): Path<String>) -> Response {
    if let Err(r) = guard(&access, &set, false).await {
        return r;
    }
    match cards::queue(&set).await {
        Ok(q) => ok(&q),
        Err(e) => failed(&e),
    }
}

/// A card made by hand.
#[post("/api/v1/sets/{set}/cards")]
pub async fn add_card(
    access: Access,
    Path(set): Path<String>,
    Json(form): Json<CardForm>,
) -> Response {
    if let Err(r) = guard(&access, &set, true).await {
        return r;
    }
    match cards::create(&set, &form).await {
        Ok(card) => created(&card),
        Err(e) => failed(&e),
    }
}

fn card_id(text: &str) -> Option<i64> {
    text.parse().ok()
}

/// Changes a card's sides.
#[put("/api/v1/cards/{card}")]
pub async fn edit_card(
    access: Access,
    Path(card): Path<String>,
    Json(form): Json<CardForm>,
) -> Response {
    if !access.can_write() {
        return forbidden();
    }
    let Some(id) = card_id(&card) else {
        return missing("card");
    };
    found(cards::update(access.who(), id, &form).await, "card")
}

/// Removes a card.
#[delete("/api/v1/cards/{card}")]
pub async fn remove_card(access: Access, Path(card): Path<String>) -> Response {
    if !access.can_write() {
        return forbidden();
    }
    let Some(id) = card_id(&card) else {
        return missing("card");
    };
    found(cards::delete(access.who(), id).await, "card")
}

/// Records a review of a card.
#[post("/api/v1/cards/{card}/review")]
pub async fn review(
    access: Access,
    Path(card): Path<String>,
    Json(form): Json<ReviewForm>,
) -> Response {
    if !access.can_read() {
        return forbidden();
    }
    let Some(id) = card_id(&card) else {
        return missing("card");
    };
    match cards::review(access.who(), id, form.grade).await {
        Ok(Some(r)) => ok(&r),
        Ok(None) => missing("card"),
        Err(e) => failed(&e),
    }
}

pub fn register_routes() {
    let _ = me as fn(_) -> _;
    let _ = list as fn(_) -> _;
    let _ = create as fn(_, _) -> _;
    let _ = detail as fn(_, _) -> _;
    let _ = rename as fn(_, _, _) -> _;
    let _ = remove as fn(_, _) -> _;
    let _ = upload as fn(_, _, _) -> _;
    let _ = add_text as fn(_, _, _) -> _;
    let _ = remove_source as fn(_, _) -> _;
    let _ = retry_source as fn(_, _) -> _;
    let _ = source_text as fn(_, _) -> _;
    let _ = make as fn(_, _, _) -> _;
    let _ = generate_all as fn(_, _) -> _;
    let _ = material as fn(_, _) -> _;
    let _ = regenerate as fn(_, _) -> _;
    let _ = remove_material as fn(_, _) -> _;
    let _ = questions as fn(_, _) -> _;
    let _ = cards_of as fn(_, _) -> _;
    let _ = study as fn(_, _) -> _;
    let _ = add_card as fn(_, _, _) -> _;
    let _ = edit_card as fn(_, _, _) -> _;
    let _ = remove_card as fn(_, _) -> _;
    let _ = review as fn(_, _, _) -> _;
}
