//! The dependency view (T939, IDE-25): the dependencies a workspace
//! declares, read from its manifests, with the version each lock file
//! pins.
//!
//! Pure parsing, like the rest of this crate: [`scan`](crate::deps::scan) takes the
//! project's file listing and a reader, and returns one [`Dependency`](crate::deps::Dependency) per
//! declaration with the manifest line that declares it. Nothing here touches
//! the network: versions come only from lock files already on disk, never
//! from a registry.
//!
//! | Ecosystem | Manifests | Sections | Lock files |
//! |---|---|---|---|
//! | Cargo | `Cargo.toml`, and the `[workspace] members` | `dependencies`, `dev-dependencies`, `build-dependencies` (also under `target.<cfg>`), `workspace.dependencies` | `Cargo.lock` |
//! | npm | `package.json`, and its `workspaces` or `pnpm-workspace.yaml` packages | `dependencies`, `devDependencies`, `peerDependencies`, `optionalDependencies` | `package-lock.json`, `pnpm-lock.yaml` |
//! | Python | `pyproject.toml` | PEP 621 `project.dependencies` and `project.optional-dependencies`, PEP 735 `dependency-groups`, Poetry `tool.poetry.dependencies`, `dev-dependencies` and groups | `uv.lock`, `poetry.lock` |
//! | Go | `go.mod` | `require` (direct and `// indirect`) | `go.sum` |

use std::collections::BTreeMap;

use toml::Spanned;
use toml::de::{DeTable, DeValue};

/// The package ecosystem a dependency belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Ecosystem {
    /// Rust: `Cargo.toml`.
    Cargo,
    /// JavaScript and TypeScript: `package.json`.
    Npm,
    /// Python: `pyproject.toml`.
    Python,
    /// Go: `go.mod`.
    Go,
}

impl Ecosystem {
    /// A short, untranslated name (`cargo`, `npm`, `python`, `go`).
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Cargo => "cargo",
            Self::Npm => "npm",
            Self::Python => "python",
            Self::Go => "go",
        }
    }
}

/// One declared dependency.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Dependency {
    /// Which ecosystem's manifest declares it.
    pub ecosystem: Ecosystem,
    /// The manifest, relative to the project root, with `/` separators.
    pub manifest: String,
    /// The 0-based line of the manifest that declares it.
    pub line: usize,
    /// The section as the manifest names it (`dev-dependencies`,
    /// `target.'cfg(unix)'.dependencies`, `devDependencies`,
    /// `project.optional-dependencies.test`, `require (indirect)`, …).
    pub section: String,
    /// The name it is declared under.
    pub name: String,
    /// The version requirement as written; empty when there is none (a path
    /// or git dependency).
    pub requirement: String,
    /// Where it comes from when not a registry: `path ../x`, `git <url>`,
    /// `workspace`, `package <real name>` for a renamed crate.
    pub source: Option<String>,
    /// Cargo features or Python extras asked for.
    pub features: Vec<String>,
    /// Declared optional (Cargo `optional = true`, Poetry `optional = true`).
    pub optional: bool,
    /// The version (or versions, comma-separated) the lock file pins, when
    /// a lock file is present and names it.
    pub locked: Option<String>,
}

impl Dependency {
    /// A dependency with only its place, section, name and requirement.
    fn new(
        ecosystem: Ecosystem,
        manifest: &str,
        line: usize,
        section: &str,
        name: &str,
        requirement: &str,
    ) -> Self {
        Self {
            ecosystem,
            manifest: manifest.to_string(),
            line,
            section: section.to_string(),
            name: name.to_string(),
            requirement: requirement.to_string(),
            source: None,
            features: Vec::new(),
            optional: false,
            locked: None,
        }
    }
}

/// Every dependency the project declares: the root `Cargo.toml` and its
/// workspace members, the root `package.json` and its workspace packages,
/// the root `pyproject.toml` and the root `go.mod`, each with its lock
/// file's version. `files` is the project's file listing, relative and
/// `/`-separated (used only to expand workspace member globs); `read`
/// returns a project-relative file's text, or `None` when it is missing.
/// The result is in manifest order (root first, then members by path),
/// and by line within a manifest.
#[must_use]
pub fn scan(files: &[&str], read: &dyn Fn(&str) -> Option<String>) -> Vec<Dependency> {
    let mut out = Vec::new();
    out.extend(scan_cargo(files, read));
    out.extend(scan_npm(files, read));
    if let Some(text) = read("pyproject.toml") {
        let mut deps = parse_pyproject("pyproject.toml", &text);
        let lock = read("uv.lock")
            .or_else(|| read("poetry.lock"))
            .map_or_default(|t| python_lock(&t));
        for d in &mut deps {
            d.locked = lock.get(&normalize_python(&d.name)).cloned();
        }
        out.extend(deps);
    }
    if let Some(text) = read("go.mod") {
        let mut deps = parse_go_mod("go.mod", &text);
        if let Some(sum) = read("go.sum") {
            for d in &mut deps {
                d.locked = go_sum_version(&sum, &d.name, &d.requirement);
            }
        }
        out.extend(deps);
    }
    out
}

// ----- Cargo -----------------------------------------------------------------

/// The root `Cargo.toml` and its workspace members, with `Cargo.lock`.
fn scan_cargo(files: &[&str], read: &dyn Fn(&str) -> Option<String>) -> Vec<Dependency> {
    let Some(root) = read("Cargo.toml") else {
        return Vec::new();
    };
    let (members, exclude) = cargo_members(&root);
    let workspace = cargo_workspace_requirements(&root);
    let mut out = parse_cargo_manifest("Cargo.toml", &root, &workspace);
    let mut dirs = expand_members(files, &members, &exclude, "Cargo.toml");
    dirs.retain(|d| !d.is_empty());
    for dir in dirs {
        let manifest = format!("{dir}/Cargo.toml");
        if let Some(text) = read(&manifest) {
            out.extend(parse_cargo_manifest(&manifest, &text, &workspace));
        }
    }
    if let Some(lock) = read("Cargo.lock") {
        let versions = lock_packages(&lock, str::to_string);
        for d in &mut out {
            let crate_name = d
                .source
                .as_deref()
                .and_then(|s| s.strip_prefix("package "))
                .unwrap_or(&d.name);
            d.locked = versions.get(crate_name).cloned();
        }
    }
    out
}

/// `[workspace] members` and `exclude` of a root manifest.
fn cargo_members(text: &str) -> (Vec<String>, Vec<String>) {
    let Ok(doc) = text.parse::<toml::Table>() else {
        return (Vec::new(), Vec::new());
    };
    let list = |key: &str| -> Vec<String> {
        doc.get("workspace")
            .and_then(|w| w.get(key))
            .and_then(toml::Value::as_array)
            .map_or_default(|a| {
                a.iter()
                    .filter_map(toml::Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
    };
    (list("members"), list("exclude"))
}

/// The requirement of each `[workspace.dependencies]` entry, for members that
/// say `workspace = true`.
fn cargo_workspace_requirements(text: &str) -> BTreeMap<String, String> {
    let Ok(doc) = text.parse::<toml::Table>() else {
        return BTreeMap::new();
    };
    let Some(deps) = doc
        .get("workspace")
        .and_then(|w| w.get("dependencies"))
        .and_then(toml::Value::as_table)
    else {
        return BTreeMap::new();
    };
    deps.iter()
        .filter_map(|(name, v)| {
            let req = match v {
                toml::Value::String(s) => s.clone(),
                toml::Value::Table(t) => t.get("version")?.as_str()?.to_string(),
                _ => return None,
            };
            Some((name.clone(), req))
        })
        .collect()
}

/// The dependency tables of one `Cargo.toml` named `manifest`. `workspace`
/// gives the requirement of a `workspace = true` entry. A manifest that does
/// not parse declares nothing.
#[must_use]
pub fn parse_cargo_manifest(
    manifest: &str,
    text: &str,
    workspace: &BTreeMap<String, String>,
) -> Vec<Dependency> {
    let Ok(doc) = DeTable::parse(text) else {
        return Vec::new();
    };
    let doc = doc.get_ref();
    let mut out = Vec::new();
    for kind in KINDS {
        if let Some(t) = table(doc, kind) {
            cargo_table(manifest, text, kind, t, workspace, &mut out);
        }
    }
    if let Some(targets) = table(doc, "target") {
        for (cfg, body) in targets {
            let DeValue::Table(body) = body.get_ref() else {
                continue;
            };
            for kind in KINDS {
                if let Some(t) = table(body, kind) {
                    let section = format!("target.{}.{kind}", toml_key(cfg.get_ref()));
                    cargo_table(manifest, text, &section, t, workspace, &mut out);
                }
            }
        }
    }
    if let Some(t) = table(doc, "workspace").and_then(|w| table(w, "dependencies")) {
        cargo_table(
            manifest,
            text,
            "workspace.dependencies",
            t,
            workspace,
            &mut out,
        );
    }
    out.sort_by_key(|d| d.line);
    out
}

/// `key` as a TOML table header writes it: bare when it can be, else in
/// single quotes (`'cfg(unix)'`).
fn toml_key(key: &str) -> String {
    if !key.is_empty()
        && key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
    {
        key.to_string()
    } else {
        format!("'{key}'")
    }
}

/// The three Cargo dependency kinds, as their tables are named.
const KINDS: [&str; 3] = ["dependencies", "dev-dependencies", "build-dependencies"];

/// The sub-table `key` of `t`, when it is a table.
fn table<'a, 'i>(t: &'a DeTable<'i>, key: &str) -> Option<&'a DeTable<'i>> {
    match t.get(key)?.get_ref() {
        DeValue::Table(inner) => Some(inner),
        _ => None,
    }
}

/// The string at `key` of `t`.
fn string<'a>(t: &'a DeTable<'_>, key: &str) -> Option<&'a str> {
    t.get(key)?.get_ref().as_str()
}

/// The strings of the array at `key` of `t`.
fn strings(t: &DeTable<'_>, key: &str) -> Vec<String> {
    match t.get(key).map(Spanned::get_ref) {
        Some(DeValue::Array(a)) => a
            .iter()
            .filter_map(|v| v.get_ref().as_str())
            .map(str::to_string)
            .collect(),
        _ => Vec::new(),
    }
}

/// The 0-based line of byte offset `at` in `text`.
fn line_of(text: &str, at: usize) -> usize {
    text.get(..at)
        .unwrap_or(text)
        .bytes()
        .filter(|b| *b == b'\n')
        .count()
}

/// One Cargo dependency table's entries.
fn cargo_table(
    manifest: &str,
    text: &str,
    section: &str,
    t: &DeTable<'_>,
    workspace: &BTreeMap<String, String>,
    out: &mut Vec<Dependency>,
) {
    for (key, value) in t {
        let name = key.get_ref().as_ref();
        let line = line_of(text, key.span().start);
        let mut d = Dependency::new(Ecosystem::Cargo, manifest, line, section, name, "");
        match value.get_ref() {
            DeValue::String(req) => d.requirement = req.to_string(),
            DeValue::Table(spec) => {
                d.requirement = string(spec, "version").unwrap_or("").to_string();
                d.features = strings(spec, "features");
                d.optional = spec.get("optional").and_then(|v| v.get_ref().as_bool()) == Some(true);
                if spec.get("workspace").and_then(|v| v.get_ref().as_bool()) == Some(true) {
                    d.source = Some("workspace".to_string());
                    if let Some(req) = workspace.get(name) {
                        d.requirement.clone_from(req);
                    }
                } else if let Some(path) = string(spec, "path") {
                    d.source = Some(format!("path {path}"));
                } else if let Some(git) = string(spec, "git") {
                    d.source = Some(format!("git {git}"));
                }
                if let Some(real) = string(spec, "package") {
                    d.source = Some(format!("package {real}"));
                }
            }
            _ => continue,
        }
        out.push(d);
    }
}

/// `[[package]]` names and versions of a TOML lock file (`Cargo.lock`,
/// `uv.lock`, `poetry.lock`), keyed by `key(name)`; several versions of
/// one name are joined with `, `.
fn lock_packages(text: &str, key: impl Fn(&str) -> String) -> BTreeMap<String, String> {
    let Ok(doc) = text.parse::<toml::Table>() else {
        return BTreeMap::new();
    };
    let mut out: BTreeMap<String, String> = BTreeMap::new();
    let packages = doc.get("package").and_then(toml::Value::as_array);
    for p in packages.into_iter().flatten() {
        let (Some(name), Some(version)) = (
            p.get("name").and_then(toml::Value::as_str),
            p.get("version").and_then(toml::Value::as_str),
        ) else {
            continue;
        };
        let entry = out.entry(key(name)).or_default();
        if entry.split(", ").any(|v| v == version) {
            continue;
        }
        if !entry.is_empty() {
            entry.push_str(", ");
        }
        entry.push_str(version);
    }
    out
}

// ----- npm -------------------------------------------------------------------

/// The four `package.json` dependency sections.
const NPM_SECTIONS: [&str; 4] = [
    "dependencies",
    "devDependencies",
    "peerDependencies",
    "optionalDependencies",
];

/// The root `package.json` and its workspace packages, with the lock file.
fn scan_npm(files: &[&str], read: &dyn Fn(&str) -> Option<String>) -> Vec<Dependency> {
    let Some(root) = read("package.json") else {
        return Vec::new();
    };
    let mut patterns = npm_workspaces(&root);
    if let Some(yaml) = read("pnpm-workspace.yaml") {
        patterns.extend(pnpm_workspaces(&yaml));
    }
    let (include, exclude): (Vec<String>, Vec<String>) =
        patterns.into_iter().partition(|p| !p.starts_with('!'));
    let exclude: Vec<String> = exclude
        .iter()
        .map(|p| p.trim_start_matches('!').to_string())
        .collect();
    let mut dirs = vec![String::new()];
    dirs.extend(
        expand_members(files, &include, &exclude, "package.json")
            .into_iter()
            .filter(|d| !d.is_empty()),
    );
    let package_lock =
        read("package-lock.json").and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok());
    let pnpm_lock =
        read("pnpm-lock.yaml").and_then(|t| serde_norway::from_str::<serde_norway::Value>(&t).ok());
    let mut out = Vec::new();
    for dir in dirs {
        let manifest = if dir.is_empty() {
            "package.json".to_string()
        } else {
            format!("{dir}/package.json")
        };
        let Some(text) = read(&manifest) else {
            continue;
        };
        let mut deps = parse_package_json(&manifest, &text);
        for d in &mut deps {
            d.locked = package_lock
                .as_ref()
                .and_then(|l| package_lock_version(l, &dir, &d.name))
                .or_else(|| {
                    pnpm_lock
                        .as_ref()
                        .and_then(|l| pnpm_lock_version(l, &dir, &d.section, &d.name))
                });
        }
        out.extend(deps);
    }
    out
}

/// The `workspaces` globs of a `package.json` (an array, or Yarn's
/// `{ "packages": [...] }`).
fn npm_workspaces(text: &str) -> Vec<String> {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(text) else {
        return Vec::new();
    };
    let list = match v.get("workspaces") {
        Some(serde_json::Value::Array(a)) => Some(a),
        Some(o @ serde_json::Value::Object(_)) => o.get("packages").and_then(|p| p.as_array()),
        _ => None,
    };
    list.into_iter()
        .flatten()
        .filter_map(serde_json::Value::as_str)
        .map(str::to_string)
        .collect()
}

/// The `packages` globs of a `pnpm-workspace.yaml`.
fn pnpm_workspaces(text: &str) -> Vec<String> {
    let Ok(v) = serde_norway::from_str::<serde_norway::Value>(text) else {
        return Vec::new();
    };
    v.get("packages")
        .and_then(serde_norway::Value::as_sequence)
        .into_iter()
        .flatten()
        .filter_map(serde_norway::Value::as_str)
        .map(str::to_string)
        .collect()
}

/// The dependency sections of one `package.json` named `manifest`. A file that
/// does not parse declares nothing.
#[must_use]
pub fn parse_package_json(manifest: &str, text: &str) -> Vec<Dependency> {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(text) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for section in NPM_SECTIONS {
        let Some(obj) = v.get(section).and_then(serde_json::Value::as_object) else {
            continue;
        };
        let start = json_key(text, section, 0).unwrap_or(0);
        for (name, req) in obj {
            let at = json_key(text, name, start).unwrap_or(start);
            let req = req.as_str().unwrap_or("");
            out.push(Dependency::new(
                Ecosystem::Npm,
                manifest,
                line_of(text, at),
                section,
                name,
                req,
            ));
        }
    }
    out.sort_by_key(|d| d.line);
    out
}

/// The byte offset of the first `"key"` followed by a colon at or after
/// `from`.
fn json_key(text: &str, key: &str, from: usize) -> Option<usize> {
    let quoted = serde_json::to_string(key).ok()?;
    let mut at = from;
    loop {
        let rest = text.get(at..)?;
        let found = rest.find(&quoted)?;
        let start = at.checked_add(found)?;
        let after = start.checked_add(quoted.len())?;
        if text.get(after..)?.trim_start().starts_with(':') {
            return Some(start);
        }
        at = after;
    }
}

/// The version `package-lock.json` (v2 and v3 `packages`, or v1
/// `dependencies`) pins for `name` as installed for the package in `dir`.
fn package_lock_version(lock: &serde_json::Value, dir: &str, name: &str) -> Option<String> {
    let version = |v: &serde_json::Value| v.get("version")?.as_str().map(str::to_string);
    if let Some(packages) = lock.get("packages") {
        let nested = (!dir.is_empty())
            .then(|| packages.get(format!("{dir}/node_modules/{name}")))
            .flatten();
        if let Some(v) = nested
            .or_else(|| packages.get(format!("node_modules/{name}")))
            .and_then(version)
        {
            return Some(v);
        }
    }
    lock.get("dependencies")?.get(name).and_then(version)
}

/// The version `pnpm-lock.yaml` pins for `name` in `section` of the
/// importer `dir` (lock format 6 and later), or at the top level (format 5).
/// A peer-dependency suffix (`1.2.3(react@18.2.0)`) is dropped.
fn pnpm_lock_version(
    lock: &serde_norway::Value,
    dir: &str,
    section: &str,
    name: &str,
) -> Option<String> {
    let importer = if dir.is_empty() { "." } else { dir };
    let holder = lock
        .get("importers")
        .and_then(|i| i.get(importer))
        .unwrap_or(lock);
    let entry = holder.get(section)?.get(name)?;
    let raw = entry
        .get("version")
        .and_then(serde_norway::Value::as_str)
        .or_else(|| entry.as_str())?;
    let bare = raw.split('(').next().unwrap_or(raw);
    Some(bare.to_string())
}

// ----- Python ------------------------------------------------------------------

/// The dependencies of a `pyproject.toml` named `manifest`: PEP 621, PEP 735
/// and Poetry. Poetry's `python` entry is the interpreter, not a package, and
/// is left out. A file that does not parse declares nothing.
#[must_use]
pub fn parse_pyproject(manifest: &str, text: &str) -> Vec<Dependency> {
    let Ok(doc) = DeTable::parse(text) else {
        return Vec::new();
    };
    let doc = doc.get_ref();
    let mut out = Vec::new();
    if let Some(project) = table(doc, "project") {
        if let Some(DeValue::Array(list)) = project.get("dependencies").map(Spanned::get_ref) {
            pep508_list(manifest, text, "project.dependencies", list, &mut out);
        }
        if let Some(groups) = table(project, "optional-dependencies") {
            for (group, list) in groups {
                if let DeValue::Array(list) = list.get_ref() {
                    let section = format!("project.optional-dependencies.{}", group.get_ref());
                    pep508_list(manifest, text, &section, list, &mut out);
                }
            }
        }
    }
    if let Some(groups) = table(doc, "dependency-groups") {
        for (group, list) in groups {
            if let DeValue::Array(list) = list.get_ref() {
                let section = format!("dependency-groups.{}", group.get_ref());
                pep508_list(manifest, text, &section, list, &mut out);
            }
        }
    }
    if let Some(poetry) = table(doc, "tool").and_then(|t| table(t, "poetry")) {
        for kind in ["dependencies", "dev-dependencies"] {
            if let Some(t) = table(poetry, kind) {
                poetry_table(manifest, text, &format!("tool.poetry.{kind}"), t, &mut out);
            }
        }
        if let Some(groups) = table(poetry, "group") {
            for (group, body) in groups {
                let DeValue::Table(body) = body.get_ref() else {
                    continue;
                };
                if let Some(t) = table(body, "dependencies") {
                    let section = format!("tool.poetry.group.{}.dependencies", group.get_ref());
                    poetry_table(manifest, text, &section, t, &mut out);
                }
            }
        }
    }
    out.sort_by_key(|d| d.line);
    out
}

/// One array of PEP 508 requirement strings.
fn pep508_list(
    manifest: &str,
    text: &str,
    section: &str,
    list: &toml::de::DeArray<'_>,
    out: &mut Vec<Dependency>,
) {
    for item in list {
        let Some(spec) = item.get_ref().as_str() else {
            continue; // a PEP 735 `{ include-group = … }`
        };
        let (name, extras, requirement) = split_pep508(spec);
        if name.is_empty() {
            continue;
        }
        let line = line_of(text, item.span().start);
        let mut d = Dependency::new(
            Ecosystem::Python,
            manifest,
            line,
            section,
            name,
            requirement,
        );
        d.features = extras;
        out.push(d);
    }
}

/// A PEP 508 requirement split into its name, its extras and the rest
/// (version specifiers, without environment markers):
/// `requests[socks]>=2.31; python_version>'3.8'` is
/// `("requests", ["socks"], ">=2.31")`.
#[must_use]
pub fn split_pep508(spec: &str) -> (&str, Vec<String>, &str) {
    let spec = spec.split(';').next().unwrap_or(spec).trim();
    let end = spec
        .find(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.')))
        .unwrap_or(spec.len());
    let (name, mut rest) = spec.split_at(end);
    let mut extras = Vec::new();
    if let Some(inner) = rest.trim_start().strip_prefix('[')
        && let Some((list, after)) = inner.split_once(']')
    {
        extras = list
            .split(',')
            .map(str::trim)
            .filter(|e| !e.is_empty())
            .map(str::to_string)
            .collect();
        rest = after;
    }
    (name, extras, rest.trim())
}

/// One Poetry dependency table.
fn poetry_table(
    manifest: &str,
    text: &str,
    section: &str,
    t: &DeTable<'_>,
    out: &mut Vec<Dependency>,
) {
    for (key, value) in t {
        let name = key.get_ref().as_ref();
        if name == "python" {
            continue;
        }
        let line = line_of(text, key.span().start);
        let mut d = Dependency::new(Ecosystem::Python, manifest, line, section, name, "");
        let spec = match value.get_ref() {
            DeValue::String(req) => {
                d.requirement = req.to_string();
                None
            }
            DeValue::Table(spec) => Some(spec),
            // Several constraints for different markers: show the first.
            DeValue::Array(a) => a.iter().find_map(|v| match v.get_ref() {
                DeValue::Table(spec) => Some(spec),
                _ => None,
            }),
            _ => continue,
        };
        if let Some(spec) = spec {
            d.requirement = string(spec, "version").unwrap_or("").to_string();
            d.features = strings(spec, "extras");
            d.optional = spec.get("optional").and_then(|v| v.get_ref().as_bool()) == Some(true);
            if let Some(path) = string(spec, "path") {
                d.source = Some(format!("path {path}"));
            } else if let Some(git) = string(spec, "git") {
                d.source = Some(format!("git {git}"));
            }
        }
        out.push(d);
    }
}

/// A Python package name normalized as PEP 503 does (lowercase, runs of
/// `-`, `_` and `.` become one `-`), for matching a lock file's name.
#[must_use]
pub fn normalize_python(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for c in name.chars() {
        if matches!(c, '-' | '_' | '.') {
            if !out.ends_with('-') {
                out.push('-');
            }
        } else {
            out.push(c.to_ascii_lowercase());
        }
    }
    out
}

/// The versions in a `uv.lock` or `poetry.lock`, by normalized name.
fn python_lock(text: &str) -> BTreeMap<String, String> {
    lock_packages(text, normalize_python)
}

// ----- Go ----------------------------------------------------------------------

/// The `require` directives of a `go.mod` named `manifest`, single-line and
/// block form; a `// indirect` one is in section `require (indirect)`.
#[must_use]
pub fn parse_go_mod(manifest: &str, text: &str) -> Vec<Dependency> {
    let mut out = Vec::new();
    let mut in_block = false;
    for (line, raw) in text.lines().enumerate() {
        let trimmed = raw.trim();
        let spec = if in_block {
            if trimmed.starts_with(')') {
                in_block = false;
                continue;
            }
            trimmed
        } else if let Some(rest) = trimmed.strip_prefix("require") {
            let rest = rest.trim_start();
            if rest.starts_with('(') {
                in_block = true;
                continue;
            }
            if rest.len() == trimmed.len().saturating_sub("require".len()) {
                continue; // "requirement…": not the directive
            }
            rest
        } else {
            continue;
        };
        let (body, comment) = spec.split_once("//").unwrap_or((spec, ""));
        let mut words = body.split_whitespace();
        let (Some(module), Some(version)) = (words.next(), words.next()) else {
            continue;
        };
        let section = if comment.trim() == "indirect" {
            "require (indirect)"
        } else {
            "require"
        };
        out.push(Dependency::new(
            Ecosystem::Go,
            manifest,
            line,
            section,
            module,
            version,
        ));
    }
    out
}

/// The version `go.sum` holds for `module`: `required` itself when it is
/// listed, else the last one listed, else `None`.
fn go_sum_version(sum: &str, module: &str, required: &str) -> Option<String> {
    let mut last = None;
    for line in sum.lines() {
        let mut words = line.split_whitespace();
        if words.next() != Some(module) {
            continue;
        }
        let Some(version) = words.next() else {
            continue;
        };
        let version = version.trim_end_matches("/go.mod");
        if version == required {
            return Some(version.to_string());
        }
        last = Some(version.to_string());
    }
    last
}

// ----- workspace members -------------------------------------------------------

/// The directories (relative, `/`-separated) that `members` name and `exclude`
/// does not, each holding a `marker` file: a literal member is kept as
/// written; a glob (`*`, `?` within a segment, `**` across segments) is
/// matched against the directories of `files` that hold `marker`. Sorted and
/// without duplicates.
#[must_use]
pub fn expand_members(
    files: &[&str],
    members: &[String],
    exclude: &[String],
    marker: &str,
) -> Vec<String> {
    let suffix = format!("/{marker}");
    let candidates: Vec<&str> = files
        .iter()
        .filter_map(|f| f.strip_suffix(suffix.as_str()))
        .collect();
    let clean = |p: &str| p.trim_start_matches("./").trim_end_matches('/').to_string();
    let excluded: Vec<String> = exclude.iter().map(|e| clean(e)).collect();
    let mut out: Vec<String> = Vec::new();
    for member in members {
        let member = clean(member);
        if member.contains(['*', '?', '[']) {
            out.extend(
                candidates
                    .iter()
                    .filter(|dir| glob_match(&member, dir))
                    .map(|d| (*d).to_string()),
            );
        } else {
            out.push(member);
        }
    }
    out.retain(|d| !excluded.iter().any(|e| glob_match(e, d)));
    out.sort();
    out.dedup();
    out
}

/// Whether the `/`-separated `path` matches `pattern` segment by segment.
fn glob_match(pattern: &str, path: &str) -> bool {
    let pattern: Vec<&str> = pattern.split('/').collect();
    let path: Vec<&str> = path.split('/').collect();
    segments_match(&pattern, &path)
}

/// [`glob_match`] over split segments; `**` matches any number of them.
fn segments_match(pattern: &[&str], path: &[&str]) -> bool {
    match pattern.split_first() {
        None => path.is_empty(),
        Some((&"**", rest)) => {
            (0..=path.len()).any(|skip| path.get(skip..).is_some_and(|p| segments_match(rest, p)))
        }
        Some((first, rest)) => match path.split_first() {
            Some((head, tail)) => wildcard(first, head) && segments_match(rest, tail),
            None => false,
        },
    }
}

/// Whether one segment `text` matches `pattern` with `*` and `?`.
fn wildcard(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let t: Vec<char> = text.chars().collect();
    wildcard_chars(&p, &t)
}

/// [`wildcard`] over characters.
fn wildcard_chars(p: &[char], t: &[char]) -> bool {
    match p.split_first() {
        None => t.is_empty(),
        Some(('*', rest)) => {
            (0..=t.len()).any(|skip| t.get(skip..).is_some_and(|s| wildcard_chars(rest, s)))
        }
        Some((c, rest)) => match t.split_first() {
            Some((h, tail)) => (*c == '?' || c == h) && wildcard_chars(rest, tail),
            None => false,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    /// A reader over an in-memory project.
    fn project(files: &[(&str, &str)]) -> (Vec<String>, HashMap<String, String>) {
        let names = files.iter().map(|(n, _)| (*n).to_string()).collect();
        let map = files
            .iter()
            .map(|(n, t)| ((*n).to_string(), (*t).to_string()))
            .collect();
        (names, map)
    }

    fn scan_of(files: &[(&str, &str)]) -> Vec<Dependency> {
        let (names, map) = project(files);
        let refs: Vec<&str> = names.iter().map(String::as_str).collect();
        scan(&refs, &|p| map.get(p).cloned())
    }

    fn find<'a>(deps: &'a [Dependency], manifest: &str, name: &str) -> &'a Dependency {
        deps.iter()
            .find(|d| d.manifest == manifest && d.name == name)
            .unwrap_or_else(|| panic!("{manifest} {name} in {deps:#?}"))
    }

    const ROOT_CARGO: &str = r#"[workspace]
members = ["crates/*", "tool"]
exclude = ["crates/skip"]

[workspace.dependencies]
serde = { version = "1.0", features = ["derive"] }
regex = "1.10"

[package]
name = "app"

[dependencies]
anyhow = "1"
local = { path = "crates/local" }
renamed = { package = "real-crate", version = "0.3", optional = true }

[dependencies.tokio]
version = "1.40"
features = ["rt", "macros"]

[dev-dependencies]
proptest = "1.5"

[build-dependencies]
cc = "1"

[target.'cfg(unix)'.dependencies]
libc = "0.2"
"#;

    const MEMBER_CARGO: &str = "[package]\nname = \"local\"\n\n[dependencies]\nserde = { workspace = true }\nregex.workspace = true\nmine = { git = \"https://example.com/mine.git\" }\n";

    const CARGO_LOCK: &str = r#"version = 4

[[package]]
name = "anyhow"
version = "1.0.86"

[[package]]
name = "serde"
version = "1.0.210"

[[package]]
name = "real-crate"
version = "0.3.1"

[[package]]
name = "regex"
version = "1.10.6"

[[package]]
name = "regex"
version = "1.11.0"
"#;

    #[test]
    fn cargo_sections_members_and_lock_versions() {
        let deps = scan_of(&[
            ("Cargo.toml", ROOT_CARGO),
            ("Cargo.lock", CARGO_LOCK),
            ("crates/local/Cargo.toml", MEMBER_CARGO),
            ("crates/skip/Cargo.toml", "[dependencies]\nnope = \"1\"\n"),
            ("crates/local/src/lib.rs", ""),
        ]);
        let anyhow = find(&deps, "Cargo.toml", "anyhow");
        assert_eq!(anyhow.section, "dependencies");
        assert_eq!(anyhow.line, 12);
        assert_eq!(anyhow.locked.as_deref(), Some("1.0.86"));
        let tokio = find(&deps, "Cargo.toml", "tokio");
        assert_eq!(tokio.requirement, "1.40");
        assert_eq!(tokio.features, ["rt", "macros"]);
        assert_eq!(tokio.line, 16, "the header that names it");
        assert_eq!(tokio.locked, None, "not in the lock");
        let renamed = find(&deps, "Cargo.toml", "renamed");
        assert!(renamed.optional);
        assert_eq!(renamed.source.as_deref(), Some("package real-crate"));
        assert_eq!(renamed.locked.as_deref(), Some("0.3.1"));
        assert_eq!(
            find(&deps, "Cargo.toml", "local").source.as_deref(),
            Some("path crates/local")
        );
        assert_eq!(
            find(&deps, "Cargo.toml", "proptest").section,
            "dev-dependencies"
        );
        assert_eq!(
            find(&deps, "Cargo.toml", "cc").section,
            "build-dependencies"
        );
        assert_eq!(
            find(&deps, "Cargo.toml", "libc").section,
            "target.'cfg(unix)'.dependencies"
        );
        let ws = find(&deps, "Cargo.toml", "serde");
        assert_eq!(ws.section, "workspace.dependencies");
        assert_eq!(ws.features, ["derive"]);
        // The member: workspace inheritance resolves the requirement.
        let member = find(&deps, "crates/local/Cargo.toml", "serde");
        assert_eq!(member.requirement, "1.0");
        assert_eq!(member.source.as_deref(), Some("workspace"));
        assert_eq!(member.locked.as_deref(), Some("1.0.210"));
        assert_eq!(member.line, 4);
        let dotted = find(&deps, "crates/local/Cargo.toml", "regex");
        assert_eq!(dotted.requirement, "1.10");
        assert_eq!(dotted.locked.as_deref(), Some("1.10.6, 1.11.0"));
        assert_eq!(
            find(&deps, "crates/local/Cargo.toml", "mine")
                .source
                .as_deref(),
            Some("git https://example.com/mine.git")
        );
        assert!(
            !deps.iter().any(|d| d.name == "nope"),
            "an excluded member is skipped"
        );
        // Root first, then members; by line within a manifest.
        let first_member = deps
            .iter()
            .position(|d| d.manifest != "Cargo.toml")
            .unwrap();
        assert!(
            deps[..first_member]
                .windows(2)
                .all(|w| w[0].line <= w[1].line)
        );
        assert!(
            deps[first_member..]
                .iter()
                .all(|d| d.manifest != "Cargo.toml")
        );
    }

    #[test]
    fn a_literal_member_needs_no_listing_and_a_bad_manifest_declares_nothing() {
        let deps = scan_of(&[
            ("Cargo.toml", "[workspace]\nmembers = [\"tool\"]\n"),
            ("tool/Cargo.toml", "[dependencies]\nclap = \"4\"\n"),
        ]);
        assert_eq!(find(&deps, "tool/Cargo.toml", "clap").locked, None);
        assert_eq!(
            parse_cargo_manifest("x", "[dependencies\n", &BTreeMap::new()),
            []
        );
        assert_eq!(scan_of(&[]), []);
    }

    const PACKAGE_JSON: &str = r#"{
  "name": "web",
  "workspaces": ["packages/*"],
  "dependencies": {
    "react": "^18.2.0",
    "@scope/util": "workspace:*"
  },
  "devDependencies": {
    "typescript": "~5.4.0"
  },
  "peerDependencies": {
    "react-dom": ">=18"
  }
}
"#;

    #[test]
    fn package_json_sections_workspaces_and_package_lock() {
        let lock = r#"{
  "lockfileVersion": 3,
  "packages": {
    "node_modules/react": { "version": "18.3.1" },
    "node_modules/typescript": { "version": "5.4.5" },
    "packages/ui/node_modules/lodash": { "version": "4.17.20" },
    "node_modules/lodash": { "version": "4.17.21" }
  }
}"#;
        let deps = scan_of(&[
            ("package.json", PACKAGE_JSON),
            ("package-lock.json", lock),
            (
                "packages/ui/package.json",
                "{\n  \"dependencies\": {\n    \"lodash\": \"^4.17.0\"\n  }\n}\n",
            ),
        ]);
        let react = find(&deps, "package.json", "react");
        assert_eq!((react.line, react.requirement.as_str()), (4, "^18.2.0"));
        assert_eq!(react.locked.as_deref(), Some("18.3.1"));
        assert_eq!(find(&deps, "package.json", "@scope/util").line, 5);
        let ts = find(&deps, "package.json", "typescript");
        assert_eq!((ts.section.as_str(), ts.line), ("devDependencies", 8));
        assert_eq!(ts.locked.as_deref(), Some("5.4.5"));
        let peer = find(&deps, "package.json", "react-dom");
        assert_eq!(peer.section, "peerDependencies");
        assert_eq!(peer.locked, None);
        let lodash = find(&deps, "packages/ui/package.json", "lodash");
        assert_eq!(lodash.line, 2);
        assert_eq!(
            lodash.locked.as_deref(),
            Some("4.17.20"),
            "the nested install"
        );
    }

    #[test]
    fn pnpm_lock_and_workspace_yaml() {
        let lock = "lockfileVersion: '9.0'\nimporters:\n  .:\n    dependencies:\n      react:\n        specifier: ^18.2.0\n        version: 18.3.1(react-dom@18.3.1)\n  apps/site:\n    devDependencies:\n      vite:\n        specifier: ^5\n        version: 5.2.0\n";
        let deps = scan_of(&[
            (
                "package.json",
                "{\"dependencies\": {\"react\": \"^18.2.0\"}}",
            ),
            (
                "pnpm-workspace.yaml",
                "packages:\n  - 'apps/**'\n  - '!apps/old'\n",
            ),
            ("pnpm-lock.yaml", lock),
            (
                "apps/site/package.json",
                "{\"devDependencies\": {\"vite\": \"^5\"}}",
            ),
            (
                "apps/old/package.json",
                "{\"dependencies\": {\"gone\": \"1\"}}",
            ),
        ]);
        assert_eq!(
            find(&deps, "package.json", "react").locked.as_deref(),
            Some("18.3.1")
        );
        assert_eq!(
            find(&deps, "apps/site/package.json", "vite")
                .locked
                .as_deref(),
            Some("5.2.0")
        );
        assert!(!deps.iter().any(|d| d.name == "gone"));
        // Format 5 kept its dependencies at the top level, as plain strings.
        let old = serde_norway::from_str("dependencies:\n  react: 17.0.2\n").unwrap();
        assert_eq!(
            pnpm_lock_version(&old, "", "dependencies", "react").as_deref(),
            Some("17.0.2")
        );
        // A v1 package-lock.
        let v1 = serde_json::json!({"dependencies": {"left-pad": {"version": "1.3.0"}}});
        assert_eq!(
            package_lock_version(&v1, "", "left-pad").as_deref(),
            Some("1.3.0")
        );
        assert_eq!(parse_package_json("p", "{not json"), []);
    }

    const PYPROJECT: &str = r#"[project]
name = "svc"
dependencies = [
    "requests[socks]>=2.31; python_version > '3.8'",
    "Flask_Login==0.6.3",
]

[project.optional-dependencies]
test = ["pytest>=8"]

[dependency-groups]
lint = ["ruff", { include-group = "test" }]

[tool.poetry.dependencies]
python = "^3.10"
httpx = { version = "^0.27", extras = ["http2"], optional = true }
mylib = { path = "../mylib" }

[tool.poetry.group.dev.dependencies]
black = "^24"
"#;

    #[test]
    fn pyproject_pep621_pep735_poetry_and_locks() {
        let uv = "version = 1\n\n[[package]]\nname = \"requests\"\nversion = \"2.32.3\"\n\n[[package]]\nname = \"flask-login\"\nversion = \"0.6.3\"\n";
        let deps = scan_of(&[("pyproject.toml", PYPROJECT), ("uv.lock", uv)]);
        let requests = find(&deps, "pyproject.toml", "requests");
        assert_eq!(requests.line, 3);
        assert_eq!(requests.requirement, ">=2.31");
        assert_eq!(requests.features, ["socks"]);
        assert_eq!(requests.locked.as_deref(), Some("2.32.3"));
        assert_eq!(
            find(&deps, "pyproject.toml", "Flask_Login")
                .locked
                .as_deref(),
            Some("0.6.3"),
            "names match as PEP 503 normalizes them"
        );
        assert_eq!(
            find(&deps, "pyproject.toml", "pytest").section,
            "project.optional-dependencies.test"
        );
        assert_eq!(
            find(&deps, "pyproject.toml", "ruff").section,
            "dependency-groups.lint"
        );
        let httpx = find(&deps, "pyproject.toml", "httpx");
        assert!(httpx.optional);
        assert_eq!(httpx.features, ["http2"]);
        assert_eq!(httpx.line, 15);
        assert_eq!(
            find(&deps, "pyproject.toml", "mylib").source.as_deref(),
            Some("path ../mylib")
        );
        assert_eq!(
            find(&deps, "pyproject.toml", "black").section,
            "tool.poetry.group.dev.dependencies"
        );
        assert!(!deps.iter().any(|d| d.name == "python"));
        // poetry.lock is read when there is no uv.lock.
        let poetry = "[[package]]\nname = \"black\"\nversion = \"24.4.2\"\n";
        let deps = scan_of(&[("pyproject.toml", PYPROJECT), ("poetry.lock", poetry)]);
        assert_eq!(
            find(&deps, "pyproject.toml", "black").locked.as_deref(),
            Some("24.4.2")
        );
    }

    #[test]
    fn pep508_and_name_normalization() {
        assert_eq!(split_pep508("numpy"), ("numpy", Vec::new(), ""));
        assert_eq!(
            split_pep508("a.b-c [x, y] ~= 1.0 ; os_name == 'nt'"),
            ("a.b-c", vec!["x".to_string(), "y".to_string()], "~= 1.0")
        );
        assert_eq!(
            split_pep508("pkg @ https://example.com/p.zip").2,
            "@ https://example.com/p.zip"
        );
        assert_eq!(normalize_python("Foo__Bar.baz"), "foo-bar-baz");
    }

    #[test]
    fn go_mod_requires_and_go_sum() {
        let go_mod = "module example.com/app\n\ngo 1.22\n\nrequire github.com/pkg/errors v0.9.1\n\nrequire (\n\tgolang.org/x/text v0.14.0\n\tgithub.com/davecgh/go-spew v1.1.1 // indirect\n)\n";
        let sum = "github.com/pkg/errors v0.9.1 h1:abc=\ngithub.com/pkg/errors v0.9.1/go.mod h1:def=\ngolang.org/x/text v0.13.0/go.mod h1:x=\n";
        let deps = scan_of(&[("go.mod", go_mod), ("go.sum", sum)]);
        assert_eq!(deps.len(), 3);
        let errors = find(&deps, "go.mod", "github.com/pkg/errors");
        assert_eq!((errors.line, errors.section.as_str()), (4, "require"));
        assert_eq!(errors.locked.as_deref(), Some("v0.9.1"));
        let text = find(&deps, "go.mod", "golang.org/x/text");
        assert_eq!(text.line, 7);
        assert_eq!(text.locked.as_deref(), Some("v0.13.0"), "the last listed");
        let spew = find(&deps, "go.mod", "github.com/davecgh/go-spew");
        assert_eq!(spew.section, "require (indirect)");
        assert_eq!(spew.locked, None);
        assert_eq!(parse_go_mod("go.mod", "requirements v1\n"), []);
        assert!(
            scan_of(&[("go.mod", go_mod)])
                .iter()
                .all(|d| d.locked.is_none())
        );
    }

    #[test]
    fn member_globs() {
        let files = [
            "a/x/Cargo.toml",
            "a/y/z/Cargo.toml",
            "b/Cargo.toml",
            "a/x/src/lib.rs",
        ];
        let globs = |m: &[&str], e: &[&str]| {
            let m: Vec<String> = m.iter().map(|s| (*s).to_string()).collect();
            let e: Vec<String> = e.iter().map(|s| (*s).to_string()).collect();
            expand_members(&files, &m, &e, "Cargo.toml")
        };
        assert_eq!(globs(&["a/*"], &[]), ["a/x"]);
        assert_eq!(globs(&["a/**"], &[]), ["a/x", "a/y/z"]);
        assert_eq!(globs(&["./a/?/", "b"], &["a/x"]), ["b"]);
        assert_eq!(globs(&["*"], &[]), ["b"]);
        assert!(wildcard("v*-?", "vix-a"));
        assert!(!wildcard("v*-?", "vix-ab"));
        assert_eq!(Ecosystem::Go.name(), "go");
        assert_eq!(Ecosystem::Npm.name(), "npm");
        assert_eq!(Ecosystem::Python.name(), "python");
        assert_eq!(Ecosystem::Cargo.name(), "cargo");
    }
}
