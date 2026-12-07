use pulley::service::task_command;
use std::path::Path;

#[quench_test::test]
fn the_scheduled_task_runs_the_daemon_without_a_window() {
    assert_eq!(
        task_command(Path::new(r"C:\Program Files\pulley\pulley.exe")),
        r#"conhost.exe --headless "C:\Program Files\pulley\pulley.exe" daemon"#
    );
}

#[quench_test::test]
fn the_windows_task_keeps_running_on_battery_without_a_time_limit() {
    let xml = pulley::service::task_xml(Path::new(r"C:\Users\me\.cargo\bin\pulley.exe"), r"PC\me");
    assert!(
        xml.contains("<StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>"),
        "{xml}"
    );
    assert!(
        xml.contains("<DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>"),
        "{xml}"
    );
    assert!(
        xml.contains("<ExecutionTimeLimit>PT0S</ExecutionTimeLimit>"),
        "{xml}"
    );
    assert!(xml.contains("<Count>5</Count>"), "{xml}");
    assert!(
        xml.contains("<LogonType>InteractiveToken</LogonType>"),
        "{xml}"
    );
    assert!(
        xml.contains("<RunLevel>LeastPrivilege</RunLevel>"),
        "no elevation: {xml}"
    );
    assert_eq!(
        xml.matches(r"<UserId>PC\me</UserId>").count(),
        2,
        "the trigger and the principal: {xml}"
    );
    assert!(
        xml.contains(
            r#"<Arguments>--headless "C:\Users\me\.cargo\bin\pulley.exe" daemon</Arguments>"#
        ),
        "{xml}"
    );
    assert!(xml.contains("<Command>conhost.exe</Command>"), "{xml}");
}

#[quench_test::test]
fn the_task_definition_escapes_what_xml_cannot_hold_and_is_utf16() {
    let xml = pulley::service::task_xml(Path::new(r"C:\R&D <x>\pulley.exe"), r"PC\o&o");
    assert!(xml.contains(r"C:\R&amp;D &lt;x&gt;\pulley.exe"), "{xml}");
    assert!(xml.contains(r"PC\o&amp;o"), "{xml}");
    let bytes = pulley::service::utf16_file("<a>é</a>");
    assert_eq!(&bytes[..2], &[0xFF, 0xFE], "byte order mark");
    assert_eq!(&bytes[2..6], &[b'<', 0, b'a', 0]);
    assert_eq!(bytes.len(), 2 + 2 * "<a>é</a>".chars().count());
}
