//! The local crash-report path of the real `vix-egui` binary (T871,
//! `spec/crash-reports`): a debug build started with
//! `VIX_EGUI_SYNTHETIC_PANIC` panics right after loading settings, before any
//! window opens. Its home, configuration and data folders are a fresh
//! temporary directory holding ten older reports, so the test checks saving,
//! scrubbing, owner-only permissions, keeping the newest ten and the stderr
//! notice without touching the developer's own folders.

#![cfg(unix)]

use std::fs;
use std::os::unix::fs::PermissionsExt as _;
use std::path::PathBuf;
use std::process::Command;

/// The synthetic user name, long enough to be scrubbed.
const USER: &str = "vixcrashtester";

/// The crash reports in `dir`, sorted by name (oldest first).
fn reports(dir: &std::path::Path) -> Vec<PathBuf> {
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
    found.sort();
    found
}

#[test]
fn a_crash_saves_a_scrubbed_private_report_and_keeps_the_newest_ten() {
    let root = std::env::temp_dir().join(format!("vix-egui-crash-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let home = root.join(format!("home-{USER}"));
    let data = root.join("data");
    let crashes = data.join("vix").join("crashes");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&crashes).unwrap();
    for i in 0..10 {
        fs::write(
            crashes.join(format!("crash-20000101T0000{i:02}Z.txt")),
            "old",
        )
        .unwrap();
    }

    let message = format!(
        "synthetic crash in `private buffer text` under {}/notes.txt for {USER}",
        home.display()
    );
    let out = Command::new(env!("CARGO_BIN_EXE_vix-egui"))
        .current_dir(&home)
        .env("VIX_EGUI_SYNTHETIC_PANIC", &message)
        .env("HOME", &home)
        .env("USER", USER)
        .env("LOGNAME", USER)
        .env("XDG_CONFIG_HOME", root.join("config"))
        .env("XDG_DATA_HOME", &data)
        .env("XDG_STATE_HOME", root.join("state"))
        .env("XDG_CACHE_HOME", root.join("cache"))
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    assert_eq!(out.status.code(), Some(101), "{stderr}");

    // The newest ten are kept: the oldest seeded report made room.
    let kept = reports(&crashes);
    assert_eq!(kept.len(), 10, "{kept:?}");
    assert!(!crashes.join("crash-20000101T000000Z.txt").exists());
    let newest = kept.last().unwrap();
    let name = newest.file_name().unwrap().to_string_lossy().into_owned();
    assert!(!name.starts_with("crash-2000"), "{name}");

    // Where it is, printed after the standard panic message.
    assert!(stderr.contains(&name), "{stderr}");

    let report = fs::read_to_string(newest).unwrap();
    assert!(
        report.starts_with("Vix crash report\nversion: "),
        "{report}"
    );
    assert!(report.contains("\nfrontend: vix-egui\n"), "{report}");
    assert!(
        report.contains("panic: synthetic crash in `<removed>` under ~/notes.txt for <user>"),
        "{report}"
    );
    assert!(!report.contains("private buffer text"), "{report}");
    assert!(!report.contains(USER), "{report}");
    assert!(!report.contains(&home.display().to_string()), "{report}");

    let mode = fs::metadata(newest).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600, "mode {mode:o}");

    let _ = fs::remove_dir_all(&root);
}
