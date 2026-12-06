use sage_service::titles::clean_title;

#[quench_test::test]
fn a_title_loses_quotes_prefix_and_final_stop() {
    assert_eq!(
        clean_title("\"Fast 2 TB SSD\"").as_deref(),
        Some("Fast 2 TB SSD")
    );
    assert_eq!(
        clean_title("Title: Garden plans.").as_deref(),
        Some("Garden plans")
    );
    assert_eq!(
        clean_title("**Bielik vs Qwen**\nmore text").as_deref(),
        Some("Bielik vs Qwen")
    );
    assert_eq!(
        clean_title("„Dysk SSD 2 TB”").as_deref(),
        Some("Dysk SSD 2 TB")
    );
    assert_eq!(clean_title("  \n ").as_deref(), None);
    assert_eq!(clean_title("\"\"").as_deref(), None);
}

#[quench_test::test]
fn a_long_title_is_cut_with_an_ellipsis() {
    let long = "word ".repeat(30);
    let title = clean_title(&long).unwrap();
    assert!(title.ends_with("..."));
    assert!(title.chars().count() <= 63);
}
