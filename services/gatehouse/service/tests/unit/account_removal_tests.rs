//! Deleting an account takes the mailbox with it first, so that the next account of the same name cannot inherit it.

use gatehouse_service::catalog::PermissionCatalog;
use gatehouse_service::email::{Mail, Recipient, SendError, Sender};
use gatehouse_service::realm::{self, RealmError};
use quench_auth::domain::auth::Permissions;
use quench_auth::domain::session::SessionDb;
use quench_core::async_trait;
use quench_db::InMemoryDb;
use quench_db::prelude::Db;
use std::sync::Mutex;

#[derive(Default)]
struct Mailbox {
    fails: bool,
    removed: Mutex<Vec<String>>,
}

#[async_trait]
impl Sender for Mailbox {
    async fn send(&self, _: &Recipient<'_>, _: &Mail<'_>) -> Result<(), SendError> {
        Ok(())
    }

    async fn forget(&self, username: &str) -> Result<(), SendError> {
        if self.fails {
            return Err(SendError::transient("mailroom is down"));
        }
        self.removed.lock().unwrap().push(username.to_string());
        Ok(())
    }
}

async fn realm_with_dana() -> Db {
    let db = Db::InMemory(InMemoryDb::new());
    let catalog = PermissionCatalog::load_from("config/permissions.toml").unwrap();
    realm::create(
        &db,
        &catalog,
        true,
        "dana",
        "correct-horse",
        Vec::new(),
        Permissions::new(),
        None,
    )
    .await
    .unwrap();
    db
}

#[quench_test::test]
async fn deleting_an_account_removes_its_mailbox() {
    let db = realm_with_dana().await;
    let sessions = SessionDb::init(quench_cache::CacheStore::in_memory());
    let mail = Mailbox::default();

    realm::delete(&db, &sessions, &mail, "admin", "dana")
        .await
        .unwrap();

    assert_eq!(*mail.removed.lock().unwrap(), ["dana"]);
    assert!(matches!(
        realm::get(&db, "dana").await.unwrap_err(),
        RealmError::NotFound
    ));
}

#[quench_test::test]
async fn an_account_whose_mailbox_cannot_be_removed_is_kept() {
    let db = realm_with_dana().await;
    let sessions = SessionDb::init(quench_cache::CacheStore::in_memory());
    let mail = Mailbox {
        fails: true,
        ..Mailbox::default()
    };

    let err = realm::delete(&db, &sessions, &mail, "admin", "dana")
        .await
        .unwrap_err();

    assert!(matches!(err, RealmError::MailboxKept));
    assert!(realm::get(&db, "dana").await.is_ok());
}
