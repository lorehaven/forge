//! Devices: which kinds there are and which file format suits each.

/// The kinds of device, as the API names them.
pub const KINDS: [&str; 3] = ["phone", "tablet", "eink"];

/// Whether `kind` is one of [`KINDS`].
#[must_use]
pub fn valid_kind(kind: &str) -> bool {
    KINDS.contains(&kind)
}

/// The formats a kind of device reads best, best first.
#[must_use]
pub fn preferred(kind: &str) -> &'static [&'static str] {
    match kind {
        "eink" => &["epub", "mobi", "azw3", "pdf"],
        _ => &["epub", "pdf", "azw3", "mobi"],
    }
}

/// The format to put on a device: the one asked for if the book has it, otherwise the best one the book has for this kind
/// of device. None when the book has no such file.
#[must_use]
pub fn pick_format(kind: &str, formats: &[String], wanted: Option<&str>) -> Option<String> {
    wanted.map_or_else(
        || {
            preferred(kind)
                .iter()
                .find_map(|best| formats.iter().find(|f| f.as_str() == *best))
                .or_else(|| formats.first())
                .cloned()
        },
        |wanted| formats.iter().find(|f| f.as_str() == wanted).cloned(),
    )
}
