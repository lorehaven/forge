use gatehouse_service::catalog::PermissionCatalog;
use gatehouse_service::email::LoggingSender;
use gatehouse_service::realm::*;
use quench_auth::prelude::{Permissions, Role, SessionDb, User};
use quench_cache::CacheStore;
use quench_db::prelude::{Crud, Db};
use std::collections::BTreeSet;
use std::sync::Arc;

/// `GATEHOUSE_KEY_ENCRYPTION_KEY` is read (via `mfa`/`crypto`) by the MFA
/// paths; every module in this crate that needs it sets this exact same
/// value and never unsets it - see `crypto::TEST_KEY_MATERIAL`'s doc
/// comment for why that's the one convention safe under this crate's
/// single, parallel `--bin` test binary.
fn with_key() {
    quench_core::env::set(
        "GATEHOUSE_KEY_ENCRYPTION_KEY",
        gatehouse_service::test_support::TEST_KEY_MATERIAL,
    );
}

fn catalog(toml: &str) -> PermissionCatalog {
    let dir = std::env::temp_dir().join(format!(
        "realm-test-catalog-{}",
        quench_core::uuid::Uuid::new_v4()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("permissions.toml");
    std::fs::write(&path, toml).unwrap();
    let result = PermissionCatalog::load_from(&path.to_string_lossy()).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    result
}

fn default_catalog() -> PermissionCatalog {
    catalog(
        r#"
        [services.sage]
        actions = ["read", "write"]

        [templates.viewer]
        sage = ["read"]
        "#,
    )
}

async fn db() -> Db {
    Db::connect("").await.expect("in-memory db")
}

fn sessions() -> Arc<SessionDb> {
    SessionDb::init(CacheStore::in_memory())
}

/// `mfa::totp` is private to that module, so this rebuilds the same TOTP
/// object here to get a code `enable_mfa`/`authenticate_mfa` will accept -
/// same parameters `mfa.rs` uses (SHA1, 6 digits, 30s step, "Forge" issuer).
fn current_totp_code(secret: &str) -> String {
    quench_crypto::totp::Totp::from_base32(secret)
        .expect("valid base32 secret")
        .code_now()
}

async fn seed_user(db: &Db, username: &str, password: &str, roles: Vec<Role>) -> User {
    create(
        db,
        &default_catalog(),
        true,
        username,
        password,
        roles,
        Permissions::new(),
        None,
    )
    .await
    .expect("seed user")
}

// -- RealmError ----------------------------------------------------

#[quench_test::test]
fn every_realm_error_has_a_status_message_and_i18n_key() {
    let errors = [
        RealmError::NotFound,
        RealmError::UsernameEmpty,
        RealmError::PasswordEmpty,
        RealmError::AlreadyExists,
        RealmError::UnknownGrants(vec!["sage:delete-everything".to_string()]),
        RealmError::LastAdmin,
        RealmError::SelfDemote,
        RealmError::SelfDelete,
        RealmError::SelfDisable,
        RealmError::UnknownTemplate,
        RealmError::RolesRequireAdmin,
        RealmError::MfaCodeInvalid,
        RealmError::CurrentPasswordInvalid,
        RealmError::Internal,
    ];
    for error in errors {
        assert_ne!(error.message(), "");
        assert_ne!(error.i18n_key(), "");
        let _ = error.status();
    }
}

#[quench_test::test]
fn unknown_grants_message_lists_the_offending_grants() {
    let error = RealmError::UnknownGrants(vec!["sage:oops".to_string()]);
    assert!(error.message().contains("sage:oops"));
    assert_eq!(error.status(), quench_http::http::StatusCode::BAD_REQUEST);
}

// -- create ----------------------------------------------------------

#[quench_test::test]
async fn create_rejects_an_empty_username() {
    let db = db().await;
    let error = create(
        &db,
        &default_catalog(),
        true,
        "   ",
        "password",
        vec![],
        Permissions::new(),
        None,
    )
    .await
    .unwrap_err();
    assert!(matches!(error, RealmError::UsernameEmpty));
}

#[quench_test::test]
async fn create_rejects_an_empty_password() {
    let db = db().await;
    let error = create(
        &db,
        &default_catalog(),
        true,
        "alice",
        "",
        vec![],
        Permissions::new(),
        None,
    )
    .await
    .unwrap_err();
    assert!(matches!(error, RealmError::PasswordEmpty));
}

#[quench_test::test]
async fn create_rejects_a_wildcard_role_from_a_non_admin_actor() {
    let db = db().await;
    let error = create(
        &db,
        &default_catalog(),
        false,
        "alice",
        "password",
        vec![Role::Admin],
        Permissions::new(),
        None,
    )
    .await
    .unwrap_err();
    assert!(matches!(error, RealmError::RolesRequireAdmin));
}

#[quench_test::test]
async fn create_allows_a_wildcard_role_from_an_admin_actor() {
    let db = db().await;
    let created = create(
        &db,
        &default_catalog(),
        true,
        "alice",
        "password",
        vec![Role::Admin],
        Permissions::new(),
        None,
    )
    .await
    .expect("create");
    assert!(created.get_roles().contains(&Role::Admin));
}

#[quench_test::test]
async fn create_defaults_to_role_user_when_none_given() {
    let db = db().await;
    let created = create(
        &db,
        &default_catalog(),
        false,
        "alice",
        "password",
        vec![],
        Permissions::new(),
        None,
    )
    .await
    .expect("create");
    assert_eq!(created.get_roles(), vec![Role::User]);
}

#[quench_test::test]
async fn create_rejects_a_duplicate_username() {
    let db = db().await;
    seed_user(&db, "alice", "password", vec![]).await;

    let error = create(
        &db,
        &default_catalog(),
        true,
        "alice",
        "another-password",
        vec![],
        Permissions::new(),
        None,
    )
    .await
    .unwrap_err();
    assert!(matches!(error, RealmError::AlreadyExists));
}

#[quench_test::test]
async fn create_rejects_grants_the_catalog_does_not_recognize() {
    let db = db().await;
    let mut permissions = Permissions::new();
    permissions.insert("not-a-real-service".to_string(), BTreeSet::default());

    let error = create(
        &db,
        &default_catalog(),
        true,
        "alice",
        "password",
        vec![],
        permissions,
        None,
    )
    .await
    .unwrap_err();
    assert!(matches!(error, RealmError::UnknownGrants(_)));
}

// -- get / list --------------------------------------------------------

#[quench_test::test]
async fn get_returns_not_found_for_a_missing_user() {
    let db = db().await;
    let error = get(&db, "nobody").await.unwrap_err();
    assert!(matches!(error, RealmError::NotFound));
}

#[quench_test::test]
async fn list_returns_users_sorted_by_username() {
    let db = db().await;
    seed_user(&db, "zoe", "password", vec![]).await;
    seed_user(&db, "amy", "password", vec![]).await;

    let users = list(&db).await.expect("list");
    let names: Vec<&str> = users.iter().map(|u| u.username.as_str()).collect();
    assert_eq!(names, vec!["amy", "zoe"]);
}

// -- update --------------------------------------------------------

#[quench_test::test]
async fn update_rejects_self_demotion_from_admin() {
    let db = db().await;
    let sessions = sessions();
    seed_user(&db, "alice", "password", vec![Role::Admin]).await;

    let error = update(
        &db,
        &default_catalog(),
        &sessions,
        "alice",
        true,
        "alice",
        UserChanges {
            roles: Some(vec![Role::User]),
            ..UserChanges::default()
        },
    )
    .await
    .unwrap_err();
    assert!(matches!(error, RealmError::SelfDemote));
}

#[quench_test::test]
async fn update_rejects_demoting_the_last_admin() {
    let db = db().await;
    let sessions = sessions();
    seed_user(&db, "alice", "password", vec![Role::Admin]).await;

    let error = update(
        &db,
        &default_catalog(),
        &sessions,
        "someone-else",
        true,
        "alice",
        UserChanges {
            roles: Some(vec![Role::User]),
            ..UserChanges::default()
        },
    )
    .await
    .unwrap_err();
    assert!(matches!(error, RealmError::LastAdmin));
}

#[quench_test::test]
async fn update_allows_demoting_an_admin_when_another_admin_remains() {
    let db = db().await;
    let sessions = sessions();
    seed_user(&db, "alice", "password", vec![Role::Admin]).await;
    seed_user(&db, "bob", "password", vec![Role::Admin]).await;

    let updated = update(
        &db,
        &default_catalog(),
        &sessions,
        "someone-else",
        true,
        "alice",
        UserChanges {
            roles: Some(vec![Role::User]),
            ..UserChanges::default()
        },
    )
    .await
    .expect("update");
    assert_eq!(updated.get_roles(), vec![Role::User]);
}

#[quench_test::test]
async fn update_rejects_an_empty_password() {
    let db = db().await;
    let sessions = sessions();
    seed_user(&db, "alice", "password", vec![]).await;

    let error = update(
        &db,
        &default_catalog(),
        &sessions,
        "alice",
        false,
        "alice",
        UserChanges {
            password: Some(String::new()),
            ..UserChanges::default()
        },
    )
    .await
    .unwrap_err();
    assert!(matches!(error, RealmError::PasswordEmpty));
}

#[quench_test::test]
async fn update_changes_the_password_and_does_not_end_the_actors_own_session() {
    let db = db().await;
    let sessions = sessions();
    seed_user(&db, "alice", "password", vec![]).await;
    let (_, refresh_token) = sessions
        .create("alice", 3600)
        .await
        .expect("create session");

    let updated = update(
        &db,
        &default_catalog(),
        &sessions,
        "alice",
        false,
        "alice",
        UserChanges {
            password: Some("new-password".to_string()),
            ..UserChanges::default()
        },
    )
    .await
    .expect("update");
    assert!(updated.verify_password("new-password"));
    assert!(
        sessions
            .revoke_by_refresh_token(&refresh_token)
            .await
            .expect("revoke")
    );
}

#[quench_test::test]
async fn a_change_of_access_or_an_admins_edit_does_not_end_the_users_sessions() {
    let db = db().await;
    let sessions = sessions();
    seed_user(&db, "alice", "password", vec![]).await;
    sessions
        .create("alice", 3600)
        .await
        .expect("create session");

    update(
        &db,
        &default_catalog(),
        &sessions,
        "an-admin",
        true,
        "alice",
        UserChanges {
            permissions: Some(Permissions::new()),
            ..UserChanges::default()
        },
    )
    .await
    .expect("update");

    assert_eq!(
        sessions
            .sessions_for("alice")
            .await
            .expect("sessions")
            .len(),
        1,
        "the session goes on; its next renewal has the new access"
    );
}

#[quench_test::test]
async fn a_password_set_for_someone_else_ends_their_sessions() {
    let db = db().await;
    let sessions = sessions();
    seed_user(&db, "alice", "password", vec![]).await;
    sessions
        .create("alice", 3600)
        .await
        .expect("create session");

    update(
        &db,
        &default_catalog(),
        &sessions,
        "an-admin",
        true,
        "alice",
        UserChanges {
            password: Some("another-password".to_string()),
            ..UserChanges::default()
        },
    )
    .await
    .expect("update");

    assert_eq!(
        sessions.sessions_for("alice").await.expect("sessions"),
        [] as [String; 0]
    );
}

#[quench_test::test]
async fn update_rejects_unknown_grants() {
    let db = db().await;
    let sessions = sessions();
    seed_user(&db, "alice", "password", vec![]).await;
    let mut permissions = Permissions::new();
    permissions.insert("not-a-real-service".to_string(), BTreeSet::default());

    let error = update(
        &db,
        &default_catalog(),
        &sessions,
        "an-admin",
        true,
        "alice",
        UserChanges {
            permissions: Some(permissions),
            ..UserChanges::default()
        },
    )
    .await
    .unwrap_err();
    assert!(matches!(error, RealmError::UnknownGrants(_)));
}

/// A user left with a grant on a service the catalog has since dropped.
#[quench_test::test]
async fn update_keeps_a_grant_on_a_retired_service_but_adds_none() {
    let db = db().await;
    let sessions = sessions();
    seed_user(&db, "alice", "password", vec![]).await;
    let repo = db.repository::<User>();
    let mut alice = repo.read("alice").await.unwrap().unwrap();
    let mut held = Permissions::new();
    held.insert(
        "retired".to_string(),
        std::iter::once("read".to_string()).collect(),
    );
    alice.permissions = quench_serde::to_value(&held);
    repo.update(&alice).await.unwrap();

    let catalog = default_catalog();
    let save = |permissions: Permissions| {
        update(
            &db,
            &catalog,
            &sessions,
            "an-admin",
            true,
            "alice",
            UserChanges {
                permissions: Some(permissions),
                ..UserChanges::default()
            },
        )
    };

    // A known grant added next to the old one is saved, and the old one stays.
    let mut wanted = held.clone();
    wanted.insert(
        "sage".to_string(),
        std::iter::once("read".to_string()).collect(),
    );
    let updated = save(wanted.clone()).await.expect("update");
    assert_eq!(updated.get_permissions(), wanted);

    // More on the retired service is still refused, and named.
    wanted
        .get_mut("retired")
        .unwrap()
        .insert("write".to_string());
    let error = save(wanted).await.unwrap_err();
    assert!(
        matches!(&error, RealmError::UnknownGrants(grants) if grants == &["retired"]),
        "{error:?}"
    );

    // And it can be taken away.
    let updated = save(Permissions::new()).await.expect("update");
    assert!(updated.get_permissions().is_empty());
}

#[quench_test::test]
async fn update_updates_profile_fields() {
    let db = db().await;
    let sessions = sessions();
    seed_user(&db, "alice", "password", vec![]).await;

    let updated = update(
        &db,
        &default_catalog(),
        &sessions,
        "alice",
        false,
        "alice",
        UserChanges {
            display_name: Some("Alice A.".to_string()),
            title: Some("Engineer".to_string()),
            ..UserChanges::default()
        },
    )
    .await
    .expect("update");
    assert_eq!(updated.display_name.as_deref(), Some("Alice A."));
    assert_eq!(updated.title.as_deref(), Some("Engineer"));
}

// -- apply_template / register --------------------------------------

#[quench_test::test]
async fn apply_template_rejects_an_unknown_template() {
    let db = db().await;
    let sessions = sessions();
    seed_user(&db, "alice", "password", vec![]).await;

    let error = apply_template(
        &db,
        &default_catalog(),
        &sessions,
        "an-admin",
        "alice",
        "no-such-template",
    )
    .await
    .unwrap_err();
    assert!(matches!(error, RealmError::UnknownTemplate));
}

#[quench_test::test]
async fn apply_template_replaces_permissions_with_the_named_templates_grants() {
    let db = db().await;
    let sessions = sessions();
    seed_user(&db, "alice", "password", vec![]).await;

    let updated = apply_template(
        &db,
        &default_catalog(),
        &sessions,
        "an-admin",
        "alice",
        "viewer",
    )
    .await
    .expect("apply template");
    let permissions: Permissions =
        quench_serde::from_value(&updated.permissions).expect("permissions");
    assert!(permissions.contains_key("sage"));
}

#[quench_test::test]
async fn register_creates_an_ordinary_user_with_the_given_email() {
    let db = db().await;
    let user = register(
        &db,
        &default_catalog(),
        "alice",
        "password",
        "alice@example.test",
    )
    .await
    .expect("register");
    assert_eq!(user.get_roles(), vec![Role::User]);
    assert_eq!(user.email.as_deref(), Some("alice@example.test"));
}

// -- mark_email_verified / reset_password / delete --------------------

#[quench_test::test]
async fn mark_email_verified_stamps_the_verification_time() {
    let db = db().await;
    seed_user(&db, "alice", "password", vec![]).await;

    mark_email_verified(&db, "alice").await.expect("verify");

    let user = get(&db, "alice").await.expect("get");
    assert!(user.email_verified_at.is_some());
}

#[quench_test::test]
async fn reset_password_rejects_an_empty_password() {
    let db = db().await;
    let sessions = sessions();
    seed_user(&db, "alice", "password", vec![]).await;

    let error = reset_password(&db, &sessions, "alice", "")
        .await
        .unwrap_err();
    assert!(matches!(error, RealmError::PasswordEmpty));
}

#[quench_test::test]
async fn reset_password_changes_the_password_and_ends_every_session() {
    let db = db().await;
    let sessions = sessions();
    seed_user(&db, "alice", "password", vec![]).await;
    sessions
        .create("alice", 3600)
        .await
        .expect("create session");

    reset_password(&db, &sessions, "alice", "brand-new-password")
        .await
        .expect("reset");

    let user = get(&db, "alice").await.expect("get");
    assert!(user.verify_password("brand-new-password"));
    assert_eq!(
        sessions.sessions_for("alice").await.expect("sessions"),
        [] as [String; 0]
    );
}

#[quench_test::test]
async fn delete_rejects_deleting_yourself() {
    let db = db().await;
    let sessions = sessions();
    seed_user(&db, "alice", "password", vec![]).await;

    let error = delete(&db, &sessions, &LoggingSender, "alice", "alice")
        .await
        .unwrap_err();
    assert!(matches!(error, RealmError::SelfDelete));
}

#[quench_test::test]
async fn delete_rejects_deleting_the_last_admin() {
    let db = db().await;
    let sessions = sessions();
    seed_user(&db, "alice", "password", vec![Role::Admin]).await;

    let error = delete(&db, &sessions, &LoggingSender, "someone-else", "alice")
        .await
        .unwrap_err();
    assert!(matches!(error, RealmError::LastAdmin));
}

#[quench_test::test]
async fn delete_removes_the_user_and_ends_their_sessions() {
    let db = db().await;
    let sessions = sessions();
    seed_user(&db, "alice", "password", vec![]).await;
    sessions
        .create("alice", 3600)
        .await
        .expect("create session");

    delete(&db, &sessions, &LoggingSender, "an-admin", "alice")
        .await
        .expect("delete");

    assert!(matches!(
        get(&db, "alice").await.unwrap_err(),
        RealmError::NotFound
    ));
    assert_eq!(
        sessions.sessions_for("alice").await.expect("sessions"),
        [] as [String; 0]
    );
}

// -- authenticate ------------------------------------------------------

#[quench_test::test]
async fn authenticate_reports_not_found_for_an_unknown_user() {
    let db = db().await;
    let outcome = authenticate(&db, "nobody", "password")
        .await
        .expect("authenticate");
    assert!(matches!(outcome, AuthOutcome::NotFound));
}

#[quench_test::test]
async fn authenticate_succeeds_with_the_right_password() {
    let db = db().await;
    seed_user(&db, "alice", "correct-password", vec![]).await;

    let outcome = authenticate(&db, "alice", "correct-password")
        .await
        .expect("authenticate");
    assert!(matches!(outcome, AuthOutcome::Success(_)));
}

#[quench_test::test]
async fn authenticate_rejects_the_wrong_password() {
    let db = db().await;
    seed_user(&db, "alice", "correct-password", vec![]).await;

    let outcome = authenticate(&db, "alice", "wrong-password")
        .await
        .expect("authenticate");
    assert!(matches!(outcome, AuthOutcome::WrongPassword));
}

#[quench_test::test]
async fn authenticate_reports_disabled_accounts() {
    let db = db().await;
    seed_user(&db, "alice", "password", vec![]).await;
    set_disabled(&db, "alice", true).await.expect("disable");

    let outcome = authenticate(&db, "alice", "password")
        .await
        .expect("authenticate");
    assert!(matches!(outcome, AuthOutcome::Disabled));
}

#[quench_test::test]
async fn authenticate_requires_mfa_when_enabled() {
    with_key();
    let db = db().await;
    seed_user(&db, "alice", "password", vec![]).await;
    let (secret, _) = begin_mfa_enrollment("alice").expect("begin enrollment");
    let current = current_totp_code(&secret);
    enable_mfa(&db, "alice", &secret, &current)
        .await
        .expect("enable mfa");

    let outcome = authenticate(&db, "alice", "password")
        .await
        .expect("authenticate");
    assert!(matches!(outcome, AuthOutcome::MfaRequired { .. }));
}

// -- MFA enrollment / authenticate_mfa --------------------------------

#[quench_test::test]
async fn enable_mfa_rejects_a_wrong_code() {
    with_key();
    let db = db().await;
    seed_user(&db, "alice", "password", vec![]).await;
    let (secret, _) = begin_mfa_enrollment("alice").expect("begin enrollment");

    let error = enable_mfa(&db, "alice", &secret, "000000")
        .await
        .unwrap_err();
    assert!(matches!(error, RealmError::MfaCodeInvalid));
}

#[quench_test::test]
async fn disable_mfa_turns_it_back_off() {
    with_key();
    let db = db().await;
    seed_user(&db, "alice", "password", vec![]).await;

    disable_mfa(&db, "alice").await.expect("disable");
    let user = get(&db, "alice").await.expect("get");
    assert!(!user.mfa_enabled);
    assert!(user.mfa_secret.is_none());
}

#[quench_test::test]
async fn authenticate_mfa_rejects_an_invalid_pending_token() {
    let db = db().await;
    let outcome = authenticate_mfa(&db, "not-a-real-token", "123456")
        .await
        .expect("authenticate_mfa");
    assert!(matches!(outcome, AuthOutcome::WrongPassword));
}

// -- set_disabled / unlock ---------------------------------------------

#[quench_test::test]
async fn set_disabled_toggles_the_disabled_timestamp() {
    let db = db().await;
    seed_user(&db, "alice", "password", vec![]).await;

    let disabled = set_disabled(&db, "alice", true).await.expect("disable");
    assert!(disabled.disabled_at.is_some());

    let enabled = set_disabled(&db, "alice", false).await.expect("enable");
    assert!(enabled.disabled_at.is_none());
}

#[quench_test::test]
async fn unlock_clears_the_lockout_state() {
    let db = db().await;
    seed_user(&db, "alice", "password", vec![]).await;

    // Five wrong attempts trips the default lockout threshold.
    for _ in 0..5 {
        authenticate(&db, "alice", "wrong-password")
            .await
            .expect("authenticate");
    }
    let locked = get(&db, "alice").await.expect("get");
    assert!(locked.is_locked());

    let unlocked = unlock(&db, "alice").await.expect("unlock");
    assert!(!unlocked.is_locked());
    assert_eq!(unlocked.failed_login_attempts, 0);
}

// -- email verification gates login ---------------------------------

async fn seed_with_email(db: &Db, username: &str, roles: Vec<Role>, email: Option<&str>) -> User {
    create(
        db,
        &default_catalog(),
        true,
        username,
        "password",
        roles,
        Permissions::new(),
        email.map(str::to_string),
    )
    .await
    .expect("seed user")
}

#[quench_test::test]
async fn login_is_refused_until_the_address_on_file_is_verified() {
    let db = db().await;
    seed_with_email(&db, "alice", vec![], Some("alice@example.com")).await;

    let outcome = authenticate(&db, "alice", "password")
        .await
        .expect("authenticate");
    assert!(matches!(outcome, AuthOutcome::EmailUnverified));

    mark_email_verified(&db, "alice").await.expect("verify");
    let outcome = authenticate(&db, "alice", "password")
        .await
        .expect("authenticate");
    assert!(matches!(outcome, AuthOutcome::Success(_)));
}

#[quench_test::test]
async fn an_unverified_account_with_the_wrong_password_looks_like_any_wrong_password() {
    let db = db().await;
    seed_with_email(&db, "alice", vec![], Some("alice@example.com")).await;

    let outcome = authenticate(&db, "alice", "not-the-password")
        .await
        .expect("authenticate");
    assert!(matches!(outcome, AuthOutcome::WrongPassword));
}

#[quench_test::test]
async fn an_account_with_no_address_needs_no_verification() {
    let db = db().await;
    seed_with_email(&db, "alice", vec![], None).await;
    seed_with_email(&db, "bob", vec![], Some("   ")).await;

    for name in ["alice", "bob"] {
        let outcome = authenticate(&db, name, "password")
            .await
            .expect("authenticate");
        assert!(matches!(outcome, AuthOutcome::Success(_)), "{name}");
    }
}

#[quench_test::test]
async fn admin_and_service_accounts_are_exempt_from_verification() {
    let db = db().await;
    seed_with_email(&db, "root", vec![Role::Admin], Some("root@example.com")).await;
    seed_with_email(&db, "robot", vec![Role::Service], Some("robot@example.com")).await;

    for name in ["root", "robot"] {
        let outcome = authenticate(&db, name, "password")
            .await
            .expect("authenticate");
        assert!(matches!(outcome, AuthOutcome::Success(_)), "{name}");
    }
}

#[quench_test::test]
async fn verification_is_checked_before_asking_for_an_mfa_code() {
    with_key();
    let db = db().await;
    seed_with_email(&db, "alice", vec![], Some("alice@example.com")).await;
    let (secret, _) = begin_mfa_enrollment("alice").expect("begin enrollment");
    let current = current_totp_code(&secret);
    enable_mfa(&db, "alice", &secret, &current)
        .await
        .expect("enable mfa");

    let outcome = authenticate(&db, "alice", "password")
        .await
        .expect("authenticate");
    assert!(matches!(outcome, AuthOutcome::EmailUnverified));
}
