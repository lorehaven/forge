use scriptorium_core::lookup::{looks_like_writer, same_person, same_title, words};
use scriptorium_core::{opf, person};

#[quench_test::test]
fn words_fold_accents_and_drop_punctuation() {
    assert_eq!(
        words("Łukasz  Górnicki, Dworzanin Polski!"),
        ["lukasz", "gornicki", "dworzanin", "polski"]
    );
    assert_eq!(words("---"), Vec::<String>::new());
}

#[quench_test::test]
fn a_title_matches_whole_or_with_a_subtitle() {
    assert!(same_title("Dune", "Dune"));
    assert!(same_title("The Kite Runner", "Kite Runner"));
    assert!(same_title("Dune", "Dune: Deluxe Edition"));
    assert!(same_title("Solo", "Solo - A Cultivation Novel"));
    assert!(same_title("Solo", "Solo (Book 1)"));
    assert!(!same_title("Dune", "Dune Messiah"));
    assert!(!same_title("Dune", "Children of Dune"));
    assert!(!same_title("", ""));
}

#[quench_test::test]
fn a_person_matches_by_surname_and_the_first_letter_of_the_given_name() {
    let king = person("King, Stephen");
    assert!(same_person(&king, "Stephen King"));
    assert!(same_person(&king, "Stephen Edwin King"));
    assert!(same_person(&king, "S. King"));
    assert!(!same_person(&king, "Owen King"));
    assert!(!same_person(&king, "Stephen Kingsley"));
    let aronson = person("Aronson E.");
    assert!(same_person(&aronson, "Elliot Aronson"));
    assert!(!same_person(&aronson, "Joshua Aronson"));
    let mononym = person("Homer");
    assert!(same_person(&mononym, "Homer"));
    assert!(!same_person(&person(""), "Anyone"));
}

#[quench_test::test]
fn a_description_tells_a_writer_from_a_place() {
    assert!(looks_like_writer("American author and horror novelist"));
    assert!(looks_like_writer("Polish psychologist"));
    assert!(!looks_like_writer(
        "Village in Lower Silesian Voivodeship, Poland"
    ));
    assert!(!looks_like_writer(""));
}

#[quench_test::test]
fn an_isbn_is_taken_in_the_forms_books_write_it() {
    assert_eq!(
        opf::isbn("978-0-14-143951-8").as_deref(),
        Some("9780141439518")
    );
    assert_eq!(
        opf::isbn("urn:isbn:9780141439518").as_deref(),
        Some("9780141439518")
    );
    assert_eq!(opf::isbn("ISBN 0141439513").as_deref(), Some("0141439513"));
    assert_eq!(opf::isbn("0-306-40615-2").as_deref(), Some("0306406152"));
    assert_eq!(opf::isbn("080442957X").as_deref(), Some("080442957X"));
    // A wrong check digit, a wrong length, and things that are not ISBNs (a UUID, a URL).
    assert_eq!(opf::isbn("9780141439519"), None);
    assert_eq!(opf::isbn("12345"), None);
    assert_eq!(
        opf::isbn("urn:uuid:0b5c1c5c-8f33-4c0e-9d27-3b1f0a2f6e11"),
        None
    );
    assert_eq!(opf::isbn("https://example.org/book"), None);
    assert_eq!(opf::isbn("9770141439518"), None);
}

#[quench_test::test]
fn the_package_file_gives_the_first_valid_isbn() {
    let xml = r#"<package><metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
        <dc:identifier id="id">urn:uuid:0b5c1c5c-8f33-4c0e-9d27-3b1f0a2f6e11</dc:identifier>
        <dc:identifier>urn:isbn:9780141439518</dc:identifier>
        <dc:title>Emma</dc:title></metadata></package>"#;
    assert_eq!(opf::parse(xml).isbn.as_deref(), Some("9780141439518"));
}
