//! Sage's wire model and the rules the browser client applies to it: no I/O, builds for the browser.

pub mod age;
pub mod artifact;
pub mod diagram;
pub mod draft;
pub mod export;
pub mod highlight;
pub mod html;
pub mod markdown;
pub mod model;
pub mod stream;

pub use age::{Age, age_of, date_of};
pub use draft::{
    DraftError, MessageDraft, ProjectDraft, human_bytes, parse_file, preview, upload_result,
};
pub use model::{
    ConversationItem, ConversationView, Created, DefaultModelState, EditBody, FileInfo, Ids,
    Instructions, MemoryItem, MemorySwitch, MemoryView, MessageNode, ModelOption, ModelsView,
    NewMemory, NewProject, Project, RegenerateBody, Removed, RenameBody, Resumed,
    SearchProviderOption, SendBody, ShareInfo, SharedChat, SharedMessage, Source, SwitchBody,
    TurnStarted,
};
pub use stream::{Done, Status, StreamEvent};
