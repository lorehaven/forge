//! Deciding whether what an online catalogue found is the book, or the person, that was asked about.
//!
//! A wrong picture is worse than none, so these are strict: a title must match whole (a subtitle may follow), a surname must
//! match whole and a given name by its first letter.

use crate::library::Person;

/// The words of a text: lowercase letters and digits, accents taken off the common Latin letters, everything else a space.
#[must_use]
pub fn words(text: &str) -> Vec<String> {
    // Some catalogues write a letter with its accent apart ("Ne ·cka" for "Nęcka"): the accent is dropped and the word kept whole.
    let text = text.replace(" ·", "").replace('·', "");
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
    // A catalogue's "Duty, The" is "The Duty".
    let found = &flip_article(found);
    let wanted = &flip_article(wanted);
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

/// "Duty, The" as "The Duty": a catalogue's filing form. Anything else as it is.
fn flip_article(title: &str) -> String {
    let trimmed = title.trim();
    let lower = trimmed.to_lowercase();
    for article in ["the", "a", "an"] {
        let tail = format!(", {article}");
        if lower.ends_with(&tail) && trimmed.len() > tail.len() {
            let head = &trimmed[..trimmed.len() - tail.len()];
            return format!("{} {head}", &trimmed[trimmed.len() - article.len()..]);
        }
    }
    trimmed.to_string()
}

/// Whether `found` names book number `index` of the series `series`.
///
/// For a book whose own title is only its series' name: "Condemned Book 1", "Condemned: Book #1" and "Condemned 1" are number 1.
#[must_use]
pub fn same_numbered(series: &str, index: i32, found: &str) -> bool {
    let series_words = words(series);
    if series_words.is_empty() {
        return false;
    }
    let cut = [" - ", "\u{2014}", "("]
        .iter()
        .filter_map(|mark| found.find(mark))
        .min()
        .unwrap_or(found.len());
    let mut seen = words(&found[..cut]);
    if !seen.starts_with(&series_words) {
        return false;
    }
    seen.drain(..series_words.len());
    let number = index.to_string();
    match seen.as_slice() {
        [n] | [_, n] if *n == number => {
            seen.len() == 1 || matches!(seen[0].as_str(), "book" | "vol" | "volume" | "part")
        }
        _ => false,
    }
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

/// A title without what only says which edition it is.
///
/// "Człowiek istota społeczna. Wydanie nowe" is "Człowiek istota społeczna". A volume ("Urazy mózgu, t. 1") is kept.
#[must_use]
pub fn strip_edition(title: &str) -> String {
    let lower = title.to_lowercase();
    // Cut by byte offset only when lowercasing kept the bytes where they were.
    if lower.len() != title.len() {
        return title.trim().to_string();
    }
    // Only what says which edition: a volume number stays, since each volume of a work has a cover of its own.
    let cut = [". wydanie", ", wydanie", " wydanie ", ", ed.", ". ed."]
        .iter()
        .filter_map(|mark| lower.find(mark))
        .min()
        .unwrap_or(title.len());
    let kept = title[..cut]
        .trim()
        .trim_end_matches(['.', ',', ';', ':'])
        .trim();
    if kept.is_empty() {
        title.trim().to_string()
    } else {
        kept.to_string()
    }
}

/// Whether a title is specific enough to be told from another book's by itself.
///
/// "Psychologia kliniczna" is the title of a dozen books, "Dlaczego zebry nie mają wrzodów" of one: four words or more.
#[must_use]
pub fn distinctive(title: &str) -> bool {
    let mut w = words(title);
    if w.len() > 1 && matches!(w[0].as_str(), "the" | "a" | "an") {
        w.remove(0);
    }
    w.len() >= 4
}
