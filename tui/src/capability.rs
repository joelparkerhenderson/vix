//! Build-time capabilities (T586): which optional areas of Vix this binary was
//! compiled with, and the action-id prefixes each one owns.
//!
//! Every capability is default-on, so a normal build is unchanged. A capability
//! compiled out is *gated at the root, filtered at runtime*: the area's code and
//! dependencies are `cfg`-gated here in the root package, while `vix-menu` and
//! `vix-palette` stay `cfg`-free and simply hide whatever [`is_available`]
//! rejects. See `spec/cargo-features/index.md`.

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

/// An optional area of Vix that a Cargo feature can compile out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Capability {
    /// The DB workbench and the SQL editor (`sql`).
    Sql,
    /// Inline image preview (`image`).
    Image,
    /// The Rhai scripting engine (`script`).
    Script,
    /// The integrated PTY terminal (`terminal`).
    Terminal,
    /// The HTTP client (`http`).
    Http,
    /// The AI assistant (`ai`).
    Ai,
    /// Git integration (`git`).
    Git,
    /// Jujutsu integration (`jj`).
    Jj,
    /// The OC container menu (`oc`): Vix starts the Docker/Podman/nerdctl CLI.
    Oc,
    /// IM's IRC connections (`im`): Vix opens a socket to a chat server.
    /// The panel and Notes stay in every build.
    Im,
    /// Language servers (`lsp`): Vix starts the configured server programs.
    Lsp,
    /// Debug adapters (`dap`): Vix starts the configured adapter programs.
    Dap,
    /// The shell runner (`tasks`): Run Command, project tasks, tests, and
    /// everything else that hands a command line to the platform shell.
    Tasks,
    /// Asking the installed `hunspell` where its dictionaries live (`hunspell`).
    /// Owns no actions; it only decides whether that program is ever started.
    Hunspell,
    /// Real-time collaboration (`cowork`): hosting or joining a shared
    /// session over an encrypted socket. Off by default.
    Cowork,
    /// Jupyter kernels (`jupyter`): Vix starts the installed kernel programs
    /// and runs code in them over ZeroMQ. Off by default (T734).
    Jupyter,
    /// The workspace coding-agent conversation picker (`ai-agents`).
    AiAgents,
    /// Matrix accounts in the IM menu (`matrix`): starts the `vix-matrix`
    /// helper and pumps its JSON-line protocol. Off by default.
    Matrix,
}

impl Capability {
    /// Every capability, in a stable order.
    pub const ALL: [Capability; 18] = [
        Capability::Sql,
        Capability::Image,
        Capability::Script,
        Capability::Terminal,
        Capability::Http,
        Capability::Ai,
        Capability::Git,
        Capability::Jj,
        Capability::Oc,
        Capability::Im,
        Capability::Lsp,
        Capability::Dap,
        Capability::Tasks,
        Capability::Hunspell,
        Capability::Cowork,
        Capability::Jupyter,
        Capability::AiAgents,
        Capability::Matrix,
    ];

    /// The Cargo feature (and user-visible) name.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Capability::Sql => "sql",
            Capability::Image => "image",
            Capability::Script => "script",
            Capability::Terminal => "terminal",
            Capability::Http => "http",
            Capability::Ai => "ai",
            Capability::AiAgents => "ai-agents",
            Capability::Git => "git",
            Capability::Jj => "jj",
            Capability::Oc => "oc",
            Capability::Im => "im",
            Capability::Lsp => "lsp",
            Capability::Dap => "dap",
            Capability::Tasks => "tasks",
            Capability::Hunspell => "hunspell",
            Capability::Cowork => "cowork",
            Capability::Jupyter => "jupyter",
            Capability::Matrix => "matrix",
        }
    }

    /// Whether this build includes the capability.
    #[must_use]
    pub fn enabled(self) -> bool {
        match self {
            Capability::Sql => cfg!(feature = "sql"),
            Capability::Image => cfg!(feature = "image"),
            Capability::Script => cfg!(feature = "script"),
            Capability::Terminal => cfg!(feature = "terminal"),
            Capability::Http => cfg!(feature = "http"),
            Capability::Ai => cfg!(feature = "ai"),
            Capability::AiAgents => cfg!(feature = "ai-agents"),
            Capability::Git => cfg!(feature = "git"),
            Capability::Jj => cfg!(feature = "jj"),
            Capability::Oc => cfg!(feature = "oc"),
            Capability::Im => cfg!(feature = "im"),
            Capability::Lsp => cfg!(feature = "lsp"),
            Capability::Dap => cfg!(feature = "dap"),
            Capability::Tasks => cfg!(feature = "tasks"),
            Capability::Hunspell => cfg!(feature = "hunspell"),
            Capability::Cowork => cfg!(feature = "cowork"),
            Capability::Jupyter => cfg!(feature = "jupyter"),
            Capability::Matrix => cfg!(feature = "matrix"),
        }
    }

    /// The capability that owns `action`, by action-id prefix, or `None` for
    /// core actions.
    #[must_use]
    pub fn for_action(action: &str) -> Option<Capability> {
        // Ids that look like a capability's but are core: the pre-T811 ids of
        // local FHIR Bundle inspection, kept for saved keybindings. Reading a
        // Bundle needs no network, so they run in every build.
        const CORE_IDS: &[&str] = &[
            "tools.http_fhir_bundle",
            "tools.http_fhir_clear",
            // Reads manifests and lock files; runs nothing (T939).
            "project.dependencies",
        ];
        // Action-id prefixes that belong to an optional capability. The first
        // `starts_with` match wins, so order matters if prefixes ever overlap
        // (the conversation picker precedes the general AI prefix). Entries without a trailing `.` are deliberately
        // exact-ish ids or id stems rather than whole families.
        const PREFIXES: &[(&str, Capability)] = &[
            ("db.", Capability::Sql),
            ("tools.edit_sql", Capability::Sql),
            ("script.", Capability::Script),
            ("script:", Capability::Script),
            ("tools.terminal", Capability::Terminal),
            ("terminal.", Capability::Terminal),
            ("tools.http_", Capability::Http),
            // The HL7 MLLP sender is a network client: it rides `http`.
            ("tools.hl7_send", Capability::Http),
            ("ai.agent_conversations", Capability::AiAgents),
            ("ai.", Capability::Ai),
            ("git.", Capability::Git),
            ("jj.", Capability::Jj),
            ("oc.", Capability::Oc),
            ("cowork.", Capability::Cowork),
            ("jupyter.", Capability::Jupyter),
            // Only IM's network actions; the panel, Notes, sharing, status
            // and history work in every build.
            ("im.connect", Capability::Im),
            ("im.disconnect", Capability::Im),
            ("im.join", Capability::Im),
            ("im.leave", Capability::Im),
            ("im.direct", Capability::Im),
            ("lsp.", Capability::Lsp),
            // Every `run.*` action is a debugger (DAP) action.
            ("run.", Capability::Dap),
            ("project.", Capability::Tasks),
            ("tools.run_command", Capability::Tasks),
            ("tools.cancel_command", Capability::Tasks),
            ("tools.tasks", Capability::Tasks),
            ("go.next_error", Capability::Tasks),
            ("go.prev_error", Capability::Tasks),
            ("tools.test", Capability::Tasks),
            ("edit.pipe_selection", Capability::Tasks),
            ("edit.insert_command_output", Capability::Tasks),
        ];
        if CORE_IDS.contains(&action) {
            return None;
        }
        PREFIXES
            .iter()
            .find(|(p, _)| action.starts_with(p))
            .map(|&(_, c)| c)
    }
}

/// Whether `action` may run (and be listed) in this build: core actions always,
/// a capability's actions only when it is compiled in.
#[must_use]
pub fn is_available(action: &str) -> bool {
    Capability::for_action(action).is_none_or(Capability::enabled)
}

/// Whether `action` is an AI action: one the `ai` capability owns, which the
/// runtime `ai = "off"` setting (T730) also hides and refuses.
#[must_use]
pub fn is_ai_action(action: &str) -> bool {
    matches!(
        Capability::for_action(action),
        Some(Capability::Ai | Capability::AiAgents)
    )
}

/// The names of the capabilities compiled into this build, in [`Capability::ALL`]
/// order (for `--version --json` and `--doctor`).
#[must_use]
pub fn enabled_names() -> Vec<&'static str> {
    Capability::ALL
        .into_iter()
        .filter(|c| c.enabled())
        .map(Capability::name)
        .collect()
}

/// Every `--doctor` check for this build: the standard set from `vix-doctor`,
/// minus the probes that start a program (`git`, each LSP server) when that
/// capability is compiled out (a locked-down build never spawns them, not even
/// to look), plus the capabilities row and the terminal color-depth row (T628).
#[must_use]
pub fn doctor_checks(settings: &crate::settings::Settings) -> Vec<vix_doctor::Check> {
    let mut checks = vix_doctor::run(settings);
    checks.push(doctor_check());
    // The color depth frames are downsampled to (T628).
    let env = crate::term_caps::ProcessTermEnv::read();
    checks.push(crate::term_caps::doctor_check(&env.as_env()));
    checks
}

/// A `--doctor` / Help → Run Diagnostics row listing the compiled-in
/// capabilities, so a bug report says which build the user ran.
#[must_use]
pub fn doctor_check() -> vix_doctor::Check {
    vix_doctor::Check {
        name: t!("doctor.name_capabilities").to_string(),
        status: vix_doctor::Status::Pass,
        detail: enabled_names().join(", "),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Representative action ids resolve to the right capability, and core
    /// ids (or look-alikes such as `gitx.`) resolve to none.
    #[test]
    fn prefixes_map_to_their_capability() {
        assert_eq!(
            Capability::for_action("db.connections"),
            Some(Capability::Sql)
        );
        assert_eq!(
            Capability::for_action("script:foo"),
            Some(Capability::Script)
        );
        assert_eq!(
            Capability::for_action("tools.terminal"),
            Some(Capability::Terminal)
        );
        assert_eq!(
            Capability::for_action("terminal.new"),
            Some(Capability::Terminal)
        );
        assert_eq!(Capability::for_action("git.push"), Some(Capability::Git));
        assert_eq!(Capability::for_action("jj.log"), Some(Capability::Jj));
        assert_eq!(
            Capability::for_action("oc.containers"),
            Some(Capability::Oc)
        );
        assert_eq!(Capability::for_action("im.connect"), Some(Capability::Im));
        assert_eq!(Capability::for_action("im.panel"), None);
        assert_eq!(Capability::for_action("lsp.hover"), Some(Capability::Lsp));
        assert_eq!(Capability::for_action("run.start"), Some(Capability::Dap));
        assert_eq!(
            Capability::for_action("project.compile"),
            Some(Capability::Tasks)
        );
        // The dependency view only reads files (T939): every build has it.
        assert_eq!(Capability::for_action("project.dependencies"), None);
        assert_eq!(
            Capability::for_action("tools.run_command"),
            Some(Capability::Tasks)
        );
        assert_eq!(
            Capability::for_action("cowork.host"),
            Some(Capability::Cowork)
        );
        assert_eq!(Capability::for_action("file.save"), None);
        // Local FHIR Bundle inspection is core under its new and old ids
        // (T811); sending a request stays HTTP's.
        assert_eq!(Capability::for_action("tools.fhir_bundle"), None);
        assert_eq!(Capability::for_action("tools.fhir_clear"), None);
        assert_eq!(Capability::for_action("tools.http_fhir_bundle"), None);
        assert_eq!(Capability::for_action("tools.http_fhir_clear"), None);
        assert_eq!(
            Capability::for_action("tools.http_fhir_request"),
            Some(Capability::Http)
        );
        assert_eq!(
            Capability::for_action("tools.http_fhir_bundles"),
            Some(Capability::Http),
            "the exception is exact, not a prefix"
        );
        // Prefix match is on the dot: `github.*`-style ids are not Git's.
        assert_eq!(Capability::for_action("gitx.thing"), None);
    }

    /// `cowork` is opt-in: it tracks the Cargo feature exactly.
    #[test]
    fn cowork_is_off_unless_asked_for() {
        assert_eq!(Capability::Cowork.enabled(), cfg!(feature = "cowork"));
        assert_eq!(is_available("cowork.host"), cfg!(feature = "cowork"));
    }

    /// `jupyter` is opt-in too: its actions map to it and follow the feature.
    #[test]
    fn jupyter_is_off_unless_asked_for() {
        assert_eq!(
            Capability::for_action("jupyter.run"),
            Some(Capability::Jupyter)
        );
        assert_eq!(Capability::Jupyter.enabled(), cfg!(feature = "jupyter"));
        assert_eq!(is_available("jupyter.start"), cfg!(feature = "jupyter"));
    }

    /// `enabled_names` lists exactly the capabilities that are compiled in.
    #[test]
    fn default_build_has_every_capability() {
        if cfg!(feature = "sql") {
            assert!(is_available("db.connections"));
        }
        assert_eq!(
            enabled_names().len(),
            Capability::ALL.iter().filter(|c| c.enabled()).count()
        );
    }
}
