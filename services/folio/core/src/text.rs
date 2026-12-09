//! Small text helpers: ids, word comparison for checking an answer against its source, and pulling JSON out of what a
//! model wrote.

/// Lower-case words of `s` (letters and digits, any script).
#[must_use]
pub fn words(s: &str) -> Vec<String> {
    s.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect()
}

/// The words that carry meaning: three letters or more, or any number. A short word is mostly a particle.
#[must_use]
pub fn significant(s: &str) -> Vec<String> {
    words(s)
        .into_iter()
        .filter(|w| w.chars().count() >= 4 || w.chars().any(|c| c.is_ascii_digit()))
        .collect()
}

/// How much of `claim` the `source` backs, 0 to 1: the share of the claim's significant words the source also has. A
/// stem match counts (`running` backs `run`), since a model rewords. A claim with no significant word is backed.
#[must_use]
pub fn support(claim: &str, source: &str) -> f32 {
    let claim = significant(claim);
    if claim.is_empty() {
        return 1.0;
    }
    let source = significant(source);
    let backed = claim
        .iter()
        .filter(|word| source.iter().any(|other| same_stem(word, other)))
        .count();
    backed as f32 / claim.len() as f32
}

/// Whether every number in `claim` (two digits or more, or any with a decimal part) is in `source` too. A model that has
/// the words right and the figure wrong (`7,1%` for `17,1%`, `1998` for `1989`) is exactly what word overlap lets through.
#[must_use]
pub fn numbers_backed(claim: &str, source: &str) -> bool {
    let numbers = |s: &str| -> Vec<String> {
        s.split(|c: char| !c.is_alphanumeric() && c != ',' && c != '.')
            .map(|w| w.trim_matches(|c: char| c == ',' || c == '.'))
            .filter(|w| {
                w.chars().any(|c| c.is_ascii_digit())
                    && w.chars()
                        .all(|c| c.is_ascii_digit() || c == ',' || c == '.')
            })
            .map(|w| w.replace(',', "."))
            .collect()
    };
    let have = numbers(source);
    numbers(claim)
        .iter()
        .filter(|n| n.chars().filter(char::is_ascii_digit).count() >= 2 || n.contains('.'))
        .all(|n| have.iter().any(|h| h == n))
}

fn same_stem(left: &str, right: &str) -> bool {
    if left == right {
        return true;
    }
    let (x, y) = (left.chars().count(), right.chars().count());
    let n = x.min(y).saturating_sub(1).clamp(4, 6);
    x >= 4 && y >= 4 && left.chars().take(n).eq(right.chars().take(n))
}

/// How many authors in the `Surname, A. B.` form `s` names: a reference list is made of them, prose that cites (`Shiota i in.,
/// 2017`) has none.
fn author_marks(s: &str) -> usize {
    let chars: Vec<char> = s.chars().collect();
    let mut found = 0;
    for i in 1..chars.len().saturating_sub(3) {
        // `, X.` after a word that starts with a capital: `Fox, E.` and `Fox, E. J.`
        if chars[i] == ','
            && chars[i + 1] == ' '
            && chars[i + 2].is_uppercase()
            && chars[i + 3] == '.'
            && chars.get(i + 4).is_none_or(|c| !c.is_lowercase())
        {
            let word_start = chars[..i]
                .iter()
                .rposition(|c| !c.is_alphabetic() && *c != '-' && *c != '\'')
                .map_or(0, |p| p + 1);
            if chars.get(word_start).is_some_and(|c| c.is_uppercase()) {
                found += 1;
            }
        }
    }
    found
}

/// How many `(2007).` there are: the year of a reference entry, in parentheses and closed by a full stop.
fn entry_years(s: &str) -> usize {
    let bytes = s.as_bytes();
    bytes
        .windows(7)
        .filter(|w| {
            w[0] == b'('
                && w[1..5].iter().all(u8::is_ascii_digit)
                && (w.starts_with(b"(19") || w.starts_with(b"(20"))
                && w[5] == b')'
                && w[6] == b'.'
        })
        .count()
}

/// Whether `s` reads as the back of a book rather than its subject: a list of references (authors in `Surname, A.` form and
/// years in `(2007).` form, close together), or an index (short lines that end in page numbers). No study material should be
/// made from either: the questions would be about who wrote what, or where a word is.
#[must_use]
pub fn reference_like(s: &str) -> bool {
    let chars = s.chars().count();
    if chars < 300 {
        return false;
    }
    if author_marks(s) * 250 >= chars && entry_years(s) >= 2 {
        return true;
    }
    // An index is lines of words and a number; a table is mostly lines of numbers alone, which do not count.
    let lines: Vec<&str> = s
        .lines()
        .map(str::trim)
        .filter(|l| l.chars().any(char::is_alphabetic))
        .collect();
    if lines.len() >= 15 {
        let indexed = lines
            .iter()
            .filter(|l| {
                l.chars().count() <= 70
                    && l.chars()
                        .rev()
                        .find(|c| !c.is_whitespace() && *c != ',' && *c != '-' && *c != '–')
                        .is_some_and(|c| c.is_ascii_digit())
            })
            .count();
        return indexed * 10 >= lines.len() * 6;
    }
    false
}

/// Whether `needle` is in `hay` as a whole word (or phrase): `przekład` is not in `przekładać`.
fn has_word(hay: &str, needle: &str) -> bool {
    hay.match_indices(needle).any(|(at, _)| {
        let after = hay[at + needle.len()..].chars().next();
        !after.is_some_and(char::is_alphabetic)
    })
}

/// Whether `s` is the front of a book rather than its subject: a copyright page, credits, a dedication, a table of contents.
/// It names two of the usual marks (ISBN, a copyright line, "all rights reserved", a translator, a contents heading), or it is
/// mostly dotted lines that lead to page numbers.
#[must_use]
pub fn front_matter_like(s: &str) -> bool {
    const MARKS: [&str; 17] = [
        "isbn",
        "©",
        "copyright",
        "all rights reserved",
        "wszelkie prawa",
        "prawa autorskie",
        "spis treści",
        "table of contents",
        "tytuł oryginału",
        "original title",
        "przekład",
        "tłumaczenie",
        "redakcja naukowa",
        "wydawnictwo",
        "publisher",
        "printed in",
        "druk i oprawa",
    ];
    const HEADINGS: [&str; 16] = [
        "spis treści",
        "table of contents",
        "contents",
        "podziękowania",
        "acknowledgments",
        "acknowledgements",
        "o autorach",
        "o autorze",
        "about the authors",
        "about the author",
        "indeks",
        "index",
        "piśmiennictwo",
        "bibliografia",
        "references",
        "dedication",
    ];
    let lower = s.to_lowercase();
    // A page that opens with the name of a part nobody studies from.
    let head = lower.trim_start();
    if HEADINGS.iter().any(|h| {
        head.strip_prefix(h)
            .is_some_and(|rest| !rest.chars().next().is_some_and(char::is_alphabetic))
    }) {
        return true;
    }
    let marks = MARKS.iter().filter(|m| has_word(&lower, m)).count();
    if marks >= 2 {
        return true;
    }
    // A contents page cut in pieces: three or more lines that begin a chapter by number.
    let chapter_lines = s
        .lines()
        .map(str::trim)
        .filter(|l| {
            ["rozdział ", "chapter ", "część ", "part "]
                .iter()
                .any(|p| {
                    l.to_lowercase().strip_prefix(p).is_some_and(|rest| {
                        rest.starts_with(|c: char| c.is_ascii_digit()) && rest.chars().count() <= 6
                    })
                })
        })
        .count();
    if chapter_lines >= 3 {
        return true;
    }
    // Table-of-contents lines: `Rozdział 3 .......... 45`, or a title and a bare page number.
    let lines: Vec<&str> = s.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    if lines.len() >= 8 {
        let leaders = lines
            .iter()
            .filter(|l| l.contains("....") || l.contains(". . . ."))
            .count();
        return leaders * 2 >= lines.len();
    }
    false
}

/// The key two cards or terms are compared by: words only, lower case.
#[must_use]
pub fn key(s: &str) -> String {
    words(s).join(" ")
}

/// `s` cut to at most `max` characters, with an ellipsis when it was cut.
#[must_use]
pub fn clip(s: &str, max: usize) -> String {
    let s = s.trim();
    if s.chars().count() <= max {
        return s.to_string();
    }
    let mut out: String = s.chars().take(max.saturating_sub(1)).collect();
    out = out.trim_end().to_string();
    out.push('…');
    out
}

/// An address-safe name: lower case ASCII letters and digits joined by `-`. Never empty.
#[must_use]
pub fn slug(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        let c = fold(c);
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    let out = out.trim_end_matches('-').to_string();
    if out.is_empty() {
        "set".to_string()
    } else {
        out
    }
}

const fn fold(c: char) -> char {
    match c {
        'ą' | 'Ą' | 'à' | 'á' | 'â' | 'ä' => 'a',
        'ć' | 'Ć' | 'ç' => 'c',
        'ę' | 'Ę' | 'è' | 'é' | 'ê' | 'ë' => 'e',
        'ł' | 'Ł' => 'l',
        'ń' | 'Ń' | 'ñ' => 'n',
        'ó' | 'Ó' | 'ö' | 'ô' => 'o',
        'ś' | 'Ś' => 's',
        'ź' | 'Ź' | 'ż' | 'Ż' => 'z',
        'ï' | 'í' | 'î' => 'i',
        'ü' | 'ú' | 'û' => 'u',
        other => other,
    }
}

/// The JSON object in what a model wrote: the text between the first `{` and the last `}`, which drops a code fence or a
/// sentence around it. `None` when there is no object.
#[must_use]
pub fn json_object(raw: &str) -> Option<&str> {
    let start = raw.find('{')?;
    let end = raw.rfind('}')?;
    (end > start).then(|| &raw[start..=end])
}

/// `1 minute`, `5 minutes`.
#[must_use]
pub fn plural(n: u32, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}
