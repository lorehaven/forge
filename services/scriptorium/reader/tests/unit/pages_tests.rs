use scriptorium_reader::epub::{image_size, parse, parse_styled};
use scriptorium_reader::{Align, Block, Item, Kind, Page, Screen, page_at, paginate, position};

/// Every character half as wide as the size.
#[allow(clippy::cast_precision_loss)]
fn measure(text: &str, size: f32, _bold: bool) -> f32 {
    text.chars().count() as f32 * size / 2.0
}

const SCREEN: Screen = Screen {
    width: 102.0,
    height: 60.0,
    size: 10.0,
};

fn lines(page: &Page) -> Vec<String> {
    page.items
        .iter()
        .filter_map(|i| match i {
            Item::Line(line) => Some(line.spans.iter().map(|s| s.text.as_str()).collect()),
            _ => None,
        })
        .collect()
}

#[quench_test::test]
fn a_page_of_a_chapter_is_read_as_blocks() {
    let blocks = parse(
        "<html><head><title/></head><body><h1>One</h1><p>Some <i>slanted</i>\n  text.</p><hr/>\
         <div><img src=\"../img/a.png\"/></div></body></html>",
        "OEBPS/text/c1.xhtml",
    );
    assert_eq!(blocks.len(), 4);
    let Block::Text { kind, runs, .. } = &blocks[1] else {
        panic!("a paragraph");
    };
    assert_eq!(*kind, Kind::Paragraph);
    let said: Vec<(&str, bool)> = runs.iter().map(|r| (r.text.as_str(), r.italic)).collect();
    assert_eq!(
        said,
        [("Some ", false), ("slanted", true), (" text.", false)]
    );
    assert_eq!(blocks[2], Block::Rule);
    assert_eq!(blocks[3], Block::Image("OEBPS/img/a.png".into()));
}

#[quench_test::test]
fn lines_break_between_words_and_pages_fill_up() {
    // 20 characters to a line of 100 px; 15 px a line, so four lines to a page.
    let text = "aaaa bbbb cccc dddd eeee ffff ".repeat(5);
    let blocks = parse(&format!("<body><p>{text}</p></body>"), "c.xhtml");
    let pages = paginate(&blocks, SCREEN, &measure, |_| None);
    assert!(pages.len() > 1);
    assert_eq!(lines(&pages[0])[0], "aaaa bbbb cccc dddd");
    assert_eq!(lines(&pages[0]).len(), 4);
    let all: Vec<String> = pages.iter().flat_map(lines).collect();
    assert_eq!(all.join(" "), text.trim());
}

#[quench_test::test]
fn the_styles_of_the_book_are_followed() {
    let css = ".body{text-align:justify} .t{text-indent:0;margin:1em 0 0}
        .big{font-size:1.5em;line-height:1.2} .bold{font-weight:bold} .italic{font-style:italic} .no{display:none}";
    let blocks = parse_styled(
        "<body class=\"body\"><p class=\"t\"><span class=\"big\"><span class=\"bold\">Title</span></span></p>\
         <p class=\"t\">aaaa <span class=\"italic\">bbbb</span> cccc dddd eeee ffff</p><p class=\"no\">gone</p></body>",
        "c.xhtml",
        css,
    );
    assert_eq!(blocks.len(), 2);
    let Block::Text { runs, style, .. } = &blocks[0] else {
        panic!("a title");
    };
    assert!(runs[0].bold);
    assert!((style.scale - 1.5).abs() < 0.01 && (style.before - 1.0).abs() < 0.01);
    assert_eq!(style.indent, Some(0.0));
    let Block::Text { runs, style, .. } = &blocks[1] else {
        panic!("a paragraph");
    };
    assert_eq!(style.align, Align::Justify);
    assert!(runs[1].italic && !runs[0].italic);
    let screen = Screen {
        height: 500.0,
        ..SCREEN
    };
    let pages = paginate(&blocks, screen, &measure, |_| None);
    let aligns: Vec<Align> = pages[0]
        .items
        .iter()
        .filter_map(|i| match i {
            Item::Line(line) => Some(line.align),
            _ => None,
        })
        .collect();
    // A line that is its block's last is not stretched: the one-line title, and the end of the paragraph.
    assert_eq!(aligns, [Align::Start, Align::Justify, Align::Start]);
}

#[quench_test::test]
fn a_word_wider_than_the_line_is_cut() {
    let blocks = parse(
        &format!("<body><p>{}</p></body>", "x".repeat(50)),
        "c.xhtml",
    );
    let pages = paginate(&blocks, SCREEN, &measure, |_| None);
    let all: String = pages.iter().flat_map(lines).collect();
    assert_eq!(all, "x".repeat(50));
    assert!(lines(&pages[0]).iter().all(|l| l.len() <= 20));
}

#[quench_test::test]
fn a_place_comes_back_to_the_same_page() {
    let blocks = parse(
        &format!("<body><p>{}</p></body>", "word ".repeat(400)),
        "c.xhtml",
    );
    let pages = paginate(&blocks, SCREEN, &measure, |_| None);
    for index in 0..pages.len() {
        // As the place is stored: four decimals.
        let kept: f32 = format!("{:.4}", position(&pages, index)).parse().unwrap();
        assert_eq!(page_at(&pages, kept), index);
    }
    assert_eq!(page_at(&pages, 0.0), 0);
    assert_eq!(page_at(&pages, 1.0), pages.len() - 1);
}

#[quench_test::test]
fn a_picture_fits_the_screen_and_an_empty_chapter_is_one_page() {
    let blocks = [Block::Image("a.png".into())];
    let pages = paginate(&blocks, SCREEN, &measure, |_| Some((1000, 2000)));
    assert_eq!(
        pages[0].items,
        [Item::Image {
            name: "a.png".into(),
            width: 30.0,
            height: 60.0
        }]
    );
    assert_eq!(paginate(&[], SCREEN, &measure, |_| None).len(), 1);
}

#[quench_test::test]
fn the_size_of_a_picture_is_read_from_its_header() {
    let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
    png.extend([0, 0, 2, 0, 0, 0, 1, 0]);
    assert_eq!(image_size(&png), Some((512, 256)));
    let jpeg = [
        0xFF, 0xD8, 0xFF, 0xE0, 0, 4, 0, 0, 0xFF, 0xC0, 0, 11, 8, 1, 0, 2, 0,
    ];
    assert_eq!(image_size(&jpeg), Some((512, 256)));
    assert_eq!(image_size(b"nothing"), None);
}
