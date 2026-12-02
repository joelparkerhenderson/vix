//! The tool-running half of the PDF preview (T803): one bounded run of
//! `pdfinfo`, `pdftoppm` or `pdftotext` with the document on standard input.
//! Behind the `pdf` feature, so a build without it never starts a process.
//!
//! The tools always run on this machine, even for a remote file: only the
//! bytes, read through the authority, travel. Spec:
//! `crates/vix-editor/spec/pdf/index.md`.

use std::io::{Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::{
    DocInfo, Limits, MAX_IMAGE_BYTES, MAX_TEXT_BYTES, PdfError, Poppler, classify_failure,
    info_args, parse_info, render_args, render_size, text_args,
};

/// The most of a tool's standard error kept for its failure message.
const MAX_STDERR_BYTES: u64 = 65_536;
/// The most of `pdfinfo`'s output read.
const MAX_INFO_BYTES: u64 = 16_777_216;

/// A finished run: whether it succeeded, and what it wrote.
struct Ran {
    ok: bool,
    stdout: Vec<u8>,
    stderr: Vec<u8>,
}

/// Run `program args` with `input` on standard input, reading at most
/// `max_out` bytes of output, killed after `limits.timeout`.
fn run_tool(
    program: &Path,
    args: &[String],
    input: &Arc<[u8]>,
    limits: &Limits,
    max_out: u64,
) -> Result<Ran, PdfError> {
    let deadline = Instant::now()
        .checked_add(limits.timeout)
        .ok_or(PdfError::TimedOut)?;
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| PdfError::Io(e.to_string()))?;
    // Feed stdin and drain both pipes on threads so a full pipe can never
    // deadlock against the timeout poll below.
    let mut stdin = child.stdin.take();
    let data = Arc::clone(input);
    let writer = std::thread::spawn(move || {
        if let Some(s) = stdin.as_mut() {
            let _ = s.write_all(&data);
        }
        drop(stdin);
    });
    let out_pipe = child.stdout.take();
    // One byte past the cap tells "too much" from "exactly the cap".
    let mut out = Some(std::thread::spawn(move || {
        drain(out_pipe, max_out.saturating_add(1))
    }));
    let mut stdout = None;
    let err_pipe = child.stderr.take();
    let err = std::thread::spawn(move || drain(err_pipe, MAX_STDERR_BYTES));
    let too_much = |buf: &Vec<u8>| u64::try_from(buf.len()).unwrap_or(u64::MAX) > max_out;
    let status = loop {
        // The reader stops early only at end of output or at the cap; at the
        // cap the tool is still writing, so stop it rather than wait it out.
        if out
            .as_ref()
            .is_some_and(std::thread::JoinHandle::is_finished)
        {
            let buf = out.take().map_or_default(|h| h.join().unwrap_or_default());
            if too_much(&buf) {
                let _ = child.kill();
                let _ = child.wait();
                return Err(PdfError::OutputTooLarge);
            }
            stdout = Some(buf);
        }
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(PdfError::TimedOut);
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(5)),
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(PdfError::Io(e.to_string()));
            }
        }
    };
    let _ = writer.join();
    let stdout = match (stdout, out) {
        (Some(buf), _) => buf,
        (None, Some(handle)) => handle.join().unwrap_or_default(),
        (None, None) => Vec::new(),
    };
    let stderr = err.join().unwrap_or_default();
    if too_much(&stdout) {
        return Err(PdfError::OutputTooLarge);
    }
    Ok(Ran {
        ok: status.success(),
        stdout,
        stderr,
    })
}

/// Read up to `cap` bytes from `pipe`.
fn drain(pipe: Option<impl Read>, cap: u64) -> Vec<u8> {
    let mut buf = Vec::new();
    if let Some(p) = pipe {
        let _ = p.take(cap).read_to_end(&mut buf);
    }
    buf
}

/// A failed run as a [`PdfError`]: Poppler's own reason.
fn failure(ran: &Ran) -> PdfError {
    classify_failure(&String::from_utf8_lossy(&ran.stderr))
}

/// The page count and page sizes of the document `pdf`.
///
/// # Errors
/// [`PdfError::Encrypted`] or [`PdfError::Damaged`] from Poppler, or a
/// [`PdfError::TimedOut`] / [`PdfError::Io`] run.
pub fn info(tools: &Poppler, pdf: &Arc<[u8]>, limits: &Limits) -> Result<DocInfo, PdfError> {
    let ran = run_tool(&tools.pdfinfo, &info_args(), pdf, limits, MAX_INFO_BYTES)?;
    if !ran.ok {
        return Err(failure(&ran));
    }
    parse_info(&String::from_utf8_lossy(&ran.stdout))
}

/// Page `page` of `pdf`, rendered `width` pixels wide. The page's size from
/// `info` is checked against the limits before anything runs.
///
/// # Errors
/// [`PdfError::NoSuchPage`], [`PdfError::PageTooLarge`], a failed or
/// bounded run, or [`PdfError::BadOutput`] when the PNG does not decode.
pub fn render_page(
    tools: &Poppler,
    pdf: &Arc<[u8]>,
    info: &DocInfo,
    page: u32,
    width: u32,
    limits: &Limits,
) -> Result<image::DynamicImage, PdfError> {
    if page == 0 || page > info.pages {
        return Err(PdfError::NoSuchPage {
            page,
            pages: info.pages,
        });
    }
    let (w, h) = match info.size_of(page) {
        Some(size) => render_size(size, width, limits)?,
        // An unreported size: bound the width; the decoder bounds the rest.
        None => (width.clamp(1, limits.max_render_width.max(1)), 0),
    };
    let ran = run_tool(
        &tools.pdftoppm,
        &render_args(page, w),
        pdf,
        limits,
        MAX_IMAGE_BYTES,
    )?;
    if !ran.ok {
        return Err(failure(&ran));
    }
    decode_png(&ran.stdout, w, h, limits)
}

/// Decode `png` within the page limits (`height` 0 when unknown).
fn decode_png(
    png: &[u8],
    width: u32,
    height: u32,
    limits: &Limits,
) -> Result<image::DynamicImage, PdfError> {
    let mut reader =
        image::ImageReader::with_format(std::io::Cursor::new(png), image::ImageFormat::Png);
    let mut bounds = image::Limits::default();
    // A rounding pixel either way is Poppler's; more is not the page we asked for.
    bounds.max_image_width = Some(width.saturating_add(1));
    let max_height = if height == 0 {
        u32::try_from(
            limits
                .max_page_pixels
                .checked_div(u64::from(width.max(1)))
                .unwrap_or(0),
        )
        .unwrap_or(u32::MAX)
    } else {
        height.saturating_add(1)
    };
    bounds.max_image_height = Some(max_height);
    bounds.max_alloc = Some(limits.max_page_pixels.saturating_mul(4));
    reader.limits(bounds);
    reader
        .decode()
        .map_err(|e| PdfError::BadOutput(e.to_string()))
}

/// The text of every page of `pdf`, pages separated by form feeds.
///
/// # Errors
/// A failed or bounded run, as for [`info`].
pub fn extract_text(tools: &Poppler, pdf: &Arc<[u8]>, limits: &Limits) -> Result<String, PdfError> {
    let ran = run_tool(&tools.pdftotext, &text_args(), pdf, limits, MAX_TEXT_BYTES)?;
    if !ran.ok {
        return Err(failure(&ran));
    }
    Ok(String::from_utf8_lossy(&ran.stdout).into_owned())
}
