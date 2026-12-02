//! The PDF tab (T803) through the real `App`: opening the fixture, the page
//! keys, the go-to-page prompt, the status segment and the text view; the
//! install hint on a machine without Poppler; and the refusal of a
//! password-protected file. The runs that need Poppler skip without it.
#![allow(
    clippy::wildcard_imports,
    reason = "every test needs a handful of the shared helpers in common.rs"
)]

use crate::integration::common::*;
use vix_editor::pdf::{Mode, Poppler, TextState};

/// A copy of fixture `name` in a fresh scratch directory, and an App there
/// that can show images (half blocks, as with no terminal to ask).
fn setup(tag: &str, name: &str) -> (App, PathBuf) {
    let dir = unique_dir(tag);
    let src = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../crates/vix-editor/tests/fixtures")
        .join(name);
    let path = dir.join(name);
    fs::copy(&src, &path).unwrap();
    let mut app = app_at(&dir);
    app.picker = Some(ratatui_image::picker::Picker::halfblocks());
    (app, path)
}

/// Draw one frame, as the event loop would, so a PDF view learns its size.
fn draw(app: &mut App) -> String {
    use ratatui::{Terminal, backend::TestBackend};
    let mut term = Terminal::new(TestBackend::new(160, 30)).unwrap();
    term.draw(|f| vix::ui::draw(app, f)).unwrap();
    let buf = term.backend().buffer().clone();
    (0..buf.area.height)
        .map(|y| {
            (0..buf.area.width)
                .map(|x| buf[(x, y)].symbol().to_string())
                .collect::<String>()
                + "\n"
        })
        .collect()
}

/// Draw, then let the workers finish what the draw asked for.
fn settle(app: &mut App) -> String {
    let screen = draw(app);
    app.wait_pdf(Duration::from_secs(20));
    draw(app);
    screen
}

fn messages(app: &App) -> Vec<String> {
    app.messages.items.iter().map(|m| m.text.clone()).collect()
}

#[test]
fn without_poppler_opening_a_pdf_shows_the_install_hint() {
    let (mut app, path) = setup("t803-hint", "two-pages.pdf");
    app.pdf.tools = vix::app::pdf::Tools::Missing;
    let tabs = app.editor.tabs.len();
    app.open_initial(&path);
    app.wait_pdf(Duration::from_secs(5));
    assert!(
        app.editor.tabs.iter().all(|t| !t.is_pdf()),
        "nothing opened"
    );
    assert_eq!(app.editor.tabs.len(), tabs);
    assert!(
        messages(&app)
            .iter()
            .any(|m| m.contains("pdftoppm") && m.contains("poppler")),
        "{:?}",
        messages(&app)
    );
    assert!(app.status.contains("pdfinfo"), "{}", app.status);
}

#[test]
fn a_pdf_opens_at_page_one_and_pages_zoom_and_text_work() {
    if Poppler::find_on_path().is_none() {
        eprintln!("Poppler is not installed: skipping");
        return;
    }
    let (mut app, path) = setup("t803-open", "two-pages.pdf");
    app.open_initial(&path);
    app.wait_pdf(Duration::from_secs(20));
    let tab = app.editor.active_tab().expect("a PDF tab opened");
    assert!(tab.is_pdf() && tab.is_image() && tab.read_only);
    assert_eq!(app.editor.tabs.len(), 1, "the empty starting tab gave way");
    assert_eq!(app.focus, Focus::Editor);
    assert!(app.status.contains("2 pages"), "{}", app.status);
    // The long opening hint would crowd the segment out of a narrow bar.
    app.status.clear();
    let screen = settle(&mut app);
    assert!(screen.contains("Page 1/2"), "the status segment: {screen}");
    {
        let doc = app.editor.active_tab().unwrap().pdf.as_ref().unwrap();
        let r = doc.rendered.as_ref().expect("page 1 rendered");
        assert_eq!((r.page, r.width), (1, doc.view_px.0), "fit width");
        assert!(
            app.editor.active_tab().unwrap().image.is_some(),
            "shown through the image path"
        );
    }

    // n / p / End / Home move between the pages; the status bar follows.
    app.on_key(key('n'));
    app.status.clear();
    let screen = settle(&mut app);
    assert!(screen.contains("Page 2/2"), "{screen}");
    let doc = app.editor.active_tab().unwrap().pdf.as_ref().unwrap();
    assert_eq!(doc.rendered.as_ref().map(|r| r.page), Some(2));
    app.on_key(keycode(KeyCode::PageUp));
    assert!(app.pdf_status_segment().contains("1/2"));
    app.on_key(keycode(KeyCode::End));
    assert!(app.pdf_status_segment().contains("2/2"));
    app.on_key(keycode(KeyCode::Home));

    // + and - zoom; 0 returns to fit width.
    app.on_key(key('+'));
    assert!(
        app.pdf_status_segment().contains("110%"),
        "{}",
        app.pdf_status_segment()
    );
    app.on_key(key('-'));
    app.on_key(key('-'));
    assert!(app.pdf_status_segment().contains("90%"));
    app.on_key(key('0'));
    assert!(app.pdf_status_segment().contains("100%"));

    // g asks for a page; one out of range says so.
    app.on_key(key('g'));
    assert!(app.prompt.as_ref().map(|p| p.kind) == Some(PromptKind::PdfGoToPage));
    app.on_key(key('9'));
    app.on_key(keycode(KeyCode::Enter));
    assert!(
        app.status.contains('9') && app.status.contains('2'),
        "{}",
        app.status
    );
    app.on_key(key('g'));
    app.on_key(key('2'));
    app.on_key(keycode(KeyCode::Enter));
    assert!(app.pdf_status_segment().contains("2/2"));

    // Typing never edits it.
    app.on_key(key('x'));
    assert!(!app.editor.active_tab().unwrap().dirty);

    // / extracts the text into the read-only buffer and opens the find bar.
    app.on_key(key('/'));
    app.wait_pdf(Duration::from_secs(20));
    let tab = app.editor.active_tab().unwrap();
    let doc = tab.pdf.as_ref().unwrap();
    assert_eq!(doc.text, TextState::Loaded);
    assert_eq!(doc.view.mode, Mode::Text);
    assert!(!tab.is_image() && tab.image.is_none());
    let text = tab.text();
    assert!(text.contains("Hello from Vix page one"), "{text}");
    assert!(text.contains("Second page text"), "{text}");
    assert!(text.contains("Page 2"), "the page marker: {text}");
    assert!(app.search.is_some(), "the find bar opened");
    app.on_key(esc());
    assert!(app.search.is_none());

    // Esc returns to the page view.
    app.on_key(esc());
    let tab = app.editor.active_tab().unwrap();
    assert_eq!(tab.pdf.as_ref().unwrap().view.mode, Mode::Page);
    assert!(tab.is_image());
    // And t comes back to the text, already extracted.
    app.on_key(key('t'));
    let tab = app.editor.active_tab().unwrap();
    assert_eq!(tab.pdf.as_ref().unwrap().view.mode, Mode::Text);

    // Opening it again focuses the same tab.
    let count = app.editor.tabs.len();
    app.open_initial(&path);
    assert_eq!(app.editor.tabs.len(), count);
}

#[test]
fn a_password_protected_pdf_says_so_and_opens_nothing() {
    if Poppler::find_on_path().is_none() {
        eprintln!("Poppler is not installed: skipping");
        return;
    }
    let (mut app, path) = setup("t803-enc", "encrypted.pdf");
    app.open_initial(&path);
    app.wait_pdf(Duration::from_secs(20));
    assert!(app.editor.tabs.iter().all(|t| !t.is_pdf()));
    assert!(
        messages(&app).iter().any(|m| m.contains("password")),
        "{:?}",
        messages(&app)
    );
}

#[test]
fn a_pdf_over_the_size_limit_opens_nothing() {
    let (mut app, path) = setup("t803-big", "two-pages.pdf");
    // Any Poppler: the size check refuses before a tool runs.
    app.pdf.tools = vix::app::pdf::Tools::Found(Poppler::find(|n| Some(PathBuf::from(n))).unwrap());
    app.pdf.limits = vix_editor::pdf::Limits::default().with_max_file_bytes(10);
    app.open_initial(&path);
    app.wait_pdf(Duration::from_secs(5));
    assert!(app.editor.tabs.iter().all(|t| !t.is_pdf()));
    assert!(
        messages(&app).iter().any(|m| m.contains("MB")),
        "{:?}",
        messages(&app)
    );
}

/// The status line names the PDF by its workspace-relative path, so the
/// page segment (`Page 1/2 · 100%`) still fits beside it: with the whole
/// absolute path the segment was dropped from the status bar.
#[test]
fn the_status_names_the_pdf_relatively_and_keeps_the_page_segment() {
    if Poppler::find_on_path().is_none() {
        eprintln!("Poppler is not installed: skipping");
        return;
    }
    let (mut app, path) = setup("ux4-pdf-status", "two-pages.pdf");
    app.open_initial(&path);
    app.wait_pdf(Duration::from_secs(20));
    assert_eq!(
        app.status,
        t!("status.pdf_opened", path = "two-pages.pdf", pages = 2).to_string()
    );
    let screen = draw_frame(&mut app, 100, 30);
    let segment = t!("ui.pdf_segment", page = 1, pages = 2, zoom = 100).to_string();
    let last = screen.lines().last().unwrap_or_default();
    assert!(last.contains(&segment), "status bar: {last:?}");
}
