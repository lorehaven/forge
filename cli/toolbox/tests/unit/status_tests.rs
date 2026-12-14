use forge_toolbox::{
    ActionRequest, PlannedAction, action_request, build_status, check_exit_code,
    format_toolbox_note, planned_action, run_selected_action, spinner_frames, statuses_json,
};
use quench_core::version::Version;

fn v(s: &str) -> Version {
    Version::parse(s).unwrap()
}

#[quench_test::test]
fn build_status_not_installed_but_installable() {
    let status = build_status("anvil", "anvil", None, Ok(Some(v("1.2.0"))));
    assert!(status.installable);
    assert!(!status.updatable);
    assert!(status.error.is_none());
    assert_eq!(status.latest_version, Some(v("1.2.0")));
}

#[quench_test::test]
fn build_status_installed_and_updatable() {
    let status = build_status("anvil", "anvil", Some(v("1.0.0")), Ok(Some(v("1.2.0"))));
    assert!(status.installable);
    assert!(status.updatable);
}

#[quench_test::test]
fn build_status_installed_and_up_to_date() {
    let status = build_status("anvil", "anvil", Some(v("1.2.0")), Ok(Some(v("1.2.0"))));
    assert!(status.installable);
    assert!(!status.updatable);
}

#[quench_test::test]
fn build_status_installed_ahead_of_registry_is_not_updatable() {
    // e.g. installed from a git source newer than what's published.
    let status = build_status("anvil", "anvil", Some(v("2.0.0")), Ok(Some(v("1.2.0"))));
    assert!(!status.updatable);
}

#[quench_test::test]
fn build_status_not_in_registry_is_not_installable() {
    let status = build_status("mystery", "mystery", None, Ok(None));
    assert!(!status.installable);
    assert!(!status.updatable);
    assert!(status.error.is_none());
}

#[quench_test::test]
fn build_status_lookup_failure_surfaces_as_error_and_disables_actions() {
    let status = build_status(
        "anvil",
        "anvil",
        Some(v("1.0.0")),
        Err(quench_core::err!("registry unreachable")),
    );
    assert!(!status.installable);
    assert!(!status.updatable);
    assert_eq!(status.error.as_deref(), Some("registry unreachable"));
    // installed_version is preserved even when the lookup fails.
    assert_eq!(status.installed_version, Some(v("1.0.0")));
}

#[quench_test::test]
fn action_request_mirrors_status_fields() {
    let status = build_status("anvil", "anvil", Some(v("1.0.0")), Ok(Some(v("1.2.0"))));
    let req = action_request(&status);
    assert_eq!(req.package, "anvil");
    assert!(req.installable);
    assert!(req.installed);
    assert!(req.updatable);
}

#[quench_test::test]
fn planned_action_is_none_when_not_installable() {
    let status = build_status("mystery", "mystery", None, Ok(None));
    let req = action_request(&status);
    assert_eq!(planned_action(&req), None);
}

#[quench_test::test]
fn planned_action_is_install_when_missing_and_installable() {
    let status = build_status("anvil", "anvil", None, Ok(Some(v("1.0.0"))));
    let req = action_request(&status);
    assert_eq!(planned_action(&req), Some(PlannedAction::Install));
}

#[quench_test::test]
fn planned_action_is_update_when_updatable() {
    let status = build_status("anvil", "anvil", Some(v("1.0.0")), Ok(Some(v("1.2.0"))));
    let req = action_request(&status);
    assert_eq!(planned_action(&req), Some(PlannedAction::Update));
}

#[quench_test::test]
fn planned_action_is_none_when_up_to_date() {
    let status = build_status("anvil", "anvil", Some(v("1.2.0")), Ok(Some(v("1.2.0"))));
    let req = action_request(&status);
    assert_eq!(planned_action(&req), None);
}

#[quench_test::test]
fn format_toolbox_note_update_available() {
    let note = format_toolbox_note(Some(v("0.1.0")), Some(v("0.1.5")));
    assert!(note.contains("update available"));
    assert!(note.contains("0.1.0"));
    assert!(note.contains("0.1.5"));
}

#[quench_test::test]
fn format_toolbox_note_up_to_date() {
    let note = format_toolbox_note(Some(v("0.1.5")), Some(v("0.1.5")));
    assert_eq!(note, "note: forge-toolbox is up to date");
}

#[quench_test::test]
fn format_toolbox_note_not_installed() {
    let note = format_toolbox_note(None, Some(v("0.1.5")));
    assert_eq!(note, "note: forge-toolbox is not installed (latest 0.1.5)");
}

#[quench_test::test]
fn format_toolbox_note_unknown_latest() {
    let note = format_toolbox_note(Some(v("0.1.5")), None);
    assert_eq!(
        note,
        "note: could not determine latest forge-toolbox version from registry"
    );
}

#[quench_test::test]
fn format_toolbox_note_nothing_known() {
    let note = format_toolbox_note(None, None);
    assert_eq!(
        note,
        "note: could not determine latest forge-toolbox version from registry"
    );
}

#[quench_test::test]
fn run_selected_action_refuses_when_not_installable() {
    let req = ActionRequest {
        package: "mystery".to_string(),
        installable: false,
        installed: false,
        updatable: false,
    };
    let message = run_selected_action(&req).unwrap();
    assert!(message.contains("mystery"));
    assert!(message.contains("not installable"));
}

#[quench_test::test]
fn run_selected_action_short_circuits_when_already_up_to_date() {
    let req = ActionRequest {
        package: "anvil".to_string(),
        installable: true,
        installed: true,
        updatable: false,
    };
    let message = run_selected_action(&req).unwrap();
    assert_eq!(message, "anvil is already up to date");
}

#[quench_test::test]
fn spinner_frames_cycle_through_ten_glyphs() {
    let frames = spinner_frames();
    assert_eq!(frames.len(), 10);
    assert_eq!(frames[0], "⠋");
}

#[quench_test::test]
fn plan_self_update_installs_a_newer_version() {
    use forge_toolbox::{SelfUpdate, plan_self_update};
    assert_eq!(
        plan_self_update(Some(&v("0.1.0")), Some(&v("0.2.0"))),
        SelfUpdate::Install(v("0.2.0"))
    );
    assert_eq!(
        plan_self_update(None, Some(&v("0.2.0"))),
        SelfUpdate::Install(v("0.2.0"))
    );
}

#[quench_test::test]
fn plan_self_update_leaves_a_current_or_newer_install_alone() {
    use forge_toolbox::{SelfUpdate, plan_self_update};
    assert_eq!(
        plan_self_update(Some(&v("0.2.0")), Some(&v("0.2.0"))),
        SelfUpdate::UpToDate(v("0.2.0"))
    );
    assert_eq!(
        plan_self_update(Some(&v("0.3.0")), Some(&v("0.2.0"))),
        SelfUpdate::UpToDate(v("0.3.0"))
    );
}

#[quench_test::test]
fn plan_self_update_needs_the_registry_to_have_toolbox() {
    use forge_toolbox::{SelfUpdate, plan_self_update};
    assert_eq!(
        plan_self_update(Some(&v("0.1.0")), None),
        SelfUpdate::NotPublished
    );
}

#[quench_test::test]
fn self_update_command_force_installs_toolbox_from_the_registry() {
    let cmd = forge_toolbox::self_update_command();
    let args: Vec<_> = cmd
        .get_args()
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    assert_eq!(
        args,
        ["install", "forge-toolbox", "--registry", "ennor", "--force"]
    );
}

#[quench_test::test]
fn check_exit_code_puts_an_unknown_above_an_update() {
    let version = |text: &str| Some(Version::parse(text).unwrap());
    let current = build_status("a", "a", version("1.0.0"), Ok(version("1.0.0")));
    let behind = build_status("b", "b", version("1.0.0"), Ok(version("1.1.0")));
    let absent = build_status("c", "c", None, Ok(version("1.0.0")));
    let unknown = build_status("d", "d", None, Err(quench_core::err!("offline")));

    assert_eq!(check_exit_code(&[current.clone(), absent]), 0);
    assert_eq!(check_exit_code(&[current.clone(), behind.clone()]), 1);
    assert_eq!(check_exit_code(&[current, behind.clone(), unknown]), 2);

    let table = statuses_json(&[behind]);
    assert_eq!(table[0]["installed"], "1.0.0");
    assert_eq!(table[0]["latest"], "1.1.0");
    assert_eq!(table[0]["status"], "Update available");
}
