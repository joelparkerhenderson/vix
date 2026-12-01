//! CODEOWNERS (T800i): who owns a file.
//!
//! A pure parser and matcher for the `CODEOWNERS` files GitHub and GitLab
//! read, plus where to look for one. [`CodeOwners::parse`] reads the text
//! (it is repository content, so it is total: any input parses, and a line it
//! cannot use is skipped); [`CodeOwners::owners_of`] matches a
//! repository-root-relative path against the rules with gitignore-style
//! patterns, the **last** matching rule winning. GitLab's `[Section]` headers
//! group rules: each section picks its own last match, so a file can have
//! owners from several sections. Spec: `crates/vix-git/spec/index.md`,
//! "Code owners".

/// Where a repository's `CODEOWNERS` file may live, relative to its top
/// level, in the order they are tried: the first that exists is the one used
/// (GitHub's order, then GitLab's extra `.gitlab/` location).
pub const CODEOWNERS_LOCATIONS: &[&str] = &[
    ".github/CODEOWNERS",
    "CODEOWNERS",
    "docs/CODEOWNERS",
    ".gitlab/CODEOWNERS",
];

/// The largest `CODEOWNERS` file read, in bytes: GitHub ignores one over
/// 3 MiB, and Vix refuses to read one larger.
pub const MAX_CODEOWNERS_BYTES: u64 = 3 * 1024 * 1024;

/// The first of [`CODEOWNERS_LOCATIONS`] for which `exists` says yes, or
/// `None` when the repository has no `CODEOWNERS` file.
///
/// # Examples
/// ```
/// let found = vix_git::codeowners_location(|p| p == "docs/CODEOWNERS" || p == "CODEOWNERS");
/// assert_eq!(found, Some("CODEOWNERS"));
/// ```
#[must_use]
pub fn codeowners_location(mut exists: impl FnMut(&str) -> bool) -> Option<&'static str> {
    CODEOWNERS_LOCATIONS.iter().copied().find(|p| exists(p))
}

/// A GitLab `[Section]` header.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct OwnerSection {
    /// The section name as first written (sections whose names differ only
    /// in case are one section, as in GitLab).
    pub name: String,
    /// Whether the header was `^[Name]`: an optional section, whose
    /// approval GitLab does not require.
    pub optional: bool,
    /// The `[N]` approval count after the name, when given.
    pub approvals: Option<u32>,
    /// Owners written after the header, given to the section's rules that
    /// name no owners of their own.
    pub default_owners: Vec<String>,
    /// The 1-based line of the header.
    pub line: usize,
}

/// One `pattern owner…` line.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct OwnerRule {
    /// The pattern as written (escapes kept).
    pub pattern: String,
    /// The owners named on the line (`@user`, `@org/team`, an email
    /// address); empty means the files have no owner (GitHub) or the
    /// section's default owners (GitLab).
    pub owners: Vec<String>,
    /// The index into [`CodeOwners::sections`] of the section the rule is
    /// in, `None` before any section header.
    pub section: Option<usize>,
    /// The 1-based line of the rule.
    pub line: usize,
    matcher: Pattern,
}

impl OwnerRule {
    /// Whether this rule's pattern matches `path` (repository-root
    /// relative, `/`-separated).
    #[must_use]
    pub fn matches(&self, path: &str) -> bool {
        self.matcher.matches(path)
    }
}

/// The owners one section (or the unsectioned rules) gives a path.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct OwnerMatch {
    /// The section's name, `None` for the rules before any header.
    pub section: Option<String>,
    /// The winning rule's pattern.
    pub pattern: String,
    /// The owners: the rule's own, or its section's defaults when it names
    /// none. Empty means the path has no owner here.
    pub owners: Vec<String>,
    /// The 1-based line of the winning rule.
    pub line: usize,
}

/// A parsed `CODEOWNERS` file.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct CodeOwners {
    /// The rules, in file order.
    pub rules: Vec<OwnerRule>,
    /// The GitLab sections, in order of first appearance.
    pub sections: Vec<OwnerSection>,
}

impl CodeOwners {
    /// Parse `CODEOWNERS` text. Total: blank lines and `#` comments are
    /// skipped, as are lines this matcher cannot honor (a `!` negation,
    /// which neither GitHub nor GitLab supports, or a pattern with no path
    /// in it, such as `/`). Text after an unescaped ` #` is a comment;
    /// a backslash escapes a space or a hash in a pattern (`my\ file`).
    ///
    /// # Examples
    /// ```
    /// let owners = vix_git::CodeOwners::parse("*.rs @rust\n/docs/ @writers\n");
    /// let m = owners.owners_of("docs/a.rs");
    /// assert_eq!(m.len(), 1);
    /// assert_eq!(m[0].owners, ["@writers"]);
    /// ```
    #[must_use]
    pub fn parse(text: &str) -> Self {
        let mut out = CodeOwners::default();
        let mut current: Option<usize> = None;
        for (index, raw) in text.lines().enumerate() {
            let line = index.saturating_add(1);
            let trimmed = raw.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            if trimmed.starts_with('[') || trimmed.starts_with("^[") {
                if let Some(section) = parse_section(trimmed, line) {
                    current = Some(out.section_index(section));
                }
                continue;
            }
            let mut tokens = tokens(trimmed).into_iter();
            let Some(pattern) = tokens.next() else {
                continue;
            };
            if pattern.starts_with('!') {
                continue;
            }
            let Some(matcher) = Pattern::compile(&pattern) else {
                continue;
            };
            out.rules.push(OwnerRule {
                pattern,
                owners: tokens.collect(),
                section: current,
                line,
                matcher,
            });
        }
        out
    }

    /// Whether the file had no usable rule.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.rules.is_empty()
    }

    /// The owners of `path` (repository-root relative, `/`-separated): for
    /// the unsectioned rules and then for each section in order, the last
    /// rule that matches. A group with no matching rule is left out, so an
    /// empty answer means no rule names the path.
    #[must_use]
    pub fn owners_of(&self, path: &str) -> Vec<OwnerMatch> {
        let path = path.replace('\\', "/");
        let path = path.trim_start_matches("./").trim_start_matches('/');
        let groups = std::iter::once(None).chain((0..self.sections.len()).map(Some));
        groups
            .filter_map(|group| {
                let rule = self
                    .rules
                    .iter()
                    .rev()
                    .find(|r| r.section == group && r.matches(path))?;
                let section = group.and_then(|i| self.sections.get(i));
                let owners = match section {
                    Some(s) if rule.owners.is_empty() => s.default_owners.clone(),
                    _ => rule.owners.clone(),
                };
                Some(OwnerMatch {
                    section: section.map(|s| s.name.clone()),
                    pattern: rule.pattern.clone(),
                    owners,
                    line: rule.line,
                })
            })
            .collect()
    }

    /// The index of `section` in [`Self::sections`], adding it when no
    /// section of that name (ignoring case) exists yet. A repeated header
    /// keeps the first one's flags and adds no default owners.
    fn section_index(&mut self, section: OwnerSection) -> usize {
        if let Some(i) = self
            .sections
            .iter()
            .position(|s| s.name.to_lowercase() == section.name.to_lowercase())
        {
            return i;
        }
        self.sections.push(section);
        self.sections.len().saturating_sub(1)
    }
}

/// Parse a `[Name]`, `^[Name]`, `[Name][2]` header with optional default
/// owners after it; `None` when the brackets do not close or the name is
/// empty.
fn parse_section(line: &str, number: usize) -> Option<OwnerSection> {
    let (optional, rest) = match line.strip_prefix('^') {
        Some(rest) => (true, rest),
        None => (false, line),
    };
    let rest = rest.strip_prefix('[')?;
    let (name, mut rest) = rest.split_once(']')?;
    let name = name.trim();
    if name.is_empty() {
        return None;
    }
    let mut approvals = None;
    if let Some(after) = rest.strip_prefix('[')
        && let Some((count, tail)) = after.split_once(']')
    {
        approvals = count.trim().parse().ok();
        rest = tail;
    }
    Some(OwnerSection {
        name: name.to_string(),
        optional,
        approvals,
        default_owners: tokens(rest),
        line: number,
    })
}

/// Split a line into whitespace-separated tokens, a backslash keeping the
/// next character (a space or a `#`) in the token with its escape, and
/// stopping at a token that starts with an unescaped `#` (a comment).
fn tokens(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut token = String::new();
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => {
                token.push('\\');
                if let Some(next) = chars.next() {
                    token.push(next);
                }
            }
            '#' if token.is_empty() => break,
            c if c.is_whitespace() => {
                if !token.is_empty() {
                    out.push(std::mem::take(&mut token));
                }
            }
            c => token.push(c),
        }
    }
    if !token.is_empty() {
        out.push(token);
    }
    out
}

/// One element of a path-component pattern.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Tok {
    /// A literal character.
    Lit(char),
    /// `?`: any one character.
    Any,
    /// `*`: any run of characters inside one component.
    Star,
}

/// One path component of a pattern.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Seg {
    /// `**`: any number of whole components, none included.
    Globstar,
    /// A component matched by wildcards.
    Glob(Vec<Tok>),
}

/// A compiled gitignore-style pattern.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Pattern {
    segs: Vec<Seg>,
    /// The pattern ended in `/`: it names a directory, so only paths below
    /// a matching directory match.
    dir_only: bool,
    /// A directory the pattern matches owns everything below it. Not for a
    /// pattern whose last component is a bare `*` (`/docs/*` owns
    /// `docs/a.md` but not `docs/b/c.md`, as GitHub documents).
    owns_below: bool,
}

impl Pattern {
    /// Compile `raw`: a leading `/` or a `/` in the middle anchors it at
    /// the repository root, otherwise it matches at any depth; a trailing
    /// `/` makes it directory-only. `None` when no component is left.
    fn compile(raw: &str) -> Option<Self> {
        let dir_only = raw.ends_with('/');
        let body = raw.trim_end_matches('/');
        let anchored = body.starts_with('/') || body.trim_start_matches('/').contains('/');
        let body = body.trim_start_matches('/');
        let mut segs: Vec<Seg> = Vec::new();
        if !anchored {
            segs.push(Seg::Globstar);
        }
        for part in body.split('/').filter(|p| !p.is_empty()) {
            let seg = if part == "**" {
                Seg::Globstar
            } else {
                Seg::Glob(glob_tokens(part))
            };
            // Consecutive `**` mean the same as one.
            if !(seg == Seg::Globstar && segs.last() == Some(&Seg::Globstar)) {
                segs.push(seg);
            }
        }
        if !segs.iter().any(|s| matches!(s, Seg::Glob(_))) && !body.contains("**") {
            return None;
        }
        let owns_below = segs.last() != Some(&Seg::Glob(vec![Tok::Star]));
        Some(Pattern {
            segs,
            dir_only,
            owns_below,
        })
    }

    /// Whether `path` matches: the whole path, or (when the pattern may
    /// own what is below a directory) one of its leading directories.
    fn matches(&self, path: &str) -> bool {
        let comps: Vec<&str> = path.split('/').filter(|c| !c.is_empty()).collect();
        let Some((last_comp, init)) = comps.split_last() else {
            return false;
        };
        let accept = self.segs.len();
        let mut states = self.closure(vec![0]);
        for comp in init {
            states = self.step(&states, comp);
            if states.is_empty() {
                return false;
            }
            if states.contains(&accept) && self.owns_below {
                return true;
            }
        }
        states = self.step(&states, last_comp);
        states.contains(&accept) && !self.dir_only
    }

    /// Add to `states` every state reachable by skipping `**` segments.
    fn closure(&self, mut states: Vec<usize>) -> Vec<usize> {
        let mut i = 0;
        while let Some(&s) = states.get(i) {
            if matches!(self.segs.get(s), Some(Seg::Globstar)) {
                let next = s.saturating_add(1);
                if !states.contains(&next) {
                    states.push(next);
                }
            }
            i = i.saturating_add(1);
        }
        states
    }

    /// The states after consuming one path component.
    fn step(&self, states: &[usize], comp: &str) -> Vec<usize> {
        let mut next: Vec<usize> = Vec::new();
        let add = |s: usize, next: &mut Vec<usize>| {
            if !next.contains(&s) {
                next.push(s);
            }
        };
        for &s in states {
            match self.segs.get(s) {
                Some(Seg::Globstar) => add(s, &mut next),
                Some(Seg::Glob(toks)) if glob_match(toks, comp) => {
                    add(s.saturating_add(1), &mut next);
                }
                _ => {}
            }
        }
        self.closure(next)
    }
}

/// The wildcard tokens of one pattern component (a backslash makes the next
/// character literal).
fn glob_tokens(part: &str) -> Vec<Tok> {
    let mut out = Vec::new();
    let mut chars = part.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => out.push(Tok::Lit(chars.next().unwrap_or('\\'))),
            '?' => out.push(Tok::Any),
            // `**` inside a component is one `*`.
            '*' if out.last() == Some(&Tok::Star) => {}
            '*' => out.push(Tok::Star),
            c => out.push(Tok::Lit(c)),
        }
    }
    out
}

/// Whether one path component matches its wildcard tokens: linear
/// backtracking to the last `*`, so no input makes it exponential.
fn glob_match(toks: &[Tok], comp: &str) -> bool {
    let text: Vec<char> = comp.chars().collect();
    let (mut p, mut t) = (0usize, 0usize);
    let mut star: Option<(usize, usize)> = None;
    while let Some(&c) = text.get(t) {
        match toks.get(p) {
            Some(Tok::Star) => {
                star = Some((p, t));
                p = p.saturating_add(1);
                continue;
            }
            Some(Tok::Any) => {
                p = p.saturating_add(1);
                t = t.saturating_add(1);
                continue;
            }
            Some(Tok::Lit(l)) if *l == c => {
                p = p.saturating_add(1);
                t = t.saturating_add(1);
                continue;
            }
            _ => {}
        }
        let Some((sp, st)) = star else {
            return false;
        };
        let st = st.saturating_add(1);
        star = Some((sp, st));
        p = sp.saturating_add(1);
        t = st;
    }
    toks.iter().skip(p).all(|tok| *tok == Tok::Star)
}

#[cfg(feature = "process")]
/// The top level of the working tree `dir` is in, spelled as `dir` joined
/// with `--show-cdup` (an authority path, as the other runners use), or
/// `None` outside a working tree.
#[must_use]
pub fn repo_toplevel(dir: &std::path::Path) -> Option<std::path::PathBuf> {
    crate::locate(dir).map(|l| l.top)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn owners(text: &str, path: &str) -> Vec<String> {
        CodeOwners::parse(text)
            .owners_of(path)
            .into_iter()
            .flat_map(|m| m.owners)
            .collect()
    }

    fn unowned(text: &str, path: &str) -> bool {
        owners(text, path).is_empty()
    }

    #[test]
    fn location_order_is_github_then_root_then_docs() {
        assert_eq!(codeowners_location(|_| true), Some(".github/CODEOWNERS"));
        assert_eq!(
            codeowners_location(|p| p != ".github/CODEOWNERS"),
            Some("CODEOWNERS")
        );
        assert_eq!(
            codeowners_location(|p| p == "docs/CODEOWNERS" || p == ".gitlab/CODEOWNERS"),
            Some("docs/CODEOWNERS")
        );
        assert_eq!(codeowners_location(|_| false), None);
    }

    #[test]
    fn last_match_wins() {
        let text = "* @everyone\n*.js @js\n/build/ @builders\n";
        assert_eq!(owners(text, "README.md"), ["@everyone"]);
        assert_eq!(owners(text, "src/app.js"), ["@js"]);
        assert_eq!(owners(text, "build/app.js"), ["@builders"]);
    }

    #[test]
    fn an_unanchored_name_matches_at_any_depth() {
        let text = "apps/ @apps\nlogo.png @design\n";
        assert_eq!(owners(text, "apps/a.rs"), ["@apps"]);
        assert_eq!(owners(text, "web/apps/x/a.rs"), ["@apps"]);
        assert_eq!(owners(text, "img/logo.png"), ["@design"]);
        assert!(unowned(text, "apps"), "apps/ names a directory");
    }

    #[test]
    fn a_middle_slash_anchors_the_pattern() {
        let text = "docs/api @api\n";
        assert_eq!(owners(text, "docs/api/x.md"), ["@api"]);
        assert!(unowned(text, "web/docs/api/x.md"));
    }

    #[test]
    fn a_trailing_star_owns_only_the_files_directly_inside() {
        let text = "/docs/* @docs\n";
        assert_eq!(owners(text, "docs/a.md"), ["@docs"]);
        assert!(unowned(text, "docs/build/a.md"));
    }

    #[test]
    fn globstars_match_zero_or_more_directories() {
        let text = "/src/**/test/ @qa\n**/gen/*.rs @gen\n/lib/** @lib\n";
        assert_eq!(owners(text, "src/test/a.rs"), ["@qa"]);
        assert_eq!(owners(text, "src/a/b/test/c/d.rs"), ["@qa"]);
        assert_eq!(owners(text, "x/y/gen/z.rs"), ["@gen"]);
        assert_eq!(owners(text, "gen/z.rs"), ["@gen"]);
        assert_eq!(owners(text, "lib/a/b.c"), ["@lib"]);
        assert!(unowned(text, "liby/a"));
    }

    #[test]
    fn question_mark_and_escapes() {
        let text = "file?.txt @q\nmy\\ file.md @space\n\\#hash @hash\n";
        assert_eq!(owners(text, "file1.txt"), ["@q"]);
        assert!(unowned(text, "file12.txt"));
        assert_eq!(owners(text, "my file.md"), ["@space"]);
        assert_eq!(owners(text, "#hash"), ["@hash"]);
    }

    #[test]
    fn an_ownerless_rule_clears_the_owners() {
        let text = "* @all\n/vendor/\n";
        let m = CodeOwners::parse(text).owners_of("vendor/x.c");
        assert_eq!(m.len(), 1);
        assert_eq!(m[0].owners, Vec::<String>::new());
        assert_eq!(m[0].line, 2);
    }

    #[test]
    fn comments_negations_and_bare_slashes_are_skipped() {
        let c = CodeOwners::parse("# a comment\n\n!x @no\n/ @root\n*.md @md # trailing\n");
        assert_eq!(c.rules.len(), 1);
        assert_eq!(c.rules[0].owners, ["@md"]);
        assert_eq!(c.rules[0].line, 5);
    }

    #[test]
    fn gitlab_sections_each_give_their_last_match() {
        let text = "\
* @fallback
[Docs] @docs-team
*.md
/README.md @readme
^[Backend][2] @backend
/src/ @api
[docs]
/guide/ @guides
";
        let c = CodeOwners::parse(text);
        assert_eq!(c.sections.len(), 2, "[docs] is [Docs] again");
        assert!(c.sections[1].optional);
        assert_eq!(c.sections[1].approvals, Some(2));
        let m = c.owners_of("src/notes.md");
        let got: Vec<(Option<&str>, Vec<&str>)> = m
            .iter()
            .map(|m| {
                (
                    m.section.as_deref(),
                    m.owners.iter().map(String::as_str).collect(),
                )
            })
            .collect();
        assert_eq!(
            got,
            [
                (None, vec!["@fallback"]),
                (Some("Docs"), vec!["@docs-team"]),
                (Some("Backend"), vec!["@api"]),
            ]
        );
        assert_eq!(owners(text, "README.md"), ["@fallback", "@readme"]);
        assert_eq!(owners(text, "guide/a.txt"), ["@fallback", "@guides"]);
    }

    #[test]
    fn malformed_headers_are_skipped() {
        let c = CodeOwners::parse("[Unclosed @x\n[] @y\n* @z\n");
        assert_eq!(c.sections, []);
        assert_eq!(c.rules.len(), 1);
    }

    #[test]
    fn many_globstars_do_not_blow_up() {
        let pattern = "a/**/".repeat(40);
        let text = format!("{pattern}b @x\n");
        let path = "a/".repeat(200);
        assert!(unowned(&text, &path));
        assert!(glob_match(&glob_tokens(&"*a".repeat(50)), &"a".repeat(500)));
        assert!(!glob_match(
            &glob_tokens(&"*a".repeat(50)),
            &"b".repeat(500)
        ));
    }

    #[test]
    fn paths_are_normalized() {
        assert_eq!(owners("/src/ @s\n", "./src/a"), ["@s"]);
        assert_eq!(owners("/src/ @s\n", "src\\a"), ["@s"]);
        assert!(unowned("* @s\n", ""));
        // Trailing backslash at EOF, consecutive `**`, and overlapping globstars.
        assert_eq!(tokens("foo\\"), vec!["foo\\"]);
        assert_eq!(owners("a/**/**/b @g\n", "a/x/b"), ["@g"]);
        assert_eq!(owners("**/a/**/b @g\n", "a/a/b"), ["@g"]);
    }
}
