//! Language Server Protocol client: process management and document sync layered
//! over the pure [`vix_lsp_core`] protocol crate.
//!
//! This module owns the IO the protocol crate deliberately avoids: it launches a
//! configured server per language, reads its framed stdout on a background thread
//! (into an `mpsc` channel, like the run-command feature), writes requests to its
//! stdin, and tracks open-document versions and in-flight requests. [`Lsp::poll`]
//! is drained once per event-loop iteration and returns [`LspEvent`]s for the host
//! to act on (refresh diagnostics, show a hover, jump to a definition, open the
//! completion list).
//!
//! Positions cross this boundary as raw LSP `(line, character)` pairs — the host
//! converts them to/from char offsets with [`vix_lsp_core::position`], since only it
//! holds the buffer text.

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

pub mod defaults;
pub mod ghost;
mod hierarchy;
pub mod inline;
mod pull;
#[cfg(test)]
mod rig_flow_tests;
#[cfg(test)]
mod rig_requests_tests;
#[cfg(test)]
mod rig_tests;

pub use hierarchy::{HierarchyDirection, HierarchyItem};

use std::collections::{HashMap, HashSet, VecDeque};
use std::fmt::Write as _;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
#[cfg(feature = "process")]
use std::process::Stdio;
use std::process::{Child, ChildStdin};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use serde_json::{Value, json};

use vix_lsp_core::file_ops::{self, FileChangeType, FileOp, FileOpItem};
use vix_lsp_core::sync::{self, SyncKind};
use vix_lsp_core::{Diagnostic, Encoding, Range, frame, message};
use vix_settings::LspServer as ServerConfig;

/// The reserved JSON-RPC id of the `initialize` request.
const INITIALIZE_ID: i64 = 1;

/// What a pending request's response should drive once it arrives.
#[derive(Clone, Copy, Debug)]
enum Pending {
    /// `textDocument/hover`.
    Hover,
    /// `textDocument/definition`.
    Definition,
    /// `textDocument/completion`.
    Completion,
    /// `textDocument/references`.
    References,
    /// `textDocument/formatting`; edits are applied only to the version it was sent for (see [`Target`]).
    Formatting,
    /// `textDocument/documentSymbol`.
    DocumentSymbols,
    /// `workspace/symbol`.
    WorkspaceSymbols,
    /// `textDocument/signatureHelp`.
    SignatureHelp,
    /// `textDocument/rename`.
    Rename,
    /// `textDocument/codeAction`.
    CodeAction,
    /// `textDocument/selectionRange` (structural selection).
    SelectionRange,
    /// `textDocument/documentHighlight`.
    DocumentHighlight,
    /// `textDocument/foldingRange`.
    FoldingRange,
    /// `completionItem/resolve` for one completion item.
    CompletionResolve,
    /// `textDocument/inlayHint`.
    InlayHint,
    /// `textDocument/linkedEditingRange`; applied only to the version it was sent for (see [`Target`]).
    LinkedEditing,
    /// `textDocument/codeLens`, requested by the user.
    CodeLens,
    /// A background lens refresh (T726): silent on error, routed by path.
    CodeLensAuto,
    /// `codeLens/resolve` for one lens (T726): silent on error, routed by path.
    CodeLensResolve,
    /// `textDocument/inlineCompletion` (T618): silent on error, routed by path.
    InlineCompletion,
    /// `textDocument/documentColor` (T621): silent on error, routed by path.
    DocumentColor,
    /// `textDocument/documentLink` (T621): silent on error, routed by path.
    DocumentLink,
    /// `textDocument/colorPresentation` (T621): user-initiated, so an error is
    /// surfaced; routed by path and dropped once the document moved on.
    ColorPresentation,
    /// `textDocument/prepareCallHierarchy` (T620).
    PrepareCallHierarchy,
    /// `callHierarchy/incomingCalls` (T620).
    IncomingCalls,
    /// `callHierarchy/outgoingCalls` (T620).
    OutgoingCalls,
    /// `textDocument/prepareTypeHierarchy` (T620).
    PrepareTypeHierarchy,
    /// `typeHierarchy/supertypes` (T620).
    Supertypes,
    /// `typeHierarchy/subtypes` (T620).
    Subtypes,
    /// `textDocument/prepareRename`; a `null` result is a meaningful "cannot rename here" answer.
    PrepareRename,
    /// `workspace/will{Create,Rename,Delete}Files` (T623): always answered with
    /// a [`LspEvent::WillFileOperations`], even on error or an empty reply.
    WillFileOperations,
    /// `workspace/diagnostic` (T619): ambient, silent on error.
    WorkspaceDiagnostics,
    /// `textDocument/diagnostic` (T619): silent on error, routed by its target.
    DocumentDiagnostics,
    /// `semanticTokens/full`: the reply is the base for later deltas.
    SemanticTokens,
    /// `semanticTokens/full/delta` (T615): edits against the stored base.
    SemanticTokensDelta,
    /// `semanticTokens/range` (T615): the viewport only, never a delta base.
    SemanticTokensRange,
}

/// `a - b`, or the declared `fallback` when it would go below zero. The
/// fallback is a parameter so each call names the declaration it comes from;
/// written inline, `checked_sub(..).unwrap_or(0)` is rewritten by Clippy to
/// `saturating_sub`, which the checked-arithmetic spec forbids.
fn sub_or(a: usize, b: usize, fallback: usize) -> usize {
    a.checked_sub(b).unwrap_or(fallback)
}

/// `a + b`, or the declared `fallback` when the sum does not fit (see
/// `sub_or` for why the fallback is a parameter).
fn add_or(a: usize, b: usize, fallback: usize) -> usize {
    a.checked_add(b).unwrap_or(fallback)
}

impl Pending {
    /// Requests the host makes on its own, whose failure is not worth telling
    /// the user about (a newer-LSP method the server lacks, a background
    /// refresh, a ghost-text suggestion).
    fn is_ambient(self) -> bool {
        matches!(
            self,
            Pending::WorkspaceDiagnostics
                | Pending::DocumentDiagnostics
                | Pending::SemanticTokens
                | Pending::SemanticTokensDelta
                | Pending::SemanticTokensRange
                | Pending::CodeLensAuto
                | Pending::CodeLensResolve
                | Pending::InlineCompletion
                | Pending::DocumentColor
                | Pending::DocumentLink
        )
    }
}

/// The document an edit-returning request (formatting, linked editing) was
/// asked about, and its version when sent (T652). Its reply is applied to
/// that document only, and only while the server still has that version:
/// the edits' offsets are meaningless against any other text.
struct Target {
    /// The path the host asked about, handed back unchanged in the event so
    /// the host can match it against its own tab paths.
    path: PathBuf,
    /// `path`'s URI, the key into `Server::docs`.
    uri: String,
    /// The document version the server had when the request was sent.
    version: i64,
}

/// A message handed back from a server's stdout reader thread.
enum Incoming {
    /// A decoded JSON-RPC message.
    Message(Value),
    /// The server's stdout closed: the process has gone.
    Exited,
    /// The server broke the message framing, such as declaring a message
    /// past [`frame::MAX_FRAME_BYTES`] (T848): the reader stopped before
    /// buffering it, and the host drops the connection.
    Framing(frame::FrameError),
}

/// One file's edits in a workspace/code-action edit: `(file, [(range, new_text)])`.
pub type FileEdits = (PathBuf, Vec<(vix_lsp_core::Range, String)>);
/// One offered code action with its edit: `(title, [per-file edits])`.
pub type CodeAction = (String, Vec<FileEdits>);

/// A server's outstanding `workspace/applyEdit` request (T819): the server
/// that asked and the request id. Handed to the host in
/// [`LspEvent::ApplyEditRequest`] and given back to
/// [`Lsp::answer_apply_edit`] once the edit has been attempted.
#[derive(Debug, Clone, PartialEq)]
pub struct ApplyEditTicket {
    /// The language id of the server that sent the request.
    lang: String,
    /// The JSON-RPC id to answer.
    id: Value,
}

impl ApplyEditTicket {
    /// The language id of the server that sent the request.
    #[must_use]
    pub fn language(&self) -> &str {
        &self.lang
    }
}

/// Something a server told us, surfaced to the host from [`Lsp::poll`].
#[non_exhaustive]
pub enum LspEvent {
    /// Diagnostics for `path` were (re)published; the host should rebuild marks.
    Diagnostics(PathBuf),
    /// A hover response: the text to show, for the request the user just made.
    Hover(String),
    /// A go-to-definition response: jump to this file/line/character (0-based).
    Definition {
        /// Target file.
        path: PathBuf,
        /// Zero-based target line.
        line: u32,
        /// Target column, in the server's encoding units.
        character: u32,
    },
    /// A completion response: candidates to offer, and whether the list is
    /// incomplete (T612). Sent even when empty, so a re-request for an
    /// incomplete list that now matches nothing can close the popup.
    Completion(vix_lsp_core::CompletionList),
    /// A references response: every (file, 0-based line, character) location.
    References(Vec<(PathBuf, u32, u32)>),
    /// A `prepareCallHierarchy` result: the symbol item to query calls for,
    /// tagged with the server that produced it (T620).
    CallHierarchyPrepared(HierarchyItem),
    /// A `prepareTypeHierarchy` result: the type item to query super- or
    /// subtypes for, tagged with the server that produced it (T620).
    TypeHierarchyPrepared(HierarchyItem),
    /// A call- or type-hierarchy reply (T620): which direction was asked,
    /// and every (file, 0-based line, character) result. Sent even when
    /// empty, so the host can say there are none.
    Hierarchy {
        /// The direction the request asked for.
        direction: HierarchyDirection,
        /// Each result's location.
        locations: Vec<(PathBuf, u32, u32)>,
    },
    /// A document-symbol response for the active file: `(0-based line, character,
    /// name)`.
    DocumentSymbols(Vec<(u32, u32, String)>),
    /// A workspace-symbol response: `(file, 0-based line, character, name)`.
    WorkspaceSymbols(Vec<(PathBuf, u32, u32, String)>),
    /// A signature-help response: the text to show in a popup.
    SignatureHelp(String),
    /// A rename response: per-file edits to apply.
    WorkspaceEdit(Vec<FileEdits>),
    /// A server's `workspace/applyEdit` request (T819): per-file edits the
    /// server asks the host to apply. The host applies them and must answer
    /// with [`Lsp::answer_apply_edit`], reporting the real outcome (the
    /// server is not told `applied: true` before the edit is attempted).
    ApplyEditRequest {
        /// Which server asked and the request id to answer.
        ticket: ApplyEditTicket,
        /// The server's optional label for the edit (shown in undo history
        /// by some clients).
        label: Option<String>,
        /// Per-file edits to apply.
        edits: Vec<FileEdits>,
    },
    /// One server's answer to a `workspace/will{Create,Rename,Delete}Files`
    /// request (T623): the edits (e.g. import updates) to apply before the
    /// file operation, empty when it had none or failed. `last` is true once
    /// no other server is still owed.
    WillFileOperations {
        /// Per-file edits to apply before touching the file system.
        edits: Vec<FileEdits>,
        /// Whether every server asked has now answered.
        last: bool,
    },
    /// A code-action response: each offered action with its edit.
    CodeActions(Vec<CodeAction>),
    /// A selection-range response: the chain of ranges (innermost first) for the
    /// cursor, used to expand/shrink the selection.
    SelectionRanges(Vec<vix_lsp_core::Range>),
    /// A document-highlight response: ranges of the symbol's occurrences in the
    /// active file.
    Highlights(Vec<vix_lsp_core::Range>),
    /// A folding-range response: foldable `(start_line, end_line)` ranges for the
    /// active file.
    FoldingRanges(Vec<(u32, u32)>),
    /// A completion-resolve response: fuller detail/documentation for the
    /// in-flight completion item.
    CompletionDetail(String),
    /// An inlay-hint response: `(line, character, label)` hints for the active
    /// file (0-based; `character` in the server's encoding units).
    InlayHints(Vec<(u32, u32, String)>),
    /// A code-lens response: invokable lenses `(line, title, command, arguments)`.
    CodeLenses(Vec<vix_lsp_core::message::CodeLens>),
    /// A background code-lens refresh for `path` (T726, from
    /// [`Lsp::refresh_code_lens`]): every lens the server reported, split into
    /// those that already carry a command and those still to be resolved
    /// ([`Lsp::resolve_code_lens`]). Empty lists mean "no lenses now". A reply
    /// computed against an older version of the document is dropped.
    CodeLensUpdate {
        /// The file the lenses belong to, as the host passed it in.
        path: PathBuf,
        /// Lenses with a command: `(line, title, command, arguments)`.
        lenses: Vec<vix_lsp_core::message::CodeLens>,
        /// Lenses without one yet: `(line, raw lens)`.
        unresolved: Vec<vix_lsp_core::message::UnresolvedLens>,
    },
    /// A `codeLens/resolve` reply for `path` (T726): the lens now carrying
    /// its command, and the raw `range` it was sent with, so the host can
    /// match it to the unresolved lens it asked about.
    CodeLensResolved {
        /// The file the lens belongs to.
        path: PathBuf,
        /// The resolved lens: `(line, title, command, arguments)`.
        lens: vix_lsp_core::message::CodeLens,
        /// The lens's `range` exactly as the server sent it.
        range: Value,
    },
    /// A `textDocument/inlineCompletion` reply for `path` (T618): the
    /// suggested texts in server order. Only a reply computed against the
    /// version of the document the server still holds is delivered; an
    /// older one is dropped.
    InlineCompletion {
        /// The file the suggestions are for, as the host passed it in.
        path: PathBuf,
        /// The suggested insertions, best first.
        items: Vec<String>,
    },
    /// A `textDocument/documentColor` reply for `path` (T621); empty means
    /// "no colors now". Only a reply for the document version the server still
    /// holds is delivered.
    DocumentColors {
        /// The file the colors belong to, as the host passed it in.
        path: PathBuf,
        /// The colors, in server order.
        colors: Vec<vix_lsp_core::document_extras::DocColor>,
    },
    /// A `textDocument/documentLink` reply for `path` (T621); empty means "no
    /// links now". Links without a `target` are dropped.
    DocumentLinks {
        /// The file the links belong to, as the host passed it in.
        path: PathBuf,
        /// The links, in server order.
        links: Vec<vix_lsp_core::document_extras::DocLink>,
    },
    /// A `textDocument/colorPresentation` reply for `path` (T621): the ways the
    /// server offers to write the color that was asked about; empty means
    /// "none". Only a reply for the document version the server still holds is
    /// delivered.
    ColorPresentations {
        /// The file the color is in, as the host passed it in.
        path: PathBuf,
        /// The presentations, in server order.
        presentations: Vec<vix_lsp_core::document_extras::ColorPresentation>,
    },
    /// The server asked the client to re-request every code lens
    /// (`workspace/codeLens/refresh`, T726).
    CodeLensRefresh,
    /// The server replied to a request with a JSON-RPC `error` object instead
    /// of a `result` (T123 audit: previously silently dropped, so a failed
    /// rename/code-action/format/… just appeared to do nothing) — the
    /// error's own `message` text, for the host to surface.
    RequestFailed(String),
    /// A `textDocument/prepareRename` result (T134 audit): whether the
    /// cursor's position can be renamed at all, and if so, what to seed the
    /// rename prompt with.
    RenamePrepared(RenamePrepared),
    /// A crashed server for this language was respawned (T134 audit: it
    /// used to just vanish, silently dead for every file that was already
    /// open on it). These files were open on the crashed server and need a
    /// fresh `didOpen` replayed with their *current* content — `Lsp` itself
    /// has no buffer content, only the host does.
    ServerRestarted(Vec<PathBuf>),
    /// A server for this language crashed and either exceeded the
    /// automatic respawn attempt limit, or failed to respawn at all (e.g.
    /// the command no longer exists) — every LSP feature for this language
    /// is dead until the next explicit `did_open` (e.g. closing and
    /// reopening a file).
    ServerCrashed(String),
    /// A server's command exists but is not really installed: today, a
    /// rustup proxy (`~/.cargo/bin/rust-analyzer`) for a component the
    /// toolchain lacks, which exits at once saying so. It is not respawned;
    /// `install` is the command that installs it.
    ServerNotInstalled {
        /// The configured language id.
        language_id: String,
        /// The shell command that installs the server, e.g.
        /// `rustup component add rust-analyzer`.
        install: String,
    },
    /// A `$/progress` update worth showing (T123d) — e.g. a server's
    /// initial index build. Only `"begin"`/`"report"` kinds reach the host;
    /// an `"end"` report has nothing left to say, so it produces no event
    /// (the host's status line is ambient/best-effort already, same as
    /// every other transient status message).
    Progress(String),
    /// A `textDocument/semanticTokens/full` response for the active file
    /// (T123a): every token, already decoded to absolute positions and
    /// resolved against the server's legend. Like `Hover`/`InlayHints`/…,
    /// this carries no path — the host applies it to whichever file was
    /// active when the response arrives, same established limitation those
    /// already have under rapid tab switching.
    SemanticTokens(Vec<vix_lsp_core::SemanticToken>),
    /// The connection to a server was dropped because it broke the message
    /// framing (T848): most often a header declaring a message larger than
    /// [`vix_lsp_core::frame::MAX_FRAME_BYTES`]. The server was stopped
    /// before the body was buffered and is not respawned; it stays down
    /// until restarted.
    ServerDropped {
        /// The configured language id.
        language_id: String,
        /// What the server sent wrong.
        error: vix_lsp_core::frame::FrameError,
    },
}

/// A reply to an edit-returning request (formatting, range formatting, linked
/// editing), tied to the document it was requested for (T652). Collected
/// during [`Lsp::poll`]; drain them with [`Lsp::take_edit_replies`]. The host
/// applies one to `path`'s tab, not to whichever tab is active by then.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct EditReply {
    /// The file the request was for, exactly as the host passed it in.
    pub path: PathBuf,
    /// What the reply carries.
    pub kind: EditReplyKind,
}

/// What an [`EditReply`] carries.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum EditReplyKind {
    /// Formatting edits (range + replacement) for the file, in document order.
    Edits(Vec<(vix_lsp_core::Range, String)>),
    /// Ranges in the file to edit together (e.g. an open/close tag pair).
    LinkedRanges(Vec<vix_lsp_core::Range>),
    /// The reply arrived after its document changed or closed, so the server
    /// computed it against other text: it was dropped, not delivered.
    Stale,
}

/// Outcome of `textDocument/prepareRename`, sent before the rename prompt
/// opens so it can be seeded (or skipped) with server-validated information
/// instead of only the host's own word-under-cursor guess.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RenamePrepared {
    /// Renameable; the server supplied its own placeholder text.
    Placeholder(String),
    /// Renameable; the server left the placeholder to the client's own
    /// default (or a server that doesn't implement `prepareRename` at all —
    /// its absence is not treated as "not renameable", since most servers
    /// support plain `rename` without ever implementing this refinement).
    Default,
    /// The server said this exact position cannot be renamed.
    NotRenameable,
}

/// Where a configured language server is in its lifecycle (T732), for the
/// View → LSP Status panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ServerState {
    /// Configured, but no matching file has been opened yet.
    NotStarted,
    /// Spawned; `initialize` has not completed.
    Starting,
    /// Initialized and serving requests.
    Running,
    /// It could not be spawned, or it crashed more often than the
    /// auto-respawn budget allows; it stays down until restarted.
    Failed,
}

/// Whether the language server for a file can answer in full yet (T924):
/// what a surface that shows a server's answers says while it cannot, so a
/// short list is not taken for a complete one.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Readiness {
    /// No server handles the file, or LSP is off.
    NoServer,
    /// Configured for the file but not initialized yet (not spawned, or
    /// waiting on its `initialize` answer).
    Starting {
        /// The server's language id.
        language_id: String,
    },
    /// Initialized, with `$/progress` work in flight (indexing, loading a
    /// workspace): answers may still be partial.
    Busy {
        /// The server's language id.
        language_id: String,
        /// The newest in-flight task, `title: message (n%)`.
        progress: String,
    },
    /// It could not be started, or crashed past its respawn budget.
    Failed {
        /// The server's language id.
        language_id: String,
    },
    /// Initialized with nothing in progress.
    Ready,
}

/// The most recent problem a language server had (T732). The host
/// translates the fixed kinds; [`ServerError::Request`] carries the server's
/// own message.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ServerError {
    /// Its command could not be started (not installed, not executable).
    SpawnFailed,
    /// The process exited unexpectedly.
    Crashed,
    /// The command is a rustup proxy for a component the toolchain lacks;
    /// the string is the command that installs it.
    NotInstalled(String),
    /// A request returned a JSON-RPC error with this message.
    Request(String),
    /// The server broke the message framing and was dropped (T848).
    Framing(vix_lsp_core::frame::FrameError),
}

/// A snapshot of one configured language server (T732), from
/// [`Lsp::statuses`].
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct ServerStatus {
    /// The configured language id (the server's name in Vix).
    pub language_id: String,
    /// The configured command line, joined with spaces.
    pub command: String,
    /// The file extensions it is configured for.
    pub extensions: Vec<String>,
    /// The workspace root it is given (the first workspace folder).
    pub root: Option<PathBuf>,
    /// Its lifecycle state.
    pub state: ServerState,
    /// The capabilities it advertised at `initialize` (see
    /// [`message::parse_capability_names`]); empty until it is running.
    pub capabilities: Vec<String>,
    /// How many documents are open on it.
    pub open_documents: usize,
    /// Its in-flight `$/progress` tasks, one formatted line each.
    pub progress: Vec<String>,
    /// Its most recent error, if any since it was last restarted.
    pub last_error: Option<ServerError>,
}

/// One in-flight `$/progress` task (T732): its title from `"begin"`, and the
/// latest message and percentage from `"report"`.
#[derive(Clone, Debug, Default)]
struct ProgressTask {
    /// Set by the `begin` notification.
    title: Option<String>,
    /// Latest message from `begin` or `report`.
    message: Option<String>,
    /// Latest percentage (0-100) from `begin` or `report`, if the server reports one.
    percentage: Option<u64>,
}

impl ProgressTask {
    /// `title: message (n%)`, leaving out whichever parts are missing.
    fn line(&self) -> String {
        let mut out = match (&self.title, &self.message) {
            (Some(t), Some(m)) => format!("{t}: {m}"),
            (Some(t), None) => t.clone(),
            (None, Some(m)) => m.clone(),
            (None, None) => String::new(),
        };
        if let Some(p) = self.percentage {
            if out.is_empty() {
                out = format!("{p}%");
            } else {
                let _ = write!(out, " ({p}%)");
            }
        }
        out
    }
}

/// Most stderr lines kept per language (T576).
const LOG_LINES: usize = 2_000;

/// A server's recent stderr, shared with its reader thread. Kept per
/// language on [`Lsp`], so it survives a restart.
type LogBuf = Arc<Mutex<VecDeque<String>>>;

/// Append `line` to `log`, dropping the oldest past [`LOG_LINES`].
fn log_push(log: &LogBuf, line: String) {
    let mut q = log
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if q.len() >= LOG_LINES {
        q.pop_front();
    }
    q.push_back(line);
}

/// The LSP `languageId` a server named `language_id` sends in `didOpen`:
/// the part before the first colon, so a second server for one language
/// can have its own name, such as `python:ruff` beside `python` (T907);
/// the whole id when it has no colon.
#[must_use]
pub fn document_language_id(language_id: &str) -> &str {
    language_id
        .split_once(':')
        .map_or(language_id, |(language, _)| language)
}

/// The rustup component `program` names, if `stderr` shows `program` is a
/// rustup proxy whose toolchain lacks it. rustup says either
/// `error: Unknown binary 'rust-analyzer' in official toolchain '…'` or
/// `error: 'rust-analyzer' is not installed for the toolchain '…'`; both
/// quote the binary's name.
fn missing_rustup_component<'a>(
    stderr: impl IntoIterator<Item = &'a str>,
    program: &str,
) -> Option<String> {
    let name = Path::new(program).file_stem()?.to_str()?;
    let unknown = format!("Unknown binary '{name}'");
    let missing = format!("'{name}' is not installed for the toolchain");
    stderr
        .into_iter()
        .any(|line| line.contains(&unknown) || line.contains(&missing))
        .then(|| name.to_string())
}

/// Ensure no language server subprocess is orphaned if a [`Server`] is dropped
/// without an explicit [`Lsp::shutdown`].
impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// How far a server supports code lenses (T726).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LensSupport {
    /// No `codeLensProvider`.
    None,
    /// Lenses, each sent complete.
    Lenses,
    /// Lenses, some sent without a command for `codeLens/resolve`.
    Resolve,
}

/// One running language server.
struct Server {
    /// The server process; killed when the server is stopped or restarted.
    child: Child,
    /// Framed messages to write to the server's stdin, drained by a dedicated
    /// writer thread so a stalled server can never block the UI thread.
    writer: Sender<Vec<u8>>,
    /// Messages from the reader thread that parses the server's stdout, drained on each poll.
    rx: Receiver<Incoming>,
    /// Next id for a client→server request.
    next_id: i64,
    /// In-flight requests awaiting a response.
    pending: HashMap<i64, Pending>,
    /// For the in-flight edit-returning requests, the document and version
    /// each was made against (T652), keyed like `pending`.
    targets: HashMap<i64, Target>,
    /// Open documents, `uri` → last sent version.
    docs: HashMap<String, i64>,
    /// Open documents, `uri` → the text this server last received (T615),
    /// what an incremental `didChange` is diffed against.
    texts: HashMap<String, String>,
    /// How this server wants changes delivered, read at `initialize` (T615).
    sync: SyncKind,
    /// Which `semanticTokens` requests beyond `full` it offers (T615).
    semantic_support: message::SemanticTokensSupport,
    /// Per document, the last `semanticTokens/full`(`/delta`) result id and
    /// its encoded data (T615), the base a `full/delta` reply edits.
    semantic_results: HashMap<String, (String, Vec<u32>)>,
    /// Position encoding negotiated at `initialize` (default UTF-16).
    encoding: Encoding,
    /// This server's semantic-token type legend, negotiated at `initialize`
    /// (T123a) — empty when it doesn't advertise semantic tokens support at
    /// all. `parse_semantic_tokens` resolves a response's numeric type
    /// indices against this.
    semantic_tokens_legend: Vec<String>,
    /// This server's completion trigger characters, read at `initialize`
    /// (T612, `capabilities.completionProvider.triggerCharacters`).
    completion_triggers: Vec<String>,
    /// This server's on-type formatting trigger characters (T624,
    /// `capabilities.documentOnTypeFormattingProvider`).
    on_type_triggers: Vec<String>,
    /// Whether this server's `initialize` response asked to be told about
    /// workspace-folder changes (T123f) — see
    /// `message::parse_workspace_folders_change_support`.
    workspace_folders_change_support: bool,
    /// Whether this server provides code lenses (`codeLensProvider`, T726)
    /// and resolves them lazily; background lens refreshes are only sent to
    /// servers that provide them.
    code_lens: LensSupport,
    /// The commands it runs via `workspace/executeCommand`
    /// (`executeCommandProvider.commands`).
    execute_commands: Vec<String>,
    /// Whether it offers per-document pull diagnostics
    /// (`diagnosticProvider`, T619).
    diagnostic_provider: bool,
    /// Per document, the `resultId` of its last pull-diagnostic report
    /// (T619), sent back as `previousResultId`.
    diagnostic_result_ids: HashMap<String, String>,
    /// Which file creations, renames and deletions it wants to hear about,
    /// before (`will*`) or after (`did*`) they happen (T623).
    file_ops: file_ops::FileOpCaps,
    /// File watchers it registered dynamically (T623), by registration id.
    watchers: HashMap<String, Vec<file_ops::Watcher>>,
    /// Whether `initialize` has completed and `initialized` been sent.
    ready: bool,
    /// Messages deferred until the server is `ready`.
    queue: Vec<Value>,
    /// When this server reached `ready`, used to tell a genuine crash-loop
    /// (many crashes in quick succession) from an isolated crash after a
    /// long healthy run — see [`MAX_RESTART_ATTEMPTS`].
    ready_since: Option<Instant>,
    /// The capabilities advertised at `initialize` (T732).
    capabilities: Vec<String>,
    /// In-flight `$/progress` tasks by token, oldest first (T732).
    progress: Vec<(String, ProgressTask)>,
}

impl Server {
    /// Hand a framed message to the writer thread (no readiness gate).
    ///
    /// Document sync sends the whole buffer on every change; writing it to the
    /// server's stdin directly from the event loop would block the UI thread
    /// once a stalled server fills the OS pipe buffer. Sending to the writer
    /// channel is non-blocking; a closed channel (writer gone) is ignored.
    fn write_now(&mut self, msg: &Value) {
        let _ = self.writer.send(frame::encode(msg));
    }

    /// Send `msg`, or queue it until `initialize` completes.
    fn send(&mut self, msg: Value) {
        if self.ready {
            self.write_now(&msg);
        } else {
            self.queue.push(msg);
        }
    }

    /// Allocate the next request id.
    fn alloc_id(&mut self) -> i64 {
        let id = self.next_id;
        #[expect(
            clippy::arithmetic_side_effects,
            reason = "RCA-EXC-2: one id per request sent to one server, so an i64 cannot overflow"
        )]
        {
            self.next_id += 1;
        }
        id
    }
}

/// The LSP client: configured servers, the ones currently running, and the latest
/// diagnostics per file.
pub struct Lsp {
    /// Master switch: when false the client reports itself inactive and starts no servers.
    enabled: bool,
    configs: Vec<ServerConfig>,
    /// Running servers keyed by language id.
    servers: HashMap<String, Server>,
    /// Every open workspace folder (T123f), in display order — the first is
    /// also sent as the deprecated single `rootUri` for servers that predate
    /// `workspaceFolders` (LSP 3.6). A single-root app just has one entry.
    folders: Vec<PathBuf>,
    /// Latest diagnostics keyed by canonical file path, then by the
    /// `language_id` of the server that published them (T123b): a second
    /// server handling the same file (e.g. a type-checker plus a separate
    /// linter, both configured for `.rs`) publishes independently of the
    /// first, so each server's own most recent report must be tracked
    /// separately rather than one clobbering the other's entry outright.
    diagnostics: HashMap<PathBuf, HashMap<String, Vec<Diagnostic>>>,
    /// The same reports as the servers sent them, keyed the same way, for a
    /// code-action request's context ([`Lsp::diagnostic_context`]).
    raw_diagnostics: HashMap<PathBuf, HashMap<String, Vec<Value>>>,
    /// Consecutive crash-respawn attempts per language, since it last
    /// survived [`STABLE_UPTIME`] without crashing again (T134 audit —
    /// crash recovery). Capped at [`MAX_RESTART_ATTEMPTS`] so a server that
    /// crashes in a tight loop (a bad command, a real bug) doesn't respawn
    /// forever — deliberately *not* reset on every `ready`, since a server
    /// that crashes shortly after each respawn (this cap's whole reason to
    /// exist) would otherwise reach `ready` every time and keep resetting
    /// its own budget, never actually hitting the cap.
    restart_attempts: HashMap<String, u32>,
    /// Recent stderr per language id (T576), shared with reader threads.
    logs: HashMap<String, LogBuf>,
    /// Edit-returning replies received by [`Lsp::poll`] and not yet taken by
    /// [`Lsp::take_edit_replies`] (T652).
    edit_replies: Vec<EditReply>,
    /// Each language's most recent error since it was last restarted (T732).
    last_errors: HashMap<String, ServerError>,
    /// Languages that failed to spawn or used up their respawn budget, and
    /// stay down until an explicit restart or a successful spawn (T732).
    failed: HashSet<String>,
    /// Debounced pull-diagnostic requests (T619): `(language, uri)` and when
    /// the pull is due, sent by [`Lsp::poll`].
    pull_due: HashMap<(String, String), Instant>,
    /// How many `will*Files` replies are still owed (T623).
    rename_waiting: usize,
}

/// How many times [`Lsp::poll`] auto-respawns a crashed server, consecutively
/// (without [`STABLE_UPTIME`] of healthy running in between), before giving
/// up on it until the next explicit `did_open`.
const MAX_RESTART_ATTEMPTS: u32 = 3;

/// How long a respawned server must stay `ready` without crashing again
/// before a further crash is treated as a fresh, isolated incident (its own
/// full [`MAX_RESTART_ATTEMPTS`] budget) rather than a continuation of the
/// same crash loop.
const STABLE_UPTIME: std::time::Duration = std::time::Duration::from_secs(30);

impl Lsp {
    /// Build a client from the persisted settings and every open workspace
    /// folder (T123f) — a single-root app passes a one-element slice.
    #[must_use]
    pub fn new(enabled: bool, configs: Vec<ServerConfig>, folders: &[PathBuf]) -> Self {
        Lsp {
            enabled,
            configs,
            servers: HashMap::new(),
            folders: folders.to_vec(),
            diagnostics: HashMap::new(),
            raw_diagnostics: HashMap::new(),
            restart_attempts: HashMap::new(),
            logs: HashMap::new(),
            edit_replies: Vec::new(),
            last_errors: HashMap::new(),
            failed: HashSet::new(),
            pull_due: HashMap::new(),
            rename_waiting: 0,
        }
    }

    /// The (created on demand) stderr log for `lang`.
    fn log_for(&mut self, lang: &str) -> LogBuf {
        Arc::clone(self.logs.entry(lang.to_string()).or_default())
    }

    /// The recent stderr of every server configured for `path`, each under a
    /// `== language (command) ==` heading (T576). Empty when none is
    /// configured; a configured server that printed nothing shows just its
    /// heading.
    #[must_use]
    pub fn server_log(&self, path: &Path) -> String {
        let mut out = String::new();
        for config in self.configs_for(path) {
            let _ = writeln!(
                out,
                "== {} ({}) ==",
                config.language_id,
                config.command.join(" ")
            );
            if let Some(log) = self.logs.get(&config.language_id) {
                let q = log
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                for line in q.iter() {
                    out.push_str(line);
                    out.push('\n');
                }
            }
        }
        out
    }

    /// Restart every server configured for `path` (T576): shut it down, drop
    /// the diagnostics it published, reset its crash budget and spawn a fresh
    /// one. Returns the files that were open on the old servers, so the host
    /// can replay `didOpen` with their real content (as for a crash respawn
    /// — see [`LspEvent::ServerRestarted`]).
    pub fn restart(&mut self, path: &Path) -> Vec<PathBuf> {
        let mut reopen = Vec::new();
        for config in self.configs_for(path) {
            reopen.extend(self.restart_config(&config));
        }
        reopen.sort();
        reopen.dedup();
        reopen
    }

    /// Restart the server configured as `language_id` (T732, the LSP Status
    /// panel's restart), exactly as [`Lsp::restart`] does for one file's
    /// servers. Returns the files that were open on the old server; empty
    /// (and nothing happens) when no server is configured under that id.
    pub fn restart_language(&mut self, language_id: &str) -> Vec<PathBuf> {
        let Some(config) = self
            .configs
            .iter()
            .find(|c| c.language_id == language_id)
            .cloned()
        else {
            return Vec::new();
        };
        let mut reopen = self.restart_config(&config);
        reopen.sort();
        reopen.dedup();
        reopen
    }

    /// Shut down `config`'s server (if running), forget its diagnostics,
    /// error and crash budget, and spawn a fresh one. Returns the files that
    /// were open on the old server.
    fn restart_config(&mut self, config: &ServerConfig) -> Vec<PathBuf> {
        let mut reopen = Vec::new();
        {
            let lang = config.language_id.clone();
            if let Some(mut server) = self.servers.remove(&lang) {
                reopen.extend(server.docs.keys().map(|uri| uri_to_path(uri)));
                server.write_now(&message::request(server.next_id, "shutdown", &Value::Null));
                server.write_now(&message::notification("exit", &Value::Null));
                let _ = server.child.kill();
                let _ = server.child.wait();
            }
            let log = self.log_for(&lang);
            log_push(&log, "--- restarted ---".to_string());
            for per_lang in self.raw_diagnostics.values_mut() {
                per_lang.remove(&config.language_id);
            }
            self.raw_diagnostics.retain(|_, m| !m.is_empty());
            for per_lang in self.diagnostics.values_mut() {
                per_lang.remove(&lang);
            }
            self.diagnostics.retain(|_, m| !m.is_empty());
            self.pull_due.retain(|(l, _), _| *l != lang);
            self.restart_attempts.remove(&lang);
            self.last_errors.remove(&lang);
            self.failed.remove(&lang);
            let _ = self.ensure_server(config);
        }
        reopen
    }

    /// Every open workspace folder as `(uri, name)` pairs, in order, for
    /// `initialize`/`didChangeWorkspaceFolders` params (T123f). `name` is the
    /// folder's own last path component (falling back to the full path for a
    /// filesystem root, which has none).
    fn folder_pairs(&self) -> Vec<(String, String)> {
        self.folders
            .iter()
            .map(|f| (path_to_uri(f), folder_name(f)))
            .collect()
    }

    /// Add `path` as a new workspace folder (T123f) — e.g. the "add folder to
    /// workspace" action. A no-op if it's already one. Notifies every running
    /// server whose own `initialize` response asked to hear about workspace-
    /// folder changes (`workspace/didChangeWorkspaceFolders`); a server
    /// spawned *after* this call already gets the full, current folder list
    /// in its own `initialize`, so it needs no separate notification.
    pub fn add_workspace_folder(&mut self, path: &Path) {
        if self.folders.iter().any(|f| f == path) {
            return;
        }
        self.folders.push(path.to_path_buf());
        let added = [(path_to_uri(path), folder_name(path))];
        for server in self.servers.values_mut() {
            if server.workspace_folders_change_support {
                server.send(message::notification(
                    "workspace/didChangeWorkspaceFolders",
                    &message::did_change_workspace_folders_params(&added, &[]),
                ));
            }
        }
    }

    /// Whether LSP is on and at least one server is configured.
    #[must_use]
    pub fn is_active(&self) -> bool {
        self.enabled && !self.configs.is_empty()
    }

    /// Every config handling `path` (matched by extension) — more than one
    /// server can be configured for the same extension (T123b: e.g. a
    /// type-checker LSP and a separate linter LSP, both watching `.rs`),
    /// and every one of them should see the document and be askable.
    /// Add server configs (built-in servers, once a workspace is trusted)
    /// without touching the servers already running. A config for a
    /// language id already configured is skipped.
    pub fn add_configs(&mut self, more: Vec<ServerConfig>) {
        for config in more {
            if !self
                .configs
                .iter()
                .any(|c| c.language_id == config.language_id)
            {
                self.configs.push(config);
            }
        }
    }

    fn configs_for(&self, path: &Path) -> Vec<ServerConfig> {
        let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
            return Vec::new();
        };
        let ext = ext.to_ascii_lowercase();
        self.configs
            .iter()
            .filter(|c| c.extensions.iter().any(|e| e.eq_ignore_ascii_case(&ext)))
            .cloned()
            .collect()
    }

    /// The first matching config handling `path`, if any — for the few
    /// requests that must target one specific server rather than fan out
    /// (see [`Lsp::configs_for`]'s doc and `spec/index.md`'s "Known gaps").
    fn config_for(&self, path: &Path) -> Option<ServerConfig> {
        self.configs_for(path).into_iter().next()
    }

    /// The position encoding for `path`'s server (UTF-16 if none / not
    /// ready). When more than one server handles `path`, this is the first
    /// matching one's encoding — a documented limitation (`spec/index.md`
    /// "Known gaps"): two servers disagreeing on encoding for the same file
    /// is not handled per-server throughout the position-translation call
    /// sites.
    #[must_use]
    pub fn encoding_for(&self, path: &Path) -> Encoding {
        self.config_for(path)
            .and_then(|c| self.servers.get(&c.language_id))
            .map_or(Encoding::Utf16, |s| s.encoding)
    }

    /// Whether a server handles `path` (so the host should prefer LSP features).
    #[must_use]
    pub fn handles(&self, path: &Path) -> bool {
        self.enabled && self.config_for(path).is_some()
    }

    /// Whether `path`'s server can answer in full yet (T924): starting,
    /// busy with `$/progress` work, failed, or ready. Uses the first server
    /// handling `path`, as [`Lsp::encoding_for`] does.
    ///
    /// # Examples
    /// ```
    /// use std::path::{Path, PathBuf};
    /// use vix_lsp::{Lsp, Readiness};
    /// let lsp = Lsp::new(false, Vec::new(), &[PathBuf::from("/")]);
    /// assert_eq!(lsp.readiness(Path::new("/a.rs")), Readiness::NoServer);
    /// ```
    #[must_use]
    pub fn readiness(&self, path: &Path) -> Readiness {
        if !self.enabled {
            return Readiness::NoServer;
        }
        let Some(config) = self.config_for(path) else {
            return Readiness::NoServer;
        };
        let language_id = config.language_id;
        match self.servers.get(&language_id) {
            Some(s) if !s.ready => Readiness::Starting { language_id },
            Some(s) => match s.progress.last() {
                Some((_, task)) => Readiness::Busy {
                    language_id,
                    progress: task.line(),
                },
                None => Readiness::Ready,
            },
            None if self.failed.contains(&language_id) => Readiness::Failed { language_id },
            None => Readiness::Starting { language_id },
        }
    }

    /// Diagnostics for `path` from every server handling it, merged
    /// (T123b — each server's own report is tracked separately internally,
    /// so a second server can no longer silently clobber the first's).
    #[must_use]
    pub fn diagnostics_for(&self, path: &Path) -> Vec<Diagnostic> {
        let key = canonical(path);
        self.diagnostics
            .get(&key)
            .map_or_default(|by_server| by_server.values().flatten().cloned().collect())
    }

    /// Every file's diagnostics (path, merged list across every server
    /// handling it), for the diagnostics panel. Files with no current
    /// diagnostics are skipped.
    pub fn all_diagnostics(&self) -> impl Iterator<Item = (&PathBuf, Vec<Diagnostic>)> {
        self.diagnostics.iter().filter_map(|(path, by_server)| {
            let merged: Vec<Diagnostic> = by_server.values().flatten().cloned().collect();
            (!merged.is_empty()).then_some((path, merged))
        })
    }

    /// Total diagnostic count across all files and servers (for the status bar).
    #[must_use]
    pub fn diagnostic_count(&self) -> usize {
        self.diagnostics
            .values()
            .flat_map(HashMap::values)
            .map(Vec::len)
            .fold(0, |total, n| add_or(total, n, usize::MAX))
    }

    /// Record `diags` as `lang`'s current diagnostics for `path` (T123b):
    /// an empty report clears just that server's entry, not the whole
    /// path, so a second server's diagnostics for the same file survive.
    /// `raw` is the report's diagnostics as the server sent them.
    fn set_diagnostics(
        &mut self,
        lang: &str,
        path: &Path,
        diags: Vec<Diagnostic>,
        raw: Vec<Value>,
    ) {
        let by_server = self.diagnostics.entry(path.to_path_buf()).or_default();
        if diags.is_empty() {
            by_server.remove(lang);
        } else {
            by_server.insert(lang.to_string(), diags);
        }
        if by_server.is_empty() {
            self.diagnostics.remove(path);
        }
        let raw_by_server = self.raw_diagnostics.entry(path.to_path_buf()).or_default();
        if raw.is_empty() {
            raw_by_server.remove(lang);
        } else {
            raw_by_server.insert(lang.to_string(), raw);
        }
        if raw_by_server.is_empty() {
            self.raw_diagnostics.remove(path);
        }
    }

    /// The diagnostics the servers sent for `path` whose range touches the
    /// 0-based lines `first..=last`, exactly as sent (`code`, `source`,
    /// `data`, `tags` and all), for a `textDocument/codeAction` request's
    /// context. A server matches the diagnostics it is asked about against
    /// its own, so one rebuilt with fields missing finds no fix: gopls offered
    /// none and rust-analyzer's rustc fixes need `data` (T902).
    #[must_use]
    pub fn diagnostic_context(&self, path: &Path, first: u32, last: u32) -> Vec<Value> {
        let line = |d: &Value, end: &str| {
            d.get("range")
                .and_then(|r| r.get(end))
                .and_then(|p| p.get("line"))
                .and_then(Value::as_u64)
        };
        self.raw_diagnostics
            .get(&canonical(path))
            .map_or_default(|by_server| {
                by_server
                    .values()
                    .flatten()
                    .filter(|d| {
                        line(d, "start").is_some_and(|s| s <= u64::from(last))
                            && line(d, "end").is_some_and(|e| e >= u64::from(first))
                    })
                    .cloned()
                    .collect()
            })
    }

    /// Whether any server is still starting up or has a request in flight, so the
    /// event loop should tick faster to deliver the response promptly.
    #[must_use]
    pub fn busy(&self) -> bool {
        !self.pull_due.is_empty()
            || self
                .servers
                .values()
                .any(|s| !s.ready || !s.pending.is_empty())
    }

    /// Launch (if needed) and return the server for `lang`, or `None` if it could
    /// not be spawned.
    fn ensure_server(&mut self, config: &ServerConfig) -> Option<&mut Server> {
        if !self.servers.contains_key(&config.language_id) {
            let log = self.log_for(&config.language_id);
            let Some(server) = spawn(config, &self.folder_pairs(), &log) else {
                self.mark_failed(&config.language_id, ServerError::SpawnFailed);
                return None;
            };
            self.failed.remove(&config.language_id);
            self.servers.insert(config.language_id.clone(), server);
        }
        self.servers.get_mut(&config.language_id)
    }

    /// Notify every server handling `path` that it opened, with its current
    /// `text` (T123b: fans out to all of them, not just the first).
    pub fn did_open(&mut self, path: &Path, text: &str) {
        if !self.enabled {
            return;
        }
        let uri = path_to_uri(path);
        for config in self.configs_for(path) {
            let lang = config.language_id.clone();
            let Some(server) = self.ensure_server(&config) else {
                continue;
            };
            if server.docs.contains_key(&uri) {
                continue; // already open
            }
            server.docs.insert(uri.clone(), 1);
            server.texts.insert(uri.clone(), text.to_string());
            server.semantic_results.remove(&uri);
            server.send(message::notification(
                "textDocument/didOpen",
                &message::did_open_params(&uri, document_language_id(&lang), 1, text),
            ));
            // T619: a server still starting is pulled once `initialize`
            // says whether it offers pull diagnostics.
            if server.ready && server.diagnostic_provider {
                self.pull_diagnostics(&lang, &uri);
            }
        }
    }

    /// Notify every server handling `path` that its buffer is now `text`
    /// (T123b: fans out to all of them). Nothing is sent when the text equals
    /// what the server last received.
    ///
    /// A server that negotiated incremental sync (T615) is sent one ranged
    /// change: the text it last received diffed against `text`
    /// ([`vix_lsp_core::sync::diff`]), in its own position encoding. Any
    /// other server, and every server still starting up (its encoding and
    /// sync kind are not known until `initialize` answers), gets the full
    /// text.
    pub fn did_change(&mut self, path: &Path, text: &str) {
        if !self.enabled {
            return;
        }
        let uri = path_to_uri(path);
        for config in self.configs_for(path) {
            let Some(server) = self.servers.get_mut(&config.language_id) else {
                continue;
            };
            let Some(&version) = server.docs.get(&uri) else {
                continue;
            };
            let previous = server.texts.get(&uri).map(String::as_str);
            if previous == Some(text) {
                continue;
            }
            #[expect(
                clippy::arithmetic_side_effects,
                reason = "RCA-EXC-2: a document version counts its edits in one session, far below the top of its type"
            )]
            let v = version + 1;
            let params = match previous {
                Some(old) if server.ready && server.sync == SyncKind::Incremental => {
                    let changes: Vec<_> =
                        sync::diff(old, text, server.encoding).into_iter().collect();
                    message::did_change_incremental_params(&uri, v, &changes)
                }
                _ => message::did_change_full_params(&uri, v, text),
            };
            server.docs.insert(uri.clone(), v);
            server.texts.insert(uri.clone(), text.to_string());
            server.send(message::notification("textDocument/didChange", &params));
            if server.ready && server.diagnostic_provider {
                self.schedule_pull(&config.language_id, &uri);
            }
        }
    }

    /// Notify every server handling `path` that it closed (T123b: fans out).
    pub fn did_close(&mut self, path: &Path) {
        if !self.enabled {
            return;
        }
        let uri = path_to_uri(path);
        for config in self.configs_for(path) {
            if let Some(server) = self.servers.get_mut(&config.language_id)
                && server.docs.remove(&uri).is_some()
            {
                server.texts.remove(&uri);
                server.semantic_results.remove(&uri);
                server.diagnostic_result_ids.remove(&uri);
                server.send(message::notification(
                    "textDocument/didClose",
                    &message::did_close_params(&uri),
                ));
                self.pull_due
                    .remove(&(config.language_id.clone(), uri.clone()));
            }
        }
    }

    /// Send a feature request for `path` at `(line, character)` to every
    /// server handling it (T123b: fans out — e.g. two servers both asked for
    /// hover text produce two `LspEvent::Hover`s, one per response, as they
    /// arrive). Each response arrives later via [`Lsp::poll`] as the
    /// matching [`LspEvent`].
    fn request(&mut self, path: &Path, method: &str, line: u32, character: u32, kind: Pending) {
        let uri = path_to_uri(path);
        for config in self.configs_for(path) {
            let Some(server) = self.servers.get_mut(&config.language_id) else {
                continue;
            };
            if !server.docs.contains_key(&uri) {
                continue; // only query open documents
            }
            let id = server.alloc_id();
            server.pending.insert(id, kind);
            server.send(message::request(
                id,
                method,
                &message::position_params(&uri, line, character),
            ));
        }
    }

    /// Request hover info at `(line, character)`.
    pub fn request_hover(&mut self, path: &Path, line: u32, character: u32) {
        self.request(path, "textDocument/hover", line, character, Pending::Hover);
    }

    /// Request the definition location at `(line, character)`.
    pub fn request_definition(&mut self, path: &Path, line: u32, character: u32) {
        self.request(
            path,
            "textDocument/definition",
            line,
            character,
            Pending::Definition,
        );
    }

    /// Request completion candidates at `(line, character)` — an explicit
    /// invocation (`triggerKind` 1).
    pub fn request_completion(&mut self, path: &Path, line: u32, character: u32) {
        self.request_completion_with(path, line, character, None, false);
    }

    /// Request completion candidates at `(line, character)` with a
    /// `CompletionContext` (T612): `trigger` is the trigger character just
    /// typed, `for_incomplete` re-requests a list the server marked
    /// `isIncomplete`. See `message::completion_params`.
    pub fn request_completion_with(
        &mut self,
        path: &Path,
        line: u32,
        character: u32,
        trigger: Option<char>,
        for_incomplete: bool,
    ) {
        self.send_request(
            path,
            "textDocument/completion",
            Pending::Completion,
            |uri| message::completion_params(uri, line, character, trigger, for_incomplete),
        );
    }

    /// Whether `ch` is a completion trigger character for any server
    /// handling `path` (T612) — the union of every matching server's
    /// `initialize`-time `triggerCharacters`.
    #[must_use]
    pub fn is_completion_trigger(&self, path: &Path, ch: char) -> bool {
        self.enabled
            && self.configs_for(path).iter().any(|c| {
                self.servers.get(&c.language_id).is_some_and(|s| {
                    s.completion_triggers
                        .iter()
                        .any(|t| t.chars().eq(std::iter::once(ch)))
                })
            })
    }

    /// Whether `ch` is an on-type formatting trigger character for any
    /// server handling `path` (T624) — the union of every matching server's
    /// `documentOnTypeFormattingProvider` characters.
    #[must_use]
    pub fn is_on_type_trigger(&self, path: &Path, ch: char) -> bool {
        self.enabled
            && self.configs_for(path).iter().any(|c| {
                self.servers.get(&c.language_id).is_some_and(|s| {
                    s.on_type_triggers
                        .iter()
                        .any(|t| t.chars().eq(std::iter::once(ch)))
                })
            })
    }

    /// Request on-type formatting after `ch` was typed, the caret now at
    /// `(line, character)` (T624). The reply arrives as an
    /// [`EditReplyKind::Edits`] like a formatting reply, and is dropped as
    /// stale if the document moves on first. Only servers that listed `ch`
    /// as a trigger are asked.
    pub fn request_on_type_formatting(
        &mut self,
        path: &Path,
        line: u32,
        character: u32,
        ch: char,
        tab_size: u32,
    ) {
        let uri = path_to_uri(path);
        for config in self.configs_for(path) {
            let Some(server) = self.servers.get_mut(&config.language_id) else {
                continue;
            };
            let Some(&version) = server.docs.get(&uri) else {
                continue;
            };
            if !server
                .on_type_triggers
                .iter()
                .any(|t| t.chars().eq(std::iter::once(ch)))
            {
                continue;
            }
            let id = server.alloc_id();
            server.pending.insert(id, Pending::Formatting);
            server.targets.insert(
                id,
                Target {
                    path: path.to_path_buf(),
                    uri: uri.clone(),
                    version,
                },
            );
            let params = message::on_type_formatting_params(&uri, line, character, ch, tab_size);
            server.send(message::request(
                id,
                "textDocument/onTypeFormatting",
                &params,
            ));
        }
    }

    /// Request the implementation location(s) at `(line, character)` (jumps to
    /// the first, like definition).
    pub fn request_implementation(&mut self, path: &Path, line: u32, character: u32) {
        self.request(
            path,
            "textDocument/implementation",
            line,
            character,
            Pending::Definition,
        );
    }

    /// Request the type-definition location at `(line, character)`.
    pub fn request_type_definition(&mut self, path: &Path, line: u32, character: u32) {
        self.request(
            path,
            "textDocument/typeDefinition",
            line,
            character,
            Pending::Definition,
        );
    }

    /// Request the declaration location at `(line, character)` (jumps like
    /// definition).
    pub fn request_declaration(&mut self, path: &Path, line: u32, character: u32) {
        self.request(
            path,
            "textDocument/declaration",
            line,
            character,
            Pending::Definition,
        );
    }

    /// Step 1 of call hierarchy: prepare the symbol at `(line, character)`. The
    /// response (`LspEvent::CallHierarchyPrepared`) carries the item to query.
    pub fn request_prepare_call_hierarchy(&mut self, path: &Path, line: u32, character: u32) {
        self.request(
            path,
            "textDocument/prepareCallHierarchy",
            line,
            character,
            Pending::PrepareCallHierarchy,
        );
    }

    /// Request all references to the symbol at `(line, character)`, from
    /// every server handling `path` (T123b: fans out).
    pub fn request_references(&mut self, path: &Path, line: u32, character: u32) {
        let uri = path_to_uri(path);
        for config in self.configs_for(path) {
            let Some(server) = self.servers.get_mut(&config.language_id) else {
                continue;
            };
            if !server.docs.contains_key(&uri) {
                continue;
            }
            let id = server.alloc_id();
            server.pending.insert(id, Pending::References);
            server.send(message::request(
                id,
                "textDocument/references",
                &message::reference_params(&uri, line, character, true),
            ));
        }
    }

    /// Request the document symbols (outline) for `path`.
    pub fn request_document_symbols(&mut self, path: &Path) {
        self.send_request(
            path,
            "textDocument/documentSymbol",
            Pending::DocumentSymbols,
            message::text_document_params,
        );
    }

    /// Request workspace symbols matching `query` (sent to `path`'s server).
    pub fn request_workspace_symbols(&mut self, path: &Path, query: &str) {
        self.send_request(
            path,
            "workspace/symbol",
            Pending::WorkspaceSymbols,
            |_uri| message::workspace_symbol_params(query),
        );
    }

    /// Request signature help at `(line, character)`.
    pub fn request_signature_help(&mut self, path: &Path, line: u32, character: u32) {
        self.request(
            path,
            "textDocument/signatureHelp",
            line,
            character,
            Pending::SignatureHelp,
        );
    }

    /// Request the selection ranges (expand/shrink chain) at `(line, character)`.
    pub fn request_selection_range(&mut self, path: &Path, line: u32, character: u32) {
        self.send_request(
            path,
            "textDocument/selectionRange",
            Pending::SelectionRange,
            |uri| message::selection_range_params(uri, line, character),
        );
    }

    /// Request the occurrences of the symbol at `(line, character)` to highlight.
    pub fn request_document_highlight(&mut self, path: &Path, line: u32, character: u32) {
        self.request(
            path,
            "textDocument/documentHighlight",
            line,
            character,
            Pending::DocumentHighlight,
        );
    }

    /// Request the code lenses for `path`.
    pub fn request_code_lens(&mut self, path: &Path) {
        self.send_request(path, "textDocument/codeLens", Pending::CodeLens, |uri| {
            message::text_document_params(uri)
        });
    }

    /// Ask every server handling `path` that provides code lenses for them
    /// again, in the background (T726): each reply arrives as
    /// [`LspEvent::CodeLensUpdate`] naming `path`; an error reply is silent
    /// (lenses are ambient, like semantic tokens). Returns whether any request
    /// was sent (no server, not open yet or no lens support: `false`).
    pub fn refresh_code_lens(&mut self, path: &Path) -> bool {
        let uri = path_to_uri(path);
        let mut sent = false;
        for config in self.configs_for(path) {
            let Some(server) = self.servers.get_mut(&config.language_id) else {
                continue;
            };
            let Some(&version) = server.docs.get(&uri) else {
                continue;
            };
            // Before `initialize` finishes the capability is unknown; ask
            // anyway (queued) -- an unsupported request fails silently.
            if server.ready && server.code_lens == LensSupport::None {
                continue;
            }
            let id = server.alloc_id();
            server.pending.insert(id, Pending::CodeLensAuto);
            server.targets.insert(
                id,
                Target {
                    path: path.to_path_buf(),
                    uri: uri.clone(),
                    version,
                },
            );
            server.send(message::request(
                id,
                "textDocument/codeLens",
                &message::text_document_params(&uri),
            ));
            sent = true;
        }
        sent
    }

    /// Ask every server handling `path` that offers `colorProvider` or
    /// `documentLinkProvider` for its colors and links (T621); the replies
    /// arrive as [`LspEvent::DocumentColors`] and [`LspEvent::DocumentLinks`].
    /// Errors are silent. Returns whether any request was sent (no server,
    /// document not open yet, or no such capability: `false`).
    pub fn refresh_document_extras(&mut self, path: &Path) -> bool {
        let uri = path_to_uri(path);
        let mut sent = false;
        for config in self.configs_for(path) {
            let Some(server) = self.servers.get_mut(&config.language_id) else {
                continue;
            };
            let Some(&version) = server.docs.get(&uri) else {
                continue;
            };
            // Before `initialize` finishes the capabilities are unknown, so
            // nothing is asked (the host retries).
            if !server.ready {
                continue;
            }
            for (cap, kind, method) in [
                (
                    "color",
                    Pending::DocumentColor,
                    "textDocument/documentColor",
                ),
                (
                    "documentLink",
                    Pending::DocumentLink,
                    "textDocument/documentLink",
                ),
            ] {
                if !server.capabilities.iter().any(|n| n == cap) {
                    continue;
                }
                let id = server.alloc_id();
                server.pending.insert(id, kind);
                server.targets.insert(
                    id,
                    Target {
                        path: path.to_path_buf(),
                        uri: uri.clone(),
                        version,
                    },
                );
                server.send(message::request(
                    id,
                    method,
                    &message::text_document_params(&uri),
                ));
                sent = true;
            }
        }
        sent
    }

    /// Ask the first server handling `path` that offers `colorProvider` for the
    /// ways to write `color` (T621, `textDocument/colorPresentation`); the
    /// reply arrives as [`LspEvent::ColorPresentations`]. Returns whether a
    /// request was sent (no server, document not open, or no such capability:
    /// `false`).
    pub fn request_color_presentation(
        &mut self,
        path: &Path,
        color: &vix_lsp_core::document_extras::DocColor,
    ) -> bool {
        let uri = path_to_uri(path);
        for config in self.configs_for(path) {
            let Some(server) = self.servers.get_mut(&config.language_id) else {
                continue;
            };
            let Some(&version) = server.docs.get(&uri) else {
                continue;
            };
            if !server.ready || !server.capabilities.iter().any(|n| n == "color") {
                continue;
            }
            let id = server.alloc_id();
            server.pending.insert(id, Pending::ColorPresentation);
            server.targets.insert(
                id,
                Target {
                    path: path.to_path_buf(),
                    uri: uri.clone(),
                    version,
                },
            );
            server.send(message::request(
                id,
                "textDocument/colorPresentation",
                &vix_lsp_core::document_extras::color_presentation_params(&uri, color),
            ));
            return true;
        }
        false
    }

    /// Whether a server handling `path` resolves code lenses lazily
    /// (`codeLens/resolve`, T726).
    #[must_use]
    pub fn resolves_code_lens(&self, path: &Path) -> bool {
        self.configs_for(path).iter().any(|c| {
            self.servers
                .get(&c.language_id)
                .is_some_and(|s| s.code_lens == LensSupport::Resolve)
        })
    }

    /// Resolve one unresolved code lens of `path` (`codeLens/resolve`, T726),
    /// sent to the first server handling `path` that resolves lenses; the
    /// reply arrives as [`LspEvent::CodeLensResolved`]. Like
    /// [`Lsp::execute_command`] this targets one server: nothing records which
    /// server sent the lens. Returns whether a request was sent.
    pub fn resolve_code_lens(&mut self, path: &Path, lens: &Value) -> bool {
        let uri = path_to_uri(path);
        for config in self.configs_for(path) {
            let Some(server) = self.servers.get_mut(&config.language_id) else {
                continue;
            };
            if server.code_lens != LensSupport::Resolve {
                continue;
            }
            let Some(&version) = server.docs.get(&uri) else {
                continue;
            };
            let id = server.alloc_id();
            server.pending.insert(id, Pending::CodeLensResolve);
            server.targets.insert(
                id,
                Target {
                    path: path.to_path_buf(),
                    uri,
                    version,
                },
            );
            server.send(message::request(id, "codeLens/resolve", lens));
            return true;
        }
        false
    }

    /// Answer a server's `workspace/applyEdit` request (T819) with the real
    /// outcome: `applied` is `true` only when every file was changed, and
    /// `failure_reason` (sent as `failureReason`) names what was skipped or
    /// left changed. Does nothing when that server is gone.
    pub fn answer_apply_edit(
        &mut self,
        ticket: &ApplyEditTicket,
        applied: bool,
        failure_reason: Option<&str>,
    ) {
        let Some(server) = self.servers.get_mut(&ticket.lang) else {
            return;
        };
        let result = match failure_reason {
            Some(reason) => json!({ "applied": applied, "failureReason": reason }),
            None => json!({ "applied": applied }),
        };
        server.write_now(&json!({ "jsonrpc": "2.0", "id": ticket.id, "result": result }));
    }

    /// Whether a server handling `path` advertised `command` in its
    /// `executeCommandProvider.commands` (T726), i.e. runs it via
    /// [`Lsp::execute_command`]. A lens whose command no server advertises is
    /// a client-side command the host must map or refuse.
    #[must_use]
    pub fn executes_command(&self, path: &Path, command: &str) -> bool {
        self.configs_for(path).iter().any(|c| {
            self.servers
                .get(&c.language_id)
                .is_some_and(|s| s.execute_commands.iter().any(|x| x == command))
        })
    }

    /// Execute a server command (`workspace/executeCommand`); the response is
    /// ignored (edits arrive via a server `workspace/applyEdit` request).
    ///
    /// Deliberately **not** fanned out across every server handling `path`
    /// (T123b's scope cut, `spec/index.md` "Known gaps"): `command` names
    /// one specific server's own command (usually from a code action or
    /// code lens that server attached), and nothing here tracks which
    /// server that was — sending it to every matching server would mean
    /// asking servers that never advertised that command to run it.
    /// Targets the first matching config, same as before T123b.
    pub fn execute_command(&mut self, path: &Path, command: &str, arguments: &Value) {
        let Some(config) = self.config_for(path) else {
            return;
        };
        let Some(server) = self.servers.get_mut(&config.language_id) else {
            return;
        };
        let id = server.alloc_id();
        server.send(message::request(
            id,
            "workspace/executeCommand",
            &message::execute_command_params(command, arguments),
        ));
    }

    /// Request the linked-editing ranges at `(line, character)`.
    pub fn request_linked_editing(&mut self, path: &Path, line: u32, character: u32) {
        self.send_targeted(
            path,
            "textDocument/linkedEditingRange",
            Pending::LinkedEditing,
            |uri| message::position_params(uri, line, character),
        );
    }

    /// Request inlay hints covering `[start, end)` of `path`.
    pub fn request_inlay_hint(&mut self, path: &Path, start: (u32, u32), end: (u32, u32)) {
        self.send_request(path, "textDocument/inlayHint", Pending::InlayHint, |uri| {
            message::inlay_hint_params(uri, start, end)
        });
    }

    /// Whether a ready server handling `path` advertises
    /// `inlineCompletionProvider` (T618).
    #[must_use]
    pub fn supports_inline_completion(&self, path: &Path) -> bool {
        self.enabled
            && self.configs_for(path).iter().any(|c| {
                self.servers.get(&c.language_id).is_some_and(|s| {
                    s.ready && s.capabilities.iter().any(|n| n == "inlineCompletion")
                })
            })
    }

    /// Ask the ready servers handling `path` that advertise
    /// `inlineCompletionProvider` for ghost-text suggestions at
    /// `(line, character)` (T618). `automatic` marks a request made on an
    /// idle pause rather than by the user. The reply arrives from
    /// [`Lsp::poll`] as [`LspEvent::InlineCompletion`] unless the document
    /// changed meanwhile.
    pub fn request_inline_completion(
        &mut self,
        path: &Path,
        line: u32,
        character: u32,
        automatic: bool,
    ) {
        let uri = path_to_uri(path);
        for config in self.configs_for(path) {
            let Some(server) = self.servers.get_mut(&config.language_id) else {
                continue;
            };
            let Some(&version) = server.docs.get(&uri) else {
                continue;
            };
            if !server.ready || !server.capabilities.iter().any(|n| n == "inlineCompletion") {
                continue;
            }
            let id = server.alloc_id();
            server.pending.insert(id, Pending::InlineCompletion);
            server.targets.insert(
                id,
                Target {
                    path: path.to_path_buf(),
                    uri: uri.clone(),
                    version,
                },
            );
            server.send(message::request(
                id,
                "textDocument/inlineCompletion",
                &vix_lsp_core::inline_completion::params(&uri, line, character, automatic),
            ));
        }
    }

    /// Request the foldable line ranges for `path`.
    pub fn request_folding_range(&mut self, path: &Path) {
        self.send_request(
            path,
            "textDocument/foldingRange",
            Pending::FoldingRange,
            message::text_document_params,
        );
    }

    /// Resolve fuller detail/documentation for a completion item (sent to
    /// `path`'s server). `data` is the opaque payload the server round-trips.
    ///
    /// Deliberately **not** fanned out across every server handling `path`
    /// (T123b's scope cut, `spec/index.md` "Known gaps"): the item being
    /// resolved came from one specific server's completion response (from
    /// `request_completion`, which *does* fan out), and nothing here tracks
    /// which one — sending `data` to every matching server would mean
    /// asking servers that never proposed this item to resolve it. Targets
    /// the first matching config, same as before T123b; correct when only
    /// one server handles `path` (still the common case).
    pub fn request_completion_resolve(&mut self, path: &Path, label: &str, data: Option<&Value>) {
        let Some(config) = self.config_for(path) else {
            return;
        };
        let Some(server) = self.servers.get_mut(&config.language_id) else {
            return;
        };
        let id = server.alloc_id();
        server.pending.insert(id, Pending::CompletionResolve);
        server.send(message::request(
            id,
            "completionItem/resolve",
            &message::completion_resolve_params(label, data),
        ));
    }

    /// Request a rename of the symbol at `(line, character)` to `new_name`.
    pub fn request_rename(&mut self, path: &Path, line: u32, character: u32, new_name: &str) {
        self.send_request(path, "textDocument/rename", Pending::Rename, |uri| {
            message::rename_params(uri, line, character, new_name)
        });
    }

    /// Ask whether `(line, character)` can be renamed at all, and for a
    /// server-supplied placeholder to seed the rename prompt with (T134
    /// audit) — send before [`Lsp::request_rename`], not instead of it; the
    /// [`LspEvent::RenamePrepared`] response tells the host whether to open
    /// the prompt, and with what.
    pub fn request_prepare_rename(&mut self, path: &Path, line: u32, character: u32) {
        self.send_request(
            path,
            "textDocument/prepareRename",
            Pending::PrepareRename,
            |uri| message::position_params(uri, line, character),
        );
    }

    /// The `files` of a file-operation message for `items`, as URIs.
    fn file_op_files(items: &[&FileOpItem]) -> Vec<(String, Option<String>)> {
        items
            .iter()
            .map(|i| (path_to_uri(&i.path), i.new_path.as_deref().map(path_to_uri)))
            .collect()
    }

    /// Ask every running server that wants it for the edits the file
    /// operations in `groups` imply (T623, `workspace/willCreateFiles`,
    /// `willRenameFiles`, `willDeleteFiles`). Each server is sent, per
    /// operation, only the items its registered filters match (files and
    /// folders alike). Returns whether any request was sent; if so, one
    /// [`LspEvent::WillFileOperations`] per request follows, the last carrying
    /// `last: true`. The host applies the edits and only then performs the
    /// operations, then calls [`Lsp::did_file_operations`].
    pub fn will_file_operations(&mut self, groups: &[(FileOp, Vec<FileOpItem>)]) -> bool {
        let roots = with_real_roots(&self.folders);
        let mut sent = 0;
        for (op, items) in groups {
            for server in self.servers.values_mut() {
                if !server.ready {
                    continue;
                }
                let wanted = server.file_ops.wanted(*op, true, items, &roots);
                if wanted.is_empty() {
                    continue;
                }
                let params = file_ops::file_operation_params(&Self::file_op_files(&wanted));
                let id = server.alloc_id();
                server.pending.insert(id, Pending::WillFileOperations);
                server.send(message::request(id, op.will_method(), &params));
                #[expect(
                    clippy::arithmetic_side_effects,
                    reason = "RCA-EXC-2: sent counts the servers asked, at most the configured servers"
                )]
                {
                    sent += 1;
                }
            }
        }
        self.rename_waiting = sent;
        sent > 0
    }

    /// Tell every server that wants it the file operations in `groups`
    /// happened (T623, `workspace/didCreateFiles`, `didRenameFiles`,
    /// `didDeleteFiles`), filtered like [`Lsp::will_file_operations`]. Each
    /// file also counts as a watched-file create, delete (or both, for a
    /// rename) for servers that registered watchers. Returns those file
    /// changes, so the host can tell its own later directory scan not to report
    /// them again.
    pub fn did_file_operations(
        &mut self,
        groups: &[(FileOp, Vec<FileOpItem>)],
    ) -> Vec<(PathBuf, FileChangeType)> {
        let roots = with_real_roots(&self.folders);
        let mut changes = Vec::new();
        for (op, items) in groups {
            for server in self.servers.values_mut() {
                if !server.ready {
                    continue;
                }
                let wanted = server.file_ops.wanted(*op, false, items, &roots);
                if !wanted.is_empty() {
                    let params = file_ops::file_operation_params(&Self::file_op_files(&wanted));
                    server.send(message::notification(op.did_method(), &params));
                }
            }
            for item in items.iter().filter(|i| !i.is_dir) {
                match (op, &item.new_path) {
                    (FileOp::Create, _) => {
                        changes.push((item.path.clone(), FileChangeType::Created));
                    }
                    (FileOp::Delete, _) => {
                        changes.push((item.path.clone(), FileChangeType::Deleted));
                    }
                    (FileOp::Rename, new) => {
                        changes.push((item.path.clone(), FileChangeType::Deleted));
                        if let Some(new) = new {
                            changes.push((new.clone(), FileChangeType::Created));
                        }
                    }
                }
            }
        }
        self.did_change_watched_files(&changes);
        changes
    }

    /// [`Lsp::will_file_operations`] for one rename of `old` to `new`.
    pub fn will_rename_files(&mut self, old: &Path, new: &Path) -> bool {
        let item = FileOpItem::renamed(old, new, old.is_dir());
        self.will_file_operations(&[(FileOp::Rename, vec![item])])
    }

    /// [`Lsp::did_file_operations`] for one rename of `old` to `new`.
    pub fn did_rename_files(&mut self, old: &Path, new: &Path) {
        let item = FileOpItem::renamed(old, new, new.is_dir());
        self.did_file_operations(&[(FileOp::Rename, vec![item])]);
    }

    /// Whether any running server's registered file watchers cover `path`
    /// (T623), so a directory scan knows which files are worth remembering.
    #[must_use]
    pub fn watch_covers(&self, path: &Path) -> bool {
        self.servers
            .values()
            .flat_map(|s| s.watchers.values().flatten())
            .any(|w| w.covers(path, &self.folders))
    }

    /// Every running server's registered watchers and the workspace folders,
    /// as one owned value a watcher scan on a worker thread can match paths
    /// with (T830); it covers exactly what [`Lsp::watch_covers`] covers.
    #[must_use]
    pub fn watch_matcher(&self) -> file_ops::WatchMatcher {
        let watchers = self
            .servers
            .values()
            .flat_map(|s| s.watchers.values().flatten())
            .cloned()
            .collect();
        file_ops::WatchMatcher::new(watchers, self.folders.clone())
    }

    /// The workspace folders a recursive watcher scan walks (T623).
    #[must_use]
    pub fn watch_roots(&self) -> Vec<PathBuf> {
        self.folders.clone()
    }

    /// Forward file changes to every server whose registered watchers
    /// (`client/registerCapability`) match them (T623,
    /// `workspace/didChangeWatchedFiles`). A server that registered nothing
    /// is sent nothing.
    pub fn did_change_watched_files(&mut self, changes: &[(PathBuf, FileChangeType)]) {
        let roots = with_real_roots(&self.folders);
        for server in self.servers.values_mut() {
            if !server.ready || server.watchers.is_empty() {
                continue;
            }
            let matched: Vec<(String, FileChangeType)> = changes
                .iter()
                .filter(|(path, change)| {
                    server
                        .watchers
                        .values()
                        .flatten()
                        .any(|w| w.wants(path, *change, &roots))
                })
                .map(|(path, change)| (path_to_uri(path), *change))
                .collect();
            if !matched.is_empty() {
                server.send(message::notification(
                    "workspace/didChangeWatchedFiles",
                    &file_ops::watched_files_params(&matched),
                ));
            }
        }
    }

    /// Whether any running server has registered file watchers (T623), so the
    /// host knows forwarding file changes is worthwhile.
    #[must_use]
    pub fn watches_files(&self) -> bool {
        self.servers.values().any(|s| !s.watchers.is_empty())
    }

    /// Pull a full workspace diagnostic report from every running server
    /// (T123d): unlike push (`publishDiagnostics`), this reflects a
    /// server's whole-project analysis, not just files that have actually
    /// been opened/synced. Results merge into the same diagnostics map push
    /// already fills (`handle_response`'s `WorkspaceDiagnostics` case), so
    /// the Problems panel picks them up with no other host wiring.
    pub fn request_workspace_diagnostics(&mut self) {
        for server in self.servers.values_mut() {
            let id = server.alloc_id();
            server.pending.insert(id, Pending::WorkspaceDiagnostics);
            server.send(message::request(
                id,
                "workspace/diagnostic",
                &message::workspace_diagnostic_params(),
            ));
        }
    }

    /// Request semantic tokens for `path` (T123a) — a
    /// second, LSP-driven highlight layer over Tree-sitter's purely
    /// syntactic one, for distinctions Tree-sitter structurally cannot make
    /// (mutable vs. immutable binding, trait-default vs. inherent method,
    /// unused variable/parameter). Only sent to servers that actually
    /// advertised support (a non-empty legend at `initialize`) — a server
    /// with none never gets asked, since `handle_response`'s decode would
    /// have nothing to resolve type indices against anyway. When more than
    /// one matching server supports it (T123b), each response fully
    /// replaces the editor's semantic-token layer as it arrives — the last
    /// one to respond wins, same documented last-write-wins simplification
    /// as every other single-buffer LSP feature (`spec/index.md`).
    ///
    /// Which request each server gets (T615): `semanticTokens/range` for
    /// `visible` when the server offers ranges and the host passed the
    /// visible range; else `semanticTokens/full/delta` when it offers deltas
    /// and an earlier full result is stored for the document; else
    /// `semanticTokens/full`. A reply for a document version the server no
    /// longer has is dropped rather than applied to newer text.
    pub fn request_semantic_tokens(&mut self, path: &Path, visible: Option<Range>) {
        let uri = path_to_uri(path);
        for config in self.configs_for(path) {
            let Some(server) = self.servers.get_mut(&config.language_id) else {
                continue;
            };
            if server.semantic_tokens_legend.is_empty() {
                continue;
            }
            let Some(&version) = server.docs.get(&uri) else {
                continue;
            };
            let (method, kind, params) = match (visible, server.semantic_results.get(&uri)) {
                (Some(range), _) if server.semantic_support.range => (
                    "textDocument/semanticTokens/range",
                    Pending::SemanticTokensRange,
                    message::semantic_tokens_range_params(&uri, range),
                ),
                (_, Some((result_id, _))) if server.semantic_support.delta => (
                    "textDocument/semanticTokens/full/delta",
                    Pending::SemanticTokensDelta,
                    message::semantic_tokens_delta_params(&uri, result_id),
                ),
                _ => (
                    "textDocument/semanticTokens/full",
                    Pending::SemanticTokens,
                    message::text_document_params(&uri),
                ),
            };
            let id = server.alloc_id();
            server.pending.insert(id, kind);
            server.targets.insert(
                id,
                Target {
                    path: path.to_path_buf(),
                    uri: uri.clone(),
                    version,
                },
            );
            server.send(message::request(id, method, &params));
        }
    }

    /// Whether semantic tokens can be asked for `path` yet (T615): `None`
    /// while no server handling it has (finished starting and) offered them;
    /// otherwise whether one of them answers `semanticTokens/range`, so the
    /// host re-requests tokens when the view scrolls.
    #[must_use]
    pub fn semantic_tokens_ranged(&self, path: &Path) -> Option<bool> {
        let uri = path_to_uri(path);
        let offering: Vec<&Server> = self
            .configs_for(path)
            .iter()
            .filter_map(|c| self.servers.get(&c.language_id))
            .filter(|s| {
                s.ready && !s.semantic_tokens_legend.is_empty() && s.docs.contains_key(&uri)
            })
            .collect();
        if offering.is_empty() {
            None
        } else {
            Some(offering.iter().any(|s| s.semantic_support.range))
        }
    }

    /// Request code actions for the range `[start, end)`, with `diagnostics`
    /// (raw LSP objects overlapping the range) in the request context.
    pub fn request_code_action(
        &mut self,
        path: &Path,
        start: (u32, u32),
        end: (u32, u32),
        diagnostics: &Value,
    ) {
        self.send_request(
            path,
            "textDocument/codeAction",
            Pending::CodeAction,
            |uri| message::code_action_params(uri, start, end, diagnostics),
        );
    }

    /// Request only the code actions of the listed kinds (`context.only`,
    /// e.g. `["refactor"]`) for the range `[start, end)`.
    pub fn request_code_action_only(
        &mut self,
        path: &Path,
        start: (u32, u32),
        end: (u32, u32),
        diagnostics: &Value,
        only: &[&str],
    ) {
        self.send_request(
            path,
            "textDocument/codeAction",
            Pending::CodeAction,
            |uri| message::code_action_params_only(uri, start, end, diagnostics, only),
        );
    }

    /// Request formatting of the whole document `path` (`tab_size`-wide indent).
    pub fn request_formatting(&mut self, path: &Path, tab_size: u32) {
        self.send_targeted(
            path,
            "textDocument/formatting",
            Pending::Formatting,
            |uri| message::formatting_params(uri, tab_size),
        );
    }

    /// Request formatting of the range `[start, end)` (0-based positions).
    pub fn request_range_formatting(
        &mut self,
        path: &Path,
        start: (u32, u32),
        end: (u32, u32),
        tab_size: u32,
    ) {
        self.send_targeted(
            path,
            "textDocument/rangeFormatting",
            Pending::Formatting,
            |uri| message::range_formatting_params(uri, start, end, tab_size),
        );
    }

    /// Send a request for an open document to every server handling `path`
    /// (T123b: fans out, same as [`Lsp::request`]), building params from its
    /// URI. `params` takes `&self` by `Fn` rather than `FnOnce` since it may
    /// now be called once per matching server.
    fn send_request(
        &mut self,
        path: &Path,
        method: &str,
        kind: Pending,
        params: impl Fn(&str) -> Value,
    ) {
        let uri = path_to_uri(path);
        for config in self.configs_for(path) {
            let Some(server) = self.servers.get_mut(&config.language_id) else {
                continue;
            };
            if !server.docs.contains_key(&uri) {
                continue;
            }
            let id = server.alloc_id();
            server.pending.insert(id, kind);
            server.send(message::request(id, method, &params(&uri)));
        }
    }

    /// [`Lsp::send_request`] for a request whose reply edits `path` (T652):
    /// each server's request also records `path` and the version that server
    /// last saw, so [`Lsp::handle_response`] can route the reply to `path`
    /// and drop it if the document moved on in the meantime.
    fn send_targeted(
        &mut self,
        path: &Path,
        method: &str,
        kind: Pending,
        params: impl Fn(&str) -> Value,
    ) {
        let uri = path_to_uri(path);
        for config in self.configs_for(path) {
            let Some(server) = self.servers.get_mut(&config.language_id) else {
                continue;
            };
            let Some(&version) = server.docs.get(&uri) else {
                continue;
            };
            let id = server.alloc_id();
            server.pending.insert(id, kind);
            server.targets.insert(
                id,
                Target {
                    path: path.to_path_buf(),
                    uri: uri.clone(),
                    version,
                },
            );
            server.send(message::request(id, method, &params(&uri)));
        }
    }

    /// Notify every server handling `path` that it was saved (full text), to
    /// trigger re-analysis (T123b: fans out to all of them).
    pub fn did_save(&mut self, path: &Path, text: &str) {
        if !self.enabled {
            return;
        }
        let uri = path_to_uri(path);
        for config in self.configs_for(path) {
            if let Some(server) = self.servers.get_mut(&config.language_id)
                && server.docs.contains_key(&uri)
            {
                server.send(message::notification(
                    "textDocument/didSave",
                    &message::did_save_params(&uri, text),
                ));
            }
        }
    }

    /// Drain every server's inbox, updating diagnostics and collecting events.
    /// Called once per event-loop iteration; cheap when nothing is in flight.
    pub fn poll(&mut self) -> Vec<LspEvent> {
        let mut events = Vec::new();
        self.send_due_pulls();
        let langs: Vec<String> = self.servers.keys().cloned().collect();
        for lang in langs {
            // Drain this server's channel into owned messages first, so the
            // borrow ends before we touch `self.diagnostics`.
            let drained: Vec<Incoming> = {
                let Some(server) = self.servers.get(&lang) else {
                    continue;
                };
                let mut v = Vec::new();
                while let Ok(m) = server.rx.try_recv() {
                    v.push(m);
                }
                v
            };
            for incoming in drained {
                match incoming {
                    Incoming::Exited => {
                        // Reap the exited child so it doesn't linger as a zombie
                        // (a crashing/restarting server would otherwise leak one
                        // per incident). The reader saw EOF, so `wait` is prompt.
                        if let Some(mut server) = self.servers.remove(&lang) {
                            let _ = server.child.wait();
                            let survived_a_while = server
                                .ready_since
                                .is_some_and(|t| t.elapsed() >= STABLE_UPTIME);
                            self.respawn_after_crash(
                                &lang,
                                &server.docs,
                                survived_a_while,
                                &mut events,
                            );
                        }
                        break;
                    }
                    Incoming::Framing(error) => {
                        // Not a crash: a server that sent one oversized frame
                        // would send it again, so it is stopped, not respawned.
                        if let Some(mut server) = self.servers.remove(&lang) {
                            let _ = server.child.kill();
                            let _ = server.child.wait();
                        }
                        self.mark_failed(&lang, ServerError::Framing(error.clone()));
                        events.push(LspEvent::ServerDropped {
                            language_id: lang.clone(),
                            error,
                        });
                        break;
                    }
                    Incoming::Message(msg) => self.handle(&lang, &msg, &mut events),
                }
            }
        }
        events
    }

    /// Handle one server's crash (T134 audit — this used to just remove the
    /// server and stop, leaving every file that was open on it silently dead
    /// until the user closed and reopened it): respawn the same command, up
    /// to [`MAX_RESTART_ATTEMPTS`] consecutive attempts since it last stayed
    /// up for [`STABLE_UPTIME`] (`survived_a_while`, `true` resets the
    /// budget — a fresh, isolated incident earns its own full budget rather
    /// than inheriting a count from a crash loop long past), and tell the
    /// host which files (`open_docs`, the crashed server's own doc-sync
    /// table) need a fresh `didOpen` replayed with their real, current
    /// content — `Lsp` never holds buffer content itself, only the host
    /// does.
    fn respawn_after_crash(
        &mut self,
        lang: &str,
        open_docs: &HashMap<String, i64>,
        survived_a_while: bool,
        events: &mut Vec<LspEvent>,
    ) {
        if survived_a_while {
            self.restart_attempts.remove(lang);
        }
        if let Some(install) = self.install_hint(lang) {
            self.mark_failed(lang, ServerError::NotInstalled(install.clone()));
            events.push(LspEvent::ServerNotInstalled {
                language_id: lang.to_string(),
                install,
            });
            return;
        }
        self.last_errors
            .insert(lang.to_string(), ServerError::Crashed);
        let attempts = self.restart_attempts.entry(lang.to_string()).or_insert(0);
        #[expect(
            clippy::arithmetic_side_effects,
            reason = "RCA-EXC-2: the server is marked failed once the count passes MAX_RESTART_ATTEMPTS, so it never gets near the top of its type"
        )]
        {
            *attempts += 1;
        }
        if *attempts > MAX_RESTART_ATTEMPTS {
            self.failed.insert(lang.to_string());
            events.push(LspEvent::ServerCrashed(lang.to_string()));
            return;
        }
        let Some(config) = self.configs.iter().find(|c| c.language_id == lang).cloned() else {
            return;
        };
        let log = self.log_for(lang);
        let Some(new_server) = spawn(&config, &self.folder_pairs(), &log) else {
            self.mark_failed(lang, ServerError::SpawnFailed);
            events.push(LspEvent::ServerCrashed(lang.to_string()));
            return;
        };
        self.servers.insert(lang.to_string(), new_server);
        if !open_docs.is_empty() {
            let paths = open_docs.keys().map(|uri| uri_to_path(uri)).collect();
            events.push(LspEvent::ServerRestarted(paths));
        }
    }

    /// Handle one decoded message from server `lang`.
    fn handle(&mut self, lang: &str, msg: &Value, events: &mut Vec<LspEvent>) {
        let has_method = msg.get("method").and_then(Value::as_str);
        let has_id = msg.get("id").is_some();

        // Server → client request (has both id and method).
        if let (Some(method), true) = (has_method, has_id) {
            if method == "workspace/codeLens/refresh" {
                // T726: acknowledge, and let the host re-request its lenses.
                events.push(LspEvent::CodeLensRefresh);
                if let Some(server) = self.servers.get_mut(lang) {
                    let id = msg.get("id").cloned().unwrap_or(Value::Null);
                    server.write_now(&json!({ "jsonrpc": "2.0", "id": id, "result": null }));
                }
                return;
            }
            if method == "workspace/diagnostic/refresh" {
                // T619: acknowledge, then re-pull every open document.
                if let Some(server) = self.servers.get_mut(lang) {
                    let id = msg.get("id").cloned().unwrap_or(Value::Null);
                    server.write_now(&json!({ "jsonrpc": "2.0", "id": id, "result": null }));
                }
                self.pull_all_open(lang);
                return;
            }
            if method == "workspace/applyEdit" {
                // T819: hand the edit to the host, which answers with the real
                // outcome through `answer_apply_edit`. An edit with nothing in
                // it is answered here: there is nothing to apply.
                let id = msg.get("id").cloned().unwrap_or(Value::Null);
                let params = msg.get("params");
                let edits: Vec<FileEdits> = params
                    .map_or_else(Vec::new, message::parse_apply_edit)
                    .into_iter()
                    .map(|(uri, e)| (uri_to_path(&uri), e))
                    .collect();
                if edits.is_empty() {
                    if let Some(server) = self.servers.get_mut(lang) {
                        server.write_now(
                            &json!({ "jsonrpc": "2.0", "id": id, "result": { "applied": true } }),
                        );
                    }
                } else {
                    let label = params
                        .and_then(|p| p.get("label"))
                        .and_then(Value::as_str)
                        .map(str::to_string);
                    events.push(LspEvent::ApplyEditRequest {
                        ticket: ApplyEditTicket {
                            lang: lang.to_string(),
                            id,
                        },
                        label,
                        edits,
                    });
                }
                return;
            }
            self.reply_to_server_request(lang, msg, method);
            return;
        }
        // Notification (method, no id).
        if let Some(method) = has_method {
            if method == "textDocument/publishDiagnostics"
                && let Some(params) = msg.get("params")
                && let Some((uri, diags)) = message::parse_diagnostics(params)
            {
                let path = canonical(&uri_to_path(&uri));
                let raw = report_items(params, "diagnostics");
                self.set_diagnostics(lang, &path, diags, raw);
                events.push(LspEvent::Diagnostics(path));
            }
            if method == "$/progress"
                && let Some(params) = msg.get("params")
            {
                if let Some(update) = message::parse_progress_update(params) {
                    self.track_progress(lang, update);
                }
                if let Some(text) = message::parse_progress(params) {
                    events.push(LspEvent::Progress(text));
                }
            }
            return;
        }
        // Response to one of our requests (id, no method).
        if let Some(id) = msg.get("id").and_then(Value::as_i64) {
            self.handle_response(lang, id, msg, events);
        }
    }

    /// Route a response (a message with an `id` and no `method`) to the request kind recorded in the server's `pending` map.
    ///
    /// The `initialize` reply is handled separately. A response whose id is not
    /// pending (already cancelled, or from a restarted server) is dropped. Results
    /// are parsed into [`LspEvent`]s pushed onto `events`; an error reply goes to
    /// `error_reply` instead.
    fn handle_response(&mut self, lang: &str, id: i64, msg: &Value, events: &mut Vec<LspEvent>) {
        if id == INITIALIZE_ID {
            self.finish_initialize(lang, msg);
            return;
        }
        let Some(server) = self.servers.get_mut(lang) else {
            return;
        };
        let Some(kind) = server.pending.remove(&id) else {
            return;
        };
        // T652: an edit-returning request's document, plus whether the server
        // still has the version it was asked about (it may have changed, or
        // closed, while the request was out).
        let target = server.targets.remove(&id).map(|t| {
            let current = server.docs.get(&t.uri) == Some(&t.version);
            (t, current)
        });
        // Grabbed now, while `server` is still borrowed -- `Pending::
        // SemanticTokens` below needs it, but only after `self.diagnostics`
        // (a different field) is free to borrow too, past `server`'s own
        // last use.
        let semantic_tokens_legend = server.semantic_tokens_legend.clone();
        let Some(result) = msg.get("result") else {
            self.error_reply(lang, kind, msg, events);
            return;
        };
        // `null` here is meaningful for `PrepareRename` (T134 audit): the
        // server is explicitly saying this position cannot be renamed, not
        // "no reply" -- handle it before the blanket null-is-nothing below.
        if matches!(kind, Pending::PrepareRename) {
            let outcome = match message::parse_prepare_rename(result) {
                Some(Some(text)) => RenamePrepared::Placeholder(text),
                Some(None) => RenamePrepared::Default,
                None => RenamePrepared::NotRenameable,
            };
            events.push(LspEvent::RenamePrepared(outcome));
            return;
        }
        if matches!(kind, Pending::WillFileOperations) {
            let edits = message::parse_workspace_edit(result)
                .into_iter()
                .map(|(uri, e)| (uri_to_path(&uri), e))
                .collect();
            self.finish_will_rename(edits, events);
            return;
        }
        // T123d: merges straight into `self.diagnostics`, the same map push
        // (`publishDiagnostics`) fills — needs `&mut self`, unlike every
        // other response kind, so it can't go through the self-less
        // `response_to_events`.
        if matches!(kind, Pending::WorkspaceDiagnostics) {
            for (uri, diags) in message::parse_workspace_diagnostics(result) {
                let path = canonical(&uri_to_path(&uri));
                let raw = workspace_report_items(result, &uri);
                self.set_diagnostics(lang, &path, diags, raw);
                events.push(LspEvent::Diagnostics(path));
            }
            return;
        }
        // T619: a per-document pull, merged like a push for its document.
        if matches!(kind, Pending::DocumentDiagnostics) {
            if let Some((target, true)) = target {
                self.apply_pull_reply(lang, &target.uri, result, events);
            }
            return;
        }
        // T620: hierarchy replies need `lang` (a prepared item is tagged
        // with its server) and report an empty or `null` result too.
        if Self::hierarchy_reply(lang, kind, result, events) {
            return;
        }
        // T123a: needs the legend captured above (per-server state,
        // unavailable to the self-less `response_to_events`).
        if matches!(
            kind,
            Pending::SemanticTokens | Pending::SemanticTokensDelta | Pending::SemanticTokensRange
        ) {
            let Some((target, current)) = target else {
                return;
            };
            let data = self.semantic_tokens_data(lang, kind, &target.uri, result);
            if let Some(data) = data.filter(|_| current) {
                let tokens = message::decode_semantic_tokens(&data, &semantic_tokens_legend);
                if !tokens.is_empty() {
                    events.push(LspEvent::SemanticTokens(tokens));
                }
            }
            return;
        }
        // T726: lens replies are routed to their document (a `null` refresh
        // means "no lenses") and dropped once that document has moved on.
        if matches!(
            kind,
            Pending::CodeLensAuto
                | Pending::CodeLensResolve
                | Pending::InlineCompletion
                | Pending::DocumentColor
                | Pending::DocumentLink
                | Pending::ColorPresentation
        ) {
            if let Some((target, true)) = target {
                Self::lens_reply(kind, target.path, result, events);
            }
            return;
        }
        if result.is_null() {
            return;
        }
        if let Some((target, current)) = target {
            let reply = if current {
                Self::targeted_reply(kind, target.path, result)
            } else {
                Some(EditReply {
                    path: target.path,
                    kind: EditReplyKind::Stale,
                })
            };
            self.edit_replies.extend(reply);
            return;
        }
        Self::response_to_events(kind, result, events);
    }

    /// Turn a current inline-completion reply into its event (T618), if it
    /// carries any suggestion.
    fn inline_completion_reply(path: PathBuf, result: &Value, events: &mut Vec<LspEvent>) {
        let items = vix_lsp_core::inline_completion::parse(result);
        if !items.is_empty() {
            events.push(LspEvent::InlineCompletion { path, items });
        }
    }

    /// A reply with no `result` (normally a JSON-RPC `error`) for request
    /// `kind` from server `lang`: surfaced to the host, unless the request is
    /// optional or ambient. Split out of [`Lsp::handle_response`] to keep that
    /// within the line limit.
    fn error_reply(&mut self, lang: &str, kind: Pending, msg: &Value, events: &mut Vec<LspEvent>) {
        // T123 audit: a JSON-RPC `error` object here used to be
        // silently dropped -- a failed rename/code-action/format/…
        // just appeared to do nothing. Surface the server's own
        // message instead. `PrepareRename` is a deliberate exception
        // (T134 audit): most servers implement plain `rename` without
        // ever implementing this refinement, and an unrelated "method
        // not found" error there shouldn't read to the user as "you
        // can't rename this" -- fall back to the client's own default
        // seed instead of surfacing a scary error for an optional step.
        if matches!(kind, Pending::PrepareRename) {
            events.push(LspEvent::RenamePrepared(RenamePrepared::Default));
            return;
        }
        // T623: a failed `will*Files` must not block the file operation itself.
        if matches!(kind, Pending::WillFileOperations) {
            self.finish_will_rename(Vec::new(), events);
            return;
        }
        // T123d: pull diagnostics (`workspace/diagnostic`) is a newer
        // LSP 3.17 addition most servers don't implement yet; a "method
        // not found" here is expected and silent, not a user-visible
        // failure -- push (`publishDiagnostics`) already covers the
        // baseline experience regardless. T619: so are per-document pulls.
        // T123a: semantic tokens is likewise a newer, optional LSP 3.17
        // capability -- Tree-sitter's own highlighting already covers
        // the baseline, so a server without support (or a transient
        // failure) shouldn't interrupt the user with an error.
        // T726: background lens refreshes and resolves are ambient too.
        if kind.is_ambient() {
            return;
        }
        if let Some(error) = msg.get("error") {
            let text = error
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("the server returned an error")
                .to_string();
            self.last_errors
                .insert(lang.to_string(), ServerError::Request(text.clone()));
            events.push(LspEvent::RequestFailed(text));
        }
    }

    /// The encoded token data a semantic-tokens reply stands for (T615),
    /// keeping a full or delta result as the base for the next delta. A
    /// delta that cannot be applied (no base, or an edit out of range) drops
    /// the base, so the next request is a full one.
    fn semantic_tokens_data(
        &mut self,
        lang: &str,
        kind: Pending,
        uri: &str,
        result: &Value,
    ) -> Option<Vec<u32>> {
        let server = self.servers.get_mut(lang)?;
        let reply = message::parse_semantic_tokens_reply(result);
        let (result_id, data) = match reply {
            Some(message::SemanticTokensReply::Data { result_id, data }) => (result_id, data),
            Some(message::SemanticTokensReply::Edits { result_id, edits })
                if matches!(kind, Pending::SemanticTokensDelta) =>
            {
                let applied = server
                    .semantic_results
                    .get(uri)
                    .and_then(|(_, base)| message::apply_semantic_tokens_edits(base, &edits));
                let Some(data) = applied else {
                    server.semantic_results.remove(uri);
                    return None;
                };
                (result_id, data)
            }
            _ => return None,
        };
        if !matches!(kind, Pending::SemanticTokensRange) && server.semantic_support.delta {
            match result_id {
                Some(id) => {
                    server
                        .semantic_results
                        .insert(uri.to_string(), (id, data.clone()));
                }
                None => {
                    server.semantic_results.remove(uri);
                }
            }
        }
        Some(data)
    }

    /// Turn a current background-lens, lens-resolve or inline-completion (T618,
    /// dropped silently once stale) reply into its event.
    fn lens_reply(kind: Pending, path: PathBuf, result: &Value, events: &mut Vec<LspEvent>) {
        if matches!(kind, Pending::DocumentColor) {
            let colors = vix_lsp_core::document_extras::parse_colors(result);
            events.push(LspEvent::DocumentColors { path, colors });
            return;
        }
        if matches!(kind, Pending::ColorPresentation) {
            let presentations = vix_lsp_core::document_extras::parse_color_presentations(result);
            events.push(LspEvent::ColorPresentations {
                path,
                presentations,
            });
            return;
        }
        if matches!(kind, Pending::DocumentLink) {
            let links = vix_lsp_core::document_extras::parse_links(result);
            events.push(LspEvent::DocumentLinks { path, links });
            return;
        }
        if matches!(kind, Pending::InlineCompletion) {
            Self::inline_completion_reply(path, result, events);
            return;
        }
        if matches!(kind, Pending::CodeLensAuto) {
            let (lenses, unresolved) = message::parse_code_lens_list(result);
            events.push(LspEvent::CodeLensUpdate {
                path,
                lenses,
                unresolved,
            });
        } else if let Some(lens) = message::parse_code_lens(result) {
            let range = result.get("range").cloned().unwrap_or(Value::Null);
            events.push(LspEvent::CodeLensResolved { path, lens, range });
        }
    }

    /// Parse an edit-returning reply already checked against its document's
    /// version (T652) into an [`EditReply`] naming that document, or `None`
    /// when it carries nothing to apply.
    fn targeted_reply(kind: Pending, path: PathBuf, result: &Value) -> Option<EditReply> {
        let kind = match kind {
            Pending::Formatting => {
                let edits = message::parse_text_edits(result);
                (!edits.is_empty()).then_some(EditReplyKind::Edits(edits))
            }
            Pending::LinkedEditing => {
                let ranges = message::parse_linked_editing_ranges(result);
                (ranges.len() > 1).then_some(EditReplyKind::LinkedRanges(ranges))
            }
            _ => None,
        }?;
        Some(EditReply { path, kind })
    }

    /// Take the edit-returning replies (formatting, range formatting, linked
    /// editing) that [`Lsp::poll`] has received since the last call, oldest
    /// first (T652). Each names the document it was requested for; a reply
    /// whose document changed or closed meanwhile comes back as
    /// [`EditReplyKind::Stale`] instead of its edits. Call after `poll`.
    pub fn take_edit_replies(&mut self) -> Vec<EditReply> {
        std::mem::take(&mut self.edit_replies)
    }

    /// Parse a (non-null) response `result` for the request `kind` into events.
    /// Split out of [`Lsp::handle_response`] to keep that within the line limit.
    fn response_to_events(kind: Pending, result: &Value, events: &mut Vec<LspEvent>) {
        match kind {
            Pending::Hover => {
                if let Some(text) = message::parse_hover(result) {
                    events.push(LspEvent::Hover(text));
                }
            }
            Pending::Definition => {
                if let Some(loc) = message::parse_definition(result) {
                    events.push(LspEvent::Definition {
                        path: uri_to_path(&loc.uri),
                        line: loc.range.start.line,
                        character: loc.range.start.character,
                    });
                }
            }
            Pending::Completion => {
                events.push(LspEvent::Completion(message::parse_completion(result)));
            }
            Pending::References => {
                let locs: Vec<(PathBuf, u32, u32)> = message::parse_locations(result)
                    .into_iter()
                    .map(|l| {
                        (
                            uri_to_path(&l.uri),
                            l.range.start.line,
                            l.range.start.character,
                        )
                    })
                    .collect();
                if !locs.is_empty() {
                    events.push(LspEvent::References(locs));
                }
            }
            _ => Self::response_to_events_more(kind, result, events),
        }
    }

    /// The remaining response arms, split out of [`Lsp::response_to_events`] to
    /// keep each within the line limit.
    fn response_to_events_more(kind: Pending, result: &Value, events: &mut Vec<LspEvent>) {
        match kind {
            Pending::DocumentSymbols => {
                let syms = message::parse_document_symbols(result);
                if !syms.is_empty() {
                    events.push(LspEvent::DocumentSymbols(syms));
                }
            }
            Pending::WorkspaceSymbols => {
                let syms: Vec<(PathBuf, u32, u32, String)> =
                    message::parse_workspace_symbols(result)
                        .into_iter()
                        .map(|(uri, line, ch, name)| (uri_to_path(&uri), line, ch, name))
                        .collect();
                if !syms.is_empty() {
                    events.push(LspEvent::WorkspaceSymbols(syms));
                }
            }
            Pending::SignatureHelp => {
                if let Some(text) = message::parse_signature_help(result) {
                    events.push(LspEvent::SignatureHelp(text));
                }
            }
            Pending::Rename => {
                let edits: Vec<FileEdits> = message::parse_workspace_edit(result)
                    .into_iter()
                    .map(|(uri, e)| (uri_to_path(&uri), e))
                    .collect();
                if !edits.is_empty() {
                    events.push(LspEvent::WorkspaceEdit(edits));
                }
            }
            Pending::CodeAction => {
                let actions: Vec<CodeAction> = message::parse_code_actions(result)
                    .into_iter()
                    .map(|(title, edit)| {
                        let edit: Vec<FileEdits> = edit
                            .into_iter()
                            .map(|(uri, e)| (uri_to_path(&uri), e))
                            .collect();
                        (title, edit)
                    })
                    .collect();
                if !actions.is_empty() {
                    events.push(LspEvent::CodeActions(actions));
                }
            }
            _ => Self::response_to_events_last(kind, result, events),
        }
    }

    /// The remaining `Pending` response kinds (selection ranges, highlights,
    /// folding, completion-resolve, inlay hints, code lenses).
    /// Split from [`Lsp::response_to_events_more`] to keep it within the line
    /// limit.
    fn response_to_events_last(kind: Pending, result: &Value, events: &mut Vec<LspEvent>) {
        match kind {
            Pending::SelectionRange => {
                let ranges = message::parse_selection_ranges(result);
                if !ranges.is_empty() {
                    events.push(LspEvent::SelectionRanges(ranges));
                }
            }
            Pending::DocumentHighlight => {
                let ranges = message::parse_document_highlights(result);
                if !ranges.is_empty() {
                    events.push(LspEvent::Highlights(ranges));
                }
            }
            Pending::FoldingRange => {
                events.push(LspEvent::FoldingRanges(message::parse_folding_ranges(
                    result,
                )));
            }
            Pending::CompletionResolve => {
                if let Some(text) = message::parse_resolved_detail(result) {
                    events.push(LspEvent::CompletionDetail(text));
                }
            }
            Pending::InlayHint => {
                let hints = message::parse_inlay_hints(result);
                if !hints.is_empty() {
                    events.push(LspEvent::InlayHints(hints));
                }
            }
            Pending::CodeLens => {
                let lenses = message::parse_code_lenses(result);
                if !lenses.is_empty() {
                    events.push(LspEvent::CodeLenses(lenses));
                }
            }
            _ => {} // handled in response_to_events
        }
    }

    /// On the `initialize` response: record the encoding, send `initialized`, and
    /// flush everything queued during startup.
    fn finish_initialize(&mut self, lang: &str, msg: &Value) {
        let Some(server) = self.servers.get_mut(lang) else {
            return;
        };
        if let Some(result) = msg.get("result") {
            server.encoding = message::parse_position_encoding(result);
            server.semantic_tokens_legend = message::parse_semantic_tokens_legend(result);
            server.semantic_support = message::parse_semantic_tokens_support(result);
            server.sync = SyncKind::from_initialize(result);
            server.completion_triggers = message::parse_completion_trigger_characters(result);
            server.on_type_triggers = message::parse_on_type_formatting_triggers(result);
            server.workspace_folders_change_support =
                message::parse_workspace_folders_change_support(result);
            server.code_lens = match message::parse_code_lens_provider(result) {
                (false, _) => LensSupport::None,
                (true, false) => LensSupport::Lenses,
                (true, true) => LensSupport::Resolve,
            };
            server.execute_commands = message::parse_execute_commands(result);
            server.diagnostic_provider = message::parse_diagnostic_provider(result);
            server.capabilities = message::parse_capability_names(result);
            server.file_ops = file_ops::FileOpCaps::from_initialize(result);
        }
        server.ready = true;
        server.ready_since = Some(Instant::now());
        server.write_now(&message::notification("initialized", &json!({})));
        let queued = std::mem::take(&mut server.queue);
        for m in queued {
            server.write_now(&m);
        }
        // T619: the documents opened while it started can be pulled now.
        if server.diagnostic_provider {
            self.pull_all_open(lang);
        }
    }

    /// Record one `will*Files` answer and say whether it was the last.
    fn finish_will_rename(&mut self, edits: Vec<FileEdits>, events: &mut Vec<LspEvent>) {
        // An answer nobody is waiting for leaves the count at 0.
        self.rename_waiting = sub_or(self.rename_waiting, 1, 0);
        events.push(LspEvent::WillFileOperations {
            edits,
            last: self.rename_waiting == 0,
        });
    }

    /// Reply to a server-initiated request so it does not stall. Dynamic
    /// `didChangeWatchedFiles` registrations are kept (T623); every other
    /// dynamic capability is accepted and ignored. Configuration is empty.
    fn reply_to_server_request(&mut self, lang: &str, msg: &Value, method: &str) {
        let Some(server) = self.servers.get_mut(lang) else {
            return;
        };
        let params = msg.get("params").unwrap_or(&Value::Null);
        if method == "client/registerCapability" {
            for reg in file_ops::parse_registrations(params) {
                if reg.method == "workspace/didChangeWatchedFiles" {
                    server
                        .watchers
                        .insert(reg.id, file_ops::parse_watchers(&reg.options));
                }
            }
        } else if method == "client/unregisterCapability" {
            for id in file_ops::parse_unregistrations(params) {
                server.watchers.remove(&id);
            }
        }
        let id = msg.get("id").cloned().unwrap_or(Value::Null);
        let result = if method == "workspace/configuration" {
            let n = msg
                .get("params")
                .and_then(|p| p.get("items"))
                .and_then(Value::as_array)
                .map_or(0, Vec::len);
            Value::Array(vec![Value::Null; n])
        } else {
            Value::Null
        };
        server.write_now(&json!({ "jsonrpc": "2.0", "id": id, "result": result }));
    }

    /// The install command for `lang`'s server if its stderr says its
    /// command is a rustup proxy for a missing component
    /// ([`missing_rustup_component`]).
    fn install_hint(&self, lang: &str) -> Option<String> {
        let program = self
            .configs
            .iter()
            .find(|c| c.language_id == lang)?
            .command
            .first()?
            .clone();
        let log = self.logs.get(lang)?;
        let lines = log
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        missing_rustup_component(lines.iter().map(String::as_str), &program)
            .map(|component| format!("rustup component add {component}"))
    }

    /// Record `error` for `lang` and mark it failed (it stays down until a
    /// restart or a later successful spawn).
    fn mark_failed(&mut self, lang: &str, error: ServerError) {
        self.last_errors.insert(lang.to_string(), error);
        self.failed.insert(lang.to_string());
    }

    /// Apply one `$/progress` report to `lang`'s in-flight tasks (T732):
    /// `begin` adds (or replaces) the task, `report` updates its message and
    /// percentage, `end` drops it.
    fn track_progress(&mut self, lang: &str, update: message::ProgressUpdate) {
        let Some(server) = self.servers.get_mut(lang) else {
            return;
        };
        let pos = server.progress.iter().position(|(t, _)| *t == update.token);
        match update.kind {
            message::ProgressKind::End => {
                if let Some(i) = pos {
                    server.progress.remove(i);
                }
            }
            message::ProgressKind::Begin => {
                let task = ProgressTask {
                    title: update.title,
                    message: update.message,
                    percentage: update.percentage,
                };
                match pos.and_then(|i| server.progress.get_mut(i)) {
                    Some(entry) => entry.1 = task,
                    None => server.progress.push((update.token, task)),
                }
            }
            message::ProgressKind::Report => {
                if let Some((_, task)) = pos.and_then(|i| server.progress.get_mut(i)) {
                    if update.title.is_some() {
                        task.title = update.title;
                    }
                    if update.message.is_some() {
                        task.message = update.message;
                    }
                    if update.percentage.is_some() {
                        task.percentage = update.percentage;
                    }
                } else {
                    server.progress.push((
                        update.token,
                        ProgressTask {
                            title: update.title,
                            message: update.message,
                            percentage: update.percentage,
                        },
                    ));
                }
            }
        }
    }

    /// The status-bar progress line (T732): the newest in-flight
    /// `$/progress` task of the first configured server that has one, as
    /// `language: title: message (n%)`, with ` +N` when more tasks are in
    /// flight across all servers. `None` when nothing is in progress.
    #[must_use]
    pub fn progress_line(&self) -> Option<String> {
        let mut total = 0;
        let mut first: Option<(&str, String)> = None;
        for config in &self.configs {
            let Some(server) = self.servers.get(&config.language_id) else {
                continue;
            };
            total = add_or(total, server.progress.len(), usize::MAX);
            if first.is_none()
                && let Some((_, task)) = server.progress.last()
            {
                first = Some((&config.language_id, task.line()));
            }
        }
        let (lang, line) = first?;
        let mut out = if line.is_empty() {
            lang.to_string()
        } else {
            format!("{lang}: {line}")
        };
        if total > 1 {
            let _ = write!(out, " +{}", sub_or(total, 1, 0));
        }
        Some(out)
    }

    /// Whether LSP is switched on in settings (T732).
    #[must_use]
    pub fn enabled(&self) -> bool {
        self.enabled
    }

    /// A snapshot of every configured server, in configuration order, one
    /// entry per language id (T732) — for View → LSP Status.
    #[must_use]
    pub fn statuses(&self) -> Vec<ServerStatus> {
        let mut seen = HashSet::new();
        let root = self.folders.first().cloned();
        self.configs
            .iter()
            .filter(|c| seen.insert(c.language_id.clone()))
            .map(|config| {
                let lang = &config.language_id;
                let server = self.servers.get(lang);
                let state = match server {
                    Some(s) if s.ready => ServerState::Running,
                    Some(_) => ServerState::Starting,
                    None if self.failed.contains(lang) => ServerState::Failed,
                    None => ServerState::NotStarted,
                };
                ServerStatus {
                    language_id: lang.clone(),
                    command: config.command.join(" "),
                    extensions: config.extensions.clone(),
                    root: root.clone(),
                    state,
                    capabilities: server.map_or_default(|s| s.capabilities.clone()),
                    open_documents: server.map_or(0, |s| s.docs.len()),
                    progress: server
                        .map_or_default(|s| s.progress.iter().map(|(_, t)| t.line()).collect()),
                    last_error: self.last_errors.get(lang).cloned(),
                }
            })
            .collect()
    }

    /// Politely shut down every server (best-effort; called on exit).
    pub fn shutdown(&mut self) {
        for (_, mut server) in self.servers.drain() {
            server.write_now(&message::request(server.next_id, "shutdown", &Value::Null));
            server.write_now(&message::notification("exit", &Value::Null));
            // Give the writer thread and server a brief window to flush and
            // exit cleanly before falling back to SIGKILL.
            let start = std::time::Instant::now();
            let timeout = std::time::Duration::from_millis(150);
            loop {
                if matches!(server.child.try_wait(), Ok(Some(_)) | Err(_)) {
                    break;
                }
                if start.elapsed() >= timeout {
                    let _ = server.child.kill();
                    let _ = server.child.wait(); // reap so no zombie is left behind
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
        }
    }
}

/// Start the server process with all three stdio streams piped.
///
/// Built by the workspace authority (T710): a remote workspace runs its
/// language server where its files are. There (T716) the program is first
/// looked up on the remote side, so a server that isn't installed there
/// fails to spawn as it would locally (an `ssh` that starts fine and then
/// reports "not found" would look like a crash), and the server starts in
/// the first workspace folder rather than the remote home directory.
#[cfg(feature = "process")]
fn start_process(program: &str, args: &[String], root: Option<&Path>) -> Option<Child> {
    start_process_with(&*vix_authority::current(), program, args, root, |f| {
        vix_project_env::apply_to(f);
    })
}

/// Inner helper for [`start_process`] taking explicit authority and environment
/// hooks so remote and project-env paths can be unit-tested without mutating
/// process-global state.
#[cfg(feature = "process")]
fn start_process_with(
    auth: &dyn vix_authority::Authority,
    program: &str,
    args: &[String],
    root: Option<&Path>,
    apply_env: impl FnOnce(&mut dyn FnMut(&str, Option<&str>)),
) -> Option<Child> {
    let mut spec = vix_authority::ProcessSpec::new(program).args(args);
    if !auth.is_local() {
        if !vix_authority::can_run(auth, program) {
            return None;
        }
        if let Some(root) = root {
            spec = spec.current_dir(root);
        }
    }
    let mut command = auth.command(&spec).ok()?;
    if auth.is_local() {
        // The workspace's activated environment (venv/direnv/mise; T667).
        apply_env(&mut |k, v| {
            match v {
                Some(v) => command.env(k, v),
                None => command.env_remove(k),
            };
        });
    }
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .ok()
}

/// Without the `process` feature no server is ever started.
#[cfg(not(feature = "process"))]
fn start_process(_program: &str, _args: &[String], _root: Option<&Path>) -> Option<Child> {
    None
}

/// Spawn a server process and its stdout reader thread.
fn spawn(config: &ServerConfig, folders: &[(String, String)], log: &LogBuf) -> Option<Server> {
    let (program, args) = config.command.split_first()?;
    let root = folders.first().map(|(uri, _)| uri_to_path(uri));
    let mut child = start_process(program, args, root.as_deref())?;
    let stdin = child.stdin.take()?;
    let stdout = child.stdout.take()?;
    if let Some(stderr) = child.stderr.take() {
        spawn_stderr_reader(stderr, Arc::clone(log));
    }
    let (tx, rx) = channel();
    spawn_reader(stdout, tx);
    let (wtx, wrx) = channel::<Vec<u8>>();
    spawn_writer(stdin, wrx);
    let mut server = Server {
        child,
        writer: wtx,
        rx,
        next_id: INITIALIZE_ID + 1,
        pending: HashMap::new(),
        targets: HashMap::new(),
        docs: HashMap::new(),
        texts: HashMap::new(),
        sync: SyncKind::Full,
        semantic_support: message::SemanticTokensSupport::default(),
        semantic_results: HashMap::new(),
        encoding: Encoding::Utf16,
        semantic_tokens_legend: Vec::new(),
        completion_triggers: Vec::new(),
        on_type_triggers: Vec::new(),
        workspace_folders_change_support: false,
        code_lens: LensSupport::None,
        execute_commands: Vec::new(),
        diagnostic_provider: false,
        diagnostic_result_ids: HashMap::new(),
        file_ops: file_ops::FileOpCaps::default(),
        watchers: HashMap::new(),
        ready: false,
        queue: Vec::new(),
        ready_since: None,
        capabilities: Vec::new(),
        progress: Vec::new(),
    };
    let init = message::request(
        INITIALIZE_ID,
        "initialize",
        &message::initialize_params(client_process_id(), folders),
    );
    server.write_now(&init);
    Some(server)
}

/// `path`'s own last path component, for a `workspaceFolders` entry's `name`
/// (T123f) — falls back to the full path for a filesystem root, which has
/// none.
fn folder_name(path: &Path) -> String {
    path.file_name().map_or_else(
        || path.to_string_lossy().into_owned(),
        |n| n.to_string_lossy().into_owned(),
    )
}

/// Collect a server's stderr, line by line, into its bounded log (T576).
/// Exits when the pipe closes (the server died).
fn spawn_stderr_reader(stderr: std::process::ChildStderr, log: LogBuf) {
    std::thread::spawn(move || {
        use std::io::BufRead;
        for line in std::io::BufReader::new(stderr)
            .lines()
            .map_while(Result::ok)
        {
            log_push(&log, line);
        }
    });
}

/// Drain framed messages off `wrx` and write them to the server's stdin. Runs
/// on its own thread so a stalled server (a full pipe buffer) can never block
/// the UI thread. Exits when the channel closes (the [`Server`] was dropped) or
/// a write fails (the server died).
fn spawn_writer(mut stdin: ChildStdin, wrx: Receiver<Vec<u8>>) {
    std::thread::spawn(move || {
        while let Ok(buf) = wrx.recv() {
            if stdin.write_all(&buf).is_err() || stdin.flush().is_err() {
                return;
            }
        }
    });
}

/// Read framed messages off `stdout` and forward each decoded value to `tx`;
/// then `Exited` when the stream ends, or `Framing` when the server broke
/// the framing (T848: an oversized frame stops the reader before its body
/// is buffered).
fn spawn_reader(mut stdout: impl Read + Send + 'static, tx: Sender<Incoming>) {
    std::thread::spawn(move || {
        let end = frame::read_messages(&mut stdout, |msg| tx.send(Incoming::Message(msg)).is_ok());
        let last = match end {
            frame::ReadEnd::Frame(error) => Incoming::Framing(error),
            // The host dropped the receiver: nobody is listening.
            frame::ReadEnd::Stopped => return,
            _ => Incoming::Exited,
        };
        let _ = tx.send(last);
    });
}

/// The `processId` sent in `initialize`: this process's id, or `null` when
/// the server runs under a non-local authority (T716). A server may watch
/// that id and exit once it is gone; on another machine the same number is
/// some unrelated process, or none.
fn client_process_id() -> Option<u32> {
    vix_authority::current().is_local().then(std::process::id)
}

/// Canonicalize a path for diagnostic keying, falling back to the path as-is.
///
/// The diagnostics array at `key` of a report (`diagnostics` of a
/// `publishDiagnostics`, `items` of a pull report), as the server sent it.
fn report_items(report: &Value, key: &str) -> Vec<Value> {
    report
        .get(key)
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// The diagnostics a `workspace/diagnostic` result reports for `uri`, as
/// the server sent them.
fn workspace_report_items(result: &Value, uri: &str) -> Vec<Value> {
    result
        .get("items")
        .and_then(Value::as_array)
        .and_then(|items| {
            items
                .iter()
                .find(|i| i.get("uri").and_then(Value::as_str) == Some(uri))
        })
        .map_or_default(|item| report_items(item, "items"))
}

/// Only under a local authority (T716): this runs for every published
/// diagnostic and every [`Lsp::diagnostics_for`] lookup (each frame), and
/// over SSH each canonicalization would be a round trip on the UI thread.
/// A remote server reports the URIs it was given, which are built from tab
/// paths the authority already canonicalized when it opened them, so the
/// path as-is keys the same entry.
fn canonical(path: &Path) -> PathBuf {
    let auth = vix_authority::current();
    if !auth.is_local() {
        return path.to_path_buf();
    }
    auth.canonicalize(path)
        .unwrap_or_else(|_| path.to_path_buf())
}

/// The workspace folders a file-operation or watcher glob is matched
/// relative to: each folder as given, followed by its canonical spelling when
/// that differs. Open tabs (and so a rename or delete of the active file)
/// carry canonical paths, while a folder may be given through a symlink
/// (macOS's `/tmp` is `/private/tmp`); without the canonical spelling a
/// relative glob such as `src/**/*.rs` never matched them.
fn with_real_roots(folders: &[PathBuf]) -> Vec<PathBuf> {
    let mut roots = folders.to_vec();
    for folder in folders {
        let real = canonical(folder);
        if !roots.contains(&real) {
            roots.push(real);
        }
    }
    roots
}

/// Build a `file://` URI from a filesystem path, percent-encoding each segment.
///
/// On Windows a verbatim path (`\\?\C:\…`, what `canonicalize` returns)
/// becomes `file:///C:/…` ([`vix_lsp_core::uri`], T772).
#[must_use]
pub fn path_to_uri(path: &Path) -> String {
    vix_lsp_core::uri::file_uri_native(path)
}

/// Turn a `file://` URI back into a filesystem path (percent-decoded).
///
/// On Windows `file:///C:/…` becomes `C:\…`, canonicalized when the file
/// exists so it matches the (verbatim) paths of open tabs; a path with no
/// drive, such as a remote POSIX path, is kept as it is. A URI that is not
/// `file://` or does not decode is returned as its text.
#[must_use]
pub fn uri_to_path(uri: &str) -> PathBuf {
    let Some(path) = vix_lsp_core::uri::uri_path_native(uri) else {
        return PathBuf::from(uri.strip_prefix("file://").unwrap_or(uri));
    };
    if cfg!(windows) && path.has_root() && path.is_absolute() {
        return dunce::canonicalize(&path).unwrap_or(path);
    }
    path
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder given through a symlink is matched by its real path too
    /// (tabs, and so a rename of the active file, carry canonical paths); a
    /// folder that is already canonical is listed once.
    #[cfg(unix)]
    #[test]
    fn file_op_roots_add_each_folders_real_path() {
        let base = vix_fileops::user_dirs::temp_dir()
            .join(format!("vix-lsp-real-roots-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("real")).unwrap();
        let base = dunce::canonicalize(&base).unwrap();
        let (real, link) = (base.join("real"), base.join("link"));
        std::os::unix::fs::symlink(&real, &link).unwrap();
        assert_eq!(
            with_real_roots(std::slice::from_ref(&link)),
            vec![link, real.clone()]
        );
        assert_eq!(with_real_roots(std::slice::from_ref(&real)), vec![real]);
        let _ = std::fs::remove_dir_all(&base);
    }

    /// A fake server's stdout: a header declaring 10^12 bytes, then an
    /// endless body. Counts the bytes the reader took.
    struct HugeFrame {
        header: &'static [u8],
        sent: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    }

    impl Read for HugeFrame {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            use std::sync::atomic::Ordering;
            let sent = self.sent.load(Ordering::SeqCst);
            let n = if sent < self.header.len() {
                let rest = &self.header[sent..];
                let n = rest.len().min(buf.len());
                buf[..n].copy_from_slice(&rest[..n]);
                n
            } else {
                buf.fill(b'x');
                buf.len()
            };
            self.sent.fetch_add(n, Ordering::SeqCst);
            Ok(n)
        }
    }

    #[test]
    fn the_reader_stops_a_server_declaring_a_terabyte_message() {
        let sent = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let (tx, rx) = std::sync::mpsc::channel();
        spawn_reader(
            HugeFrame {
                header: b"Content-Length: 1000000000000\r\n\r\n",
                sent: std::sync::Arc::clone(&sent),
            },
            tx,
        );
        let got = rx
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("the reader reports the error");
        assert!(matches!(
            got,
            Incoming::Framing(frame::FrameError::TooLarge {
                length: 1_000_000_000_000,
                ..
            })
        ));
        assert!(
            sent.load(std::sync::atomic::Ordering::SeqCst) <= 8192,
            "the body was never read, let alone buffered"
        );

        // Endless header with no terminator exercises the padding branch of HugeFrame too.
        let sent2 = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let (tx2, rx2) = std::sync::mpsc::channel();
        spawn_reader(
            HugeFrame {
                header: b"X-Pad: ",
                sent: std::sync::Arc::clone(&sent2),
            },
            tx2,
        );
        let got2 = rx2
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("the reader reports HeaderTooLarge");
        assert!(matches!(
            got2,
            Incoming::Framing(frame::FrameError::HeaderTooLarge { .. })
        ));
    }

    #[test]
    fn uri_round_trips_paths_with_spaces() {
        let p = PathBuf::from("/tmp/my dir/file.rs");
        let uri = path_to_uri(&p);
        assert_eq!(uri, "file:///tmp/my%20dir/file.rs");
        assert_eq!(uri_to_path(&uri), p);
    }

    #[test]
    fn config_matches_by_extension_case_insensitively() {
        let cfg = ServerConfig {
            language_id: "rust".into(),
            extensions: vec!["rs".into()],
            command: vec!["rust-analyzer".into()],
        };
        let lsp = Lsp::new(true, vec![cfg], &[PathBuf::from("/proj")]);
        assert!(lsp.config_for(Path::new("/proj/src/main.RS")).is_some());
        assert!(lsp.config_for(Path::new("/proj/readme.md")).is_none());
        assert!(lsp.handles(Path::new("/proj/a.rs")));
    }

    #[test]
    fn configs_for_returns_every_server_configured_for_the_extension() {
        // T123b: a type-checker LSP and a separate linter LSP, both
        // configured for the same extension, must both be findable for one
        // file — not just the first one `configs` happens to list.
        let type_checker = ServerConfig {
            language_id: "rust-analyzer".into(),
            extensions: vec!["rs".into()],
            command: vec!["rust-analyzer".into()],
        };
        let linter = ServerConfig {
            language_id: "rust-clippy".into(),
            extensions: vec!["rs".into()],
            command: vec!["clippy-lsp".into()],
        };
        let unrelated = ServerConfig {
            language_id: "python".into(),
            extensions: vec!["py".into()],
            command: vec!["pylsp".into()],
        };
        let lsp = Lsp::new(
            true,
            vec![type_checker, linter, unrelated],
            &[PathBuf::from("/proj")],
        );
        let configs = lsp.configs_for(Path::new("/proj/src/main.rs"));
        let langs: Vec<&str> = configs.iter().map(|c| c.language_id.as_str()).collect();
        assert_eq!(langs, ["rust-analyzer", "rust-clippy"]);
        assert!(lsp.handles(Path::new("/proj/src/main.rs")));
    }

    #[test]
    fn folder_pairs_names_the_root_first_then_each_added_folder() {
        // T123f: initialize/didChangeWorkspaceFolders both need every open
        // folder, root first, as (uri, name) pairs.
        let mut lsp = Lsp::new(true, vec![], &[PathBuf::from("/proj")]);
        assert_eq!(
            lsp.folder_pairs(),
            vec![("file:///proj".to_string(), "proj".to_string())]
        );
        lsp.add_workspace_folder(Path::new("/lib"));
        assert_eq!(
            lsp.folder_pairs(),
            vec![
                ("file:///proj".to_string(), "proj".to_string()),
                ("file:///lib".to_string(), "lib".to_string())
            ]
        );
        // Adding the same folder again is a no-op, not a duplicate entry.
        lsp.add_workspace_folder(Path::new("/lib"));
        assert_eq!(lsp.folder_pairs().len(), 2);
    }

    /// T902: a code action's context carries the diagnostics as the server
    /// sent them (`code`, `source`, `data`), overlapping the asked lines
    /// only, and forgets a server's when it clears its report.
    #[test]
    fn diagnostic_context_returns_the_servers_own_objects_for_the_lines() {
        let mut lsp = Lsp::new(true, vec![], &[PathBuf::from("/proj")]);
        let path = PathBuf::from("/proj/main.go");
        let at = |line: u32| vix_lsp_core::Range {
            start: vix_lsp_core::Position { line, character: 1 },
            end: vix_lsp_core::Position { line, character: 4 },
        };
        let parsed = |line: u32| Diagnostic {
            range: at(line),
            severity: vix_lsp_core::Severity::Warning,
            message: "self-assignment".into(),
            source: Some("assign".into()),
            related: Vec::new(),
        };
        let raw = |line: u32| {
            json!({
                "range": {"start": {"line": line, "character": 1}, "end": {"line": line, "character": 4}},
                "severity": 2, "message": "self-assignment", "source": "assign",
                "code": "default", "data": {"fix": line}, "tags": [1]
            })
        };
        lsp.set_diagnostics(
            "go",
            &canonical(&path),
            vec![parsed(3), parsed(8)],
            vec![raw(3), raw(8)],
        );
        assert_eq!(lsp.diagnostic_context(&path, 8, 8), vec![raw(8)]);
        assert_eq!(lsp.diagnostic_context(&path, 0, 10).len(), 2);
        assert_eq!(lsp.diagnostic_context(&path, 4, 7), Vec::<Value>::new());
        lsp.set_diagnostics("go", &canonical(&path), vec![], vec![]);
        assert_eq!(lsp.diagnostic_context(&path, 0, 10), Vec::<Value>::new());
    }

    #[test]
    fn diagnostics_from_two_servers_for_the_same_file_coexist() {
        // T123b's motivating scenario: a type-checker and a linter both
        // publish diagnostics for the same file. Neither publish should
        // clobber the other's — both must still be present, merged, until
        // one of them explicitly clears its own report (an empty publish).
        let mut lsp = Lsp::new(true, vec![], &[PathBuf::from("/proj")]);
        let path = PathBuf::from("/proj/src/main.rs");
        let err = Diagnostic {
            range: vix_lsp_core::Range {
                start: vix_lsp_core::Position {
                    line: 0,
                    character: 0,
                },
                end: vix_lsp_core::Position {
                    line: 0,
                    character: 1,
                },
            },
            severity: vix_lsp_core::Severity::Error,
            message: "type error".into(),
            source: None,
            related: Vec::new(),
        };
        let warn = Diagnostic {
            range: vix_lsp_core::Range {
                start: vix_lsp_core::Position {
                    line: 1,
                    character: 0,
                },
                end: vix_lsp_core::Position {
                    line: 1,
                    character: 1,
                },
            },
            severity: vix_lsp_core::Severity::Warning,
            message: "unused variable".into(),
            source: None,
            related: Vec::new(),
        };
        lsp.set_diagnostics("rust-analyzer", &canonical(&path), vec![err], vec![]);
        lsp.set_diagnostics("rust-clippy", &canonical(&path), vec![warn], vec![]);
        let merged = lsp.diagnostics_for(&path);
        assert_eq!(merged.len(), 2);
        assert!(merged.iter().any(|d| d.message == "type error"));
        assert!(merged.iter().any(|d| d.message == "unused variable"));
        assert_eq!(lsp.diagnostic_count(), 2);

        // The linter clearing its own report (e.g. the lint no longer
        // fires) must not touch the type-checker's still-current one.
        lsp.set_diagnostics("rust-clippy", &canonical(&path), vec![], vec![]);
        let after = lsp.diagnostics_for(&path);
        assert_eq!(after.len(), 1);
        assert_eq!(after[0].message, "type error");
        assert_eq!(lsp.diagnostic_count(), 1);

        // The type-checker clearing its own report too empties the path
        // entirely, not just its own entry.
        lsp.set_diagnostics("rust-analyzer", &canonical(&path), vec![], vec![]);
        assert!(lsp.diagnostics_for(&path).is_empty());
        assert_eq!(lsp.diagnostic_count(), 0);
        assert_eq!(lsp.all_diagnostics().count(), 0);
    }

    #[test]
    fn disabled_or_unconfigured_is_inactive() {
        assert!(!Lsp::new(false, vec![], &[PathBuf::from("/")]).is_active());
        assert!(!Lsp::new(true, vec![], &[PathBuf::from("/")]).is_active());
    }

    #[test]
    #[cfg(all(unix, feature = "process"))]
    fn writer_thread_decouples_the_caller_from_a_stalled_stdin() {
        use std::time::{Duration, Instant};
        // A child that never reads its stdin, so the OS pipe fills after ~64 KiB.
        let mut child = std::process::Command::new("sh")
            .arg("-c")
            .arg("sleep 5")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn sh");
        let stdin = child.stdin.take().unwrap();
        let (wtx, wrx) = channel::<Vec<u8>>();
        spawn_writer(stdin, wrx);

        // Queue several MiB. The writer thread blocks on the full pipe, but the
        // caller's sends (what `write_now` does) must never block — the whole
        // point of moving writes off the UI thread.
        let t0 = Instant::now();
        for _ in 0..64 {
            wtx.send(vec![b'x'; 65_536]).unwrap();
        }
        assert!(
            t0.elapsed() < Duration::from_secs(2),
            "sending blocked the caller — writes are not decoupled from stdin"
        );
        let _ = child.kill();
        let _ = child.wait();
    }

    #[test]
    fn a_named_second_server_sends_its_language_id() {
        assert_eq!(document_language_id("python:ruff"), "python");
        assert_eq!(document_language_id("python"), "python");
        assert_eq!(document_language_id("a:b:c"), "a");
    }

    #[test]
    fn a_rustup_proxy_without_its_component_is_recognised() {
        // rustup before 1.28 and after, verbatim.
        let old = [
            "error: Unknown binary 'rust-analyzer' in official toolchain 'stable-aarch64-apple-darwin'.",
        ];
        let new = [
            "error: 'rust-analyzer' is not installed for the toolchain 'stable-x86_64-unknown-linux-gnu'.",
            "To install, run `rustup component add rust-analyzer`",
        ];
        for log in [&old[..], &new[..]] {
            assert_eq!(
                missing_rustup_component(log.iter().copied(), "rust-analyzer"),
                Some("rust-analyzer".into())
            );
            assert_eq!(
                missing_rustup_component(log.iter().copied(), "/home/me/.cargo/bin/rust-analyzer"),
                Some("rust-analyzer".into())
            );
        }
        // Another program, or an ordinary crash, is not this.
        assert_eq!(missing_rustup_component(old.iter().copied(), "gopls"), None);
        assert_eq!(
            missing_rustup_component(
                ["thread 'main' panicked at src/main.rs:1:1"],
                "rust-analyzer"
            ),
            None
        );
    }

    #[test]
    fn log_ring_is_bounded_and_server_log_has_a_heading() {
        let log: LogBuf = LogBuf::default();
        for i in 0..LOG_LINES + 5 {
            log_push(&log, format!("l{i}"));
        }
        let q = log.lock().unwrap();
        assert_eq!(q.len(), LOG_LINES);
        assert_eq!(q.front().unwrap(), "l5");
        drop(q);

        let cfg = ServerConfig {
            language_id: "rust".into(),
            command: vec!["ra".into(), "--x".into()],
            extensions: vec!["rs".into()],
        };
        let mut lsp = Lsp::new(true, vec![cfg], &[PathBuf::from("/")]);
        lsp.logs.insert("rust".into(), log);
        let text = lsp.server_log(Path::new("a.rs"));
        assert!(text.starts_with("== rust (ra --x) ==\n"));
        assert!(text.ends_with(&format!("l{}\n", LOG_LINES + 4)));
        assert_eq!(lsp.server_log(Path::new("a.txt")), "");
    }

    #[test]
    #[cfg(feature = "process")]
    #[cfg(unix)]
    fn restart_respawns_the_server_and_captures_its_stderr() {
        let cfg = ServerConfig {
            language_id: "fake".into(),
            command: vec!["sh".into(), "-c".into(), "echo booted >&2; sleep 5".into()],
            extensions: vec!["fk".into()],
        };
        let mut lsp = Lsp::new(true, vec![cfg], &[PathBuf::from("/")]);
        lsp.did_open(Path::new("/tmp/a.fk"), "x");
        let reopen = lsp.restart(Path::new("/tmp/a.fk"));
        assert_eq!(reopen, vec![PathBuf::from("/tmp/a.fk")]);
        // The new server starts with no open documents.
        assert!(lsp.servers["fake"].docs.is_empty());
        let mut text = String::new();
        for _ in 0..100 {
            text = lsp.server_log(Path::new("/tmp/a.fk"));
            if text.matches("booted").count() >= 2 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(text.contains("--- restarted ---"), "{text}");
        assert!(text.matches("booted").count() >= 2, "{text}");
        lsp.shutdown();
    }

    #[test]
    fn statuses_list_every_configured_server_not_started() {
        let cfg = ServerConfig {
            language_id: "rust".into(),
            command: vec!["ra".into(), "--x".into()],
            extensions: vec!["rs".into()],
        };
        let lsp = Lsp::new(true, vec![cfg.clone(), cfg], &[PathBuf::from("/proj")]);
        let statuses = lsp.statuses();
        assert_eq!(statuses.len(), 1, "one entry per language id");
        let s = &statuses[0];
        assert_eq!(s.language_id, "rust");
        assert_eq!(s.command, "ra --x");
        assert_eq!(s.root.as_deref(), Some(Path::new("/proj")));
        assert_eq!(s.state, ServerState::NotStarted);
        assert_eq!(s.last_error, None);
        assert_eq!(lsp.progress_line(), None);
    }

    #[test]
    #[cfg(feature = "process")]
    fn a_server_that_cannot_spawn_is_failed_until_restarted() {
        let cfg = ServerConfig {
            language_id: "ghost".into(),
            command: vec!["vix-no-such-language-server-t732".into()],
            extensions: vec!["gh".into()],
        };
        let mut lsp = Lsp::new(true, vec![cfg], &[PathBuf::from("/")]);
        lsp.did_open(Path::new("/tmp/a.gh"), "x");
        let s = &lsp.statuses()[0];
        assert_eq!(s.state, ServerState::Failed);
        assert_eq!(s.last_error, Some(ServerError::SpawnFailed));
        // Restarting retries the spawn (which fails again here).
        assert_eq!(lsp.restart_language("ghost"), Vec::<PathBuf>::new());
        assert_eq!(lsp.statuses()[0].state, ServerState::Failed);
        assert_eq!(lsp.restart_language("nope"), Vec::<PathBuf>::new());
    }

    #[test]
    #[cfg(feature = "process")]
    #[cfg(unix)]
    fn progress_is_tracked_per_token_until_it_ends() {
        let cfg = ServerConfig {
            language_id: "fake".into(),
            command: vec!["sh".into(), "-c".into(), "sleep 5".into()],
            extensions: vec!["fk".into()],
        };
        let mut lsp = Lsp::new(true, vec![cfg], &[PathBuf::from("/")]);
        let fk = Path::new("/tmp/a.fk");
        assert_eq!(
            lsp.readiness(fk),
            Readiness::Starting {
                language_id: "fake".into()
            },
            "configured, not spawned yet"
        );
        assert_eq!(lsp.readiness(Path::new("/tmp/a.txt")), Readiness::NoServer);
        lsp.did_open(fk, "x");
        assert_eq!(lsp.statuses()[0].state, ServerState::Starting);
        assert!(matches!(lsp.readiness(fk), Readiness::Starting { .. }));
        let mut events = Vec::new();
        let progress = |token: &str, value: Value| {
            json!({"jsonrpc": "2.0", "method": "$/progress",
                   "params": {"token": token, "value": value}})
        };
        lsp.handle(
            "fake",
            &progress("idx", json!({"kind": "begin", "title": "Indexing"})),
            &mut events,
        );
        assert_eq!(lsp.progress_line().as_deref(), Some("fake: Indexing"));
        lsp.handle(
            "fake",
            &progress(
                "idx",
                json!({"kind": "report", "message": "3/9", "percentage": 33}),
            ),
            &mut events,
        );
        assert_eq!(
            lsp.progress_line().as_deref(),
            Some("fake: Indexing: 3/9 (33%)")
        );
        lsp.handle(
            "fake",
            &progress("build", json!({"kind": "begin", "title": "Building"})),
            &mut events,
        );
        assert_eq!(lsp.progress_line().as_deref(), Some("fake: Building +1"));
        assert_eq!(lsp.statuses()[0].progress.len(), 2);
        assert!(lsp.busy(), "still starting");
        for token in ["idx", "build"] {
            lsp.handle(
                "fake",
                &progress(token, json!({"kind": "end"})),
                &mut events,
            );
        }
        assert_eq!(lsp.progress_line(), None);
        // A restart drops the old server's tasks with it.
        lsp.handle(
            "fake",
            &progress("idx", json!({"kind": "begin", "title": "Indexing"})),
            &mut events,
        );
        let reopened = lsp.restart_language("fake");
        assert_eq!(reopened, vec![PathBuf::from("/tmp/a.fk")]);
        assert_eq!(lsp.progress_line(), None);
        lsp.shutdown();
    }

    #[cfg(unix)]
    #[test]
    fn lsp_edge_branches_for_logs_idle_requests_replies_and_uris() {
        let mut lsp = Lsp::new(
            true,
            vec![ServerConfig {
                language_id: "fake".into(),
                command: vec!["true".into()],
                extensions: vec!["fk".into()],
            }],
            &[],
        );
        let path = Path::new("/tmp/a.fk");
        // Configured but never-started server has heading-only log and declines requests.
        assert!(lsp.server_log(path).contains("== fake (true) =="));
        let colors = vix_lsp_core::document_extras::parse_colors(&json!([{
            "range": {"start": {"line": 0, "character": 0}, "end": {"line": 0, "character": 1}},
            "color": {"red": 0.0, "green": 0.0, "blue": 0.0, "alpha": 1.0}
        }]));
        assert!(!lsp.request_color_presentation(path, &colors[0]));
        assert!(!lsp.resolve_code_lens(path, &json!({})));

        // Non-file URI falls back cleanly in `uri_to_path`.
        assert_eq!(
            uri_to_path("https://example.com/a.rs"),
            PathBuf::from("https://example.com/a.rs")
        );

        // Unhandled variants in targeted_reply and response_to_events_last are no-ops.
        assert!(Lsp::targeted_reply(Pending::Hover, path.to_path_buf(), &Value::Null).is_none());
        let mut events = Vec::new();
        Lsp::response_to_events_last(Pending::Hover, &Value::Null, &mut events);
        assert!(events.is_empty());

        // `CodeLensResolve` with null result emits nothing.
        Lsp::lens_reply(
            Pending::CodeLensResolve,
            path.to_path_buf(),
            &Value::Null,
            &mut events,
        );
        assert!(events.is_empty());

        // SemanticTokens reply with no recorded target returns early cleanly.
        #[cfg(feature = "process")]
        {
            lsp.did_open(path, "fn main() {}");
            lsp.servers
                .get_mut("fake")
                .unwrap()
                .pending
                .insert(555, Pending::SemanticTokens);
            lsp.handle(
                "fake",
                &json!({"jsonrpc": "2.0", "id": 555, "result": {"data": []}}),
                &mut events,
            );
            // `$/progress` report with `message: None` leaves the existing message intact.
            lsp.handle(
                "fake",
                &json!({
                    "jsonrpc": "2.0",
                    "method": "$/progress",
                    "params": {"token": "t1", "value": {"kind": "begin", "title": "Indexing", "message": "start"}}
                }),
                &mut events,
            );
            lsp.handle(
                "fake",
                &json!({
                    "jsonrpc": "2.0",
                    "method": "$/progress",
                    "params": {"token": "t1", "value": {"kind": "report", "percentage": 50}}
                }),
                &mut events,
            );
            lsp.shutdown();

            // `start_process_with` exercises local env set+remove and remote root=None.
            let local = vix_authority::LocalAuthority;
            let mut child = start_process_with(&local, "true", &[], None, |f| {
                f("VIX_TEST_SET", Some("1"));
                f("VIX_TEST_UNSET", None);
            })
            .unwrap();
            let _ = child.wait();
            let dir = std::env::temp_dir().join(format!("vix-lsp-fake-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            let fake = vix_authority::FakeAuthority::new(&dir).unwrap();
            let mut child = start_process_with(&fake, "true", &[], None, |_| {}).unwrap();
            let _ = child.wait();
            let _ = std::fs::remove_dir_all(&dir);
        }
    }
}
