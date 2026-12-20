//! Reading the books folder: which files are one book, and who wrote it, which series it is in, its number and title.
//!
//! The folder has three shapes, told apart by how deep a file sits under its top-level folder (the collection):
//! `collection/file` (a flat shelf, "Surname I. - Title"), `collection/Author/Book/file` (one book, with a title like
//! "Title (2014)"), and `collection/Author/Series/NN - Title (Year)/file`. Files of one book share a name and differ in
//! their extension, so epub, mobi and pdf of one title are one book with three formats.

use std::collections::BTreeMap;

/// The formats a person can read, in the order the service offers them.
pub const FORMATS: [&str; 4] = ["epub", "azw3", "mobi", "pdf"];
const COVERS: [&str; 3] = ["jpg", "jpeg", "png"];

/// A person's name as shown ("Given Surname"), as sorted ("Surname, Given") and in its parts. A person known by one name has
/// that as the surname and no given name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Person {
    pub name: String,
    pub sort: String,
    pub given: String,
    pub surname: String,
}

impl Person {
    /// A person from the parts somebody typed: the given name(s) (may be empty) and the surname.
    #[must_use]
    pub fn from_parts(given: &str, surname: &str) -> Self {
        let given = given.split_whitespace().collect::<Vec<_>>().join(" ");
        let surname = surname.split_whitespace().collect::<Vec<_>>().join(" ");
        if given.is_empty() {
            return Self {
                name: surname.clone(),
                sort: surname.clone(),
                given,
                surname,
            };
        }
        Self {
            name: format!("{given} {surname}"),
            sort: format!("{surname}, {given}"),
            given,
            surname,
        }
    }

    /// What two spellings of one person share: "Manning, Michael G" and "Manning, Michael G." are the same key.
    #[must_use]
    pub fn key(&self) -> String {
        self.sort
            .chars()
            .filter(|c| !matches!(c, '.' | ' ' | ','))
            .flat_map(char::to_lowercase)
            .collect()
    }
}

/// One file of a book.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct File {
    /// Under the books folder, with `/` between the parts.
    pub path: String,
    pub format: String,
}

/// One book as the folder shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// What stays the same while the book is on disk: the folder and the file name without its extension.
    pub key: String,
    pub collection: String,
    /// The first is the main author.
    pub authors: Vec<Person>,
    pub series: Option<String>,
    pub series_index: Option<i32>,
    pub title: String,
    pub year: Option<i32>,
    pub files: Vec<File>,
    /// A cover image next to the book, if there is one.
    pub cover: Option<String>,
    /// The Calibre-style metadata file next to the book, if there is one.
    pub opf: Option<String>,
}

/// A name as written ("Cheek, Jason", "J.R.R. Tolkien", "Aronson E.") as a person.
#[must_use]
pub fn person(raw: &str) -> Person {
    let raw = raw.trim();
    if let Some((surname, given)) = raw.split_once(',') {
        let (surname, given) = (surname.trim(), given.trim());
        let name = format!("{given} {surname}");
        return Person {
            name: name.trim().to_string(),
            sort: if given.is_empty() {
                surname.to_string()
            } else {
                format!("{surname}, {given}")
            },
            given: given.to_string(),
            surname: surname.to_string(),
        };
    }
    let words: Vec<&str> = raw.split_whitespace().collect();
    match words.as_slice() {
        [] => Person {
            name: String::new(),
            sort: String::new(),
            given: String::new(),
            surname: String::new(),
        },
        [only] => Person {
            name: (*only).to_string(),
            sort: (*only).to_string(),
            given: String::new(),
            surname: (*only).to_string(),
        },
        [surname @ .., initials] if is_initials(initials) => Person {
            name: format!("{initials} {}", surname.join(" ")),
            sort: format!("{}, {initials}", surname.join(" ")),
            given: (*initials).to_string(),
            surname: surname.join(" "),
        },
        [given @ .., surname] => Person {
            name: raw.split_whitespace().collect::<Vec<_>>().join(" "),
            sort: format!("{surname}, {}", given.join(" ")),
            given: given.join(" "),
            surname: (*surname).to_string(),
        },
    }
}

/// `E.`, `J.R.`: capitals and dots with at least one dot - the way a flat shelf writes a given name after the surname.
fn is_initials(word: &str) -> bool {
    word.contains('.')
        && word.chars().all(|c| c == '.' || c.is_uppercase())
        && word.chars().count() <= 6
}

fn split_extension(name: &str) -> Option<(&str, String)> {
    let (stem, extension) = name.rsplit_once('.')?;
    (!stem.is_empty()).then(|| (stem, extension.to_lowercase()))
}

/// `(2014)` at the end, taken off.
fn take_year(text: &str) -> (&str, Option<i32>) {
    let text = text.trim();
    if let Some(open) = text.rfind(" (") {
        let inner = &text[open + 2..];
        if let Some(digits) = inner.strip_suffix(')')
            && digits.len() == 4
            && let Ok(year) = digits.parse::<i32>()
        {
            return (text[..open].trim_end(), Some(year));
        }
    }
    (text, None)
}

/// `03 - Title (2019)`: the number, the title and the year of a book's folder. The number is absent for one that has none.
fn book_folder(name: &str) -> (Option<i32>, String, Option<i32>) {
    let (name, year) = take_year(name);
    if let Some((number, title)) = name.split_once(" - ")
        && !number.is_empty()
        && number.chars().all(|c| c.is_ascii_digit())
        && let Ok(number) = number.parse::<i32>()
    {
        return (Some(number), title.trim().to_string(), year);
    }
    (None, name.to_string(), year)
}

#[derive(Default)]
struct Files {
    books: Vec<File>,
    cover: Option<String>,
    opf: Option<String>,
}

/// The books in these paths.
///
/// Paths are relative to the books folder, `/`-separated. Each book comes with its files and what the folder says of it.
/// Anything that is not a readable format, or the cover or metadata of one, is left out. Ordered by path.
#[must_use]
pub fn group(paths: &[String]) -> Vec<Entry> {
    let mut found: BTreeMap<(String, String), Files> = BTreeMap::new();
    for path in paths {
        let (dir, name) = path.rsplit_once('/').unwrap_or(("", path));
        let Some((stem, extension)) = split_extension(name) else {
            continue;
        };
        let slot = found
            .entry((dir.to_string(), stem.to_string()))
            .or_default();
        if FORMATS.contains(&extension.as_str()) {
            slot.books.push(File {
                path: path.clone(),
                format: extension,
            });
        } else if COVERS.contains(&extension.as_str()) {
            slot.cover = Some(path.clone());
        } else if extension == "opf" {
            slot.opf = Some(path.clone());
        }
    }
    found
        .into_iter()
        .filter(|(_, files)| !files.books.is_empty())
        .filter(|((dir, _), _)| !dir.is_empty())
        .map(|((dir, stem), mut files)| {
            files
                .books
                .sort_by_key(|f| FORMATS.iter().position(|x| *x == f.format));
            entry(&dir, &stem, files)
        })
        .collect()
}

fn entry(dir: &str, stem: &str, files: Files) -> Entry {
    let parts: Vec<&str> = dir.split('/').collect();
    let collection = parts[0].to_string();
    let below = &parts[1..];
    let key = format!("{dir}/{stem}");
    let mut series = None;
    let mut series_index = None;
    let year;
    let mut authors: Vec<Person> = Vec::new();
    let title;
    match below {
        [] => {
            // A flat shelf: "Surname I. - Title".
            let (who, what) = stem.split_once(" - ").unwrap_or(("", stem));
            if !who.is_empty() {
                authors.push(person(who));
            }
            let (what, y) = take_year(what);
            title = what.to_string();
            year = y;
        }
        [author] => {
            authors.push(person(author));
            let (what, y) = take_year(stem_title(stem, author));
            title = what.to_string();
            year = y;
        }
        [author, book] => {
            authors.push(person(author));
            let (_, folder_title, y) = book_folder(book);
            title = lazy_title(stem, author).unwrap_or(folder_title);
            year = y;
        }
        [author, name, book, ..] => {
            authors.push(person(author));
            series = Some((*name).to_string());
            let (number, folder_title, y) = book_folder(book);
            series_index = number;
            title = folder_title;
            year = y;
        }
    }
    // "A - Title" shelves name every author before the first " - ": co-authors are "A & B".
    if let Some((who, _)) = stem.split_once(" - ")
        && who.contains(" & ")
    {
        for name in who.split(" & ") {
            authors.push(person(name));
        }
    }
    let mut seen = Vec::new();
    authors.retain(|p| {
        let key = p.key();
        !p.name.is_empty() && !seen.contains(&key) && {
            seen.push(key);
            true
        }
    });
    Entry {
        key,
        collection,
        authors,
        series,
        series_index,
        title,
        year,
        files: files.books,
        cover: files.cover,
        opf: files.opf,
    }
}

/// `Title - Author` (how `LazyLibrarian` names files): the title, when the name ends with the folder's author.
fn lazy_title(stem: &str, author: &str) -> Option<String> {
    let title = stem.strip_suffix(author)?.strip_suffix(" - ")?;
    (!title.is_empty()).then(|| title.to_string())
}

fn stem_title<'a>(stem: &'a str, author: &str) -> &'a str {
    stem.strip_suffix(author)
        .and_then(|t| t.strip_suffix(" - "))
        .unwrap_or(stem)
}
