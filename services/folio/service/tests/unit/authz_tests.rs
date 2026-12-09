//! Who may look and who may change: see `services/folio/service/src/routers/api/authz.rs`.

use folio_service::routers::api::authz::Access;
use quench_auth::domain::jwt::Claims;

fn access(scope: &str) -> Access {
    Access::new(
        Some(Claims::for_audiences(
            "alice".to_string(),
            vec!["folio".to_string()],
            scope.to_string(),
            None,
            3600,
        )),
        true,
    )
}

#[quench_test::test]
fn reading_looks_and_changes_nothing() {
    let a = access("folio:read");
    assert!(a.can_read() && !a.can_write());
    assert_eq!(a.who(), "alice");
}

#[quench_test::test]
fn writing_includes_reading() {
    let a = access("folio:write");
    assert!(a.can_read() && a.can_write());
}

#[quench_test::test]
fn another_services_grant_opens_nothing() {
    let a = access("genevia:write");
    assert!(!a.can_read() && !a.can_write());
}

#[quench_test::test]
fn nobody_is_refused_when_checks_are_on() {
    let a = Access::new(None, true);
    assert!(!a.can_read() && !a.can_write());
}

#[quench_test::test]
fn in_development_everybody_is_dev_and_may_do_everything() {
    let a = Access::new(None, false);
    assert!(a.can_read() && a.can_write());
    assert_eq!(a.who(), "dev");
}
