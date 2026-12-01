//! Where Vix keeps the user's configuration and data, in one place.
//!
//! Settings, the saved session, DB history and the saved queries live in the
//! user's configuration directory (`~/.config/vix/` on Linux and macOS), and
//! IM history and crash reports in the data directory. Every lookup goes through
//! this module so a test build can swap the real directories for a throwaway
//! one: the `tui` tests build an `App` that persists settings, the session and
//! history, and before this module an ordinary `cargo test` rewrote the
//! developer's real configuration.
//!
//! The `isolated-user-dirs` feature does that swap. Only dev-dependencies turn it
//! on, so a normal build never has it; with it on, every path below is inside a
//! per-process directory under the system temporary directory and the real home
//! is never read or written. Owning spec: `crates/vix-fileops/spec/index.md`.

use std::path::PathBuf;

use serde::Serialize;
use serde::de::DeserializeOwned;

// With `isolated-user-dirs` (tests only) the real directories are never looked
// up, so `etcetera` is unused in that build; name it so Cargo's
// unused-dependency check does not flag the normal dependency.
#[cfg(feature = "isolated-user-dirs")]
use etcetera as _;

/// Whether the user directories are isolated from the real home (the
/// `isolated-user-dirs` feature). Tests that write configuration check this
/// before they do.
///
/// # Examples
///
/// ```
/// // Without the feature the real directories are used.
/// assert_eq!(vix_fileops::user_dirs::is_isolated(), cfg!(feature = "isolated-user-dirs"));
/// ```
#[must_use]
pub const fn is_isolated() -> bool {
    cfg!(feature = "isolated-user-dirs")
}

/// The per-process root that stands in for the home directory when isolated
/// (and, for this crate's own tests, for the recovery directory).
///
/// It is `<temp dir>/vix-isolated-home/<pid>`, claimed once per process: the
/// process holds an exclusive lock on the root's owner file for as long as it
/// runs, and the first claim in every process removes the roots whose owner
/// lock is free (their process has ended). So a test run leaves at most its
/// own root behind, and the next run removes it; the system temporary
/// directory itself only ever gains the one `vix-isolated-home` directory.
#[cfg(any(test, feature = "isolated-user-dirs"))]
pub(crate) fn isolated_root() -> PathBuf {
    static ROOT: std::sync::OnceLock<(PathBuf, Option<std::fs::File>)> = std::sync::OnceLock::new();
    ROOT.get_or_init(claim_isolated_root).0.clone()
}

/// The owner-lock file inside every isolated root.
#[cfg(any(test, feature = "isolated-user-dirs"))]
const OWNER_LOCK: &str = ".vix-owner.lock";

/// Sweep the ended roots, then create, lock and return this process's root
/// (with its open, locked owner file, kept for the life of the process).
#[cfg(any(test, feature = "isolated-user-dirs"))]
fn claim_isolated_root() -> (PathBuf, Option<std::fs::File>) {
    let parent = std::env::temp_dir().join("vix-isolated-home");
    sweep_ended_roots(&parent);
    let root = parent.join(std::process::id().to_string());
    let _ = std::fs::create_dir_all(root.join("tmp"));
    (root.clone(), lock_owner(&root))
}

/// Remove every root under `parent` whose owner lock can be taken, i.e. whose
/// process has ended. A root without an owner file is left alone: it is being
/// set up right now (see [`lock_owner`]).
#[cfg(any(test, feature = "isolated-user-dirs"))]
fn sweep_ended_roots(parent: &std::path::Path) {
    let Ok(entries) = std::fs::read_dir(parent) else {
        return;
    };
    for entry in entries.flatten() {
        let dir = entry.path();
        let Ok(owner) = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(dir.join(OWNER_LOCK))
        else {
            continue;
        };
        if owner.try_lock().is_ok() {
            drop(owner);
            let _ = std::fs::remove_dir_all(&dir);
        }
    }
}

/// Create `root`'s owner file already locked: it is locked under a private
/// name and only then renamed into place, so a concurrent sweep never sees an
/// owner file it could lock. `None` when the file system refuses (the root
/// then simply outlives the process, as every root did before).
#[cfg(any(test, feature = "isolated-user-dirs"))]
fn lock_owner(root: &std::path::Path) -> Option<std::fs::File> {
    let staging = root.join(format!("{OWNER_LOCK}.new"));
    let file = std::fs::File::create(&staging).ok()?;
    file.lock().ok()?;
    std::fs::rename(&staging, root.join(OWNER_LOCK)).ok()?;
    Some(file)
}

/// The directory for scratch files: the system temporary directory, or, with
/// `isolated-user-dirs` (tests only, and in this crate's own tests), a `tmp` directory inside the
/// per-process isolated root, which is removed with that root once the
/// process has ended (see `crates/vix-fileops/spec/index.md`). Code and tests
/// that make temporary files or directories take this directory instead of
/// `std::env::temp_dir`, so a test run cannot litter the real one.
///
/// # Examples
///
/// ```
/// let dir = vix_fileops::user_dirs::temp_dir();
/// assert!(dir.starts_with(std::env::temp_dir()));
/// ```
#[must_use]
pub fn temp_dir() -> PathBuf {
    #[cfg(any(test, feature = "isolated-user-dirs"))]
    {
        let dir = isolated_root().join("tmp");
        // Normally made when the root was claimed; a test may have removed it.
        let _ = std::fs::create_dir_all(&dir);
        dir
    }
    #[cfg(not(any(test, feature = "isolated-user-dirs")))]
    {
        std::env::temp_dir()
    }
}

/// The configuration file `<config dir>/<app>/<name>.toml`, or `None` when the
/// platform has no configuration directory.
///
/// # Examples
///
/// ```
/// let path = vix_fileops::user_dirs::config_file("vix", "config").unwrap();
/// assert!(path.ends_with("vix/config.toml"));
/// ```
#[must_use]
pub fn config_file(app: &str, name: &str) -> Option<PathBuf> {
    #[cfg(feature = "isolated-user-dirs")]
    {
        Some(
            isolated_root()
                .join("config")
                .join(app)
                .join(format!("{name}.toml")),
        )
    }
    #[cfg(not(feature = "isolated-user-dirs"))]
    {
        confy::get_configuration_file_path(app, Some(name)).ok()
    }
}

/// The data directory for `app` (`~/.local/share/<app>` on Linux and macOS), or
/// `None` when the home directory cannot be found.
///
/// # Examples
///
/// ```
/// let dir = vix_fileops::user_dirs::data_dir("vix").unwrap();
/// assert!(dir.ends_with("vix"));
/// ```
#[must_use]
pub fn data_dir(app: &str) -> Option<PathBuf> {
    #[cfg(feature = "isolated-user-dirs")]
    {
        Some(isolated_root().join("data").join(app))
    }
    #[cfg(not(feature = "isolated-user-dirs"))]
    {
        use etcetera::BaseStrategy as _;
        etcetera::choose_base_strategy()
            .ok()
            .map(|s| s.data_dir().join(app))
    }
}

/// Load `<config dir>/<app>/<name>.toml`, writing the default out when the file
/// is missing (as `confy::load` does).
///
/// # Errors
///
/// A [`confy::ConfyError`] when the configuration directory cannot be found or
/// the file cannot be read or parsed.
///
/// # Examples
///
/// ```
/// use serde::{Deserialize, Serialize};
/// #[derive(Default, Serialize, Deserialize)]
/// struct Demo { n: u32 }
/// // A missing file yields the default (this writes it under the user dir).
/// let _ = vix_fileops::user_dirs::load::<Demo>("vix-doctest", "demo");
/// ```
pub fn load<T: Serialize + DeserializeOwned + Default>(
    app: &str,
    name: &str,
) -> Result<T, confy::ConfyError> {
    load_from(config_file(app, name))
}

/// Core of [`load`], taking an already-resolved path.
fn load_from<T: Serialize + DeserializeOwned + Default>(
    path: Option<PathBuf>,
) -> Result<T, confy::ConfyError> {
    match path {
        Some(path) => confy::load_path(path),
        None => Err(confy::ConfyError::BadConfigDirectory(
            "no configuration directory".to_string(),
        )),
    }
}

/// Store `value` as `<config dir>/<app>/<name>.toml`, creating the directory.
///
/// # Errors
///
/// A [`confy::ConfyError`] when the configuration directory cannot be found or
/// the file cannot be written.
pub fn store<T: Serialize>(app: &str, name: &str, value: &T) -> Result<(), confy::ConfyError> {
    store_to(config_file(app, name), value)
}

/// Core of [`store`], taking an already-resolved path.
fn store_to<T: Serialize>(path: Option<PathBuf>, value: &T) -> Result<(), confy::ConfyError> {
    match path {
        Some(path) => confy::store_path(path, value),
        None => Err(confy::ConfyError::BadConfigDirectory(
            "no configuration directory".to_string(),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_feature_flag_matches_the_build() {
        assert_eq!(is_isolated(), cfg!(feature = "isolated-user-dirs"));
    }

    #[test]
    fn config_file_has_the_confy_shape() {
        let path = config_file("vix", "config").expect("a config dir");
        assert!(path.ends_with("vix/config.toml"), "{path:?}");
    }

    #[test]
    fn data_dir_ends_in_the_app_name() {
        let dir = data_dir("vix").expect("a data dir");
        assert!(dir.ends_with("vix"), "{dir:?}");
    }

    #[cfg(feature = "isolated-user-dirs")]
    #[test]
    fn isolated_dirs_never_touch_the_real_home() {
        let tmp = std::env::temp_dir();
        for path in [
            config_file("vix", "config").expect("config"),
            config_file("vix", "session").expect("session"),
            data_dir("vix").expect("data"),
        ] {
            assert!(path.starts_with(&tmp), "{path:?} is outside {tmp:?}");
            assert!(path.starts_with(isolated_root()), "{path:?}");
            assert!(
                path.to_string_lossy().contains("vix-isolated-home"),
                "{path:?}"
            );
        }
    }

    #[test]
    fn temp_dir_is_inside_the_isolated_root_and_exists() {
        let dir = temp_dir();
        assert!(dir.starts_with(isolated_root()), "{dir:?}");
        assert!(dir.is_dir(), "{dir:?}");
    }

    #[test]
    fn the_isolated_root_holds_its_owner_lock() {
        let root = isolated_root();
        let owner = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(root.join(OWNER_LOCK))
            .expect("owner file");
        // This process holds the lock, so a second handle cannot take it, and
        // a sweep leaves the live root alone.
        assert!(owner.try_lock().is_err());
        sweep_ended_roots(root.parent().expect("parent"));
        assert!(root.is_dir());
    }

    #[test]
    fn a_sweep_removes_ended_roots_and_keeps_unlocked_setups() {
        let parent =
            std::env::temp_dir().join(format!("vix-fileops-sweep-test-{}", std::process::id()));
        let ended = parent.join("ended");
        let setting_up = parent.join("setting-up");
        std::fs::create_dir_all(&ended).unwrap();
        std::fs::create_dir_all(&setting_up).unwrap();
        // An owner file nobody holds: its process has ended.
        std::fs::write(ended.join(OWNER_LOCK), "").unwrap();
        sweep_ended_roots(&parent);
        assert!(!ended.exists());
        assert!(setting_up.is_dir());
        // A root locked by a live owner survives.
        let live = parent.join("live");
        std::fs::create_dir_all(&live).unwrap();
        let held = lock_owner(&live).expect("lock");
        sweep_ended_roots(&parent);
        assert!(live.is_dir());
        drop(held);
        sweep_ended_roots(&parent);
        assert!(!live.exists());
        std::fs::remove_dir_all(&parent).unwrap();
    }

    #[cfg(feature = "isolated-user-dirs")]
    #[test]
    fn isolated_store_and_load_round_trip_in_the_temp_dir() {
        use serde::Deserialize;
        #[derive(Default, Debug, PartialEq, Serialize, Deserialize)]
        struct Demo {
            n: u32,
        }
        store("vix-test", "demo", &Demo { n: 7 }).expect("store");
        let back: Demo = load("vix-test", "demo").expect("load");
        assert_eq!(back, Demo { n: 7 });
        let path = config_file("vix-test", "demo").expect("path");
        assert!(path.is_file());
        assert!(path.starts_with(std::env::temp_dir()));
    }

    #[test]
    fn missing_config_dir_returns_bad_config_directory() {
        use serde::Deserialize;
        #[derive(Default, Debug, Serialize, Deserialize)]
        struct Demo {
            n: u32,
        }
        assert!(matches!(
            load_from::<Demo>(None),
            Err(confy::ConfyError::BadConfigDirectory(_))
        ));
        assert!(matches!(
            store_to(None, &Demo { n: 1 }),
            Err(confy::ConfyError::BadConfigDirectory(_))
        ));
    }
}
