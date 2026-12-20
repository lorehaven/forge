use scriptorium_core::device::{pick_format, valid_kind};

fn formats(list: &[&str]) -> Vec<String> {
    list.iter().map(|f| (*f).to_string()).collect()
}

#[quench_test::test]
fn only_known_kinds_are_devices() {
    assert!(valid_kind("eink") && valid_kind("phone") && valid_kind("tablet"));
    assert!(!valid_kind("toaster") && !valid_kind(""));
}

#[quench_test::test]
fn each_kind_gets_the_format_that_suits_it() {
    let all = formats(&["epub", "mobi", "pdf"]);
    assert_eq!(pick_format("eink", &all, None).as_deref(), Some("epub"));
    assert_eq!(pick_format("tablet", &all, None).as_deref(), Some("epub"));
    assert_eq!(
        pick_format("phone", &formats(&["pdf", "mobi"]), None).as_deref(),
        Some("pdf")
    );
    assert_eq!(
        pick_format("eink", &formats(&["azw3", "mobi"]), None).as_deref(),
        Some("mobi")
    );
}

#[quench_test::test]
fn a_format_asked_for_is_used_or_refused() {
    let all = formats(&["epub", "pdf"]);
    assert_eq!(
        pick_format("eink", &all, Some("pdf")).as_deref(),
        Some("pdf")
    );
    assert_eq!(pick_format("eink", &all, Some("mobi")), None);
    assert_eq!(pick_format("eink", &[], None), None);
    assert_eq!(
        pick_format("eink", &formats(&["djvu"]), None).as_deref(),
        Some("djvu")
    );
}
