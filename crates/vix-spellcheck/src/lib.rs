//! Spell-checking for the Vix editor.
//!
//! Wraps the pure-Rust [`spellbook`] Hunspell checker. A [`SpellChecker`] loads a
//! `index.aff` + `index.dic` pair — e.g. from the repo's `dictionaries/<locale>/`
//! set (the [wooorm/dictionaries] layout) — and answers two questions: is a word
//! spelled correctly ([`SpellChecker::check`]) and what are some corrections
//! ([`SpellChecker::suggest`]). It also keeps a session **user dictionary** (added
//! words) and an **ignore** set.
//!
//! For editor integration, [`SpellChecker::misspellings_in`] tokenizes a slice of
//! text (intended to be a comment or string range) and returns the character
//! spans of the misspelled words, skipping things that look like code:
//! all-caps acronyms (`HTTP`), camel/Pascal-case identifiers (`fooBar`), and very
//! short tokens.
//!
//! [`spellbook`]: https://crates.io/crates/spellbook
//!
//! Dictionary discovery is separate from checking: [`system_dictionary_dirs`]
//! lists the platform's Hunspell directories, [`find_dictionary`] resolves a
//! locale to an `.aff`/`.dic` pair inside them, and [`load_for`] strings those
//! together (explicit path, then `./dictionaries`, then system dirs). The
//! optional `hunspell` Cargo feature additionally asks a `hunspell` binary on
//! `PATH` for its search directories. Spec: `crates/vix-spellcheck/spec/index.md`.
//!
//! # Examples
//! ```
//! use vix_spellcheck::SpellChecker;
//!
//! let sc = SpellChecker::from_strings(
//!     "SET UTF-8\n",
//!     "2\nhello\nworld\n",
//! )
//! .unwrap();
//! assert!(sc.check("hello"));
//! assert!(sc.check("Hello")); // sentence-initial capital
//! assert!(!sc.check("helo"));
//! // (start, end) character spans of misspelled prose words.
//! assert_eq!(sc.misspellings_in("hello wurld", 10), vec![(16, 21)]);
//! ```
//!
//! [wooorm/dictionaries]: https://github.com/wooorm/dictionaries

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

use std::collections::HashSet;
use std::path::{Path, PathBuf};
#[cfg(feature = "hunspell")]
use std::process::Command;

use spellbook::Dictionary;

/// Default cap on how many suggestions [`SpellChecker::suggest`] returns.
pub const DEFAULT_MAX_SUGGESTIONS: usize = 7;

/// An error loading or parsing a dictionary.
///
/// `Display` gives a short English diagnostic (these are developer-facing and
/// not translated). `Io` does not implement `source`.
#[derive(Debug)]
pub enum Error {
    /// Reading an `.aff`/`.dic` file failed.
    Io(std::io::Error),
    /// `spellbook` could not parse the dictionary.
    Parse(String),
    /// No dictionary directory matched the requested locale (or its fallbacks).
    NotFound(String),
}

/// Short diagnostic including the underlying I/O or parse message.
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Io(e) => write!(f, "dictionary I/O error: {e}"),
            Error::Parse(e) => write!(f, "dictionary parse error: {e}"),
            Error::NotFound(loc) => write!(f, "no dictionary found for locale '{loc}'"),
        }
    }
}

impl std::error::Error for Error {}

/// A loaded dictionary plus the session's user/ignore words.
///
/// The user and ignore sets live only in memory for the life of the checker;
/// persisting added words is the host's job. Both sets are consulted before the
/// dictionary, so they take effect immediately without reloading it.
pub struct SpellChecker {
    dict: Dictionary,
    user: HashSet<String>,
    ignored: HashSet<String>,
    max_suggestions: usize,
}

impl SpellChecker {
    /// Build a checker from in-memory `.aff` and `.dic` contents.
    ///
    /// The `.aff` text carries the affix rules and the `.dic` text the word
    /// list (first line is the entry count).
    ///
    /// # Errors
    /// Returns [`Error::Parse`] if `spellbook` rejects the dictionary.
    pub fn from_strings(aff: &str, dic: &str) -> Result<Self, Error> {
        let dict = Dictionary::new(aff, dic).map_err(|e| Error::Parse(format!("{e:?}")))?;
        Ok(SpellChecker {
            dict,
            user: HashSet::new(),
            ignored: HashSet::new(),
            max_suggestions: DEFAULT_MAX_SUGGESTIONS,
        })
    }

    /// Load the dictionary for `locale` from `dir`, reading
    /// `<dir>/<resolved>/index.aff` and `index.dic`. The locale is resolved
    /// against a fallback chain (e.g. `en-GB` → `en`, then `en`), so a regional
    /// request still finds the base language.
    ///
    /// # Errors
    /// Returns [`Error::NotFound`] when no candidate directory has both files,
    /// [`Error::Io`] on a read failure, or [`Error::Parse`] on a parse failure.
    pub fn load(dir: &Path, locale: &str) -> Result<Self, Error> {
        for candidate in locale_candidates(locale) {
            let sub = dir.join(&candidate);
            let aff = sub.join("index.aff");
            let dic = sub.join("index.dic");
            if aff.is_file() && dic.is_file() {
                let aff_s = std::fs::read_to_string(&aff).map_err(Error::Io)?;
                let dic_s = std::fs::read_to_string(&dic).map_err(Error::Io)?;
                return Self::from_strings(&aff_s, &dic_s);
            }
        }
        Err(Error::NotFound(locale.to_string()))
    }

    /// Override the suggestion cap (default [`DEFAULT_MAX_SUGGESTIONS`]).
    #[must_use]
    pub fn with_max_suggestions(mut self, max: usize) -> Self {
        self.max_suggestions = max;
        self
    }

    /// Whether `word` is spelled correctly: in the ignore set, the user
    /// dictionary, or the loaded dictionary. A sentence-initial capital is
    /// accepted by also trying the lowercased form (user-dictionary words are
    /// also matched case-insensitively that way; ignored words are exact-match
    /// only).
    #[must_use]
    pub fn check(&self, word: &str) -> bool {
        if self.ignored.contains(word) || self.user.contains(word) {
            return true;
        }
        if self.dict.check(word) {
            return true;
        }
        // Retry lowercased so "Hello" passes when only "hello" is listed;
        // skip the redundant lookup when lowercasing changes nothing.
        let lower = word.to_lowercase();
        lower != word && (self.user.contains(&lower) || self.dict.check(&lower))
    }

    /// Up to `max_suggestions` corrections for a (presumably misspelled) word.
    ///
    /// Suggestions come from `spellbook` only; user-dictionary words are not
    /// offered. Order is the dictionary's own ranking.
    #[must_use]
    pub fn suggest(&self, word: &str) -> Vec<String> {
        let mut out = Vec::new();
        self.dict.suggest(word, &mut out);
        out.truncate(self.max_suggestions);
        out
    }

    /// Add a word to the session user dictionary (treated as correct hereafter).
    pub fn add_word(&mut self, word: &str) {
        self.user.insert(word.to_string());
    }

    /// Ignore a word for the rest of the session (treated as correct, but not a
    /// permanent dictionary addition).
    pub fn ignore_word(&mut self, word: &str) {
        self.ignored.insert(word.to_string());
    }

    /// Find misspelled words in `text`, returning their character spans offset by
    /// `base` (the char position of `text` within the larger buffer). Tokens that
    /// look like code — all-caps acronyms, camel/Pascal-case identifiers, and
    /// very short words — are skipped.
    ///
    /// Spans are half-open `(start, end)` in *characters* (not bytes), so they
    /// can be used directly as editor positions. See `should_check` for the
    /// exact skip heuristics.
    #[must_use]
    pub fn misspellings_in(&self, text: &str, base: usize) -> Vec<(usize, usize)> {
        tokenize(text)
            .into_iter()
            .filter(|(_, _, w)| should_check(w))
            .filter(|(_, _, w)| !self.check(w))
            // A span whose position does not fit `usize` cannot be reported.
            .filter_map(|(start, end, _)| Some((base.checked_add(start)?, base.checked_add(end)?)))
            .collect()
    }
}

/// The locale-directory fallback chain: the locale itself, its base language
/// (before the first `-`), and `en` as a final resort — deduplicated, order kept.
fn locale_candidates(locale: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut push = |c: String| {
        if !c.is_empty() && !out.contains(&c) {
            out.push(c);
        }
    };
    push(locale.to_string());
    if let Some((base, _)) = locale.split_once('-') {
        push(base.to_string());
    }
    push("en".to_string());
    out
}

/// Split `text` into `(start_char, end_char_exclusive, word)` tokens: maximal
/// runs of alphabetic characters, allowing an apostrophe between two letters
/// (so `don't` stays one token). Offsets are character indices, matching the
/// editor's addressing; a curly apostrophe (U+2019) is accepted and normalised
/// to `'` in the token text, though the span still covers the original char.
fn tokenize(text: &str) -> Vec<(usize, usize, String)> {
    let chars: Vec<char> = text.chars().collect();
    let n = chars.len();
    // The next index; an index is below `n` here, so it cannot overflow, and
    // the end of the text is where scanning stops anyway.
    let bump = |i: usize| i.checked_add(1).unwrap_or(n);
    let mut tokens = Vec::new();
    let mut i = 0;
    while let Some(&first) = chars.get(i) {
        if !first.is_alphabetic() {
            i = bump(i);
            continue;
        }
        let start = i;
        let mut word = String::new();
        while let Some(&c) = chars.get(i) {
            if c.is_alphabetic() {
                word.push(c);
                i = bump(i);
            // An apostrophe joins two letters only (not leading or trailing,
            // so a quote mark around a word is not part of the token).
            } else if (c == '\'' || c == '\u{2019}')
                && !word.is_empty()
                && chars.get(bump(i)).is_some_and(|next| next.is_alphabetic())
            {
                word.push('\'');
                i = bump(i);
            } else {
                break;
            }
        }
        tokens.push((start, i, word));
    }
    tokens
}

/// Whether a token is worth spell-checking (i.e. looks like a prose word, not
/// code): at least three letters, not an all-caps acronym, and no interior
/// capital (which would mark a camel/Pascal-case identifier).
fn should_check(word: &str) -> bool {
    let letters = word.chars().filter(|c| c.is_alphabetic()).count();
    if letters < 3 {
        return false;
    }
    let has_upper = word.chars().any(char::is_uppercase);
    let all_caps = has_upper
        && word
            .chars()
            .filter(|c| c.is_alphabetic())
            .all(char::is_uppercase);
    if all_caps {
        return false;
    }
    // An uppercase letter anywhere but the first position => identifier-like.
    if word.chars().skip(1).any(char::is_uppercase) {
        return false;
    }
    true
}

/// Dictionary-name candidates for a locale, most specific first. Covers both the
/// `en-GB` and Hunspell `en_GB` spellings plus the base language `en`.
fn dict_name_candidates(locale: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut push = |s: String| {
        if !s.is_empty() && !out.contains(&s) {
            out.push(s);
        }
    };
    push(locale.to_string());
    push(locale.replace('-', "_"));
    push(locale.replace('_', "-"));
    if let Some(base) = locale.split(['-', '_']).next() {
        push(base.to_string());
    }
    out
}

/// Executable extensions checked by [`which_on_path_in`].
#[cfg(feature = "hunspell")]
fn path_exts_for(windows: bool, pathext: Option<&str>) -> Vec<String> {
    if windows {
        pathext
            .unwrap_or(".EXE")
            .split(';')
            .map(str::to_string)
            .collect()
    } else {
        vec![String::new()]
    }
}

/// Resolve `name` within a `PATH`-formatted string `path_var` (never searching
/// empty segments / cwd).
#[cfg(feature = "hunspell")]
fn which_on_path_in(
    name: &str,
    path_var: &std::ffi::OsStr,
    windows: bool,
    pathext: Option<&str>,
) -> Option<PathBuf> {
    let exts = path_exts_for(windows, pathext);
    for dir in std::env::split_paths(path_var) {
        if dir.as_os_str().is_empty() {
            continue;
        }
        for ext in &exts {
            let candidate = dir.join(format!("{name}{ext}"));
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

/// Resolve `name` on `PATH` only (never the current directory), returning its
/// absolute path. On Windows a bare `Command::new(name)` would also search the
/// process's cwd — so if Vix were launched from inside a malicious repo, a
/// planted `hunspell.exe` there would run. Resolving against `PATH` closes that.
#[cfg(feature = "hunspell")]
fn which_on_path(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    let pathext = std::env::var("PATHEXT").ok();
    which_on_path_in(name, &path, cfg!(windows), pathext.as_deref())
}

/// Parse the `SEARCH PATH:` section of `hunspell -D` stderr output.
#[cfg(feature = "hunspell")]
fn parse_hunspell_search_dirs(stderr: &str) -> Vec<PathBuf> {
    let mut lines = stderr.lines();
    while let Some(line) = lines.next() {
        if line.trim_start().starts_with("SEARCH PATH:")
            && let Some(paths) = lines.next()
        {
            return paths
                .split(':')
                .filter(|p| !p.is_empty())
                .map(PathBuf::from)
                .collect();
        }
    }
    Vec::new()
}

/// Parse the search paths reported by `hunspell -D` (printed to stderr under a
/// `SEARCH PATH:` header as a colon-separated list).
#[cfg(feature = "hunspell")]
fn hunspell_search_dirs() -> Vec<PathBuf> {
    let Some(hunspell) = which_on_path("hunspell") else {
        return Vec::new();
    };
    let Ok(out) = Command::new(hunspell).arg("-D").output() else {
        return Vec::new();
    };
    parse_hunspell_search_dirs(&String::from_utf8_lossy(&out.stderr))
}

/// Without the `hunspell` feature the binary is never asked.
#[cfg(not(feature = "hunspell"))]
fn hunspell_search_dirs() -> Vec<PathBuf> {
    Vec::new()
}

/// Candidate standard Hunspell dictionary directories for the given OS flag
/// and user paths, before existence filtering.
fn platform_dictionary_dirs(macos: bool, home: Option<&Path>, xdg: Option<&Path>) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    if macos {
        dirs.push(PathBuf::from("/Library/Spelling"));
        if let Some(h) = home {
            dirs.push(h.join("Library/Spelling"));
        }
        dirs.push(PathBuf::from("/opt/homebrew/share/hunspell"));
        dirs.push(PathBuf::from("/usr/local/share/hunspell"));
        if let Some(h) = home {
            dirs.push(h.join("Library/Dictionaries"));
        }
    } else {
        dirs.push(PathBuf::from("/usr/share/hunspell"));
        dirs.push(PathBuf::from("/usr/local/share/hunspell"));
    }
    if let Some(x) = xdg {
        dirs.push(x.join("hunspell"));
    }
    dirs
}

/// The platform's standard Hunspell dictionary directories that currently exist,
/// augmented with whatever `hunspell -D` reports (only with the `hunspell`
/// feature). Order is best-first.
///
/// Directories are chosen by `cfg!(target_os)` plus `$HOME` and
/// `$XDG_DATA_HOME`; nonexistent ones are filtered out and duplicates removed.
#[must_use]
pub fn system_dictionary_dirs() -> Vec<PathBuf> {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let xdg = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| home.as_ref().map(|h| h.join(".local/share")));

    let mut dirs =
        platform_dictionary_dirs(cfg!(target_os = "macos"), home.as_deref(), xdg.as_deref());
    dirs.extend(hunspell_search_dirs());

    // Keep existing directories, de-duplicated, order preserved.
    let mut seen = HashSet::new();
    dirs.into_iter()
        .filter(|d| d.is_dir() && seen.insert(d.clone()))
        .collect()
}

/// Locate an `.aff` + `.dic` pair for `locale` within `dirs`. Tries both the
/// wooorm layout (`<dir>/<name>/index.{aff,dic}`) and the standard Hunspell
/// layout (`<dir>/<name>.{aff,dic}`), then falls back to any `<base>*.dic` (e.g.
/// `en_US`) with a matching `.aff`. Returns `(aff_path, dic_path)`.
///
/// Earlier `dirs` win over later ones for the same name; the prefix fallback is
/// only reached when no exact-name candidate exists in any directory, and
/// within a directory it picks the alphabetically first matching `.dic`.
#[must_use]
pub fn find_dictionary(dirs: &[PathBuf], locale: &str) -> Option<(PathBuf, PathBuf)> {
    for name in dict_name_candidates(locale) {
        for dir in dirs {
            let aff = dir.join(&name).join("index.aff");
            let dic = dir.join(&name).join("index.dic");
            if aff.is_file() && dic.is_file() {
                return Some((aff, dic));
            }
            let aff = dir.join(format!("{name}.aff"));
            let dic = dir.join(format!("{name}.dic"));
            if aff.is_file() && dic.is_file() {
                return Some((aff, dic));
            }
        }
    }
    // Prefix fallback: e.g. locale "en" matches a file named "en_US.dic".
    // Sorting makes the pick deterministic (read_dir order is unspecified).
    let base = locale.split(['-', '_']).next().unwrap_or(locale);
    for dir in dirs {
        let Ok(read) = std::fs::read_dir(dir) else {
            continue;
        };
        let mut dic_files: Vec<PathBuf> = read
            .flatten()
            .map(|entry| entry.path())
            .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("dic"))
            .collect();
        dic_files.sort();
        for dic in dic_files {
            let stem = dic.file_stem().and_then(|s| s.to_str()).unwrap_or("");
            let matches = stem == base
                || stem.starts_with(&format!("{base}_"))
                || stem.starts_with(&format!("{base}-"));
            if matches {
                let aff = dic.with_extension("aff");
                if aff.is_file() {
                    return Some((aff, dic));
                }
            }
        }
    }
    None
}

/// Discover and load the dictionary for `locale`. Searches `dictionary_path`
/// (when non-empty) first, then `./dictionaries` (the repo's bundled set), then
/// the platform's [`system_dictionary_dirs`].
///
/// # Errors
/// Returns [`Error::NotFound`] when no dictionary matches, [`Error::Io`] on a
/// read failure, or [`Error::Parse`] when the dictionary cannot be parsed.
pub fn load_for(dictionary_path: &str, locale: &str) -> Result<SpellChecker, Error> {
    // Priority: the user's explicit setting, then the bundled repo set, then
    // whatever the OS provides.
    let mut dirs: Vec<PathBuf> = Vec::new();
    if !dictionary_path.is_empty() {
        dirs.push(PathBuf::from(dictionary_path));
    }
    dirs.push(PathBuf::from("./dictionaries"));
    dirs.extend(system_dictionary_dirs());

    let (aff, dic) =
        find_dictionary(&dirs, locale).ok_or_else(|| Error::NotFound(locale.to_string()))?;
    let aff_s = std::fs::read_to_string(&aff).map_err(Error::Io)?;
    let dic_s = std::fs::read_to_string(&dic).map_err(Error::Io)?;
    SpellChecker::from_strings(&aff_s, &dic_s)
}

#[cfg(test)]
mod tests {
    use super::*;

    const AFF: &str = "SET UTF-8\nTRY esianrtolcdugmphbyfvkwz\n";
    const DIC: &str = "5\nhello\nworld\ncode\nspell\ncheck\n";

    fn checker() -> SpellChecker {
        SpellChecker::from_strings(AFF, DIC).expect("tiny dict parses")
    }

    #[test]
    fn check_known_and_unknown_words() {
        let sc = checker();
        assert!(sc.check("hello"));
        assert!(sc.check("world"));
        assert!(!sc.check("helo"));
        // Sentence-initial capital is accepted via the lowercased fallback.
        assert!(sc.check("Hello"));
    }

    #[test]
    fn user_dictionary_and_ignore_make_words_pass() {
        let mut sc = checker();
        assert!(!sc.check("vix"));
        sc.add_word("vix");
        assert!(sc.check("vix"));
        assert!(!sc.check("foobarbaz"));
        sc.ignore_word("foobarbaz");
        assert!(sc.check("foobarbaz"));
    }

    #[test]
    fn misspellings_report_char_spans_with_base_offset() {
        let sc = checker();
        // "helo" (0..4) is wrong; "world" (5..10) is right.
        let spans = sc.misspellings_in("helo world", 0);
        assert_eq!(spans, vec![(0, 4)]);
        // With a base offset, spans shift accordingly.
        let spans = sc.misspellings_in("helo world", 100);
        assert_eq!(spans, vec![(100, 104)]);
    }

    #[test]
    fn code_like_tokens_are_skipped() {
        let sc = checker();
        // All-caps acronym, camelCase, PascalCase, and a 2-letter word: all skipped.
        let spans = sc.misspellings_in("HTTP fooBar BazQux ok", 0);
        assert!(spans.is_empty(), "got: {spans:?}");
    }

    #[test]
    fn apostrophes_stay_within_a_token() {
        let toks = tokenize("don't stop");
        assert_eq!(toks[0].2, "don't");
        assert_eq!(toks[0], (0, 5, "don't".to_string()));
    }

    #[test]
    fn locale_fallback_chain_dedupes_and_appends_en() {
        assert_eq!(locale_candidates("en-GB"), vec!["en-GB", "en"]);
        assert_eq!(locale_candidates("fr"), vec!["fr", "en"]);
        assert_eq!(locale_candidates("en"), vec!["en"]);
        assert_eq!(locale_candidates("pt-BR"), vec!["pt-BR", "pt", "en"]);
    }

    #[test]
    fn dict_name_candidates_covers_both_spellings() {
        assert_eq!(dict_name_candidates("en-GB"), vec!["en-GB", "en_GB", "en"]);
        assert_eq!(dict_name_candidates("de_DE"), vec!["de_DE", "de-DE", "de"]);
        assert_eq!(dict_name_candidates("fr"), vec!["fr"]);
    }

    fn temp_dir(tag: &str) -> PathBuf {
        // A unique-ish dir without needing the rand/tempfile crates.
        let base = std::env::temp_dir().join(format!("vix-spell-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(&base).unwrap();
        base
    }

    #[test]
    fn find_dictionary_standard_hunspell_layout() {
        let dir = temp_dir("std");
        std::fs::write(dir.join("en_US.aff"), "SET UTF-8\n").unwrap();
        std::fs::write(dir.join("en_US.dic"), "1\nhello\n").unwrap();
        // Locale "en" finds "en_US" via the prefix fallback.
        let found = find_dictionary(std::slice::from_ref(&dir), "en");
        assert_eq!(found, Some((dir.join("en_US.aff"), dir.join("en_US.dic"))));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn find_dictionary_wooorm_layout_and_exact_name() {
        let dir = temp_dir("woo");
        let sub = dir.join("fr");
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::write(sub.join("index.aff"), "SET UTF-8\n").unwrap();
        std::fs::write(sub.join("index.dic"), "1\nbonjour\n").unwrap();
        let found = find_dictionary(std::slice::from_ref(&dir), "fr");
        assert_eq!(found, Some((sub.join("index.aff"), sub.join("index.dic"))));
        // A missing locale yields None.
        assert_eq!(find_dictionary(std::slice::from_ref(&dir), "zz"), None);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn error_display_names_the_cause() {
        let io = Error::Io(std::io::Error::other("boom"));
        assert_eq!(io.to_string(), "dictionary I/O error: boom");
        assert_eq!(
            Error::Parse("bad".into()).to_string(),
            "dictionary parse error: bad"
        );
        assert_eq!(
            Error::NotFound("xx".into()).to_string(),
            "no dictionary found for locale 'xx'"
        );
    }

    #[test]
    fn from_strings_rejects_a_broken_dictionary() {
        // A non-numeric entry count is a parse failure, surfaced as Error::Parse.
        let err = SpellChecker::from_strings(AFF, "notanumber\nhello\n").err();
        assert!(matches!(err, Some(Error::Parse(_))), "got: {err:?}");
    }

    #[test]
    fn suggestions_are_capped_by_with_max_suggestions() {
        let aff = "SET UTF-8\nTRY esianrtolcdugmphbyfvkwz\n";
        let dic = "6\ncat\ncar\ncap\ncab\ncan\ncam\n";
        let sc = SpellChecker::from_strings(aff, dic).unwrap();
        let all = sc.suggest("cax");
        assert!(all.len() > 2, "need several suggestions, got {all:?}");
        let capped = SpellChecker::from_strings(aff, dic)
            .unwrap()
            .with_max_suggestions(2);
        assert_eq!(capped.suggest("cax"), all[..2].to_vec());
        let none = SpellChecker::from_strings(aff, dic)
            .unwrap()
            .with_max_suggestions(0);
        assert_eq!(none.suggest("cax").len(), 0);
    }

    #[test]
    fn load_reads_the_index_files_and_falls_back_to_the_base_language() {
        let dir = temp_dir("load");
        let sub = dir.join("en");
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::write(sub.join("index.aff"), AFF).unwrap();
        std::fs::write(sub.join("index.dic"), DIC).unwrap();
        // en-GB is absent, so the chain reaches `en`.
        let sc = SpellChecker::load(&dir, "en-GB").expect("falls back to en");
        assert!(sc.check("hello"));
        assert!(!sc.check("helo"));
        let err = SpellChecker::load(&dir.join("nowhere"), "en").err();
        assert!(matches!(err, Some(Error::NotFound(l)) if l == "en"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn load_reports_a_parse_failure_for_a_broken_dic() {
        let dir = temp_dir("loadbad");
        let sub = dir.join("en");
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::write(sub.join("index.aff"), AFF).unwrap();
        std::fs::write(sub.join("index.dic"), "notanumber\n").unwrap();
        let err = SpellChecker::load(&dir, "en").err();
        assert!(matches!(err, Some(Error::Parse(_))), "got: {err:?}");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn load_reports_io_error_for_a_non_utf8_dic() {
        let dir = temp_dir("loadio");
        let sub = dir.join("en");
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::write(sub.join("index.aff"), AFF).unwrap();
        std::fs::write(sub.join("index.dic"), [0xff, 0xfe, 0xfd]).unwrap();
        let err = SpellChecker::load(&dir, "en").err();
        assert!(matches!(err, Some(Error::Io(_))), "got: {err:?}");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn find_dictionary_prefers_earlier_dirs_and_skips_unreadable_ones() {
        let first = temp_dir("pref1");
        let second = temp_dir("pref2");
        for d in [&first, &second] {
            std::fs::write(d.join("de.aff"), "SET UTF-8\n").unwrap();
            std::fs::write(d.join("de.dic"), "1\nhallo\n").unwrap();
        }
        let missing = first.join("does-not-exist");
        let dirs = vec![missing, first.clone(), second.clone()];
        assert_eq!(
            find_dictionary(&dirs, "de"),
            Some((first.join("de.aff"), first.join("de.dic")))
        );
        std::fs::remove_dir_all(&first).ok();
        std::fs::remove_dir_all(&second).ok();
    }

    #[test]
    fn prefix_fallback_needs_a_matching_aff_and_picks_the_first_alphabetically() {
        let dir = temp_dir("prefix");
        // en_AU has no .aff so it is skipped; en_GB wins over en_US; "english"
        // shares the letters but not the `en_`/`en-` boundary; other
        // extensions are ignored.
        std::fs::write(dir.join("en_AU.dic"), "1\nx\n").unwrap();
        std::fs::write(dir.join("en_GB.dic"), "1\nx\n").unwrap();
        std::fs::write(dir.join("en_GB.aff"), "SET UTF-8\n").unwrap();
        std::fs::write(dir.join("en_US.dic"), "1\nx\n").unwrap();
        std::fs::write(dir.join("en_US.aff"), "SET UTF-8\n").unwrap();
        std::fs::write(dir.join("english.dic"), "1\nx\n").unwrap();
        std::fs::write(dir.join("english.aff"), "SET UTF-8\n").unwrap();
        std::fs::write(dir.join("notes.txt"), "x").unwrap();
        let found = find_dictionary(std::slice::from_ref(&dir), "en");
        assert_eq!(found, Some((dir.join("en_GB.aff"), dir.join("en_GB.dic"))));
        // A dash-separated stem also matches the base language.
        let dash = temp_dir("prefixdash");
        std::fs::write(dir.join("zz").with_extension("dic"), "1\nx\n").unwrap();
        std::fs::write(dash.join("pt-BR.dic"), "1\nx\n").unwrap();
        std::fs::write(dash.join("pt-BR.aff"), "SET UTF-8\n").unwrap();
        let found = find_dictionary(std::slice::from_ref(&dash), "pt");
        assert_eq!(
            found,
            Some((dash.join("pt-BR.aff"), dash.join("pt-BR.dic")))
        );
        std::fs::remove_dir_all(&dir).ok();
        std::fs::remove_dir_all(&dash).ok();
    }

    #[test]
    fn load_for_uses_the_explicit_dictionary_path_first() {
        let dir = temp_dir("loadfor");
        std::fs::write(dir.join("tlh.aff"), AFF).unwrap();
        std::fs::write(dir.join("tlh.dic"), DIC).unwrap();
        let sc = load_for(dir.to_str().unwrap(), "tlh").expect("found in the explicit dir");
        assert!(sc.check("spell"));
        let err = load_for("", "qqq-zzz").err();
        assert!(matches!(err, Some(Error::NotFound(l)) if l == "qqq-zzz"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn system_dictionary_dirs_only_lists_existing_unique_directories() {
        let dirs = system_dictionary_dirs();
        let mut seen = HashSet::new();
        for d in &dirs {
            assert!(d.is_dir(), "{d:?} must exist");
            assert!(seen.insert(d.clone()), "{d:?} listed twice");
        }
    }

    #[cfg(feature = "hunspell")]
    #[test]
    fn which_on_path_never_finds_a_missing_program() {
        assert_eq!(which_on_path("vix-no-such-program-0a1b2c"), None);
    }

    #[cfg(feature = "hunspell")]
    #[test]
    fn path_exts_which_and_hunspell_stderr_parser_cover_all_branches() {
        assert_eq!(path_exts_for(false, None), vec![""]);
        assert_eq!(path_exts_for(true, None), vec![".EXE"]);
        assert_eq!(path_exts_for(true, Some(".COM;.EXE")), vec![".COM", ".EXE"]);

        let dir = temp_dir("which");
        let bin = dir.join("fake-hunspell.EXE");
        std::fs::write(&bin, b"").unwrap();
        let path_var = std::env::join_paths([PathBuf::new(), dir.clone()]).unwrap();
        assert_eq!(
            which_on_path_in("fake-hunspell", &path_var, true, Some(".EXE")),
            Some(bin)
        );
        assert_eq!(which_on_path_in("missing", &path_var, false, None), None);
        std::fs::remove_dir_all(&dir).ok();

        assert_eq!(
            parse_hunspell_search_dirs("SEARCH PATH:\n/a::/b\nAVAILABLE:\n"),
            vec![PathBuf::from("/a"), PathBuf::from("/b")]
        );
        assert_eq!(
            parse_hunspell_search_dirs("nothing here\n"),
            [] as [std::path::PathBuf; 0]
        );
    }

    #[test]
    fn platform_dictionary_dirs_and_orphan_dic_prefix_fallback() {
        let mac_no_home = platform_dictionary_dirs(true, None, None);
        assert!(mac_no_home.contains(&PathBuf::from("/Library/Spelling")));
        let mac_full =
            platform_dictionary_dirs(true, Some(Path::new("/u")), Some(Path::new("/xdg")));
        assert!(mac_full.contains(&PathBuf::from("/u/Library/Spelling")));
        assert!(mac_full.contains(&PathBuf::from("/u/Library/Dictionaries")));
        assert!(mac_full.contains(&PathBuf::from("/xdg/hunspell")));

        let linux = platform_dictionary_dirs(false, None, None);
        assert_eq!(
            linux,
            vec![
                PathBuf::from("/usr/share/hunspell"),
                PathBuf::from("/usr/local/share/hunspell"),
            ]
        );

        // Prefix fallback skips a matching `.dic` whose `.aff` is absent.
        let dir = temp_dir("orphan");
        std::fs::write(dir.join("es_MX.dic"), "1\nhola\n").unwrap();
        assert_eq!(find_dictionary(std::slice::from_ref(&dir), "es"), None);
        std::fs::remove_dir_all(&dir).ok();

        // Locale without separator hits the `base == locale` branch.
        assert_eq!(dict_name_candidates("de"), vec!["de"]);
    }
}
