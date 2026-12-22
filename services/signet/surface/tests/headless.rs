//! What the phone keeps, and what a status code means to the person.
#![allow(clippy::unwrap_used)]

use phone_signin_wire::Link;
use signet_core::begin_enrolment;
use signet_surface::{Outcome, Store, answered, enrolled};

fn dir(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("signet-test-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

#[quench_test::test]
fn the_phone_remembers_its_account_and_can_forget_it() {
    let store = Store::at(dir("store"));
    assert!(store.load().is_none());
    let link = Link::Enrol {
        origin: "https://gate.test".into(),
        prefix: "/gatehouse".into(),
        code: "c1".into(),
    }
    .to_url();
    let device = begin_enrolment(&link)
        .unwrap()
        .finish("d1", "Pixel", "alice", "sealed")
        .unwrap();
    store.save(&device);
    assert_eq!(store.load().unwrap(), device);
    store.forget();
    assert!(store.load().is_none());
}

#[quench_test::test]
fn a_file_that_does_not_read_is_no_phone() {
    let d = dir("broken");
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join("device.json"), "{not json").unwrap();
    assert!(Store::at(d).load().is_none());
}

#[quench_test::test]
fn the_key_is_stored_sealed_and_the_file_is_private() {
    let d = dir("private");
    let store = Store::at(d.clone());
    let link = Link::Enrol {
        origin: "https://gate.test".into(),
        prefix: String::new(),
        code: "c1".into(),
    }
    .to_url();
    let e = begin_enrolment(&link).unwrap();
    let seed = e.seed.clone();
    store.save(&e.finish("d1", "Pixel", "alice", "sealed").unwrap());
    let text = std::fs::read_to_string(d.join("device.json")).unwrap();
    assert!(!text.contains(&seed), "the seed is not in the file");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(d.join("device.json"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o077, 0, "{mode:o}");
    }
}

#[quench_test::test]
fn each_answer_of_the_server_is_told_plainly() {
    assert!(matches!(answered(204, true), Outcome::Done(t) if t.key == "m_approved"));
    assert!(matches!(answered(204, false), Outcome::Done(t) if t.key == "m_refused"));
    for (status, key) in [
        (409, "m_wrong_number"),
        (404, "m_expired"),
        (403, "m_not_allowed"),
        (401, "m_bad_signature"),
        (429, "m_too_many"),
        (500, "m_answer_failed"),
    ] {
        assert!(
            matches!(answered(status, true), Outcome::Failed(t) if t.key == key),
            "{status}"
        );
    }
    assert!(matches!(enrolled(201), Outcome::Done(_)));
    for status in [400, 401, 404, 409, 429, 500] {
        assert!(matches!(enrolled(status), Outcome::Failed(_)), "{status}");
    }
}

#[quench_test::test]
fn the_sealed_vault_is_kept_privately_and_nothing_is_there_at_first() {
    let d = std::env::temp_dir().join(format!("signet-vault-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    let store = Store::at(&d);
    assert!(store.load_vault().is_none());
    store.save_vault("sealed-blob\n");
    assert_eq!(store.load_vault().as_deref(), Some("sealed-blob"));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(d.join("vault.sealed"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o077, 0, "{mode:o}");
    }
    // The device and the vault do not touch each other.
    assert!(store.load().is_none());
    std::fs::write(d.join("vault.sealed"), "  \n").unwrap();
    assert!(store.load_vault().is_none(), "an empty file is no vault");
}

#[quench_test::test]
fn each_refused_account_is_told_plainly() {
    use signet_core::otp::OtpRefusal::{BadName, BadSecret, BadSetting, Full, NotALink, NotTotp};
    use signet_surface::refused;
    assert_eq!(refused(NotALink), "m_not_otp_link");
    assert_eq!(refused(NotTotp), "m_not_otp_link");
    assert_eq!(refused(BadName), "m_bad_account");
    assert_eq!(refused(BadSecret), "m_bad_secret");
    assert_eq!(refused(BadSetting), "m_bad_setting");
    assert_eq!(refused(Full), "m_vault_full");
}

quench_test::main!();
