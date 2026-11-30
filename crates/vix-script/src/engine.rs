//! The Rhai `Engine`: resource limits (§ Execution model) and the v1
//! native-function API (§ API v1), plus the types that carry a call's
//! request and result across the host boundary.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use rhai::module_resolvers::DummyModuleResolver;
use rhai::{AST, Dynamic, Engine, Scope};

use crate::catalog::Catalog;

/// One command a script registered via `register_command` at load time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Command {
    /// The script's own identifier for this command (unique within the
    /// script, not globally — the host namespaces it, e.g.
    /// `script:<stem>:<id>`, tasks.md T103).
    pub id: String,
    /// Palette label, shown **verbatim**: script-authored text is not routed
    /// through the host's `t!`/`locales/`, the same as a saved macro's name.
    /// A script that ships translations (§ Translations, T735) passes
    /// `tr("key")` here, so the label is already in the user's language.
    pub label: String,
    /// The script's `fn` name this command calls with no arguments when run.
    pub handler: String,
}

/// One key binding a script requested via `bind_key` at load time, naming a
/// command this same script already registered by [`Command::id`]. Whether
/// it actually wins the key — conflict handling against the real keymap —
/// is host wiring (`crates/vix-keybindings`, tasks.md T104a–j, complete)
/// built on `App::resolve_key_overrides`, not this crate's job; this only
/// records what the script asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyBinding {
    /// Key token in `vix-macros`' grammar (`C-`/`A-`/`S-` prefixes, e.g.
    /// `C-c`, `S-Tab`, `Enter`, `a`) — validated at registration time by
    /// [`vix_macros::decode_key`], so a malformed token is a load error
    /// (§ Error handling), not a binding that silently never fires.
    pub key_token: String,
    /// The [`Command::id`] this key should run.
    pub command_id: String,
}

/// A script that finished loading: its registrations (in registration
/// order) plus the compiled AST needed to invoke a handler later.
#[derive(Debug)]
pub struct LoadedScript {
    /// The script's file stem — its identity.
    pub stem: String,
    /// Commands registered at load time, in registration order.
    pub commands: Vec<Command>,
    /// Key bindings requested at load time, in registration order.
    pub bindings: Vec<KeyBinding>,
    ast: AST,
    /// The translations `tr` reads while this script's handlers run.
    catalog: Arc<Catalog>,
}

/// A script that failed to load — parsing, or the top-level
/// `register_command`/`bind_key` calls, raised an error. The script is
/// skipped; every *other* script still loads normally (§ Error handling,
/// "at load").
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadError {
    /// The script's file stem.
    pub stem: String,
    /// The Rhai parse/eval error, as shown to the user.
    pub message: String,
}

/// One line naming the script (by file stem) and the underlying Rhai message.
impl std::fmt::Display for LoadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "script '{}' failed to load: {}", self.stem, self.message)
    }
}

impl std::error::Error for LoadError {}

/// A message a handler raised via `message`/`error` (§ API v1, "Messages").
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HostMessage {
    /// `message(text)` — informational.
    Info(String),
    /// `error(text)` — error-styled. Still just a message: raising it does
    /// not stop the script (§ Error handling).
    Error(String),
}

/// A `prompt(message, on_submit)` request raised by a handler
/// (§ "Prompting for input"). By the time this is read back, the handler
/// call that raised it has already returned — answering the prompt is a
/// **fresh** [`Runtime::invoke`] of `on_submit`, never a resumed call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PromptRequest {
    /// Text shown above the input field.
    pub message: String,
    /// The script `fn` to call with the entered text when the user submits.
    /// Not called at all if the prompt is cancelled.
    pub on_submit: String,
}

/// The editor state one handler call sees and can change — a snapshot in,
/// effects out. The host fills `buffer_text`/`selection_text`/
/// `current_line`/`cursor_offset` from the real editor before calling
/// [`Runtime::invoke`], then reads the `*_written` flags, `messages`, and
/// `prompt` back afterward to apply whatever the handler asked for. Every
/// text position is a **character offset** (`vix-find-panel`'s convention),
/// never a byte offset or `(line, col)`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HostState {
    /// Whole active-buffer text (`buffer_text()`). `set_buffer_text`
    /// replaces this field in place, so a handler that reads it back after
    /// writing sees its own write.
    pub buffer_text: String,
    /// `true` once a handler has called `set_buffer_text` — the host should
    /// apply `buffer_text` as the new whole buffer.
    pub buffer_text_written: bool,
    /// Selected text (`selection_text()`, `""` with no selection). Replaced
    /// in place by `set_selection_text`.
    pub selection_text: String,
    /// `true` once a handler has called `set_selection_text` — the host
    /// should apply `selection_text` as a selection replacement, or an
    /// insert at the cursor if there was no selection.
    pub selection_text_written: bool,
    /// The line the cursor is on (`current_line()`) — read-only in v1, no
    /// `set_current_line`.
    pub current_line: String,
    /// Cursor position as a character offset (`cursor_offset()`).
    /// `set_cursor_offset` updates this in place, clamped to
    /// `buffer_text`'s character length.
    pub cursor_offset: usize,
    /// `true` once a handler has called `set_cursor_offset`.
    pub cursor_offset_written: bool,
    /// Messages raised via `message`/`error`, in call order.
    pub messages: Vec<HostMessage>,
    /// The last `prompt` request, if the handler ended by asking for input.
    pub prompt: Option<PromptRequest>,
}

/// The outcome of one [`Runtime::invoke`] call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InvokeOutcome {
    /// The handler ran to completion; `state` carries whatever it changed.
    Ran(HostState),
    /// The handler raised a runtime error (a Rhai type error, an unhandled
    /// script exception, a resource limit hit) — aborts just this call.
    /// **Not transactional** (§ Error handling): whatever `HostState`
    /// effects the handler made *before* the error are still in `state`.
    Error {
        /// The Rhai error message.
        message: String,
        /// Whatever the handler had already changed before the error.
        state: HostState,
    },
}

/// Load-time-only accumulator for `register_command`/`bind_key` calls,
/// reset before each [`Runtime::load`].
#[derive(Default)]
struct Registry {
    commands: Vec<Command>,
    bindings: Vec<KeyBinding>,
}

/// Maximum number of commands or key bindings a single script may register at
/// load time, preventing a runaway script loop from exhausting host memory.
const MAX_REGISTRATIONS: usize = 128;

/// Register `register_command`/`bind_key` (§ API v1, "Registering
/// commands"/"Key bindings") — the only two functions that write into
/// `registry` rather than `host`.
fn register_registration_fns(engine: &mut Engine, registry: &Rc<RefCell<Registry>>) {
    {
        let r = Rc::clone(registry);
        engine.register_fn(
            "register_command",
            move |id: String,
                  label: String,
                  handler: String|
                  -> Result<(), Box<rhai::EvalAltResult>> {
                let mut reg = r.borrow_mut();
                if reg.commands.len() >= MAX_REGISTRATIONS {
                    return Err(format!(
                        "register_command: limit of {MAX_REGISTRATIONS} commands per script exceeded"
                    )
                    .into());
                }
                reg.commands.push(Command { id, label, handler });
                Ok(())
            },
        );
    }
    let r = Rc::clone(registry);
    engine.register_fn(
        "bind_key",
        move |key_token: String, command_id: String| -> Result<(), Box<rhai::EvalAltResult>> {
            if vix_macros::decode_key(&key_token).is_none() {
                return Err(format!(
                    "bind_key: '{key_token}' is not a valid key token \
                     (expected e.g. 'C-c', 'S-Tab', 'Enter', 'a')"
                )
                .into());
            }
            let mut reg = r.borrow_mut();
            if reg.bindings.len() >= MAX_REGISTRATIONS {
                return Err(format!(
                    "bind_key: limit of {MAX_REGISTRATIONS} bindings per script exceeded"
                )
                .into());
            }
            reg.bindings.push(KeyBinding {
                key_token,
                command_id,
            });
            Ok(())
        },
    );
}

/// Register the buffer/selection/cursor functions (§ API v1, "Buffer &
/// selection") — every one reads and/or writes `host`.
fn register_buffer_fns(engine: &mut Engine, host: &Rc<RefCell<HostState>>) {
    {
        let h = Rc::clone(host);
        engine.register_fn("buffer_text", move || h.borrow().buffer_text.clone());
    }
    {
        let h = Rc::clone(host);
        engine.register_fn("set_buffer_text", move |text: String| {
            let mut s = h.borrow_mut();
            s.buffer_text = text;
            s.buffer_text_written = true;
        });
    }
    {
        let h = Rc::clone(host);
        engine.register_fn("selection_text", move || h.borrow().selection_text.clone());
    }
    {
        let h = Rc::clone(host);
        engine.register_fn("set_selection_text", move |text: String| {
            let mut s = h.borrow_mut();
            s.selection_text = text;
            s.selection_text_written = true;
        });
    }
    {
        let h = Rc::clone(host);
        engine.register_fn("current_line", move || h.borrow().current_line.clone());
    }
    {
        let h = Rc::clone(host);
        engine.register_fn(
            "cursor_offset",
            move || -> Result<i64, Box<rhai::EvalAltResult>> {
                i64::try_from(h.borrow().cursor_offset)
                    .map_err(|_| "cursor_offset: does not fit an integer".into())
            },
        );
    }
    let h = Rc::clone(host);
    engine.register_fn(
        "set_cursor_offset",
        move |n: i64| -> Result<(), Box<rhai::EvalAltResult>> {
            let mut s = h.borrow_mut();
            let len = s.buffer_text.chars().count();
            // An offset outside the buffer is an error naming the figure and
            // its range; it is never moved to the nearest end.
            let offset = usize::try_from(n)
                .ok()
                .filter(|offset| *offset <= len)
                .ok_or_else(|| format!("set_cursor_offset: {n} is not an offset in 0..={len}"))?;
            s.cursor_offset = offset;
            s.cursor_offset_written = true;
            Ok(())
        },
    );
}

/// Maximum number of `message()` / `error()` entries one handler invocation
/// may record, preventing a runaway script loop from exhausting host memory.
const MAX_HOST_MESSAGES: usize = 256;

/// Register `prompt`/`message`/`error` (§ API v1, "Prompting for input" and
/// "Messages") — all three just append to `host`, never read it.
fn register_prompt_and_message_fns(engine: &mut Engine, host: &Rc<RefCell<HostState>>) {
    {
        let h = Rc::clone(host);
        engine.register_fn("prompt", move |message: String, on_submit: String| {
            h.borrow_mut().prompt = Some(PromptRequest { message, on_submit });
        });
    }
    {
        let h = Rc::clone(host);
        engine.register_fn("message", move |text: String| {
            let mut s = h.borrow_mut();
            if s.messages.len() < MAX_HOST_MESSAGES {
                s.messages.push(HostMessage::Info(text));
            }
        });
    }
    let h = Rc::clone(host);
    engine.register_fn("error", move |text: String| {
        let mut s = h.borrow_mut();
        if s.messages.len() < MAX_HOST_MESSAGES {
            s.messages.push(HostMessage::Error(text));
        }
    });
}

/// What `tr`/`locale` read: the host's active locale and the catalog of the
/// script currently loading or running.
#[derive(Default)]
struct I18nState {
    locale: String,
    catalog: Arc<Catalog>,
}

/// Register `tr` and `locale` (§ Translations, T735) — both only read
/// `i18n`; neither touches the buffer or the registry.
fn register_i18n_fns(engine: &mut Engine, i18n: &Rc<RefCell<I18nState>>) {
    {
        let i = Rc::clone(i18n);
        engine.register_fn("tr", move |key: &str| {
            let s = i.borrow();
            s.catalog.translate(&s.locale, key, &[])
        });
    }
    {
        let i = Rc::clone(i18n);
        engine.register_fn("tr", move |key: &str, args: rhai::Map| {
            let args: Vec<(String, String)> = args
                .into_iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect();
            let s = i.borrow();
            s.catalog.translate(&s.locale, key, &args)
        });
    }
    let i = Rc::clone(i18n);
    engine.register_fn("locale", move || i.borrow().locale.clone());
}

/// Register `now` (§ API v1, "Clock") — the one function here that reads
/// neither `HostState` nor the registry: the system's local date, as
/// `YYYY-MM-DD`. Added in T105 once a sample script (a timestamp
/// signature) turned out to need it and v1 had no clock function at all.
fn register_clock_fn(engine: &mut Engine) {
    engine.register_fn("now", || {
        jiff::ZonedDateTime::now().strftime("%Y-%m-%d").to_string()
    });
}

/// The Rhai engine, with v1's API (§ API v1) registered and resource limits
/// set (§ Execution model). Building the `Engine` — and registering every
/// native function once — is the expensive part; one `Runtime` loads and
/// invokes every script for the process's lifetime.
pub struct Runtime {
    engine: Engine,
    registry: Rc<RefCell<Registry>>,
    host: Rc<RefCell<HostState>>,
    i18n: Rc<RefCell<I18nState>>,
}

/// Same as [`Runtime::new`].
impl Default for Runtime {
    fn default() -> Self {
        Self::new()
    }
}

impl Runtime {
    /// Build a new runtime: a fresh Rhai `Engine` with resource limits
    /// (§ Execution model — generous enough that no reasonable script
    /// notices them, but deterministic: an infinite loop is caught by
    /// operation count, never a wall-clock timer or a second thread) and
    /// every v1 native function (§ API v1) registered.
    #[must_use]
    pub fn new() -> Self {
        let registry = Rc::new(RefCell::new(Registry::default()));
        let host = Rc::new(RefCell::new(HostState::default()));
        let i18n = Rc::new(RefCell::new(I18nState {
            locale: crate::catalog::FALLBACK_LOCALE.to_string(),
            catalog: Arc::default(),
        }));
        let mut engine = Engine::new();

        engine.set_max_operations(10_000_000);
        engine.set_max_expr_depths(64, 64);
        engine.set_max_string_size(1_000_000);
        engine.set_max_array_size(100_000);
        engine.set_max_map_size(100_000);
        // T134 audit finding: `Engine::new()` installs a working
        // `FileModuleResolver` by default, so `import "foo";` actually
        // loads and runs a real `.rhai` file resolved against the
        // process's current working directory -- undermining the
        // workspace-trust boundary (T132), which only asks the user to
        // review the *one* script file being trusted, not every file it
        // might reach via `import`. `DummyModuleResolver` makes every
        // `import` fail, matching § "Why Rhai"'s "closed by default" claim
        // for real (see `crates/vix-script/tests/sandbox.rs`).
        engine.set_module_resolver(DummyModuleResolver::new());

        register_registration_fns(&mut engine, &registry);
        register_buffer_fns(&mut engine, &host);
        register_prompt_and_message_fns(&mut engine, &host);
        register_clock_fn(&mut engine);
        register_i18n_fns(&mut engine, &i18n);

        Self {
            engine,
            registry,
            host,
            i18n,
        }
    }

    /// Set the locale `tr` translates into — the host passes its own active
    /// locale (`rust_i18n::locale()`) before loading scripts, so a label a
    /// script builds with `tr` at load time is in the user's language.
    /// Defaults to `en`. Takes effect for the next load or invoke.
    pub fn set_locale(&self, locale: &str) {
        self.i18n.borrow_mut().locale = locale.to_string();
    }

    /// The locale [`Runtime::set_locale`] last set (`en` by default).
    #[must_use]
    pub fn locale(&self) -> String {
        self.i18n.borrow().locale.clone()
    }

    /// Compile `source` and run its top level (§ Execution model — "the top
    /// level ... should do nothing but call `register_command`/`bind_key`"),
    /// returning the resulting [`LoadedScript`] or a [`LoadError`] if it
    /// failed to parse or its top level raised an error
    /// (§ Error handling, "at load").
    ///
    /// # Errors
    ///
    /// Returns `Err` if `source` fails to parse, or its top-level statements
    /// raise a Rhai error (including an invalid `bind_key` token).
    pub fn load(&self, stem: &str, source: &str) -> Result<LoadedScript, LoadError> {
        self.load_with_catalog(stem, source, Arc::default())
    }

    /// [`Runtime::load`] with the script's own translations (§ Translations,
    /// T735): `tr` reads `catalog` while the top level runs and, kept on the
    /// returned [`LoadedScript`], whenever one of its handlers runs.
    ///
    /// # Errors
    ///
    /// The same as [`Runtime::load`].
    pub fn load_with_catalog(
        &self,
        stem: &str,
        source: &str,
        catalog: Arc<Catalog>,
    ) -> Result<LoadedScript, LoadError> {
        *self.registry.borrow_mut() = Registry::default();
        self.i18n.borrow_mut().catalog = Arc::clone(&catalog);
        let ast = self.engine.compile(source).map_err(|e| LoadError {
            stem: stem.to_string(),
            message: e.to_string(),
        })?;
        let _: Dynamic = self.engine.eval_ast(&ast).map_err(|e| LoadError {
            stem: stem.to_string(),
            message: e.to_string(),
        })?;
        let mut registry = self.registry.borrow_mut();
        Ok(LoadedScript {
            stem: stem.to_string(),
            commands: std::mem::take(&mut registry.commands),
            bindings: std::mem::take(&mut registry.bindings),
            ast,
            catalog,
        })
    }

    /// Call `handler` in `script`'s AST with `args`, seeded with `state`
    /// (the host's current buffer/selection/cursor snapshot). A Rhai
    /// runtime error never reaches Rust as a panic (§ Error handling) — it
    /// becomes [`InvokeOutcome::Error`], carrying whatever `state` the
    /// handler had already changed before it failed.
    pub fn invoke(
        &self,
        script: &LoadedScript,
        handler: &str,
        args: Vec<Dynamic>,
        state: HostState,
    ) -> InvokeOutcome {
        *self.host.borrow_mut() = state;
        self.i18n.borrow_mut().catalog = Arc::clone(&script.catalog);
        let mut scope = Scope::new();
        let result = self
            .engine
            .call_fn::<Dynamic>(&mut scope, &script.ast, handler, args);
        let state = self.host.borrow().clone();
        match result {
            Ok(_) => InvokeOutcome::Ran(state),
            Err(e) => InvokeOutcome::Error {
                message: e.to_string(),
                state,
            },
        }
    }
}
