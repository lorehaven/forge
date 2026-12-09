use std::fmt::Write as _;

use folio_core::text::*;

#[quench_test::test]
fn words_are_lower_case_and_split_on_anything_that_is_not_a_letter() {
    assert_eq!(
        words("The Krebs-cycle, 1937!"),
        ["the", "krebs", "cycle", "1937"]
    );
    assert_eq!(words("Zażółć gęślą"), ["zażółć", "gęślą"]);
}

#[quench_test::test]
fn support_is_the_share_of_the_claims_words_the_source_has() {
    let source =
        "Mitochondria produce ATP through oxidative phosphorylation in the inner membrane.";
    assert!(support("Mitochondria produce ATP", source) > 0.99);
    assert!(support("Ribosomes assemble proteins", source) < 0.1);
    let half = support("Mitochondria produce proteins", source);
    assert!((0.3..0.7).contains(&half), "{half}");
    // A claim of only short words says nothing that needs backing.
    assert!((support("it is", source) - 1.0).abs() < f32::EPSILON);
}

#[quench_test::test]
fn a_reworded_claim_is_still_backed_by_a_stem() {
    assert!(support("producing energy", "The cell produces energy from sugar") > 0.99);
}

#[quench_test::test]
fn keys_ignore_case_and_punctuation() {
    assert_eq!(key("What is ATP?"), key("what is  atp"));
}

#[quench_test::test]
fn clip_cuts_with_an_ellipsis() {
    assert_eq!(clip("short", 10), "short");
    assert_eq!(clip("abcdefghij", 5), "abcd…");
    assert_eq!(clip("  padded  ", 20), "padded");
}

#[quench_test::test]
fn slugs_are_ascii_and_never_empty() {
    assert_eq!(slug("Biologia – Zeszyt 2"), "biologia-zeszyt-2");
    assert_eq!(slug("Łódź"), "lodz");
    assert_eq!(slug("***"), "set");
}

#[quench_test::test]
fn the_json_object_is_found_inside_chatter_and_fences() {
    assert_eq!(
        json_object("Sure!\n```json\n{\"a\":1}\n```"),
        Some("{\"a\":1}")
    );
    assert_eq!(json_object("no braces"), None);
    assert_eq!(json_object("} {"), None);
}

#[quench_test::test]
fn plurals() {
    assert_eq!(plural(1, "card", "cards"), "1 card");
    assert_eq!(plural(0, "card", "cards"), "0 cards");
}

#[quench_test::test]
fn a_list_of_references_is_told_from_prose_that_cites() {
    let refs = "Foster, C. A., Witcher, B. S. i Green, J. D. (1998). Arousal and attraction. Journal of Personality and Social Psychology, 74, 86-101. Fox, E., Mathews, A. i Yiend, J. (2007). Anxiety and sensitivity to gaze direction. Emotion, 7(3), 478-486. Fox, E., Russo, R. i Georgiou, G. A. (2005). Anxiety modulates the degree of attentive resources. Cognitive Neuroscience, 5(4), 396-404. Fox, G. R., Kaplan, J. (2015). Neural correlates of gratitude. Frontiers, 30(6), 1491.";
    let prose = "Ponad 60 lat temu Harry Stack Sullivan (1953) zasugerował, że kontakty z rówieśnikami w dzieciństwie stwarzają możliwość uczenia się ważnych umiejętności społecznych, takich jak współpraca, altruizm i empatia. Ta socjalizacja zaczyna się wcześnie. Obserwując dzieci podczas zabawy grupowej, Susanne Denham (1986) odkryła, że były one bardziej wrażliwe na złość innych niż na smutek. Kilka lat później dzieci lepiej rozumiały emocje przyjaciół i potrafiły je nazwać, co przewidywało ich popularność w klasie.";
    assert!(reference_like(refs));
    assert!(!reference_like(prose));
    assert!(!reference_like("Foster (1998)."), "too short to judge");
}

#[quench_test::test]
fn the_front_of_a_book_is_told_from_its_subject() {
    let credits = "Tytuł oryginału: Understanding Emotions. Przekład: Małgorzata Guzówka. Redakcja naukowa: Kamil Imbir. Copyright © 2019 by John Wiley & Sons. Wszelkie prawa zastrzeżone. ISBN 978-83-0000-000-0.";
    let toc = "Spis treści\nRozdział 1 ........ 11\nRozdział 2 ........ 29\nRozdział 3 ........ 47\nRozdział 4 ........ 65\nRozdział 5 ........ 83\nRozdział 6 ........ 101\nRozdział 7 ........ 119\nRozdział 8 ........ 137";
    let prose = "Emocje pełnią w życiu człowieka wiele funkcji. Jedną z nich jest sygnalizowanie ważnych dla nas spraw, a inną koordynowanie reakcji organizmu. Badacze spierają się o to, ile jest emocji podstawowych, i o to, czy kultura je kształtuje. Redakcja tej debaty trwa od czasów Darwina.";
    assert!(front_matter_like(credits));
    assert!(front_matter_like(toc));
    assert!(
        !front_matter_like(prose),
        "one mark in prose is not a copyright page"
    );
}

#[quench_test::test]
fn contents_pages_acknowledgements_and_indexes_are_not_the_subject() {
    let contents = "Spis treści skrócony\n\nRozdział 12\nPsychopatologia emocji w dzieciństwie\n\n363\n\nRozdział 13\nZaburzenia emocjonalne w dorosłości\n\n397";
    assert!(front_matter_like(contents));
    assert!(front_matter_like(
        "Podziękowania\nJak zawsze, to nie tylko my, autorzy, jesteśmy odpowiedzialni."
    ));
    assert!(front_matter_like(
        "Rozdział 1\nWstęp\n11\nRozdział 2\nHistoria\n29\nRozdział 3\nMetody\n47"
    ));
    assert!(!front_matter_like(
        "Rozdział trzeci opisuje metody. Indeks dostępny w dodatku. Autor przekładał to przez lata."
    ));
    let mut index = String::new();
    for i in 0..30 {
        let _ = writeln!(index, "Nazwisko{i} A.B. {}", 10 + i);
    }
    assert!(reference_like(&index));
    let table = "Rodzaj zaburzenia\n7,0\n5,7\n4,4\n5,3\nLęk\n2,4\n4,6\n2,6\n0,9\nDepresja\n2,2\n0,5\n1,9\n0,4\nDowolne zaburzenie\n13,3\n19,5\n12,7\n8,3\n12,7\n9,7\n14,2\n12,7\n10,6\n15,8\nLiczby przedstawione w procentach";
    assert!(!reference_like(table), "a table of numbers is not an index");
}

#[quench_test::test]
fn a_figure_the_source_does_not_have_is_caught_where_the_words_all_match() {
    let source = "W badaniu w Norwegii stwierdzono chorobowość na poziomie 7,1%, a w roku 2012 odsetek wyniósł 12 procent.";
    assert!(numbers_backed(
        "Chorobowość wyniosła 7,1% w Norwegii.",
        source
    ));
    assert!(
        numbers_backed("Chorobowość wyniosła 7.1 procent.", source),
        "7,1 and 7.1 are the same figure"
    );
    assert!(!numbers_backed(
        "Chorobowość wyniosła 17,1% w Norwegii.",
        source
    ));
    assert!(!numbers_backed("Badanie z 2021 roku.", source));
    assert!(
        numbers_backed("Pierwszy z 3 punktów, a w 2012 roku 12 procent.", source),
        "a lone digit is a count, not a figure"
    );
    assert!(numbers_backed("Brak liczb w tym zdaniu.", source));
}
