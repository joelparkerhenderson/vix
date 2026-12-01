//! Snippet variables in the App (T802): the host side of
//! [`vix_snippet_tool::Variables`]. [`App::snippet_variables`] snapshots
//! what a snippet body may ask for — the active tab's path, line, word and
//! selection, the workspace folder, the clipboard, the clock (`jiff`) and the
//! language's comment tokens — before the insertion changes any of it; the
//! pure engine in `vix-snippet-tool` does the parsing. Spec:
//! `crates/vix-snippets/spec/index.md`, "Variables (T802)".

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

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use super::App;

/// The values one snippet insertion resolves its variables from, captured
/// before the insertion. `RANDOM`, `RANDOM_HEX` and `UUID` are drawn afresh
/// for each occurrence, as in VS Code.
pub(crate) struct SnippetVars {
    /// Every other variable with a value.
    values: BTreeMap<String, String>,
}

impl vix_snippet_tool::Variables for SnippetVars {
    fn variable(&self, name: &str) -> Option<String> {
        match name {
            "RANDOM" => random_u64()
                .and_then(|n| n.checked_rem(1_000_000))
                .map(|n| format!("{n:06}")),
            "RANDOM_HEX" => random_u64()
                .and_then(|n| n.checked_rem(0x0100_0000))
                .map(|n| format!("{n:06x}")),
            "UUID" => Some(vix_uuid_tool::v4()),
            _ => self.values.get(name).cloned(),
        }
    }
}

/// Eight random bytes as a `u64`; `None` when the OS has no randomness to
/// give (the variable is then empty).
fn random_u64() -> Option<u64> {
    let mut bytes = [0u8; 8];
    getrandom::fill(&mut bytes).ok()?;
    Some(u64::from_le_bytes(bytes))
}

/// The language's line comment (`LINE_COMMENT`); empty for languages without one.
fn line_comment(lang: &str) -> &'static str {
    match lang {
        "rust" | "javascript" | "typescript" | "go" | "java" | "cpp" | "c" | "c_sharp" => "//",
        "python" | "shell" | "toml" | "yaml" | "org" => "#",
        "lua" | "sql" => "--",
        _ => "",
    }
}

/// The language's block comment delimiters (`BLOCK_COMMENT_START`,
/// `BLOCK_COMMENT_END`); empty for languages without one.
fn block_comment(lang: &str) -> (&'static str, &'static str) {
    match lang {
        "rust" | "javascript" | "typescript" | "go" | "java" | "cpp" | "c" | "c_sharp" | "css" => {
            ("/*", "*/")
        }
        "html" | "markdown" => ("<!--", "-->"),
        "python" => ("\"\"\"", "\"\"\""),
        "lua" => ("--[[", "]]"),
        _ => ("", ""),
    }
}

/// The date and time variables for `now`, in VS Code's formats: zero-padded
/// numbers, English month and day names, the offset as `+HH:MM`.
fn clock_values(now: &jiff::ZonedDateTime, values: &mut BTreeMap<String, String>) {
    for (name, format) in [
        ("CURRENT_YEAR", "%Y"),
        ("CURRENT_YEAR_SHORT", "%y"),
        ("CURRENT_MONTH", "%m"),
        ("CURRENT_MONTH_NAME", "%B"),
        ("CURRENT_MONTH_NAME_SHORT", "%b"),
        ("CURRENT_DATE", "%d"),
        ("CURRENT_DAY_NAME", "%A"),
        ("CURRENT_DAY_NAME_SHORT", "%a"),
        ("CURRENT_HOUR", "%H"),
        ("CURRENT_MINUTE", "%M"),
        ("CURRENT_SECOND", "%S"),
        ("CURRENT_TIMEZONE_OFFSET", "%:z"),
    ] {
        let mut s = String::new();
        if write!(s, "{}", now.strftime(format)).is_ok() {
            values.insert(name.to_string(), s);
        }
    }
    values.insert(
        "CURRENT_SECONDS_UNIX".to_string(),
        now.timestamp().as_second().to_string(),
    );
}

/// `path` as text, or `None` for a path with no UTF-8 form.
fn path_text(path: &Path) -> Option<String> {
    path.to_str().map(str::to_string)
}

/// `path`'s last component as text.
fn name_text(path: &Path) -> Option<String> {
    path.file_name()
        .and_then(|n| n.to_str())
        .map(str::to_string)
}

impl App {
    /// The snippet variables for an insertion at the cursor of the active
    /// tab now (see [`App::snippet_variables_at`]).
    pub(super) fn snippet_variables(&mut self) -> SnippetVars {
        self.snippet_variables_at(&jiff::ZonedDateTime::now())
    }

    /// The snippet variables for an insertion at the cursor of the active
    /// tab, with the clock reading `now`. `CLIPBOARD` is read here, so the
    /// insertion sees what was on the clipboard before it.
    ///
    /// The path variables come from the tab's path as the workspace knows it:
    /// in a remote workspace (`ssh://`, containers, T713) that is the path on
    /// the remote host, and a Cowork buffer's is its shared relative path.
    pub(super) fn snippet_variables_at(&mut self, now: &jiff::ZonedDateTime) -> SnippetVars {
        let mut values = BTreeMap::new();
        clock_values(now, &mut values);
        values.insert("CURSOR_INDEX".to_string(), "0".to_string());
        values.insert("CURSOR_NUMBER".to_string(), "1".to_string());
        let folders = self.workspace_folders.clone();
        let root = self.root.clone();
        let mut set = |name: &str, value: Option<String>| {
            if let Some(v) = value {
                values.insert(name.to_string(), v);
            }
        };
        let Some(tab) = self.editor.active_tab_mut() else {
            set("WORKSPACE_FOLDER", path_text(&root));
            set("WORKSPACE_NAME", name_text(&root));
            return SnippetVars { values };
        };
        let path: Option<PathBuf> = tab.path.as_ref().map(|p| {
            p.to_str()
                .and_then(|s| s.strip_prefix(crate::editor::REMOTE_PATH_PREFIX))
                .map_or_else(|| p.clone(), PathBuf::from)
        });
        // The workspace folder holding the file, else the workspace root.
        let folder = path
            .as_ref()
            .and_then(|p| {
                folders
                    .iter()
                    .find(|f| super::relative_under(f, p).is_some())
                    .cloned()
            })
            .unwrap_or(root);
        set("WORKSPACE_FOLDER", path_text(&folder));
        set("WORKSPACE_NAME", name_text(&folder));
        if let Some(p) = &path {
            set("TM_FILEPATH", path_text(p));
            set("TM_FILENAME", name_text(p));
            set(
                "TM_FILENAME_BASE",
                p.file_stem().and_then(|n| n.to_str()).map(str::to_string),
            );
            set("TM_DIRECTORY", p.parent().and_then(path_text));
            set(
                "RELATIVE_FILEPATH",
                path_text(super::relative_under(&folder, p).as_deref().unwrap_or(p)),
            );
        }
        let ed = &mut tab.editor;
        set("TM_SELECTED_TEXT", ed.get_selection_text());
        set("CLIPBOARD", ed.get_clipboard().ok());
        let cursor = ed.get_cursor();
        let code = ed.code_ref();
        let line = code.char_to_line(cursor);
        let start = code.line_to_char(line);
        let end = line
            .checked_add(1)
            .filter(|next| *next < code.len_lines())
            .map_or_else(|| code.len_chars(), |next| code.line_to_char(next));
        let text = code.slice(start, end);
        set(
            "TM_CURRENT_LINE",
            Some(text.trim_end_matches(['\n', '\r']).to_string()),
        );
        set("TM_LINE_INDEX", Some(line.to_string()));
        set("TM_LINE_NUMBER", line.checked_add(1).map(|n| n.to_string()));
        // The word under the caret, or the one it just ended.
        let word = ed
            .word_at(cursor)
            .or_else(|| cursor.checked_sub(1).and_then(|c| ed.word_at(c)))
            .map(|(_, _, w)| w);
        set("TM_CURRENT_WORD", word);
        let lang = ed.language().to_string();
        let (open, close) = block_comment(&lang);
        set("LINE_COMMENT", Some(line_comment(&lang).to_string()));
        set("BLOCK_COMMENT_START", Some(open.to_string()));
        set("BLOCK_COMMENT_END", Some(close.to_string()));
        SnippetVars { values }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::cov4::{app_at, temp};
    use vix_snippet_tool::{Variables as _, parse_with_variables};

    fn fixed_now() -> jiff::ZonedDateTime {
        "2026-03-04T05:06:07+01:00[+01:00]".parse().unwrap()
    }

    fn opened(tag: &str, rel: &str, text: &str) -> (App, PathBuf) {
        let root = temp(tag);
        let file = root.join(rel);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, text).unwrap();
        let mut a = app_at(&root);
        a.editor.open(&file, false).unwrap();
        (a, root)
    }

    #[test]
    fn the_app_supplies_path_line_word_and_clock_values() {
        let (mut a, root) = opened(
            "snippet-vars",
            "src/main.rs",
            "fn main() {\n    let hello_world = 1;\n}\n",
        );
        let file = root.join("src").join("main.rs");
        // Caret just after `hello_world` on line 2.
        a.editor.active_tab_mut().unwrap().editor.set_cursor(27);
        let v = a.snippet_variables_at(&fixed_now());
        let get = |n: &str| v.variable(n).unwrap_or_default();
        assert_eq!(get("TM_FILENAME"), "main.rs");
        assert_eq!(get("TM_FILENAME_BASE"), "main");
        assert_eq!(get("TM_DIRECTORY"), root.join("src").to_str().unwrap());
        assert_eq!(get("TM_FILEPATH"), file.to_str().unwrap());
        let rel = Path::new("src").join("main.rs");
        assert_eq!(get("RELATIVE_FILEPATH"), rel.to_str().unwrap());
        assert_eq!(get("WORKSPACE_FOLDER"), root.to_str().unwrap());
        assert_eq!(get("WORKSPACE_NAME"), name_text(&root).unwrap());
        assert_eq!(get("TM_CURRENT_LINE"), "    let hello_world = 1;");
        assert_eq!(get("TM_CURRENT_WORD"), "hello_world");
        assert_eq!(get("TM_LINE_INDEX"), "1");
        assert_eq!(get("TM_LINE_NUMBER"), "2");
        assert_eq!(get("LINE_COMMENT"), "//");
        assert_eq!(get("BLOCK_COMMENT_START"), "/*");
        assert_eq!(get("BLOCK_COMMENT_END"), "*/");
        for (name, want) in [
            ("CURRENT_YEAR", "2026"),
            ("CURRENT_YEAR_SHORT", "26"),
            ("CURRENT_MONTH", "03"),
            ("CURRENT_MONTH_NAME", "March"),
            ("CURRENT_MONTH_NAME_SHORT", "Mar"),
            ("CURRENT_DATE", "04"),
            ("CURRENT_DAY_NAME", "Wednesday"),
            ("CURRENT_DAY_NAME_SHORT", "Wed"),
            ("CURRENT_HOUR", "05"),
            ("CURRENT_MINUTE", "06"),
            ("CURRENT_SECOND", "07"),
            ("CURRENT_TIMEZONE_OFFSET", "+01:00"),
            ("CURRENT_SECONDS_UNIX", "1772597167"),
            ("CURSOR_INDEX", "0"),
            ("CURSOR_NUMBER", "1"),
        ] {
            assert_eq!(get(name), want, "{name}");
        }
        let random = get("RANDOM");
        assert!(
            random.len() == 6 && random.chars().all(|c| c.is_ascii_digit()),
            "{random}"
        );
        let hex = get("RANDOM_HEX");
        assert!(
            hex.len() == 6 && hex.chars().all(|c| c.is_ascii_hexdigit()),
            "{hex}"
        );
        assert_eq!(get("UUID").len(), 36);
        // The selection is empty, so a default stands in for it.
        let p = parse_with_variables("${TM_SELECTED_TEXT:none}", &v);
        assert_eq!(p.text, "none");
    }

    #[test]
    fn an_unsaved_buffer_has_no_path_values() {
        let mut a = app_at(&temp("snippet-vars-unsaved"));
        a.editor.new_tab_with_content("x");
        let v = a.snippet_variables_at(&fixed_now());
        assert_eq!(v.variable("TM_FILENAME"), None);
        assert_eq!(parse_with_variables("[$TM_FILENAME]", &v).text, "[]");
        assert_eq!(v.variable("LINE_COMMENT").as_deref(), Some(""));
        // No tab at all: only the workspace and the clock.
        a.editor.tabs.clear();
        let v = a.snippet_variables_at(&fixed_now());
        assert!(v.variable("WORKSPACE_FOLDER").is_some());
        assert_eq!(v.variable("TM_CURRENT_LINE"), None);
    }

    #[test]
    fn comment_tokens_follow_the_language() {
        assert_eq!(line_comment("python"), "#");
        assert_eq!(line_comment("sql"), "--");
        assert_eq!(line_comment("markdown"), "");
        assert_eq!(block_comment("html"), ("<!--", "-->"));
        assert_eq!(block_comment("lua"), ("--[[", "]]"));
        assert_eq!(block_comment("python").0, "\"\"\"");
        assert_eq!(block_comment("toml"), ("", ""));
    }

    #[test]
    fn a_snippet_with_variables_inserts_their_values() {
        let (mut a, _root) = opened("snippet-vars-insert", "notes.rs", "");
        a.insert_snippet_body(
            "$LINE_COMMENT ${TM_FILENAME/(.*)\\.rs/${1:/upcase}/}: ${1:todo} $UNKNOWN_X$0",
        );
        let text = a.editor.active_tab().unwrap().text();
        assert_eq!(text, "// NOTES: todo UNKNOWN_X");
        assert!(
            a.snippet_active(),
            "$1, the unknown variable and $0 are stops"
        );
    }

    #[test]
    fn a_selection_is_the_selected_text_variable() {
        let (mut a, _root) = opened("snippet-vars-sel", "a.rs", "body");
        a.editor
            .active_tab_mut()
            .unwrap()
            .editor
            .set_selection_range(0, 4);
        a.insert_snippet_body("{ $TM_SELECTED_TEXT }");
        assert_eq!(a.editor.active_tab().unwrap().text(), "{ body }");
    }

    /// A workspace root given through a symlink: the tab holds the file's
    /// canonical path, yet `RELATIVE_FILEPATH` is still relative to the
    /// workspace folder, which is named as the workspace gave it.
    #[cfg(unix)]
    #[test]
    fn relative_filepath_is_relative_under_a_symlinked_root() {
        let target = temp("snippet-vars-real");
        std::fs::create_dir_all(target.join("src")).unwrap();
        std::fs::write(target.join("src/main.rs"), "fn main() {}\n").unwrap();
        let holder = temp("snippet-vars-link");
        let link = holder.join("ws");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        let mut a = app_at(&link);
        a.editor.open(&link.join("src/main.rs"), false).unwrap();
        let v = a.snippet_variables_at(&fixed_now());
        let get = |n: &str| v.variable(n).unwrap_or_default();
        let rel = Path::new("src").join("main.rs");
        assert_eq!(get("RELATIVE_FILEPATH"), rel.to_str().unwrap());
        assert_eq!(get("WORKSPACE_FOLDER"), link.to_str().unwrap());
        let _ = std::fs::remove_dir_all(&holder);
        let _ = std::fs::remove_dir_all(&target);
    }
}
