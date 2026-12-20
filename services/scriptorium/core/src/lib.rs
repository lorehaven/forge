//! What Scriptorium's API says and how the books folder is read: the model and the path rules. No I/O.

pub mod device;
pub mod library;
pub mod model;
pub mod offline;
pub mod opf;
pub mod reader;

pub use library::{Entry, File, Person, group, person};
pub use model::{
    Book, BookDevice, BookPage, BookQuery, Device, DeviceDetail, Facet, Holding, Me, NewDevice,
    Progress, QueueBook, ReaderInfo, STATUSES, SetProgress, Status, SyncHolding, SyncReply,
    SyncRequest, Wanted, encode,
};
