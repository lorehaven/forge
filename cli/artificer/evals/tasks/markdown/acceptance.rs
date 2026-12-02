use markdown::to_html;

#[test]
fn headings_and_paragraphs() {
    assert_eq!(to_html("# Title"), "<h1>Title</h1>");
    assert_eq!(to_html("###### Deep"), "<h6>Deep</h6>");
    assert_eq!(to_html("#NoSpace"), "<p>#NoSpace</p>");
    assert_eq!(to_html("one\ntwo\n\nthree"), "<p>one two</p>\n<p>three</p>");
    assert_eq!(to_html(""), "");
    assert_eq!(to_html("# A\n\ntext"), "<h1>A</h1>\n<p>text</p>");
}

#[test]
fn lists() {
    assert_eq!(to_html("- a\n- b"), "<ul><li>a</li><li>b</li></ul>");
    assert_eq!(to_html("intro\n\n- x\n\nafter"), "<p>intro</p>\n<ul><li>x</li></ul>\n<p>after</p>");
    assert_eq!(to_html("- **bold** item"), "<ul><li><strong>bold</strong> item</li></ul>");
}

#[test]
fn inline_formatting() {
    assert_eq!(to_html("a **b** and *c* and `d`"), "<p>a <strong>b</strong> and <em>c</em> and <code>d</code></p>");
    assert_eq!(to_html("see [the docs](http://x.org/a)"), "<p>see <a href=\"http://x.org/a\">the docs</a></p>");
    assert_eq!(to_html("`*not italic*`"), "<p><code>*not italic*</code></p>");
    assert_eq!(to_html("## Use `foo` *now*"), "<h2>Use <code>foo</code> <em>now</em></h2>");
}

#[test]
fn escaping() {
    assert_eq!(to_html("1 < 2 & 3 > 2"), "<p>1 &lt; 2 &amp; 3 &gt; 2</p>");
    assert_eq!(to_html("`a<b`"), "<p><code>a&lt;b</code></p>");
}

#[test]
fn code_blocks() {
    assert_eq!(to_html("```\nlet a = 1;\n```"), "<pre><code>let a = 1;</code></pre>");
    assert_eq!(to_html("before\n\n```\n# not a heading\n\n- not a list\n```\n\nafter"), "<p>before</p>\n<pre><code># not a heading\n\n- not a list</code></pre>\n<p>after</p>");
    assert_eq!(to_html("```\nx < y\n```"), "<pre><code>x &lt; y</code></pre>");
    assert_eq!(to_html("```\nunclosed"), "<pre><code>unclosed</code></pre>");
}
