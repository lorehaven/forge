use scriptorium_core::opf::{Meta, parse, resolve, rootfile, unescape};

const CALIBRE: &str = r#"<?xml version="1.0"?>
<package xmlns="http://www.idpf.org/2007/opf" version="2.0">
 <metadata xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:opf="http://www.idpf.org/2007/opf">
  <dc:title>Solo &amp; Duet</dc:title>
  <dc:creator opf:role="aut">Vasily Mahanenko</dc:creator>
  <dc:creator opf:role="trl">Someone Else</dc:creator>
  <dc:language>en</dc:language>
  <meta name="calibre:series" content="Solo"/>
  <meta name="calibre:series_index" content="2.0"/>
  <meta name="cover" content="cover-img"/>
 </metadata>
 <manifest>
  <item id="ncx" href="toc.ncx" media-type="application/x-dtbncx+xml"/>
  <item id="cover-img" href="images/My%20Cover.jpg" media-type="image/jpeg"/>
 </manifest>
</package>"#;

const EPUB3: &str = r##"<package xmlns="http://www.idpf.org/2007/opf" version="3.0"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
  <dc:title id="t">The Selected</dc:title>
  <dc:creator id="c">Vasily Mahanenko</dc:creator>
  <meta property="belongs-to-collection" id="s1">The Selected</meta>
  <meta refines="#s1" property="collection-type">series</meta>
  <meta refines="#s1" property="group-position">4</meta>
 </metadata><manifest><item id="x" href="c.png" media-type="image/png" properties="cover-image"/></manifest></package>"##;

#[quench_test::test]
fn a_calibre_package_gives_title_authors_series_and_cover() {
    let meta = parse(CALIBRE);
    assert_eq!(meta.title.as_deref(), Some("Solo & Duet"));
    assert_eq!(meta.authors, ["Vasily Mahanenko"]);
    assert_eq!(meta.language.as_deref(), Some("en"));
    assert_eq!(
        (meta.series.as_deref(), meta.series_index),
        (Some("Solo"), Some(2))
    );
    assert_eq!(meta.cover.as_deref(), Some("images/My%20Cover.jpg"));
}

#[quench_test::test]
fn an_epub3_package_names_its_series_by_collection() {
    let meta = parse(EPUB3);
    assert_eq!(
        (meta.series.as_deref(), meta.series_index),
        (Some("The Selected"), Some(4))
    );
    assert_eq!(meta.cover.as_deref(), Some("c.png"));
}

#[quench_test::test]
fn a_half_number_is_not_an_index_and_nothing_is_not_a_crash() {
    let meta = parse(
        r#"<metadata><meta name="calibre:series" content="X"/><meta name="calibre:series_index" content="1.5"/></metadata>"#,
    );
    assert_eq!(
        (meta.series.as_deref(), meta.series_index),
        (Some("X"), None)
    );
    assert_eq!(parse(""), Meta::default());
    assert_eq!(parse("<<<&&&").title, None);
}

#[quench_test::test]
fn the_package_file_is_found_through_the_container() {
    let container = r#"<container><rootfiles><rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#;
    assert_eq!(rootfile(container).as_deref(), Some("OEBPS/content.opf"));
    assert_eq!(rootfile("<container/>"), None);
}

#[quench_test::test]
fn manifest_paths_are_resolved_against_the_package() {
    assert_eq!(
        resolve("OEBPS/content.opf", "images/My%20Cover.jpg"),
        "OEBPS/images/My Cover.jpg"
    );
    assert_eq!(resolve("content.opf", "c.png"), "c.png");
    assert_eq!(resolve("a/b/content.opf", "../c.png#x"), "a/c.png");
}

#[quench_test::test]
fn entities_are_decoded_and_stray_ampersands_kept() {
    assert_eq!(
        unescape("Tom &amp; Jerry &#233; &#xE9; &bogus; &"),
        "Tom & Jerry é é &bogus; &"
    );
}
