use folio_core::days::*;

#[quench_test::test]
fn days_convert_to_dates_and_back() {
    assert_eq!(day_of(1970, 1, 1), 0);
    assert_eq!(civil(day_of(2026, 12, 8)), (2026, 12, 8));
    assert_eq!(civil(day_of(2024, 2, 29)), (2024, 2, 29));
    assert_eq!(format_day(day_of(2026, 1, 5)), "2026-01-05");
    assert_eq!(parse_day("2026-12-08"), Some(day_of(2026, 12, 8)));
    for bad in [
        "2026-02-30",
        "26-12-08",
        "2026/12/08",
        "2026-13-01",
        "",
        "2026-12-08-1",
    ] {
        assert_eq!(parse_day(bad), None, "{bad}");
    }
    assert_eq!(weekday(day_of(2026, 12, 7)), 0, "a Monday");
    assert_eq!(weekday(day_of(2026, 12, 13)), 6, "a Sunday");
}
