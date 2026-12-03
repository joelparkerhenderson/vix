//! PDF preview (T803): opening a `.pdf` in a read-only PDF tab, the worker
//! that runs Poppler off the draw, the page-view keys, the go-to-page prompt
//! and the status-bar segment. The pure half (limits, parsing, page/zoom/scroll
//! state) is `vix_editor::pdf`; drawing is `ui/editor_region.rs`. Spec:
//! `crates/vix-editor/spec/pdf/index.md`.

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

#[cfg(feature = "image")]
pub(crate) use on::State;
/// Whether Poppler was found; tests set it to act out either machine.
#[cfg(all(test, feature = "image"))]
pub(crate) use on::Tools;

#[cfg(not(feature = "image"))]
pub(crate) use off::State;

#[cfg(feature = "image")]
mod on {
    use std::path::{Path, PathBuf};
    use std::sync::Arc;
    use std::sync::mpsc::{Receiver, Sender, channel};

    use vix_editor::pdf::{
        self, DocInfo, Limits, Mode, PdfDoc, PdfError, Poppler, RenderedPage, TextState,
    };
    use vix_input::{KeyCode, KeyEvent, KeyModifiers};

    use super::super::{App, Focus, Prompt, PromptKind};

    /// A finished job from a PDF worker thread.
    pub(crate) enum Done {
        /// The file was read and `pdfinfo` described it.
        Opened {
            path: PathBuf,
            result: Result<(Arc<[u8]>, DocInfo), PdfError>,
        },
        /// A page was rendered.
        Rendered {
            path: PathBuf,
            page: u32,
            width: u32,
            result: Result<image::DynamicImage, PdfError>,
        },
        /// The text was extracted.
        Text {
            path: PathBuf,
            result: Result<String, PdfError>,
        },
    }

    /// Whether Poppler was looked for, and what was found.
    #[derive(Clone)]
    pub(crate) enum Tools {
        /// Not looked for yet: the first PDF opened looks on `PATH`.
        Unknown,
        /// Not installed: opening a PDF shows the install hint.
        Missing,
        /// The three programs.
        Found(Poppler),
    }

    impl Tools {
        /// The programs, if found.
        fn found(&self) -> Option<Poppler> {
            match self {
                Self::Found(p) => Some(p.clone()),
                Self::Unknown | Self::Missing => None,
            }
        }
    }

    /// The App's PDF state: the tools, the limits and the worker channel.
    pub(crate) struct State {
        /// Poppler, looked for the first time a PDF is opened. A test sets
        /// [`Tools::Missing`] to act out a machine without it.
        pub(crate) tools: Tools,
        /// The bounds every preview works within.
        pub(crate) limits: Limits,
        tx: Sender<Done>,
        rx: Receiver<Done>,
        /// Paths being opened, so a second open waits for the first.
        opening: Vec<PathBuf>,
    }

    impl Default for State {
        fn default() -> Self {
            let (tx, rx) = channel();
            Self {
                tools: Tools::Unknown,
                limits: Limits::default(),
                tx,
                rx,
                opening: Vec::new(),
            }
        }
    }

    /// A page-view key, decided before anything borrows the App.
    enum Step {
        /// The view changed (page, zoom or scroll).
        Moved,
        /// Nothing changed (first/last page, smallest/largest zoom).
        Stayed,
        GoToPrompt,
        TextView {
            search: bool,
        },
    }

    /// One whole mebibyte, for the size message.
    const MIB: u64 = 1_048_576;

    impl App {
        /// Open `path` in a PDF tab: read and describe it on a worker, then
        /// open the tab when that succeeds (`poll_pdf`). A machine without
        /// Poppler gets the install hint and nothing opens.
        pub(in crate::app) fn open_pdf(&mut self, path: &Path) {
            let canon = crate::authority::current()
                .canonicalize(path)
                .unwrap_or_else(|_| path.to_path_buf());
            if let Some(i) = self
                .editor
                .tabs
                .iter()
                .position(|t| t.is_pdf() && t.path.as_deref() == Some(canon.as_path()))
            {
                self.editor.active = i;
                self.focus = Focus::Editor;
                return;
            }
            // The terminal is asked about graphics on first use, as for images.
            if self.picker.is_none()
                && let Some(probe) = self.image_probe.take()
            {
                self.picker = probe();
            }
            if self.picker.is_none() {
                self.messages.warn(t!("msg.image_needs_terminal"));
                return;
            }
            if matches!(self.pdf.tools, Tools::Unknown) {
                self.pdf.tools = Poppler::find_on_path().map_or(Tools::Missing, Tools::Found);
            }
            let Some(tools) = self.pdf.tools.found() else {
                let hint = t!("msg.pdf_no_renderer").to_string();
                self.status.clone_from(&hint);
                self.messages.warn(hint);
                return;
            };
            if self.pdf.opening.contains(&canon) {
                return;
            }
            self.pdf.opening.push(canon.clone());
            self.status = t!("status.pdf_opening", path = self.root_relative(path)).to_string();
            let tx = self.pdf.tx.clone();
            let limits = self.pdf.limits;
            std::thread::spawn(move || {
                let result = pdf::read_snapshot(&canon, &limits).and_then(|bytes| {
                    pdf::run::info(&tools, &bytes, &limits).map(|info| (bytes, info))
                });
                let _ = tx.send(Done::Opened {
                    path: canon,
                    result,
                });
            });
        }

        /// Collect finished PDF work and start the renders the views need.
        /// Called on every event-loop tick.
        pub fn poll_pdf(&mut self) {
            while let Ok(done) = self.pdf.rx.try_recv() {
                self.pdf_done(done);
                self.request_frame();
            }
            self.pdf_start_renders();
        }

        /// Wait (up to `timeout`) for the PDF workers to go quiet, polling as
        /// the event loop would: for tests.
        #[cfg(test)]
        pub(crate) fn wait_pdf(&mut self, timeout: std::time::Duration) {
            let deadline = std::time::Instant::now() + timeout;
            loop {
                self.poll_pdf();
                let busy = !self.pdf.opening.is_empty()
                    || self
                        .editor
                        .tabs
                        .iter()
                        .filter_map(|t| t.pdf.as_ref())
                        .any(|d| {
                            d.rendering.is_some() || matches!(d.text, TextState::Loading { .. })
                        });
                if !busy || std::time::Instant::now() >= deadline {
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
        }

        /// The index of the PDF tab for `path`.
        fn pdf_tab(&self, path: &Path) -> Option<usize> {
            self.editor
                .tabs
                .iter()
                .position(|t| t.is_pdf() && t.path.as_deref() == Some(path))
        }

        fn pdf_done(&mut self, done: Done) {
            match done {
                Done::Opened { path, result } => {
                    self.pdf.opening.retain(|p| p != &path);
                    match result {
                        Ok((bytes, info)) => {
                            let pages = info.pages;
                            self.editor.open_pdf(&path, PdfDoc::new(bytes, info));
                            self.focus = Focus::Editor;
                            // Workspace-relative, as "Opened …" is: a long absolute
                            // path pushed the page segment off the status bar.
                            self.status = t!(
                                "status.pdf_opened",
                                path = self.root_relative(&path),
                                pages = pages
                            )
                            .to_string();
                        }
                        Err(e) => self.messages.error(pdf_error_text(&path, &e)),
                    }
                }
                Done::Rendered {
                    path,
                    page,
                    width,
                    result,
                } => {
                    let Some(doc) = self
                        .pdf_tab(&path)
                        .and_then(|i| self.editor.tabs.get_mut(i))
                        .and_then(|t| t.pdf.as_mut())
                    else {
                        return;
                    };
                    if doc.rendering == Some((page, width)) {
                        doc.rendering = None;
                    }
                    match result {
                        Ok(image) => {
                            doc.rendered = Some(RenderedPage::new(page, width, image));
                            doc.notice = None;
                        }
                        Err(e) => {
                            doc.failed = Some((page, width));
                            doc.notice = Some(page_notice(page, &e));
                        }
                    }
                }
                Done::Text { path, result } => self.pdf_text_done(&path, result),
            }
        }

        fn pdf_text_done(&mut self, path: &Path, result: Result<String, PdfError>) {
            let Some(i) = self.pdf_tab(path) else {
                return;
            };
            let search = matches!(
                self.editor
                    .tabs
                    .get(i)
                    .and_then(|t| t.pdf.as_ref())
                    .map(|d| d.text),
                Some(TextState::Loading { search: true })
            );
            match result {
                Ok(text) => {
                    let body =
                        pdf::text_view(&text, |p| t!("ui.pdf_page_marker", page = p).to_string());
                    self.editor.set_pdf_text(i, &body);
                    if i == self.editor.active {
                        self.pdf_show_text(search);
                    }
                }
                Err(e) => {
                    if let Some(doc) = self.editor.tabs.get_mut(i).and_then(|t| t.pdf.as_mut()) {
                        doc.text = TextState::None;
                    }
                    self.messages.error(pdf_error_text(path, &e));
                }
            }
        }

        /// Start, on a worker, each render a PDF view needs.
        fn pdf_start_renders(&mut self) {
            let Some(tools) = self.pdf.tools.found() else {
                return;
            };
            let limits = self.pdf.limits;
            for tab in &mut self.editor.tabs {
                let Some(path) = tab.path.clone() else {
                    continue;
                };
                let Some(doc) = tab.pdf.as_mut() else {
                    continue;
                };
                let Some((page, width)) = doc.wanted_render(&limits) else {
                    continue;
                };
                doc.rendering = Some((page, width));
                let (tx, tools, bytes, info) = (
                    self.pdf.tx.clone(),
                    tools.clone(),
                    Arc::clone(&doc.bytes),
                    doc.info.clone(),
                );
                std::thread::spawn(move || {
                    let result = pdf::run::render_page(&tools, &bytes, &info, page, width, &limits);
                    let _ = tx.send(Done::Rendered {
                        path,
                        page,
                        width,
                        result,
                    });
                });
            }
        }

        /// A page-view key on the active PDF tab; `false` lets it fall
        /// through (no PDF tab, the text view, a chord, an unbound key).
        pub(in crate::app) fn pdf_key(&mut self, key: KeyEvent) -> bool {
            if self.focus != Focus::Editor
                || key
                    .modifiers
                    .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT | KeyModifiers::SUPER)
            {
                return false;
            }
            let Some(doc) = self.editor.active_tab_mut().and_then(|t| t.pdf.as_mut()) else {
                return false;
            };
            if doc.view.mode == Mode::Text {
                if key.code != KeyCode::Esc {
                    return false;
                }
                doc.view.mode = Mode::Page;
                doc.shown = None;
                return true;
            }
            let image = doc
                .rendered
                .as_ref()
                .map_or((0, 0), |r| (r.image.width(), r.image.height()));
            let view = doc.view_px;
            let step_y = i64::from(view.1.checked_div(8).unwrap_or(0).max(1));
            let step_x = i64::from(view.0.checked_div(8).unwrap_or(0).max(1));
            let v = &mut doc.view;
            let moved = |b: bool| if b { Step::Moved } else { Step::Stayed };
            let step = match key.code {
                KeyCode::PageDown | KeyCode::Char('n') => moved(v.next_page()),
                KeyCode::PageUp | KeyCode::Char('p') => moved(v.prev_page()),
                KeyCode::Home => moved(v.first_page()),
                KeyCode::End => moved(v.last_page()),
                KeyCode::Char('+' | '=') => moved(v.zoom_in()),
                KeyCode::Char('-') => moved(v.zoom_out()),
                KeyCode::Char('0') => moved(v.zoom_reset()),
                KeyCode::Down => moved(v.scroll_by(0, step_y, image, view)),
                KeyCode::Up => moved(v.scroll_by(0, step_y.saturating_neg(), image, view)),
                KeyCode::Right => moved(v.scroll_by(step_x, 0, image, view)),
                KeyCode::Left => moved(v.scroll_by(step_x.saturating_neg(), 0, image, view)),
                KeyCode::Char('g') => Step::GoToPrompt,
                KeyCode::Char('t') => Step::TextView { search: false },
                KeyCode::Char('/') => Step::TextView { search: true },
                _ => return false,
            };
            match step {
                Step::Moved => doc.notice = None,
                Step::Stayed => {}
                Step::GoToPrompt => {
                    let pages = doc.view.pages();
                    self.prompt = Some(Prompt::new(
                        PromptKind::PdfGoToPage,
                        t!("prompt.pdf_go_to_page", pages = pages).to_string(),
                    ));
                }
                Step::TextView { search } => self.pdf_text_view(search),
            }
            true
        }

        /// Accept the go-to-page prompt's `input`.
        pub(in crate::app) fn pdf_go_to_page(&mut self, input: &str) {
            let Some(doc) = self.editor.active_tab_mut().and_then(|t| t.pdf.as_mut()) else {
                return;
            };
            let pages = doc.view.pages();
            match input.trim().parse::<u32>().map(|n| doc.view.go_to(n)) {
                Ok(Ok(_)) => doc.notice = None,
                _ => {
                    self.status = t!(
                        "status.pdf_no_such_page",
                        page = input.trim(),
                        pages = pages
                    )
                    .to_string();
                }
            }
        }

        /// Show the active PDF tab's text view, extracting the text first
        /// (on a worker) the first time; `search` then opens the find bar.
        fn pdf_text_view(&mut self, search: bool) {
            let Some(tools) = self.pdf.tools.found() else {
                return;
            };
            let limits = self.pdf.limits;
            let Some(tab) = self.editor.active_tab_mut() else {
                return;
            };
            let path = tab.path.clone();
            let Some(doc) = tab.pdf.as_mut() else {
                return;
            };
            match doc.text {
                TextState::Loaded => self.pdf_show_text(search),
                TextState::Loading { .. } => doc.text = TextState::Loading { search },
                TextState::None => {
                    let Some(path) = path else {
                        return;
                    };
                    doc.text = TextState::Loading { search };
                    let (tx, bytes) = (self.pdf.tx.clone(), Arc::clone(&doc.bytes));
                    std::thread::spawn(move || {
                        let result = pdf::run::extract_text(&tools, &bytes, &limits);
                        let _ = tx.send(Done::Text { path, result });
                    });
                    self.status = t!("status.pdf_extracting").to_string();
                }
            }
        }

        /// Switch the active PDF tab to its (loaded) text view.
        fn pdf_show_text(&mut self, search: bool) {
            let Some(tab) = self.editor.active_tab_mut() else {
                return;
            };
            let Some(doc) = tab.pdf.as_mut() else {
                return;
            };
            doc.view.mode = Mode::Text;
            doc.shown = None;
            tab.image = None;
            self.focus = Focus::Editor;
            self.status = t!("status.pdf_text_view").to_string();
            if search {
                self.run_action("edit.find");
            }
        }

        /// The status-bar segment for an active PDF tab: page, count, zoom.
        pub fn pdf_status_segment(&self) -> String {
            self.editor
                .active_tab()
                .and_then(|t| t.pdf.as_ref())
                .map_or_default(|d| {
                    format!(
                        "{}  ",
                        t!(
                            "ui.pdf_segment",
                            page = d.view.page(),
                            pages = d.view.pages(),
                            zoom = d.view.zoom_percent()
                        )
                    )
                })
        }
    }

    /// The message for a PDF that could not be opened (or read as text).
    fn pdf_error_text(path: &Path, e: &PdfError) -> String {
        let path = path.display();
        match e {
            PdfError::NoRenderer => t!("msg.pdf_no_renderer").to_string(),
            PdfError::Encrypted => t!("msg.pdf_encrypted", path = path).to_string(),
            PdfError::Damaged(why) => t!("msg.pdf_damaged", path = path, error = why).to_string(),
            PdfError::FileTooLarge { limit, .. } => t!(
                "msg.pdf_too_large",
                path = path,
                limit = limit.checked_div(MIB).unwrap_or(0)
            )
            .to_string(),
            other => t!("msg.pdf_failed", path = path, error = other).to_string(),
        }
    }

    /// The notice shown in place of page `page` that did not render.
    fn page_notice(page: u32, e: &PdfError) -> String {
        match e {
            PdfError::PageTooLarge { width, height } => t!(
                "ui.pdf_page_too_large",
                page = page,
                width = width,
                height = height
            )
            .to_string(),
            PdfError::TimedOut => t!("ui.pdf_timed_out", page = page).to_string(),
            other => t!("ui.pdf_render_failed", page = page, error = other).to_string(),
        }
    }
}

#[cfg(not(feature = "image"))]
mod off {
    use std::path::Path;

    use vix_input::KeyEvent;

    use super::super::App;

    /// No PDF state without the `image` capability.
    #[derive(Default)]
    pub(crate) struct State(());

    impl App {
        /// Without the `image` capability a PDF cannot be shown; say so
        /// rather than loading it as text.
        pub(in crate::app) fn open_pdf(&mut self, _path: &Path) {
            let State(()) = &self.pdf;
            self.messages
                .warn(t!("msg.capability_missing", name = "image").to_string());
        }

        /// Nothing to collect.
        pub fn poll_pdf(&mut self) {
            let State(()) = &self.pdf;
        }

        /// No PDF tab takes keys.
        pub(in crate::app) fn pdf_key(&mut self, _key: KeyEvent) -> bool {
            let State(()) = &self.pdf;
            false
        }

        /// No PDF tab to go to a page in.
        pub(in crate::app) fn pdf_go_to_page(&mut self, _input: &str) {
            let State(()) = &self.pdf;
        }

        /// No PDF tab, no segment.
        pub fn pdf_status_segment(&self) -> String {
            let State(()) = &self.pdf;
            String::new()
        }
    }
}
