//! PDF preview (T803): the pure half of the read-only PDF tab — limits, the
//! errors, finding Poppler's tools, parsing their output, the argument lists,
//! the snapshot read through the authority, and the page/zoom/scroll state.
//! The half that runs the tools is [`run`] (feature `pdf`).
//!
//! Spec: `crates/vix-editor/spec/pdf/index.md`.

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

use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

#[cfg(feature = "pdf")]
pub mod run;

/// The largest PDF file the preview reads: 64 MiB.
pub const MAX_FILE_BYTES: u64 = 67_108_864;
/// The largest page bitmap rendered: 40 megapixels.
pub const MAX_PAGE_PIXELS: u64 = 40_000_000;
/// The widest page bitmap rendered, in pixels.
pub const MAX_RENDER_WIDTH: u32 = 8192;
/// How long one tool run may take before it is killed.
pub const TOOL_TIMEOUT: Duration = Duration::from_secs(20);
/// The most PNG output read from one page render: 128 MiB.
pub const MAX_IMAGE_BYTES: u64 = 134_217_728;
/// The most text read from `pdftotext`: 16 MiB.
pub const MAX_TEXT_BYTES: u64 = 16_777_216;
/// The zoom levels, in percent of the view's width; 100 is fit width.
pub const ZOOM_STEPS: [u16; 13] = [50, 67, 75, 90, 100, 110, 125, 150, 175, 200, 250, 300, 400];
/// The index of 100 % (fit width) in [`ZOOM_STEPS`].
const FIT_WIDTH: usize = 4;
/// The highest page number asked of `pdfinfo` for page sizes.
const MAX_PAGES: u32 = 100_000;

/// The bounds one preview works within ([`Limits::default`] is the spec's).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct Limits {
    /// The largest file read, in bytes.
    pub max_file_bytes: u64,
    /// The largest page bitmap rendered, in pixels.
    pub max_page_pixels: u64,
    /// The widest page bitmap rendered, in pixels.
    pub max_render_width: u32,
    /// How long one tool run may take.
    pub timeout: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_file_bytes: MAX_FILE_BYTES,
            max_page_pixels: MAX_PAGE_PIXELS,
            max_render_width: MAX_RENDER_WIDTH,
            timeout: TOOL_TIMEOUT,
        }
    }
}

impl Limits {
    /// These limits with a different file-size cap.
    #[must_use]
    pub fn with_max_file_bytes(mut self, bytes: u64) -> Self {
        self.max_file_bytes = bytes;
        self
    }

    /// These limits with a different page-bitmap cap.
    #[must_use]
    pub fn with_max_page_pixels(mut self, pixels: u64) -> Self {
        self.max_page_pixels = pixels;
        self
    }

    /// These limits with a different time limit per tool run.
    #[must_use]
    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }
}

/// Why a PDF could not be opened, rendered or read as text.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum PdfError {
    /// Poppler's tools are not installed (the install hint applies).
    NoRenderer,
    /// The file is larger than [`Limits::max_file_bytes`].
    FileTooLarge {
        /// The file's size, in bytes (at least this much when read capped).
        size: u64,
        /// The limit, in bytes.
        limit: u64,
    },
    /// The page's bitmap would be larger than [`Limits::max_page_pixels`].
    PageTooLarge {
        /// The bitmap's width, in pixels.
        width: u64,
        /// The bitmap's height, in pixels.
        height: u64,
    },
    /// A page number outside the document.
    NoSuchPage {
        /// The page asked for.
        page: u32,
        /// How many pages the document has.
        pages: u32,
    },
    /// The file is password-protected.
    Encrypted,
    /// The file is not a readable PDF; Poppler's reason.
    Damaged(String),
    /// A tool ran past [`Limits::timeout`] and was killed.
    TimedOut,
    /// A tool wrote more than its output cap and was killed.
    OutputTooLarge,
    /// Reading the file or starting a tool failed.
    Io(String),
    /// A tool's output could not be decoded.
    BadOutput(String),
}

impl fmt::Display for PdfError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoRenderer => f.write_str("pdfinfo, pdftoppm and pdftotext not found"),
            Self::FileTooLarge { size, limit } => {
                write!(f, "file of {size} bytes is over the {limit}-byte limit")
            }
            Self::PageTooLarge { width, height } => {
                write!(f, "page of {width} x {height} pixels is too large")
            }
            Self::NoSuchPage { page, pages } => write!(f, "no page {page} of {pages}"),
            Self::Encrypted => f.write_str("password-protected"),
            Self::Damaged(why) => write!(f, "damaged: {why}"),
            Self::TimedOut => f.write_str("timed out"),
            Self::OutputTooLarge => f.write_str("output too large"),
            Self::Io(why) => write!(f, "I/O error: {why}"),
            Self::BadOutput(why) => write!(f, "unreadable output: {why}"),
        }
    }
}

impl std::error::Error for PdfError {}

/// The three Poppler programs the preview runs.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Poppler {
    /// `pdfinfo`: page count, page sizes, encryption.
    pub pdfinfo: PathBuf,
    /// `pdftoppm`: one page to a PNG.
    pub pdftoppm: PathBuf,
    /// `pdftotext`: the text view.
    pub pdftotext: PathBuf,
}

impl Poppler {
    /// The three tools as `which` finds them; `None` unless all three are
    /// there.
    pub fn find(which: impl Fn(&str) -> Option<PathBuf>) -> Option<Self> {
        Some(Self {
            pdfinfo: which("pdfinfo")?,
            pdftoppm: which("pdftoppm")?,
            pdftotext: which("pdftotext")?,
        })
    }

    /// The tools on the local `PATH` (they run where Vix runs, even for a
    /// remote file).
    #[must_use]
    pub fn find_on_path() -> Option<Self> {
        use vix_authority::Authority as _;
        Self::find(|name| vix_authority::LocalAuthority.which(name))
    }
}

/// A page's size in thousandths of a PostScript point, rotation applied.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PageSize {
    /// The width, in milli-points.
    pub width: u64,
    /// The height, in milli-points.
    pub height: u64,
}

/// What `pdfinfo` says about a document.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct DocInfo {
    /// The page count (at least 1).
    pub pages: u32,
    /// Page sizes by page number; a page missing here was not reported.
    pub sizes: std::collections::BTreeMap<u32, PageSize>,
}

impl DocInfo {
    /// A document of `pages` pages, all of size `size`.
    #[must_use]
    pub fn uniform(pages: u32, size: PageSize) -> Self {
        Self {
            pages,
            sizes: (1..=pages).map(|p| (p, size)).collect(),
        }
    }

    /// Page `page`'s size, if reported.
    #[must_use]
    pub fn size_of(&self, page: u32) -> Option<PageSize> {
        self.sizes.get(&page).copied()
    }
}

/// Parse a decimal number of points (`612`, `595.276`) into milli-points.
fn parse_points(s: &str) -> Option<u64> {
    let (whole, frac) = s.split_once('.').unwrap_or((s, ""));
    let whole: u64 = whole.parse().ok()?;
    let mut milli = 0u64;
    let mut scale = 100u64;
    for c in frac.chars().take(3) {
        let d = u64::from(c.to_digit(10)?);
        milli = milli.checked_add(d.checked_mul(scale)?)?;
        scale = scale.checked_div(10)?;
    }
    whole.checked_mul(1000)?.checked_add(milli)
}

/// Parse `pdfinfo -f 1 -l N` output: the `Pages:` count and the
/// `Page N size:` / `Page N rot:` lines (or the single `Page size:` line).
///
/// # Errors
/// [`PdfError::Damaged`] when there is no positive page count.
pub fn parse_info(out: &str) -> Result<DocInfo, PdfError> {
    let mut info = DocInfo::default();
    let mut rotated = std::collections::BTreeSet::new();
    for line in out.lines() {
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let value = value.trim();
        let mut words = key.split_whitespace();
        match (words.next(), words.next(), words.next()) {
            (Some("Pages"), None, None) => {
                info.pages = value.parse().unwrap_or(0);
            }
            (Some("Page"), Some("size"), None) => {
                if let Some(size) = parse_size(value) {
                    info.sizes.insert(1, size);
                }
            }
            (Some("Page"), Some(n), Some("size")) => {
                if let (Ok(n), Some(size)) = (n.parse::<u32>(), parse_size(value)) {
                    info.sizes.insert(n, size);
                }
            }
            (Some("Page"), Some(n), Some("rot")) => {
                let quarter = matches!(value.parse::<u32>(), Ok(90 | 270));
                if let (Ok(n), true) = (n.parse::<u32>(), quarter) {
                    rotated.insert(n);
                }
            }
            (Some("Page"), Some("rot"), None) => {
                if matches!(value.parse::<u32>(), Ok(90 | 270)) {
                    rotated.insert(1);
                }
            }
            _ => {}
        }
    }
    if info.pages == 0 {
        return Err(PdfError::Damaged("no pages".into()));
    }
    for n in rotated {
        if let Some(size) = info.sizes.get_mut(&n) {
            *size = PageSize {
                width: size.height,
                height: size.width,
            };
        }
    }
    Ok(info)
}

/// `612 x 792 pts (letter)` as a [`PageSize`].
fn parse_size(value: &str) -> Option<PageSize> {
    let mut words = value.split_whitespace();
    let width = parse_points(words.next()?)?;
    if words.next()? != "x" {
        return None;
    }
    let height = parse_points(words.next()?)?;
    Some(PageSize { width, height })
}

/// What a tool's failure on standard error means: a password prompt is
/// [`PdfError::Encrypted`], anything else [`PdfError::Damaged`] with its
/// first line.
#[must_use]
pub fn classify_failure(stderr: &str) -> PdfError {
    if stderr.to_ascii_lowercase().contains("password") {
        return PdfError::Encrypted;
    }
    let first = stderr
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("unreadable");
    PdfError::Damaged(first.chars().take(200).collect())
}

/// The bitmap size of a page of `size` rendered `width` pixels wide.
///
/// # Errors
/// [`PdfError::PageTooLarge`] past [`Limits::max_render_width`] or
/// [`Limits::max_page_pixels`]; [`PdfError::Damaged`] for a page of zero
/// width.
pub fn render_size(size: PageSize, width: u32, limits: &Limits) -> Result<(u32, u32), PdfError> {
    let width = width.max(1);
    let too_large = |height: u64| PdfError::PageTooLarge {
        width: u64::from(width),
        height,
    };
    if size.width == 0 {
        return Err(PdfError::Damaged("page of zero width".into()));
    }
    let height = u64::from(width)
        .checked_mul(size.height)
        .and_then(|h| h.checked_div(size.width))
        .ok_or_else(|| too_large(u64::MAX))?
        .max(1);
    let pixels = u64::from(width).checked_mul(height);
    if width > limits.max_render_width || pixels.is_none_or(|p| p > limits.max_page_pixels) {
        return Err(too_large(height));
    }
    let height = u32::try_from(height).map_err(|_| too_large(height))?;
    Ok((width, height))
}

/// `pdfinfo`'s arguments: every page's size, the document on standard input.
#[must_use]
pub fn info_args() -> Vec<String> {
    vec![
        "-f".into(),
        "1".into(),
        "-l".into(),
        MAX_PAGES.to_string(),
        "-".into(),
    ]
}

/// `pdftoppm`'s arguments: page `page` as a PNG `width` pixels wide on
/// standard output, the document on standard input.
#[must_use]
pub fn render_args(page: u32, width: u32) -> Vec<String> {
    vec![
        "-png".into(),
        "-f".into(),
        page.to_string(),
        "-l".into(),
        page.to_string(),
        "-singlefile".into(),
        "-scale-to-x".into(),
        width.to_string(),
        "-scale-to-y".into(),
        "-1".into(),
        "-".into(),
    ]
}

/// `pdftotext`'s arguments: the layout-preserving text as UTF-8 on standard
/// output, the document on standard input.
#[must_use]
pub fn text_args() -> Vec<String> {
    ["-layout", "-enc", "UTF-8", "-", "-"]
        .into_iter()
        .map(String::from)
        .collect()
}

/// `pdftotext` output (pages separated by form feeds) as the text view: each
/// page preceded by `marker(page)` on its own line, trailing blanks trimmed.
#[must_use]
pub fn text_view(text: &str, marker: impl Fn(usize) -> String) -> String {
    let body = text.strip_suffix('\u{c}').unwrap_or(text);
    let mut out = String::new();
    for (i, page) in body.split('\u{c}').enumerate() {
        if i > 0 {
            out.push('\n');
        }
        out.push_str(&marker(i.saturating_add(1)));
        out.push('\n');
        out.push_str(page.trim_end());
        out.push('\n');
    }
    out
}

/// Read `path` through the workspace authority, refusing a file over
/// `limits.max_file_bytes` before (when its size is known) and while reading.
///
/// # Errors
/// [`PdfError::FileTooLarge`] or [`PdfError::Io`].
pub fn read_snapshot(path: &Path, limits: &Limits) -> Result<Arc<[u8]>, PdfError> {
    let auth = vix_authority::current();
    let limit = limits.max_file_bytes;
    if let Ok(stat) = auth.metadata(path)
        && stat.len > limit
    {
        return Err(PdfError::FileTooLarge {
            size: stat.len,
            limit,
        });
    }
    let bytes = auth
        .read_limited(path, limit.saturating_add(1))
        .map_err(|e| PdfError::Io(e.to_string()))?;
    let size = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
    if size > limit {
        return Err(PdfError::FileTooLarge { size, limit });
    }
    Ok(Arc::from(bytes))
}

/// Which face of a PDF tab is showing.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Mode {
    /// The rendered page.
    #[default]
    Page,
    /// The extracted text, in the tab's read-only buffer.
    Text,
}

/// A rectangle of a rendered page, in pixels.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Crop {
    /// Left edge.
    pub x: u32,
    /// Top edge.
    pub y: u32,
    /// Width.
    pub width: u32,
    /// Height.
    pub height: u32,
}

/// The page, zoom and scroll of one PDF tab.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PdfView {
    pages: u32,
    page: u32,
    zoom: usize,
    scroll_x: u32,
    scroll_y: u32,
    /// Which face is showing.
    pub mode: Mode,
}

impl PdfView {
    /// Page 1 of `pages` (at least 1), fit to width, at the top.
    #[must_use]
    pub fn new(pages: u32) -> Self {
        Self {
            pages: pages.max(1),
            page: 1,
            zoom: FIT_WIDTH,
            scroll_x: 0,
            scroll_y: 0,
            mode: Mode::Page,
        }
    }

    /// The current page, from 1.
    #[must_use]
    pub fn page(&self) -> u32 {
        self.page
    }

    /// The page count.
    #[must_use]
    pub fn pages(&self) -> u32 {
        self.pages
    }

    /// The zoom, in percent of the view's width.
    #[must_use]
    pub fn zoom_percent(&self) -> u16 {
        ZOOM_STEPS.get(self.zoom).copied().unwrap_or(100)
    }

    /// The scroll offset, in pixels of the rendered page.
    #[must_use]
    pub fn scroll(&self) -> (u32, u32) {
        (self.scroll_x, self.scroll_y)
    }

    /// Go to page `page`, at its top; `false` when already there.
    ///
    /// # Errors
    /// [`PdfError::NoSuchPage`] outside `1..=pages`.
    pub fn go_to(&mut self, page: u32) -> Result<bool, PdfError> {
        if page == 0 || page > self.pages {
            return Err(PdfError::NoSuchPage {
                page,
                pages: self.pages,
            });
        }
        let moved = page != self.page;
        self.page = page;
        if moved {
            self.scroll_x = 0;
            self.scroll_y = 0;
        }
        Ok(moved)
    }

    /// The next page; `false` on the last.
    pub fn next_page(&mut self) -> bool {
        self.page
            .checked_add(1)
            .is_some_and(|p| self.go_to(p).unwrap_or(false))
    }

    /// The previous page; `false` on the first.
    pub fn prev_page(&mut self) -> bool {
        self.page
            .checked_sub(1)
            .is_some_and(|p| self.go_to(p).unwrap_or(false))
    }

    /// The first page; `false` when already there.
    pub fn first_page(&mut self) -> bool {
        self.go_to(1).unwrap_or(false)
    }

    /// The last page; `false` when already there.
    pub fn last_page(&mut self) -> bool {
        self.go_to(self.pages).unwrap_or(false)
    }

    /// One zoom step in; `false` at the largest.
    pub fn zoom_in(&mut self) -> bool {
        self.set_zoom(self.zoom.saturating_add(1))
    }

    /// One zoom step out; `false` at the smallest.
    pub fn zoom_out(&mut self) -> bool {
        self.zoom.checked_sub(1).is_some_and(|z| self.set_zoom(z))
    }

    /// Back to fit width; `false` when already there.
    pub fn zoom_reset(&mut self) -> bool {
        self.set_zoom(FIT_WIDTH)
    }

    fn set_zoom(&mut self, zoom: usize) -> bool {
        if zoom == self.zoom || zoom >= ZOOM_STEPS.len() {
            return false;
        }
        // Keep the same part of the page in view: scale the offsets.
        let old = u64::from(self.zoom_percent());
        self.zoom = zoom;
        let new = u64::from(self.zoom_percent());
        let rescale = |v: u32| {
            u64::from(v)
                .checked_mul(new)
                .and_then(|v| v.checked_div(old))
                .and_then(|v| u32::try_from(v).ok())
                .unwrap_or(0)
        };
        self.scroll_x = rescale(self.scroll_x);
        self.scroll_y = rescale(self.scroll_y);
        true
    }

    /// The width to render the page at for a view `view_width` pixels wide.
    #[must_use]
    pub fn render_width(&self, view_width: u32, limits: &Limits) -> u32 {
        u64::from(view_width)
            .checked_mul(u64::from(self.zoom_percent()))
            .and_then(|w| w.checked_div(100))
            .and_then(|w| u32::try_from(w).ok())
            .unwrap_or(u32::MAX)
            .clamp(1, limits.max_render_width.max(1))
    }

    /// Scroll by `(dx, dy)` pixels within a page `image` pixels in size shown
    /// in a `view`; `false` when nothing moved.
    pub fn scroll_by(&mut self, dx: i64, dy: i64, image: (u32, u32), view: (u32, u32)) -> bool {
        let before = (self.scroll_x, self.scroll_y);
        let max_x = image.0.saturating_sub(view.0);
        let max_y = image.1.saturating_sub(view.1);
        self.scroll_x = shift(self.scroll_x, dx).min(max_x);
        self.scroll_y = shift(self.scroll_y, dy).min(max_y);
        before != (self.scroll_x, self.scroll_y)
    }

    /// The part of a page `image` pixels in size that fills a `view`, at the
    /// scroll offset (clamped so it never runs off the page).
    #[must_use]
    pub fn crop(&self, image: (u32, u32), view: (u32, u32)) -> Crop {
        let x = self.scroll_x.min(image.0.saturating_sub(view.0));
        let y = self.scroll_y.min(image.1.saturating_sub(view.1));
        Crop {
            x,
            y,
            width: view.0.min(image.0.saturating_sub(x)),
            height: view.1.min(image.1.saturating_sub(y)),
        }
    }
}

/// `v` moved by `d`, saturating at both ends of `u32`.
fn shift(v: u32, d: i64) -> u32 {
    let moved = i64::from(v).saturating_add(d).max(0);
    u32::try_from(moved).unwrap_or(u32::MAX)
}

/// Whether a PDF tab's text view is there yet.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum TextState {
    /// Not asked for.
    #[default]
    None,
    /// Being extracted; `search` opens the find bar when it arrives.
    Loading {
        /// Open the find bar once the text is in.
        search: bool,
    },
    /// In the tab's buffer.
    Loaded,
}

/// A rendered page bitmap, kept with its tab.
#[cfg(feature = "pdf")]
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct RenderedPage {
    /// The page number.
    pub page: u32,
    /// The width it was rendered at, in pixels.
    pub width: u32,
    /// The bitmap.
    pub image: image::DynamicImage,
}

#[cfg(feature = "pdf")]
impl RenderedPage {
    /// Page `page`, rendered `width` pixels wide as `image`.
    #[must_use]
    pub fn new(page: u32, width: u32, image: image::DynamicImage) -> Self {
        Self { page, width, image }
    }
}

/// What is in a PDF tab's image protocol: the page, render width, crop and
/// view it was built for. A draw rebuilds the protocol only when this changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shown {
    /// The page number.
    pub page: u32,
    /// The render width, in pixels.
    pub width: u32,
    /// The crop of the rendered page.
    pub crop: Crop,
    /// The view, in pixels.
    pub view: (u32, u32),
}

/// One PDF tab's document: the file snapshot, what `pdfinfo` said, the view
/// state, and the rendered page.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct PdfDoc {
    /// Page, zoom, scroll and face.
    pub view: PdfView,
    /// Page count and sizes.
    pub info: DocInfo,
    /// The file as read when opened; every page renders from it.
    pub bytes: Arc<[u8]>,
    /// The page area in pixels, as last drawn; `(0, 0)` before the first draw.
    pub view_px: (u32, u32),
    /// The `(page, width)` render on the worker, if any.
    pub rendering: Option<(u32, u32)>,
    /// A message shown in place of the page (a failed render).
    pub notice: Option<String>,
    /// The text view's state.
    pub text: TextState,
    /// What the tab's image protocol currently holds.
    pub shown: Option<Shown>,
    /// The `(page, width)` render that last failed; not retried until the
    /// page or zoom changes.
    pub failed: Option<(u32, u32)>,
    /// The last rendered page.
    #[cfg(feature = "pdf")]
    pub rendered: Option<RenderedPage>,
}

impl PdfDoc {
    /// A document opened from `bytes` that `pdfinfo` described as `info`.
    #[must_use]
    pub fn new(bytes: Arc<[u8]>, info: DocInfo) -> Self {
        Self {
            view: PdfView::new(info.pages),
            info,
            bytes,
            view_px: (0, 0),
            rendering: None,
            notice: None,
            text: TextState::None,
            shown: None,
            failed: None,
            #[cfg(feature = "pdf")]
            rendered: None,
        }
    }

    /// The `(page, width)` render the view needs and nobody has started:
    /// `None` before the first draw, in the text view, while a render runs,
    /// once it is done, or after it failed.
    #[must_use]
    pub fn wanted_render(&self, limits: &Limits) -> Option<(u32, u32)> {
        if self.view_px.0 == 0 || self.view.mode != Mode::Page || self.rendering.is_some() {
            return None;
        }
        let key = (
            self.view.page(),
            self.view.render_width(self.view_px.0, limits),
        );
        if self.failed == Some(key) {
            return None;
        }
        #[cfg(feature = "pdf")]
        if self.rendered.as_ref().map(|r| (r.page, r.width)) == Some(key) {
            return None;
        }
        Some(key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const INFO: &str = "Producer:        test\nPages:           2\nEncrypted:       no\n\
        Page    1 size:  612 x 792 pts (letter)\nPage    1 rot:   0\n\
        Page    2 size:  595.276 x 841.89 pts (A4)\nPage    2 rot:   90\n\
        File size:       0 bytes\n";

    #[test]
    fn info_gives_the_page_count_and_rotated_sizes() {
        let info = parse_info(INFO).unwrap();
        assert_eq!(info.pages, 2);
        assert_eq!(
            info.size_of(1),
            Some(PageSize {
                width: 612_000,
                height: 792_000
            })
        );
        // Rotated a quarter turn: width and height swap.
        assert_eq!(
            info.size_of(2),
            Some(PageSize {
                width: 841_890,
                height: 595_276
            })
        );
        assert_eq!(info.size_of(3), None);
    }

    #[test]
    fn the_single_page_size_line_counts_as_page_one() {
        let info = parse_info("Pages: 1\nPage size: 100.5 x 200 pts\nPage rot: 270\n").unwrap();
        assert_eq!(
            info.size_of(1),
            Some(PageSize {
                width: 200_000,
                height: 100_500
            })
        );
    }

    #[test]
    fn no_page_count_is_a_damaged_file() {
        assert!(matches!(
            parse_info("Title: x\n"),
            Err(PdfError::Damaged(_))
        ));
        assert!(matches!(
            parse_info("Pages: 0\n"),
            Err(PdfError::Damaged(_))
        ));
        assert_eq!(parse_points("1.2345"), Some(1234));
        assert_eq!(parse_points("x"), None);
        assert_eq!(parse_size("1 by 2"), None);
    }

    #[test]
    fn failures_are_classified() {
        assert_eq!(
            classify_failure("Command Line Error: Incorrect password\n"),
            PdfError::Encrypted
        );
        assert_eq!(
            classify_failure("\nSyntax Error: Couldn't find trailer dictionary\nmore\n"),
            PdfError::Damaged("Syntax Error: Couldn't find trailer dictionary".into())
        );
        assert_eq!(classify_failure(""), PdfError::Damaged("unreadable".into()));
    }

    #[test]
    fn render_size_keeps_the_aspect_and_bounds_the_bitmap() {
        let letter = PageSize {
            width: 612_000,
            height: 792_000,
        };
        let limits = Limits::default();
        assert_eq!(render_size(letter, 300, &limits), Ok((300, 388)));
        assert_eq!(render_size(letter, 0, &limits), Ok((1, 1)));
        let tall = PageSize {
            width: 1_000,
            height: 1_000_000_000,
        };
        assert!(matches!(
            render_size(tall, 800, &limits),
            Err(PdfError::PageTooLarge { width: 800, .. })
        ));
        assert!(matches!(
            render_size(letter, MAX_RENDER_WIDTH + 1, &limits),
            Err(PdfError::PageTooLarge { .. })
        ));
        let tight = Limits::default().with_max_page_pixels(1000);
        assert!(render_size(letter, 100, &tight).is_err());
        let flat = PageSize {
            width: 0,
            height: 1,
        };
        assert!(matches!(
            render_size(flat, 10, &limits),
            Err(PdfError::Damaged(_))
        ));
    }

    #[test]
    fn argument_lists_read_standard_input() {
        assert_eq!(info_args().last().map(String::as_str), Some("-"));
        let r = render_args(3, 640);
        assert!(r.windows(2).any(|w| w == ["-f", "3"]));
        assert!(r.windows(2).any(|w| w == ["-scale-to-x", "640"]));
        assert_eq!(text_args(), ["-layout", "-enc", "UTF-8", "-", "-"]);
    }

    #[test]
    fn text_view_marks_every_page() {
        let view = text_view("one  \n\u{c}two\n\u{c}", |p| format!("-- {p} --"));
        assert_eq!(view, "-- 1 --\none\n\n-- 2 --\ntwo\n");
    }

    #[test]
    fn pages_move_within_the_document() {
        let mut v = PdfView::new(3);
        assert_eq!((v.page(), v.pages(), v.zoom_percent()), (1, 3, 100));
        assert!(!v.prev_page());
        assert!(v.next_page() && v.next_page());
        assert!(!v.next_page());
        assert_eq!(v.page(), 3);
        assert!(v.first_page() && !v.first_page());
        assert!(v.last_page() && !v.last_page());
        assert_eq!(v.go_to(9), Err(PdfError::NoSuchPage { page: 9, pages: 3 }));
        assert!(v.go_to(0).is_err());
        assert_eq!(v.go_to(2), Ok(true));
        assert_eq!(PdfView::new(0).pages(), 1);
    }

    #[test]
    fn zoom_steps_scale_the_render_width_and_the_scroll() {
        let limits = Limits::default();
        let mut v = PdfView::new(1);
        assert_eq!(v.render_width(800, &limits), 800);
        assert!(v.scroll_by(0, 100, (800, 2000), (800, 600)));
        assert!(v.zoom_in());
        assert_eq!(v.zoom_percent(), 110);
        assert_eq!(v.render_width(800, &limits), 880);
        assert_eq!(v.scroll(), (0, 110));
        while v.zoom_in() {}
        assert_eq!(v.zoom_percent(), 400);
        assert!(v.zoom_reset() && !v.zoom_reset());
        while v.zoom_out() {}
        assert_eq!(v.zoom_percent(), 50);
        assert_eq!(v.render_width(100_000, &limits), MAX_RENDER_WIDTH);
    }

    #[test]
    fn scroll_and_crop_stay_on_the_page() {
        let mut v = PdfView::new(1);
        assert!(!v.scroll_by(-10, -10, (800, 1000), (800, 600)));
        assert!(v.scroll_by(50, 9999, (800, 1000), (800, 600)));
        assert_eq!(v.scroll(), (0, 400));
        assert_eq!(
            v.crop((800, 1000), (800, 600)),
            Crop {
                x: 0,
                y: 400,
                width: 800,
                height: 600
            }
        );
        // A page smaller than the view is shown whole.
        assert_eq!(
            v.crop((400, 300), (800, 600)),
            Crop {
                x: 0,
                y: 0,
                width: 400,
                height: 300
            }
        );
        assert_eq!(shift(0, i64::MIN), 0);
        assert_eq!(shift(u32::MAX, 5), u32::MAX);
    }

    #[test]
    fn a_doc_wants_a_render_once_drawn() {
        let limits = Limits::default();
        let mut doc = PdfDoc::new(
            Arc::from(Vec::new()),
            DocInfo::uniform(
                2,
                PageSize {
                    width: 1,
                    height: 1,
                },
            ),
        );
        assert_eq!(doc.wanted_render(&limits), None, "not drawn yet");
        doc.view_px = (640, 480);
        assert_eq!(doc.wanted_render(&limits), Some((1, 640)));
        doc.rendering = Some((1, 640));
        assert_eq!(doc.wanted_render(&limits), None, "already running");
        doc.rendering = None;
        doc.failed = Some((1, 640));
        assert_eq!(
            doc.wanted_render(&limits),
            None,
            "a failed render is not retried"
        );
        doc.view_px = (320, 480);
        assert_eq!(
            doc.wanted_render(&limits),
            Some((1, 320)),
            "until the size changes"
        );
        doc.view.mode = Mode::Text;
        assert_eq!(
            doc.wanted_render(&limits),
            None,
            "the text view needs no page"
        );
    }

    #[test]
    fn poppler_needs_all_three_tools() {
        let all = Poppler::find(|n| Some(PathBuf::from(format!("/bin/{n}"))));
        assert_eq!(
            all.map(|p| p.pdftoppm),
            Some(PathBuf::from("/bin/pdftoppm"))
        );
        assert!(Poppler::find(|n| (n != "pdftotext").then(|| PathBuf::from(n))).is_none());
    }

    #[test]
    fn limits_and_errors_describe_themselves() {
        let l = Limits::default()
            .with_max_file_bytes(5)
            .with_timeout(Duration::from_secs(1));
        assert_eq!((l.max_file_bytes, l.timeout), (5, Duration::from_secs(1)));
        for e in [
            PdfError::NoRenderer,
            PdfError::FileTooLarge { size: 2, limit: 1 },
            PdfError::PageTooLarge {
                width: 1,
                height: 2,
            },
            PdfError::NoSuchPage { page: 3, pages: 2 },
            PdfError::Encrypted,
            PdfError::Damaged("x".into()),
            PdfError::TimedOut,
            PdfError::OutputTooLarge,
            PdfError::Io("x".into()),
            PdfError::BadOutput("x".into()),
        ] {
            assert_ne!(e.to_string(), "");
        }
    }
}
