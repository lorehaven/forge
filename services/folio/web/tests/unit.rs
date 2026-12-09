//! What the browser half adds to the app: where the service's prefix comes from, and what the stylesheet carries.

use folio_app::api::{base_of, segment};

#[quench_test::test]
fn the_prefix_is_whatever_comes_before_ui() {
    assert_eq!(base_of("/folio/ui"), "/folio");
    assert_eq!(base_of("/folio/ui/home"), "/folio");
    assert_eq!(base_of("/folio/ui/s/abc/cards"), "/folio");
    assert_eq!(base_of("/ui"), "");
    assert_eq!(base_of("/ui/s/abc"), "");
    assert_eq!(base_of("/a/b/ui/s/x"), "/a/b");
    assert_eq!(base_of("/elsewhere"), "");
}

#[quench_test::test]
fn path_segments_are_encoded() {
    assert_eq!(segment("abc-12"), "abc-12");
    assert_eq!(segment("a b/ł"), "a%20b%2F%C5%82");
}

#[quench_test::test]
fn the_page_carries_the_apps_own_rules() {
    let css = folio_web::stylesheet();
    assert!(css.contains(".fo-"));
    assert!(css.contains("var(--fui-"), "written on the forge tokens");
}

quench_test::main!();
