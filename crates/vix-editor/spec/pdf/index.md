# PDF Preview

Open a `.pdf` file and it shows in a read-only **PDF tab** beside the image
tab (T803): one page at a time, drawn through the same terminal image path as
images (kitty, iTerm2, Sixel or half blocks, probed on first use), with a text
view for search and copy. There is no action id: opening a `.pdf` path (the
explorer, Open File, Quick Open, the command line) is the whole contract, and
the keys below work while the tab has focus.

## How pages are rendered (the renderer decision)

Vix runs **Poppler's command-line tools** when they are installed, the same
optional-tool pattern as Prettier and the formatters: `pdfinfo` (page count,
page sizes, encryption), `pdftoppm` (one page to a PNG) and `pdftotext` (the
text view). Each is looked up on `PATH` the first time a PDF is opened, never at
startup.

| Option | Weight on every build | Runtime requirement | Verdict |
| --- | --- | --- | --- |
| Pure-Rust renderer (`hayro` and similar) | a PDF parser, font engine (Type 1, CFF, TrueType), rasterizer and image codecs (JPX, JBIG2, CCITT) in every `vix` binary, used by few sessions; the crates are young | none | not now |
| PDFium bindings (`pdfium-render`) | small crate, but a native PDFium library must ship beside `vix` or be found at run time | a platform library | no |
| MuPDF (`mutool`, or bindings) | bindings are C and AGPL-3.0: linking them would put the whole `vix` binary under the AGPL | `mutool` | not linked; the CLI is a possible second backend later |
| **Poppler CLI** (`pdfinfo`, `pdftoppm`, `pdftotext`) | **none**: a separate process, nothing linked | **Poppler, in every package manager** | **chosen** |

Poppler is GPL; Vix only runs it as a separate program, so nothing is linked
and the `vix` binary's license is unaffected (`spec/license`). It is
maintained by freedesktop.org, packaged for macOS (Homebrew, MacPorts), every
Linux distribution, the BSDs and Windows (Chocolatey, Scoop, MSYS2, conda), and
renders the files people actually have. One renderer keeps one set of error
messages to classify; `mutool` can be added as a second backend behind the
same functions if users ask.

**No renderer installed**: opening a PDF opens nothing and shows the install
hint (`msg.pdf_no_renderer`), which names the three tools and the package to
install on each platform. Nothing fails.

## Pipeline

1. **Read.** The file is read through the workspace authority
   (`vix_authority::current().read_limited`), like any other read, so a remote
   workspace's PDF arrives over SSH or the agent with the size cap applied
   before it is transferred. The bytes are kept with the tab: later pages
   render from that snapshot and never re-read the file.
2. **Open.** `pdfinfo` reads the snapshot on standard input and reports the
   page count and each page's size (rotation applied). A password-protected or
   damaged file **says so and opens nothing**: `msg.pdf_encrypted` or
   `msg.pdf_damaged` with Poppler's reason.
3. **Render.** `pdftoppm -png -singlefile -scale-to-x W -scale-to-y -1` renders
   one page on standard input to a PNG on standard output, `W` pixels wide:
   the view's width in pixels (cells times the terminal's cell size) times the
   zoom. The PNG is decoded with `image`'s allocation limits and kept with the
   tab.
4. **Show.** The draw crops the rendered page to the view (at the scroll
   offset) and hands the crop to the existing image protocol
   (`Tab::image`); it never runs a tool. A crop is rebuilt only when the page,
   width, scroll or view size changed.

Everything that runs a tool (open, render, extract text) runs on a **worker
thread**; the App collects results in `App::poll_pdf` on the event-loop tick.
Tools always run on the machine running Vix, even for a remote file: only
the bytes travel.

## Bounding the cost

| Limit | Value | When it is hit |
| --- | --- | --- |
| File size | 64 MiB (`pdf::MAX_FILE_BYTES`) | opens nothing; `msg.pdf_too_large` |
| Page bitmap | 40 megapixels (`pdf::MAX_PAGE_PIXELS`), at most 8192 px wide | the page shows `ui.pdf_page_too_large`; zoom out to see it |
| Time per tool run | 20 seconds (`pdf::TOOL_TIMEOUT`) | the process is killed; `ui.pdf_timed_out` |
| Rendered PNG | 128 MiB of output | the process is killed; treated as a failed render |
| Extracted text | 16 MiB of output | the process is killed; the text view reports the failure |

The page size is checked from `pdfinfo`'s page sizes **before** `pdftoppm`
runs, so a page that would be too large is never rendered.

## Keys (page view)

Plain keys only; any chord with Ctrl, Alt or Super falls through to the keymap
(so menus, Close Tab and the palette work as everywhere else).

| Key | Does |
| --- | --- |
| `PageDown`, `n` | next page |
| `PageUp`, `p` | previous page |
| `Home`, `End` | first, last page |
| `g` | go to a page (`prompt.pdf_go_to_page`); a page out of range says so |
| `+` (or `=`), `-` | zoom in, out: 50, 67, 75, 90, 100, 110, 125, 150, 175, 200, 250, 300 and 400 % |
| `0` | back to fit width (100 %, the default) |
| arrow keys | scroll a page larger than the view (by an eighth of it) |
| `t` | the text view |
| `/` | the text view, then the find bar in it |

A page opens at page 1, fit to the view's width, scrolled to its top. The
**status bar** shows `ui.pdf_segment` (`Page 2/14 · 100%`) while a PDF tab is
active, and keeps it when the bar is too narrow for every segment (it stands in
for a text tab's language and encoding). The opening and opened messages name
the file by its workspace-relative path, as "Opened …" does for text.

A PDF or image named on the command line opens after the terminal is in raw
mode (`tui/src/entry.rs`): the library's graphics probe used to restore the
terminal mode it found from a thread when it ended, and from cooked mode (a
terminal slow to answer the query, or tmux with no outer terminal) that left
every key echoed and none reaching Vix. Vix's own probe (T935, [editor
spec](../index.md#the-graphics-probe-t935)) reads on the calling thread and
leaves raw mode as it found it.

## Text view

The image holds no selectable text, so `t` or `/` runs `pdftotext -layout` once
and puts the result in the tab's own **read-only** buffer, each page preceded
by a marker line (`ui.pdf_page_marker`). Search (`/` opens the find bar),
selection, copy and every navigation command work there as in any read-only
buffer; `Esc` returns to the page view. The text is kept for the tab's life.

## What a PDF tab is not

- **Not editable or savable.** The tab is read-only; save refuses it as it
  refuses an image.
- **Not reloaded or watched.** A clean-buffer reload and the external-change
  watcher skip PDF tabs, as they skip images (reopen the file to see a change).
- **Not restored by the session**, like image tabs.
- **Not previewed** on an explorer arrow-scan: a PDF opens on an explicit open.

## Build features

The tool-running half (`pdf::run`) is behind `vix-editor`'s `pdf` feature,
which the root `image` capability turns on; without `image` no PDF tab exists
and opening a `.pdf` shows the capability-missing message, as an image does.
`tui/tests/spawn_sites.rs` lists `crates/vix-editor/src/pdf/run.rs`.

## As implemented

- `crates/vix-editor/src/pdf.rs`: limits, `PdfError`, `Poppler::find`,
  `parse_info`, `classify_failure`, `render_size`, the argument builders,
  `text_view`, `read_snapshot`, and the view state `PdfView` (page, zoom,
  scroll, crop) inside `PdfDoc`.
- `crates/vix-editor/src/pdf/run.rs` (feature `pdf`): `info`, `render_page`
  and `extract_text`, each one bounded tool run.
- `crates/vix-editor/src/editor.rs`: `is_pdf_path`, `Tab::pdf`,
  `Tab::is_pdf`, `Editor::open_pdf`, `Editor::set_pdf_text`.
- `tui/src/app/pdf.rs`: opening, the worker, `App::poll_pdf`, the keys and the
  status segment. `tui/src/ui/editor_region.rs`: the crop and draw.
- Tests: `crates/vix-editor/tests/pdf.rs` (the fixtures in
  `crates/vix-editor/tests/fixtures/`: page count, rendered size and extracted
  text asserted when Poppler is installed, skipped otherwise) and
  `tui/tests/integration/pdf.rs` (the App flow, and the install hint when no
  renderer is found).
