//! Local crash reports (`spec/crash-reports/index.md`).
//!
//! When Vix panics, [`install_hook`]'s hook writes a plain-text report to
//! `<data dir>/crashes/` before the terminal is restored. The report holds the
//! Vix version, the operating system and architecture, the panic message and
//! location, and a backtrace, with the working directory, the home directory,
//! the user name and any quoted text taken out ([`scrub`]). It never holds
//! buffer text, file names from the workspace beyond the part of a path under
//! the working directory that a backtrace frame names, or anything from the
//! environment.
//!
//! Nothing is sent anywhere. On the next start Vix says a report is waiting;
//! **Help → Report a Crash…** shows the newest one and, if asked, opens a
//! prefilled GitHub issue in the browser, where the user reviews it and
//! decides whether to submit.

#![cfg_attr(
    not(test),
    deny(
        clippy::arithmetic_side_effects,
        clippy::integer_division,
        clippy::modulo_arithmetic,
        clippy::as_conversions,
        clippy::indexing_slicing,
        clippy::string_slice
    )
)]

use crate::geo::Geo;
use std::fs;
use std::path::{Path, PathBuf};

/// How many reports are kept; older ones are deleted when a new one is written.
pub const KEEP: usize = 10;

/// Longest panic message kept in a report.
const MAX_MESSAGE: usize = 500;

/// Longest prefilled issue body, before URL encoding, so the URL stays under
/// the length browsers and GitHub accept.
const MAX_ISSUE_BODY: usize = 4000;

/// The file that records the newest report the user has already been told
/// about.
const SEEN_FILE: &str = "last-seen";

/// Where crash reports go: `<data dir>/crashes/`.
#[must_use]
pub fn crashes_dir() -> Option<PathBuf> {
    crate::settings::Settings::data_dir().map(|d| d.join("crashes"))
}

/// Install the panic hook that writes a report, in front of the hook already
/// installed (ratatui's, which restores the terminal and prints the panic).
///
/// The report names the terminal front end (`frontend: vix`); a desktop GUI
/// calls [`install_hook_for`] with its own name instead.
pub fn install_hook() {
    install_hook_for("vix");
}

/// [`install_hook`] for the front end named `frontend` (`"vix-egui"`, …),
/// which the report names on its `frontend:` line. A desktop GUI calls it
/// first thing in `main`; the hook it chains to is then the standard one,
/// which prints the panic to stderr.
pub fn install_hook_for(frontend: &'static str) {
    install_hook_with_dir(frontend, crashes_dir);
}

/// Internal seam for [`install_hook_for`] so tests can supply an isolated crash
/// directory without writing to the developer's real data directory.
fn install_hook_with_dir(
    frontend: &'static str,
    dir_fn: impl Fn() -> Option<PathBuf> + Send + Sync + 'static,
) {
    // Parse the active locale's messages now, not inside the hook (see
    // [`saved_notice`]).
    let _ = saved_notice(Path::new(""));
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let saved = dir_fn().and_then(|dir| {
            let message = info
                .payload()
                .downcast_ref::<&str>()
                .map(|s| (*s).to_string())
                .or_else(|| info.payload().downcast_ref::<String>().cloned())
                .unwrap_or_default();
            let location = info
                .location()
                .map_or_default(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()));
            let backtrace = std::backtrace::Backtrace::force_capture().to_string();
            let report = report_text_for(
                &Crash {
                    message: &message,
                    location: &location,
                    backtrace: &backtrace,
                },
                frontend,
            );
            save(&dir, &report, &timestamp()).ok()
        });
        previous(info);
        if let Some(path) = saved {
            eprintln!("{}", saved_notice(&path));
        }
    }));
}

/// The line printed after a crash, naming the saved report at `path`, in the
/// UI language (`msg.crash_report_saved`).
///
/// It runs inside the panic hook, so the lookup must not block. It does not:
/// `rust_i18n`'s current locale is an `ArcSwap` (lock-free), and each
/// locale's table in `vix-i18n` is a `OnceLock` that only blocks while it is
/// first being parsed. [`install_hook`] calls this once up front, so the
/// active locale's table and the English fallback are parsed before any panic
/// can happen; a later locale switch parses the new table on the next frame.
/// The one blocking case left, a panic inside that very first parse on the
/// same thread, cannot happen for a table that is already parsed, so no
/// English fallback is kept.
#[must_use]
pub fn saved_notice(path: &Path) -> String {
    t!("msg.crash_report_saved", path = path.display()).to_string()
}

/// What a panic reported.
#[derive(Debug, Clone, Copy)]
pub struct Crash<'a> {
    /// The panic payload, as text.
    pub message: &'a str,
    /// `file:line:column` of the panic, in Vix's source.
    pub location: &'a str,
    /// The captured backtrace.
    pub backtrace: &'a str,
}

/// The report text for `crash` in the terminal front end, scrubbed.
#[must_use]
pub fn report_text(crash: &Crash<'_>) -> String {
    report_text_for(crash, "vix")
}

/// The report text for `crash` in the front end named `frontend`, scrubbed.
#[must_use]
pub fn report_text_for(crash: &Crash<'_>, frontend: &str) -> String {
    let cwd = std::env::current_dir()
        .ok()
        .map(|d| d.to_string_lossy().into_owned());
    report_text_with(
        crash,
        frontend,
        home_dir().as_deref(),
        user_name().as_deref(),
        cwd.as_deref(),
    )
}

/// [`report_text_for`] with the home folder, user name and working directory
/// given, so a test need not change the process's own.
fn report_text_with(
    crash: &Crash<'_>,
    frontend: &str,
    home: Option<&str>,
    user: Option<&str>,
    cwd: Option<&str>,
) -> String {
    let scrub = |s: &str| scrub(&scrub_cwd(s, cwd, home), home, user);
    let message = scrub(&redact_quoted(crash.message));
    let message: String = message.chars().take(MAX_MESSAGE).collect();
    format!(
        "Vix crash report\n\
         version: {}\n\
         os: {} {}\n\
         frontend: {}\n\
         panic: {}\n\
         at: {}\n\
         \n\
         backtrace:\n{}\n",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH,
        frontend,
        message.trim(),
        scrub(crash.location),
        scrub(crash.backtrace).trim_end()
    )
}

/// `text` with the home directory replaced by `~` and the user name (when it
/// is at least three characters, so it cannot match everywhere) by `<user>`.
#[must_use]
pub fn scrub(text: &str, home: Option<&str>, user: Option<&str>) -> String {
    let mut out = text.to_string();
    if let Some(home) = home.filter(|h| h.len() > 1) {
        out = out.replace(home, "~");
    }
    if let Some(user) = user.filter(|u| u.chars().count() >= 3) {
        out = out.replace(user, "<user>");
    }
    out
}

/// `text` with the working directory (where Vix was started, usually the
/// workspace) replaced by `<cwd>`, so a path under it names no client or
/// project. Left alone when it is the root or the home folder itself, which
/// [`scrub`] already turns into `~`.
fn scrub_cwd(text: &str, cwd: Option<&str>, home: Option<&str>) -> String {
    match cwd {
        Some(dir) if dir.len() > 1 && Some(dir) != home => text.replace(dir, "<cwd>"),
        _ => text.to_string(),
    }
}

/// `message` with quoted text removed: anything between backquotes (the
/// standard library quotes string contents that way, as in "byte index 3 is
/// not a char boundary; … of `…`"), and double-quoted text longer than 40
/// characters (such as a failed `assert_eq!`'s values).
#[must_use]
pub fn redact_quoted(message: &str) -> String {
    let mut out = String::with_capacity(message.len());
    let mut rest = message;
    while let Some(open) = rest.find(['`', '"']) {
        let quote = if rest.as_bytes().get(open) == Some(&b'"') {
            '"'
        } else {
            '`'
        };
        let (before, after_open) = rest.split_once(quote).unwrap_or((rest, ""));
        let Some((inner, tail)) = after_open.split_once(quote) else {
            break;
        };
        out.push_str(before);
        out.push(quote);
        if quote == '`' || inner.chars().count() > 40 {
            out.push_str("<removed>");
        } else {
            out.push_str(inner);
        }
        out.push(quote);
        rest = tail;
    }
    out.push_str(rest);
    out
}

/// Write `report` as `crash-<stamp>.txt` in `dir`, then delete all but the
/// newest [`KEEP`] reports. Returns the new report's path.
///
/// The report is written with `vix_fileops::write_atomic_private`, so a new
/// report is owner-only (`0600` on Unix) whatever the umask, like Vix's other
/// private files (T857): it is scrubbed, but a backtrace still says what the
/// user was doing.
///
/// # Errors
///
/// Returns the I/O error if the directory or the file cannot be written.
pub fn save(dir: &Path, report: &str, stamp: &str) -> std::io::Result<PathBuf> {
    fs::create_dir_all(dir)?;
    let path = dir.join(format!("crash-{stamp}.txt"));
    vix_fileops::write_atomic_private(&path, report.as_bytes())?;
    let reports = reports(dir);
    for old in reports.iter().skip(KEEP) {
        let _ = fs::remove_file(old);
    }
    Ok(path)
}

/// The reports in `dir`, newest first.
#[must_use]
pub fn reports(dir: &Path) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.extension().is_some_and(|e| e == "txt")
                && p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with("crash-"))
        })
        .collect();
    // The names sort by time (`crash-<UTC stamp>.txt`).
    found.sort_unstable_by(|a, b| b.cmp(a));
    found
}

/// The newest report the user has not been told about yet, marking it told.
#[must_use]
pub fn take_unseen(dir: &Path) -> Option<PathBuf> {
    let newest = reports(dir).into_iter().next()?;
    let name = newest.file_name()?.to_string_lossy().into_owned();
    let seen = fs::read_to_string(dir.join(SEEN_FILE)).unwrap_or_default();
    if seen.trim() == name {
        return None;
    }
    let _ = fs::write(dir.join(SEEN_FILE), &name);
    Some(newest)
}

/// A prefilled "new issue" URL for `report` on `repository` (the GitHub
/// repository URL), using the bug report form's fields.
#[must_use]
pub fn issue_url(repository: &str, report: &str) -> String {
    let mut body: String = report.chars().take(MAX_ISSUE_BODY).collect();
    if body.len() < report.len() {
        body.push_str("\n[… truncated: the full report is in Vix's crashes folder]");
    }
    let body = format!("Vix crashed. The crash report it saved:\n\n```text\n{body}\n```");
    let field = |line: &str| {
        report
            .lines()
            .find_map(|l| l.strip_prefix(line))
            .unwrap_or("")
            .trim()
            .to_string()
    };
    let title = format!(
        "Crash: {}",
        field("panic: ").chars().take(80).collect::<String>()
    );
    format!(
        "{}/issues/new?template=bug_report.yml&title={}&what-happened={}&version={}&os={}",
        repository.trim_end_matches('/'),
        encode(&title),
        encode(&body),
        encode(&field("version: ")),
        encode(&field("os: "))
    )
}

/// The upper-case hex digit for a nibble (`0..=15`; larger values cannot occur).
fn hex_digit(nibble: u8) -> char {
    char::from_digit(u32::from(nibble), 16).map_or('0', |c| c.to_ascii_uppercase())
}

/// Percent-encode `text` for a URL query value.
fn encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len().times(3));
    for &b in text.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(b));
        } else {
            out.push('%');
            out.push(hex_digit(b >> 4));
            out.push(hex_digit(b & 0xF));
        }
    }
    out
}

/// The current UTC time as `YYYYMMDDTHHMMSSZ`, sortable, for a report name.
fn timestamp() -> String {
    jiff::Timestamp::now()
        .strftime("%Y%m%dT%H%M%SZ")
        .to_string()
}

fn home_dir() -> Option<String> {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
        .map(|h| h.to_string_lossy().into_owned())
}

fn user_name() -> Option<String> {
    std::env::var_os(if cfg!(windows) { "USERNAME" } else { "USER" })
        .map(|u| u.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(tag: &str) -> PathBuf {
        let dir = vix_fileops::user_dirs::temp_dir()
            .join(format!("vix-crash-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn scrub_hides_home_and_user() {
        let s = scrub(
            "/home/ana/src/x.rs and /home/ana/.cargo ana",
            Some("/home/ana"),
            Some("ana"),
        );
        assert_eq!(s, "~/src/x.rs and ~/.cargo <user>");
        // A short user name would match everywhere, so it is left alone.
        assert_eq!(scrub("a b", None, Some("a")), "a b");
        assert_eq!(scrub("/x", Some("/"), None), "/x");
    }

    #[test]
    fn report_text_hides_the_working_directory() {
        let crash = Crash {
            message: "failed to open /home/ana/clients/acme-merger/notes.md",
            location: "/home/ana/clients/acme-merger/vendor/x/src/lib.rs:3:1",
            backtrace: "   0: x::f\n             at /home/ana/clients/acme-merger/vendor/x/src/lib.rs:3:1\n",
        };
        let r = report_text_with(
            &crash,
            "vix",
            Some("/home/ana"),
            Some("ana"),
            Some("/home/ana/clients/acme-merger"),
        );
        assert!(!r.contains("acme-merger"), "{r}");
        assert!(r.contains("panic: failed to open <cwd>/notes.md"), "{r}");
        assert!(r.contains("at: <cwd>/vendor/x/src/lib.rs:3:1"), "{r}");
        assert!(r.contains("at <cwd>/vendor/x/src/lib.rs:3:1"), "{r}");
        // Elsewhere under home is still "~"; the home folder itself, or the
        // root, as the working directory changes nothing more.
        let other = report_text_with(
            &crash,
            "vix",
            Some("/home/ana"),
            Some("ana"),
            Some("/home/ana"),
        );
        assert!(
            other.contains("panic: failed to open ~/clients/acme-merger/notes.md"),
            "{other}"
        );
        let root = report_text_with(&crash, "vix", None, None, Some("/"));
        assert!(root.contains("/home/ana/clients"), "{root}");
    }

    #[test]
    fn redact_removes_backquoted_and_long_quoted_text() {
        assert_eq!(
            redact_quoted("byte index 3 is not a char boundary; it is inside 'é' of `secret text`"),
            "byte index 3 is not a char boundary; it is inside 'é' of `<removed>`"
        );
        let long = format!("left: \"{}\", right: \"ok\"", "x".repeat(50));
        assert_eq!(redact_quoted(&long), "left: \"<removed>\", right: \"ok\"");
        assert_eq!(redact_quoted("unclosed `quote"), "unclosed `quote");
        assert_eq!(redact_quoted("plain"), "plain");
    }

    #[test]
    fn report_text_has_the_fields_and_no_secrets() {
        let r = report_text(&Crash {
            message: "boom of `my private line`",
            location: "tui/src/app.rs:10:5",
            backtrace: "   0: vix::app::run\n",
        });
        assert!(r.starts_with("Vix crash report\nversion: "), "{r}");
        assert!(r.contains(&format!(
            "os: {} {}",
            std::env::consts::OS,
            std::env::consts::ARCH
        )));
        assert!(r.contains("panic: boom of `<removed>`"), "{r}");
        assert!(r.contains("\nfrontend: vix\npanic: "), "{r}");
        let gui = report_text_for(
            &Crash {
                message: "m",
                location: "",
                backtrace: "",
            },
            "vix-egui",
        );
        assert!(gui.contains("\nfrontend: vix-egui\n"), "{gui}");
        assert!(r.contains("at: tui/src/app.rs:10:5"));
        assert!(r.contains("backtrace:\n   0: vix::app::run"));
        assert!(!r.contains("my private line"));
        let long = "y".repeat(MAX_MESSAGE * 2);
        let r = report_text(&Crash {
            message: &long,
            location: "",
            backtrace: "",
        });
        assert!(r.contains(&"y".repeat(MAX_MESSAGE)) && !r.contains(&"y".repeat(MAX_MESSAGE + 1)));
    }

    #[test]
    fn save_keeps_the_newest_reports() {
        let dir = scratch("keep");
        for i in 0..(KEEP + 3) {
            save(&dir, "r", &format!("20260101T0000{i:02}Z")).unwrap();
        }
        let kept = reports(&dir);
        assert_eq!(kept.len(), KEEP);
        assert!(kept[0].ends_with(format!("crash-20260101T0000{:02}Z.txt", KEEP + 2)));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    #[cfg(unix)]
    fn a_saved_report_is_private_to_its_owner() {
        use std::os::unix::fs::PermissionsExt as _;
        // T857: a report was written with the default mode (0644 under the
        // usual umask), readable by every account on the machine.
        let dir = scratch("private");
        let path = save(&dir, "r", "20260101T000000Z").unwrap();
        let mode = fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600, "mode {mode:o}");
        assert_eq!(fs::read_to_string(&path).unwrap(), "r");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn take_unseen_tells_once_per_new_report() {
        let dir = scratch("seen");
        assert_eq!(take_unseen(&dir), None);
        let first = save(&dir, "r", "20260101T000000Z").unwrap();
        assert_eq!(take_unseen(&dir), Some(first));
        assert_eq!(take_unseen(&dir), None);
        let second = save(&dir, "r", "20260102T000000Z").unwrap();
        assert_eq!(take_unseen(&dir), Some(second));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn issue_url_prefills_the_bug_form() {
        let report = "Vix crash report\nversion: 2.0.2\nos: macos aarch64\npanic: index out of bounds\nat: x\n";
        let url = issue_url("https://github.com/vixide/vix/", report);
        assert!(url.starts_with(
            "https://github.com/vixide/vix/issues/new?template=bug_report.yml&title=Crash%3A%20index%20out%20of%20bounds&what-happened="
        ), "{url}");
        assert!(url.ends_with("&version=2.0.2&os=macos%20aarch64"), "{url}");
        let huge = format!("{report}{}", "z".repeat(MAX_ISSUE_BODY * 2));
        let url = issue_url("https://github.com/vixide/vix", &huge);
        assert!(url.contains("truncated"));
        assert!(url.len() < MAX_ISSUE_BODY * 3 + 1000);
    }

    /// The line printed after a crash is translated, names the report and
    /// never comes back as the bare key (T847).
    #[test]
    fn the_saved_notice_is_translated_and_names_the_report() {
        let path = Path::new("/tmp/crashes/crash-20260101T000000Z.txt");
        let notice = saved_notice(path);
        assert_eq!(
            notice,
            t!("msg.crash_report_saved", path = path.display()).to_string()
        );
        assert!(notice.contains("crash-20260101T000000Z.txt"), "{notice}");
        assert!(!notice.contains("msg.crash_report_saved"), "{notice}");
    }

    #[test]
    fn encode_escapes_everything_but_unreserved() {
        assert_eq!(encode("a b/é&"), "a%20b%2F%C3%A9%26");
    }

    #[test]
    fn timestamp_is_a_sortable_utc_stamp() {
        let stamp = timestamp();
        assert_eq!(stamp.len(), 16, "{stamp}");
        assert_eq!(stamp.as_bytes().get(8), Some(&b'T'));
        assert!(stamp.ends_with('Z'));
        assert!(
            stamp
                .chars()
                .filter(|c| *c != 'T' && *c != 'Z')
                .all(|c| c.is_ascii_digit())
        );
    }

    #[test]
    fn redact_quoted_keeps_an_unterminated_quote_as_is() {
        assert_eq!(
            redact_quoted("left: \"open and never closed"),
            "left: \"open and never closed"
        );
        assert_eq!(redact_quoted("a `tick"), "a `tick");
        assert_eq!(redact_quoted("no quotes at all"), "no quotes at all");
    }

    #[test]
    fn home_and_user_come_from_the_environment() {
        let var = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
        let expected = std::env::var_os(var).map(|h| h.to_string_lossy().into_owned());
        assert_eq!(home_dir(), expected);
        let var = if cfg!(windows) { "USERNAME" } else { "USER" };
        let expected = std::env::var_os(var).map(|h| h.to_string_lossy().into_owned());
        assert_eq!(user_name(), expected);
    }

    /// The panic hook writes a scrubbed report under the data directory and
    /// still chains to the previous hook, on every platform without touching
    /// the developer's real data directory.
    #[test]
    fn the_installed_hook_saves_a_report_and_chains_to_the_previous_hook() {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicBool, Ordering};
        let dir = crate::app::cov4::temp("hook");
        let dir_for_hook = dir.clone();

        // The panic hook is process-wide: a test failing on another thread
        // while this one runs panics through these hooks too. They write no
        // report for it (its directory is `None`) and pass it on to the
        // harness's hook, so its message still reaches the test output
        // (T940: one was lost, leaving only this hook's notice).
        let original = Arc::new(std::panic::take_hook());
        let ours = std::thread::current().id();
        let chained = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&chained);
        let others = Arc::clone(&original);
        std::panic::set_hook(Box::new(move |info| {
            if std::thread::current().id() == ours {
                flag.store(true, Ordering::SeqCst);
            } else {
                others(info);
            }
        }));
        install_hook_with_dir("vix-test", move || {
            (std::thread::current().id() == ours).then(|| dir_for_hook.clone())
        });
        let caught_str = std::panic::catch_unwind(|| {
            panic!("r4 hook test \"short secret\"");
        });
        let caught_owned = std::panic::catch_unwind(|| {
            panic!("{}", String::from("r4 owned panic payload"));
        });
        // Also cover the `saved == None` branch when no report directory exists,
        // chained onto a quiet hook so it doesn't overwrite `dir`'s report.
        let _ = std::panic::take_hook();
        let others = Arc::clone(&original);
        std::panic::set_hook(Box::new(move |info| {
            if std::thread::current().id() != ours {
                others(info);
            }
        }));
        install_hook_with_dir("vix-test", || None);
        let caught_none = std::panic::catch_unwind(|| {
            panic!("l2 no-dir panic");
        });
        // Restore: drop our hook, put back the harness's.
        let _ = std::panic::take_hook();
        match Arc::try_unwrap(original) {
            Ok(hook) => std::panic::set_hook(hook),
            Err(shared) => std::panic::set_hook(Box::new(move |info| shared(info))),
        }

        assert!(caught_str.is_err());
        assert!(caught_owned.is_err());
        assert!(caught_none.is_err());
        assert!(
            chained.load(Ordering::SeqCst),
            "the previous hook still ran"
        );
        let after = reports(&dir);
        assert!(after.len() <= KEEP);
        assert_ne!(after, [] as [std::path::PathBuf; 0]);
        let ours = after
            .iter()
            .filter_map(|p| fs::read_to_string(p).ok())
            .find(|text| text.contains("r4 hook test") || text.contains("r4 owned panic payload"))
            .expect("a report for this panic was written");
        assert!(ours.starts_with("Vix crash report"), "{ours}");
        assert!(ours.contains("frontend: vix-test"), "{ours}");
        let _ = fs::remove_dir_all(&dir);
    }
}
