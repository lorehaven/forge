//! Whether an uploaded `.crate` is what its publish metadata says it is.

/// The most a `.crate` may unpack to.
const UNPACKED_LIMIT: usize = 512 * 1024 * 1024;

/// `name` and `version` of a manifest's `[package]` table. Cargo writes the manifest it packages in this plain form.
fn package_identity(manifest: &str) -> (Option<&str>, Option<&str>) {
    let (mut name, mut version) = (None, None);
    let mut in_package = false;
    for line in manifest.lines().map(str::trim) {
        if line.starts_with('[') {
            in_package = line == "[package]";
        } else if in_package && let Some((key, value)) = line.split_once('=') {
            let value = value.trim();
            let value = value
                .strip_prefix('"')
                .or_else(|| value.strip_prefix('\''))
                .and_then(|v| v.split(['"', '\'']).next());
            match key.trim() {
                "name" => name = value,
                "version" => version = value,
                _ => {}
            }
        }
    }
    (name, version)
}

/// Checks that `archive` is a gzipped tar of `<name>-<version>/` whose `Cargo.toml` names that crate and version.
///
/// # Errors
/// What is wrong with the archive, in words for the publisher.
pub fn verify(archive: &[u8], name: &str, version: &str) -> Result<(), String> {
    let tar = quench_archive::gzip::decompress(archive, UNPACKED_LIMIT)
        .map_err(|_| "the crate file is not a gzip archive that unpacks within the limit")?;
    let prefix = format!("{name}-{version}/");
    let manifest_path = format!("{prefix}Cargo.toml");
    let mut manifest = None;
    for entry in quench_archive::tar::Reader::new(&tar) {
        let entry = entry.map_err(|_| "the crate file is not a readable tar archive")?;
        if !entry.path.starts_with(&prefix) || entry.path.split('/').any(|part| part == "..") {
            return Err(format!(
                "the crate file has an entry outside {prefix}: {}",
                entry.path
            ));
        }
        if entry.path == manifest_path {
            manifest = Some(String::from_utf8_lossy(entry.data).into_owned());
        }
    }
    let manifest = manifest.ok_or_else(|| format!("the crate file has no {manifest_path}"))?;
    if package_identity(&manifest) != (Some(name), Some(version)) {
        return Err(format!(
            "Cargo.toml in the crate file does not declare {name} {version}"
        ));
    }
    Ok(())
}
