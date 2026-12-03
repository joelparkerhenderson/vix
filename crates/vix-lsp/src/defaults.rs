//! Built-in language servers: the well-known servers Vix starts without any
//! `lsp_servers` entry, when they are installed and the workspace is trusted.
//!
//! [`available`] picks, for each built-in language your own `lsp_servers`
//! does not cover, the first candidate command whose program is on `PATH`.
//! Your entries always win: a built-in is never added for an extension any
//! of them handles. A language's candidates are its alternatives: the first
//! installed one runs, unless the `lsp_preferred` setting picks one
//! ([`Builtin::resolve_preferring`]). [`ADDITIONS`] run beside a
//! language's main server only in a project that configures them, and
//! [`install_hint`] says how to install every program named here (T907).
//! Spec: `crates/vix-lsp/spec/index.md`.

use std::collections::BTreeMap;
use std::path::Path;

use vix_settings::LspServer;

/// One built-in language: its LSP language id, the extensions it handles,
/// and the commands to try, in order of preference.
#[derive(Debug, Clone, Copy)]
pub struct Builtin {
    /// LSP `languageId`.
    pub language_id: &'static str,
    /// File extensions, without the dot.
    pub extensions: &'static [&'static str],
    /// Candidate launch commands (program then arguments), best first.
    pub candidates: &'static [&'static [&'static str]],
}

/// The built-in servers. Each language's candidates are its alternatives,
/// best first.
pub const BUILTINS: &[Builtin] = &[
    Builtin {
        language_id: "rust",
        extensions: &["rs"],
        candidates: &[&["rust-analyzer"]],
    },
    Builtin {
        language_id: "go",
        extensions: &["go"],
        candidates: &[&["gopls"]],
    },
    Builtin {
        language_id: "python",
        extensions: &["py", "pyi"],
        candidates: &[
            &["pyright-langserver", "--stdio"],
            &["basedpyright-langserver", "--stdio"],
            &["pylsp"],
        ],
    },
    Builtin {
        language_id: "typescript",
        extensions: &["ts", "tsx", "js", "jsx", "mjs", "cjs"],
        candidates: &[&["typescript-language-server", "--stdio"]],
    },
    Builtin {
        language_id: "c",
        extensions: &["c", "h", "cc", "cpp", "cxx", "hpp", "hh", "hxx"],
        candidates: &[&["clangd"]],
    },
    Builtin {
        language_id: "zig",
        extensions: &["zig"],
        candidates: &[&["zls"]],
    },
    Builtin {
        language_id: "lua",
        extensions: &["lua"],
        candidates: &[&["lua-language-server"]],
    },
    Builtin {
        language_id: "shellscript",
        extensions: &["sh", "bash"],
        candidates: &[&["bash-language-server", "start"]],
    },
    Builtin {
        language_id: "toml",
        extensions: &["toml"],
        candidates: &[&["taplo", "lsp", "stdio"]],
    },
    Builtin {
        language_id: "yaml",
        extensions: &["yaml", "yml"],
        candidates: &[&["yaml-language-server", "--stdio"]],
    },
];

/// A server that runs beside a built-in language's main server, only in a
/// project that uses it (T907): Ruff beside the Python server when the
/// project has a Ruff configuration, Biome beside the TypeScript server when
/// it has a `biome.json`.
#[derive(Debug, Clone, Copy)]
#[non_exhaustive]
pub struct Addition {
    /// Its name in Vix (the key of its server, shown in LSP Status): the main
    /// language's id, a colon and the tool, such as `python:ruff`. The part
    /// before the colon is the `languageId` it is sent
    /// ([`crate::document_language_id`]).
    pub language_id: &'static str,
    /// The [`Builtin::language_id`] it runs beside.
    pub beside: &'static str,
    /// File extensions, without the dot.
    pub extensions: &'static [&'static str],
    /// Launch command (program then arguments).
    pub command: &'static [&'static str],
    /// What in the workspace root says the project uses it; any one is
    /// enough.
    pub markers: &'static [Marker],
}

/// One sign, in a workspace root, that a project uses an [`Addition`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Marker {
    /// This file exists, such as `ruff.toml`.
    File(&'static str),
    /// This TOML file has this table or one inside it, such as
    /// `[tool.ruff]` or `[tool.ruff.lint]` in `pyproject.toml`.
    Table(&'static str, &'static str),
}

/// The additions.
pub const ADDITIONS: &[Addition] = &[
    Addition {
        language_id: "python:ruff",
        beside: "python",
        extensions: &["py", "pyi"],
        command: &["ruff", "server"],
        markers: &[
            Marker::File("ruff.toml"),
            Marker::File(".ruff.toml"),
            Marker::Table("pyproject.toml", "tool.ruff"),
        ],
    },
    Addition {
        language_id: "typescript:biome",
        beside: "typescript",
        extensions: &["ts", "tsx", "js", "jsx", "mjs", "cjs"],
        command: &["biome", "lsp-proxy"],
        markers: &[Marker::File("biome.json"), Marker::File("biome.jsonc")],
    },
];

/// How to install each program [`BUILTINS`] and [`ADDITIONS`] name: a
/// shell command, shown when none of a language's servers is installed.
const INSTALL_HINTS: &[(&str, &str)] = &[
    ("rust-analyzer", "rustup component add rust-analyzer"),
    ("gopls", "go install golang.org/x/tools/gopls@latest"),
    ("pyright-langserver", "npm install -g pyright"),
    ("basedpyright-langserver", "pip install basedpyright"),
    ("pylsp", "pip install python-lsp-server"),
    (
        "typescript-language-server",
        "npm install -g typescript-language-server typescript",
    ),
    #[cfg(windows)]
    ("clangd", "winget install LLVM.LLVM"),
    #[cfg(not(windows))]
    ("clangd", "brew install llvm"),
    #[cfg(windows)]
    ("zls", "scoop install zls"),
    #[cfg(not(windows))]
    ("zls", "brew install zls"),
    #[cfg(windows)]
    ("lua-language-server", "scoop install lua-language-server"),
    #[cfg(not(windows))]
    ("lua-language-server", "brew install lua-language-server"),
    (
        "bash-language-server",
        "npm install -g bash-language-server",
    ),
    ("taplo", "cargo install taplo-cli --locked --features lsp"),
    (
        "yaml-language-server",
        "npm install -g yaml-language-server",
    ),
    ("ruff", "pip install ruff"),
    ("biome", "npm install -g @biomejs/biome"),
];

/// The shell command that installs `program`, for every program
/// [`BUILTINS`] and [`ADDITIONS`] name (T907); `None` for any other.
#[must_use]
pub fn install_hint(program: &str) -> Option<&'static str> {
    INSTALL_HINTS
        .iter()
        .find(|(p, _)| *p == program)
        .map(|(_, hint)| *hint)
}

impl Builtin {
    /// Whether this built-in handles files with extension `ext` (any case).
    #[must_use]
    pub fn handles(&self, ext: &str) -> bool {
        self.extensions.iter().any(|e| e.eq_ignore_ascii_case(ext))
    }

    /// Whether one of `user`'s servers handles one of its extensions, in
    /// which case neither it nor its additions are added.
    #[must_use]
    pub fn covered_by(&self, user: &[LspServer]) -> bool {
        covered_by(user, self)
    }

    /// The candidate to run: `preferred` (a program name, from the
    /// `lsp_preferred` setting) when it is one of the candidates and
    /// `on_path` finds it, otherwise the first candidate `on_path` finds.
    /// A `preferred` name that is no candidate is ignored.
    #[must_use]
    pub fn choose(
        &self,
        preferred: Option<&str>,
        on_path: impl Fn(&str) -> bool,
    ) -> Option<&'static [&'static str]> {
        let program = |c: &&'static [&'static str]| c.first().copied();
        let picked = preferred.and_then(|want| {
            self.candidates
                .iter()
                .find(|c| program(c) == Some(want))
                .filter(|_| on_path(want))
        });
        picked
            .or_else(|| {
                self.candidates
                    .iter()
                    .find(|c| program(c).is_some_and(|p| Some(p) != preferred && on_path(p)))
            })
            .copied()
    }

    /// The program to suggest installing when none is: `preferred` when it
    /// is one of the candidates, otherwise the first candidate.
    #[must_use]
    pub fn suggested_program(&self, preferred: Option<&str>) -> &'static str {
        let programs = || self.candidates.iter().filter_map(|c| c.first().copied());
        programs()
            .find(|p| Some(*p) == preferred)
            .or_else(|| programs().next())
            .unwrap_or(self.language_id)
    }

    /// [`Builtin::resolve`], picking `preferred` among the candidates as
    /// [`Builtin::choose`] does.
    #[must_use]
    pub fn resolve_preferring(
        &self,
        user: &[LspServer],
        preferred: Option<&str>,
        on_path: impl Fn(&str) -> bool,
    ) -> Option<LspServer> {
        if covered_by(user, self) {
            return None;
        }
        let command = self.choose(preferred, on_path)?;
        Some(LspServer {
            language_id: self.language_id.to_string(),
            extensions: self.extensions.iter().map(|e| (*e).to_string()).collect(),
            command: command.iter().map(|a| (*a).to_string()).collect(),
        })
    }

    /// The server to add for this built-in: `None` when one of `user`'s
    /// servers handles any of its extensions, or none of its candidates'
    /// programs is on `PATH` by `on_path`; otherwise the first candidate
    /// that is. `user` is checked first, so a covered built-in looks up
    /// nothing.
    #[must_use]
    pub fn resolve(&self, user: &[LspServer], on_path: impl Fn(&str) -> bool) -> Option<LspServer> {
        self.resolve_preferring(user, None, on_path)
    }
}

impl Addition {
    /// Its program (the first word of its command).
    #[must_use]
    pub fn program(&self) -> &'static str {
        self.command.first().copied().unwrap_or(self.language_id)
    }

    /// Whether the project at `root` uses it: one of its [`Marker`]s is
    /// there.
    #[must_use]
    pub fn used_in(&self, root: &Path) -> bool {
        self.markers.iter().any(|m| match m {
            Marker::File(name) => root.join(name).is_file(),
            Marker::Table(name, table) => {
                std::fs::read_to_string(root.join(name)).is_ok_and(|text| has_table(&text, table))
            }
        })
    }

    /// Its server entry.
    #[must_use]
    pub fn server(&self) -> LspServer {
        LspServer {
            language_id: self.language_id.to_string(),
            extensions: self.extensions.iter().map(|e| (*e).to_string()).collect(),
            command: self.command.iter().map(|a| (*a).to_string()).collect(),
        }
    }
}

/// The additions that run beside the built-in language `language_id`.
pub fn additions_for(language_id: &str) -> impl Iterator<Item = &'static Addition> + '_ {
    ADDITIONS.iter().filter(move |a| a.beside == language_id)
}

/// Whether TOML `text` opens table `table` or one inside it: a line
/// `[table]` or `[table.…]` (leading spaces allowed). A line scan, not a
/// parse: enough to tell whether a project configures a tool.
fn has_table(text: &str, table: &str) -> bool {
    text.lines().any(|line| {
        line.trim_start()
            .strip_prefix('[')
            .and_then(|rest| rest.strip_prefix(table))
            .is_some_and(|rest| rest.starts_with(']') || rest.starts_with('.'))
    })
}

/// The built-ins that handle extension `ext` (any case), in [`BUILTINS`]
/// order; none for an extension no built-in serves, such as `log`.
pub fn for_extension(ext: &str) -> impl Iterator<Item = &'static Builtin> + '_ {
    BUILTINS.iter().filter(move |b| b.handles(ext))
}

/// The built-in servers to add to `user`: one per built-in language whose
/// extensions none of `user` handles, using its first candidate whose
/// program `on_path` finds.
///
/// This looks up every built-in's programs on `PATH`; the App instead
/// resolves one language at a time with [`for_extension`] and
/// [`Builtin::resolve`], when a file of that language first opens (T830).
#[must_use]
pub fn available(user: &[LspServer], on_path: impl Fn(&str) -> bool) -> Vec<LspServer> {
    BUILTINS
        .iter()
        .filter_map(|b| b.resolve(user, &on_path))
        .collect()
}

/// Whether any of `user`'s servers handles one of `builtin`'s extensions,
/// in which case the built-in is never added.
fn covered_by(user: &[LspServer], builtin: &Builtin) -> bool {
    builtin.extensions.iter().any(|ext| {
        user.iter()
            .any(|s| s.extensions.iter().any(|e| e.eq_ignore_ascii_case(ext)))
    })
}

/// The built-in server [`available`] would start for a file with extension
/// `ext`, by program name, if any.
///
/// Only the candidates of the built-ins that handle `ext` are looked up on
/// `PATH` (none for an extension no built-in handles, such as `.log`):
/// this runs every time a file opens in a workspace with no trust decision
/// yet, and each lookup is a `stat` per `PATH` entry (T830).
#[must_use]
pub fn program_for(
    user: &[LspServer],
    ext: &str,
    on_path: impl Fn(&str) -> bool,
) -> Option<String> {
    program_for_preferring(user, &BTreeMap::new(), ext, on_path)
}

/// [`program_for`], with `preferred` (the `lsp_preferred` setting:
/// language id to program) picking among each language's alternatives as
/// [`Builtin::choose`] does.
#[must_use]
pub fn program_for_preferring(
    user: &[LspServer],
    preferred: &BTreeMap<String, String>,
    ext: &str,
    on_path: impl Fn(&str) -> bool,
) -> Option<String> {
    for_extension(ext)
        .filter(|b| !covered_by(user, b))
        .find_map(|b| {
            b.choose(preferred.get(b.language_id).map(String::as_str), &on_path)
                .and_then(|c| c.first())
        })
        .map(|program| (*program).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn server(lang: &str, exts: &[&str], cmd: &[&str]) -> LspServer {
        LspServer {
            language_id: lang.to_string(),
            extensions: exts.iter().map(|e| (*e).to_string()).collect(),
            command: cmd.iter().map(|c| (*c).to_string()).collect(),
        }
    }

    #[test]
    fn only_installed_servers_are_offered() {
        let found = available(&[], |p| p == "rust-analyzer" || p == "gopls");
        let langs: Vec<&str> = found.iter().map(|s| s.language_id.as_str()).collect();
        assert_eq!(langs, ["rust", "go"]);
        assert_eq!(found[0].command, ["rust-analyzer"]);
        assert_eq!(found[0].extensions, ["rs"]);
        assert_eq!(available(&[], |_| false), vec![]);
    }

    #[test]
    fn the_first_installed_candidate_wins() {
        let found = available(&[], |p| p == "pylsp" || p == "basedpyright-langserver");
        assert_eq!(found[0].command, ["basedpyright-langserver", "--stdio"]);
        let found = available(&[], |p| p == "pylsp");
        assert_eq!(found[0].command, ["pylsp"]);
    }

    #[test]
    fn your_own_servers_win() {
        let user = [server("rust", &["rs"], &["my-ra"])];
        let found = available(&user, |_| true);
        assert!(found.iter().all(|s| s.language_id != "rust"), "{found:?}");
        // One shared extension is enough to drop the whole built-in.
        let user = [server("js", &["JS"], &["my-js"])];
        assert!(
            available(&user, |_| true)
                .iter()
                .all(|s| s.language_id != "typescript")
        );
    }

    #[test]
    fn program_for_an_extension() {
        assert_eq!(
            program_for(&[], "rs", |p| p == "rust-analyzer"),
            Some("rust-analyzer".into())
        );
        assert_eq!(
            program_for(&[], "RS", |p| p == "rust-analyzer"),
            Some("rust-analyzer".into())
        );
        assert_eq!(program_for(&[], "rs", |_| false), None);
        assert_eq!(program_for(&[], "txt", |_| true), None);
        let user = [server("rust", &["rs"], &["mine"])];
        assert_eq!(program_for(&user, "rs", |_| true), None);
    }

    /// The old `program_for`: everything [`available`] finds, then the one
    /// for `ext`.
    fn program_for_oracle(
        user: &[LspServer],
        ext: &str,
        on_path: impl Fn(&str) -> bool,
    ) -> Option<String> {
        available(user, on_path)
            .into_iter()
            .find(|s| s.extensions.iter().any(|e| e.eq_ignore_ascii_case(ext)))
            .and_then(|s| s.command.into_iter().next())
    }

    #[test]
    fn program_for_agrees_with_available_for_every_extension() {
        let programs: Vec<&str> = BUILTINS
            .iter()
            .flat_map(|b| b.candidates.iter().filter_map(|c| c.first().copied()))
            .collect();
        let users = [
            Vec::new(),
            vec![server("rust", &["rs"], &["mine"])],
            vec![
                server("js", &["JS"], &["mine"]),
                server("y", &["yml"], &["y"]),
            ],
        ];
        let mut exts: Vec<&str> = BUILTINS
            .iter()
            .flat_map(|b| b.extensions.iter().copied())
            .collect();
        exts.extend(["RS", "Py", "txt", "log", ""]);
        // Every program installed, none, and each one alone or missing alone.
        let mut installs: Vec<Vec<&str>> = vec![programs.clone(), Vec::new()];
        for p in &programs {
            installs.push(vec![p]);
            installs.push(programs.iter().copied().filter(|q| q != p).collect());
        }
        for user in &users {
            for installed in &installs {
                let on_path = |p: &str| installed.contains(&p);
                for ext in &exts {
                    assert_eq!(
                        program_for(user, ext, on_path),
                        program_for_oracle(user, ext, on_path),
                        "{ext} with {installed:?} and {user:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn program_for_looks_up_only_the_extensions_own_candidates() {
        let asked = std::cell::RefCell::new(Vec::new());
        let on_path = |p: &str| {
            asked.borrow_mut().push(p.to_string());
            false
        };
        assert_eq!(program_for(&[], "log", on_path), None);
        assert!(asked.borrow().is_empty(), "{:?}", asked.borrow());
        assert_eq!(program_for(&[], "py", on_path), None);
        assert_eq!(
            *asked.borrow(),
            ["pyright-langserver", "basedpyright-langserver", "pylsp"]
        );
    }

    /// Resolving one extension at a time, as the App does when each
    /// language's first file opens (T830), adds exactly what [`available`]
    /// adds up front, and each built-in only once.
    #[test]
    fn resolving_per_extension_matches_available() {
        let users = [
            Vec::new(),
            vec![server("rust", &["rs"], &["my-ra"])],
            vec![server("js", &["JS"], &["my-js"])],
        ];
        let installs: [&[&str]; 3] = [
            &[
                "rust-analyzer",
                "pylsp",
                "clangd",
                "typescript-language-server",
            ],
            &[],
            &["gopls", "taplo", "yaml-language-server"],
        ];
        for user in &users {
            for installed in installs {
                let on_path = |p: &str| installed.contains(&p);
                let mut seen: Vec<&str> = Vec::new();
                let mut lazily = Vec::new();
                for ext in BUILTINS.iter().flat_map(|b| b.extensions.iter()) {
                    for b in for_extension(ext) {
                        if seen.contains(&b.language_id) {
                            continue;
                        }
                        seen.push(b.language_id);
                        lazily.extend(b.resolve(user, on_path));
                    }
                }
                assert_eq!(lazily, available(user, on_path), "{installed:?} {user:?}");
            }
        }
        assert_eq!(for_extension("log").count(), 0);
        assert_eq!(
            for_extension("PY")
                .map(|b| b.language_id)
                .collect::<Vec<_>>(),
            ["python"]
        );
    }

    #[test]
    fn a_covered_builtin_looks_up_nothing() {
        let asked = std::cell::RefCell::new(Vec::new());
        let on_path = |p: &str| {
            asked.borrow_mut().push(p.to_string());
            true
        };
        let user = [server("rust", &["rs"], &["my-ra"])];
        let rust = for_extension("rs").next().unwrap();
        assert_eq!(rust.resolve(&user, on_path), None);
        assert!(asked.borrow().is_empty(), "{:?}", asked.borrow());
    }

    #[test]
    fn builtins_do_not_overlap() {
        let mut seen: Vec<&str> = Vec::new();
        for b in BUILTINS {
            assert!(!b.candidates.is_empty(), "{}", b.language_id);
            for e in b.extensions {
                assert!(!seen.contains(e), "{e} is in two built-ins");
                seen.push(e);
            }
        }
    }

    #[test]
    fn every_program_has_an_install_hint() {
        let programs = BUILTINS
            .iter()
            .flat_map(|b| b.candidates.iter().filter_map(|c| c.first().copied()))
            .chain(ADDITIONS.iter().map(Addition::program));
        for p in programs {
            let hint = install_hint(p).unwrap_or_else(|| panic!("{p} has no install hint"));
            assert!(!hint.trim().is_empty(), "{p}");
        }
        assert_eq!(
            install_hint("rust-analyzer"),
            Some("rustup component add rust-analyzer")
        );
        assert_eq!(install_hint("not-a-server"), None);
    }

    #[test]
    fn a_preferred_alternative_runs_when_installed() {
        let python = for_extension("py").next().unwrap();
        let all = |_: &str| true;
        assert_eq!(
            python.choose(None, all).unwrap(),
            ["pyright-langserver", "--stdio"]
        );
        assert_eq!(python.choose(Some("pylsp"), all).unwrap(), ["pylsp"]);
        // Preferred but not installed: the usual order, without asking twice.
        let asked = std::cell::RefCell::new(Vec::new());
        let only_based = |p: &str| {
            asked.borrow_mut().push(p.to_string());
            p == "basedpyright-langserver"
        };
        assert_eq!(
            python.choose(Some("pylsp"), only_based).unwrap(),
            ["basedpyright-langserver", "--stdio"]
        );
        assert_eq!(
            *asked.borrow(),
            ["pylsp", "pyright-langserver", "basedpyright-langserver"]
        );
        // A name that is no alternative is ignored.
        assert_eq!(
            python.choose(Some("jedi"), all).unwrap(),
            ["pyright-langserver", "--stdio"]
        );
        let mut preferred = BTreeMap::new();
        preferred.insert("python".to_string(), "pylsp".to_string());
        assert_eq!(
            program_for_preferring(&[], &preferred, "py", all),
            Some("pylsp".into())
        );
        let server = python
            .resolve_preferring(&[], Some("basedpyright-langserver"), all)
            .unwrap();
        assert_eq!(server.command, ["basedpyright-langserver", "--stdio"]);
        assert_eq!(python.suggested_program(None), "pyright-langserver");
        assert_eq!(python.suggested_program(Some("pylsp")), "pylsp");
        assert_eq!(python.suggested_program(Some("jedi")), "pyright-langserver");
    }

    #[test]
    fn additions_need_the_projects_own_configuration() {
        let root = vix_fileops::user_dirs::temp_dir()
            .join(format!("vix-lsp-additions-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let ruff = additions_for("python").next().unwrap();
        let biome = additions_for("typescript").next().unwrap();
        assert_eq!(ruff.program(), "ruff");
        assert_eq!(biome.program(), "biome");
        assert_eq!(additions_for("rust").count(), 0);
        assert!(!ruff.used_in(&root) && !biome.used_in(&root));
        std::fs::write(
            root.join("pyproject.toml"),
            "[project]\nname = \"x\"\n[tool.ruffle]\n",
        )
        .unwrap();
        assert!(!ruff.used_in(&root), "another tool's table");
        std::fs::write(
            root.join("pyproject.toml"),
            "[project]\n  [tool.ruff.lint]\nselect = []\n",
        )
        .unwrap();
        assert!(ruff.used_in(&root));
        std::fs::remove_file(root.join("pyproject.toml")).unwrap();
        std::fs::write(root.join("ruff.toml"), "").unwrap();
        assert!(ruff.used_in(&root));
        std::fs::write(root.join("biome.json"), "{}").unwrap();
        assert!(biome.used_in(&root));
        let server = ruff.server();
        assert_eq!(server.language_id, "python:ruff");
        assert_eq!(server.command, ["ruff", "server"]);
        assert_eq!(crate::document_language_id(&server.language_id), "python");
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn additions_run_beside_a_builtin_and_do_not_share_its_key() {
        for a in ADDITIONS {
            let main = BUILTINS.iter().find(|b| b.language_id == a.beside);
            let main = main.unwrap_or_else(|| panic!("{} beside nothing", a.language_id));
            assert!(
                a.extensions.iter().all(|e| main.handles(e)),
                "{}",
                a.language_id
            );
            assert_ne!(a.language_id, main.language_id);
            assert_eq!(crate::document_language_id(a.language_id), main.language_id);
        }
    }
}
