//! Deciding whether what an online catalogue found is the book, or the person, that was asked about.
//!
//! A wrong picture is worse than none, so these are strict: a title must match whole (a subtitle may follow), a surname must
//! match whole and a given name by its first letter.

use crate::library::Person;

/// The words of a text: lowercase letters and digits, accents taken off the common Latin letters, everything else a space.
#[must_use]
pub fn words(text: &str) -> Vec<String> {
    let folded: String = text
        .chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'ą' | 'á' | 'à' | 'â' | 'ä' | 'ã' | 'å' => 'a',
            'ć' | 'č' | 'ç' => 'c',
            'ę' | 'é' | 'è' | 'ê' | 'ë' | 'ě' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ł' => 'l',
            'ń' | 'ñ' | 'ň' => 'n',
            'ó' | 'ò' | 'ô' | 'ö' | 'õ' | 'ø' => 'o',
            'ś' | 'š' | 'ş' => 's',
            'ú' | 'ù' | 'û' | 'ü' | 'ů' => 'u',
            'ý' | 'ÿ' => 'y',
            'ź' | 'ż' | 'ž' => 'z',
            c if c.is_alphanumeric() => c,
            _ => ' ',
        })
        .collect();
    folded.split_whitespace().map(str::to_string).collect()
}

/// Whether `found` is the title `wanted`.
///
/// The same words, or the same words followed by a subtitle (`Dune` and `Dune: Deluxe Edition`, not `Dune Messiah`: a subtitle is
/// told by its separator). A leading "the", "a" or "an" does not count.
#[must_use]
pub fn same_title(wanted: &str, found: &str) -> bool {
    fn core(text: &str) -> Vec<String> {
        let mut w = words(text);
        if w.len() > 1 && matches!(w[0].as_str(), "the" | "a" | "an") {
            w.remove(0);
        }
        w
    }
    let wanted_words = core(wanted);
    if wanted_words.is_empty() {
        return false;
    }
    let found_words = core(found);
    if wanted_words == found_words {
        return true;
    }
    // A subtitle after a colon, a dash or a bracket: the part before it must be the whole title.
    let cut = [":", "(", "[", " - ", "\u{2014}"]
        .iter()
        .filter_map(|mark| found.find(mark))
        .min()
        .unwrap_or(found.len());
    core(&found[..cut]) == wanted_words
}

/// Whether `found` (a name as a catalogue writes it, "Stephen King", "Ursula K. Le Guin") is `person`: the surname as its last
/// words, and, when both have a given name, the same first letter of it.
#[must_use]
pub fn same_person(person: &Person, found: &str) -> bool {
    let surname = words(&person.surname);
    let found = words(found);
    if surname.is_empty() || found.len() < surname.len() || !found.ends_with(&surname) {
        return false;
    }
    let given = words(&person.given);
    let found_given = &found[..found.len() - surname.len()];
    match (given.first(), found_given.first()) {
        (Some(wanted), Some(seen)) => wanted.chars().next() == seen.chars().next(),
        _ => true,
    }
}

/// Whether an encyclopedia's one-line description (`American writer`) says the page is about someone who writes.
#[must_use]
pub fn looks_like_writer(description: &str) -> bool {
    const KINDS: [&str; 16] = [
        "writer",
        "author",
        "novelist",
        "poet",
        "psychologist",
        "philosopher",
        "historian",
        "journalist",
        "essayist",
        "playwright",
        "scientist",
        "physicist",
        "biologist",
        "economist",
        "professor",
        "psychiatrist",
    ];
    let lower = description.to_lowercase();
    KINDS.iter().any(|kind| lower.contains(kind))
}
