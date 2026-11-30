//! Is a video this song, going by what it is called? Find links accepts a video only when its title holds the song's title
//! and it names one of the song's artists; fix links doubts a link whose video title does not hold the song's title.

use songbook_core::naming::clean_title;
use songbook_core::plain;

/// Words that make a recording a different one. When a song's title says one outside its main part (`(Live)`, ` - X
/// Remix`), the video's title has to say it too.
const VERSIONS: [&str; 9] = [
    "acapella",
    "acoustic",
    "demo",
    "instrumental",
    "live",
    "remix",
    "slowed",
    "sped",
    "unplugged",
];

/// The words of `text` in the form they are compared in: lowercase, without accents and apostrophes, `&` as `and`, the
/// `$` of `A$AP` as `s`, and one spelling for the words that have several (`rmx`, `en vivo`, `pt`).
#[must_use]
pub fn words(text: &str) -> Vec<String> {
    let chars: Vec<char> = plain(text).chars().collect();
    let letter = |i: usize| chars.get(i).is_some_and(|c| c.is_alphanumeric());
    let mut spelled = String::with_capacity(chars.len());
    for (i, &c) in chars.iter().enumerate() {
        match c {
            '\'' | '’' | '‘' | '`' | '´' => {}
            '&' => spelled.push_str(" and "),
            '$' if letter(i + 1) || i.checked_sub(1).is_some_and(letter) => spelled.push('s'),
            other => spelled.push(other),
        }
    }
    spelled
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(|w| {
            match w {
                "rmx" => "remix",
                "vivo" | "zywo" => "live",
                "acappella" | "cappella" => "acapella",
                "pt" => "part",
                other => other,
            }
            .to_string()
        })
        .collect()
}

/// The words a video's title has to hold one after another, and the version words it has to hold anywhere. Brackets,
/// `feat. X`, remaster tags and a ` - ... Version` ending are not part of the first.
fn parts(title: &str) -> (Vec<String>, Vec<String>) {
    let cleaned = clean_title(title);
    let (mut main, mut aside, mut depth) = (String::new(), String::new(), 0_u32);
    for c in cleaned.chars() {
        match c {
            '(' | '[' => {
                depth += 1;
                main.push(' ');
                aside.push(' ');
            }
            ')' | ']' if depth > 0 => depth -= 1,
            other if depth > 0 => aside.push(other),
            other => main.push(other),
        }
    }
    if let Some((at, dash)) = [" - ", " – ", " — "]
        .iter()
        .filter_map(|dash| main.rfind(dash).map(|at| (at, *dash)))
        .max_by_key(|(at, _)| *at)
    {
        let tail = words(&main[at + dash.len()..]);
        let is_version = |w: &String| {
            VERSIONS.contains(&w.as_str()) || ["edit", "mix", "version"].contains(&w.as_str())
        };
        if tail.iter().any(is_version) {
            aside.push(' ');
            aside.push_str(&main[at + dash.len()..]);
            main.truncate(at);
        }
    }
    let mut wanted = words(&main);
    if let Some(at) = wanted
        .iter()
        .position(|w| ["feat", "featuring", "ft"].contains(&w.as_str()))
        .filter(|at| *at > 0)
    {
        wanted.truncate(at);
    }
    if wanted.is_empty() {
        // The whole title is in brackets: all of it is the name.
        return (words(&cleaned), Vec::new());
    }
    let mut versions = words(&aside);
    versions.retain(|w| VERSIONS.contains(&w.as_str()));
    (wanted, versions)
}

/// The main part of a title, for a search.
#[must_use]
pub fn main_title(title: &str) -> String {
    parts(title).0.join(" ")
}

/// Do some words of `text` that follow each other spell `joined`? Whole words only, however they are spaced (`N.Y.`
/// and `NY`).
fn spells(text: &[String], joined: &str) -> bool {
    (0..text.len()).any(|start| {
        let mut rest = joined;
        for word in &text[start..] {
            match rest.strip_prefix(word.as_str()) {
                Some("") => return true,
                Some(left) => rest = left,
                None => break,
            }
        }
        false
    })
}

/// Does the video's title hold the song's title? A song with no usable title is never in doubt.
#[must_use]
pub fn matches(title: &str, video_title: &str) -> bool {
    // Checked first: `clean_title` names an empty title `Unknown Title`.
    if words(title).is_empty() {
        return true;
    }
    let (wanted, versions) = parts(title);
    let video = words(video_title);
    spells(&video, &wanted.concat()) && versions.iter().all(|v| video.contains(v))
}

/// Does the video's title or its channel name the artist? An artist whose name has no letter or digit cannot be looked
/// for and passes.
#[must_use]
pub fn names_artist(artist: &str, video_title: &str, channel: &str) -> bool {
    let mut name = words(artist);
    if name.len() > 1 && name[0] == "the" {
        name.remove(0);
    }
    let name = name.concat();
    if name.is_empty() {
        return true;
    }
    let (video, channel) = (words(video_title), words(channel));
    if spells(&video, &name) || spells(&channel, &name) {
        return true;
    }
    // `NasVEVO`, `SnoopDoggOfficial`: a short name only with such an ending, so that `Nas` is not found in `Nasty`.
    let channel = channel.concat();
    (name.chars().count() >= 4 && channel.contains(&name))
        || ["vevo", "official", "music"]
            .iter()
            .any(|end| channel == format!("{name}{end}"))
}
