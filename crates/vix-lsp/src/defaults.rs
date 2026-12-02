//! Built-in language servers: the well-known servers Vix starts without any
//! `lsp_servers` entry, when they are installed and the workspace is trusted.
//!
//! [`available`] picks, for each built-in language your own `lsp_servers`
//! does not cover, the first candidate command whose program is on `PATH`.
//! Your entries always win: a built-in is never added for an extension any
//! of them handles. Spec: `crates/vix-lsp/spec/index.md`.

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

/// The built-in servers.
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

impl Builtin {
    /// Whether this built-in handles files with extension `ext` (any case).
    #[must_use]
    pub fn handles(&self, ext: &str) -> bool {
        self.extensions.iter().any(|e| e.eq_ignore_ascii_case(ext))
    }

    /// The server to add for this built-in: `None` when one of `user`'s
    /// servers handles any of its extensions, or none of its candidates'
    /// programs is on `PATH` by `on_path`; otherwise the first candidate
    /// that is. `user` is checked first, so a covered built-in looks up
    /// nothing.
    #[must_use]
    pub fn resolve(&self, user: &[LspServer], on_path: impl Fn(&str) -> bool) -> Option<LspServer> {
        if covered_by(user, self) {
            return None;
        }
        let command = self
            .candidates
            .iter()
            .find(|c| c.first().is_some_and(|program| on_path(program)))?;
        Some(LspServer {
            language_id: self.language_id.to_string(),
            extensions: self.extensions.iter().map(|e| (*e).to_string()).collect(),
            command: command.iter().map(|a| (*a).to_string()).collect(),
        })
    }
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
    for_extension(ext)
        .filter(|b| !covered_by(user, b))
        .find_map(|b| {
            b.candidates
                .iter()
                .find_map(|c| c.first().filter(|program| on_path(program)))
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
}
