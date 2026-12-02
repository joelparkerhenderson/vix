# Jupyter protocol core

Pure Jupyter kernel protocol core: signed wire codec, typed messages,
connection files, kernelspecs, outputs and Org results.

This is the pure half of Vix's Jupyter kernel client (T734a): everything about the
[Jupyter messaging protocol](https://jupyter-client.readthedocs.io/en/stable/messaging.html)
(v5.3) that does not need a socket, a process or a file. The transport crate
[`vix-jupyter`](../../vix-jupyter/spec/index.md) moves the bytes; this crate
decides what they mean. The feature design and the choice of ZeroMQ are in
[`spec/jupyter`](../../../spec/jupyter/index.md).

## Modules

| Module | Contents |
| ------ | -------- |
| `wire` | `Signer` (HMAC-SHA256 sign, constant-time verify), `encode`, `decode`, `Limits`, `DecodeError`, the `<IDS\|MSG>` delimiter. |
| `message` | `Header`, `Message`, `PROTOCOL_VERSION`, the `request` builders (`execute`, `empty`, `shutdown`), and `Content`: typed `kernel_info_reply`, `execute_reply`, `execute_input`, `stream`, `execute_result`, `display_data`, `update_display_data`, `error`, `status`, `interrupt_reply`, `shutdown_reply`. Any other `msg_type` is `Content::Other`. |
| `connection` | `ConnectionInfo` (the `kernel-*.json` connection file), `Transport` (`tcp`, `ipc`), `Channel`, `endpoint`, `is_local`. |
| `kernelspec` | `KernelSpec::parse` (`kernel.json`), `argv_for` (`{connection_file}`, `{resource_dir}`), `runs` (language match, `jupyter-python` = `python`), the search path: `PathEnv`, `data_dirs`, `kernel_dirs`, `user_data_dir`, and the project-kernelspec rule (T734f): `gate_project_dirs`, `PROJECT_ENVS`. |
| `output` | `Output` (`Stream`, `Result`, `Display`, `Error`), `MimeBundle::choose`, `Choice`, `Payload`. |
| `ansi` | `strip_ansi`. |
| `cell` | `# %%` code cells (T734d): `is_marker` (the language's line-comment prefix, then `%%`) and `cell_at`, the `Cell` around a line (its marker and body range; lines above the first marker are a cell of their own; `None` when the text has no marker). |
| `org` | `results_block`, `find_results`, `results_edit`, `results_append_edit`, `apply`. |
| `babel` | Org header arguments (T734e): `Header::parse` (`:results` as `Collect` and `Handling`, `:file`, `:eval` as `Eval`), `result_text`, `first_image`. |
| `notebook` | Notebooks (T804): `Notebook` (`parse`, `to_text`, `cells`, `language`, `kernel_name`, `snapshot`/`restore`, and the edits `set_source`, `set_kind`, `insert`, `remove`, `move_cell`, `split`, `merge_next`, `clear_outputs`, `clear_all_outputs`, `push_output`, `set_execution_count`, `set_id`), `Cell`, `CellKind`, `NotebookError`, `output_json`, `output_of`, `shown`/`Shown`, `plain_text`, `split_lines`, `MAX_NOTEBOOK_BYTES`, `MAX_OUTPUT_TEXT_BYTES`. |
| `image` | Kernel images (T734g): `decode` (base64 `image/png`/`image/jpeg` with size caps), `Image` (`extension`, `file_name`), `ImageError`, `MAX_IMAGE_BYTES`, `MAX_SIDE`, `MAX_PIXELS`. |

## Wire codec

A message is `[identity…] <IDS|MSG> signature header parent_header metadata
content [buffer…]`. The signature is the lowercase hex HMAC-SHA256 of the four
JSON frames, keyed with the connection's `key`.

`decode` checks, in this order, and stops at the first failure:

1. at most `Limits::max_frames` frames (default 64) and
   `Limits::max_total_bytes` bytes in all (default 64 MiB);
2. a delimiter frame, followed by at least five frames;
3. the signature, compared in constant time (`hmac`'s `verify_slice`). Only
   lowercase hex is accepted, so a signature has one valid spelling;
4. only then the JSON parts. `serde_json`'s recursion limit bounds nesting.

So an unsigned or oversized message costs at most one HMAC and is never
parsed. `DecodeError` carries no message bytes, so it can be logged.

`Signer::new` refuses an empty key. Jupyter allows one (no authentication),
but then any local process could inject messages, so Vix does not.
`ConnectionInfo::parse` also refuses any scheme other than `hmac-sha256`.
Neither `Signer` nor `ConnectionInfo` prints the key in its `Debug` form.

An empty `parent_header` (`{}`) is `None`. Header fields other than `msg_id`
and `msg_type` default to empty, since some kernels leave `date` out.

## Requests

`request::execute` always sends `allow_stdin: false`, so `input()` raises in
the kernel instead of waiting for a stdin channel Vix does not have in v1.
`store_history` is true and `stop_on_error` is true.

## Connection file

`ConnectionInfo` is the JSON `jupyter_client` writes: `transport`, `ip`, five
ports, `key`, `signature_scheme`, `kernel_name`. `endpoint` spells
`tcp://ip:port` (`tcp://[::1]:port` for IPv6) or `ipc://ip-port`, where `ip`
is a path prefix, as `jupyter_client` does. `is_local` is true for IPC and for
TCP on a loopback address. Writing the file as `0600` in a `0700` directory is
the transport crate's job; this crate only models it. Files over 16 KiB are
refused.

## Kernelspecs

`KernelSpec::parse(name, dir, json)` reads one `kernel.json`: `argv`,
`display_name` (the name when missing), `language`, `interrupt_mode`
(`signal`, the default, or `message`), `env` and `metadata`. It refuses a
file over 64 KiB, a name other than ASCII letters, digits, `.`, `_` and `-`,
and an empty `argv`, one longer than 256 entries, or one with a NUL byte.

`argv_for(connection_file)` substitutes `{connection_file}` and
`{resource_dir}` (the kernelspec's directory). Other placeholders are left
alone. The key is in the file only, never in `argv`.

`data_dirs(env)` is the search path as a pure function of a `PathEnv`
snapshot, following `jupyter_core`: each `$JUPYTER_PATH` entry (`:`, or `;`
on Windows), then the user data directory (`$JUPYTER_DATA_DIR`; otherwise
`~/Library/Jupyter` on macOS, `$XDG_DATA_HOME/jupyter` or
`~/.local/share/jupyter` on other Unixes, `%APPDATA%\jupyter` on Windows),
then `<prefix>/share/jupyter` for each Python environment prefix, then the
system directories (`/usr/local/share/jupyter` and `/usr/share/jupyter`, or
`%PROGRAMDATA%\jupyter`). Duplicates are dropped. `kernel_dirs` appends
`kernels` to each.

`gate_project_dirs(dirs, root, trusted)` applies the project-kernelspec rule
(T734f) to a workspace at `root`: untrusted, it drops every directory inside
`root` (an activated `.venv`, or a `$JUPYTER_PATH` entry in the repository),
so a cloned repository cannot choose the program a kernel runs; trusted, it
appends `<root>/.venv/share/jupyter/kernels` and
`<root>/venv/share/jupyter/kernels` (`PROJECT_ENVS`). Paths compare by
component as given; the caller canonicalizes them.

## Outputs

`Output::from_content` turns `stream`, `execute_result`, `display_data`,
`update_display_data` and `error` into an `Output`, and anything else into
`None`. `MimeBundle::choose` picks the first of `image/png`, `image/jpeg`,
`text/markdown` and `text/plain` that is present. Image data is returned as
base64 with whitespace removed, not decoded (T734g decodes it). When the
choice falls back to `text/plain` while the bundle also has a type Vix cannot
show (such as `text/html`), `Choice::dropped_richer` is set. A value may be a
string or a list of strings (joined), as in notebooks.

`Output::plain_text` is the text form: stream text, `text/markdown` or
`text/plain`, or `ename: evalue` followed by the traceback. Error text has
ANSI codes and control characters removed.

## ANSI stripping

`strip_ansi` removes CSI sequences (`ESC [` … final byte), OSC, DCS, PM and
APC strings (up to BEL or `ESC \`), and two-byte `ESC x` sequences, plus
every other control character except newline and tab: the 8-bit CSI
`U+009B`, a bare CR, backspace. A truncated sequence at the end is dropped.
The output is a fixed point of `strip_ansi`. A kernel's text cannot move the
cursor, retitle the terminal or plant a hyperlink through Vix.

## Org results

`results_block(value)` formats Org's `#+RESULTS:` block:

- text under 10 lines (`org-babel-min-lines-for-block-output`): one `: line`
  per line, `:` for an empty line;
- 10 lines or more: a `#+begin_example` block, with Org's comma escape on
  lines that start with `*` or `#+` (after spaces and commas);
- empty text: the bare `#+RESULTS:` line;
- a file: `[[file:path]]` (`]` escaped as `%5D`).

`find_results(buffer, end_src)` finds the results of the `src` block whose
`#+end_src` is line `end_src`: only blank lines may come between. The block is
the `#+RESULTS:` (or `#+RESULTS[hash]:`) line plus what follows: a whole
`#+begin_…`/`#+end_…` block, a `[[…]]` link line, or consecutive `:` and `|`
lines. An unclosed `#+begin_` takes only its own line, never the rest of the
file.

`results_edit(buffer, end_src, block)` is a line-range replacement: it
replaces existing results, or inserts a blank line and the block after
`#+end_src`, or (with `None`) removes the results and the blank lines before
them, so inserting and then clearing restores the buffer.
`results_append_edit(buffer, end_src, block)` (`:results append`) inserts the
block's lines without its `#+RESULTS:` line after the existing results, or
behaves as `results_edit` when there are none. `apply` performs an edit on a
string; the App sets the editor's text to the result in one undo step.

## Org header arguments

`Header::parse(begin_line)` reads a `#+begin_src <language> …` line (any
case; a `"…"` value may hold spaces). It honors only:

- `:results` — `value` (the default) or `output` (`Collect`), and `replace`
  (the default), `append`, or `silent`/`none` (`Handling`). The last word of
  each kind wins; format words (`raw`, `drawer`, `table`, …) are ignored.
- `:file` — the first word: where an image result is saved.
- `:eval` — `no`/`never` (`Eval::Never`, holding the word), `query`
  (`Eval::Query`), anything else `Eval::Yes` (`no-export`, `never-export`
  and `query-export` only concern export).

Header arguments from `#+header:` lines, `#+PROPERTY: header-args` or
property drawers are not read.

`result_text(outputs, collect)` is the result text in arrival order, ANSI
removed, one output per line group: with `Value`, every stream, value,
display and error, as a notebook cell shows them (a deliberate difference
from Org's own `value`, which is the last expression only: a kernel has no
separate "return value" channel); with `Output`, only streams and errors.
An image contributes its `text/plain` form. `first_image(outputs)` is the
first output whose chosen MIME type is an image: its type and base64 data.

## Images

`decode(mime, base64)` turns kernel image data into checked bytes. A kernel
is not trusted to send sane images, so it refuses, before any pixel is
decoded:

- a type other than `image/png` or `image/jpeg` (`Unsupported`);
- base64 text whose decoded size would pass `MAX_IMAGE_BYTES` (16 MiB), and
  decoded data over it (`TooLarge`);
- data that is not base64, or not the claimed type: no PNG signature and
  `IHDR`, or no JPEG start marker and start-of-frame segment (`Invalid`);
- a width or height of 0 or over `MAX_SIDE` (16,384), or more than
  `MAX_PIXELS` (16 Mi pixels, 64 MiB as RGBA) in all (`TooManyPixels`).

The size comes from the PNG `IHDR` chunk or the JPEG `SOFn` segment, so a
small file claiming a huge image is refused without decoding it.
`Image::file_name` is the first 16 hex digits of the bytes' SHA-256 plus the
extension (`png` or `jpg`), so the same image always gets the same name.

## Notebooks

`notebook` reads and writes `.ipynb` files (nbformat 4; the feature is in
[`spec/jupyter`](../../../spec/jupyter/index.md#notebooks-t804)). The rule is
that saving must not damage a notebook:

- **Read.** `Notebook::parse` refuses a file over `MAX_NOTEBOOK_BYTES`
  (64 MiB), text that is not a JSON object with a `cells` list, a missing or
  non-numeric `nbformat`/`nbformat_minor` (`NoVersion`), and any
  `nbformat` other than 4 (`Unsupported`). Minors 0 to 5 are what Vix knows;
  a newer 4.x is read the same way, its unknown fields kept. The top level
  is read as `(key, raw text)` pairs in file order (`serde_json`'s
  `RawValue`), and each cell is kept both as a `serde_json::Value` and as
  the exact text it was read from.
- **Write.** `to_text` returns the original text when nothing changed
  (`is_unchanged`: the same cells, in the same order, none edited; undoing
  back to that state counts). Otherwise it writes the top level in its file
  order, every field but `cells` as its original text, every unedited cell
  as its original text, and every edited or new cell the way nbformat
  writes it: `json.dumps(sort_keys=True, indent=1, ensure_ascii=False)`
  (keys sorted by code point, `", "` and `": "` separators, only `"`, `\`
  and control characters escaped, `[]` and `{}` for empty lists and
  objects). The indentation, the line ending (LF or CRLF) and the final
  newline come from the file, so a notebook written by another tool keeps
  its layout. Numbers in an edited cell are printed by `serde_json`, which
  matches Python for integers and ordinary decimals (`1e-05` would become
  `1e-5`; untouched cells and metadata keep theirs).
- **Edits.** A source keeps its form: nbformat's list of lines (split as
  Python's `str.splitlines(keepends=True)`, `split_lines`) or, if the file
  had one string, a string. `set_kind` follows nbformat's schema: a cell
  that becomes code gains `execution_count: null` and `outputs: []` and
  loses `attachments`; one that stops being code loses both. `insert`
  writes the fields Jupyter writes for a new cell, with an `id` (8 hex
  digits, unique in the notebook) only from nbformat 4.5. `split` cuts
  before a source line: the cell keeps the lines above and its id, metadata
  and outputs; a new cell of the same type gets the rest. `merge_next`
  joins two sources with a blank line, keeps the first cell's id, type and
  metadata, merges Markdown attachments, and clears a code cell's outputs.
  `clear_outputs` sets `outputs: []` and `execution_count: null` and
  changes nothing on a cell that has neither.
- **Outputs.** `output_json` turns a kernel `Output` into the object nbformat
  saves (`stream`, `execute_result` with empty `metadata`, `display_data`,
  `error` with the traceback as sent); text MIME types (`text/*`, JavaScript,
  SVG) are split into lines, JSON and base64 images are not. `push_output`
  continues the cell's last output when it is the same stream, as Jupyter
  does, and skips `update_display_data`. `output_of` reads a saved output
  back as an `Output`, and `shown` says how to show it: text with ANSI
  removed and cut at `MAX_OUTPUT_TEXT_BYTES` (4 MiB; the file keeps it
  all), a PNG or JPEG image, or nothing (a widget view alone).
- **Plain text.** `plain_text` is the notebook for reading and for
  `git diff`: each cell starts with `# %% [<type>]`, then ` In[<n>]` and
  ` id=<id>` when it has them (the Jupytext "percent" style), then its source,
  then each output's lines after `# > ` (an image as
  `<image/png, ~N bytes>`). Metadata is not shown.

## Testing

Unit tests in each module; `crates/vix-jupyter-core/tests/properties.rs` has property tests (codec
round trip, any bit flipped in a signed part is rejected, hostile frames
never panic, `strip_ansi` leaves no control characters and is idempotent,
Org insert-then-clear restores the buffer) and fixture tests in the shape
ipykernel 7 sends. The `jupyter_wire` fuzz target
([`fuzz/README.md`](../../../fuzz/README.md)) fuzzes the decoder, typed
contents, outputs and `strip_ansi`.

`crates/vix-jupyter-core/tests/notebooks.rs` round-trips a corpus of
notebooks written by Jupyter's own `nbformat` 5.11.1 (`tests/notebooks/`:
every output type, an attachment, Unicode and floats in metadata, widget
state and a widget view, a 4,000-line stream and a larger image, nbformat
4.0 and 4.4 without cell ids, and fields nbformat does not define at the
top level, in a cell and in an output). It checks that each saves back
byte for byte when nothing is edited, that rewriting every cell gives the
same bytes (so Vix's writer matches Jupyter's), and that a set of edits
gives exactly the file nbformat wrote after the same edits
(`basic-4.5.edited.ipynb`). The `notebook` fuzz target reads arbitrary
text, checks the unedited round trip, and saves and rereads after every
kind of edit.

## Checked arithmetic

The crate follows the `rust-checked-arithmetic` spec and, outside tests, denies `arithmetic_side_effects`, `integer_division`, `modulo_arithmetic`, `as_conversions`, `indexing_slicing` and `string_slice` (RCA-ENF-3). Header parsing, cell lookup, image sizing, Org results editing, the wire codec and the connection file use `get`, `split_once`, `split_first_chunk`, `try_into` and `checked_*`. **Declared (WIRE-F1):** a bundle with no text form has empty text; a notebook line with no indentation counts as indented by one space; a cell key that cannot grow stays where it is; a connection value that cannot be serialized is empty text; an edit range past the end of the buffer reads as empty text; frame totals stop at the top of `usize` (and then exceed the cap).
