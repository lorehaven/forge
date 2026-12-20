use scriptorium_core::{group, person};

fn paths(list: &[&str]) -> Vec<String> {
    list.iter().map(|p| (*p).to_string()).collect()
}

#[quench_test::test]
fn names_are_read_in_every_way_the_shelves_write_them() {
    let p = person("Cheek, Jason");
    assert_eq!(
        (p.name.as_str(), p.sort.as_str()),
        ("Jason Cheek", "Cheek, Jason")
    );
    let p = person("J.R.R. Tolkien");
    assert_eq!(
        (p.name.as_str(), p.sort.as_str()),
        ("J.R.R. Tolkien", "Tolkien, J.R.R.")
    );
    let p = person("Aronson E.");
    assert_eq!(
        (p.name.as_str(), p.sort.as_str()),
        ("E. Aronson", "Aronson, E.")
    );
    assert_eq!(person("Plato").sort, "Plato");
}

#[quench_test::test]
fn two_spellings_of_one_person_share_a_key() {
    assert_eq!(
        person("Manning, Michael G").key(),
        person("Manning, Michael G.").key()
    );
    assert_ne!(
        person("Manning, Michael G").key(),
        person("Cheek, Jason").key()
    );
}

#[quench_test::test]
fn three_formats_of_a_series_book_are_one_book() {
    let dir = "ebooks/Cheek, Jason/The World/01 - First Login (2018)";
    let name = "Cheek, Jason - The World 01 - First Login (2018)";
    let books = group(&paths(&[
        &format!("{dir}/{name}.pdf"),
        &format!("{dir}/{name}.epub"),
        &format!("{dir}/{name}.mobi"),
    ]));
    assert_eq!(books.len(), 1);
    let book = &books[0];
    assert_eq!(book.title, "First Login");
    assert_eq!(book.series.as_deref(), Some("The World"));
    assert_eq!(book.series_index, Some(1));
    assert_eq!(book.year, Some(2018));
    assert_eq!(book.collection, "ebooks");
    assert_eq!(book.authors[0].name, "Jason Cheek");
    let formats: Vec<_> = book.files.iter().map(|f| f.format.as_str()).collect();
    assert_eq!(formats, ["epub", "mobi", "pdf"]);
}

#[quench_test::test]
fn a_book_without_a_series_has_no_number() {
    let books = group(&paths(&[
        "ebooks/Hosseini, Khaled/The Kite Runner (2009)/Hosseini, Khaled - The Kite Runner (2009).epub",
    ]));
    assert_eq!(books[0].title, "The Kite Runner");
    assert_eq!(books[0].series, None);
    assert_eq!(books[0].year, Some(2009));
}

#[quench_test::test]
fn a_book_in_a_series_without_a_number_keeps_the_series() {
    let books = group(&paths(&[
        "ebooks/Mahanenko, Vasily/The Way of the Shaman/The Hour of Pain (2017)/Mahanenko, Vasily - The Way of the Shaman - The Hour of Pain (2017).epub",
    ]));
    assert_eq!(books[0].title, "The Hour of Pain");
    assert_eq!(books[0].series.as_deref(), Some("The Way of the Shaman"));
    assert_eq!(books[0].series_index, None);
}

#[quench_test::test]
fn co_authors_come_from_the_file_name_and_are_not_repeated() {
    let dir = "ebooks/Mahanenko, Vasily/Earth Release/01 - Earth Release (2025)";
    let books = group(&paths(&[&format!(
        "{dir}/Mahanenko, Vasily & Koshcheev, Vladimir - Earth Release 01 - Earth Release (2025).epub"
    )]));
    let names: Vec<_> = books[0].authors.iter().map(|a| a.name.as_str()).collect();
    assert_eq!(names, ["Vasily Mahanenko", "Vladimir Koshcheev"]);

    let dir = "ebooks/Cheek, Jason/The World/04 - Helping A Friend (2019)";
    let books = group(&paths(&[&format!(
        "{dir}/Cheek, Jason & Cheek, Jason - The World 04 - Helping A Friend (2019).epub"
    )]));
    assert_eq!(books[0].authors.len(), 1);
}

#[quench_test::test]
fn lazylibrarian_files_get_their_title_and_sidecars() {
    let dir = "lazylibrarian/J.R.R. Tolkien/The Silmarillion";
    let books = group(&paths(&[
        &format!("{dir}/The Silmarillion - J.R.R. Tolkien.epub"),
        &format!("{dir}/The Silmarillion - J.R.R. Tolkien.jpg"),
        &format!("{dir}/The Silmarillion - J.R.R. Tolkien.opf"),
        &format!("{dir}/The Silmarillion (Illustrated Edition) - J.R.R. Tolkien.epub"),
    ]));
    assert_eq!(books.len(), 2);
    let plain = books.iter().find(|b| b.cover.is_some()).unwrap();
    assert_eq!(plain.title, "The Silmarillion");
    assert!(plain.opf.is_some());
    assert_eq!(plain.collection, "lazylibrarian");
    assert_eq!(plain.authors[0].sort, "Tolkien, J.R.R.");
    let illustrated = books.iter().find(|b| b.cover.is_none()).unwrap();
    assert_eq!(illustrated.title, "The Silmarillion (Illustrated Edition)");
}

#[quench_test::test]
fn a_flat_shelf_reads_the_author_before_the_dash() {
    let books = group(&paths(&[
        "psychology/Aronson E. - Człowiek istota społeczna. Wydanie nowe.pdf",
    ]));
    assert_eq!(books[0].authors[0].name, "E. Aronson");
    assert_eq!(books[0].title, "Człowiek istota społeczna. Wydanie nowe");
    assert_eq!(books[0].collection, "psychology");
}

#[quench_test::test]
fn files_that_are_not_books_are_left_out() {
    let books = group(&paths(&[
        "ebooks/A/B/notes.txt",
        "ebooks/A/B/cover.jpg",
        "loose.epub",
    ]));
    assert_eq!(books, []);
}

#[quench_test::test]
fn a_name_is_kept_in_its_parts() {
    let p = person("Cheek, Jason");
    assert_eq!((p.given.as_str(), p.surname.as_str()), ("Jason", "Cheek"));
    let p = person("J.R.R. Tolkien");
    assert_eq!(
        (p.given.as_str(), p.surname.as_str()),
        ("J.R.R.", "Tolkien")
    );
    let p = person("Aronson E.");
    assert_eq!((p.given.as_str(), p.surname.as_str()), ("E.", "Aronson"));
    let p = person("Plato");
    assert_eq!((p.given.as_str(), p.surname.as_str()), ("", "Plato"));
    let p = person("Michael G. Manning");
    assert_eq!(
        (p.given.as_str(), p.surname.as_str()),
        ("Michael G.", "Manning")
    );
}

#[quench_test::test]
fn a_name_typed_in_parts_is_shown_surname_first() {
    let p = scriptorium_core::Person::from_parts("  Ursula  K. ", "Le Guin");
    assert_eq!(
        (
            p.name.as_str(),
            p.sort.as_str(),
            p.given.as_str(),
            p.surname.as_str()
        ),
        (
            "Ursula K. Le Guin",
            "Le Guin, Ursula K.",
            "Ursula K.",
            "Le Guin"
        )
    );
    let p = scriptorium_core::Person::from_parts("", "Homer");
    assert_eq!(
        (p.name.as_str(), p.sort.as_str(), p.given.as_str()),
        ("Homer", "Homer", "")
    );
}
