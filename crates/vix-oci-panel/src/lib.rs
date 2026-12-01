//! The OC menu's list panel: one overlay that shows containers, images,
//! volumes, networks or (on Podman) pods, with per-row actions.
//!
//! The panel is pure state. [`Panel::key`] turns a key press into a
//! [`Request`] for the app to carry out (list again, inspect, stream logs, open
//! a shell, run a command); the panel never starts a process itself. Anything
//! that changes the engine's state goes through a [`Pending`], a fully built
//! argument vector plus the exact command line to show. Destructive and
//! long-running ones sit in [`Mode::Confirm`] first, so the user always sees
//! what will run. In read-only mode every mutating key is refused with
//! [`Request::ReadOnly`] before a command exists.
//!
//! Safety design: every command line is assembled by the typed builders in
//! `vix_oci::argv` (an argv vector, never a shell string), and user-typed
//! prompt text is parsed word-by-word into those builders, which validate each
//! argument. The panel only ever *requests* work; the host runs it, so this
//! crate is testable with no engine installed.
//!
//! Key map is split by mode: [`Mode::Browse`] keys (list navigation, `d`
//! remove, `D` prune, per-kind letters), [`Mode::Confirm`] (y/Enter runs, any
//! other key cancels) and [`Mode::Input`] (text prompts).
//!
//! Owning spec: `crates/vix-oci-panel/spec/index.md`.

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

use vix_input::{KeyCode, KeyEvent, KeyModifiers};
use vix_oci::argv::{self, ComposeOp, ContainerOp, Kind, RunOptions};
use vix_oci::{Container, Engine, Image, Network, OciError, Pod, Volume};

/// `a - b`, or the declared `fallback` when it would go below zero. The
/// fallback is a parameter so each call names the declaration it comes from;
/// written inline, `checked_sub(..).unwrap_or(0)` is rewritten by Clippy to
/// `saturating_sub`, which the checked-arithmetic spec forbids.
fn sub_or(a: usize, b: usize, fallback: usize) -> usize {
    a.checked_sub(b).unwrap_or(fallback)
}

/// A command ready to run, with the line to show the user first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pending {
    /// The arguments after the engine binary.
    pub args: Vec<String>,
    /// The command as it would be typed, for display only.
    pub rendered: String,
    /// Stream the output into the bottom dock (builds, pulls, runs, Compose)
    /// instead of running to completion and reporting in the status line.
    pub stream: bool,
}

impl Pending {
    /// Wrap `args` for `binary`.
    #[must_use]
    pub fn new(binary: &str, args: Vec<String>, stream: bool) -> Pending {
        Pending {
            rendered: argv::render(binary, &args),
            args,
            stream,
        }
    }
}

/// What a text-input prompt inside the panel is collecting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Purpose {
    /// `IMAGE [name=NAME] [port=HOST:CTR]...` for `run`.
    Run,
    /// The new reference for `tag`.
    Tag,
    /// The image reference to `pull`.
    Pull,
    /// `DOCKERFILE [tag=REF] [context=DIR]` for `build`.
    Build,
    /// Which kind to prune: `containers`, `images`, `volumes` or `networks`.
    Prune,
}

/// What the panel is doing with keys.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Mode {
    /// Moving through the list.
    Browse,
    /// Showing the exact command and waiting for yes or no.
    Confirm(Pending),
    /// Collecting a line of text.
    Input {
        /// What the text is for.
        purpose: Purpose,
        /// The text so far.
        text: String,
        /// For [`Purpose::Tag`], the image being tagged.
        subject: String,
    },
}

/// What the app should do after a key.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Request {
    /// Nothing.
    None,
    /// Close the panel.
    Close,
    /// Fetch the current kind's list again.
    Reload,
    /// Show `inspect` output for the object.
    Inspect(Kind, String),
    /// Stream a container's logs to the dock.
    Logs(String),
    /// Open an interactive shell in the running container.
    Shell(String),
    /// Open a workspace inside the running container (T718): the
    /// container's name (its id when it has none).
    OpenWorkspace(String),
    /// Copy `http://localhost:PORT` for the container's first published port.
    PortUrl(u16),
    /// Run this command (already confirmed where it needed to be).
    Exec(Pending),
    /// The key would change something but read-only mode is on.
    ReadOnly,
    /// An argument was refused before any command was built.
    Invalid(String),
}

/// The overlay's state.
#[derive(Debug, Clone)]
pub struct Panel {
    /// Which list is showing.
    pub kind: Kind,
    /// The engine being driven.
    pub engine: Engine,
    /// Listed containers (all, or only running when [`Panel::show_all`] is off).
    pub containers: Vec<Container>,
    /// Listed images.
    pub images: Vec<Image>,
    /// Listed volumes.
    pub volumes: Vec<Volume>,
    /// Listed networks.
    pub networks: Vec<Network>,
    /// Listed pods (Podman only).
    pub pods: Vec<Pod>,
    /// Include stopped containers.
    pub show_all: bool,
    /// Refuse every mutating key.
    pub read_only: bool,
    /// The highlighted row.
    pub selected: usize,
    /// The first visible row.
    pub scroll: usize,
    /// What keys do right now.
    pub mode: Mode,
}

impl Panel {
    /// An empty panel for `engine`, showing `kind`.
    #[must_use]
    pub fn new(engine: Engine, kind: Kind, read_only: bool) -> Panel {
        Panel {
            kind,
            engine,
            containers: Vec::new(),
            images: Vec::new(),
            volumes: Vec::new(),
            networks: Vec::new(),
            pods: Vec::new(),
            show_all: true,
            read_only,
            selected: 0,
            scroll: 0,
            mode: Mode::Browse,
        }
    }

    /// The kinds this engine can show, in tab order.
    #[must_use]
    pub fn kinds(&self) -> Vec<Kind> {
        let mut k = vec![Kind::Container, Kind::Image, Kind::Volume, Kind::Network];
        if self.engine.has_pods() {
            k.push(Kind::Pod);
        }
        k
    }

    /// Number of rows in the current list.
    #[must_use]
    pub fn len(&self) -> usize {
        match self.kind {
            Kind::Container => self.containers.len(),
            Kind::Image => self.images.len(),
            Kind::Volume => self.volumes.len(),
            Kind::Network => self.networks.len(),
            Kind::Pod => self.pods.len(),
            _ => 0,
        }
    }

    /// Whether the current list has no rows.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// One row as display text, columns separated by two spaces.
    #[must_use]
    pub fn row(&self, i: usize) -> String {
        let found = match self.kind {
            Kind::Container => self.containers.get(i).map(|c| {
                format!(
                    "{}  {}  {}  {}  {}",
                    c.name,
                    c.image,
                    if c.status.is_empty() {
                        &c.state
                    } else {
                        &c.status
                    },
                    c.ports,
                    c.short_id()
                )
            }),
            Kind::Image => self.images.get(i).map(|m| {
                format!(
                    "{}:{}  {}  {}  {}",
                    m.repository,
                    m.tag,
                    m.size,
                    m.created,
                    // Image ids are ASCII (`sha256:` + hex), so byte slicing
                    // is char-safe; 19 shows the prefix plus a short digest.
                    // OCI-F1: a shorter (or non-ASCII) id is shown whole.
                    m.id.get(..19).unwrap_or(&m.id)
                )
            }),
            Kind::Volume => self
                .volumes
                .get(i)
                .map(|v| format!("{}  {}  {}", v.name, v.driver, v.mountpoint)),
            Kind::Network => self
                .networks
                .get(i)
                .map(|n| format!("{}  {}  {}  {}", n.name, n.driver, n.scope, n.id)),
            Kind::Pod => self
                .pods
                .get(i)
                .map(|p| format!("{}  {}  {}", p.name, p.status, p.containers)),
            _ => None,
        };
        // OCI-F2: no row is the empty text (`unwrap_or_default` is forbidden).
        let Some(row) = found else {
            return String::new();
        };
        row
    }

    /// The name or reference an engine command should use for the highlighted
    /// row.
    #[must_use]
    pub fn selected_ref(&self) -> Option<String> {
        let i = self.selected;
        match self.kind {
            Kind::Container => self.containers.get(i).map(|c| c.id.clone()),
            Kind::Image => self.images.get(i).map(Image::reference),
            Kind::Volume => self.volumes.get(i).map(|v| v.name.clone()),
            Kind::Network => self.networks.get(i).map(|n| n.name.clone()),
            Kind::Pod => self.pods.get(i).map(|p| p.id.clone()),
            _ => None,
        }
    }

    /// The highlighted container.
    #[must_use]
    pub fn selected_container(&self) -> Option<&Container> {
        (self.kind == Kind::Container)
            .then(|| self.containers.get(self.selected))
            .flatten()
    }

    /// Replace the current kind's rows with freshly parsed output, keeping the
    /// highlight on the same index (clamped).
    pub fn set_rows(&mut self, rows: Rows) {
        match rows {
            Rows::Containers(v) => self.containers = v,
            Rows::Images(v) => self.images = v,
            Rows::Volumes(v) => self.volumes = v,
            Rows::Networks(v) => self.networks = v,
            Rows::Pods(v) => self.pods = v,
        }
        self.selected = self.selected.min(sub_or(self.len(), 1, 0)); // OCI-F3: no rows, row 0
    }

    /// Switch to `kind`, resetting the highlight.
    pub fn set_kind(&mut self, kind: Kind) {
        self.kind = kind;
        self.selected = 0;
        self.scroll = 0;
        self.mode = Mode::Browse;
    }

    /// Step to the next (or previous) kind this engine supports.
    pub fn cycle_kind(&mut self, forward: bool) {
        let kinds = self.kinds();
        let at = kinds.iter().position(|k| *k == self.kind).unwrap_or(0);
        // OCI-F4: stepping past either end wraps; an empty list keeps the kind.
        let next = if forward {
            at.checked_add(1).filter(|n| *n < kinds.len()).unwrap_or(0)
        } else {
            at.checked_sub(1)
                .or_else(|| kinds.len().checked_sub(1))
                .unwrap_or(0)
        };
        if let Some(kind) = kinds.get(next).copied() {
            self.set_kind(kind);
        }
    }

    /// Move the highlight up one row.
    pub fn up(&mut self) {
        self.selected = vix_list_state::up(self.selected);
    }

    /// Move the highlight down one row.
    pub fn down(&mut self) {
        self.selected = vix_list_state::down(self.selected, self.len());
    }

    /// Move the highlight up a page.
    pub fn page_up(&mut self, page: usize) {
        self.selected = vix_list_state::page_up(self.selected, page);
    }

    /// Move the highlight down a page.
    pub fn page_down(&mut self, page: usize) {
        self.selected = vix_list_state::page_down(self.selected, page, self.len());
    }

    /// Highlight row `idx` (a click); `true` if it is a real row.
    pub fn select_index(&mut self, idx: usize) -> bool {
        match vix_list_state::select_index(idx, self.len()) {
            Some(i) => {
                self.selected = i;
                true
            }
            None => false,
        }
    }

    /// Keep the highlight inside a `height`-row viewport.
    pub fn ensure_visible(&mut self, height: usize) {
        self.scroll =
            vix_list_state::ensure_visible(self.selected, self.scroll, height, self.len());
    }

    /// Open a text prompt. `prefill` seeds the text.
    pub fn start_input(&mut self, purpose: Purpose, prefill: &str, subject: &str) {
        self.mode = Mode::Input {
            purpose,
            text: prefill.to_string(),
            subject: subject.to_string(),
        };
    }

    /// The engine's executable name (`docker` or `podman`).
    fn binary(&self) -> &'static str {
        self.engine.binary()
    }

    /// Enter [`Mode::Confirm`] for built `args` (so the user sees the exact
    /// command first), or turn a builder error into [`Request::Invalid`].
    fn confirm(&mut self, args: Result<Vec<String>, OciError>, stream: bool) -> Request {
        match args {
            Ok(args) => {
                self.mode = Mode::Confirm(Pending::new(self.binary(), args, stream));
                Request::None
            }
            Err(e) => Request::Invalid(e.to_string()),
        }
    }

    /// Run built `args` immediately (for non-destructive operations).
    fn now(&self, args: Result<Vec<String>, OciError>) -> Request {
        match args {
            Ok(args) => Request::Exec(Pending::new(self.binary(), args, false)),
            Err(e) => Request::Invalid(e.to_string()),
        }
    }

    /// Handle one key press.
    pub fn key(&mut self, key: KeyEvent, page: usize) -> Request {
        match self.mode.clone() {
            Mode::Browse => self.browse_key(key, page),
            Mode::Confirm(pending) => {
                // Leaving confirm happens on *any* key, so a stray keypress
                // can never leave a destructive command armed.
                self.mode = Mode::Browse;
                if matches!(key.code, KeyCode::Char('y' | 'Y') | KeyCode::Enter) {
                    Request::Exec(pending)
                } else {
                    Request::None
                }
            }
            Mode::Input {
                purpose,
                text,
                subject,
            } => self.input_key(key, purpose, text, &subject),
        }
    }

    /// Keys in [`Mode::Browse`]. Ctrl chords are ignored so the host's own
    /// global chords are never half-handled here.
    fn browse_key(&mut self, key: KeyEvent, page: usize) -> Request {
        if key.modifiers.contains(KeyModifiers::CONTROL) {
            return Request::None;
        }
        match key.code {
            KeyCode::Up => self.up(),
            KeyCode::Down => self.down(),
            KeyCode::PageUp => self.page_up(page),
            KeyCode::PageDown => self.page_down(page),
            KeyCode::Tab => {
                self.cycle_kind(true);
                return Request::Reload;
            }
            KeyCode::BackTab => {
                self.cycle_kind(false);
                return Request::Reload;
            }
            KeyCode::Esc => return Request::Close,
            KeyCode::Enter => return self.inspect(),
            KeyCode::Delete => return self.remove(),
            KeyCode::Char(c) => return self.char_key(c),
            _ => {}
        }
        Request::None
    }

    /// `inspect` the highlighted object, if there is one.
    fn inspect(&self) -> Request {
        self.selected_ref()
            .map_or(Request::None, |id| Request::Inspect(self.kind, id))
    }

    /// `Some(ReadOnly)` when read-only mode forbids a mutating key.
    fn guard(&self) -> Option<Request> {
        self.read_only.then_some(Request::ReadOnly)
    }

    /// Start removal of the highlighted object, behind a confirm.
    fn remove(&mut self) -> Request {
        if let Some(r) = self.guard() {
            return r;
        }
        let Some(id) = self.selected_ref() else {
            return Request::None;
        };
        // A running container needs `-f`; everything else is removed plainly,
        // so an object that is still in use is refused by the engine.
        let force = self.selected_container().is_some_and(Container::is_running);
        let args = match self.kind {
            Kind::Container => argv::container_op(ContainerOp::Remove { force }, &id),
            other => argv::remove(other, &id, force),
        };
        self.confirm(args, false)
    }

    /// Letter keys: those common to every kind first, then per-kind ones.
    fn char_key(&mut self, c: char) -> Request {
        match c {
            'r' => return Request::Reload,
            'q' => return Request::Close,
            'i' => return self.inspect(),
            'd' => return self.remove(),
            'D' => {
                if let Some(r) = self.guard() {
                    return r;
                }
                return self.confirm(argv::prune(self.kind), false);
            }
            _ => {}
        }
        match self.kind {
            Kind::Container => self.container_key(c),
            Kind::Image => self.image_key(c),
            _ => Request::None,
        }
    }

    /// Container-only keys. Non-mutating ones (logs, shell, port URL, show-all)
    /// return before the read-only `guard`; lifecycle ops pass through it.
    fn container_key(&mut self, c: char) -> Request {
        let Some(ctr) = self.selected_container().cloned() else {
            return Request::None;
        };
        let op = match c {
            'a' => {
                self.show_all = !self.show_all;
                return Request::Reload;
            }
            'l' => return Request::Logs(ctr.id),
            'o' | 'c' => {
                return ctr
                    .host_ports
                    .first()
                    .map_or(Request::None, |p| Request::PortUrl(*p));
            }
            'e' => {
                return if ctr.is_running() {
                    Request::Shell(ctr.id)
                } else {
                    Request::None
                };
            }
            'w' => {
                return if ctr.is_running() {
                    let name = if ctr.name.is_empty() {
                        ctr.id
                    } else {
                        ctr.name
                    };
                    Request::OpenWorkspace(name)
                } else {
                    Request::None
                };
            }
            's' => ContainerOp::Start,
            'x' => ContainerOp::Stop,
            't' => ContainerOp::Restart,
            // `p` toggles pause/unpause depending on the container's state.
            'p' if ctr.is_paused() => ContainerOp::Unpause,
            'p' => ContainerOp::Pause,
            _ => return Request::None,
        };
        if let Some(r) = self.guard() {
            return r;
        }
        self.now(argv::container_op(op, &ctr.id))
    }

    /// Image-only keys. `p` (pull) works with no image highlighted so an empty
    /// list can still pull its first image.
    fn image_key(&mut self, c: char) -> Request {
        let Some(image) = self.images.get(self.selected).cloned() else {
            return if c == 'p' {
                self.pull_prompt("")
            } else {
                Request::None
            };
        };
        let reference = image.reference();
        match c {
            'u' => {
                if let Some(r) = self.guard() {
                    return r;
                }
                self.start_input(Purpose::Run, &reference, "");
                Request::None
            }
            'g' => {
                if let Some(r) = self.guard() {
                    return r;
                }
                self.start_input(Purpose::Tag, "", &reference);
                Request::None
            }
            'p' => self.pull_prompt(&reference),
            'P' => {
                if let Some(r) = self.guard() {
                    return r;
                }
                self.confirm(argv::push(&reference), true)
            }
            _ => Request::None,
        }
    }

    /// Open the pull prompt (refused in read-only mode).
    fn pull_prompt(&mut self, prefill: &str) -> Request {
        if let Some(r) = self.guard() {
            return r;
        }
        self.start_input(Purpose::Pull, prefill, "");
        Request::None
    }

    /// Keys in [`Mode::Input`]: edit the line, Enter submits, Esc cancels. The
    /// mode value is rebuilt on each edit because `key` cloned it out.
    fn input_key(
        &mut self,
        key: KeyEvent,
        purpose: Purpose,
        mut text: String,
        subject: &str,
    ) -> Request {
        match key.code {
            KeyCode::Esc => {
                self.mode = Mode::Browse;
                Request::None
            }
            KeyCode::Enter => {
                self.mode = Mode::Browse;
                self.submit(purpose, text.trim(), subject)
            }
            KeyCode::Backspace => {
                text.pop();
                self.mode = Mode::Input {
                    purpose,
                    text,
                    subject: subject.to_string(),
                };
                Request::None
            }
            KeyCode::Char(c) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
                text.push(c);
                self.mode = Mode::Input {
                    purpose,
                    text,
                    subject: subject.to_string(),
                };
                Request::None
            }
            _ => Request::None,
        }
    }

    /// Turn a finished prompt into a command. `Tag` runs at once (cheap and
    /// reversible); the rest go through a confirm, and pulls/runs/builds stream.
    fn submit(&mut self, purpose: Purpose, text: &str, subject: &str) -> Request {
        if self.read_only {
            return Request::ReadOnly;
        }
        match purpose {
            Purpose::Tag => self.now(argv::tag(subject, text)),
            Purpose::Pull => self.confirm(argv::pull(text), true),
            Purpose::Run => self.confirm(parse_run(text).and_then(|o| argv::run(&o)), true),
            Purpose::Build => self.confirm(parse_build(text), true),
            Purpose::Prune => self.confirm(parse_prune_kind(text).and_then(argv::prune), false),
        }
    }
}

/// Freshly parsed rows for one kind.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Rows {
    /// From `ps`.
    Containers(Vec<Container>),
    /// From `images`.
    Images(Vec<Image>),
    /// From `volume ls`.
    Volumes(Vec<Volume>),
    /// From `network ls`.
    Networks(Vec<Network>),
    /// From `pod ps`.
    Pods(Vec<Pod>),
}

/// Parse the Run prompt: `IMAGE [name=NAME] [port=HOST:CTR]...`. Runs are
/// detached, because the output streams to the dock rather than a terminal.
fn parse_run(text: &str) -> Result<RunOptions, OciError> {
    let mut opts = RunOptions {
        detach: true,
        ..RunOptions::default()
    };
    for (i, word) in text.split_whitespace().enumerate() {
        if let Some(name) = word.strip_prefix("name=") {
            opts.name = Some(name.to_string());
        } else if let Some(port) = word.strip_prefix("port=") {
            opts.ports.push(port.to_string());
        } else if i == 0 {
            opts.image = word.to_string();
        } else {
            return Err(OciError::InvalidArgument(word.to_string()));
        }
    }
    Ok(opts)
}

/// Parse the Prune prompt's one word into the kind to prune.
fn parse_prune_kind(text: &str) -> Result<Kind, OciError> {
    match text.trim().to_ascii_lowercase().as_str() {
        "containers" | "container" => Ok(Kind::Container),
        "images" | "image" => Ok(Kind::Image),
        "volumes" | "volume" => Ok(Kind::Volume),
        "networks" | "network" => Ok(Kind::Network),
        other => Err(OciError::InvalidArgument(other.to_string())),
    }
}

/// Parse the Build prompt: `DOCKERFILE [tag=REF] [context=DIR]`.
fn parse_build(text: &str) -> Result<Vec<String>, OciError> {
    let mut file = None;
    let mut tag = None;
    let mut context = ".";
    for word in text.split_whitespace() {
        if let Some(t) = word.strip_prefix("tag=") {
            tag = Some(t);
        } else if let Some(c) = word.strip_prefix("context=") {
            context = c;
        } else if file.is_none() {
            file = Some(word);
        } else {
            return Err(OciError::InvalidArgument(word.to_string()));
        }
    }
    argv::build(file.unwrap_or(""), tag, context)
}

/// The Compose command for `op`, ready to stream, as a [`Pending`]. `file` is
/// the detected compose file, if any.
///
/// # Errors
/// [`OciError::InvalidArgument`] for a bad path or service name.
pub fn compose_pending(
    engine: Engine,
    op: &ComposeOp,
    file: Option<&str>,
) -> Result<Pending, OciError> {
    Ok(Pending::new(
        engine.binary(),
        argv::compose(op, file)?,
        true,
    ))
}

/// The prune command for `kind` as a confirm-first [`Pending`].
///
/// # Errors
/// [`OciError::InvalidArgument`] for [`Kind::Pod`].
pub fn prune_pending(engine: Engine, kind: Kind) -> Result<Pending, OciError> {
    Ok(Pending::new(engine.binary(), argv::prune(kind)?, false))
}

/// File names Compose looks for, in its own precedence order.
pub const COMPOSE_FILES: [&str; 4] = [
    "compose.yaml",
    "compose.yml",
    "docker-compose.yaml",
    "docker-compose.yml",
];

/// File names the Build prompt is seeded from, first match wins.
pub const BUILD_FILES: [&str; 2] = ["Containerfile", "Dockerfile"];

#[cfg(test)]
mod tests {
    use super::*;

    fn press(c: KeyCode) -> KeyEvent {
        KeyEvent::new(c, KeyModifiers::NONE)
    }

    fn ctr(id: &str, state: &str) -> Container {
        Container {
            id: id.into(),
            name: format!("n-{id}"),
            state: state.into(),
            host_ports: vec![8080],
            ..Container::default()
        }
    }

    fn panel(read_only: bool) -> Panel {
        let mut p = Panel::new(Engine::Docker, Kind::Container, read_only);
        p.set_rows(Rows::Containers(vec![
            ctr("aaa", "running"),
            ctr("bbb", "exited"),
            ctr("ccc", "paused"),
        ]));
        p
    }

    fn exec_args(r: Request) -> Vec<String> {
        let Request::Exec(p) = r else {
            return Vec::new();
        };
        p.args
    }

    fn confirm_pending(mode: &Mode) -> Pending {
        match mode {
            Mode::Confirm(p) => p.clone(),
            _ => Pending::new("", Vec::new(), false),
        }
    }

    #[test]
    fn quick_actions_run_without_a_prompt() {
        let mut p = panel(false);
        assert_eq!(
            exec_args(p.key(press(KeyCode::Char('x')), 5)),
            ["stop", "aaa"]
        );
        p.down();
        assert_eq!(
            exec_args(p.key(press(KeyCode::Char('s')), 5)),
            ["start", "bbb"]
        );
        p.down();
        assert_eq!(
            exec_args(p.key(press(KeyCode::Char('p')), 5)),
            ["unpause", "ccc"]
        );
        // Invalid container id triggers `now(Err(_))` -> `Request::Invalid`.
        p.set_rows(Rows::Containers(vec![Container {
            id: "-bad".into(),
            ..Container::default()
        }]));
        assert!(matches!(
            p.key(press(KeyCode::Char('s')), 5),
            Request::Invalid(_)
        ));
        // Exercise fallback paths of helpers so test helpers stay covered too.
        assert_eq!(exec_args(Request::None), Vec::<String>::new());
        assert_eq!(confirm_pending(&Mode::Browse).rendered, "");
    }

    #[test]
    fn remove_shows_the_exact_command_and_needs_yes() {
        let mut p = panel(false);
        assert_eq!(p.key(press(KeyCode::Char('d')), 5), Request::None);
        let pending = confirm_pending(&p.mode);
        assert_eq!(pending.rendered, "docker rm -f aaa");
        assert_eq!(p.key(press(KeyCode::Char('n')), 5), Request::None);
        assert_eq!(p.mode, Mode::Browse);
        p.key(press(KeyCode::Char('d')), 5);
        assert_eq!(
            exec_args(p.key(press(KeyCode::Char('y')), 5)),
            ["rm", "-f", "aaa"]
        );
        p.down();
        p.key(press(KeyCode::Delete), 5);
        let pending = confirm_pending(&p.mode);
        assert_eq!(pending.rendered, "docker rm bbb");
    }

    #[test]
    fn read_only_refuses_every_mutating_key_but_not_viewing() {
        let mut p = panel(true);
        for c in ['s', 'x', 't', 'p', 'd'] {
            assert_eq!(p.key(press(KeyCode::Char(c)), 5), Request::ReadOnly, "{c}");
        }
        assert_eq!(p.mode, Mode::Browse);
        assert_eq!(
            p.key(press(KeyCode::Char('l')), 5),
            Request::Logs("aaa".into())
        );
        assert_eq!(
            p.key(press(KeyCode::Enter), 5),
            Request::Inspect(Kind::Container, "aaa".into())
        );
        assert_eq!(
            p.key(press(KeyCode::Char('e')), 5),
            Request::Shell("aaa".into())
        );
    }

    #[test]
    fn shell_needs_a_running_container_and_open_needs_a_port() {
        let mut p = panel(false);
        p.down();
        assert_eq!(p.key(press(KeyCode::Char('e')), 5), Request::None);
        assert_eq!(p.key(press(KeyCode::Char('w')), 5), Request::None);
        assert_eq!(p.key(press(KeyCode::Char('o')), 5), Request::PortUrl(8080));
    }

    #[test]
    fn open_workspace_names_a_running_container_even_read_only() {
        let mut p = panel(true);
        assert!(matches!(
            p.key(press(KeyCode::Char('w')), 5),
            Request::OpenWorkspace(_)
        ));
    }

    #[test]
    fn tab_cycles_kinds_and_pods_only_on_podman() {
        let mut p = panel(false);
        assert_eq!(p.kinds().len(), 4);
        assert_eq!(p.key(press(KeyCode::Tab), 5), Request::Reload);
        assert_eq!(p.kind, Kind::Image);
        p.key(press(KeyCode::BackTab), 5);
        p.key(press(KeyCode::BackTab), 5);
        assert_eq!(p.kind, Kind::Network);
        let podman = Panel::new(Engine::Podman, Kind::Container, false);
        assert_eq!(podman.kinds().last(), Some(&Kind::Pod));
    }

    #[test]
    fn run_prompt_builds_a_confirmed_detached_command() {
        let mut p = Panel::new(Engine::Docker, Kind::Image, false);
        p.set_rows(Rows::Images(vec![Image {
            id: "sha256:1".into(),
            repository: "nginx".into(),
            tag: "1.27".into(),
            ..Image::default()
        }]));
        p.key(press(KeyCode::Char('u')), 5);
        for c in " name=web port=8080:80".chars() {
            p.key(press(KeyCode::Char(c)), 5);
        }
        assert_eq!(p.key(press(KeyCode::Enter), 5), Request::None);
        let pending = confirm_pending(&p.mode);
        assert_eq!(
            pending.rendered,
            "docker run -d --name web -p 8080:80 nginx:1.27"
        );
        assert!(pending.stream);
    }

    #[test]
    fn hostile_input_is_refused_not_run() {
        let mut p = Panel::new(Engine::Docker, Kind::Image, false);
        p.start_input(Purpose::Pull, "--privileged", "");
        assert!(matches!(
            p.key(press(KeyCode::Enter), 5),
            Request::Invalid(_)
        ));
        p.start_input(Purpose::Run, "alpine; rm -rf /", "");
        assert!(matches!(
            p.key(press(KeyCode::Enter), 5),
            Request::Invalid(_)
        ));
        assert_eq!(p.mode, Mode::Browse);
    }

    #[test]
    fn tag_runs_directly_and_push_confirms() {
        let mut p = Panel::new(Engine::Docker, Kind::Image, false);
        p.set_rows(Rows::Images(vec![Image {
            id: "sha256:1".into(),
            repository: "app".into(),
            tag: "dev".into(),
            ..Image::default()
        }]));
        p.key(press(KeyCode::Char('g')), 5);
        for c in "reg.example/app:1".chars() {
            p.key(press(KeyCode::Char(c)), 5);
        }
        assert_eq!(
            exec_args(p.key(press(KeyCode::Enter), 5)),
            ["tag", "app:dev", "reg.example/app:1"]
        );
        p.key(press(KeyCode::Char('P')), 5);
        assert!(matches!(&p.mode, Mode::Confirm(c) if c.rendered == "docker push app:dev"));
    }

    #[test]
    fn build_prompt_parses_words() {
        let args = parse_build("Containerfile tag=app:dev context=src").unwrap_or_default();
        assert_eq!(
            args,
            ["build", "-f", "Containerfile", "-t", "app:dev", "src"]
        );
        assert!(parse_build("").is_err());
        assert!(parse_build("a b").is_err());
    }

    #[test]
    fn pending_helpers_render() {
        let c = compose_pending(Engine::Podman, &ComposeOp::Up, Some("compose.yaml")).unwrap();
        assert_eq!(c.rendered, "podman compose -f compose.yaml up -d");
        let r = prune_pending(Engine::Docker, Kind::Image).unwrap();
        assert_eq!(r.rendered, "docker image prune -f");
        assert!(!r.stream);
    }

    #[test]
    fn prune_names_the_kind_and_confirms() {
        let mut p = Panel::new(Engine::Docker, Kind::Container, false);
        p.start_input(Purpose::Prune, "volumes", "");
        assert_eq!(p.key(press(KeyCode::Enter), 5), Request::None);
        assert!(matches!(&p.mode, Mode::Confirm(c) if c.rendered == "docker volume prune -f"));
        p.mode = Mode::Browse;
        p.key(press(KeyCode::Char('D')), 5);
        assert!(matches!(&p.mode, Mode::Confirm(c) if c.rendered == "docker container prune -f"));
        p.mode = Mode::Browse;
        p.start_input(Purpose::Prune, "everything", "");
        assert!(matches!(
            p.key(press(KeyCode::Enter), 5),
            Request::Invalid(_)
        ));
        let mut ro = Panel::new(Engine::Docker, Kind::Image, true);
        assert_eq!(ro.key(press(KeyCode::Char('D')), 5), Request::ReadOnly);
        let mut pods = Panel::new(Engine::Podman, Kind::Pod, false);
        assert!(matches!(
            pods.key(press(KeyCode::Char('D')), 5),
            Request::Invalid(_)
        ));
    }

    #[test]
    fn navigation_clamps() {
        let mut p = panel(false);
        for _ in 0..10 {
            p.down();
        }
        assert_eq!(p.selected, 2);
        p.set_rows(Rows::Containers(vec![ctr("zzz", "running")]));
        assert_eq!(p.selected, 0);
        assert!(p.select_index(0) && !p.select_index(1));
    }

    fn full_container() -> Container {
        Container {
            id: "0123456789abcdef".into(),
            name: "web".into(),
            image: "nginx:1".into(),
            state: "running".into(),
            status: "Up 2 hours".into(),
            ports: "0.0.0.0:8080->80/tcp".into(),
            host_ports: vec![8080],
            created: String::new(),
        }
    }

    fn image(id: &str, repo: &str, tag: &str) -> Image {
        Image {
            id: id.into(),
            repository: repo.into(),
            tag: tag.into(),
            size: "10MB".into(),
            created: "now".into(),
        }
    }

    #[test]
    fn rows_render_each_kind_as_two_space_columns() {
        let mut p = Panel::new(Engine::Podman, Kind::Container, false);
        p.set_rows(Rows::Containers(vec![full_container(), {
            let mut c = full_container();
            c.status = String::new();
            c.state = "exited".into();
            c
        }]));
        assert_eq!(
            p.row(0),
            "web  nginx:1  Up 2 hours  0.0.0.0:8080->80/tcp  0123456789ab"
        );
        assert!(
            p.row(1).contains("  exited  "),
            "state stands in for a blank status"
        );
        assert_eq!(p.row(9), "");

        p.set_kind(Kind::Image);
        p.set_rows(Rows::Images(vec![
            image("sha256:0123456789abcdef0123", "nginx", "1.27"),
            image("short", "app", "dev"),
        ]));
        assert_eq!(p.row(0), "nginx:1.27  10MB  now  sha256:0123456789ab");
        assert_eq!(p.row(1), "app:dev  10MB  now  short");

        p.set_kind(Kind::Volume);
        p.set_rows(Rows::Volumes(vec![Volume {
            name: "data".into(),
            driver: "local".into(),
            mountpoint: "/v/data".into(),
        }]));
        assert_eq!(p.row(0), "data  local  /v/data");

        p.set_kind(Kind::Network);
        p.set_rows(Rows::Networks(vec![Network {
            id: "n1".into(),
            name: "bridge".into(),
            driver: "bridge".into(),
            scope: "local".into(),
        }]));
        assert_eq!(p.row(0), "bridge  bridge  local  n1");

        p.set_kind(Kind::Pod);
        p.set_rows(Rows::Pods(vec![Pod {
            id: "p1".into(),
            name: "pod-a".into(),
            status: "Running".into(),
            containers: 3,
        }]));
        assert_eq!(p.row(0), "pod-a  Running  3");
        assert_eq!(p.len(), 1);
        assert!(!p.is_empty());
    }

    #[test]
    fn selected_ref_and_len_follow_the_current_kind() {
        let mut p = Panel::new(Engine::Podman, Kind::Container, false);
        assert!(p.is_empty());
        assert_eq!(p.selected_ref(), None);
        p.set_rows(Rows::Containers(vec![full_container()]));
        assert_eq!(p.selected_ref().as_deref(), Some("0123456789abcdef"));
        assert!(p.selected_container().is_some());

        p.set_kind(Kind::Image);
        assert!(p.selected_container().is_none());
        p.set_rows(Rows::Images(vec![image("sha256:1", "app", "dev")]));
        assert_eq!(p.selected_ref().as_deref(), Some("app:dev"));

        p.set_kind(Kind::Volume);
        p.set_rows(Rows::Volumes(vec![Volume {
            name: "vol".into(),
            ..Volume::default()
        }]));
        assert_eq!(p.selected_ref().as_deref(), Some("vol"));

        p.set_kind(Kind::Network);
        p.set_rows(Rows::Networks(vec![Network {
            name: "net".into(),
            ..Network::default()
        }]));
        assert_eq!(p.selected_ref().as_deref(), Some("net"));

        p.set_kind(Kind::Pod);
        p.set_rows(Rows::Pods(vec![Pod {
            id: "pid".into(),
            ..Pod::default()
        }]));
        assert_eq!(p.selected_ref().as_deref(), Some("pid"));
    }

    #[test]
    fn cycle_kind_wraps_forward_and_back() {
        let mut p = Panel::new(Engine::Docker, Kind::Network, false);
        p.cycle_kind(true);
        assert_eq!(p.kind, Kind::Container, "forward past the last kind wraps");
        p.cycle_kind(false);
        assert_eq!(p.kind, Kind::Network, "back past the first kind wraps");
    }

    #[test]
    fn paging_and_scrolling_move_the_highlight() {
        let mut p = panel(false);
        p.page_down(5);
        assert_eq!(p.selected, 2);
        p.page_up(5);
        assert_eq!(p.selected, 0);
        p.up();
        assert_eq!(p.selected, 0);
        p.selected = 2;
        p.ensure_visible(1);
        assert_eq!(p.scroll, 2);
        assert_eq!(p.key(press(KeyCode::PageUp), 5), Request::None);
        assert_eq!(p.selected, 0);
        assert_eq!(p.key(press(KeyCode::PageDown), 5), Request::None);
        assert_eq!(p.key(press(KeyCode::Up), 5), Request::None);
        assert_eq!(p.key(press(KeyCode::Down), 5), Request::None);
        assert_eq!(p.key(press(KeyCode::F(5)), 5), Request::None);
    }

    #[test]
    fn browse_keys_close_reload_and_ignore_ctrl() {
        let mut p = panel(false);
        assert_eq!(p.key(press(KeyCode::Esc), 5), Request::Close);
        assert_eq!(p.key(press(KeyCode::Char('q')), 5), Request::Close);
        assert_eq!(p.key(press(KeyCode::Char('r')), 5), Request::Reload);
        assert_eq!(
            p.key(press(KeyCode::Char('i')), 5),
            Request::Inspect(Kind::Container, "aaa".into())
        );
        assert_eq!(
            p.key(KeyEvent::new(KeyCode::Char('d'), KeyModifiers::CONTROL), 5),
            Request::None
        );
        assert_eq!(p.mode, Mode::Browse);
        assert_eq!(p.key(press(KeyCode::Char('Z')), 5), Request::None);
        // 'a' toggles show-all and reloads.
        assert!(p.show_all);
        assert_eq!(p.key(press(KeyCode::Char('a')), 5), Request::Reload);
        assert!(!p.show_all);
        // Unmapped letter on a container, and letters on a volume list.
        assert_eq!(p.key(press(KeyCode::Char('z')), 5), Request::None);
        p.set_kind(Kind::Volume);
        assert_eq!(p.key(press(KeyCode::Char('l')), 5), Request::None);
        assert_eq!(
            p.key(press(KeyCode::Enter), 5),
            Request::None,
            "no row to inspect"
        );
        assert_eq!(
            p.key(press(KeyCode::Delete), 5),
            Request::None,
            "no row to remove"
        );
    }

    #[test]
    fn container_keys_without_a_row_do_nothing() {
        let mut p = Panel::new(Engine::Docker, Kind::Container, false);
        for c in ['l', 'e', 's', 'o'] {
            assert_eq!(p.key(press(KeyCode::Char(c)), 5), Request::None, "{c}");
        }
    }

    #[test]
    fn open_workspace_uses_the_id_when_the_name_is_empty_and_port_needs_a_port() {
        let mut p = Panel::new(Engine::Docker, Kind::Container, false);
        let mut c = full_container();
        c.name = String::new();
        c.host_ports = Vec::new();
        p.set_rows(Rows::Containers(vec![c]));
        assert_eq!(
            p.key(press(KeyCode::Char('w')), 5),
            Request::OpenWorkspace("0123456789abcdef".into())
        );
        assert_eq!(p.key(press(KeyCode::Char('c')), 5), Request::None);
        assert_eq!(
            exec_args(p.key(press(KeyCode::Char('t')), 5)),
            ["restart", "0123456789abcdef"]
        );
        assert_eq!(
            exec_args(p.key(press(KeyCode::Char('p')), 5)),
            ["pause", "0123456789abcdef"]
        );
    }

    #[test]
    fn confirm_ignores_nothing_but_runs_on_enter_and_disarms_otherwise() {
        let mut p = panel(false);
        p.key(press(KeyCode::Char('d')), 5);
        assert_eq!(
            exec_args(p.key(press(KeyCode::Enter), 5)),
            ["rm", "-f", "aaa"]
        );
        assert_eq!(p.mode, Mode::Browse);
    }

    #[test]
    fn image_keys_cover_pull_run_tag_push_and_read_only() {
        // Empty image list: only pull is available.
        let mut p = Panel::new(Engine::Docker, Kind::Image, false);
        assert_eq!(p.key(press(KeyCode::Char('u')), 5), Request::None);
        assert_eq!(p.mode, Mode::Browse);
        assert_eq!(p.key(press(KeyCode::Char('p')), 5), Request::None);
        assert!(
            matches!(&p.mode, Mode::Input { purpose: Purpose::Pull, text, .. } if text.is_empty())
        );
        p.key(press(KeyCode::Esc), 5);
        assert_eq!(p.mode, Mode::Browse);

        // With an image: pull is seeded with the reference.
        p.set_rows(Rows::Images(vec![image("sha256:1", "app", "dev")]));
        p.key(press(KeyCode::Char('p')), 5);
        assert!(
            matches!(&p.mode, Mode::Input { purpose: Purpose::Pull, text, .. } if text == "app:dev")
        );
        // Backspace edits, Ctrl chars are ignored, other keys do nothing.
        p.key(press(KeyCode::Backspace), 5);
        p.key(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::CONTROL), 5);
        p.key(press(KeyCode::Left), 5);
        assert!(matches!(&p.mode, Mode::Input { text, .. } if text == "app:de"));
        p.key(press(KeyCode::Char('v')), 5);
        assert_eq!(p.key(press(KeyCode::Enter), 5), Request::None);
        assert!(
            matches!(&p.mode, Mode::Confirm(c) if c.rendered == "docker pull app:dev" && c.stream)
        );
        p.mode = Mode::Browse;
        assert_eq!(p.key(press(KeyCode::Char('z')), 5), Request::None);

        // Read-only refuses u, g, p, P and a submitted prompt.
        let mut ro = Panel::new(Engine::Docker, Kind::Image, true);
        ro.set_rows(Rows::Images(vec![image("sha256:1", "app", "dev")]));
        for c in ['u', 'g', 'p', 'P'] {
            assert_eq!(ro.key(press(KeyCode::Char(c)), 5), Request::ReadOnly, "{c}");
        }
        ro.start_input(Purpose::Pull, "alpine", "");
        assert_eq!(ro.key(press(KeyCode::Enter), 5), Request::ReadOnly);
        assert_eq!(ro.mode, Mode::Browse);
    }

    #[test]
    fn build_and_run_prompts_validate_each_word() {
        let mut p = Panel::new(Engine::Docker, Kind::Image, false);
        p.start_input(Purpose::Build, "Dockerfile tag=app:1", "");
        assert_eq!(p.key(press(KeyCode::Enter), 5), Request::None);
        assert!(matches!(&p.mode, Mode::Confirm(c)
            if c.rendered == "docker build -f Dockerfile -t app:1 ." && c.stream));
        p.mode = Mode::Browse;
        p.start_input(Purpose::Build, "a b", "");
        assert!(matches!(
            p.key(press(KeyCode::Enter), 5),
            Request::Invalid(_)
        ));

        assert!(
            parse_run("alpine extra").is_err(),
            "a stray second word is refused"
        );
        let opts = parse_run("alpine name=x port=1:2").expect("valid");
        assert_eq!(opts.image, "alpine");
        assert_eq!(opts.name.as_deref(), Some("x"));
        assert_eq!(opts.ports, ["1:2"]);
        assert!(opts.detach);
    }

    #[test]
    fn prune_kind_words_accept_singular_and_plural() {
        assert_eq!(parse_prune_kind(" Containers ").ok(), Some(Kind::Container));
        assert_eq!(parse_prune_kind("image").ok(), Some(Kind::Image));
        assert_eq!(parse_prune_kind("volume").ok(), Some(Kind::Volume));
        assert_eq!(parse_prune_kind("networks").ok(), Some(Kind::Network));
        assert_eq!(parse_prune_kind("container").ok(), Some(Kind::Container));
        assert_eq!(parse_prune_kind("images").ok(), Some(Kind::Image));
        assert_eq!(parse_prune_kind("volumes").ok(), Some(Kind::Volume));
        assert_eq!(parse_prune_kind("network").ok(), Some(Kind::Network));
        assert!(parse_prune_kind("pods").is_err());
    }

    #[test]
    fn compose_and_file_name_constants() {
        let up = compose_pending(Engine::Docker, &ComposeOp::Up, None).expect("valid");
        assert_eq!(up.rendered, "docker compose up -d");
        assert!(up.stream);
        assert_eq!(COMPOSE_FILES[0], "compose.yaml");
        assert_eq!(BUILD_FILES, ["Containerfile", "Dockerfile"]);
        assert!(prune_pending(Engine::Podman, Kind::Pod).is_err());
    }

    #[test]
    fn remove_for_non_container_kinds_uses_plain_remove() {
        let mut p = Panel::new(Engine::Docker, Kind::Volume, false);
        p.set_rows(Rows::Volumes(vec![Volume {
            name: "data".into(),
            ..Volume::default()
        }]));
        p.key(press(KeyCode::Char('d')), 5);
        assert!(matches!(&p.mode, Mode::Confirm(c) if c.rendered == "docker volume rm data"));
    }
}
