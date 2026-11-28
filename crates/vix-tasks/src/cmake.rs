//! CMake projects (T799): configure presets, the CMake File API's target
//! list, the chosen build and launch targets, and the command lines that
//! configure, build, clean, install, test, package and run them.
//!
//! Everything here is pure except the few `load_*`/`write_*` helpers, which
//! read and write through the workspace's [`vix_authority`] (so a remote
//! workspace reads its own build tree). Nothing here starts a process: the
//! host runs every command line through its one shell pipeline.
//!
//! - **Presets**: [`presets_from`](crate::cmake::presets_from) reads `CMakePresets.json` and
//!   `CMakeUserPresets.json` (the files `cmake --list-presets` lists),
//!   resolving `inherits` and the `${sourceDir}`-style macros of
//!   `binaryDir`.
//! - **Settings**: [`CmakeSettings`](crate::cmake::CmakeSettings) is the `[cmake]` table of
//!   `.vix/project.toml`: the configure preset, build type, build directory,
//!   the build and launch target per preset, and each launch target's
//!   arguments, working directory and environment.
//! - **File API**: [`write_queries`](crate::cmake::write_queries) asks for the `codemodel-v2` and
//!   `cache-v2` objects; [`load_reply`](crate::cmake::load_reply) reads the newest reply into a
//!   [`Reply`](crate::cmake::Reply) of [`Target`](crate::cmake::Target)s (type, sources, artifacts) and cache entries.
//! - **Commands**: [`Resolved`](crate::cmake::Resolved) turns the settings and presets into the
//!   `cmake`/`ctest`/`cpack` command lines, and the lifecycle slots.
//! - **Tests**: [`list_tests`](crate::cmake::list_tests) reads the `CTestTestfile.cmake` tree, and
//!   [`test_name_at`](crate::cmake::test_name_at) finds the GoogleTest, Catch2/doctest or Boost.Test case
//!   at the cursor.

use std::collections::BTreeMap;
use std::fmt;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::lifecycle::LifecycleCommands;
use crate::run_config::Shell;

/// The file whose presence makes a directory a CMake project.
pub const MARKER: &str = "CMakeLists.txt";

/// The project's shared presets file.
pub const PRESETS_FILE: &str = "CMakePresets.json";

/// The developer's own presets file (usually not checked in).
pub const USER_PRESETS_FILE: &str = "CMakeUserPresets.json";

/// The build directory used when neither a preset nor the settings name one.
pub const DEFAULT_BUILD_DIR: &str = "build";

/// The standard `CMAKE_BUILD_TYPE` values, in the order the picker shows them.
pub const BUILD_TYPES: [&str; 4] = ["Debug", "Release", "RelWithDebInfo", "MinSizeRel"];

/// The build-target pseudo-name that means "the default target" (no
/// `--target`), which every generator builds as its `all`/`ALL_BUILD`.
pub const ALL_TARGET: &str = "all";

/// The settings key for target choices made without a configure preset.
pub const NO_PRESET_KEY: &str = "no-preset";

/// The File API object kinds Vix asks for.
pub const QUERY_KINDS: [&str; 2] = ["codemodel-v2", "cache-v2"];

/// The most `inherits` links followed from one preset before the chain is
/// declared a loop.
const MAX_INHERIT_DEPTH: usize = 32;

/// The most `CTestTestfile.cmake`/include files [`list_tests`] reads.
const MAX_CTEST_FILES: usize = 512;

/// What went wrong reading or writing CMake state.
#[derive(Debug)]
#[non_exhaustive]
pub enum CmakeError {
    /// A presets file is not valid JSON, or not the shape CMake documents.
    Presets {
        /// The file's name (`CMakePresets.json` or `CMakeUserPresets.json`).
        file: String,
        /// What was wrong.
        message: String,
    },
    /// A preset's `inherits` names a preset that does not exist, or the
    /// chain loops; carries the preset's name.
    Inherits(String),
    /// `.vix/project.toml` is not valid TOML, so Vix will not overwrite it.
    ProjectFile(String),
    /// The build directory has no File API reply yet: configure first.
    NoReply,
    /// A File API reply file is missing or malformed; carries its name.
    Reply(String),
    /// Reading or writing a file failed.
    Io(std::io::Error),
}

impl fmt::Display for CmakeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CmakeError::Presets { file, message } => write!(f, "{file}: {message}"),
            CmakeError::Inherits(name) => {
                write!(f, "preset {name}: unknown or circular inherits")
            }
            CmakeError::ProjectFile(m) => write!(f, ".vix/project.toml: {m}"),
            CmakeError::NoReply => write!(f, "no CMake File API reply; configure first"),
            CmakeError::Reply(file) => write!(f, "malformed CMake File API reply: {file}"),
            CmakeError::Io(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for CmakeError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            CmakeError::Io(e) => Some(e),
            _ => None,
        }
    }
}

impl From<std::io::Error> for CmakeError {
    fn from(e: std::io::Error) -> Self {
        CmakeError::Io(e)
    }
}

// ----- presets ---------------------------------------------------------------

/// One visible configure preset, with `inherits` resolved and its
/// `binaryDir` macros expanded.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct ConfigurePreset {
    /// The preset's `name` (what `cmake --preset` takes).
    pub name: String,
    /// Its `displayName`, if any.
    pub display_name: Option<String>,
    /// Its build directory, macros expanded (`${sourceDir}` is the
    /// workspace root, as given); `None` when no preset in the chain sets one.
    pub binary_dir: Option<String>,
    /// The `CMAKE_BUILD_TYPE` cache variable, if the chain sets it.
    pub build_type: Option<String>,
    /// The generator, if the chain sets it.
    pub generator: Option<String>,
    /// Whether it came from `CMakeUserPresets.json`.
    pub user: bool,
}

impl ConfigurePreset {
    /// The picker label: `name`, then `- displayName` when it has one.
    #[must_use]
    pub fn label(&self) -> String {
        match &self.display_name {
            Some(d) if !d.is_empty() && d != &self.name => format!("{}  -  {d}", self.name),
            _ => self.name.clone(),
        }
    }
}

/// A configure preset as written, before `inherits` is applied.
#[derive(Debug, Clone, Default)]
struct RawPreset {
    name: String,
    display_name: Option<String>,
    hidden: bool,
    inherits: Vec<String>,
    binary_dir: Option<String>,
    generator: Option<String>,
    cache: BTreeMap<String, String>,
    user: bool,
}

/// The string value of a `cacheVariables` entry: a plain string, a boolean
/// (`ON`/`OFF`), or an object with a `value`.
fn cache_value(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.clone()),
        Value::Bool(b) => Some(if *b { "ON" } else { "OFF" }.to_string()),
        Value::Object(o) => o.get("value").and_then(cache_value),
        _ => None,
    }
}

/// The configure presets written in one presets file.
fn raw_presets(text: &str, file: &str, user: bool) -> Result<Vec<RawPreset>, CmakeError> {
    let bad = |message: &str| CmakeError::Presets {
        file: file.to_string(),
        message: message.to_string(),
    };
    let root: Value = serde_json::from_str(text).map_err(|e| bad(&e.to_string()))?;
    let Some(obj) = root.as_object() else {
        return Err(bad("not a JSON object"));
    };
    let Some(list) = obj.get("configurePresets") else {
        return Ok(Vec::new());
    };
    let Some(list) = list.as_array() else {
        return Err(bad("configurePresets is not an array"));
    };
    let mut out = Vec::new();
    for p in list {
        let Some(name) = p.get("name").and_then(Value::as_str) else {
            return Err(bad("a configure preset has no name"));
        };
        let text_of = |key: &str| p.get(key).and_then(Value::as_str).map(str::to_string);
        let inherits = match p.get("inherits") {
            Some(Value::String(s)) => vec![s.clone()],
            Some(Value::Array(a)) => a
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect(),
            _ => Vec::new(),
        };
        let cache = p
            .get("cacheVariables")
            .and_then(Value::as_object)
            .map_or_default(|o| {
                o.iter()
                    .filter_map(|(k, v)| cache_value(v).map(|v| (k.clone(), v)))
                    .collect()
            });
        out.push(RawPreset {
            name: name.to_string(),
            display_name: text_of("displayName"),
            hidden: p.get("hidden").and_then(Value::as_bool).unwrap_or(false),
            inherits,
            binary_dir: text_of("binaryDir"),
            generator: text_of("generator"),
            cache,
            user,
        });
    }
    Ok(out)
}

/// `preset` with every field it leaves unset taken from its `inherits`
/// chain (earlier parents win, as CMake documents).
fn flatten(name: &str, all: &[RawPreset], depth: usize) -> Result<RawPreset, CmakeError> {
    if depth > MAX_INHERIT_DEPTH {
        return Err(CmakeError::Inherits(name.to_string()));
    }
    let Some(me) = all.iter().find(|p| p.name == name) else {
        return Err(CmakeError::Inherits(name.to_string()));
    };
    let mut out = me.clone();
    for parent in &me.inherits {
        let p = flatten(parent, all, depth.saturating_add(1))
            .map_err(|_| CmakeError::Inherits(name.to_string()))?;
        if out.binary_dir.is_none() {
            out.binary_dir = p.binary_dir;
        }
        if out.generator.is_none() {
            out.generator = p.generator;
        }
        for (k, v) in p.cache {
            out.cache.entry(k).or_insert(v);
        }
    }
    Ok(out)
}

/// Expand the preset macros CMake documents for `binaryDir`:
/// `${sourceDir}`, `${sourceParentDir}`, `${sourceDirName}`,
/// `${presetName}`, `${generator}`, `${dollar}` and `${pathListSep}`.
/// `$env{…}` and `$penv{…}` are left as written. A relative result is
/// relative to the source directory, as CMake reads it.
#[must_use]
pub fn expand_macros(text: &str, source_dir: &Path, preset: &str, generator: &str) -> String {
    let source = source_dir.to_string_lossy();
    let parent = source_dir
        .parent()
        .map_or_default(|p| p.to_string_lossy().into_owned());
    let dir_name = source_dir
        .file_name()
        .map_or_default(|n| n.to_string_lossy().into_owned());
    let sep = if cfg!(windows) { ";" } else { ":" };
    text.replace("${sourceDir}", &source)
        .replace("${sourceParentDir}", &parent)
        .replace("${sourceDirName}", &dir_name)
        .replace("${presetName}", preset)
        .replace("${generator}", generator)
        .replace("${pathListSep}", sep)
        .replace("${dollar}", "$")
}

/// The visible configure presets of `CMakePresets.json` (`project`) and
/// `CMakeUserPresets.json` (`user`), project ones first, each in file
/// order. A user preset may inherit from a project one. Hidden presets are
/// only parents. `source_dir` expands `${sourceDir}`.
///
/// # Errors
///
/// [`CmakeError::Presets`] for a file that is not valid presets JSON, and
/// [`CmakeError::Inherits`] for an unknown or circular parent.
pub fn presets_from(
    project: Option<&str>,
    user: Option<&str>,
    source_dir: &Path,
) -> Result<Vec<ConfigurePreset>, CmakeError> {
    let mut all = Vec::new();
    if let Some(text) = project {
        all.extend(raw_presets(text, PRESETS_FILE, false)?);
    }
    if let Some(text) = user {
        all.extend(raw_presets(text, USER_PRESETS_FILE, true)?);
    }
    let mut out = Vec::new();
    for raw in all.iter().filter(|p| !p.hidden) {
        let flat = flatten(&raw.name, &all, 0)?;
        let generator = flat.generator.clone().unwrap_or_default();
        out.push(ConfigurePreset {
            name: flat.name.clone(),
            display_name: flat.display_name.clone(),
            binary_dir: flat
                .binary_dir
                .as_deref()
                .map(|d| expand_macros(d, source_dir, &flat.name, &generator)),
            build_type: flat.cache.get("CMAKE_BUILD_TYPE").cloned(),
            generator: flat.generator,
            user: raw.user,
        });
    }
    Ok(out)
}

/// [`presets_from`] over the two presets files at `root`; a missing file
/// contributes nothing.
///
/// # Errors
///
/// As [`presets_from`].
pub fn load_presets(root: &Path) -> Result<Vec<ConfigurePreset>, CmakeError> {
    let auth = vix_authority::current();
    let project = auth.read_to_string(&root.join(PRESETS_FILE)).ok();
    let user = auth.read_to_string(&root.join(USER_PRESETS_FILE)).ok();
    presets_from(project.as_deref(), user.as_deref(), root)
}

// ----- settings (.vix/project.toml [cmake]) ----------------------------------

/// The build and launch target chosen for one configure preset.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct TargetChoice {
    /// The build target (`all` or a target name); `None` means `all`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub build: Option<String>,
    /// The launch target: an executable target's name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub launch: Option<String>,
}

/// How to start one launch target: its arguments, working directory and
/// extra environment.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct LaunchSettings {
    /// Arguments passed to the program, each one word.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub args: Vec<String>,
    /// The working directory, relative to the workspace root (or absolute);
    /// `None` is the workspace root.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    /// Extra environment variables.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub env: BTreeMap<String, String>,
}

/// The `[cmake]` table of `.vix/project.toml`.
///
/// ```toml
/// [cmake]
/// preset = "dev"          # configure preset; absent: cmake -S . -B <build_dir>
/// build_type = "Debug"    # CMAKE_BUILD_TYPE (and --config / -C)
/// build_dir = "build"     # used without a preset
/// jobs = 8                # -j N (absent: -j, the native default)
///
/// [cmake.targets.dev]     # per preset ("no-preset" without one)
/// build = "all"
/// launch = "app"
///
/// [cmake.launch.app]      # per launch target
/// args = ["--verbose"]
/// cwd = "."
/// env = { APP_LOG = "debug" }
/// ```
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct CmakeSettings {
    /// The chosen configure preset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preset: Option<String>,
    /// The chosen build type (`CMAKE_BUILD_TYPE`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub build_type: Option<String>,
    /// The build directory used without a preset (default `build`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub build_dir: Option<String>,
    /// The parallel job count for `cmake --build -j`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub jobs: Option<u32>,
    /// The build and launch target per preset key ([`CmakeSettings::preset_key`]).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub targets: BTreeMap<String, TargetChoice>,
    /// Arguments, working directory and environment per launch target.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub launch: BTreeMap<String, LaunchSettings>,
}

/// The shape of `.vix/project.toml` this module reads.
#[derive(Deserialize, Default)]
struct ProjectFile {
    #[serde(default)]
    cmake: CmakeSettings,
}

impl CmakeSettings {
    /// The `[cmake]` table of a `.vix/project.toml` body; a missing table,
    /// or a file that does not parse, gives the defaults.
    #[must_use]
    pub fn from_project_toml(text: &str) -> Self {
        toml::from_str::<ProjectFile>(text).map_or_default(|f| f.cmake)
    }

    /// `text` (a `.vix/project.toml` body) with its `[cmake]` table
    /// replaced by `self`; every other key is kept (comments are not).
    ///
    /// # Errors
    ///
    /// [`CmakeError::ProjectFile`] when `text` is not valid TOML, so a file
    /// the user is halfway through editing is never overwritten.
    pub fn store_in_project_toml(&self, text: &str) -> Result<String, CmakeError> {
        let mut table: toml::Table = if text.trim().is_empty() {
            toml::Table::new()
        } else {
            toml::from_str(text).map_err(|e| CmakeError::ProjectFile(e.to_string()))?
        };
        let value =
            toml::Value::try_from(self).map_err(|e| CmakeError::ProjectFile(e.to_string()))?;
        if value.as_table().is_some_and(toml::Table::is_empty) {
            table.remove("cmake");
        } else {
            table.insert("cmake".to_string(), value);
        }
        toml::to_string(&table).map_err(|e| CmakeError::ProjectFile(e.to_string()))
    }

    /// The key [`CmakeSettings::targets`] is stored under: the preset's name,
    /// or [`NO_PRESET_KEY`].
    #[must_use]
    pub fn preset_key(&self) -> &str {
        self.preset.as_deref().unwrap_or(NO_PRESET_KEY)
    }

    /// The target choice for the current preset.
    #[must_use]
    pub fn choice(&self) -> TargetChoice {
        self.targets
            .get(self.preset_key())
            .cloned()
            .unwrap_or_default()
    }

    /// Set the build target for the current preset (`all` clears it).
    pub fn set_build_target(&mut self, target: &str) {
        let key = self.preset_key().to_string();
        let entry = self.targets.entry(key).or_default();
        entry.build = (target != ALL_TARGET).then(|| target.to_string());
    }

    /// Set the launch target for the current preset.
    pub fn set_launch_target(&mut self, target: &str) {
        let key = self.preset_key().to_string();
        self.targets.entry(key).or_default().launch = Some(target.to_string());
    }

    /// The launch settings of `target` (defaults when none are written).
    #[must_use]
    pub fn launch_settings(&self, target: &str) -> LaunchSettings {
        self.launch.get(target).cloned().unwrap_or_default()
    }
}

/// The path of `.vix/project.toml` under `root`.
#[must_use]
pub fn project_file(root: &Path) -> PathBuf {
    root.join(".vix").join("project.toml")
}

/// The `[cmake]` settings of `root`'s `.vix/project.toml` (defaults when
/// it is missing or does not parse).
#[must_use]
pub fn load_settings(root: &Path) -> CmakeSettings {
    vix_authority::current()
        .read_to_string(&project_file(root))
        .map_or_default(|t| CmakeSettings::from_project_toml(&t))
}

/// Write `settings` into `root`'s `.vix/project.toml`, keeping its other
/// keys; creates the file (and `.vix/`) when missing.
///
/// # Errors
///
/// [`CmakeError::ProjectFile`] for an existing file that does not parse,
/// [`CmakeError::Io`] when writing fails.
pub fn save_settings(root: &Path, settings: &CmakeSettings) -> Result<(), CmakeError> {
    let auth = vix_authority::current();
    let path = project_file(root);
    let old = auth.read_to_string(&path).unwrap_or_default();
    let new = settings.store_in_project_toml(&old)?;
    auth.create_dir_all(&root.join(".vix"))?;
    auth.write(&path, new.as_bytes())?;
    Ok(())
}

// ----- the File API ----------------------------------------------------------

/// The File API's query directory under `build_dir`.
#[must_use]
pub fn query_dir(build_dir: &Path) -> PathBuf {
    build_dir
        .join(".cmake")
        .join("api")
        .join("v1")
        .join("query")
}

/// The File API's reply directory under `build_dir`.
#[must_use]
pub fn reply_dir(build_dir: &Path) -> PathBuf {
    build_dir
        .join(".cmake")
        .join("api")
        .join("v1")
        .join("reply")
}

/// Write the stateless `codemodel-v2` and `cache-v2` query files, so the
/// next configure writes their replies.
///
/// # Errors
///
/// [`CmakeError::Io`] when the directory or a file cannot be written.
pub fn write_queries(build_dir: &Path) -> Result<(), CmakeError> {
    let auth = vix_authority::current();
    let dir = query_dir(build_dir);
    auth.create_dir_all(&dir)?;
    for kind in QUERY_KINDS {
        auth.write(&dir.join(kind), b"")?;
    }
    Ok(())
}

/// What kind of artifact a CMake target produces (the File API's `type`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum TargetKind {
    /// `EXECUTABLE`: a program, so a launch target.
    Executable,
    /// `STATIC_LIBRARY`.
    StaticLibrary,
    /// `SHARED_LIBRARY`.
    SharedLibrary,
    /// `MODULE_LIBRARY`.
    ModuleLibrary,
    /// `OBJECT_LIBRARY`.
    ObjectLibrary,
    /// `INTERFACE_LIBRARY`: nothing to build.
    InterfaceLibrary,
    /// `UTILITY`: a custom target.
    Utility,
    /// A type this version does not know.
    Other,
}

impl TargetKind {
    /// The kind for a File API `type` string.
    #[must_use]
    pub fn from_api(s: &str) -> Self {
        match s {
            "EXECUTABLE" => TargetKind::Executable,
            "STATIC_LIBRARY" => TargetKind::StaticLibrary,
            "SHARED_LIBRARY" => TargetKind::SharedLibrary,
            "MODULE_LIBRARY" => TargetKind::ModuleLibrary,
            "OBJECT_LIBRARY" => TargetKind::ObjectLibrary,
            "INTERFACE_LIBRARY" => TargetKind::InterfaceLibrary,
            "UTILITY" => TargetKind::Utility,
            _ => TargetKind::Other,
        }
    }

    /// A short label for pickers: `executable`, `library` or `utility`.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            TargetKind::Executable => "executable",
            TargetKind::StaticLibrary
            | TargetKind::SharedLibrary
            | TargetKind::ModuleLibrary
            | TargetKind::ObjectLibrary
            | TargetKind::InterfaceLibrary => "library",
            TargetKind::Utility => "utility",
            TargetKind::Other => "other",
        }
    }

    /// Whether building it produces anything (`INTERFACE_LIBRARY` does not).
    #[must_use]
    pub fn buildable(self) -> bool {
        !matches!(self, TargetKind::InterfaceLibrary)
    }
}

/// One target from the File API code model.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Target {
    /// The target's name (what `--target` takes).
    pub name: String,
    /// Its type.
    pub kind: TargetKind,
    /// Its source files, as the reply gives them (relative to the source
    /// directory, or absolute).
    pub sources: Vec<String>,
    /// Its artifacts (the built files), absolute: a relative reply path is
    /// joined to the build directory.
    pub artifacts: Vec<PathBuf>,
}

impl Target {
    /// The picker label: `name  (kind)`.
    #[must_use]
    pub fn label(&self) -> String {
        format!("{}  ({})", self.name, self.kind.label())
    }

    /// The program a launch starts: the first artifact.
    #[must_use]
    pub fn program(&self) -> Option<&Path> {
        self.artifacts.first().map(PathBuf::as_path)
    }
}

/// One CMake cache entry from the `cache-v2` reply.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct CacheEntry {
    /// The variable's name.
    pub name: String,
    /// Its value.
    pub value: String,
    /// Its type (`STRING`, `BOOL`, `PATH`, `INTERNAL`, …).
    pub kind: String,
}

/// A read File API reply: the code model's targets for one configuration,
/// and the cache.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Reply {
    /// The configurations the code model has (one for a single-config
    /// generator, several for Ninja Multi-Config or Visual Studio).
    pub configurations: Vec<String>,
    /// The chosen configuration's targets, in reply order.
    pub targets: Vec<Target>,
    /// The cache entries.
    pub cache: Vec<CacheEntry>,
}

impl Reply {
    /// The value of cache variable `name`.
    #[must_use]
    pub fn cache_value(&self, name: &str) -> Option<&str> {
        self.cache
            .iter()
            .find(|e| e.name == name)
            .map(|e| e.value.as_str())
    }

    /// The target called `name`.
    #[must_use]
    pub fn target(&self, name: &str) -> Option<&Target> {
        self.targets.iter().find(|t| t.name == name)
    }

    /// The build-target picker's choices: `all`, then every buildable
    /// target by name.
    #[must_use]
    pub fn build_choices(&self) -> Vec<String> {
        let mut names: Vec<String> = self
            .targets
            .iter()
            .filter(|t| t.kind.buildable())
            .map(|t| t.name.clone())
            .collect();
        names.sort();
        names.dedup();
        std::iter::once(ALL_TARGET.to_string())
            .chain(names)
            .collect()
    }

    /// The launch-target picker's choices: the executables, by name.
    #[must_use]
    pub fn launch_choices(&self) -> Vec<&Target> {
        let mut out: Vec<&Target> = self
            .targets
            .iter()
            .filter(|t| t.kind == TargetKind::Executable)
            .collect();
        out.sort_by(|a, b| a.name.cmp(&b.name));
        out
    }
}

/// The `jsonFile` of the first object of `kind` in a reply index.
fn index_object(index: &Value, kind: &str) -> Option<String> {
    index
        .get("objects")?
        .as_array()?
        .iter()
        .find(|o| o.get("kind").and_then(Value::as_str) == Some(kind))?
        .get("jsonFile")?
        .as_str()
        .map(str::to_string)
}

/// The `(codemodel, cache)` reply file names a File API `index-*.json`
/// lists (either may be absent).
///
/// # Errors
///
/// [`CmakeError::Reply`] when `text` is not JSON.
pub fn parse_index(text: &str) -> Result<(Option<String>, Option<String>), CmakeError> {
    let index: Value =
        serde_json::from_str(text).map_err(|_| CmakeError::Reply("index".to_string()))?;
    Ok((
        index_object(&index, "codemodel"),
        index_object(&index, "cache"),
    ))
}

/// What [`parse_codemodel`] reads: the configuration names, and the chosen
/// configuration's targets as `(name, jsonFile)` pairs.
pub type CodeModel = (Vec<String>, Vec<(String, String)>);

/// The configuration names of a `codemodel-v2` reply and, for the one
/// called `config` (or the first when `config` is `None` or absent),
/// its targets as `(name, jsonFile)`.
///
/// # Errors
///
/// [`CmakeError::Reply`] when `text` is not a code model.
pub fn parse_codemodel(text: &str, config: Option<&str>) -> Result<CodeModel, CmakeError> {
    let bad = || CmakeError::Reply("codemodel".to_string());
    let model: Value = serde_json::from_str(text).map_err(|_| bad())?;
    let configs = model
        .get("configurations")
        .and_then(Value::as_array)
        .ok_or_else(bad)?;
    let names: Vec<String> = configs
        .iter()
        .filter_map(|c| c.get("name").and_then(Value::as_str))
        .map(str::to_string)
        .collect();
    let chosen = config
        .and_then(|want| {
            configs
                .iter()
                .find(|c| c.get("name").and_then(Value::as_str) == Some(want))
        })
        .or_else(|| configs.first());
    let targets = chosen
        .and_then(|c| c.get("targets"))
        .and_then(Value::as_array)
        .map_or_default(|ts| {
            ts.iter()
                .filter_map(|t| {
                    let name = t.get("name")?.as_str()?;
                    let file = t.get("jsonFile")?.as_str()?;
                    Some((name.to_string(), file.to_string()))
                })
                .collect()
        });
    Ok((names, targets))
}

/// One target object of the code model; relative artifact paths are joined
/// to `build_dir`.
///
/// # Errors
///
/// [`CmakeError::Reply`] when `text` is not a target object.
pub fn parse_target(text: &str, build_dir: &Path) -> Result<Target, CmakeError> {
    let bad = || CmakeError::Reply("target".to_string());
    let t: Value = serde_json::from_str(text).map_err(|_| bad())?;
    let name = t.get("name").and_then(Value::as_str).ok_or_else(bad)?;
    let kind = TargetKind::from_api(t.get("type").and_then(Value::as_str).unwrap_or(""));
    let paths = |key: &str| -> Vec<String> {
        t.get(key).and_then(Value::as_array).map_or_default(|a| {
            a.iter()
                .filter_map(|o| o.get("path").and_then(Value::as_str))
                .map(str::to_string)
                .collect()
        })
    };
    let artifacts = paths("artifacts")
        .into_iter()
        .map(|p| {
            let p = PathBuf::from(p);
            if p.is_absolute() {
                p
            } else {
                build_dir.join(p)
            }
        })
        .collect();
    Ok(Target {
        name: name.to_string(),
        kind,
        sources: paths("sources"),
        artifacts,
    })
}

/// The entries of a `cache-v2` reply.
///
/// # Errors
///
/// [`CmakeError::Reply`] when `text` is not a cache object.
pub fn parse_cache(text: &str) -> Result<Vec<CacheEntry>, CmakeError> {
    let bad = || CmakeError::Reply("cache".to_string());
    let c: Value = serde_json::from_str(text).map_err(|_| bad())?;
    let entries = c.get("entries").and_then(Value::as_array).ok_or_else(bad)?;
    Ok(entries
        .iter()
        .filter_map(|e| {
            Some(CacheEntry {
                name: e.get("name")?.as_str()?.to_string(),
                value: e.get("value")?.as_str()?.to_string(),
                kind: e
                    .get("type")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
            })
        })
        .collect())
}

/// Read the newest File API reply under `build_dir`: the
/// `index-*.json` with the greatest name (CMake names them by time), its
/// code model's targets for `config` (or the first configuration), and
/// its cache.
///
/// # Errors
///
/// [`CmakeError::NoReply`] when there is no index yet (not configured, or
/// configured before the queries were written), [`CmakeError::Reply`] for
/// a missing or malformed reply file.
pub fn load_reply(build_dir: &Path, config: Option<&str>) -> Result<Reply, CmakeError> {
    let auth = vix_authority::current();
    let dir = reply_dir(build_dir);
    let entries = auth.read_dir(&dir).map_err(|_| CmakeError::NoReply)?;
    let index_name = entries
        .iter()
        .filter_map(|e| e.name().to_str().map(str::to_string))
        .filter(|n| {
            Path::new(n)
                .extension()
                .is_some_and(|x| x.eq_ignore_ascii_case("json"))
                && n.starts_with("index-")
        })
        .max()
        .ok_or(CmakeError::NoReply)?;
    let read = |name: &str| {
        // A reply names files in its own directory; refuse anything else.
        if name.contains('/') || name.contains('\\') || name.contains("..") {
            return Err(CmakeError::Reply(name.to_string()));
        }
        auth.read_to_string(&dir.join(name))
            .map_err(|_| CmakeError::Reply(name.to_string()))
    };
    let (codemodel, cache) = parse_index(&read(&index_name)?)?;
    let mut reply = Reply::default();
    if let Some(file) = codemodel {
        let (configs, targets) = parse_codemodel(&read(&file)?, config)?;
        reply.configurations = configs;
        for (_, file) in targets {
            reply.targets.push(parse_target(&read(&file)?, build_dir)?);
        }
    }
    if let Some(file) = cache {
        reply.cache = parse_cache(&read(&file)?)?;
    }
    Ok(reply)
}

// ----- tests (CTest) ---------------------------------------------------------

/// What one `CTestTestfile.cmake` (or a file it includes) declares.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct CtestFile {
    /// The `add_test` names, in order.
    pub tests: Vec<String>,
    /// The `subdirs(…)` directories (relative to this file's directory).
    pub subdirs: Vec<String>,
    /// The `include(…)` files (as written; usually absolute).
    pub includes: Vec<String>,
}

/// The first CMake argument of `rest` (the text after `command(`): a
/// bracket argument `[=[…]=]`, a quoted `"…"`, or an unquoted word.
fn first_argument(rest: &str) -> Option<String> {
    let rest = rest.trim_start();
    if let Some(after) = rest.strip_prefix('[') {
        let eq = after.chars().take_while(|c| *c == '=').count();
        let open_tail = after.get(eq..)?.strip_prefix('[')?;
        let close = format!("]{}]", "=".repeat(eq));
        let end = open_tail.find(&close)?;
        return open_tail.get(..end).map(str::to_string);
    }
    if let Some(after) = rest.strip_prefix('"') {
        let mut out = String::new();
        let mut chars = after.chars();
        while let Some(c) = chars.next() {
            match c {
                '"' => return Some(out),
                '\\' => out.push(chars.next()?),
                c => out.push(c),
            }
        }
        return None;
    }
    let word: String = rest
        .chars()
        .take_while(|c| !c.is_whitespace() && *c != ')')
        .collect();
    (!word.is_empty()).then_some(word)
}

/// Every argument of a `subdirs("a" "b")` call (quoted or not).
fn all_arguments(rest: &str) -> Vec<String> {
    let inner = rest.split(')').next().unwrap_or("");
    inner
        .split_whitespace()
        .map(|w| w.trim_matches('"').to_string())
        .filter(|w| !w.is_empty())
        .collect()
}

/// Parse one generated `CTestTestfile.cmake` (or a `gtest_discover_tests`
/// include): its `add_test` names, `subdirs` and `include`s. A test
/// named `…_NOT_BUILT` (CMake's placeholder for a test binary not built
/// yet) is skipped.
#[must_use]
pub fn parse_ctest_file(text: &str) -> CtestFile {
    let mut out = CtestFile::default();
    for line in text.lines() {
        let line = line.trim_start();
        if let Some(rest) = line.strip_prefix("add_test(") {
            if let Some(name) = first_argument(rest)
                && !name.ends_with("_NOT_BUILT")
            {
                out.tests.push(name);
            }
        } else if let Some(rest) = line.strip_prefix("subdirs(") {
            out.subdirs.extend(all_arguments(rest));
        } else if let Some(rest) = line.strip_prefix("include(")
            && let Some(file) = first_argument(rest)
        {
            out.includes.push(file);
        }
    }
    out
}

/// Every CTest test under `build_dir`, read from its `CTestTestfile.cmake`
/// tree (`subdirs` and `include`s followed, at most a few hundred files)
/// rather than by running `ctest -N`. Duplicates are kept once, in first
/// order. Empty when the build directory has no tests (or is not configured).
#[must_use]
pub fn list_tests(build_dir: &Path) -> Vec<String> {
    let auth = vix_authority::current();
    let mut queue: Vec<PathBuf> = vec![build_dir.join("CTestTestfile.cmake")];
    let mut seen: Vec<PathBuf> = Vec::new();
    let mut tests: Vec<String> = Vec::new();
    while let Some(file) = queue.pop() {
        if seen.len() >= MAX_CTEST_FILES || seen.contains(&file) {
            continue;
        }
        seen.push(file.clone());
        let Ok(text) = auth.read_to_string(&file) else {
            continue;
        };
        let parsed = parse_ctest_file(&text);
        for t in parsed.tests {
            if !tests.contains(&t) {
                tests.push(t);
            }
        }
        let dir = file.parent().map_or_default(Path::to_path_buf);
        // Pushed in reverse so the stack visits them in written order.
        for inc in parsed.includes.iter().rev() {
            let p = PathBuf::from(inc);
            queue.push(if p.is_absolute() { p } else { dir.join(p) });
        }
        for sub in parsed.subdirs.iter().rev() {
            queue.push(dir.join(sub).join("CTestTestfile.cmake"));
        }
    }
    tests
}

/// GoogleTest's `TEST(Suite, Name)` family.
static GTEST: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(r"^\s*(?:TEST|TEST_F|TEST_P|TYPED_TEST|TYPED_TEST_P)\s*\(\s*(\w+)\s*,\s*(\w+)\s*\)")
        .ok()
});

/// Catch2 / doctest `TEST_CASE("name"…)`, `SCENARIO("name")` and
/// `TEST_CASE_METHOD(Fixture, "name"…)`.
static CATCH: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(
        r#"^\s*(TEST_CASE|SCENARIO|TEMPLATE_TEST_CASE|TEST_CASE_METHOD\s*\(\s*[\w:<>]+\s*,)\s*\(?\s*"((?:[^"\\]|\\.)*)""#,
    )
    .ok()
});

/// Boost.Test's `BOOST_AUTO_TEST_CASE(name)` / `BOOST_FIXTURE_TEST_CASE(name, F)`.
static BOOST: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^\s*BOOST_(?:AUTO|FIXTURE|DATA)_TEST_CASE\s*\(\s*(\w+)").ok());

/// Escape `s` for a CMake regular expression (what `ctest -R` takes).
fn cmake_regex_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if "^$.[]*+?()|\\".contains(c) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// A test case found at the cursor: its CTest name and the `ctest -R`
/// regular expression that selects it.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct CaseAtPoint {
    /// The name CTest gives it once discovered (`Suite.Name` for
    /// GoogleTest, the case name for Catch2, doctest and Boost.Test).
    pub name: String,
    /// The CMake regular expression for `ctest -R`.
    pub regex: String,
}

/// The C/C++ test case enclosing or preceding 0-based `cursor_line` of
/// `lines`, found by scanning upward for a GoogleTest `TEST*(Suite, Name)`,
/// a Catch2/doctest `TEST_CASE("name")`/`SCENARIO("name")` or a Boost.Test
/// `BOOST_*_TEST_CASE(name)` line (the same line heuristic as
/// [`crate::test_at_point`]). The regular expression matches the name
/// `gtest_discover_tests` / `catch_discover_tests` / `doctest_discover_tests`
/// register; a parameterized GoogleTest's `Prefix/Suite.Name/N` matches too.
#[must_use]
pub fn test_name_at(lines: &[&str], cursor_line: usize) -> Option<CaseAtPoint> {
    let upto = cursor_line.saturating_add(1);
    for line in lines.iter().take(upto).rev() {
        if let Some(re) = GTEST.as_ref()
            && let Some(c) = re.captures(line)
        {
            let suite = c.get(1)?.as_str();
            let name = c.get(2)?.as_str();
            let full = format!("{suite}.{name}");
            let regex = format!("{}(/[0-9]+)?$", cmake_regex_escape(&full));
            return Some(CaseAtPoint { name: full, regex });
        }
        if let Some(re) = CATCH.as_ref()
            && let Some(c) = re.captures(line)
        {
            let raw = c.get(2)?.as_str().replace("\\\"", "\"");
            let name = if c.get(1)?.as_str() == "SCENARIO" {
                format!("Scenario: {raw}")
            } else {
                raw
            };
            let regex = format!("^{}$", cmake_regex_escape(&name));
            return Some(CaseAtPoint { name, regex });
        }
        if let Some(re) = BOOST.as_ref()
            && let Some(c) = re.captures(line)
        {
            let name = c.get(1)?.as_str().to_string();
            let regex = format!("^{}$", cmake_regex_escape(&name));
            return Some(CaseAtPoint { name, regex });
        }
    }
    None
}

/// Whether [`test_name_at`] reads files with this extension.
#[must_use]
pub fn knows_tests_in(file_extension: &str) -> bool {
    matches!(
        file_extension.to_ascii_lowercase().as_str(),
        "c" | "cc" | "cpp" | "cxx" | "c++" | "h" | "hh" | "hpp" | "hxx" | "ipp"
    )
}

// ----- commands --------------------------------------------------------------

/// Quote `s` as one shell word for `shell`.
fn quote(s: &str, shell: Shell) -> String {
    let plain = !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_./:=+,@%".contains(c));
    if plain {
        return s.to_string();
    }
    match shell {
        Shell::Posix => crate::run_config::posix_quote(s),
        Shell::Cmd => format!("\"{}\"", s.replace('"', "\"\"")),
    }
}

/// The CMake state a command line is built from: the chosen preset (if
/// any), the build directory, the build type and the chosen targets.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Resolved {
    /// The chosen configure preset, when it exists.
    pub preset: Option<ConfigurePreset>,
    /// The build directory as the command lines name it: relative to the
    /// workspace root when it is inside it, absolute otherwise.
    pub build_dir: String,
    /// The build directory, absolute.
    pub build_path: PathBuf,
    /// Whether the preset names no `binaryDir`, so configure passes `-B`.
    pub preset_needs_binary_dir: bool,
    /// The build type (the settings' choice, else the preset's).
    pub build_type: Option<String>,
    /// The build target; `None` is `all`.
    pub build_target: Option<String>,
    /// The launch target.
    pub launch_target: Option<String>,
    /// The `-j` job count; `None` is the native default.
    pub jobs: Option<u32>,
}

/// `path` relative to `root` when it is inside it (`.` for the root itself),
/// with `/` separators; otherwise as given.
fn display_relative(path: &Path, root: &Path) -> String {
    match path.strip_prefix(root) {
        Ok(rel) if rel.as_os_str().is_empty() => ".".to_string(),
        Ok(rel) => rel.to_string_lossy().replace('\\', "/"),
        Err(_) => path.to_string_lossy().into_owned(),
    }
}

impl Resolved {
    /// Combine `settings` with the `presets` of the workspace at `root`.
    /// A chosen preset that no longer exists is treated as no preset.
    #[must_use]
    pub fn new(root: &Path, settings: &CmakeSettings, presets: &[ConfigurePreset]) -> Self {
        let preset = settings
            .preset
            .as_deref()
            .and_then(|p| presets.iter().find(|x| x.name == p))
            .cloned();
        let dir_text = preset
            .as_ref()
            .and_then(|p| p.binary_dir.clone())
            .or_else(|| settings.build_dir.clone())
            .unwrap_or_else(|| DEFAULT_BUILD_DIR.to_string());
        let dir = PathBuf::from(&dir_text);
        let build_path = if dir.is_absolute() {
            dir
        } else {
            root.join(dir)
        };
        let choice = settings.choice();
        Resolved {
            preset_needs_binary_dir: preset.as_ref().is_some_and(|p| p.binary_dir.is_none()),
            build_type: settings
                .build_type
                .clone()
                .or_else(|| preset.as_ref().and_then(|p| p.build_type.clone())),
            preset,
            build_dir: display_relative(&build_path, root),
            build_path,
            build_target: choice.build,
            launch_target: choice.launch,
            jobs: settings.jobs,
        }
    }

    /// The configure command: `cmake --preset P` (with `-B` when the preset
    /// has no `binaryDir`), or `cmake -S . -B DIR`; always with
    /// `-DCMAKE_EXPORT_COMPILE_COMMANDS=ON` (for `clangd`) and the build
    /// type when one is chosen (without a preset it defaults to `Debug`).
    #[must_use]
    pub fn configure_command(&self, shell: Shell) -> String {
        let mut parts: Vec<String> = vec!["cmake".to_string()];
        if let Some(p) = &self.preset {
            parts.push("--preset".to_string());
            parts.push(quote(&p.name, shell));
            if self.preset_needs_binary_dir {
                parts.push("-B".to_string());
                parts.push(quote(&self.build_dir, shell));
            }
        } else {
            parts.extend(["-S".to_string(), ".".to_string(), "-B".to_string()]);
            parts.push(quote(&self.build_dir, shell));
        }
        let build_type = self.build_type.clone().or_else(|| {
            self.preset
                .is_none()
                .then(|| BUILD_TYPES.first().map(|s| (*s).to_string()))
                .flatten()
        });
        if let Some(bt) = build_type {
            parts.push(quote(&format!("-DCMAKE_BUILD_TYPE={bt}"), shell));
        }
        parts.push("-DCMAKE_EXPORT_COMPILE_COMMANDS=ON".to_string());
        parts.join(" ")
    }

    /// `--config T` (multi-config generators; single-config ones ignore it).
    fn config_flag(&self, flag: &str, shell: Shell) -> String {
        self.build_type
            .as_deref()
            .map_or_default(|bt| format!(" {flag} {}", quote(bt, shell)))
    }

    /// `cmake --build DIR [--config T] [--target X] -j [N]` for `target`
    /// (`None` or `all`: the default target).
    #[must_use]
    pub fn build_command(&self, target: Option<&str>, shell: Shell) -> String {
        let mut s = format!("cmake --build {}", quote(&self.build_dir, shell));
        s.push_str(&self.config_flag("--config", shell));
        if let Some(t) = target.filter(|t| *t != ALL_TARGET) {
            s.push_str(" --target ");
            s.push_str(&quote(t, shell));
        }
        match self.jobs {
            Some(n) => {
                let _ = write!(s, " -j {n}");
            }
            None => s.push_str(" -j"),
        }
        s
    }

    /// `cmake --build DIR --target clean`.
    #[must_use]
    pub fn clean_command(&self, shell: Shell) -> String {
        format!(
            "cmake --build {}{} --target clean",
            quote(&self.build_dir, shell),
            self.config_flag("--config", shell)
        )
    }

    /// `cmake --install DIR [--config T]`.
    #[must_use]
    pub fn install_command(&self, shell: Shell) -> String {
        format!(
            "cmake --install {}{}",
            quote(&self.build_dir, shell),
            self.config_flag("--config", shell)
        )
    }

    /// `ctest --test-dir DIR [-C T] --output-on-failure [-R REGEX]`.
    #[must_use]
    pub fn test_command(&self, regex: Option<&str>, shell: Shell) -> String {
        let mut s = format!(
            "ctest --test-dir {}{} --output-on-failure",
            quote(&self.build_dir, shell),
            self.config_flag("-C", shell)
        );
        if let Some(r) = regex {
            s.push_str(" -R ");
            s.push_str(&quote(r, shell));
        }
        s
    }

    /// The `ctest -R` expression that selects exactly test `name`.
    #[must_use]
    pub fn exact_test_regex(name: &str) -> String {
        format!("^{}$", cmake_regex_escape(name))
    }

    /// `cpack --config DIR/CPackConfig.cmake [-C T]`.
    #[must_use]
    pub fn package_command(&self, shell: Shell) -> String {
        format!(
            "cpack --config {}{}",
            quote(&format!("{}/CPackConfig.cmake", self.build_dir), shell),
            self.config_flag("-C", shell)
        )
    }

    /// Build the launch target, then start `program` with `launch`'s
    /// arguments, working directory (relative to `root`) and environment:
    /// one line, `&&`-chained so a failed build starts nothing.
    #[must_use]
    pub fn run_command(
        &self,
        target: &str,
        program: &Path,
        launch: &LaunchSettings,
        root: &Path,
        shell: Shell,
    ) -> String {
        let mut s = self.build_command(Some(target), shell);
        s.push_str(" && ");
        let cwd = launch_cwd(launch, root);
        match shell {
            Shell::Posix => {
                let _ = write!(s, "cd {} && ", quote(&cwd.to_string_lossy(), shell));
                if !launch.env.is_empty() {
                    s.push_str("env ");
                    for (k, v) in &launch.env {
                        s.push_str(&quote(&format!("{k}={v}"), shell));
                        s.push(' ');
                    }
                }
            }
            Shell::Cmd => {
                let _ = write!(s, "cd /d {} && ", quote(&cwd.to_string_lossy(), shell));
                for (k, v) in &launch.env {
                    let _ = write!(s, "set \"{k}={v}\" && ");
                }
            }
        }
        s.push_str(&quote(&program.to_string_lossy(), shell));
        for a in &launch.args {
            s.push(' ');
            s.push_str(&quote(a, shell));
        }
        s
    }

    /// The six lifecycle slots for this CMake project: configure, compile
    /// (the build target), test (`ctest`), install, package (`cpack`), and
    /// run (the launch target, when one is chosen and `program` gives its
    /// artifact).
    #[must_use]
    pub fn lifecycle(
        &self,
        program: Option<(&Path, &LaunchSettings)>,
        root: &Path,
        shell: Shell,
    ) -> LifecycleCommands {
        let run = self
            .launch_target
            .as_deref()
            .zip(program)
            .map(|(t, (p, l))| self.run_command(t, p, l, root, shell));
        LifecycleCommands {
            configure: Some(self.configure_command(shell)),
            compile: Some(self.build_command(self.build_target.as_deref(), shell)),
            test: Some(self.test_command(None, shell)),
            install: Some(self.install_command(shell)),
            package: Some(self.package_command(shell)),
            run,
        }
    }
}

/// The launch's working directory: `launch.cwd` resolved against `root`,
/// or `root`.
#[must_use]
pub fn launch_cwd(launch: &LaunchSettings, root: &Path) -> PathBuf {
    match launch.cwd.as_deref() {
        None | Some("" | ".") => root.to_path_buf(),
        Some(c) => {
            let p = PathBuf::from(c);
            if p.is_absolute() { p } else { root.join(p) }
        }
    }
}

/// The `clangd` arguments that point it at `build_dir`'s
/// `compile_commands.json`.
#[must_use]
pub fn clangd_args(build_dir: &Path) -> Vec<String> {
    vec![format!(
        "--compile-commands-dir={}",
        build_dir.to_string_lossy()
    )]
}

#[cfg(test)]
mod tests;
