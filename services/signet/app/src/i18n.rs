//! The words of the phone app, in the five languages of the estate, and what a host says instead of a sentence.

use std::rc::Rc;

use quench_ui::i18n::{I18n, Value};

const LOCALES: [(&str, &str); 5] = [
    ("en-US", include_str!("../i18n/en-US.ftl")),
    ("pl-PL", include_str!("../i18n/pl-PL.ftl")),
    ("de-DE", include_str!("../i18n/de-DE.ftl")),
    ("fr-FR", include_str!("../i18n/fr-FR.ftl")),
    ("es-ES", include_str!("../i18n/es-ES.ftl")),
];

/// The tags of the languages there are words in.
pub const LANGUAGES: [&str; 5] = ["en-US", "pl-PL", "de-DE", "fr-FR", "es-ES"];

/// The language there are words in for a tag from the system (`pl`, `pl-PL`, `de_AT.UTF-8`: the first part decides);
/// English for any other.
#[must_use]
pub fn locale_for(tag: &str) -> &'static str {
    let primary = tag
        .split(['-', '_', '.'])
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    LANGUAGES
        .iter()
        .find(|locale| locale.split('-').next() == Some(primary.as_str()))
        .copied()
        .unwrap_or("en-US")
}

/// A sentence the host means, without the words: a key of the translations and what it is about.
///
/// The host does not know the language, the screens do; so it says *what happened* and the words are found here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Say {
    pub key: &'static str,
    /// What `{ $detail }` in the sentence is (a reason from the system or the network); empty for none.
    pub detail: String,
}

impl Say {
    #[must_use]
    pub const fn new(key: &'static str) -> Self {
        Self {
            key,
            detail: String::new(),
        }
    }

    #[must_use]
    pub fn with(key: &'static str, detail: impl Into<String>) -> Self {
        Self {
            key,
            detail: detail.into(),
        }
    }
}

/// The translations, in the language the phone is set to.
#[derive(Clone)]
pub struct Words(Rc<I18n>);

impl std::fmt::Debug for Words {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Words").field(&self.0.language()).finish()
    }
}

impl Words {
    /// The words for a system language tag (see [`locale_for`]).
    ///
    /// # Panics
    /// If a translation file does not parse (the tests say).
    #[must_use]
    pub fn new(tag: &str) -> Self {
        Self(Rc::new(
            I18n::new(&LOCALES, locale_for(tag)).expect("the translations parse"),
        ))
    }

    /// The language in use, as one of [`LANGUAGES`].
    #[must_use]
    pub fn language(&self) -> String {
        self.0.language()
    }

    /// One message.
    #[must_use]
    pub fn t(&self, key: &str) -> String {
        self.0.t(key)
    }

    /// One message with a value.
    #[must_use]
    pub fn with(&self, key: &str, args: &[(&str, &str)]) -> String {
        let args: Vec<(&str, Value)> = args.iter().map(|(k, v)| (*k, Value::from(*v))).collect();
        self.0.tr(key, &args)
    }

    /// What the host meant, in words.
    #[must_use]
    pub fn say(&self, say: &Say) -> String {
        self.with(say.key, &[("detail", say.detail.as_str())])
    }
}
