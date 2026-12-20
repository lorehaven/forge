use scriptorium_core::opf::spine;
use scriptorium_core::reader::{Locator, percent, span};

const PACKAGE: &str = r#"<package><manifest>
  <item id="cover" href="cover.xhtml" media-type="application/xhtml+xml"/>
  <item id="c1" href="text/ch%201.xhtml" media-type="application/xhtml+xml"/>
  <item id="c2" href="text/ch2.html" media-type="text/html"/>
  <item id="img" href="img/a.png" media-type="image/png"/>
  <item id="ncx" href="toc.ncx" media-type="application/x-dtbncx+xml"/>
 </manifest><spine toc="ncx"><itemref idref="cover"/><itemref idref="c1"/><itemref idref="img"/><itemref idref="c2"/><itemref idref="missing"/></spine></package>"#;

#[quench_test::test]
fn the_spine_is_the_html_pages_in_reading_order() {
    assert_eq!(
        spine(PACKAGE, "OEBPS/content.opf"),
        [
            "OEBPS/cover.xhtml",
            "OEBPS/text/ch 1.xhtml",
            "OEBPS/text/ch2.html"
        ]
    );
    assert_eq!(spine("", "content.opf"), Vec::<String>::new());
}

#[quench_test::test]
fn a_locator_round_trips_and_other_text_is_not_one() {
    let place = Locator {
        chapter: 3,
        at: 0.42,
    };
    assert_eq!(place.format(), "c:3:0.4200");
    assert_eq!(Locator::parse("c:3:0.4200"), Some(place));
    assert_eq!(Locator::parse("p:12"), None);
    assert_eq!(Locator::parse("c:3"), None);
    assert_eq!(Locator::parse("c:3:0.1:x"), None);
    assert_eq!(Locator::parse("c:x:0.1"), None);
    assert_eq!(Locator::parse("c:1:7").unwrap().at, 1.0);
    assert_eq!(Locator::parse("c:1:NaN"), None);
}

#[quench_test::test]
fn chapters_are_weighted_by_their_size() {
    let weights = [100, 300, 600];
    assert_eq!(span(0, &weights), (0.0, 10.0));
    assert_eq!(span(2, &weights), (40.0, 60.0));
    assert_eq!(span(9, &weights), (0.0, 0.0));
    assert_eq!(
        percent(
            Locator {
                chapter: 1,
                at: 0.5
            },
            &weights
        ),
        25
    );
    assert_eq!(
        percent(
            Locator {
                chapter: 2,
                at: 1.0
            },
            &weights
        ),
        100
    );
}

#[quench_test::test]
fn chapters_without_sizes_count_the_same() {
    assert_eq!(span(1, &[0, 0, 0, 0]), (25.0, 25.0));
    assert_eq!(
        percent(
            Locator {
                chapter: 0,
                at: 0.0
            },
            &[]
        ),
        0
    );
}
