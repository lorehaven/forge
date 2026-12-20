use scriptorium_service::domain::epub::{
    Tracker, content_type, entry, load, page, policy, servable,
};

fn tracker() -> Tracker {
    Tracker {
        api: "/scriptorium/api/v1".into(),
        script: "/scriptorium/ui/assets/reader.js".into(),
        book: "b\"1".into(),
        chapter: 2,
        chapters: 5,
        base: 40.0,
        span: 20.0,
        at: 0.25,
        previous: "/p?x=1&y=2".into(),
        next: String::new(),
    }
}

#[quench_test::test]
fn the_tracker_goes_before_the_end_of_the_body_and_the_style_before_the_end_of_the_head() {
    let out = page(
        "<html><head><title>T</title></head><body><p>Hi</p></body></html>",
        &tracker(),
    );
    let style = out.find("<style>").unwrap();
    assert!(out.find("</head>").unwrap() > style);
    let script = out
        .find("<script src=\"/scriptorium/ui/assets/reader.js\"")
        .unwrap();
    assert!(script > out.find("<p>Hi</p>").unwrap());
    assert!(script < out.find("</body>").unwrap());
    assert!(out.contains("data-chapter=\"2\"") && out.contains("data-chapters=\"5\""));
    assert!(
        out.contains("data-base=\"40.000\"")
            && out.contains("data-span=\"20.000\"")
            && out.contains("data-at=\"0.2500\"")
    );
}

#[quench_test::test]
fn what_goes_into_the_script_tag_is_escaped() {
    let out = page("<body></body>", &tracker());
    assert!(out.contains("data-book=\"b&quot;1\""), "{out}");
    assert!(out.contains("data-previous=\"/p?x=1&amp;y=2\""), "{out}");
    assert!(out.contains("data-next=\"\""));
}

#[quench_test::test]
fn a_page_without_head_or_body_still_gets_both() {
    let out = page("<p>bare</p>", &tracker());
    assert!(out.starts_with("<meta name=\"viewport\""));
    assert!(out.ends_with("></script>"));
    let upper = page("<HTML><HEAD></HEAD><BODY>x</BODY></HTML>", &tracker());
    assert!(upper.find("<script").unwrap() < upper.find("</BODY>").unwrap());
}

#[quench_test::test]
fn only_the_trackers_script_may_run() {
    let rules = policy("/s/ui/assets/reader.js");
    assert!(rules.contains("default-src 'none'"));
    assert!(rules.contains("script-src /s/ui/assets/reader.js;"));
    assert!(!rules.contains("unsafe-eval") && !rules.contains("script-src 'unsafe-inline'"));
}

#[quench_test::test]
fn scripts_and_climbing_paths_are_never_served() {
    assert!(servable("OEBPS/ch1.xhtml") && servable("OEBPS/img/a.png"));
    assert!(!servable("OEBPS/app.js") && !servable("x/APP.JS") && !servable("a/b.mjs"));
    assert!(
        !servable("../etc/passwd") && !servable("a/../../b") && !servable("a//b") && !servable("")
    );
    assert_eq!(content_type("a/B.XHTML"), "text/html; charset=utf-8");
    assert_eq!(content_type("a.unknown"), "application/octet-stream");
}

fn book(path: &std::path::Path) {
    let mut zip = quench_archive::zip::Writer::new();
    zip.add("mimetype", b"application/epub+zip").unwrap();
    zip.add(
        "META-INF/container.xml",
        br#"<container><rootfiles><rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#,
    )
    .unwrap();
    zip.add(
        "OEBPS/content.opf",
        br#"<package><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>Tiny</dc:title></metadata>
<manifest><item id="a" href="a.xhtml" media-type="application/xhtml+xml"/><item id="b" href="b.xhtml" media-type="application/xhtml+xml"/></manifest>
<spine><itemref idref="a"/><itemref idref="b"/></spine></package>"#,
    )
    .unwrap();
    zip.add("OEBPS/a.xhtml", b"<html><body>aaaa</body></html>")
        .unwrap();
    zip.add("OEBPS/b.xhtml", &[b'b'; 300]).unwrap();
    std::fs::write(path, zip.finish().unwrap()).unwrap();
}

#[quench_test::test]
fn a_book_gives_its_chapters_with_their_sizes_and_its_files() {
    let path = std::env::temp_dir().join(format!("scriptorium-unit-{}.epub", std::process::id()));
    book(&path);
    let package = load(&path).expect("a package");
    assert_eq!(package.title, "Tiny");
    assert_eq!(package.chapters, ["OEBPS/a.xhtml", "OEBPS/b.xhtml"]);
    assert_eq!(package.weights, [30, 300]);
    assert_eq!(
        entry(&path, "OEBPS/a.xhtml").unwrap(),
        b"<html><body>aaaa</body></html>"
    );
    assert!(entry(&path, "OEBPS/none.xhtml").is_none());
    assert!(load(std::path::Path::new("/no/such/book.epub")).is_none());
    std::fs::remove_file(path).unwrap();
}
