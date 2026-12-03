//! User settings, persisted with [`confy`].
//!
//! Settings live in the platform configuration directory under the application
//! name `vix` (e.g. `~/.config/vix/config.toml` on Linux). [`confy`] picks the
//! right location per OS and handles (de)serialization, so this module only
//! defines the schema and thin load/save wrappers.
//!
//! Layering (project file, per-language overrides) lives in the private
//! `layers` module and the DB/debug/capture data types in `model`; both are
//! re-exported here. Every new field needs a `#[serde(default)]` (or a group
//! default) so older config files keep loading.
//!
//! Spec: `crates/vix-settings/spec/index.md`.
//!
//! ```
//! use vix_settings::Settings;
//!
//! // Defaults are always available even when no config file exists yet.
//! let defaults = Settings::default();
//! assert_eq!(defaults.theme, "dark");
//! assert_eq!(defaults.locale, "en");
//! ```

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

use serde::{Deserialize, Serialize};

mod layers;
mod model;
pub use layers::{
    LANGUAGE_KEYS, LayerError, deep_merge, language_key_problems, merge_layer,
    project_settings_path, read_layer, unknown_keys, unmerge,
};
pub use model::{
    CaptureTemplate, Connection, DebugAdapter, EntryType, Environment, Kind,
    default_capture_templates,
};

/// Application name used by [`confy`] to locate the config directory.
const APP_NAME: &str = "vix";

/// Config file stem; the on-disk file is `config.<ext>` (e.g. `config.toml`).
const CONFIG_NAME: &str = "config";

/// Persisted user preferences.
///
/// Every field has a default (see [`Settings::default`]); `#[serde(default)]`
/// lets older config files load even when new fields are added.
///
/// Boolean toggles are grouped into small `#[serde(flatten)]`'d sub-structs
/// (T149) rather than left as ~30 direct `bool` fields on `Settings` itself —
/// `clippy::struct_excessive_bools` counts bools in any one struct, so a
/// single large group doesn't dodge the lint, only many small ones do.
/// `#[serde(flatten)]` keeps the on-disk `config.toml` format unchanged: each
/// field still round-trips as its own flat top-level key, exactly as if it
/// were still declared directly on `Settings`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
#[non_exhaustive]
pub struct Settings {
    /// Line-number gutter and inline whitespace-glyph display (T149).
    #[serde(flatten)]
    pub gutter: GutterSettings,
    /// Soft-wrap, rainbow brackets, and word-highlight visual aids (T149).
    #[serde(flatten)]
    pub editor_visual: EditorVisualSettings,
    /// Soft-wrapping prose files (Markdown and Org).
    #[serde(flatten)]
    pub prose: ProseSettings,
    /// Explorer, message drawer, and bottom dock visibility (T149).
    #[serde(flatten)]
    pub panels: PanelSettings,
    /// Status bar, breadcrumb bar, and outline sidebar visibility (T149).
    #[serde(flatten)]
    pub secondary_panels: SecondaryPanelSettings,
    /// Scrollbar, minimap, and menu-tooltip visibility (T149).
    #[serde(flatten)]
    pub viewport: ViewportSettings,
    /// What the editor's scroll bar marks (T578).
    #[serde(flatten)]
    pub scrollbar: ScrollbarSettings,
    /// Independent toggles with no natural sibling group (T149).
    #[serde(flatten)]
    pub misc: MiscSettings,
    /// What happens to a file's content on save, before it's written (T149).
    #[serde(flatten)]
    pub save: SaveSettings,
    /// What Git → Commit does to the staged files first (T938).
    #[serde(flatten)]
    pub commit: CommitSettings,
    /// Editor-session behaviors: autosave, sticky scroll, persistent undo (T149).
    #[serde(flatten)]
    pub editor_behavior: EditorBehaviorSettings,
    /// Typing-time behaviors: editorconfig, auto-pair, spellcheck (T149).
    #[serde(flatten)]
    pub typing: TypingSettings,
    /// What happens when Vix starts (T149).
    #[serde(flatten)]
    pub startup: StartupSettings,
    /// Whole-subsystem on/off switches: LSP, modal engine, inline blame (T149).
    #[serde(flatten)]
    pub subsystems: SubsystemSettings,
    /// Language-feature display: code lenses (T726).
    #[serde(flatten)]
    pub language_features: LanguageFeatureSettings,
    /// Language-server completion behavior (T612).
    #[serde(flatten)]
    pub completion: CompletionSettings,
    /// Channels for surfacing state changes outside the visible screen —
    /// e.g. a terminal bell, for someone not looking at the screen when a
    /// background command finishes (T557).
    #[serde(flatten)]
    pub accessibility: AccessibilitySettings,
    /// How the file explorer's Delete acts: `"trash"` (default — move to the
    /// OS trash/Recycle Bin, undoable from there) or `"hard"` (remove
    /// outright, `fs::remove_file`/`remove_dir_all`, no undo). Any other
    /// value falls back to `"trash"`, the safer default, rather than
    /// silently hard-deleting on a typo.
    pub explorer_delete: String,
    /// How a branch review (T665) opens: `"inline"` (default, one unified
    /// diff buffer) or `"side_by_side"` (old text left, new text right).
    /// Any other value means `"inline"`. **Git → Review Two-Pane View** (or
    /// `v` in the review) switches the open review without changing this.
    pub review_view: String,
    /// Whether a remote (SSH or container) workspace uses the Vix remote agent (T717),
    /// which answers file operations over one connection instead of one
    /// shell command each: `"installed"` (default — use a `vix` of exactly
    /// this version already on the remote machine, on its `PATH` or in
    /// `~/.cache/vix/agent/<version>/`, and never upload one), `"upload"`
    /// (also copy this `vix` there when it has none and the remote
    /// operating system and machine match, or, for a Linux machine this
    /// build cannot run on, the static musl build from the local agent
    /// store `~/.local/share/vix/agents/<version>/<target>/vix` (T801); the
    /// copy's SHA-256 is checked on the remote side before it is made
    /// executable) or `"off"` (shell
    /// commands only). Any other value behaves as `"installed"`.
    pub remote_agent: String,
    /// What the editor's change gutter compares against (T664): `"head"`
    /// (default), `"index"` (staged hunks stop being marked), `"disk"` (marks
    /// exactly the unsaved edits) or `"branch:<name>"`. Anything else is
    /// treated as `"head"`. Git → Change Gutter Base… sets it.
    pub git_gutter_base: String,
    /// What Git → Commit does when nothing is staged but the tree has
    /// changes (T577): `"ask"` (default — confirm, then `git add -A`),
    /// `"always"` (stage everything without asking) or `"never"` (refuse).
    /// Any other value behaves as `"ask"`.
    pub smart_commit: String,
    /// Which container engine the **OC** menu drives (T701): `"auto"`
    /// (default -- the first of `docker`, `podman`, `nerdctl` on `PATH`) or one
    /// of those names. A named engine that is not installed falls back to the
    /// auto order; any other value behaves as `"auto"`.
    pub oc_engine: String,
    /// What the **OC** menu may do (T701): `"full"` (default) or
    /// `"read-only"`, which allows only listing, inspecting and viewing logs
    /// and refuses start/stop/remove/run/build/push/prune and every other
    /// change. Any other value behaves as `"read-only"`, the safer reading.
    pub oc_mode: String,
    /// How copy/paste reach the clipboard (T625): `"auto"` (default — OSC 52
    /// over SSH, i.e. when `SSH_TTY`/`SSH_CONNECTION` is set, or when the
    /// system clipboard errors; the system clipboard otherwise), `"system"`
    /// (the system clipboard only) or `"osc52"` (always write the OSC 52
    /// terminal escape, wrapped for tmux under `TMUX`). Under OSC 52, paste
    /// reads Vix's internal register. Any other value behaves as `"auto"`.
    pub clipboard_provider: String,
    /// Which lines show their LSP diagnostic as dimmed end-of-line text
    /// (T614): `"off"`, `"cursor-line"` (default — the cursor's line only) or
    /// `"all"`. Any other value behaves as `"cursor-line"`. The status line
    /// shows the cursor's diagnostic whatever this is set to.
    pub inline_diagnostics: String,
    /// Where inline ghost-text suggestions come from (T618): `"off"`
    /// (default), `"lsp"` (`textDocument/inlineCompletion` from a language
    /// server) or `"ai"` (a fill-in-the-middle prompt to the configured AI
    /// provider, which sends the text around the cursor to it). Tab accepts,
    /// Ctrl+Right takes one word, Esc dismisses. Any other value behaves as
    /// `"off"`.
    pub inline_completion: String,
    /// Height (rows) of the bottom dock; drag its top edge to resize.
    pub bottom_dock_height: u16,
    /// Maximum lines retained in the bottom dock (scrollback); oldest dropped past this.
    pub scrollback: usize,
    /// Lines of scrollback each integrated terminal keeps (T631; default
    /// 2000, at most 50000 whatever is set; 0 turns it off). Read when a
    /// terminal opens. A cell is about 36 bytes, so 2000 lines of 120
    /// columns is roughly 9 MB per terminal.
    pub terminal_scrollback: usize,
    /// Indentation inserted by Tab: `"spaces"` (default) or `"tabs"`.
    pub indent_style: String,
    /// Number of spaces per indent when `indent_style` is `"spaces"`.
    pub tab_width: usize,
    /// Column that Edit → Wrap hard-wraps (fills) text at.
    pub wrap_column: usize,
    /// Color theme: `"dark"` (default), `"light"`, the `name` of a custom theme, or
    /// `"auto"` to follow the terminal's light/dark background (T579).
    pub theme: String,
    /// The theme `theme = "auto"` picks on a light terminal (default `"light"`).
    pub theme_light: String,
    /// The theme `theme = "auto"` picks on a dark terminal, or when the
    /// background can't be detected (default `"dark"`).
    pub theme_dark: String,
    /// UI language as a locale code (e.g. `"en"`, `"es"`, `"fr"`, `"de"`, `"cy"`).
    /// Used as the default; a `--locale` CLI flag overrides it for one run.
    pub locale: String,
    /// Right-to-left text reordering (UAX #9) of the drawn screen: `"auto"`
    /// (default; on when the UI language is right-to-left, e.g. Arabic), `"on"`,
    /// or `"off"` for terminals that already reorder bidirectional text (T564).
    pub bidi: String,
    /// Mirror the layout for right-to-left languages (docks and the editor's
    /// scroll bar swap sides): `"auto"` (default; on when the UI language is
    /// right-to-left), `"on"` or `"off"` (T564).
    pub mirror_layout: String,
    /// Keyboard navigation style id: `"apple"` (default), `"vscode"`, `"emacs"`,
    /// or `"vi"`.
    pub keymap: String,
    /// Width (columns) of the left dock (file explorer); drag its right edge to
    /// resize.
    pub explorer_width: u16,
    /// Width (columns) of the right dock (message drawer); drag its left edge to
    /// resize.
    pub messages_width: u16,
    /// Width (columns) of the code-outline sidebar.
    pub outline_width: u16,
    /// Width (columns) of the debugger panel (call stack / variables / watch).
    pub debug_width: u16,
    /// Recently opened files, most-recent first (absolute paths). Capped to
    /// [`recent_files_max`](Self::recent_files_max); surfaced by **File → Open
    /// Recent…**.
    pub recent_files: Vec<String>,
    /// How many entries to keep in [`recent_files`](Self::recent_files).
    pub recent_files_max: usize,
    /// Action ids of commands recently run from the command palette, most-recent
    /// first; surfaced at the top of the `>` command list.
    pub command_recents: Vec<String>,
    /// Extra directory to search for Hunspell dictionaries, on top of the
    /// autodetected standard locations. Empty = autodetect only. Both the
    /// `<dir>/<name>.{aff,dic}` and `<dir>/<name>/index.{aff,dic}` layouts work.
    pub dictionary_path: String,
    /// Configured language servers, matched to files by extension. Each entry is
    /// a language id (sent to the server), the file extensions it handles, and
    /// the command (program + args) to launch. Empty by default: in a trusted
    /// workspace Vix starts well-known servers it finds on `PATH`
    /// (rust-analyzer, gopls, pyright, clangd, …) anyway, and an entry for an
    /// extension replaces the built-in for it, e.g.
    /// `{ language_id = "rust", extensions = ["rs"], command = ["rust-analyzer"] }`.
    pub lsp_servers: Vec<LspServer>,
    /// Which alternative runs for a built-in language server (T907): an
    /// `[lsp_preferred]` table of language id → program, such as
    /// `python = "basedpyright-langserver"`. The program must be one of that
    /// language's built-in alternatives (Python: `pyright-langserver`,
    /// `basedpyright-langserver`, `pylsp`); when it is not installed the
    /// first installed alternative runs, and any other name is ignored.
    /// Empty (the default) runs the first installed alternative.
    pub lsp_preferred: std::collections::BTreeMap<String, String>,
    /// Directory of vCard (`.vcf`) files for the contact browser (Tools →
    /// Contacts…). Empty = use the workspace root.
    pub contacts_dir: String,
    /// Org-capture templates for the **Org → Capture** submenu: named,
    /// placeholder-driven templates filed at a cursor/id/file/headline/
    /// datetree target. Seeded with five by default (`Anything`, `Task`,
    /// `Babel`, `Note`, `Contact`; see `default_capture_templates`);
    /// see the `vix-org-capture` crate and `crates/vix-org-capture/spec/index.md`.
    pub org_capture_templates: Vec<CaptureTemplate>,
    /// Highest-priority character for a headline's `[#X]` priority cookie
    /// (**Org → Priority**). "Highest" sorts first — Vix's default is
    /// numeric (`'0'` highest .. `'9'` lowest), unlike Emacs's default
    /// `'A'`..`'C'`.
    pub org_priority_highest: char,
    /// Lowest-priority character; see `org_priority_highest`.
    pub org_priority_lowest: char,
    /// Priority given to a headline that had no cookie yet, by **Org →
    /// Priority → Increase/Decrease**.
    pub org_priority_default: char,
    /// The Org agenda's explicit file list (workspace-relative paths),
    /// managed by **Org → Agenda → File List**. Empty (the default) means
    /// every `.org` file in the project — the pre-list behavior.
    pub org_agenda_files: Vec<String>,
    /// Active time zone as an IANA canonical name (e.g. `"UTC"`,
    /// `"America/New_York"`). Chosen via Tools → Time Zone…; used app-wide
    /// (e.g. the clock panel).
    pub time_zone: String,
    /// The day the calendar box's weeks start on (T797): `"monday"` (default)
    /// through `"sunday"`, or a three-letter abbreviation, in any case. It is
    /// independent of the UI language. Missing from older config files, it
    /// keeps the Monday start; any other value behaves as `"monday"`.
    pub calendar_first_weekday: String,
    /// The AI optional switch (T730): `"on"` (default) or `"off"`. Off hides
    /// the AI menu and every AI palette entry and refuses every AI request at
    /// run time — the AI menu's actions, the chat panel, the generated commit
    /// message and the DB workbench assistant — so no prompt ever leaves Vix.
    /// It needs no rebuild (the `ai` Cargo feature is the build-time switch).
    /// Any value other than `"on"` counts as `"off"`, failing closed. See
    /// [`Settings::ai_enabled`].
    pub ai: String,
    /// Command template the **AI** menu runs over editor text. The placeholder
    /// `{prompt}` is replaced with the action's instruction; if the template also
    /// contains `{file}` it is replaced with the path of a temp file holding the
    /// input text, otherwise that file is redirected to the command's stdin. This
    /// lets you point the AI menu at any CLI assistant — `claude` (default),
    /// `codex`, `mistral`, `ollama run …`, etc. See [`Settings::ai_command_line`].
    pub ai_command: String,
    /// Which backend the AI menu, chat panel, and DB workbench assistant use.
    /// `"cli"` (default) shells out to [`ai_command`](Self::ai_command),
    /// unchanged since the AI features first shipped — no API key for Vix to
    /// hold. `"anthropic"`, `"openai"`, or `"ollama"` instead call that
    /// provider's HTTP API directly via the `vix-ai-core` crate, using
    /// `ai_endpoint`/`ai_model` and a keyring-backed API key (see
    /// `ai_api_key_command` and `crates/vix-ai-core/spec/index.md`). An
    /// unrecognized value falls back to `"cli"`.
    pub ai_provider: String,
    /// HTTP provider endpoint override (T124); empty uses the provider's own
    /// default (e.g. Anthropic's public Messages API, or
    /// `http://localhost:11434/api/generate` for Ollama; an override must be
    /// the full URL). Ignored when `ai_provider` is
    /// `"cli"`.
    pub ai_endpoint: String,
    /// HTTP provider model id override (T124); empty uses the provider's own
    /// default. Ignored when `ai_provider` is `"cli"`.
    pub ai_model: String,
    /// Command whose stdout is the HTTP provider's API key (T124), tried
    /// before the OS keyring — the same shape as `vix-db`'s
    /// `password_command` (e.g. `"pass show anthropic-api-key"`). Ignored
    /// for `ai_provider = "cli"`; optional for `"ollama"` (a local server
    /// needs no key by default).
    pub ai_api_key_command: String,
    /// Agent Client Protocol coding agents (T635): each entry is a command
    /// line (split on whitespace, run without a shell), e.g.
    /// `"gemini --experimental-acp"`. **AI → Start Agent** starts it (or
    /// asks which, when several are listed), and only in a trusted workspace. Empty by default. See
    /// `crates/vix-acp/spec/index.md`.
    pub ai_agents: Vec<String>,
    /// Configured debug adapters (DAP), matched to files by extension, each
    /// with optional `launch` and `attach` argument tables. Empty by default —
    /// add the adapters you have installed.
    pub debug_adapters: Vec<DebugAdapter>,
    /// Command run by **Tools → Run Tests**, whose output is parsed into a
    /// pass/fail tree (e.g. `cargo test`, `pytest -v`, `npm test`).
    pub test_command: String,
    /// Project snippet file, relative to the project root. Loaded alongside the
    /// global and media-type snippet files. See the `vix-snippets` crate spec.
    pub project_snippets: String,
    /// Default path to a coverage report (LCOV or Cobertura XML), pre-filled
    /// in the **Tools → Load Coverage File…** prompt. Empty means no
    /// default; Vix never generates a coverage report itself. See the
    /// `vix-coverage` crate spec.
    pub coverage_path: String,
    /// Width (columns) of the test-results panel.
    pub test_width: u16,
    /// Saved database connections for the **DB** menu (the `vix-db` crate spec). Passwords
    /// are never stored here; they are prompted for per session.
    pub db_connections: Vec<Connection>,
    /// The environment of each saved database connection, by connection name
    /// (T781): a `[db_environments]` table such as `prod = "production"`.
    /// Values are `local`, `development`, `testing`, `staging` or
    /// `production`; a connection with no entry is `local`. Production
    /// connections confirm every write, even inside a transaction. Managed by
    /// the DB workbench's connection form.
    pub db_environments: std::collections::BTreeMap<String, Environment>,
    /// Which saved database connections `vix --mcp` shares with MCP clients
    /// (T783), by connection name: a `[db_mcp_shared]` table such as
    /// `app = true`. A connection with no entry, or `false`, is not shared
    /// and does not exist for MCP clients. Shared connections are opened
    /// read-only, with credentials from `password_command` or the OS keyring
    /// only. Managed by the DB workbench's connection form.
    pub db_mcp_shared: std::collections::BTreeMap<String, bool>,
    /// The **IM** menu (T752, `spec/instant-message`): your nick, when to
    /// notify, where history lives, blocked nicks and IRC accounts. Written as
    /// an `[im]` table. Passwords are never stored here: an account's SASL
    /// password comes from the `VIX_IM_PASSWORD_<NAME>` environment variable.
    pub im: ImSettings,
    /// **Tools → HL7 Send** transport security (T810): whether plaintext
    /// may leave this machine, and the TLS material for `mllps://` targets.
    /// Written as an `[hl7]` table. See `crates/vix-hl7/spec/index.md`.
    pub hl7: Hl7Settings,
    /// **Tools → Send HTTP Request** (T930): whether a `Cookie` header may go
    /// over plain `http://` to this machine. Written as an `[http]` table.
    /// See `crates/vix-http-client/spec/index.md`.
    pub http: HttpSettings,
    /// When running an Org `src` block in a Jupyter kernel asks first
    /// (T734f, `spec/jupyter`): `"untrusted"` (the default) asks before a
    /// block's first run in a session unless the workspace is trusted, and
    /// always for a file outside the workspace; `"always"` asks before every
    /// block run; `"never"` never asks. A block's own `:eval query` still
    /// asks and `:eval never` still refuses. Any other value behaves as
    /// `"untrusted"`. Only read in a build with the `jupyter` capability.
    pub jupyter_confirm_evaluate: String,
    /// Which Jupyter kernelspec runs each language (T734c, `spec/jupyter`):
    /// a `[jupyter_kernels]` table of language → kernelspec name, such as
    /// `python = "python3"`. **Run → Jupyter → Run** uses it when no kernel
    /// for the language is running yet. Languages are matched lowercased,
    /// and an `ob-jupyter` style `jupyter-python` key means `python`. Empty
    /// (the default) picks the first installed kernelspec for the language.
    /// Only read in a build with the `jupyter` capability.
    pub jupyter_kernels: std::collections::BTreeMap<String, String>,
    /// Per-language overrides (T627): a `[languages.<id>]` table of partial
    /// settings for each of Vix's language ids (`rust`, `python`, `markdown`,
    /// …), applied over everything else for a buffer in that language by
    /// `Settings::for_language`. Only the keys in `LANGUAGE_KEYS` take effect.
    pub languages: std::collections::BTreeMap<String, toml::Table>,
}

/// The `[im]` table: IM preferences and IRC accounts (T752).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
#[non_exhaustive]
pub struct ImSettings {
    /// Your nick. Empty (the default) uses the operating system's user name.
    pub nick: String,
    /// When a new message raises a notification: `"all"`, `"mentions"`
    /// (default) or `"off"`. Any other value behaves as `"mentions"`.
    pub notify: String,
    /// Where messages are kept: `"session"` (default; memory only) or
    /// `"disk"` (JSONL per conversation under the platform data directory).
    pub history: String,
    /// With `history = "disk"`, how many days of messages to keep.
    pub history_days: u32,
    /// Nicks whose messages and mentions are hidden.
    pub blocked: Vec<String>,
    /// IRC and Matrix accounts for **IM → Connect…**, as `[[im.accounts]]`
    /// tables.
    pub accounts: Vec<ImAccount>,
    /// The `vix-matrix` helper program for Matrix accounts. Empty (the
    /// default) looks for `vix-matrix` beside the `vix` executable, then on
    /// `PATH`.
    pub matrix_helper: String,
}

impl Default for ImSettings {
    fn default() -> Self {
        ImSettings {
            nick: String::new(),
            notify: "mentions".to_string(),
            history: "session".to_string(),
            history_days: 30,
            blocked: Vec::new(),
            accounts: Vec::new(),
            matrix_helper: String::new(),
        }
    }
}

/// The `[hl7]` table: transport security for **Tools → HL7 Send** (T810).
/// Paths may start with `~/`; a relative path is read from the workspace
/// root. Only the paths are stored, never key material.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
#[non_exhaustive]
pub struct Hl7Settings {
    /// Refuse plaintext MLLP to any host but loopback (the local end of a
    /// managed tunnel), so only `mllps://` reaches another machine. Off by
    /// default.
    pub require_tls: bool,
    /// PEM CA bundle that verifies the server *instead of* the bundled web
    /// roots (a pilot's private CA). Empty uses the web roots.
    pub tls_ca_file: String,
    /// PEM client certificate chain for mutual TLS. Set with
    /// `tls_client_key`, or neither.
    pub tls_client_cert: String,
    /// Unencrypted PEM private key (PKCS#8, PKCS#1 or SEC1) for
    /// `tls_client_cert`.
    pub tls_client_key: String,
    /// The approved server certificate's SHA-256 in hex (colons optional):
    /// any other certificate is refused before the message is written.
    /// Empty checks the certificate chain and host name only.
    pub tls_pin_sha256: String,
}

/// The `[http]` table: the HTTP client's plain-HTTP cookie opt-in (T930).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
#[non_exhaustive]
pub struct HttpSettings {
    /// Send a `Cookie` header over plain `http://`, and then only to this
    /// machine (`localhost`, `127.0.0.0/8` or `::1`). Off by default: such a
    /// request is refused before anything is sent. HTTPS is never affected,
    /// and a settings bundle cannot turn this on.
    pub allow_local_cookie: bool,
}

/// One IRC or Matrix account (an `[[im.accounts]]` table).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
#[non_exhaustive]
pub struct ImAccount {
    /// The name shown in the account picker; also names the password variable
    /// `VIX_IM_PASSWORD_<NAME>` (upper-cased, other characters as `_`).
    pub name: String,
    /// `"irc"` (the default) or `"matrix"`. Any other value is refused at
    /// connect time.
    pub protocol: String,
    /// IRC: the server's host name.
    pub server: String,
    /// IRC: the server's port (default 6697, IRC over TLS).
    pub port: u16,
    /// IRC: whether to use TLS (default `true`). Plaintext needs `tls = false`
    /// and is flagged in the conversation.
    pub tls: bool,
    /// IRC: channels to join once connected.
    pub channels: Vec<String>,
    /// IRC: the SASL account name; empty (the default) skips SASL.
    pub sasl_user: String,
    /// Matrix: the homeserver URL, such as `https://matrix.org`.
    pub homeserver: String,
    /// Matrix: the user id (`@alice:example.org`).
    pub user: String,
}

impl Default for ImAccount {
    fn default() -> Self {
        ImAccount {
            name: String::new(),
            server: String::new(),
            port: 6697,
            tls: true,
            protocol: "irc".to_string(),
            channels: Vec::new(),
            sasl_user: String::new(),
            homeserver: String::new(),
            user: String::new(),
        }
    }
}

/// Line-number gutter and inline whitespace-glyph display toggles (T149 —
/// see [`Settings`]'s own doc comment for why these are grouped).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
#[non_exhaustive]
pub struct GutterSettings {
    /// Show the line-number gutter.
    pub line_numbers: bool,
    /// Show line numbers relative to the cursor line (hybrid: cursor line absolute).
    pub relative_line_numbers: bool,
    /// Render visible glyphs for whitespace (space, tab, line ending).
    pub show_whitespace: bool,
}

impl Default for GutterSettings {
    fn default() -> Self {
        GutterSettings {
            line_numbers: true,
            relative_line_numbers: false,
            show_whitespace: false,
        }
    }
}

/// Editor visual-aid toggles: how lines wrap, and what gets colored or
/// highlighted while editing (T149).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
#[non_exhaustive]
pub struct EditorVisualSettings {
    /// Wrap long lines across screen rows instead of scrolling horizontally.
    pub soft_wrap: bool,
    /// Color matching brackets by nesting depth (rainbow brackets).
    pub rainbow_brackets: bool,
    /// Passively highlight every occurrence of the word under the cursor.
    pub highlight_word: bool,
}

/// How prose files display.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
#[non_exhaustive]
pub struct ProseSettings {
    /// Soft-wrap prose (Markdown and Org files) even when `soft_wrap` is off,
    /// so paragraphs stay readable beside the docks. A file's language table
    /// or modeline can still turn wrapping off. On by default.
    pub prose_soft_wrap: bool,
}

impl Default for ProseSettings {
    fn default() -> Self {
        ProseSettings {
            prose_soft_wrap: true,
        }
    }
}

/// Primary panel visibility on startup: the file explorer, message drawer,
/// and bottom dock (T149).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
#[non_exhaustive]
pub struct PanelSettings {
    /// Show the file explorer on startup.
    pub show_explorer: bool,
    /// Show the message drawer on startup.
    pub show_messages: bool,
    /// Show the bottom dock (log/output/data panel).
    pub show_bottom_dock: bool,
}

impl Default for PanelSettings {
    fn default() -> Self {
        PanelSettings {
            show_explorer: true,
            show_messages: true,
            show_bottom_dock: true,
        }
    }
}

/// Secondary panel visibility: the status bar, breadcrumb bar, and
/// code-outline sidebar (T149).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
#[non_exhaustive]
pub struct SecondaryPanelSettings {
    /// Show the bottom status bar.
    pub show_status_bar: bool,
    /// Show the breadcrumb bar (file ▸ enclosing symbol) above the editor.
    pub show_breadcrumbs: bool,
    /// Show the code-outline sidebar (symbol list that follows the cursor).
    pub show_outline_dock: bool,
}

impl Default for SecondaryPanelSettings {
    fn default() -> Self {
        SecondaryPanelSettings {
            show_status_bar: true,
            show_breadcrumbs: false,
            show_outline_dock: false,
        }
    }
}

/// Language-feature display (T726). Its own group because
/// [`EditorBehaviorSettings`] is already at `clippy::struct_excessive_bools`'s
/// limit of three.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
#[non_exhaustive]
pub struct LanguageFeatureSettings {
    /// Draw code lenses -- a language server's "Run | Debug | 3 references"
    /// and local "Run test" -- as dimmed rows above their lines.
    pub code_lens: bool,
    /// Draw a `■` swatch for each color a language server reports
    /// (`textDocument/documentColor`, T621).
    pub document_colors: bool,
}

impl Default for LanguageFeatureSettings {
    fn default() -> Self {
        LanguageFeatureSettings {
            code_lens: true,
            document_colors: true,
        }
    }
}

/// What the editor's scroll bar shows beyond the thumb (T578). Kept apart from
/// [`ViewportSettings`], which is already at `clippy::struct_excessive_bools`'s
/// limit of three.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
#[non_exhaustive]
pub struct ScrollbarSettings {
    /// Mark the scroll bar track where git changes, diagnostics and search
    /// matches are.
    pub show_scrollbar_markers: bool,
}

impl Default for ScrollbarSettings {
    fn default() -> Self {
        ScrollbarSettings {
            show_scrollbar_markers: true,
        }
    }
}

/// Editor-adjacent chrome visibility: the scroll bar, minimap, and menu
/// tooltips (T149).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
#[non_exhaustive]
pub struct ViewportSettings {
    /// Show the editor's right-side scroll bar.
    pub show_scrollbar: bool,
    /// Show a code-overview minimap column at the right of the editor.
    pub show_minimap: bool,
    /// Show hover tooltips (help text) on the menu bar's menus and items.
    pub show_menu_tooltips: bool,
}

impl Default for ViewportSettings {
    fn default() -> Self {
        ViewportSettings {
            show_scrollbar: true,
            show_minimap: false,
            show_menu_tooltips: true,
        }
    }
}

/// Independent toggles that don't share a natural sibling group (T149):
/// ephemeral preview tabs, sticky search highlights, and AI diff review.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
#[non_exhaustive]
pub struct MiscSettings {
    /// Open single-clicked / arrow-scanned files in an ephemeral preview tab.
    pub preview_tabs: bool,
    /// Keep search-match highlights visible after the Find box closes ("sticky"
    /// highlights), until they are explicitly toggled off. When false, closing
    /// Find clears the highlights.
    pub sticky_search_highlight: bool,
    /// Review AI replace transforms (Annotate / Improve) as an accept/reject diff
    /// before applying, instead of overwriting the text immediately. On by default.
    pub ai_diff_review: bool,
}

impl Default for MiscSettings {
    fn default() -> Self {
        MiscSettings {
            preview_tabs: true,
            sticky_search_highlight: true,
            ai_diff_review: true,
        }
    }
}

/// Channels for surfacing a state change outside the visible screen (T557,
/// `docs/accessibility/index.md`) — a starting point, not a finished
/// feature: see the audit doc for what else was considered and why most of
/// it isn't a small-settings-field fix.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
#[non_exhaustive]
pub struct AccessibilitySettings {
    /// Ring the terminal bell (`\x07`) when a background command started
    /// via `run_command_in` (Project → Compile/Run/Test, "Run shell
    /// command", …) finishes — audible (or, on terminals configured for a
    /// visual bell, visible) to someone not looking at the screen when it
    /// happens, sighted or not. Off by default: opt-in, so it never
    /// surprises someone who didn't ask for it.
    pub bell_on_command_done: bool,
    /// Where the terminal's own (hardware) cursor goes (`spec/accessibility`).
    /// `"follow"` (the default) puts it at the logical focus every frame:
    /// the editor caret, the caret of a focused text field, the selected row
    /// of a list, menu or chooser, or else the top-left of the focused panel.
    /// Terminal screen readers and magnifiers follow that cursor, so with it
    /// hidden they lose their place. `"steady"` does the same and also asks
    /// the terminal not to blink it (Vix draws no animations of its own, so
    /// this is the one motion it can turn off; the user's own cursor shape
    /// comes back on exit). `"hidden"` hides it, leaving only Vix's drawn
    /// block caret.
    pub terminal_cursor: TerminalCursor,
    /// Screen-reader mode: every status-bar message is also kept in the
    /// Messages dock (the status line shows only the latest one), and
    /// indicators otherwise shown only as an icon or a color also show a
    /// word -- the unsaved-changes mark reads "modified", the git
    /// working-tree dot reads "changes". Off by default.
    pub screen_reader: bool,
}

impl Default for AccessibilitySettings {
    fn default() -> Self {
        AccessibilitySettings {
            bell_on_command_done: false,
            terminal_cursor: TerminalCursor::Follow,
            screen_reader: false,
        }
    }
}

/// What happens to a file's content on save, before it's written (T149).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
#[non_exhaustive]
pub struct SaveSettings {
    /// On save, strip trailing spaces/tabs from every line.
    pub trim_trailing_whitespace: bool,
    /// On save, append a final newline if the file does not end with one.
    pub ensure_final_newline: bool,
    /// On save, run the language server's formatter (when the file has one).
    pub format_on_save: bool,
    /// Languages formatted with the user's own Prettier (T683) by Format
    /// Document and format-on-save, instead of the language server. Keys are
    /// Prettier language ids (`javascript`, `typescript`, `json`, `css`,
    /// `html`, `markdown`, `yaml`, `graphql`, `handlebars`). Empty (opt-in)
    /// by default.
    pub prettier_languages: Vec<String>,
}

impl Default for SaveSettings {
    fn default() -> Self {
        SaveSettings {
            trim_trailing_whitespace: true,
            ensure_final_newline: true,
            format_on_save: false,
            prettier_languages: Vec::new(),
        }
    }
}

/// What Git → Commit does to the staged files before it commits (T938),
/// like the "before commit" checks of an IDE's commit dialog.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
#[non_exhaustive]
pub struct CommitSettings {
    /// Before Git → Commit, run Code Cleanup on every fully staged file
    /// (trailing whitespace, blank lines at the end, the final newline), then
    /// its formatter (Prettier when `prettier_languages` lists the language,
    /// else the language server's for a file open in a tab) and the language
    /// server's organize imports, and stage the result. A file with unstaged
    /// changes too is skipped, so its unstaged hunks are never touched. Off by
    /// default.
    pub cleanup_on_commit: bool,
}

/// Where the terminal's own cursor goes (the `accessibility.terminal_cursor`
/// setting; `spec/accessibility`). Written as a string: `"follow"`,
/// `"steady"` or `"hidden"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum TerminalCursor {
    /// At the logical focus, blinking as the terminal is set to.
    #[default]
    Follow,
    /// At the logical focus, and asked not to blink.
    Steady,
    /// Hidden; only Vix's drawn caret shows.
    Hidden,
}

impl TerminalCursor {
    /// Whether the cursor is placed at the focus (not hidden).
    #[must_use]
    pub fn follows_focus(self) -> bool {
        self != TerminalCursor::Hidden
    }
}

/// When Vix saves dirty file-backed buffers by itself (the `auto_save`
/// setting). Written as a string (`"off"`, `"interval"`, `"focus_lost"`);
/// a boolean from older config files still loads (`true` is `"interval"`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AutoSave {
    /// Never save automatically.
    #[default]
    Off,
    /// Save the active dirty buffer every few seconds.
    Interval,
    /// Save every dirty buffer when the terminal window loses focus (T628).
    FocusLost,
}

impl AutoSave {
    /// Whether any automatic saving is on.
    #[must_use]
    pub fn is_on(self) -> bool {
        self != AutoSave::Off
    }
}

/// Accepts both the current mode names and the pre-T628 boolean
/// (`true` -> interval, `false` -> off) so old config files keep loading.
impl<'de> Deserialize<'de> for AutoSave {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        /// Either spelling `auto_save` has had.
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Raw {
            /// The pre-T628 boolean.
            Bool(bool),
            /// A mode name.
            Name(String),
        }
        match Raw::deserialize(deserializer)? {
            Raw::Bool(true) => Ok(AutoSave::Interval),
            Raw::Bool(false) => Ok(AutoSave::Off),
            Raw::Name(name) => match name.trim().to_ascii_lowercase().as_str() {
                "off" | "false" => Ok(AutoSave::Off),
                "interval" | "on" | "true" => Ok(AutoSave::Interval),
                "focus_lost" | "focus-lost" => Ok(AutoSave::FocusLost),
                other => Err(serde::de::Error::unknown_variant(
                    other,
                    &["off", "interval", "focus_lost"],
                )),
            },
        }
    }
}

/// Editor-session behaviors: periodic autosave, sticky scroll, and
/// cross-session persistent undo (T149).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
#[non_exhaustive]
pub struct EditorBehaviorSettings {
    /// When to save dirty file-backed buffers on their own: `"off"`,
    /// `"interval"` (the active buffer every few seconds) or `"focus_lost"`
    /// (every buffer when the terminal loses focus, T628). The old `true` /
    /// `false` still load, as `"interval"` / `"off"`.
    pub auto_save: AutoSave,
    /// Pin the enclosing scope's header line at the top of the editor while
    /// scrolling (sticky scroll).
    pub sticky_scroll: bool,
    /// Persist each file's undo tree across sessions (restored on reopen when the
    /// file content still matches).
    pub persistent_undo: bool,
    /// How many timestamped snapshots Local History (T720) keeps per file; one
    /// is taken on each save that changed the text, and File -> Local History
    /// browses them. `0` turns Local History off.
    pub local_history_keep: usize,
    /// Ask before opening a file larger than this many megabytes (T571); `0`
    /// sets no limit of its own. A file over 500 MiB always asks, with a memory
    /// warning, and one over 1 GiB opens in the Large File Viewer (T830).
    pub large_file_mb: u64,
    /// How long, in milliseconds, an input may take to reach the screen before
    /// Vix records it as a stall (T921): one line in `stalls.log` in Vix's
    /// state directory, local only, and a note in Messages the first time in a
    /// session. `0` turns the record off.
    pub stall_threshold_ms: u64,
    /// Path globs that open read-only (T662): dependency and toolchain sources
    /// Go to Definition lands in. `~/` is the home directory and `**` spans
    /// directories; View → Read Only still unlocks a tab.
    pub read_only_paths: Vec<String>,
    /// Path globs the session never records (T662), such as Git's
    /// `COMMIT_EDITMSG`, so they never reopen at a stale cursor.
    pub ephemeral_paths: Vec<String>,
}

/// Default `read_only_paths`: Rust, Nix, Homebrew, Node and Python dependency
/// trees.
fn default_read_only_paths() -> Vec<String> {
    [
        "~/.cargo/registry/**",
        "~/.cargo/git/**",
        "~/.rustup/**",
        "/nix/store/**",
        "/opt/homebrew/Cellar/**",
        "/usr/local/Cellar/**",
        "**/node_modules/**",
        "**/site-packages/**",
    ]
    .map(String::from)
    .to_vec()
}

impl Default for EditorBehaviorSettings {
    fn default() -> Self {
        EditorBehaviorSettings {
            auto_save: AutoSave::Off,
            sticky_scroll: true,
            persistent_undo: true,
            local_history_keep: 50,
            large_file_mb: 50,
            stall_threshold_ms: 500,
            read_only_paths: default_read_only_paths(),
            ephemeral_paths: vec!["**/.git/**".to_string()],
        }
    }
}

/// Typing-time behaviors: `.editorconfig` overrides, bracket/quote
/// auto-pairing, and spellcheck underlines (T149).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
#[non_exhaustive]
pub struct TypingSettings {
    /// Apply `.editorconfig` rules (indent style/size, trim/final-newline on save)
    /// for opened files, overriding the global settings per file. On by default.
    pub editorconfig: bool,
    /// How many lines at the start and at the end of a file to search for
    /// Vim modelines (`vim: set ts=4 sw=4 et:`); an Emacs `-*- … -*-` line and
    /// `Local Variables:` block are read too. A modeline overrides the file's
    /// `.editorconfig` and the settings. `0` turns modelines off.
    pub modeline_lines: usize,
    /// Auto-insert the matching closer when an opening bracket/quote is typed (and
    /// delete both with Backspace inside an empty pair). On by default.
    pub auto_pair: bool,
    /// Underline misspelled words in comments and strings.
    pub spellcheck: bool,
}

impl Default for TypingSettings {
    fn default() -> Self {
        TypingSettings {
            editorconfig: true,
            modeline_lines: 5,
            auto_pair: true,
            spellcheck: false,
        }
    }
}

/// What happens when Vix starts (T149): restoring the previous session, and
/// showing the first-run welcome dialog.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
#[non_exhaustive]
pub struct StartupSettings {
    /// Reopen the previous session (open files, focused tab, cursor positions)
    /// when Vix is launched in a workspace with no file given on the command
    /// line. The session is saved per workspace root in `session.toml`.
    pub restore_session: bool,
    /// Show the welcome dialog on launch. Vix sets it to `false` and saves the
    /// settings as soon as the dialog has been shown once, so it appears on the
    /// first run only; set it back to `true` to see it again.
    pub show_welcome_dialog: bool,
    /// Hot exit (T629): back up each unsaved buffer to `<config>/backup/`
    /// while idle and on quit, and offer the backup (with a diff) when the
    /// file is next opened. A clean save deletes the backup.
    pub hot_exit: bool,
}

impl Default for StartupSettings {
    fn default() -> Self {
        StartupSettings {
            restore_session: true,
            show_welcome_dialog: true,
            hot_exit: true,
        }
    }
}

/// Whole-subsystem on/off switches (T149): the LSP client, the modal
/// (Vim-style) editing engine, and inline git blame.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
#[non_exhaustive]
pub struct SubsystemSettings {
    /// Master switch for Language Server Protocol features (diagnostics, hover,
    /// go-to-definition, completion). When off, no servers are launched.
    pub lsp_enabled: bool,
    /// Use `vix-modal`'s real mode engine (Normal/Insert/Visual/Visual Line,
    /// composable operators, counts, registers, text objects, dot-repeat) for
    /// the Vi and Spacemacs keymaps' Normal-mode vocabulary, instead of the
    /// original flat binding table. On by default since T115 shipped the
    /// full v1 slice (improvement plan T112–T115); a few real-Vim nuances
    /// are still deliberately unimplemented (see
    /// `crates/vix-modal/spec/index.md`'s own § Rollout and its T112–T115
    /// status notes) — turn this off to fall back to the original table if
    /// one of them matters to you.
    pub modal_engine: bool,
    /// Show the git blame for the cursor's line inline (dimmed, end of line). Off
    /// by default; toggle via **Git → Toggle Inline Blame**.
    pub inline_blame: bool,
}

impl Default for SubsystemSettings {
    fn default() -> Self {
        SubsystemSettings {
            lsp_enabled: true,
            modal_engine: true,
            inline_blame: false,
        }
    }
}

/// Language-server completion behavior (T612). Its own group rather than a
/// fourth bool in [`SubsystemSettings`], which holds whole-subsystem
/// switches, not per-feature behavior.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
#[non_exhaustive]
pub struct CompletionSettings {
    /// Request LSP completion automatically while typing an identifier or a
    /// server trigger character (debounced), instead of only on `Ctrl+Space`.
    /// On by default.
    pub lsp_auto_complete: bool,
    /// Ask the language server to format as you type (T624): after a
    /// character the server lists in `documentOnTypeFormattingProvider`
    /// (such as `;`, `}` or Enter), send `textDocument/onTypeFormatting` and
    /// apply the returned edits. Off by default.
    pub format_on_type: bool,
}

impl Default for CompletionSettings {
    fn default() -> Self {
        CompletionSettings {
            lsp_auto_complete: true,
            format_on_type: false,
        }
    }
}

/// One configured language server (a `lsp_servers` entry).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LspServer {
    /// LSP `languageId` sent in `didOpen` (e.g. `"rust"`, `"python"`).
    pub language_id: String,
    /// File extensions (without the dot) this server handles, e.g. `["rs"]`.
    pub extensions: Vec<String>,
    /// Launch command: program then args, e.g. `["rust-analyzer"]`.
    pub command: Vec<String>,
}

/// Default cap for [`Settings::recent_files`] (the `recent_files_max` setting).
pub const MAX_RECENT_FILES: usize = 15;

impl Default for Settings {
    fn default() -> Self {
        Settings {
            gutter: GutterSettings::default(),
            editor_visual: EditorVisualSettings::default(),
            prose: ProseSettings::default(),
            panels: PanelSettings::default(),
            secondary_panels: SecondaryPanelSettings::default(),
            viewport: ViewportSettings::default(),
            scrollbar: ScrollbarSettings::default(),
            misc: MiscSettings::default(),
            save: SaveSettings::default(),
            commit: CommitSettings::default(),
            editor_behavior: EditorBehaviorSettings::default(),
            typing: TypingSettings::default(),
            startup: StartupSettings::default(),
            subsystems: SubsystemSettings::default(),
            language_features: LanguageFeatureSettings::default(),
            completion: CompletionSettings::default(),
            accessibility: AccessibilitySettings::default(),
            explorer_delete: "trash".to_string(),
            review_view: "inline".to_string(),
            remote_agent: "installed".to_string(),
            git_gutter_base: "head".to_string(),
            smart_commit: "ask".to_string(),
            oc_engine: "auto".to_string(),
            oc_mode: "full".to_string(),
            clipboard_provider: "auto".to_string(),
            inline_diagnostics: "cursor-line".to_string(),
            inline_completion: "off".to_string(),
            bottom_dock_height: 9,
            scrollback: 1000,
            terminal_scrollback: 2000,
            indent_style: "spaces".to_string(),
            tab_width: 4,
            wrap_column: 80,
            theme: "dark".to_string(),
            theme_light: "light".to_string(),
            theme_dark: "dark".to_string(),
            locale: "en".to_string(),
            bidi: "auto".to_string(),
            mirror_layout: "auto".to_string(),
            keymap: "apple".to_string(),
            explorer_width: 24,
            messages_width: 26,
            outline_width: 28,
            debug_width: 36,
            recent_files: Vec::new(),
            recent_files_max: MAX_RECENT_FILES,
            command_recents: Vec::new(),
            dictionary_path: String::new(),
            lsp_servers: Vec::new(),
            lsp_preferred: std::collections::BTreeMap::new(),
            contacts_dir: String::new(),
            org_capture_templates: default_capture_templates(),
            org_priority_highest: '0',
            org_priority_lowest: '9',
            org_priority_default: '0',
            org_agenda_files: Vec::new(),
            time_zone: "UTC".to_string(),
            calendar_first_weekday: "monday".to_string(),
            // Placeholders are quoted by `ai_command_line` (single-quoted on
            // Unix, double-quoted on Windows — T547), so the template must
            // NOT add quotes of its own (doing so would let chat text break
            // out and inject shell commands).
            ai: "on".to_string(),
            ai_command: "claude -p {prompt}".to_string(),
            ai_provider: "cli".to_string(),
            ai_endpoint: String::new(),
            ai_model: String::new(),
            ai_api_key_command: String::new(),
            ai_agents: Vec::new(),
            debug_adapters: Vec::new(),
            test_command: "cargo test".to_string(),
            test_width: 40,
            project_snippets: "config/snippets/snippets.json".to_string(),
            coverage_path: String::new(),
            db_connections: Vec::new(),
            db_environments: std::collections::BTreeMap::new(),
            db_mcp_shared: std::collections::BTreeMap::new(),
            im: ImSettings::default(),
            hl7: Hl7Settings::default(),
            http: HttpSettings::default(),
            jupyter_confirm_evaluate: "untrusted".to_string(),
            jupyter_kernels: std::collections::BTreeMap::new(),
            languages: std::collections::BTreeMap::new(),
        }
    }
}

impl Settings {
    /// Load settings from the user's config directory, falling back to
    /// [`Settings::default`] on any error (missing file, parse failure, …)
    /// and discarding it. Prefer [`Settings::try_load`] when the caller can
    /// report a failure to the user; this exists for callers (tests, simple
    /// embedders) that don't need to.
    #[must_use]
    pub fn load() -> Settings {
        Self::try_load().unwrap_or_default()
    }

    /// Load settings from the user's config directory.
    ///
    /// # Errors
    ///
    /// Returns the underlying error only for a genuine failure — a *missing*
    /// file is not one of them (`confy` transparently returns
    /// [`Settings::default`] and writes it out for next time); this fires
    /// only for something like a real TOML syntax error in an existing file
    /// (Run H, T537), meaning the user's actual settings are about to be
    /// silently discarded in favor of defaults unless the caller reports it.
    pub fn try_load() -> Result<Settings, confy::ConfyError> {
        vix_fileops::user_dirs::load(APP_NAME, CONFIG_NAME)
    }

    /// Load settings from an explicit file, falling back to
    /// [`Settings::default`] on any error (missing file, parse failure, …)
    /// and discarding it. Used by tests and embedders that keep a config
    /// outside the user's config directory; [`Settings::load`] is the normal
    /// entry point. Prefer [`Settings::try_load_from`] when the caller can
    /// report a failure.
    #[must_use]
    pub fn load_from(path: &std::path::Path) -> Settings {
        Self::try_load_from(path).unwrap_or_default()
    }

    /// [`Settings::load_from`], reporting a genuine failure instead of
    /// discarding it — see [`Settings::try_load`]'s doc comment for what
    /// counts as one (a missing file does not).
    ///
    /// # Errors
    ///
    /// Returns the underlying error on a genuine load failure.
    pub fn try_load_from(path: &std::path::Path) -> Result<Settings, confy::ConfyError> {
        confy::load_path(path)
    }

    /// The string Tab inserts: a tab character for `indent_style = "tabs"`, else
    /// [`Settings::tab_width`] spaces. An empty width falls back to one space.
    #[must_use]
    pub fn indent_string(&self) -> String {
        if self.indent_style == "tabs" {
            "\t".to_string()
        } else {
            " ".repeat(self.tab_width.max(1))
        }
    }

    /// Whether AI features may run (T730): [`ai`](Self::ai) is `"on"`, ignoring
    /// case and surrounding whitespace. Anything else — `"off"`, a typo —
    /// turns AI off, so a mistyped value never sends a prompt anywhere.
    #[must_use]
    pub fn ai_enabled(&self) -> bool {
        self.ai.trim().eq_ignore_ascii_case("on")
    }

    /// Build the shell command the AI menu runs for `prompt` over the input text
    /// stored at `file`, expanding the [`ai_command`](Self::ai_command) template.
    ///
    /// `{prompt}` and `{file}` are substituted as quoted strings so that a chat
    /// message — free user text, e.g. containing `"`, `` ` ``, `$(…)`, `&`, or
    /// `;` — cannot break out of its argument and inject shell commands when the
    /// result is run via the platform's own shell (`sh -c` on Unix, `cmd /C` on
    /// Windows, T547 — `sh_single_quote`/`cmd_double_quote` respectively;
    /// `cmd.exe` has no quoting mechanism as airtight as POSIX single quotes, so
    /// the Windows form is a best effort, not a proof). Because the placeholders
    /// arrive pre-quoted, templates must **not** wrap them in quotes of their own
    /// (the built-in default does not); quotes a template puts directly around
    /// one anyway (`"{prompt}"`, `'{file}'`) are dropped first
    /// ([`unquote_placeholders`]), since inside the template's own `"…"` a
    /// shell would still expand the prompt's `$(…)`. If the template contains `{file}` it is
    /// substituted; otherwise the text is fed on stdin via an appended redirect
    /// (`<` on Unix; `cmd.exe`'s own `<` redirection works identically for this
    /// simple case). An empty template falls back to the default `claude`
    /// invocation.
    #[must_use]
    pub fn ai_command_line(&self, prompt: &str, file: &str) -> String {
        let template = if self.ai_command.trim().is_empty() {
            "claude -p {prompt}"
        } else {
            self.ai_command.as_str()
        };
        #[cfg(windows)]
        let quote = cmd_double_quote;
        #[cfg(not(windows))]
        let quote = sh_single_quote;
        let template = unquote_placeholders(template);
        let has_file = template.contains("{file}");
        let quoted_prompt = quote(prompt);
        let quoted_file = quote(file);
        // Single-pass substitution so a `{file}` substring inside `prompt`
        // is never re-expanded into the quoted prompt (which would invert
        // shell quote parity and suppress the stdin redirect).
        let mut out = String::with_capacity(template.len());
        let mut rest = template.as_str();
        while !rest.is_empty() {
            let next_prompt = rest.find("{prompt}");
            let next_file = rest.find("{file}");
            let pick = match (next_prompt, next_file) {
                (Some(p), Some(f)) if p <= f => Some(("{prompt}", quoted_prompt.as_str())),
                (Some(_), None) => Some(("{prompt}", quoted_prompt.as_str())),
                (_, Some(_)) => Some(("{file}", quoted_file.as_str())),
                (None, None) => None,
            };
            if let Some((needle, value)) = pick
                && let Some((head, tail)) = rest.split_once(needle)
            {
                out.push_str(head);
                out.push_str(value);
                rest = tail;
            } else {
                out.push_str(rest);
                break;
            }
        }
        if has_file {
            out
        } else {
            format!("{out} < {quoted_file}")
        }
    }

    /// Persist settings to the user's config directory. `config.toml` can
    /// carry sensitive content (e.g. a custom `ai_command` template with an
    /// embedded API key), so on Unix it's narrowed to owner-only after each
    /// save (T133) — best-effort, and not perfectly race-free at creation
    /// time (`confy` gives no hook to choose the mode as the file is made,
    /// only after), but this is a single-user local desktop config
    /// directory, not a shared or network-exposed one.
    ///
    /// # Errors
    ///
    /// Returns a [`confy::ConfyError`] if the config directory cannot be
    /// created or the file cannot be written/serialized.
    pub fn save(&self) -> Result<(), confy::ConfyError> {
        vix_fileops::user_dirs::store(APP_NAME, CONFIG_NAME, self)?;
        if let Some(path) = Self::config_path() {
            vix_fileops::restrict_to_owner(&path);
        }
        Ok(())
    }

    /// Persist settings to an explicit file (the counterpart of
    /// [`Settings::load_from`]); parent directories are created as needed.
    /// Narrowed to owner-only on Unix, same as [`Settings::save`].
    ///
    /// # Errors
    ///
    /// Returns a [`confy::ConfyError`] if the file cannot be written or
    /// serialized.
    pub fn save_to(&self, path: &std::path::Path) -> Result<(), confy::ConfyError> {
        confy::store_path(path, self)?;
        vix_fileops::restrict_to_owner(path);
        Ok(())
    }

    /// The on-disk settings file path (e.g. `~/.config/vix/config.toml`), or
    /// `None` if the config location cannot be determined.
    #[must_use]
    pub fn config_path() -> Option<std::path::PathBuf> {
        vix_fileops::user_dirs::config_file(APP_NAME, CONFIG_NAME)
    }

    /// Vix's directory under the platform data directory (for example
    /// `~/.local/share/vix`), or `None` if the home directory cannot be found.
    /// Used for data that is not configuration, such as IM history (T755).
    #[must_use]
    pub fn data_dir() -> Option<std::path::PathBuf> {
        vix_fileops::user_dirs::data_dir(APP_NAME)
    }

    /// Directory holding custom JSON themes (`<config dir>/themes/`), or `None`
    /// if the config location cannot be determined.
    #[must_use]
    pub fn themes_dir() -> Option<std::path::PathBuf> {
        Self::config_path().and_then(|p| p.parent().map(|d| d.join("themes")))
    }

    /// Directory holding global user `.rhai` scripts (`<config dir>/scripts/`),
    /// or `None` if the config location cannot be determined. See
    /// `crates/vix-script/spec/index.md`, "Script discovery".
    #[must_use]
    pub fn scripts_dir() -> Option<std::path::PathBuf> {
        Self::config_path().and_then(|p| p.parent().map(|d| d.join("scripts")))
    }

    /// The Rhai plugin lock (`<config dir>/plugins.lock`, T637), or `None` if
    /// the config location cannot be determined. See
    /// `crates/vix-script/spec/index.md`, "Plugins".
    #[must_use]
    pub fn plugins_lock_path() -> Option<std::path::PathBuf> {
        Self::config_path().and_then(|p| p.parent().map(|d| d.join("plugins.lock")))
    }

    /// File holding the user's personal spellcheck word list, one word per line
    /// (`<config dir>/user_dictionary.txt`), or `None` if the config location
    /// cannot be determined. Words added via the spell-suggest popup persist here.
    #[must_use]
    pub fn user_dictionary_path() -> Option<std::path::PathBuf> {
        Self::config_path().and_then(|p| p.parent().map(|d| d.join("user_dictionary.txt")))
    }

    /// File holding saved keyboard macros (`<config dir>/macros.toml`), or `None`
    /// if the config location cannot be determined.
    #[must_use]
    pub fn macros_path() -> Option<std::path::PathBuf> {
        Self::config_path().and_then(|p| p.parent().map(|d| d.join("macros.toml")))
    }

    /// File holding the user's persisted key binding overrides
    /// (`<config dir>/keybindings.toml`), or `None` if the config location
    /// cannot be determined. See `crates/vix-keybindings/spec/index.md`,
    /// "Persisted user overrides".
    #[must_use]
    pub fn keybindings_path() -> Option<std::path::PathBuf> {
        Self::config_path().and_then(|p| p.parent().map(|d| d.join("keybindings.toml")))
    }
}

/// `template` with any `"…"` or `'…'` written directly around a `{prompt}`
/// or `{file}` placeholder removed: [`Settings::ai_command_line`] quotes the
/// substituted value itself, and a value already single-quoted inside the
/// template's own double quotes is not protected (`sh` still expands `$(…)`
/// there, and `cmd.exe` sees `""…""`).
#[must_use]
pub fn unquote_placeholders(template: &str) -> String {
    let mut out = template.to_string();
    for placeholder in ["{prompt}", "{file}"] {
        for q in ['"', '\''] {
            out = out.replace(&format!("{q}{placeholder}{q}"), placeholder);
        }
    }
    out
}

/// Quote `s` as a single POSIX shell token using single quotes, escaping any
/// embedded single quote as `'\''`. The result is inert under `sh -c`: nothing
/// inside is expanded, so it is safe to interpolate untrusted text into a
/// command line.
fn sh_single_quote(s: &str) -> String {
    // SET-F1: the capacity is only a hint, so a size that does not fit is 0.
    let mut out = String::with_capacity(s.len().checked_add(2).unwrap_or(0));
    out.push('\'');
    for c in s.chars() {
        if c == '\'' {
            out.push_str("'\\''");
        } else {
            out.push(c);
        }
    }
    out.push('\'');
    out
}

/// Quote `s` as a single token for a `cmd.exe /C "…"` command line (the
/// Windows sibling of [`sh_single_quote`], T547). `cmd.exe` has no quoting
/// mechanism as airtight as POSIX single quotes — this is a best effort, not
/// a proof, verified against a real `cmd.exe` (not just string assertions;
/// see `tui/tests/integration/ai.rs`'s `#[cfg(windows)]` block):
///
/// - wraps in `"…"`, which suppresses `cmd.exe`'s own `&`/`|`/`<`/`>`/`(`/`)`
///   metacharacters for as long as the quoted region stays open;
/// - replaces an embedded `"` with `'` rather than escaping it as `\"` —
///   `cmd.exe`'s own line-scanning parser toggles quoted/unquoted on
///   *every* literal `"` it sees, with no backslash-escape concept at all
///   (that convention belongs to the *called* program's own argv parsing,
///   which never even sees this text — `cmd.exe`'s scan for `&`/`|`/`<`/`>`
///   happens first). A `\"` therefore still closes the quoted region early,
///   just as an unescaped `"` would, silently exposing whatever comes next
///   to real metacharacter interpretation — found via a real Windows CI
///   failure, not reasoned out in the abstract: an adversarial prompt with
///   an embedded `"` let a later `>` get parsed as a real output redirect.
///   There is no way to keep an embedded `"` both literal and inside a
///   quoted region under `cmd.exe`'s own parser, so it is replaced outright
///   rather than half-escaped into a false sense of safety;
/// - escapes `%` as `%%`, which `cmd.exe`'s `/C` parser (like a batch file)
///   collapses to a literal `%` without triggering `%VAR%` environment
///   expansion — verified, not folklore: an unescaped `%` here would let
///   interpolated text read (and leak into the command output) any
///   environment variable whose name it happens to spell;
/// - replaces an embedded CR/LF with a space, so a multi-line prompt can't
///   be read as more than one `cmd.exe` statement.
#[cfg(any(windows, test))]
fn cmd_double_quote(s: &str) -> String {
    // SET-F1: the capacity is only a hint, so a size that does not fit is 0.
    let mut out = String::with_capacity(s.len().checked_add(2).unwrap_or(0));
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push('\''),
            '%' => out.push_str("%%"),
            '\r' | '\n' => out.push(' '),
            _ => out.push(c),
        }
    }
    // Double any run of backslashes immediately before the closing quote
    // (T562): this string is neutral to `cmd.exe`'s own line-scanning
    // parser (handled above), but the *child process's* own argv parser
    // (the standard MSVCRT/`CommandLineToArgvW` convention every normal
    // Windows program uses) treats an *odd* number of backslashes right
    // before a `"` as escaping that quote into a literal character rather
    // than a delimiter -- without this, a value ending in a lone `\`
    // (reachable from ordinary buffer content, e.g. a Windows-style path)
    // would leave the child's parser reading the closing quote below as
    // still inside the argument, silently absorbing whatever the template
    // placed after it into this same argument instead of treating it
    // separately.
    let trailing_backslashes = out.chars().rev().take_while(|&c| c == '\\').count();
    for _ in 0..trailing_backslashes {
        out.push('\\');
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::{
        AutoSave, CompletionSettings, EditorBehaviorSettings, GutterSettings, PanelSettings,
        SaveSettings, SecondaryPanelSettings, Settings, SubsystemSettings, TypingSettings,
        ViewportSettings, cmd_double_quote, sh_single_quote, unquote_placeholders,
    };
    use crate::EntryType;

    /// The accessibility keys: an old config (none of them) gets the terminal
    /// cursor following the focus and screen-reader mode off; each cursor
    /// mode survives a save and reload.
    #[test]
    fn accessibility_defaults_and_cursor_modes_round_trip() {
        use super::TerminalCursor;
        let old: Settings = toml::from_str("time_zone = \"UTC\"\n").unwrap();
        assert_eq!(old.accessibility.terminal_cursor, TerminalCursor::Follow);
        assert!(old.accessibility.terminal_cursor.follows_focus());
        assert!(!old.accessibility.screen_reader);
        for (name, mode) in [
            ("follow", TerminalCursor::Follow),
            ("steady", TerminalCursor::Steady),
            ("hidden", TerminalCursor::Hidden),
        ] {
            let src = format!("terminal_cursor = \"{name}\"\nscreen_reader = true\n");
            let s: Settings = toml::from_str(&src).unwrap();
            assert_eq!(s.accessibility.terminal_cursor, mode);
            assert!(s.accessibility.screen_reader);
            let again: Settings = toml::from_str(&toml::to_string(&s).unwrap()).unwrap();
            assert_eq!(again.accessibility.terminal_cursor, mode);
        }
        assert!(!TerminalCursor::Hidden.follows_focus());
    }

    /// T797: a config written before the first-weekday setting keeps the
    /// Monday start, and a chosen day survives a save and reload.
    #[test]
    fn calendar_first_weekday_defaults_to_monday_and_round_trips() {
        let old: Settings = toml::from_str("time_zone = \"UTC\"\n").unwrap();
        assert_eq!(old.calendar_first_weekday, "monday");
        for day in [
            "monday",
            "tuesday",
            "wednesday",
            "thursday",
            "friday",
            "saturday",
            "sunday",
        ] {
            let src = format!("calendar_first_weekday = \"{day}\"\n");
            let s: Settings = toml::from_str(&src).unwrap();
            let again: Settings = toml::from_str(&toml::to_string(&s).unwrap()).unwrap();
            assert_eq!(again.calendar_first_weekday, day);
        }
    }

    /// T781: a legacy config (no `[db_environments]` table) loads with every
    /// connection `local`, and survives a save and reload unchanged.
    #[test]
    fn legacy_db_connections_load_as_local_and_round_trip() {
        let src = "[[db_connections]]\nname = \"app\"\nkind = \"sqlite\"\nfile = \"a.db\"\n";
        let s: Settings = toml::from_str(src).unwrap();
        assert_eq!(s.db_connections[0].name, "app");
        assert!(s.db_environments.is_empty());
        assert_eq!(
            s.db_environments.get("app").copied().unwrap_or_default(),
            crate::Environment::Local
        );
        let saved = toml::to_string(&s).unwrap();
        let again: Settings = toml::from_str(&saved).unwrap();
        assert_eq!(again.db_connections, s.db_connections);
        assert!(again.db_environments.is_empty());
        assert!(
            again.db_mcp_shared.is_empty(),
            "nothing is shared by default"
        );
    }

    /// T584: the DB, debug-adapter and org-capture sections are plain data owned by
    /// this crate, so a config carrying every one of them survives a load → save
    /// round trip unchanged even in a build that omits those capabilities.
    #[test]
    fn config_with_every_capability_section_round_trips() {
        let src = r#"
[[db_connections]]
name = "prod"
kind = "postgres"
host = "db.example.com"
port = "5433"
user = "admin"
database = "app"
writable = true
password_command = "pass show db/prod"
ssh_host = "jump.example.com"
sslmode = "verify-full"

[db_environments]
prod = "production"

[db_mcp_shared]
prod = true

[[debug_adapters]]
adapter_id = "codelldb"
extensions = ["rs", "c"]
command = ["codelldb", "--port", "0"]

[debug_adapters.launch]
program = "{program}"

[debug_adapters.attach]
processId = "4242"

[[org_capture_templates]]
key = "j"
description = "Journal"
entry_type = "check-item"
target = "file+datetree:journal.org"
template = "- [ ] %^{What}"
prepend = true
empty_lines = 1
immediate_finish = true
clock_in = true
"#;
        let first: Settings = toml::from_str(src).unwrap();
        assert_eq!(first.db_connections[0].host, "db.example.com");
        assert_eq!(first.debug_adapters[0].launch["program"], "{program}");
        assert_eq!(first.debug_adapters[0].attach["processId"], "4242");
        assert_eq!(
            first.org_capture_templates[0].entry_type,
            EntryType::CheckItem
        );
        let saved = toml::to_string(&first).unwrap();
        let second: Settings = toml::from_str(&saved).unwrap();
        assert_eq!(toml::to_string(&second).unwrap(), saved);
        assert_eq!(second.db_connections, first.db_connections);
        assert_eq!(
            second.db_environments.get("prod"),
            Some(&crate::Environment::Production)
        );
        assert_eq!(second.db_mcp_shared.get("prod"), Some(&true));
        assert_eq!(second.org_capture_templates, first.org_capture_templates);
        assert_eq!(
            second.debug_adapters[0].command,
            first.debug_adapters[0].command
        );
        assert_eq!(
            second.debug_adapters[0].attach,
            first.debug_adapters[0].attach
        );
    }

    #[test]
    fn ai_switch_defaults_on_and_fails_closed() {
        let mut s = Settings::default();
        assert_eq!(s.ai, "on");
        assert!(s.ai_enabled());
        s.ai = " ON ".to_string();
        assert!(s.ai_enabled());
        for off in ["off", "OFF", "", "no", "of"] {
            s.ai = off.to_string();
            assert!(!s.ai_enabled(), "{off:?} should turn AI off");
        }
        let parsed: Settings = toml::from_str("ai = \"off\"\n").expect("parse");
        assert!(!parsed.ai_enabled());
    }

    #[test]
    fn t124_ai_provider_defaults_to_cli_with_no_http_config() {
        let s = Settings::default();
        assert_eq!(s.ai_provider, "cli");
        assert_eq!(s.ai_endpoint, "");
        assert_eq!(s.ai_model, "");
        assert_eq!(s.ai_api_key_command, "");
    }

    /// `ai_command_line` quotes with `sh_single_quote` on Unix, `cmd_double_quote`
    /// on Windows (T547) — same function `ai_command_line` itself picks by, so
    /// these tests check the platform-appropriate quoting rather than assume one.
    fn quote(s: &str) -> String {
        #[cfg(windows)]
        {
            cmd_double_quote(s)
        }
        #[cfg(not(windows))]
        {
            sh_single_quote(s)
        }
    }

    /// A template that quotes a placeholder itself must not undo the
    /// quoting: `claude -p "{prompt}"` would put the single-quoted prompt
    /// inside double quotes, where `$(…)` still runs.
    #[test]
    fn a_template_quoting_its_own_placeholders_is_still_safe() {
        let evil = "$(touch /tmp/pwned) `id` \" ' ;";
        for template in [
            "claude -p \"{prompt}\" \"{file}\"",
            "claude -p '{prompt}' '{file}'",
            "claude -p {prompt} {file}",
        ] {
            let s = Settings {
                ai_command: template.to_string(),
                ..Settings::default()
            };
            assert_eq!(
                s.ai_command_line(evil, "/tmp/in.txt"),
                format!("claude -p {} {}", quote(evil), quote("/tmp/in.txt")),
                "{template}"
            );
        }
        assert_eq!(
            unquote_placeholders("a \"x{prompt}\" b"),
            "a \"x{prompt}\" b"
        );
    }

    #[test]
    fn default_ai_command_quotes_prompt_and_stdin_file() {
        let s = Settings::default();
        assert_eq!(
            s.ai_command_line("Summarize this text.", "/tmp/in.txt"),
            format!(
                "claude -p {} < {}",
                quote("Summarize this text."),
                quote("/tmp/in.txt")
            )
        );
    }

    #[test]
    fn custom_ai_command_with_file_placeholder_substitutes_quoted_path() {
        let s = Settings {
            ai_command: "codex exec {prompt} {file}".to_string(),
            ..Settings::default()
        };
        assert_eq!(
            s.ai_command_line("Explain this text.", "/tmp/in.txt"),
            format!(
                "codex exec {} {}",
                quote("Explain this text."),
                quote("/tmp/in.txt")
            )
        );
    }

    #[test]
    fn empty_ai_command_falls_back_to_default() {
        let s = Settings {
            ai_command: "   ".to_string(),
            ..Settings::default()
        };
        assert_eq!(
            s.ai_command_line("Define this text.", "/tmp/in.txt"),
            format!(
                "claude -p {} < {}",
                quote("Define this text."),
                quote("/tmp/in.txt")
            )
        );
    }

    #[test]
    fn prompt_cannot_inject_shell_commands() {
        let s = Settings::default();
        // A chat message packed with shell metacharacters must remain a single,
        // inert argument — no unescaped `$(`, backtick, `;`, `"`, or `&` breakout.
        let evil = "\"; rm -rf ~; echo $(id) `whoami` & echo %PATH%";
        let cmd = s.ai_command_line(evil, "/tmp/in.txt");
        assert!(cmd.starts_with("claude -p "), "{cmd}");
        assert!(cmd.contains(&quote(evil)), "{cmd}");
    }

    #[test]
    fn sh_single_quote_escapes_embedded_single_quotes() {
        assert_eq!(sh_single_quote("a'b"), "'a'\\''b'");
        assert_eq!(sh_single_quote("plain"), "'plain'");
        assert_eq!(sh_single_quote("$(x)`y`"), "'$(x)`y`'");
    }

    #[test]
    fn cmd_double_quote_escapes_quotes_percents_and_newlines() {
        // An embedded `"` is replaced with `'`, not escaped as `\"` --
        // `cmd.exe`'s own parser toggles quote state on every literal `"`
        // regardless of a preceding backslash, so `\"` would still end the
        // quoted region early (T547, found via real Windows CI).
        assert_eq!(cmd_double_quote(r#"a"b"#), r#""a'b""#);
        assert_eq!(cmd_double_quote("plain"), "\"plain\"");
        assert_eq!(cmd_double_quote("100%"), "\"100%%\"");
        // CRLF becomes two spaces (CR and LF each map to one) -- harmless,
        // just confirms neither survives to be read as a line break.
        assert_eq!(
            cmd_double_quote("line1\nline2\r\nline3"),
            "\"line1 line2  line3\""
        );
        // cmd.exe's own metacharacters are neutralized by the outer quotes
        // alone -- confirm they pass through unescaped (only `"`, `%`, and
        // CR/LF get special handling).
        assert_eq!(cmd_double_quote("a & b | c"), "\"a & b | c\"");
    }

    #[test]
    fn cmd_double_quote_doubles_a_trailing_backslash_run() {
        // T562: a lone trailing `\` must become `\\` (even count) so the
        // *child process's* own argv parser -- which does understand
        // backslash+quote escaping, unlike cmd.exe's own line-scanning --
        // reads the closing quote as a real delimiter, not an escaped
        // literal. Reachable from an ordinary Windows-style path ending in
        // a bare backslash.
        assert_eq!(cmd_double_quote(r"C:\Users\me\"), r#""C:\Users\me\\""#);
        // An even run already survives untouched (already balanced).
        assert_eq!(cmd_double_quote(r"a\\"), r#""a\\\\""#);
        // No trailing backslash at all: nothing to double.
        assert_eq!(cmd_double_quote("plain"), "\"plain\"");
        // A backslash that isn't at the very end is untouched -- only the
        // run immediately before the closing quote matters.
        assert_eq!(cmd_double_quote(r"a\b"), r#""a\b""#);
    }

    #[test]
    #[cfg(unix)]
    fn save_to_narrows_the_file_to_owner_only() {
        // config.toml can carry sensitive content (e.g. a custom ai_command
        // template with an embedded API key, T133) -- an explicit-path save
        // must come back owner-only regardless of umask.
        use std::os::unix::fs::PermissionsExt as _;
        let path =
            std::env::temp_dir().join(format!("vix-settings-mode-{}.toml", std::process::id()));
        let _ = std::fs::remove_file(&path);
        Settings::default().save_to(&path).unwrap();
        assert_eq!(
            std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        std::fs::remove_file(&path).ok();
    }

    /// T149: the whole point of `#[serde(flatten)]`-ing the bool groups
    /// instead of e.g. nesting them under real TOML tables (`[gutter]`,
    /// `[panels]`, …) is that `config.toml`'s on-disk shape doesn't change
    /// at all — every setting is still one flat top-level key, exactly as
    /// if `Settings` still declared it directly. A config file written by
    /// the *old*, pre-T149 schema (flat keys, no group nesting) must still
    /// load correctly, with the overridden keys taking effect and every
    /// other key (bool or not) falling back to its default via
    /// `#[serde(default)]` — including keys that now live in a different
    /// Rust struct than the top-level one.
    #[test]
    fn old_flat_config_format_still_loads_correctly() {
        let path = std::env::temp_dir().join(format!(
            "vix-settings-old-format-{}.toml",
            std::process::id()
        ));
        std::fs::write(
            &path,
            r#"
line_numbers = false
show_welcome_dialog = false
ai_diff_review = false
modal_engine = false
theme = "light"
"#,
        )
        .unwrap();
        let s = Settings::load_from(&path);
        std::fs::remove_file(&path).ok();

        // The five keys present in the old-format file took effect...
        assert!(!s.gutter.line_numbers, "line_numbers override applied");
        assert!(
            !s.startup.show_welcome_dialog,
            "show_welcome_dialog override applied"
        );
        assert!(!s.misc.ai_diff_review, "ai_diff_review override applied");
        assert!(!s.subsystems.modal_engine, "modal_engine override applied");
        assert_eq!(s.theme, "light");
        // ...and every key the old file didn't mention -- in every group,
        // not just the one two keys above happened to touch -- still
        // resolves to its real default, proving `#[serde(default)]`
        // reaches through the flatten boundary correctly.
        assert_eq!(
            s.gutter.show_whitespace,
            GutterSettings::default().show_whitespace
        );
        assert_eq!(
            s.panels.show_explorer,
            PanelSettings::default().show_explorer
        );
        assert_eq!(
            s.secondary_panels.show_status_bar,
            SecondaryPanelSettings::default().show_status_bar
        );
        assert_eq!(
            s.viewport.show_scrollbar,
            ViewportSettings::default().show_scrollbar
        );
        assert_eq!(
            s.save.format_on_save,
            SaveSettings::default().format_on_save
        );
        assert_eq!(
            s.editor_behavior.auto_save,
            EditorBehaviorSettings::default().auto_save
        );
        assert_eq!(s.typing.spellcheck, TypingSettings::default().spellcheck);
        assert_eq!(
            s.subsystems.lsp_enabled,
            SubsystemSettings::default().lsp_enabled
        );
        assert_eq!(
            s.completion.lsp_auto_complete,
            CompletionSettings::default().lsp_auto_complete
        );
        assert!(!s.completion.format_on_type);
        assert!(!s.commit.cleanup_on_commit, "cleanup on commit is opt-in");
    }

    #[test]
    fn try_load_from_distinguishes_a_missing_file_from_a_genuine_parse_error() {
        // T537 (Run H): a missing file must still transparently succeed
        // (confy writes out the default for next time) -- only a real parse
        // failure in a file that exists is a genuine error worth reporting.
        let dir = std::env::temp_dir().join(format!("vix-settings-tryload-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let missing = dir.join("does-not-exist.toml");
        assert!(
            Settings::try_load_from(&missing).is_ok(),
            "a missing file is not an error"
        );

        let broken = dir.join("broken.toml");
        std::fs::write(&broken, "theme = [this is not valid toml").unwrap();
        let err = Settings::try_load_from(&broken)
            .expect_err("a real TOML syntax error must be reported, not silently defaulted");
        assert!(
            err.to_string().to_lowercase().contains("toml"),
            "the error names what actually went wrong: {err}"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A full round trip (`Settings::default()` saved, then reloaded)
    /// preserves every field — sampled across every group plus a few
    /// non-bool fields, not just the ones the test above happened to
    /// override.
    #[test]
    fn default_settings_round_trip_through_toml_is_lossless() {
        let path = std::env::temp_dir().join(format!(
            "vix-settings-round-trip-{}.toml",
            std::process::id()
        ));
        let original = Settings::default();
        original.save_to(&path).unwrap();
        let reloaded = Settings::load_from(&path);
        std::fs::remove_file(&path).ok();

        assert_eq!(reloaded.gutter.line_numbers, original.gutter.line_numbers);
        assert_eq!(
            reloaded.editor_visual.rainbow_brackets,
            original.editor_visual.rainbow_brackets
        );
        assert_eq!(reloaded.panels.show_explorer, original.panels.show_explorer);
        assert_eq!(
            reloaded.secondary_panels.show_breadcrumbs,
            original.secondary_panels.show_breadcrumbs
        );
        assert_eq!(
            reloaded.viewport.show_minimap,
            original.viewport.show_minimap
        );
        assert_eq!(reloaded.misc.preview_tabs, original.misc.preview_tabs);
        assert_eq!(
            reloaded.save.trim_trailing_whitespace,
            original.save.trim_trailing_whitespace
        );
        assert_eq!(
            reloaded.editor_behavior.sticky_scroll,
            original.editor_behavior.sticky_scroll
        );
        assert_eq!(reloaded.typing.auto_pair, original.typing.auto_pair);
        assert_eq!(
            reloaded.startup.restore_session,
            original.startup.restore_session
        );
        assert_eq!(
            reloaded.subsystems.inline_blame,
            original.subsystems.inline_blame
        );
        assert_eq!(reloaded.theme, original.theme);
        assert_eq!(reloaded.tab_width, original.tab_width);
    }

    #[test]
    fn auto_save_loads_old_booleans_and_new_mode_names() {
        let load = |src: &str| {
            toml::from_str::<Settings>(src)
                .unwrap()
                .editor_behavior
                .auto_save
        };
        assert_eq!(load("auto_save = true\n"), AutoSave::Interval);
        assert_eq!(load("auto_save = false\n"), AutoSave::Off);
        assert_eq!(load("auto_save = \"focus_lost\"\n"), AutoSave::FocusLost);
        assert_eq!(load("auto_save = \"interval\"\n"), AutoSave::Interval);
        assert_eq!(load(""), AutoSave::Off);
        assert!(toml::from_str::<Settings>("auto_save = \"sometimes\"\n").is_err());
    }

    #[test]
    fn auto_save_round_trips_as_a_mode_name() {
        let mut s = Settings::default();
        s.editor_behavior.auto_save = AutoSave::FocusLost;
        let saved = toml::to_string(&s).unwrap();
        assert!(saved.contains("auto_save = \"focus_lost\""), "{saved}");
        let back: Settings = toml::from_str(&saved).unwrap();
        assert_eq!(back.editor_behavior.auto_save, AutoSave::FocusLost);
        assert!(back.editor_behavior.auto_save.is_on());
        assert!(!AutoSave::Off.is_on());
    }

    #[test]
    fn ai_command_line_does_not_reexpand_file_placeholder_inside_prompt() {
        let s = Settings::default();
        let line = s.ai_command_line("explain {file} please", "/tmp/in.txt");
        assert_eq!(
            line,
            format!(
                "claude -p {} < {}",
                quote("explain {file} please"),
                quote("/tmp/in.txt")
            )
        );
    }
}

#[cfg(test)]
mod http_settings_tests {
    use super::*;

    #[test]
    fn the_plain_http_cookie_opt_in_is_off_unless_written() {
        assert!(!Settings::default().http.allow_local_cookie);
        let missing: Settings = toml::from_str("theme = \"dark\"\n").unwrap();
        assert!(!missing.http.allow_local_cookie);
        let on: Settings = toml::from_str("[http]\nallow_local_cookie = true\n").unwrap();
        assert!(on.http.allow_local_cookie);
        let text = toml::to_string(&on).unwrap();
        assert!(
            text.contains("[http]") && text.contains("allow_local_cookie = true"),
            "{text}"
        );
    }
}
