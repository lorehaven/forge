//! The screens' view of the service: one async function per call, over whatever sends a request - the browser's `fetch`
//! (the `folio-web` crate) or a test's stand-in. The host installs its [`Host`] once, before the first screen is built.

use std::cell::RefCell;
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;

use folio_core::wire::{
    AnswerForm, AttemptInfo, AttemptView, CardForm, CardView, ChatAnswer, ChatForm, Copied,
    ExamForm, FinishForm, MarkForm, MaterialBody, MaterialInfo, Me, Problem, QuestionView, Queue,
    Report, ReviewForm, Reviewed, SetDetail, SetForm, SetInfo, ShareInfo, SharedSet, SourceForm,
    SourceInfo, SourceText, Verdict,
};
use quench_serde::json;
use quench_serde::{Deserialize, Serialize};

/// A request to send, under the service's prefix.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpRequest {
    pub method: &'static str,
    /// Under the service (`/api/v1/trees`); the transport adds the prefix.
    pub path: String,
    pub body: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpResponse {
    pub status: u16,
    pub body: String,
}

/// A future that is not sent between threads: a page has one.
pub type Boxed<'a, T> = Pin<Box<dyn Future<Output = T> + 'a>>;

/// What the screens need from the page they run in.
pub trait Host {
    /// Sends the request; the error is the reason it could not be sent (no network).
    fn send(&self, request: HttpRequest) -> Boxed<'_, Result<HttpResponse, String>>;
    /// Runs `work` in the background (the browser's task queue).
    fn spawn(&self, work: Boxed<'static, ()>);
    /// The service's path prefix: `/folio`, or nothing when it is served at the root.
    fn base(&self) -> String;
    /// Resolves after `ms` milliseconds (the screens poll while something is being made).
    fn sleep(&self, ms: u32) -> Boxed<'_, ()>;
}

thread_local! {
    static HOST: RefCell<Option<Rc<dyn Host>>> = const { RefCell::new(None) };
}

/// Hands the screens their host. Call before building the first screen; a second call replaces the first.
pub fn install(host: Rc<dyn Host>) {
    HOST.with(|h| *h.borrow_mut() = Some(host));
}

fn host() -> Rc<dyn Host> {
    HOST.with(|h| h.borrow().clone())
        .expect("the host is installed before the screens are built")
}

/// The service's prefix (`/folio`), for addresses.
#[must_use]
pub fn base() -> String {
    host().base()
}

/// Waits `ms` milliseconds.
pub async fn sleep(ms: u32) {
    host().sleep(ms).await;
}

/// Runs `work` in the background.
pub fn spawn_local(work: impl Future<Output = ()> + 'static) {
    host().spawn(Box::pin(work));
}

/// What a call says when the session is gone.
pub const SIGNED_OUT: &str = "Your session has expired.";

/// Why a call did not give an answer, as the screens show it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ApiError {
    message: String,
    /// The form field at fault, if the service named one.
    field: String,
    /// The session is gone: the person has to sign in again.
    pub signed_out: bool,
}

impl ApiError {
    #[must_use]
    pub fn message(&self) -> &str {
        &self.message
    }

    /// `(field, message)` pairs for a form: the field the service named, or none when the whole form is at fault.
    #[must_use]
    pub fn fields(&self) -> Vec<(String, String)> {
        vec![(self.field.clone(), self.message.clone())]
    }

    fn of(status: u16, body: &str) -> Self {
        let problem = json::from_str::<Problem>(body).unwrap_or_default();
        let (message, signed_out) = match status {
            401 => (SIGNED_OUT.to_string(), true),
            403 => ("You are not allowed to do that.".to_string(), false),
            404 if problem.error.is_empty() => ("There is no such page.".to_string(), false),
            _ if problem.error.is_empty() => (format!("The server answered with {status}."), false),
            _ => (problem.error, false),
        };
        Self {
            message,
            field: problem.field,
            signed_out,
        }
    }

    fn offline(why: &str) -> Self {
        Self {
            message: format!("The server cannot be reached: {why}"),
            ..Self::default()
        }
    }

    fn unreadable(why: &impl std::fmt::Display) -> Self {
        Self {
            message: format!("The server's answer could not be read: {why}"),
            ..Self::default()
        }
    }
}

/// One path segment, percent-encoded.
#[must_use]
pub fn segment(s: &str) -> String {
    use std::fmt::Write as _;
    let mut out = String::with_capacity(s.len());
    for byte in s.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            out.push(char::from(byte));
        } else {
            let _ = write!(out, "%{byte:02X}");
        }
    }
    out
}

/// The service's path prefix from the page's own path: `/genevia/ui/t/x` is `/genevia`, `/ui` is no prefix.
#[must_use]
pub fn base_of(path: &str) -> String {
    let at = path
        .find("/ui/")
        .or_else(|| path.strip_suffix("/ui").map(str::len));
    at.map_or_else(String::new, |i| path[..i].trim_end_matches('/').to_string())
}

async fn send(
    method: &'static str,
    path: String,
    body: Option<String>,
) -> Result<String, ApiError> {
    let host = host();
    let response = host
        .send(HttpRequest { method, path, body })
        .await
        .map_err(|e| ApiError::offline(&e))?;
    if (200..300).contains(&response.status) {
        Ok(response.body)
    } else {
        Err(ApiError::of(response.status, &response.body))
    }
}

async fn read<T: Deserialize>(path: String) -> Result<T, ApiError> {
    let body = send("GET", path, None).await?;
    json::from_str(&body).map_err(|e| ApiError::unreadable(&e))
}

async fn write<B: Serialize>(
    method: &'static str,
    path: String,
    body: &B,
) -> Result<String, ApiError> {
    send(method, path, Some(json::to_string(body))).await
}

fn set_path(set: &str) -> String {
    format!("/api/v1/sets/{}", segment(set))
}

fn sub(set: &str, rest: &str) -> String {
    format!("{}/{rest}", set_path(set))
}

async fn write_for<B: Serialize, T: Deserialize>(
    method: &'static str,
    path: String,
    body: &B,
) -> Result<T, ApiError> {
    let text = write(method, path, body).await?;
    json::from_str(&text).map_err(|e| ApiError::unreadable(&e))
}

async fn post_empty<T: Deserialize>(path: String) -> Result<T, ApiError> {
    let text = send("POST", path, Some("{}".to_string())).await?;
    json::from_str(&text).map_err(|e| ApiError::unreadable(&e))
}

// ---------------------------------------------------------------------------------------------
// Who, the library, a set
// ---------------------------------------------------------------------------------------------

/// Who is signed in.
pub async fn me() -> Result<Me, ApiError> {
    read("/api/v1/me".to_string()).await
}

/// The person's sets.
pub async fn list_sets() -> Result<Vec<SetInfo>, ApiError> {
    read("/api/v1/sets".to_string()).await
}

/// A new, empty set.
pub async fn create_set(form: SetForm) -> Result<SetInfo, ApiError> {
    write_for("POST", "/api/v1/sets".to_string(), &form).await
}

/// A set with its sources and materials.
pub async fn set(id: String) -> Result<SetDetail, ApiError> {
    read(set_path(&id)).await
}

/// Renames a set.
pub async fn rename_set(id: String, form: SetForm) -> Result<(), ApiError> {
    write("PUT", set_path(&id), &form).await.map(drop)
}

/// Removes a set and everything in it.
pub async fn delete_set(id: String) -> Result<(), ApiError> {
    send("DELETE", set_path(&id), None).await.map(drop)
}

// ---------------------------------------------------------------------------------------------
// Sources
// ---------------------------------------------------------------------------------------------

/// Adds pasted text or a web address as a source.
pub async fn add_source(set: String, form: SourceForm) -> Result<SourceInfo, ApiError> {
    write_for("POST", sub(&set, "source-text"), &form).await
}

/// Removes a source.
pub async fn delete_source(set: String, id: String) -> Result<(), ApiError> {
    send(
        "DELETE",
        sub(&set, &format!("sources/{}", segment(&id))),
        None,
    )
    .await
    .map(drop)
}

/// Reads a source that failed once more.
pub async fn retry_source(set: String, id: String) -> Result<(), ApiError> {
    send(
        "POST",
        sub(&set, &format!("sources/{}/retry", segment(&id))),
        Some("{}".to_string()),
    )
    .await
    .map(drop)
}

/// The text of a source, in passages.
pub async fn source_text(set: String, id: String) -> Result<SourceText, ApiError> {
    read(sub(&set, &format!("sources/{}/text", segment(&id)))).await
}

/// The address a file is uploaded to (the shell's upload script sends it).
#[must_use]
pub fn upload_url(set: &str) -> String {
    format!("{}{}", base(), sub(set, "sources"))
}

// ---------------------------------------------------------------------------------------------
// Materials, cards, questions
// ---------------------------------------------------------------------------------------------

/// Makes everything from the documents of a set: every kind of material, new or again.
pub async fn generate_all(set: String) -> Result<Vec<MaterialInfo>, ApiError> {
    post_empty(sub(&set, "generate")).await
}
/// A material with its body.
pub async fn material(set: String, id: String) -> Result<MaterialBody, ApiError> {
    read(sub(&set, &format!("materials/{}", segment(&id)))).await
}

/// Makes a material again.
pub async fn regenerate(set: String, id: String) -> Result<(), ApiError> {
    send(
        "POST",
        sub(&set, &format!("materials/{}/regenerate", segment(&id))),
        Some("{}".to_string()),
    )
    .await
    .map(drop)
}

/// Removes a material.
pub async fn delete_material(set: String, id: String) -> Result<(), ApiError> {
    send(
        "DELETE",
        sub(&set, &format!("materials/{}", segment(&id))),
        None,
    )
    .await
    .map(drop)
}

/// Every card of a set.
pub async fn cards(set: String) -> Result<Vec<CardView>, ApiError> {
    read(sub(&set, "cards")).await
}

/// The cards to study now.
pub async fn study_queue(set: String) -> Result<Queue, ApiError> {
    read(sub(&set, "study")).await
}

/// A card made by hand.
pub async fn add_card(set: String, form: CardForm) -> Result<CardView, ApiError> {
    write_for("POST", sub(&set, "cards"), &form).await
}

/// Changes a card's sides.
pub async fn edit_card(id: String, form: CardForm) -> Result<(), ApiError> {
    write("PUT", format!("/api/v1/cards/{}", segment(&id)), &form)
        .await
        .map(drop)
}

/// Removes a card.
pub async fn delete_card(id: String) -> Result<(), ApiError> {
    send("DELETE", format!("/api/v1/cards/{}", segment(&id)), None)
        .await
        .map(drop)
}

/// Grades a review, 0 (again) to 3 (easy).
pub async fn review_card(id: String, grade: u8) -> Result<Reviewed, ApiError> {
    write_for(
        "POST",
        format!("/api/v1/cards/{}/review", segment(&id)),
        &ReviewForm { grade },
    )
    .await
}

/// The questions of a quiz, with their answers (for reading them).
pub async fn questions(set: String, material: String) -> Result<Vec<QuestionView>, ApiError> {
    read(sub(
        &set,
        &format!("materials/{}/questions", segment(&material)),
    ))
    .await
}

// ---------------------------------------------------------------------------------------------
// Quizzes and exams
// ---------------------------------------------------------------------------------------------

/// Starts a quiz on a quiz material.
pub async fn start_quiz(set: String, material: String) -> Result<AttemptView, ApiError> {
    post_empty(sub(
        &set,
        &format!("materials/{}/attempts", segment(&material)),
    ))
    .await
}

/// Starts an exam over some sets.
pub async fn start_exam(form: ExamForm) -> Result<AttemptView, ApiError> {
    write_for("POST", "/api/v1/exams".to_string(), &form).await
}

/// The attempts so far.
pub async fn attempts() -> Result<Vec<AttemptInfo>, ApiError> {
    read("/api/v1/attempts".to_string()).await
}

/// An attempt, to take or to resume.
pub async fn attempt(id: String) -> Result<AttemptView, ApiError> {
    read(format!("/api/v1/attempts/{}", segment(&id))).await
}

/// Gives an answer.
pub async fn answer(id: String, form: AnswerForm) -> Result<Verdict, ApiError> {
    write_for(
        "POST",
        format!("/api/v1/attempts/{}/answer", segment(&id)),
        &form,
    )
    .await
}

/// Marks a short answer right or wrong.
pub async fn mark(id: String, form: MarkForm) -> Result<(), ApiError> {
    write(
        "POST",
        format!("/api/v1/attempts/{}/mark", segment(&id)),
        &form,
    )
    .await
    .map(drop)
}

/// Ends an attempt and reports it.
pub async fn finish(id: String, used: u32) -> Result<Report, ApiError> {
    write_for(
        "POST",
        format!("/api/v1/attempts/{}/finish", segment(&id)),
        &FinishForm { used },
    )
    .await
}

/// The report of a finished attempt.
pub async fn report(id: String) -> Result<Report, ApiError> {
    read(format!("/api/v1/attempts/{}/report", segment(&id))).await
}

// ---------------------------------------------------------------------------------------------
// Chat, plan, sharing
// ---------------------------------------------------------------------------------------------

/// Asks the set a question.
pub async fn chat(set: String, form: ChatForm) -> Result<ChatAnswer, ApiError> {
    write_for("POST", sub(&set, "chat"), &form).await
}

/// The live links of a set.
pub async fn shares(set: String) -> Result<Vec<ShareInfo>, ApiError> {
    read(sub(&set, "shares")).await
}

/// A new link to a set.
pub async fn share(set: String) -> Result<ShareInfo, ApiError> {
    post_empty(sub(&set, "shares")).await
}

/// Stops a link working.
pub async fn unshare(token: String) -> Result<(), ApiError> {
    send(
        "DELETE",
        format!("/api/v1/shares/{}", segment(&token)),
        None,
    )
    .await
    .map(drop)
}

/// A set someone shared.
pub async fn shared(token: String) -> Result<SharedSet, ApiError> {
    read(format!("/api/v1/shared/{}", segment(&token))).await
}

/// Copies a shared set into the person's library.
pub async fn copy_shared(token: String) -> Result<Copied, ApiError> {
    post_empty(format!("/api/v1/shared/{}/copy", segment(&token))).await
}

/// A material of a shared set.
pub async fn shared_material(token: String, id: String) -> Result<MaterialBody, ApiError> {
    read(format!(
        "/api/v1/shared/{}/materials/{}",
        segment(&token),
        segment(&id)
    ))
    .await
}

/// The questions of a quiz of a shared set.
pub async fn shared_questions(token: String, id: String) -> Result<Vec<QuestionView>, ApiError> {
    read(format!(
        "/api/v1/shared/{}/materials/{}/questions",
        segment(&token),
        segment(&id)
    ))
    .await
}

/// The cards of a shared set.
pub async fn shared_cards(token: String) -> Result<Vec<CardView>, ApiError> {
    read(format!("/api/v1/shared/{}/cards", segment(&token))).await
}
