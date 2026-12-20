use scriptorium_core::{BookQuery, encode};

fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
    list.iter()
        .map(|(a, b)| ((*a).to_string(), (*b).to_string()))
        .collect()
}

#[quench_test::test]
fn a_query_round_trips_through_its_address() {
    let query = BookQuery::from_pairs(&pairs(&[
        ("q", "dark paladin"),
        ("status", "reading"),
        ("page", "3"),
    ]));
    assert_eq!(query.to_query(), "q=dark%20paladin&status=reading&page=3");
}

#[quench_test::test]
fn the_first_page_and_empty_parts_are_not_written() {
    assert_eq!(
        BookQuery::from_pairs(&pairs(&[("page", "1"), ("author", " ")])).to_query(),
        ""
    );
    assert_eq!(
        BookQuery::from_pairs(&pairs(&[("page", "nonsense")])).page,
        1
    );
    assert_eq!(
        BookQuery::from_pairs(&pairs(&[("unknown", "x")])),
        BookQuery {
            page: 1,
            ..BookQuery::default()
        }
    );
}

#[quench_test::test]
fn changing_a_part_goes_back_to_the_first_page() {
    let query = BookQuery::from_pairs(&pairs(&[("author", "a1"), ("page", "4")]));
    let next = query.with("status", "read");
    assert_eq!(
        (next.page, next.status.as_str(), next.author.as_str()),
        (1, "read", "a1")
    );
}

#[quench_test::test]
fn text_is_percent_encoded_by_its_bytes() {
    assert_eq!(encode("Lúthien & co"), "L%C3%BAthien%20%26%20co");
}
