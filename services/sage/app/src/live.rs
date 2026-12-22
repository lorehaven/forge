//! The app against a host.
//!
//! It asks for the data and for every change (`Request`) and is told what came (`Msg`). The host does the talking to
//! the service; the app owns the routes (`{base}/ui/home?conversation_id=&project_id=`, `/ui/initializing`), the
//! sidebar, the streaming turn's state and the language.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use quench_ui::form::Field;
use quench_ui::i18n::I18n;
use quench_ui::prelude::*;
use quench_ui::router::{History, RouteContext, Router, Routes};
use sage_core::{
    ConversationItem, ConversationView, Done, FileInfo, Instructions, MemoryView, MessageNode,
    ModelsView, NewProject, Project, SendBody, ShareInfo, Status, StreamEvent,
};

use crate::mobile::{self, Mobile};
use crate::screens::{self, Env};

/// What the app asks its host for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    /// The models: whether the chat can be used, what the composer offers.
    Models,
    /// The projects and the conversations of the sidebar.
    Sidebar,
    /// The files of a project (the sidebar's Files section).
    ProjectFiles(String),
    /// An id for a conversation that is not stored yet.
    NewId,
    /// A conversation, as the person left it.
    Conversation(String),
    /// Starts a turn with the person's message; the host streams the answer back as `Msg::Stream`.
    Send(SendBody),
    /// A new answer to the message before this answer.
    Regenerate(String),
    /// Has Sage answer the conversation if its last message is the person's.
    Resume(String),
    /// Another version of a message of the person's; Sage answers it.
    Edit {
        conversation_id: String,
        message_id: String,
        text: String,
    },
    /// Makes another alternative the current one, then reads the conversation again.
    Switch {
        conversation_id: String,
        target: String,
    },
    DeleteConversation(String),
    /// Deletes a project with its chats and files.
    DeleteProject(String),
    Rename {
        id: String,
        title: String,
    },
    /// The conversations whose title or messages contain the text.
    Search(String),
    DeleteFile(String),
    /// What the person has told Sage to follow in all their chats.
    Settings,
    /// Saves instructions: for one project's chats, or (without a project) for all of the person's.
    SaveInstructions {
        project_id: Option<String>,
        text: String,
    },
    CreateProject(NewProject),
    /// Deletes several conversations at once.
    DeleteConversations(Vec<String>),
    /// The person's share links.
    Shares,
    /// Makes the link of a conversation, or brings its snapshot up to date.
    Share(String),
    /// Stops sharing a conversation.
    Unshare(String),
    /// Stops several links at once, by token.
    UnshareMany(Vec<String>),
    /// What Sage remembers, and whether it learns.
    Memory,
    AddMemory(String),
    /// Forgets several things at once, by id.
    ForgetMemories(Vec<String>),
    SwitchMemory(bool),
    /// A file's state (a staged chip that is still being processed).
    FileStatus(String),
    Reprocess(String),
    /// Stop reading a turn's stream: the person left.
    StopStream,
    /// Ends a turn's answer where it is: what is written stays, and the stream finishes by itself.
    Stop(String),
    /// The person chose a language (the host keeps it for next time).
    Language(String),
    /// A program that signs in by itself: the server, the user name and the password (used once, not kept).
    SignIn {
        server: String,
        username: String,
        password: String,
        /// The authenticator's code; empty for an account without one.
        code: String,
    },
    /// A program that signs in by itself: asks Gatehouse for a sign-in the person answers on the phone app. The host
    /// tells the number to show ([`Msg::PhoneNumber`]), then that it signed in or why not.
    PhoneSignIn {
        server: String,
    },
    /// The person gave up waiting for the phone.
    PhoneCancel,
    /// A program with no page: asks the phone to open a link in the app that handles it (the Signet app).
    OpenLink(String),
    /// A program that signs in by itself: ends the session.
    SignOut,
    /// A program with no page: offers the text to other apps (its share sheet has *Copy*).
    ShareText(String),
    /// The address of a shared chat, below the service's prefix: the phone makes it whole and opens the share sheet with it.
    ShareLink(String),
    /// A program with no page: the person picks files to attach to this conversation (or project); the host uploads them and
    /// answers each with `Msg::Attached`.
    Attach {
        conversation_id: String,
        project_id: Option<String>,
    },
    /// A program with no page: the camera takes a photo, which is attached like a picked file.
    Capture {
        conversation_id: String,
        project_id: Option<String>,
    },
}

/// What the host tells the app.
#[derive(Debug, Clone, PartialEq)]
pub enum Msg {
    Models(ModelsView),
    Projects(Vec<Project>),
    Conversations(Vec<ConversationItem>),
    ProjectFiles {
        project_id: String,
        files: Vec<FileInfo>,
    },
    NewId(String),
    Conversation(Box<ConversationView>),
    /// The conversation asked for is not stored (a fresh one).
    NoConversation(String),
    /// A turn was started and its stream is being read.
    TurnStarted(String),
    /// One event of the turn's stream.
    Stream(StreamEvent),
    /// The stream ended without saying how.
    StreamEnded,
    File(FileInfo),
    FileGone(String),
    ConversationDeleted(String),
    Renamed(ConversationItem),
    /// The person's instructions for all their chats, as the service has them.
    Instructions(Instructions),
    /// A project, as it is now (its instructions changed).
    ProjectUpdated(Project),
    /// What a search found, with the text it was for.
    Found {
        query: String,
        items: Vec<ConversationItem>,
    },
    ProjectCreated(Project),
    /// A project is gone, with its chats and files.
    ProjectDeleted(String),
    /// The person's share links, as they are now.
    Shares(Vec<ShareInfo>),
    /// What Sage remembers, as it is now.
    Memory(MemoryView),
    /// The service refused or failed a change; the text is for the person.
    Rejected(String),
    /// The service could not be reached, or answered something else.
    Failed(String),
    /// The session ended: the person has to sign in again.
    SignedOut,
    /// A program that signs in by itself: the sign-in worked.
    SignedIn,
    /// A program that signs in by itself: the sign-in did not work; the text is for the person.
    SignInFailed(String),
    /// A program that signs in by itself: the number to type on the phone, and the link the phone app opens on.
    PhoneNumber {
        number: String,
        link: String,
    },
    /// A file the person picked is uploaded and waits in the composer.
    Attached(FileInfo),
}

/// What the host knows that the app needs.
#[derive(Clone)]
pub struct Setup {
    /// The service's path prefix (`/sage`), empty when it has none.
    pub base: String,
    /// The language to start in (`en-US`, `de-DE`...).
    pub language: String,
    /// Where signing in starts (a full page load, not a route of the app).
    pub login_url: String,
    pub history: Rc<dyn History>,
    /// The time now, in milliseconds since 1970: the sidebar groups conversations by how long ago they were used.
    pub now_ms: fn() -> i64,
    /// A program with no page around it (the phone's): it signs in by itself and has its own frame.
    pub mobile: Option<Mobile>,
}

impl std::fmt::Debug for Setup {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Setup")
            .field("base", &self.base)
            .field("language", &self.language)
            .field("login_url", &self.login_url)
            .finish_non_exhaustive()
    }
}

/// The app and the function that feeds it.
pub struct Sage {
    pub view: View,
    /// Hand every message from the host to this, on the thread of the views.
    pub deliver: Rc<dyn Fn(Msg)>,
    /// What the phone's Back button does: closes what is open (a dialog, the canvas), then shows the chats; `false` when there is
    /// nothing left to close and the program may leave.
    pub back: Rc<dyn Fn() -> bool>,
}

impl std::fmt::Debug for Sage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Sage").finish_non_exhaustive()
    }
}

/// The languages, each with the name it is chosen by. The first is the fallback.
pub const LANGUAGES: [(&str, &str); 5] = [
    ("en-US", "English"),
    ("de-DE", "Deutsch"),
    ("es-ES", "Español"),
    ("fr-FR", "Français"),
    ("pl-PL", "Polski"),
];

const CODES: [&str; 5] = ["en-US", "de-DE", "es-ES", "fr-FR", "pl-PL"];

const LOCALES: [(&str, &str); 5] = [
    ("en-US", include_str!("../../service/i18n/en-US.ftl")),
    ("de-DE", include_str!("../../service/i18n/de-DE.ftl")),
    ("es-ES", include_str!("../../service/i18n/es-ES.ftl")),
    ("fr-FR", include_str!("../../service/i18n/fr-FR.ftl")),
    ("pl-PL", include_str!("../../service/i18n/pl-PL.ftl")),
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Problem {
    Failed(String),
    SignedOut,
}

/// What the banner says after a change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Notice {
    /// An i18n key (of something that was wrong with the form).
    ErrKey(String),
    /// The service's own words (an `api_error_*` code is translated).
    Err(String),
}

/// The conversation on screen.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Active {
    /// Empty until the service has given a fresh chat its id.
    pub id: String,
    pub project_id: Option<String>,
    pub messages: Vec<MessageNode>,
    /// The conversation was read (or is known to be new).
    pub loaded: bool,
    /// Sage was already asked to answer a trailing message of the person's (or this is the person's own doing).
    pub resumed: bool,
}

/// The turn being answered: what shows below the stored messages while the stream runs.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Turn {
    /// The id of the turn's stream, once the service has started it.
    pub id: Option<String>,
    /// "Stop" was pressed and the service has not finished the turn yet.
    pub stopping: bool,
    /// The person's message, shown at once (it is not read back from the service until the turn ends).
    pub user: Option<(String, Vec<FileInfo>)>,
    /// The answer so far.
    pub answer: String,
    pub status: Option<Status>,
    /// A regeneration shows in place of this answer.
    pub replaces: Option<String>,
    pub error: Option<String>,
    /// The turn is stored; the conversation is being read back.
    pub done: Option<Done>,
    /// The canvas was opened for the artifact being written (so closing it is not undone by the next piece).
    pub canvas_opened: bool,
}

/// What the canvas shows of an artifact.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CanvasTab {
    Preview,
    Code,
}

/// The artifact open in the canvas beside the chat.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Canvas {
    pub lang: String,
    pub kind: sage_core::artifact::Kind,
    /// Every version of the artifact in the conversation, oldest first.
    pub versions: Vec<String>,
    /// The version shown.
    pub at: usize,
    /// The text, with the person's edits (they are not sent anywhere; "use in chat" quotes them).
    pub text: String,
    pub tab: CanvasTab,
}

/// A dialog over the page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Dialog {
    DeleteConversation {
        id: String,
        title: String,
    },
    DeleteFile {
        id: String,
        name: String,
    },
    /// A project about to be deleted with its chats and files.
    DeleteProject {
        id: String,
        name: String,
    },
    RenameConversation {
        id: String,
        title: String,
    },
    /// The instructions of a project, or (`None`) of the person.
    Instructions {
        project_id: Option<String>,
    },
    NewProject,
    /// The link of a conversation: make it, copy it, stop it.
    Share(String),
    /// All the person's links.
    Links,
    /// What Sage remembers.
    Memory,
    /// Several conversations about to be deleted.
    DeleteMany(Vec<String>),
}

/// What the screens read; the host's messages write it.
#[derive(Clone)]
pub(crate) struct State {
    pub models: Signal<Option<ModelsView>>,
    pub projects: Signal<Vec<Project>>,
    pub convs: Signal<Vec<ConversationItem>>,
    pub project_files: Signal<Vec<FileInfo>>,
    pub active: Signal<Active>,
    pub turn: Signal<Option<Turn>>,
    pub staged: Signal<Vec<FileInfo>>,
    pub editing: Signal<Option<String>>,
    pub dialog: Signal<Option<Dialog>>,
    /// The dot of the navigator the person last chose.
    pub dot: Signal<Option<String>>,
    pub model: Field,
    pub provider: Field,
    pub message: Field,
    /// The text of the message being edited.
    pub message_edit: Field,
    /// The text of the sidebar's search, and what the service found for it.
    pub search: Field,
    pub found: Signal<Option<(String, Vec<ConversationItem>)>>,
    /// The new title in the rename dialog.
    pub rename: Field,
    /// The artifact open in the canvas, and the text being edited in its code tab.
    pub canvas: Signal<Option<Canvas>>,
    pub canvas_text: Field,
    /// The person's instructions for all their chats, and the text being edited in the instructions dialog.
    pub user_instructions: Signal<String>,
    pub instructions: Field,
    /// The person's share links, what Sage remembers, and the text of the thing being added to it.
    pub shares: Signal<Vec<ShareInfo>>,
    pub memory: Signal<Option<MemoryView>>,
    pub memory_text: Field,
    /// What is ticked in the list being managed (chats, links or memories), and whether the sidebar is choosing chats.
    pub picked: Signal<Vec<String>>,
    pub selecting: Signal<bool>,
    pub now_ms: fn() -> i64,
    pub problem: Signal<Option<Problem>>,
    pub notice: Signal<Option<Notice>>,
    /// The server's address as a person outside the app opens it (the phone knows it; the browser's links are relative).
    pub origin: Signal<String>,
    /// The phone's frame: whether the person is signed in, why a sign-in failed, whether one is under way, and whether the
    /// list of chats is what is on screen.
    pub signed_in: Signal<bool>,
    pub sign_in_error: Signal<String>,
    pub signing: Signal<bool>,
    /// The number the phone is to be given while a phone sign-in waits; empty otherwise.
    pub phone_number: Signal<String>,
    /// The link the phone app opens on while a phone sign-in waits; empty otherwise.
    pub phone_link: Signal<String>,
    pub show_list: Signal<bool>,
}

impl State {
    fn new(now_ms: fn() -> i64) -> Self {
        Self {
            search: Field::new("search-input", ""),
            found: create_signal(None),
            rename: Field::new("rename-input", ""),
            canvas: create_signal(None),
            canvas_text: Field::new("canvas-text", ""),
            user_instructions: create_signal(String::new()),
            instructions: Field::new("instructions-input", ""),
            shares: create_signal(Vec::new()),
            memory: create_signal(None),
            memory_text: Field::new("memory-input", ""),
            picked: create_signal(Vec::new()),
            selecting: create_signal(false),
            now_ms,
            models: create_signal(None),
            projects: create_signal(Vec::new()),
            convs: create_signal(Vec::new()),
            project_files: create_signal(Vec::new()),
            active: create_signal(Active::default()),
            turn: create_signal(None),
            staged: create_signal(Vec::new()),
            editing: create_signal(None),
            dialog: create_signal(None),
            dot: create_signal(None),
            model: Field::new("model-select", ""),
            provider: Field::new("provider-select", ""),
            message: Field::new("chat-input", ""),
            message_edit: Field::new("edit-input", ""),
            problem: create_signal(None),
            notice: create_signal(None),
            origin: create_signal(String::new()),
            signed_in: create_signal(true),
            sign_in_error: create_signal(String::new()),
            signing: create_signal(false),
            phone_number: create_signal(String::new()),
            phone_link: create_signal(String::new()),
            show_list: create_signal(false),
        }
    }
}

/// Opens a block of an answer in the canvas: its versions are the blocks of its language through the conversation.
pub(crate) fn open_artifact(state: &State, artifact: sage_core::artifact::Artifact) {
    show_artifact(state, artifact, None);
}

/// Opens an artifact in the canvas on `tab` (the preview where there is one, unless said).
fn show_artifact(state: &State, artifact: sage_core::artifact::Artifact, tab: Option<CanvasTab>) {
    let mut versions = state
        .active
        .with_untracked(|a| sage_core::artifact::versions(&a.messages, &artifact.lang));
    let at = versions
        .iter()
        .rposition(|v| *v == artifact.code)
        .unwrap_or_else(|| {
            // The block of the answer being written is not stored yet.
            versions.push(artifact.code.clone());
            versions.len() - 1
        });
    state.canvas_text.set(&artifact.code);
    state.canvas.set(Some(Canvas {
        lang: artifact.lang,
        kind: artifact.kind,
        versions,
        at,
        text: artifact.code,
        tab: tab.unwrap_or_else(|| {
            if artifact.kind.has_preview() {
                CanvasTab::Preview
            } else {
                CanvasTab::Code
            }
        }),
    }));
}

/// While an answer is written: the artifact it is writing shows in the canvas as text, growing. The first time one appears the
/// canvas opens; if the person closes it, the rest of the answer does not open it again.
fn follow_artifact(state: &State) {
    let (answer, opened) = state.turn.with_untracked(|t| {
        t.as_ref().map_or((String::new(), true), |t| {
            (t.answer.clone(), t.canvas_opened)
        })
    });
    let Some(artifact) = sage_core::artifact::in_text(&answer).pop() else {
        return;
    };
    let open_here = state
        .canvas
        .with_untracked(|c| c.as_ref().map(|c| c.lang.clone()));
    if opened && open_here.as_deref() != Some(artifact.lang.as_str()) {
        return;
    }
    if !opened {
        state.turn.update(|t| {
            if let Some(t) = t {
                t.canvas_opened = true;
            }
        });
    }
    state.canvas_text.set(&artifact.code);
    let mut versions = state
        .active
        .with_untracked(|a| sage_core::artifact::versions(&a.messages, &artifact.lang));
    versions.push(artifact.code.clone());
    state.canvas.set(Some(Canvas {
        lang: artifact.lang,
        kind: artifact.kind,
        at: versions.len() - 1,
        versions,
        text: artifact.code,
        tab: CanvasTab::Code,
    }));
}

/// When an answer is stored: the canvas shows what it made or changed (a whole file, or an edit applied to the one before).
fn show_latest(state: &State) {
    let change = state
        .active
        .with_untracked(|a| sage_core::artifact::latest_change(&a.messages));
    let Some((lang, index)) = change else {
        return;
    };
    let (versions, kind) = state.active.with_untracked(|a| {
        (
            sage_core::artifact::versions(&a.messages, &lang),
            sage_core::artifact::in_text(
                &a.messages
                    .last()
                    .map(|m| m.content.clone())
                    .unwrap_or_default(),
            )
            .into_iter()
            .rev()
            .find(|x| x.lang == lang)
            .map(|x| x.kind),
        )
    });
    let Some(text) = versions.get(index).cloned() else {
        return;
    };
    // an edit has no block of its own: the kind is the one the canvas already shows for the language
    let kind = kind.or_else(|| {
        state
            .canvas
            .with_untracked(|c| c.as_ref().filter(|c| c.lang == lang).map(|c| c.kind))
            .or_else(|| sage_core::artifact::kind_of(&lang, &text))
    });
    let Some(kind) = kind else { return };
    state.canvas_text.set(&text);
    state.canvas.set(Some(Canvas {
        lang,
        kind,
        at: index,
        versions,
        text,
        tab: if kind.has_preview() {
            CanvasTab::Preview
        } else {
            CanvasTab::Code
        },
    }));
}

type Inbox = Rc<RefCell<Option<Rc<dyn Fn(Msg)>>>>;
type BackSlot = Rc<RefCell<Option<Rc<dyn Fn() -> bool>>>>;

/// Builds the app. The views are built when they are mounted.
#[must_use]
pub fn sage(requests: Rc<dyn Fn(Request)>, setup: Setup) -> Sage {
    let inbox: Inbox = Rc::default();
    let forward = Rc::clone(&inbox);
    let deliver: Rc<dyn Fn(Msg)> = Rc::new(move |m| {
        if let Some(f) = forward.borrow().clone() {
            f(m);
        }
    });
    let back_slot: BackSlot = Rc::default();
    let back: Rc<dyn Fn() -> bool> = {
        let slot = Rc::clone(&back_slot);
        Rc::new(move || {
            let back = slot.borrow().clone();
            back.is_some_and(|back| back())
        })
    };
    let view = View::lazy(move || shell(&requests, &setup, &inbox, &back_slot));
    Sage {
        view,
        deliver,
        back,
    }
}

/// The address of the chat for a conversation.
fn chat_url(base: &str, conversation: Option<&str>, project: Option<&str>) -> String {
    let mut query = Vec::new();
    if let Some(c) = conversation {
        query.push(format!("conversation_id={c}"));
    }
    if let Some(p) = project {
        query.push(format!("project_id={p}"));
    }
    if query.is_empty() {
        format!("{base}/ui/home")
    } else {
        format!("{base}/ui/home?{}", query.join("&"))
    }
}

pub(crate) fn conversation_url(base: &str, conv: &ConversationItem) -> String {
    chat_url(base, Some(&conv.id), conv.project_id.as_deref())
}

pub(crate) fn project_url(base: &str, project: &Project) -> String {
    chat_url(base, None, Some(&project.id))
}

pub(crate) fn new_chat_url(base: &str, project: Option<&str>) -> String {
    chat_url(base, None, project)
}

struct Ctx {
    mobile: bool,
    state: State,
    router: Router,
    base: String,
    ask: Rc<dyn Fn(Request)>,
}

#[allow(
    clippy::too_many_lines,
    reason = "one arm per message the host can send; each arm is short"
)]
fn receive(cx: &Ctx, m: Msg) {
    let state = &cx.state;
    match m {
        Msg::Models(view) => {
            if state.model.value_untracked().is_empty()
                || !view
                    .instances
                    .iter()
                    .any(|i| i.id == state.model.value_untracked())
            {
                state
                    .model
                    .set(view.instances.first().map_or("", |i| &i.id));
            }
            if state.provider.value_untracked().is_empty() {
                state.provider.set(&view.default_search_provider);
            }
            state.problem.set(None);
            state.models.set(Some(view));
        }
        Msg::Projects(list) => {
            state.problem.set(None);
            state.projects.set(list);
        }
        Msg::Conversations(list) => state.convs.set(list),
        Msg::ProjectFiles { project_id, files } => {
            if state
                .active
                .with_untracked(|a| a.project_id.as_deref() == Some(&project_id))
            {
                state.project_files.set(files);
            }
        }
        Msg::NewId(id) => state.active.update(|a| {
            if a.id.is_empty() {
                a.id = id;
                a.loaded = true;
            }
        }),
        Msg::Conversation(view) => conversation_read(cx, *view),
        Msg::NoConversation(id) => state.active.update(|a| {
            if a.id == id {
                a.loaded = true;
            }
        }),
        Msg::TurnStarted(id) => state.turn.update(|turn| {
            turn.get_or_insert_with(Turn::default).id = Some(id);
        }),
        Msg::Stream(event) => stream_event(cx, event),
        Msg::StreamEnded => state.turn.update(|turn| {
            if let Some(t) = turn
                && t.done.is_none()
                && t.error.is_none()
            {
                t.error = Some("ui_chat_stream_lost".to_string());
            }
        }),
        Msg::File(file) => {
            let replace = |list: &mut Vec<FileInfo>| {
                if let Some(slot) = list.iter_mut().find(|f| f.id == file.id) {
                    *slot = file.clone();
                }
            };
            state.staged.update(replace);
            state.project_files.update(replace);
        }
        Msg::FileGone(id) => {
            state.staged.update(|l| l.retain(|f| f.id != id));
            state.project_files.update(|l| l.retain(|f| f.id != id));
            state.dialog.set(None);
        }
        Msg::ConversationDeleted(id) => {
            state.dialog.set(None);
            state.picked.update(|p| p.retain(|t| *t != id));
            state.convs.update(|l| l.retain(|c| c.id != id));
            if state.active.with_untracked(|a| a.id == id) {
                cx.router.navigate(&new_chat_url(
                    &cx.base,
                    state
                        .active
                        .with_untracked(|a| a.project_id.clone())
                        .as_deref(),
                ));
            }
        }
        Msg::ProjectDeleted(id) => {
            state.dialog.set(None);
            let chats: Vec<String> = state.convs.with_untracked(|l| {
                l.iter()
                    .filter(|c| c.project_id.as_deref() == Some(id.as_str()))
                    .map(|c| c.id.clone())
                    .collect()
            });
            state
                .picked
                .update(|p| p.retain(|t| !chats.contains(t) && *t != id));
            state
                .convs
                .update(|l| l.retain(|c| c.project_id.as_deref() != Some(id.as_str())));
            state.projects.update(|l| l.retain(|p| p.id != id));
            state.project_files.set(Vec::new());
            let in_it = state
                .active
                .with_untracked(|a| a.project_id.as_deref() == Some(id.as_str()));
            if in_it {
                cx.router.navigate(&new_chat_url(&cx.base, None));
            }
        }
        Msg::Renamed(item) => {
            state.dialog.set(None);
            state.convs.update(|l| {
                if let Some(c) = l.iter_mut().find(|c| c.id == item.id) {
                    c.title.clone_from(&item.title);
                }
            });
        }
        Msg::Instructions(saved) => {
            state.dialog.set(None);
            state.user_instructions.set(saved.instructions);
        }
        Msg::ProjectUpdated(project) => {
            state.dialog.set(None);
            state.projects.update(|l| {
                if let Some(p) = l.iter_mut().find(|p| p.id == project.id) {
                    *p = project.clone();
                }
            });
        }
        Msg::Found { query, items } => {
            if state.search.value_untracked().trim() == query {
                state.found.set(Some((query, items)));
            }
        }
        Msg::Shares(list) => {
            state
                .picked
                .update(|p| p.retain(|t| list.iter().any(|s| &s.token == t)));
            state.shares.set(list);
        }
        Msg::Memory(view) => {
            state
                .picked
                .update(|p| p.retain(|t| view.items.iter().any(|m| &m.id == t)));
            state.memory_text.set("");
            state.memory.set(Some(view));
        }
        Msg::ProjectCreated(project) => {
            state.dialog.set(None);
            state.projects.update(|l| l.insert(0, project.clone()));
            cx.router.navigate(&project_url(&cx.base, &project));
        }
        Msg::Rejected(why) => {
            // A turn that was refused leaves no bubble waiting for an answer.
            state.turn.update(|turn| {
                if turn.as_ref().is_some_and(|t| t.done.is_none()) {
                    *turn = None;
                }
            });
            state.dialog.set(None);
            state.notice.set(Some(Notice::Err(why)));
        }
        Msg::Failed(why) => state.problem.set(Some(Problem::Failed(why))),
        Msg::SignedOut if cx.mobile => {
            state.signing.set(false);
            state.signed_in.set(false);
        }
        Msg::SignedOut => state.problem.set(Some(Problem::SignedOut)),
        Msg::PhoneNumber { number, link } => {
            state.phone_number.set(number);
            state.phone_link.set(link);
        }
        Msg::SignedIn => {
            state.signing.set(false);
            state.phone_number.set(String::new());
            state.phone_link.set(String::new());
            state.sign_in_error.set(String::new());
            state.problem.set(None);
            state.signed_in.set(true);
            // What the screens asked for before there was a session got no answer: ask again.
            (cx.ask)(Request::Sidebar);
            (cx.ask)(Request::Settings);
            (cx.ask)(Request::Models);
            let open = state.active.with_untracked(|a| a.id.clone());
            (cx.ask)(if open.is_empty() {
                Request::NewId
            } else {
                Request::Conversation(open)
            });
        }
        Msg::Attached(file) => state.staged.update(|l| l.push(file)),
        Msg::SignInFailed(why) => {
            state.signing.set(false);
            state.phone_number.set(String::new());
            state.phone_link.set(String::new());
            state.sign_in_error.set(why);
        }
    }
}

fn stream_event(cx: &Ctx, event: StreamEvent) {
    let state = &cx.state;
    let mut finished = None;
    let event_kind = match &event {
        StreamEvent::Delta(_) | StreamEvent::Replace(_) => 1,
        _ => 2,
    };
    state.turn.update(|turn| {
        let turn = turn.get_or_insert_with(Turn::default);
        match event {
            StreamEvent::Status(status) => turn.status = Some(status),
            StreamEvent::Delta(text) => {
                turn.status = None;
                turn.answer.push_str(&text);
            }
            StreamEvent::Replace(text) => {
                turn.status = None;
                turn.answer = text;
            }
            StreamEvent::Done(done) => {
                turn.status = None;
                finished = Some(done.conversation_id.clone());
                turn.done = Some(done);
            }
            StreamEvent::Failure(message) => {
                turn.status = None;
                turn.error = Some(message);
            }
        }
    });
    if event_kind == 1 {
        follow_artifact(state);
    }
    if let Some(conversation) = finished {
        (cx.ask)(Request::Conversation(conversation));
        (cx.ask)(Request::Sidebar);
        // The service writes a new conversation's title a moment after the answer: read the list again for it.
        for wait in [4000, 12000] {
            let ask = Rc::clone(&cx.ask);
            let _ = quench_ui::platform::after(wait, move || ask(Request::Sidebar));
        }
    }
}

fn conversation_read(cx: &Ctx, view: ConversationView) {
    let state = &cx.state;
    if state.active.with_untracked(|a| a.id != view.id) {
        return;
    }
    state.problem.set(None);
    let last_is_user = view.messages.last().is_some_and(MessageNode::is_user);
    let mut resume = false;
    let mut project_moved = None;
    state.active.update(|a| {
        if a.project_id != view.project_id {
            project_moved.clone_from(&view.project_id);
        }
        a.project_id.clone_from(&view.project_id);
        a.messages.clone_from(&view.messages);
        a.loaded = true;
        if !a.resumed {
            a.resumed = true;
            resume = last_is_user;
        }
    });
    if let Some(project) = project_moved {
        state.project_files.set(Vec::new());
        (cx.ask)(Request::ProjectFiles(project));
    }
    let turn_done = state
        .turn
        .with_untracked(|t| t.as_ref().is_some_and(|t| t.done.is_some()));
    if turn_done {
        state.turn.set(None);
        state.editing.set(None);
        show_latest(state);
        // A fresh chat gets its own address once it is stored, so a reload keeps it.
        let here = cx.router.location();
        if here.query_get("conversation_id").is_none() {
            cx.router.replace(&chat_url(
                &cx.base,
                Some(&view.id),
                view.project_id.as_deref(),
            ));
        }
    } else if resume && state.turn.with_untracked(Option::is_none) {
        (cx.ask)(Request::Resume(view.id));
    }
}

/// Asks again every `every_ms` while `again` says to, and until the screen that asked is gone.
fn poll(every_ms: u32, again: Rc<dyn Fn() -> bool>) {
    fn tick(every_ms: u32, again: Rc<dyn Fn() -> bool>, alive: Rc<Cell<bool>>) {
        let _ = quench_ui::platform::after(every_ms, move || {
            if alive.get() && again() {
                tick(every_ms, again, alive);
            }
        });
    }
    let alive = Rc::new(Cell::new(true));
    let gone = Rc::clone(&alive);
    on_cleanup(move || gone.set(false));
    tick(every_ms, again, alive);
}

/// What the address says about the chat, applied: another conversation or project resets the screen.
fn open_chat(cx: &Ctx, base_path: &str) {
    let here = cx.router.location();
    if here.path.trim_end_matches('/') != base_path {
        return;
    }
    let conversation = here.query_get("conversation_id");
    let project = here.query_get("project_id");
    let state = &cx.state;
    let current = state.active.get_untracked();
    let same = match &conversation {
        Some(id) => current.id == *id,
        // A new chat that is already on screen stays.
        None => {
            !current.id.is_empty()
                && current.loaded
                && current.messages.is_empty()
                && current.project_id == project
        }
    };
    if same {
        return;
    }
    (cx.ask)(Request::StopStream);
    batch(|| {
        state.turn.set(None);
        state.canvas.set(None);
        state.staged.set(Vec::new());
        state.editing.set(None);
        state.message.reset("");
        state.project_files.set(Vec::new());
        state.active.set(Active {
            id: conversation.clone().unwrap_or_default(),
            project_id: project.clone(),
            messages: Vec::new(),
            loaded: false,
            resumed: false,
        });
    });
    match conversation {
        Some(id) => (cx.ask)(Request::Conversation(id)),
        None => (cx.ask)(Request::NewId),
    }
    if let Some(p) = project {
        (cx.ask)(Request::ProjectFiles(p));
    }
}

#[allow(clippy::too_many_lines)]
fn shell(requests: &Rc<dyn Fn(Request)>, setup: &Setup, inbox: &Inbox, back: &BackSlot) -> View {
    let i18n = Rc::new(I18n::new(&LOCALES, &setup.language).expect("the translations parse"));
    let state = State::new(setup.now_ms);
    let router = Router::new(Rc::clone(&setup.history));
    router.provide();
    let base = setup.base.clone();
    if let Some(m) = &setup.mobile {
        state.signed_in.set(m.signed_in);
    }
    // A program that signs in by itself asks nothing of the service until it has a session: what the screens ask for on the way
    // up would only be refused (and could end a sign-in that is under way).
    let requests = &if setup.mobile.is_some() {
        let (asked, signed_in) = (Rc::clone(requests), state.signed_in.clone());
        let gated: Rc<dyn Fn(Request)> = Rc::new(move |request| {
            let own = matches!(
                request,
                Request::SignIn { .. }
                    | Request::PhoneSignIn { .. }
                    | Request::PhoneCancel
                    | Request::OpenLink(_)
                    | Request::SignOut
                    | Request::Language(_)
                    | Request::StopStream
                    | Request::Attach { .. }
                    | Request::Capture { .. }
                    | Request::ShareText(_)
                    | Request::ShareLink(_)
            );
            if own || signed_in.get_untracked() {
                asked(request);
            }
        });
        gated
    } else {
        Rc::clone(requests)
    };
    let cx = Rc::new(Ctx {
        mobile: setup.mobile.is_some(),
        state: state.clone(),
        router: router.clone(),
        base: base.clone(),
        ask: Rc::clone(requests),
    });

    {
        let cx = Rc::clone(&cx);
        *inbox.borrow_mut() = Some(Rc::new(move |m: Msg| receive(&cx, m)));
    }

    let env = Env {
        t: Rc::clone(&i18n),
        base: base.clone(),
        // Whatever the person does next, an old notice is no longer news.
        ask: {
            let (state, requests) = (state.clone(), Rc::clone(requests));
            Rc::new(move |request| {
                state.notice.set(None);
                requests(request);
            })
        },
        login: setup.login_url.clone(),
        mobile: setup.mobile.is_some(),
        open: {
            let state = state.clone();
            Rc::new(move |artifact| open_artifact(&state, artifact))
        },
    };

    if let Some(m) = &setup.mobile {
        state.origin.set(m.server.clone());
    }
    if setup.mobile.as_ref().is_none_or(|m| m.signed_in) {
        (env.ask)(Request::Sidebar);
        (env.ask)(Request::Settings);
    }

    let home = {
        let (env, state, cx) = (env.clone(), state.clone(), Rc::clone(&cx));
        move |_: &RouteContext| -> View {
            let path = format!("{}/ui/home", env.base);
            state.notice.set(None);
            (env.ask)(Request::Models);
            // The models gate the chat: until every default model runs, the initializing screen waits for them.
            {
                let (models, router, base) =
                    (state.models.clone(), cx.router.clone(), env.base.clone());
                create_effect(move || {
                    let ready = models.with(|m| m.as_ref().map(|m| m.ready));
                    if ready == Some(false) {
                        untrack(|| router.replace(&format!("{base}/ui/initializing")));
                    }
                });
            }
            {
                let (cx, path) = (Rc::clone(&cx), path);
                create_effect(move || {
                    // Following the address is what opens another conversation.
                    let _ = cx.router.location();
                    untrack(|| open_chat(&cx, &path));
                });
            }
            {
                let ask = Rc::clone(&env.ask);
                on_cleanup(move || ask(Request::StopStream));
            }
            let (env, state) = (env.clone(), state.clone());
            View::dynamic(move || screens::chat(&env, &state))
        }
    };
    let initializing = {
        let (env, state, cx) = (env.clone(), state.clone(), Rc::clone(&cx));
        move |_: &RouteContext| -> View {
            state.notice.set(None);
            (env.ask)(Request::Models);
            {
                let (ask, models) = (Rc::clone(&env.ask), state.models.clone());
                poll(
                    3000,
                    Rc::new(move || {
                        if models.with_untracked(|m| m.as_ref().is_some_and(|m| m.ready)) {
                            return false;
                        }
                        ask(Request::Models);
                        true
                    }),
                );
            }
            {
                let (models, router, base) =
                    (state.models.clone(), cx.router.clone(), env.base.clone());
                create_effect(move || {
                    if models.with(|m| m.as_ref().is_some_and(|m| m.ready)) {
                        untrack(|| router.replace(&format!("{base}/ui/home")));
                    }
                });
            }
            let (env, state) = (env.clone(), state.clone());
            View::dynamic(move || screens::initializing(&env, &state))
        }
    };

    let pages = Routes::new()
        .route(&format!("{base}/ui/home"), home.clone())
        .route(&format!("{base}/ui/home/"), home.clone())
        .route(&format!("{base}/ui"), home.clone())
        .route(&format!("{base}/ui/"), home)
        .route(&format!("{base}/ui/initializing"), initializing)
        .not_found({
            let env = env.clone();
            move |_| screens::not_found(&env)
        });

    let bar = forge_shell::Bar {
        brand: forge_shell::Brand {
            name: "Sage",
            icon: "eye",
        },
        image: Some(format!("{base}/ui/assets/favicon.png")),
        home: format!("{base}/ui/home"),
        spa: true,
        account: true,
        brand_in_bar: false,
        logout: format!("{base}/ui/logout"),
        on_logout: None,
        dashboard: true,
        languages: &CODES,
        on_language: {
            let requests = Rc::clone(requests);
            Rc::new(move |code| requests(Request::Language(code.to_string())))
        },
    };
    let top = {
        let (bar, i18n) = (bar.clone(), Rc::clone(&i18n));
        move || -> View { forge_shell::topbar(&bar, &i18n).into_view() }
    };
    let nav = screens::sidebar(&env, &state);

    let banner = screens::banner(&env, &state);
    let dialog = screens::dialogs(&env, &state);

    if let Some(m) = &setup.mobile {
        *back.borrow_mut() = Some(mobile::back(&state));
        let (shown_frame, shown_login) = (state.signed_in.clone(), state.signed_in.clone());
        // Both are mounted for good (their effects live with them); the one that is not wanted is hidden.
        return div()
            .class("sgm-host")
            .child(
                div()
                    .class("sgm-root")
                    .class_if("sgm-off", move || !shown_frame.get())
                    .child(mobile::frame(
                        &env,
                        &state,
                        &router,
                        nav,
                        banner,
                        pages.view(&router),
                    ))
                    .child(dialog),
            )
            .child(
                div()
                    .class("sgm-signin")
                    .class_if("sgm-off", move || shown_login.get())
                    .child(mobile::sign_in(&env, &state, m)),
            )
            .into_view();
    }

    div()
        .attr("id", "sage")
        .class("fui-app fui-client")
        .child(forge_shell::sidebar(&bar, vec![nav]))
        .child(
            div()
                .class("fui-client-col")
                .child(View::dynamic(top))
                .child(
                    main()
                        .class("sg-main")
                        .child(banner)
                        .child(pages.view(&router)),
                ),
        )
        .child(dialog)
        .into_view()
}
