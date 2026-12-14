pub mod download;
pub mod metadata;
pub mod publish;
pub mod unyank;
pub mod yank;

pub fn register_routes() {
    download::register_routes();
    metadata::register_routes();
    publish::register_routes();
    unyank::register_routes();
    yank::register_routes();
}
