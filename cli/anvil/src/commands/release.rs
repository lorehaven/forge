use crate::cargo_meta;
use crate::commands::{docker, install, login};
use crate::config::Config;
use crate::util::run_command;
use quench_core::{Context, Result};
use quench_serde::Value;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug, Clone, Copy)]
pub enum ReleaseKind {
    Docker,
    Cargo,
    /// `cargo publish` (and install), then the image: a docker package with
    /// `publish_crate = true`.
    CargoAndDocker,
}

/// Extensions that can actually affect what gets built or published.
/// A file diff restricted to this allowlist ignores docs, licenses, and
/// other metadata-only edits, so a README-only commit doesn't trigger a
/// release. Stylesheets, scripts, pages and icons count: services compile them in with `include_str!`,
/// so a CSS-only change still changes the binary. So do templates (`*.tpl`): `quench-tool` embeds the files it writes
/// into a new project, and a template-only edit is a new tool. Plain text counts too: Sage reads its system prompt
/// (`config/system_prompt.txt`) from the image, so a prompt-only edit changes what the service does.
const RELEASE_RELEVANT_EXTENSIONS: &[&str] = &[
    "rs", "toml", "j2", "feature", "ftl", "yaml", "yml", "sh", "py", "sql", "json", "proto", "css",
    "js", "html", "svg", "tpl", "txt",
];

#[must_use]
pub fn is_release_relevant_file(path: &str) -> bool {
    Path::new(path)
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| RELEASE_RELEVANT_EXTENSIONS.contains(&ext))
}

/// Whether `path` is one of the files `[release] extra_file_types` adds: by its extension or its whole name.
#[must_use]
pub fn is_extra_release_file(path: &str, extra: &[String]) -> bool {
    let path = Path::new(path);
    [path.extension(), path.file_name()]
        .into_iter()
        .flatten()
        .filter_map(|part| part.to_str())
        .any(|part| extra.iter().any(|wanted| wanted == part))
}

/// A package's dependencies, split by how a change in them would be
/// detected.
#[derive(Debug)]
pub struct PackageDependencies {
    /// Workspace-member names from every dependency table, used to
    /// propagate "needs release" to dependents when a member changed.
    pub member_deps: Vec<String>,
    /// The members `cargo publish` needs in the registry first: the
    /// `dependencies` and `build-dependencies` tables (the `target.*`
    /// ones included), but not `dev-dependencies`.
    pub publish_deps: Vec<String>,
    /// Non-member dependency names pulled in via `{ workspace = true }`.
    /// Their real version lives in the root `[workspace.dependencies]`
    /// table, not in this package's own manifest, so a diff over this
    /// package's directory alone can never see them change.
    pub external_workspace_deps: HashSet<String>,
}

#[derive(Debug, Clone)]
pub struct ReleasePlanItem {
    pub package: String,
    pub from_version: String,
    pub to_version: String,
    pub kind: ReleaseKind,
    pub tag_to_create: String,
    pub bump_version: bool,
    pub install_after_publish: bool,
    pub layer: usize,
    /// Whether this item has actually changed since its last release (or
    /// has never been released) and would be part of a real run.
    ///
    /// `build_release_plan` always returns every target and its transitive
    /// dependencies, dependency-ordered, so `--dry-run` can show the full
    /// release graph - not just the subset a real run would touch. A real
    /// run filters to `needs_release` items itself.
    pub needs_release: bool,
}

pub fn release(
    config: &Config,
    package: Option<String>,
    all: bool,
    dry_run: bool,
    yes: bool,
    no_docker: bool,
) -> Result<()> {
    let metadata = cargo_meta::cargo_metadata()?;
    let targets = resolve_release_targets(config, &metadata, package, all)?;
    let mut plan = build_release_plan(config, &metadata, &targets)?;
    if no_docker {
        // Nothing of a Docker package is built, pushed or tagged: not as a target, and not as a dependency of one.
        plan.retain(|item| !matches!(item.kind, ReleaseKind::Docker));
        // A package that is also a crate is still published, just without its image.
        for item in &mut plan {
            if matches!(item.kind, ReleaseKind::CargoAndDocker) {
                item.kind = ReleaseKind::Cargo;
            }
        }
    }
    plan.sort_by(|a, b| (a.layer, &a.package).cmp(&(b.layer, &b.package)));

    // The full dependency-ordered graph - every target and its transitive
    // dependencies, whether or not each one has actually changed - so a
    // dry run answers "what would this release do across the whole
    // workspace" rather than just "what happens to have changed right now".
    if dry_run {
        print_dry_run_plan_with_layers(&plan);
        return Ok(());
    }

    // A real run only ever touches what actually needs releasing.
    let mut plan: Vec<ReleasePlanItem> =
        plan.into_iter().filter(|item| item.needs_release).collect();
    if plan.is_empty() {
        println!("{}", nothing_to_release_message(all));
        return Ok(());
    }

    // Sort plan by layer for execution order
    plan.sort_by(|a, b| (a.layer, &a.package).cmp(&(b.layer, &b.package)));

    // Show the plan before asking for confirmation.
    print_dry_run_plan_with_layers(&plan);

    // Ask for confirmation before proceeding
    if !confirm_release(yes)? {
        println!("Release cancelled.");
        return Ok(());
    }

    ensure_release_tags_absent(&plan)?;
    let manifests = bump_patch_versions(&metadata, &plan)?;
    if !manifests.is_empty() {
        run_build_for_bumped_packages(&plan)?;
        create_version_commit(&metadata, &manifests, &plan, config)?;
        push_version_commit()?;
    }

    // Release layer by layer
    let max_layer = plan.iter().map(|item| item.layer).max().unwrap_or(0);
    for current_layer in 0..=max_layer {
        let layer_items: Vec<_> = plan
            .iter()
            .filter(|item| item.layer == current_layer)
            .collect();
        if layer_items.is_empty() {
            continue;
        }

        println!("\nReleasing Layer {current_layer}...");
        for item in layer_items {
            match item.kind {
                ReleaseKind::Docker => {
                    docker::release(config, &item.package)?;
                }
                ReleaseKind::Cargo | ReleaseKind::CargoAndDocker => {
                    let mut cmd = Command::new("cargo");
                    cmd.arg("publish")
                        .arg("--registry")
                        .arg(&config.release.registry)
                        .arg("--package")
                        .arg(&item.package);
                    if let Some((var, token)) = login::registry_token_env(
                        &config.release.registry,
                        &std::env::current_dir()?,
                        |name| std::env::var(name).ok(),
                    )? {
                        cmd.env(var, token);
                    }
                    run_command(cmd, &format!("publish ({})", item.package))?;
                    if item.install_after_publish {
                        install::install(config, Some(item.package.clone()), false)?;
                    }
                    if matches!(item.kind, ReleaseKind::CargoAndDocker) {
                        docker::release(config, &item.package)?;
                    }
                }
            }

            // Tagged here rather than once at the end, because a publish cannot
            // be undone. If a later package fails, everything already released
            // keeps its tag, and the repository still says what shipped - where
            // tagging at the end would leave those versions in the registry
            // with nothing in git to name them.
            create_release_tag(item)?;
        }
    }

    println!("\n✅ Release completed successfully");
    Ok(())
}

pub fn resolve_release_targets(
    config: &Config,
    metadata: &Value,
    package: Option<String>,
    all: bool,
) -> Result<Vec<String>> {
    let members: HashSet<String> = cargo_meta::workspace_packages(metadata)?
        .into_iter()
        .map(|pkg| pkg.name)
        .collect();

    if all {
        let mut targets = Vec::new();
        for pkg in &config.release.packages {
            targets.push(pkg.clone());
        }
        for module in config.docker.modules.values() {
            for pkg in &module.packages {
                if !targets.contains(pkg) {
                    targets.push(pkg.clone());
                }
            }
        }

        if targets.is_empty() {
            quench_core::bail!(
                "No release packages configured. Set [release].packages and/or [docker.modules.*].packages in .anvil.toml or .anvil/"
            );
        }

        for pkg in &targets {
            if !members.contains(pkg) {
                quench_core::bail!("Configured release package '{pkg}' is not a workspace member");
            }
        }

        return Ok(targets);
    }

    let package_name = if let Some(pkg) = package {
        if !members.contains(&pkg) {
            quench_core::bail!("Package '{pkg}' is not a workspace member");
        }
        pkg
    } else {
        resolve_single_package(metadata)?
    };

    Ok(vec![package_name])
}

pub fn resolve_single_package(metadata: &Value) -> Result<String> {
    let cwd = std::env::current_dir().context("Failed to read current directory")?;
    let cwd_canon = cwd.canonicalize().context("Failed to canonicalize cwd")?;
    let packages = cargo_meta::workspace_packages(metadata)?;

    if let Some(pkg) = packages.iter().find(|pkg| {
        pkg.dir
            .canonicalize()
            .is_ok_and(|manifest_canon| manifest_canon == cwd_canon)
    }) {
        return Ok(pkg.name.clone());
    }

    if packages.len() == 1 {
        return Ok(packages[0].name.clone());
    }

    quench_core::bail!("Could not determine release target. Use --package <name> or --all")
}

/// A `publish = false` library that is not a docker package: there is nothing
/// to release, so it never gets a release tag.
fn is_untracked(config: &Config, pkg: &cargo_meta::WorkspacePackage) -> bool {
    pkg.publish_disabled() && !is_docker_package(config, &pkg.name)
}

/// Whether any untracked workspace library `package` depends on (directly or
/// not) has changed since `package`'s own last tag.
fn untracked_dependency_changed(
    config: &Config,
    workspace: &[cargo_meta::WorkspacePackage],
    workspace_root: &Path,
    dep_graph: &HashMap<String, Vec<String>>,
    package: &str,
    last_tag: &str,
) -> Result<bool> {
    let mut visited = HashSet::new();
    get_transitive_dependencies(package, dep_graph, &mut visited);
    for dep in workspace
        .iter()
        .filter(|pkg| visited.contains(&pkg.name) && is_untracked(config, pkg))
    {
        if package_changed_since_tag(
            workspace_root,
            &dep.dir,
            last_tag,
            &config.release.extra_file_types,
        )? {
            return Ok(true);
        }
    }
    Ok(false)
}

#[allow(clippy::too_many_lines)]
pub fn build_release_plan(
    config: &Config,
    metadata: &Value,
    targets: &[String],
) -> Result<Vec<ReleasePlanItem>> {
    let workspace = cargo_meta::workspace_packages(metadata)?;
    let workspace_root = cargo_meta::workspace_root(metadata)?;
    let package_deps = collect_package_dependencies(metadata)?;
    let dep_graph: HashMap<String, Vec<String>> = package_deps
        .iter()
        .map(|(name, deps)| (name.clone(), deps.member_deps.clone()))
        .collect();

    // Include transitive dependencies of targets
    let mut all_targets: HashSet<String> = targets.iter().cloned().collect();
    for target in targets {
        let mut visited = HashSet::new();
        get_transitive_dependencies(target, &dep_graph, &mut visited);
        all_targets.extend(visited);
    }
    let mut all_targets: Vec<String> = all_targets.into_iter().collect();
    all_targets.sort(); // a plan that reads the same on every run

    // Identify which packages actually need release (have changes or dependencies changed)
    let mut packages_to_release: HashSet<String> = HashSet::new();
    let mut packages_with_changes: HashSet<String> = HashSet::new();
    // Diffing the root Cargo.toml against a tag is shared work across every
    // package still tagged from that same point, so cache it per tag rather
    // than re-running `git show` + reparsing once per package.
    let mut workspace_dep_changes_by_tag: HashMap<String, HashSet<String>> = HashMap::new();

    for package_name in &all_targets {
        let pkg = workspace
            .iter()
            .find(|pkg| &pkg.name == package_name)
            .with_context(|| format!("Package '{package_name}' not found in workspace metadata"))?;

        // Never tagged and never will be: nothing to publish or image to build.
        // It still matters, but through its dependents - each is compared with
        // its own last tag below - so it is not "changed" just for lacking one.
        if is_untracked(config, pkg) {
            continue;
        }

        if let Some(last_tag) = latest_package_tag(package_name)? {
            let dir_changed = package_changed_since_tag(
                &workspace_root,
                &pkg.dir,
                &last_tag,
                &config.release.extra_file_types,
            )? || untracked_dependency_changed(
                config,
                &workspace,
                &workspace_root,
                &dep_graph,
                package_name,
                &last_tag,
            )?;

            if !workspace_dep_changes_by_tag.contains_key(&last_tag) {
                let changed = changed_workspace_dependencies(&workspace_root, &last_tag)?;
                workspace_dep_changes_by_tag.insert(last_tag.clone(), changed);
            }
            let changed_workspace_deps = &workspace_dep_changes_by_tag[&last_tag];
            let external_dep_changed = package_deps.get(package_name).is_some_and(|deps| {
                deps.external_workspace_deps
                    .iter()
                    .any(|dep| changed_workspace_deps.contains(dep))
            });

            if dir_changed || external_dep_changed {
                packages_to_release.insert(package_name.clone());
                packages_with_changes.insert(package_name.clone());
            }
        } else {
            // First release
            packages_to_release.insert(package_name.clone());
            packages_with_changes.insert(package_name.clone());
        }
    }

    // Auto-bump packages that depend on modified packages
    loop {
        let mut changed = false;
        for package_name in &all_targets {
            if packages_to_release.contains(package_name) {
                continue;
            }
            if let Some(deps) = dep_graph.get(package_name)
                && deps.iter().any(|dep| packages_with_changes.contains(dep))
            {
                packages_to_release.insert(package_name.clone());
                packages_with_changes.insert(package_name.clone());
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }

    // Layers cover every target and its transitive dependencies, not just
    // the ones that need release - `--dry-run` shows the whole graph in
    // dependency order, including packages already up to date.
    let layers = compute_package_layers(&all_targets, &release_order_graph(&package_deps));

    // Build plan items
    let mut plan = Vec::new();
    for package_name in &all_targets {
        let pkg = workspace
            .iter()
            .find(|pkg| &pkg.name == package_name)
            .with_context(|| format!("Package '{package_name}' not found in workspace metadata"))?;
        let kind = release_kind(config, package_name, pkg.publish_disabled());

        let needs_release = packages_to_release.contains(package_name);

        // A `publish = false` package is real (a docker package's own
        // private dependency, say) and still counts for change-detection -
        // its dependents above have already been flagged for release if it
        // changed - but there is nothing for `cargo publish` to do with it,
        // in a real run or in the dry-run graph. Only worth a note when it
        // would otherwise have been part of a real run.
        if matches!(kind, ReleaseKind::Cargo) && pkg.publish_disabled() {
            if needs_release {
                println!("Skipping {package_name}: `publish = false`, not cargo-publishable");
            }
            continue;
        }

        let current_version = pkg.version.clone();
        let install_after_publish = should_install_package(config, package_name);
        let layer = layers.get(package_name).copied().unwrap_or(0);

        if !needs_release {
            // Already released at its current version (or never configured
            // to publish anything different) - shown as-is for the full
            // graph, untouched by a real run.
            plan.push(ReleasePlanItem {
                package: package_name.clone(),
                from_version: current_version.clone(),
                to_version: current_version.clone(),
                kind,
                tag_to_create: package_tag_name(package_name, &current_version),
                bump_version: false,
                install_after_publish,
                layer,
                needs_release: false,
            });
            continue;
        }

        let current_version_tag = package_tag_name(package_name, &current_version);
        let current_version_tag_exists = tag_exists(&current_version_tag)?;

        if latest_package_tag(package_name)?.is_some() && current_version_tag_exists {
            let next_version = bump_patch(&current_version)?;
            plan.push(ReleasePlanItem {
                package: package_name.clone(),
                from_version: current_version,
                to_version: next_version.clone(),
                kind,
                tag_to_create: package_tag_name(package_name, &next_version),
                bump_version: true,
                install_after_publish,
                layer,
                needs_release: true,
            });
        } else {
            // Either never released before, or the manifest's version was
            // already bumped ahead of the last tag by hand - either way the
            // current version is what should be tagged, not a further bump.
            plan.push(ReleasePlanItem {
                package: package_name.clone(),
                from_version: current_version.clone(),
                to_version: current_version.clone(),
                kind,
                tag_to_create: current_version_tag,
                bump_version: false,
                install_after_publish,
                layer,
                needs_release: true,
            });
        }
    }

    Ok(plan)
}

pub fn latest_package_tag(package: &str) -> Result<Option<String>> {
    let pattern = format!("{package}-v*");
    let output = Command::new("git")
        .args(["tag", "--list", &pattern, "--sort=-v:refname"])
        .output()
        .with_context(|| format!("Failed to execute git tag --list {pattern}"))?;
    if !output.status.success() {
        quench_core::bail!("git tag --list {pattern} failed");
    }

    let tag = String::from_utf8(output.stdout)
        .context("Invalid UTF-8 in git tag output")?
        .lines()
        .next()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(ToOwned::to_owned);
    Ok(tag)
}

pub fn package_changed_since_tag(
    workspace_root: &Path,
    package_dir: &Path,
    tag: &str,
    extra_file_types: &[String],
) -> Result<bool> {
    let relative_dir = package_dir.strip_prefix(workspace_root).with_context(|| {
        format!(
            "Package dir {} is not under workspace root {}",
            package_dir.display(),
            workspace_root.display()
        )
    })?;
    let range = format!("{tag}..HEAD");
    let pathspec = relative_dir
        .to_str()
        .context("Package path is not valid UTF-8 for git pathspec")?;

    let output = Command::new("git")
        .args(["diff", "--name-only", &range, "--", pathspec])
        .output()
        .with_context(|| format!("Failed to execute git diff --name-only {range} -- {pathspec}"))?;

    if !output.status.success() {
        quench_core::bail!("git diff --name-only {range} -- {pathspec} failed");
    }

    let has_changes = String::from_utf8(output.stdout)
        .context("Invalid UTF-8 in git diff output")?
        .lines()
        .any(|file| {
            is_release_relevant_file(file) || is_extra_release_file(file, extra_file_types)
        });
    Ok(has_changes)
}

/// Reads `relative_path` as it existed at `tag`, via `git show`.
///
/// Returns `Ok(None)` when the path did not exist in the tree at `tag` (e.g.
/// a tag inherited from before a workspace root manifest was introduced, as
/// happens when a package's history was extracted from a larger repo).
pub fn git_show_file_at_tag(
    workspace_root: &Path,
    tag: &str,
    relative_path: &str,
) -> Result<Option<String>> {
    let spec = format!("{tag}:{relative_path}");
    let output = Command::new("git")
        .args(["show", &spec])
        .current_dir(workspace_root)
        .output()
        .with_context(|| format!("Failed to execute git show {spec}"))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        if stderr.contains("does not exist in") || stderr.contains("exists on disk, but not in") {
            return Ok(None);
        }
        quench_core::bail!("git show {spec} failed: {}", stderr.trim());
    }

    String::from_utf8(output.stdout)
        .context("Invalid UTF-8 in git show output")
        .map(Some)
}

pub fn workspace_dependencies_table(content: &str) -> Result<HashMap<String, quench_serde::Value>> {
    let doc: quench_serde::Value =
        quench_serde::toml::from_str(content).context("Failed to parse workspace Cargo.toml")?;
    Ok(doc
        .get("workspace")
        .and_then(|w| w.get("dependencies"))
        .and_then(quench_serde::Value::as_object)
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .collect())
}

/// Names of `[workspace.dependencies]` entries whose version, features, or
/// registry changed between `tag` and HEAD.
///
/// Any package pulling one of
/// these in via `{ workspace = true }` publishes a different dependency
/// even though nothing in that package's own directory was touched.
pub fn changed_workspace_dependencies(workspace_root: &Path, tag: &str) -> Result<HashSet<String>> {
    let Some(old_content) = git_show_file_at_tag(workspace_root, tag, "Cargo.toml")? else {
        // No root manifest at `tag` to diff against (e.g. a tag from before
        // this workspace's history was extracted into its own repo). Fall
        // back to per-package directory diffing rather than failing outright.
        return Ok(HashSet::new());
    };
    let new_content = fs::read_to_string(workspace_root.join("Cargo.toml")).with_context(|| {
        format!(
            "Failed to read {}",
            workspace_root.join("Cargo.toml").display()
        )
    })?;

    let old_deps = workspace_dependencies_table(&old_content)?;
    let new_deps = workspace_dependencies_table(&new_content)?;

    Ok(new_deps
        .into_iter()
        .filter(|(name, value)| old_deps.get(name) != Some(value))
        .map(|(name, _)| name)
        .collect())
}

/// Parses every workspace member's manifest once, splitting each package's
/// dependencies into other members and external workspace-pinned crates.
///
/// Member dependencies are tracked by source-code diff; external crates
/// pinned via `{ workspace = true }` are tracked by diffing
/// the root `[workspace.dependencies]` table instead, since their version
/// never lives inside the package's own directory.
pub fn collect_package_dependencies(
    metadata: &Value,
) -> Result<HashMap<String, PackageDependencies>> {
    let packages = cargo_meta::workspace_packages(metadata)?;
    let member_names: HashSet<&str> = packages.iter().map(|pkg| pkg.name.as_str()).collect();
    let mut result = HashMap::new();

    for pkg in &packages {
        let manifest_content = fs::read_to_string(&pkg.manifest)
            .with_context(|| format!("Failed to read manifest at {}", pkg.manifest.display()))?;
        let manifest_value: quench_serde::Value = quench_serde::toml::from_str(&manifest_content)
            .with_context(|| {
            format!("Failed to parse manifest at {}", pkg.manifest.display())
        })?;

        let mut member_deps = Vec::new();
        let mut publish_deps = Vec::new();
        let mut external_workspace_deps = HashSet::new();

        for (is_dev, table) in dependency_tables(&manifest_value) {
            for (dep_name, dep_value) in table {
                if member_names.contains(dep_name.as_str()) {
                    if !member_deps.contains(dep_name) {
                        member_deps.push(dep_name.clone());
                    }
                    if !is_dev && !publish_deps.contains(dep_name) {
                        publish_deps.push(dep_name.clone());
                    }
                    continue;
                }
                let is_workspace_true = dep_value
                    .get("workspace")
                    .and_then(quench_serde::Value::as_bool)
                    .unwrap_or(false);
                if is_workspace_true {
                    external_workspace_deps.insert(dep_name.clone());
                }
            }
        }

        result.insert(
            pkg.name.clone(),
            PackageDependencies {
                member_deps,
                publish_deps,
                external_workspace_deps,
            },
        );
    }

    Ok(result)
}

/// Every dependency table of a manifest as `(is_dev, entries)`: the three top-level ones, and the
/// same three under each `[target.<cfg>]`.
fn dependency_tables(manifest: &quench_serde::Value) -> Vec<(bool, &quench_serde::Map)> {
    const TABLES: [(&str, bool); 3] = [
        ("dependencies", false),
        ("build-dependencies", false),
        ("dev-dependencies", true),
    ];
    let mut found = Vec::new();
    let mut scopes = vec![manifest];
    if let Some(targets) = manifest.get("target").and_then(|t| t.as_object()) {
        scopes.extend(targets.values());
    }
    for scope in scopes {
        for (name, is_dev) in TABLES {
            if let Some(table) = scope.get(name).and_then(|d| d.as_object()) {
                found.push((is_dev, table));
            }
        }
    }
    found
}

/// What to say when the `needs_release`-filtered plan is empty. That is a
/// normal outcome (everything is already released), not a failure.
///
/// The full, unfiltered dependency graph is never empty as long as any
/// targets resolved at all, and `--dry-run` prints that directly without
/// calling this (see `release`).
#[must_use]
pub const fn nothing_to_release_message(all: bool) -> &'static str {
    if all {
        "Nothing to release: every package in [release].packages is up to date."
    } else {
        "Nothing to release: the target package has no changes since its last tag."
    }
}

#[must_use]
pub const fn release_action_label(item: &ReleasePlanItem) -> &'static str {
    match item.kind {
        ReleaseKind::Docker => "docker release",
        ReleaseKind::Cargo if item.install_after_publish => "cargo publish + install",
        ReleaseKind::Cargo => "cargo publish",
        ReleaseKind::CargoAndDocker if item.install_after_publish => {
            "cargo publish + install + docker release"
        }
        ReleaseKind::CargoAndDocker => "cargo publish + docker release",
    }
}

pub fn bump_patch_versions(metadata: &Value, plan: &[ReleasePlanItem]) -> Result<Vec<PathBuf>> {
    let workspace = cargo_meta::workspace_packages(metadata)?;
    let mut manifests = Vec::new();

    for item in plan {
        if !item.bump_version {
            continue;
        }

        let pkg = workspace
            .iter()
            .find(|pkg| pkg.name.as_str() == item.package.as_str())
            .with_context(|| {
                format!("Package '{}' not found in workspace metadata", item.package)
            })?;

        set_manifest_version(&pkg.manifest, &item.to_version)?;
        manifests.push(pkg.manifest.clone());
    }

    Ok(manifests)
}

pub fn set_manifest_version(path: &Path, version: &str) -> Result<()> {
    let content = fs::read_to_string(path)
        .with_context(|| format!("Failed to read manifest at {}", path.display()))?;

    let updated = with_package_version(&content, version)
        .with_context(|| format!("No [package] version found in {}", path.display()))?;

    fs::write(path, updated)
        .with_context(|| format!("Failed to write manifest at {}", path.display()))?;

    Ok(())
}

/// `manifest` with the `version` of its `[package]` table replaced.
///
/// Everything else stays exactly as it was (comments, spacing, order), and a trailing comment on the line is
/// kept. `None` when there is no `[package]` table with a `version` key.
#[must_use]
pub fn with_package_version(manifest: &str, version: &str) -> Option<String> {
    with_table_version(manifest, "[package]", version)
}

/// Like [`with_package_version`] for the `version` key of any one table (`[workspace.package]`, say).
#[must_use]
pub fn with_table_version(manifest: &str, table: &str, version: &str) -> Option<String> {
    let mut in_package = false;
    let mut out = String::with_capacity(manifest.len() + 8);
    let mut done = false;
    for line in manifest.split_inclusive('\n') {
        let trimmed = line.trim_start();
        if trimmed.starts_with('[') {
            in_package = trimmed.trim_end().split('#').next().map(str::trim_end) == Some(table);
        } else if in_package
            && !done
            && let Some(rest) = trimmed.strip_prefix("version")
            && let Some(value) = rest.trim_start().strip_prefix('=')
        {
            let indent = &line[..line.len() - trimmed.len()];
            let value = value.trim_start();
            // The value is a string, or an inline table such as `{ workspace = true }`; keep a trailing comment.
            let end = value_end(value);
            let comment = value[end..].trim_end_matches(['\r', '\n']);
            let newline = &line[line.trim_end_matches(['\r', '\n']).len()..];
            {
                use std::fmt::Write as _;
                let _ = write!(out, "{indent}version = \"{version}\"{comment}{newline}");
            }
            done = true;
            continue;
        }
        out.push_str(line);
    }
    done.then_some(out)
}

/// Where the TOML value at the start of `text` ends: past the closing quote or brace.
fn value_end(text: &str) -> usize {
    let mut chars = text.char_indices();
    match chars.next() {
        Some((_, quote @ ('"' | '\''))) => chars
            .find(|(_, c)| *c == quote)
            .map_or(text.len(), |(i, _)| i + 1),
        Some((_, '{')) => text.find('}').map_or(text.len(), |i| i + 1),
        _ => text.find(['#', '\r', '\n']).unwrap_or(text.len()),
    }
}

pub fn bump_patch(version: &str) -> Result<String> {
    let mut parts = version.split('.');
    let major = parts
        .next()
        .context("Invalid version: missing major")?
        .parse::<u64>()
        .context("Invalid version major")?;
    let minor = parts
        .next()
        .context("Invalid version: missing minor")?
        .parse::<u64>()
        .context("Invalid version minor")?;
    let patch = parts
        .next()
        .context("Invalid version: missing patch")?
        .parse::<u64>()
        .context("Invalid version patch")?;

    if parts.next().is_some() {
        quench_core::bail!("Invalid version format '{version}', expected MAJOR.MINOR.PATCH");
    }

    Ok(format!("{major}.{minor}.{}", patch + 1))
}

fn run_build_for_bumped_packages(plan: &[ReleasePlanItem]) -> Result<()> {
    let packages: Vec<&str> = plan
        .iter()
        .filter(|item| item.bump_version)
        .map(|item| item.package.as_str())
        .collect();

    if packages.is_empty() {
        return Ok(());
    }

    // One cargo invocation for every bumped package rather than one per
    // package: a single call lets cargo's own scheduler build the shared
    // dependency graph once and parallelize independent packages itself,
    // instead of anvil serializing N separate `cargo build` processes that
    // each re-resolve the unit graph from scratch.
    let mut cmd = Command::new("cargo");
    cmd.arg("build");
    for package in &packages {
        cmd.arg("--package").arg(package);
    }

    let label = if let [only] = packages[..] {
        format!("build ({only})")
    } else {
        format!("build ({} packages)", packages.len())
    };
    run_command(cmd, &label)
}

/// Reproduces the message anvil always used before `[release].commit_message_template`
/// existed, so an `.anvil.toml` that doesn't set one sees no change in behavior.
pub const DEFAULT_COMMIT_MESSAGE_TEMPLATE: &str = "release: bump package versions ({summary})";

/// Renders `[release].commit_message_template` against the bumped packages.
///
/// `plan` may also hold `needs_release` items that were never
/// version-bumped (a first release, tagged as-is), which have nothing to
/// say here.
///
/// Placeholders, replaced literally (no templating engine - one commit
/// message doesn't need one):
/// - `{summary}`: `pkg vX.Y.Z, pkg2 vX.Y.Z`, comma-joined - the whole
///   default message's content.
/// - `{changelog}`: the same packages, one `- pkg vX.Y.Z` bullet per line -
///   for a template that wants a multi-line commit body.
/// - `{count}`: how many packages were bumped.
// These are literal placeholder tokens substituted via `str::replace`, not
// `format!` arguments - clippy's `literal_string_with_formatting_args`
// doesn't know the difference.
#[allow(clippy::literal_string_with_formatting_args)]
#[must_use]
pub fn render_commit_message(template: &str, plan: &[ReleasePlanItem]) -> String {
    let bumped: Vec<&ReleasePlanItem> = plan.iter().filter(|item| item.bump_version).collect();

    let summary = bumped
        .iter()
        .map(|item| format!("{} v{}", item.package, item.to_version))
        .collect::<Vec<_>>()
        .join(", ");
    let changelog = bumped
        .iter()
        .map(|item| format!("- {} v{}", item.package, item.to_version))
        .collect::<Vec<_>>()
        .join("\n");

    template
        .replace("{summary}", &summary)
        .replace("{changelog}", &changelog)
        .replace("{count}", &bumped.len().to_string())
}

fn create_version_commit(
    metadata: &Value,
    manifests: &[PathBuf],
    plan: &[ReleasePlanItem],
    config: &Config,
) -> Result<()> {
    let mut commit_paths = manifests.to_vec();
    let workspace_root = cargo_meta::workspace_root(metadata)?;
    let cargo_lock = workspace_root.join("Cargo.lock");
    if cargo_lock.exists() {
        commit_paths.push(cargo_lock);
    }

    let mut add_cmd = Command::new("git");
    add_cmd.arg("add").args(&commit_paths);
    run_command(add_cmd, "git add version update files")?;

    let template = config
        .release
        .commit_message_template
        .as_deref()
        .unwrap_or(DEFAULT_COMMIT_MESSAGE_TEMPLATE);
    let commit_message = render_commit_message(template, plan);

    let mut commit_cmd = Command::new("git");
    commit_cmd.arg("commit").arg("-m").arg(commit_message);

    commit_cmd.arg("--");
    commit_cmd.args(&commit_paths);
    run_command(commit_cmd, "git commit version update")?;
    Ok(())
}

fn push_version_commit() -> Result<()> {
    let mut push_cmd = Command::new("git");
    push_cmd.arg("push");
    run_command(push_cmd, "git push version update commit")
}

#[must_use]
pub fn package_tag_name(package: &str, version: &str) -> String {
    format!("{package}-v{version}")
}

pub fn tag_exists(tag: &str) -> Result<bool> {
    let output = Command::new("git")
        .args(["tag", "-l", tag])
        .output()
        .with_context(|| format!("Failed to execute git tag -l {tag}"))?;
    if !output.status.success() {
        quench_core::bail!("git tag -l {tag} failed");
    }
    let found = String::from_utf8(output.stdout)
        .context("Invalid UTF-8 in git tag output")?
        .lines()
        .any(|line| line.trim() == tag);
    Ok(found)
}

pub fn ensure_release_tags_absent(plan: &[ReleasePlanItem]) -> Result<()> {
    for item in plan {
        if tag_exists(&item.tag_to_create)? {
            quench_core::bail!("Tag '{}' already exists", item.tag_to_create);
        }
    }
    Ok(())
}

/// Tags one package, immediately after it has been released, and pushes the tag.
///
/// The push matters beyond bookkeeping: `anvil semver-check` diffs against the
/// newest release tag, and CI only sees the tags that reached the remote. A tag
/// that stays local leaves CI comparing against whatever old tag did get pushed.
fn create_release_tag(item: &ReleasePlanItem) -> Result<()> {
    let mut tag_cmd = Command::new("git");
    tag_cmd.arg("tag").arg(&item.tag_to_create);
    run_command(tag_cmd, &format!("git tag {}", item.tag_to_create))?;

    let mut push_cmd = Command::new("git");
    push_cmd.arg("push").arg("origin").arg(&item.tag_to_create);
    run_command(push_cmd, &format!("git push {}", item.tag_to_create))
}

/// How a package is released: a docker package as an image (and also as a crate
/// with `publish_crate = true`, unless its manifest says `publish = false`),
/// any other as a crate.
#[must_use]
pub fn release_kind(config: &Config, package: &str, publish_disabled: bool) -> ReleaseKind {
    if !is_docker_package(config, package) {
        return ReleaseKind::Cargo;
    }
    let publish_crate = config
        .docker
        .modules
        .values()
        .filter_map(|module| module.package_overrides.get(package))
        .any(|o| o.publish_crate);
    if publish_crate && !publish_disabled {
        ReleaseKind::CargoAndDocker
    } else {
        ReleaseKind::Docker
    }
}

#[must_use]
pub fn is_docker_package(config: &Config, package: &str) -> bool {
    config
        .docker
        .modules
        .values()
        .any(|module| module.packages.iter().any(|p| p == package))
}

#[must_use]
pub fn should_install_package(config: &Config, package: &str) -> bool {
    config.install.packages.iter().any(|p| p == package)
}

// Purely internal recursion over a graph this crate always builds with the
// default hasher - genericizing over `BuildHasher` for a private call graph
// like this buys nothing a caller would ever use.
#[allow(clippy::implicit_hasher)]
pub fn get_transitive_dependencies(
    package: &str,
    graph: &HashMap<String, Vec<String>>,
    visited: &mut HashSet<String>,
) {
    if visited.contains(package) {
        return;
    }
    visited.insert(package.to_string());

    if let Some(deps) = graph.get(package) {
        for dep in deps {
            get_transitive_dependencies(dep, graph, visited);
        }
    }
}

/// The graph release order is computed from: the members `cargo publish` needs first
/// (`publish_deps`), plus each `dev-dependencies` edge that does not close a cycle.
///
/// Workspaces are full of dev-dependency cycles (a crate's tests use a test helper that depends
/// on the crate). Publishing never needs the dev side, since a dev-dependency only has to exist
/// in the registry, and the helper is long since there. A dev-dependency on a member that is
/// being published in the same run is still ordered before its dependent, when that can be done.
#[must_use]
#[allow(clippy::implicit_hasher)] // a private call graph built with the default hasher
pub fn release_order_graph(
    package_deps: &HashMap<String, PackageDependencies>,
) -> HashMap<String, Vec<String>> {
    let mut graph: HashMap<String, Vec<String>> = package_deps
        .iter()
        .map(|(name, deps)| (name.clone(), deps.publish_deps.clone()))
        .collect();
    let mut names: Vec<&String> = package_deps.keys().collect();
    names.sort();
    for name in names {
        let mut dev: Vec<&String> = package_deps[name]
            .member_deps
            .iter()
            .filter(|dep| !package_deps[name].publish_deps.contains(dep))
            .collect();
        dev.sort();
        for dep in dev {
            if !reaches(&graph, dep, name) {
                graph.entry(name.clone()).or_default().push(dep.clone());
            }
        }
    }
    graph
}

/// Whether `to` is reachable from `from` by following `graph`'s dependency edges.
fn reaches(graph: &HashMap<String, Vec<String>>, from: &str, to: &str) -> bool {
    let mut seen = HashSet::new();
    let mut stack = vec![from];
    while let Some(node) = stack.pop() {
        if node == to {
            return true;
        }
        if seen.insert(node) {
            stack.extend(graph.get(node).into_iter().flatten().map(String::as_str));
        }
    }
    false
}

/// Each package's layer: 0 for one with no dependencies among `packages`, otherwise one more than
/// its deepest dependency, so everything in a layer can be released once the layers before it are.
///
/// A cycle cannot be ordered; the edge that closes it is ignored, so the result is always finite
/// and independent of the order `packages` is given in.
#[must_use]
#[allow(clippy::implicit_hasher)]
pub fn compute_package_layers(
    packages: &[String],
    graph: &HashMap<String, Vec<String>>,
) -> HashMap<String, usize> {
    fn layer_of<'a>(
        pkg: &'a str,
        members: &HashSet<&'a str>,
        graph: &'a HashMap<String, Vec<String>>,
        layers: &mut HashMap<&'a str, usize>,
        visiting: &mut HashSet<&'a str>,
    ) -> usize {
        if let Some(layer) = layers.get(pkg) {
            return *layer;
        }
        visiting.insert(pkg);
        let mut layer = 0;
        let mut deps: Vec<&str> = graph
            .get(pkg)
            .into_iter()
            .flatten()
            .map(String::as_str)
            .filter(|dep| members.contains(dep) && !visiting.contains(dep))
            .collect();
        deps.sort_unstable();
        for dep in deps {
            layer = layer.max(layer_of(dep, members, graph, layers, visiting) + 1);
        }
        visiting.remove(pkg);
        layers.insert(pkg, layer);
        layer
    }

    let members: HashSet<&str> = packages.iter().map(String::as_str).collect();
    let mut sorted: Vec<&str> = members.iter().copied().collect();
    sorted.sort_unstable();
    let mut layers = HashMap::new();
    let mut visiting = HashSet::new();
    for pkg in sorted {
        layer_of(pkg, &members, graph, &mut layers, &mut visiting);
    }
    layers
        .into_iter()
        .map(|(pkg, layer)| (pkg.to_string(), layer))
        .collect()
}

pub fn print_dry_run_plan_with_layers(plan: &[ReleasePlanItem]) {
    println!("Dry run: planned releases (organized by dependency layers)\n");

    let max_layer = plan.iter().map(|item| item.layer).max().unwrap_or(0);

    for current_layer in 0..=max_layer {
        let layer_items: Vec<_> = plan
            .iter()
            .filter(|item| item.layer == current_layer)
            .collect();
        if layer_items.is_empty() {
            continue;
        }

        println!("Layer {current_layer}:");
        for item in layer_items {
            if !item.needs_release {
                println!("  - {}: {} (up to date)", item.package, item.from_version);
                continue;
            }
            let version_note = if item.bump_version {
                format!("{} -> {}", item.from_version, item.to_version)
            } else {
                format!("{} (no bump; initial package tag)", item.from_version)
            };
            let action = release_action_label(item);
            println!(
                "  - {}: {} ({}), tag: {}",
                item.package, version_note, action, item.tag_to_create
            );
        }
        println!();
    }
}

/// Asks whether to go on. With `yes` it does not ask. An answer can be piped in; but when there is no answer at all
/// (standard input is closed, as in a pipeline that gives none) it must not count as "no" quietly: the release
/// would be reported as done when it did not happen. It says what to pass instead.
fn confirm_release(yes: bool) -> Result<bool> {
    if yes {
        return Ok(true);
    }
    print!("Proceed with release? (yes/no): ");
    io::stdout().flush()?;

    let mut input = String::new();
    if io::stdin().read_line(&mut input)? == 0 {
        quench_core::bail!(
            "no answer to the confirmation (standard input is closed): pass --yes to release without asking"
        );
    }

    Ok(input.trim().eq_ignore_ascii_case("yes") || input.trim().eq_ignore_ascii_case("y"))
}
