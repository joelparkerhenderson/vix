//! The PDF preview's tool runs (T803) against small fixture PDFs: the page
//! count, a rendered page's size and the extracted text, and the refusals for
//! a password-protected, damaged or oversized file. The Poppler runs are
//! skipped (with a note) on a machine without Poppler; the parsing they rely
//! on is unit-tested in `src/pdf.rs` everywhere.
#![cfg(feature = "pdf")]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "tests fail loudly on a broken fixture"
)]

use std::path::PathBuf;
use std::sync::Arc;

use vix_editor::pdf::{self, Limits, PdfError, Poppler};

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

fn snapshot(name: &str) -> Arc<[u8]> {
    pdf::read_snapshot(&fixture(name), &Limits::default()).unwrap()
}

/// Poppler, or `None` (and a note) where it is not installed.
fn poppler() -> Option<Poppler> {
    let tools = Poppler::find_on_path();
    if tools.is_none() {
        eprintln!("Poppler is not installed: skipping the tool runs");
    }
    tools
}

#[test]
fn the_fixture_has_two_pages_that_render_and_read_as_text() {
    let Some(tools) = poppler() else {
        return;
    };
    let limits = Limits::default();
    let bytes = snapshot("two-pages.pdf");
    let info = pdf::run::info(&tools, &bytes, &limits).unwrap();
    assert_eq!(info.pages, 2);
    let page = pdf::run::render_page(&tools, &bytes, &info, 2, 300, &limits).unwrap();
    // US Letter (612 x 792 pt) at 300 px wide.
    assert_eq!(page.width(), 300);
    assert!((388..=389).contains(&page.height()), "{}", page.height());
    let text = pdf::run::extract_text(&tools, &bytes, &limits).unwrap();
    let view = pdf::text_view(&text, |p| format!("== {p} =="));
    assert!(view.contains("== 1 ==\nHello from Vix page one"), "{view}");
    assert!(view.contains("== 2 ==\nSecond page text"), "{view}");
    assert!(matches!(
        pdf::run::render_page(&tools, &bytes, &info, 3, 300, &limits),
        Err(PdfError::NoSuchPage { page: 3, pages: 2 })
    ));
}

#[test]
fn a_password_protected_or_damaged_file_says_so() {
    let Some(tools) = poppler() else {
        return;
    };
    let limits = Limits::default();
    assert_eq!(
        pdf::run::info(&tools, &snapshot("encrypted.pdf"), &limits),
        Err(PdfError::Encrypted)
    );
    assert!(matches!(
        pdf::run::info(&tools, &snapshot("damaged.pdf"), &limits),
        Err(PdfError::Damaged(_))
    ));
}

#[test]
fn a_page_over_the_pixel_limit_never_runs_the_renderer() {
    let limits = Limits::default().with_max_page_pixels(100);
    let info = pdf::DocInfo::uniform(
        1,
        pdf::PageSize {
            width: 612_000,
            height: 792_000,
        },
    );
    // A renderer that does not exist: the size check refuses first.
    let tools = Poppler::find(|n| Some(PathBuf::from(format!("/nonexistent/{n}")))).unwrap();
    assert!(matches!(
        pdf::run::render_page(&tools, &snapshot("two-pages.pdf"), &info, 1, 300, &limits),
        Err(PdfError::PageTooLarge { width: 300, .. })
    ));
    // And a missing program is an I/O error, not a panic.
    let limits = Limits::default();
    assert!(matches!(
        pdf::run::info(&tools, &snapshot("two-pages.pdf"), &limits),
        Err(PdfError::Io(_))
    ));
}

#[test]
fn a_file_over_the_size_limit_is_not_read() {
    let limits = Limits::default().with_max_file_bytes(100);
    assert!(matches!(
        pdf::read_snapshot(&fixture("two-pages.pdf"), &limits),
        Err(PdfError::FileTooLarge { limit: 100, .. })
    ));
    assert!(matches!(
        pdf::read_snapshot(&fixture("missing.pdf"), &Limits::default()),
        Err(PdfError::Io(_))
    ));
}

/// A fake tool: a shell script in the isolated test scratch directory.
#[cfg(unix)]
fn fake_tool(name: &str, body: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = vix_fileops::user_dirs::temp_dir().join(format!("pdf-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(name);
    std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path
}

#[cfg(unix)]
#[test]
fn a_tool_that_hangs_is_stopped_at_the_time_limit() {
    let tool = fake_tool("hang", "exec sleep 30");
    let tools = Poppler::find(|_| Some(tool.clone())).unwrap();
    let limits = Limits::default().with_timeout(std::time::Duration::from_millis(300));
    let started = std::time::Instant::now();
    assert_eq!(
        pdf::run::info(&tools, &snapshot("two-pages.pdf"), &limits),
        Err(PdfError::TimedOut)
    );
    assert!(started.elapsed() < std::time::Duration::from_secs(10));
}

#[cfg(unix)]
#[test]
fn a_tool_that_writes_without_end_is_stopped_at_the_output_cap() {
    let tool = fake_tool("flood", "exec yes");
    let tools = Poppler::find(|_| Some(tool.clone())).unwrap();
    assert_eq!(
        pdf::run::extract_text(&tools, &snapshot("two-pages.pdf"), &Limits::default()),
        Err(PdfError::OutputTooLarge)
    );
}
