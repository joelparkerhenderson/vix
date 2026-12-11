//! Print every command available in the command palette's `>` mode: the i18n
//! label key (translated at runtime via `t!`) and the action id it dispatches
//! — the original, unchanged default behavior.
//!
//! `--write` instead (re)generates the three generated-reference pages T305
//! (`tasks.md`) calls for, straight from their real data sources so they can
//! never drift: `docs/reference/actions.md` (every action id
//! `App::run_action` can dispatch, with its resolved title and where that
//! title comes from), `docs/reference/settings.md` (every `Settings` field:
//! key, type, default, doc comment), and one
//! `docs/reference/keybindings-<keymap>.md` per keymap plus a
//! `keybindings-shared.md` for the bindings every keymap shares, and
//! `docs/reference/crate-layers.md` (T833: every workspace crate's layer,
//! direct workspace dependencies and dependent count, from `cargo metadata`),
//! one `docs/reference/cheat-sheet-<keymap>.md` per keymap (T828: the
//! commands each keymap gives a key, by menu, from
//! `tests/support/cheat_sheet.rs`), and `docs/reference/quality-metrics.md` (T833: lines, tests, property
//! tests, fuzz targets, ignored tests, translation completeness and allowlist
//! sizes, read from the source tree as text). It also rewrites the VS Code
//! migration ledger's summary in `docs/vix-for-visual-studio-code-users/`
//! (T890), between its marker comments, gives each `IntelliJ` keymap's
//! page its coverage figure from the upstream parity table (T926), writes
//! the IDE parity ledger's statuses into `docs/ide-parity/` (T905), and
//! regenerates the run status block of `tasks.md` (T888), between its markers.
//!
//! Run with: `cargo run --example list_commands`            (print, as before)
//!       or: `cargo run --example list_commands -- --write` (regenerate docs/reference/)
//!       or: `cargo run --example list_commands -- --smells [ROOT]` (T995: the
//!           code-smell table `scripts/smell-ratchet` compares)
//!
//! CI (T305): regenerate with `--write`, then `git diff --exit-code` — a
//! non-empty diff means a generated page drifted from its source.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "benches, examples and tests fail loudly on a broken fixture"
)]
#![warn(clippy::pedantic)]

#[macro_use]
extern crate vix_i18n;
vix_i18n::surface!();

#[path = "../tests/support/cheat_sheet.rs"]
mod cheat_sheet;
#[path = "../tests/support/crate_graph.rs"]
mod crate_graph;
#[path = "../tests/support/quality_metrics.rs"]
mod quality_metrics;
#[path = "../tests/support/task_status.rs"]
mod task_status;
#[path = "../tests/support/vscode_ledger.rs"]
mod vscode_ledger;

use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

use vix::action_catalog::{self, dispatch_scan};
use vix::keybindings;
use vix::keymap_model::KEYMAPS;
use vix::menu::{self, Item};
use vix::palette::COMMANDS;
use vix::settings::Settings;

fn main() {
    // Fixed locale so `--write`'s output is byte-identical run to run,
    // regardless of the environment's own locale settings — the CI check
    // (`git diff --exit-code` against a regenerated copy) depends on it.
    vix_i18n::set_locale("en");

    let args: Vec<String> = std::env::args().collect();
    if let Some(i) = args.iter().position(|a| a == "--smells") {
        // T995: the table scripts/smell-ratchet compares, for the tree at
        // the next argument (this checkout when there is none).
        let root = args
            .get(i.saturating_add(1))
            .map_or_else(workspace_root, PathBuf::from);
        print!("{}", quality_metrics::smells_tsv(&root));
    } else if args.iter().any(|a| a == "--write") {
        write_reference_docs(&workspace_root());
    } else {
        print_commands();
    }
}

/// The repository root (this example's package lives in `tui/`).
fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .to_path_buf()
}

fn print_commands() {
    let width = COMMANDS.iter().map(|(key, _)| key.len()).max().unwrap_or(0);
    println!("Vix command palette — `>` commands\n");
    println!("  {:<width$}  action id", "label key (i18n)");
    println!("  {:<width$}  ---------", "-".repeat(width.min(16)));
    for (label_key, action) in COMMANDS {
        println!("  {label_key:<width$}  {action}");
    }
    println!("\n{} commands", COMMANDS.len());
}

fn write_reference_docs(root: &Path) {
    let out_dir = root.join("docs/reference");
    fs::create_dir_all(&out_dir).unwrap_or_else(|e| panic!("creating {}: {e}", out_dir.display()));

    write(&out_dir.join("actions.md"), &render_actions(root));
    write(&out_dir.join("settings.md"), &render_settings(root));
    write(
        &out_dir.join("keybindings-shared.md"),
        &render_shared_keybindings(),
    );
    let graph = crate_graph::workspace().graph;
    write(
        &out_dir.join("crate-layers.md"),
        &crate_graph::render_layers_report(&graph),
    );
    write(
        &out_dir.join("quality-metrics.md"),
        &quality_metrics::render(root, &crate_graph::layers(&graph)),
    );
    for keymap in KEYMAPS {
        write(
            &out_dir.join(format!("keybindings-{}.md", keymap.id)),
            &render_keymap_keybindings(keymap),
        );
        write(
            &root.join(cheat_sheet::page_path(keymap.id)),
            &render_cheat_sheet(keymap),
        );
    }
    write_vscode_ledger_summary(root);
    write_ide_parity_summary(root);
    write_task_status(root);
    println!(
        "Wrote docs/reference/{{actions,settings,keybindings-shared,crate-layers,quality-metrics}}.md and {} keybindings-<keymap>.md and cheat-sheet-<keymap>.md files each",
        KEYMAPS.len()
    );
}

/// Rewrite the run status block of `tasks.md` (T888) between its markers.
fn write_task_status(root: &Path) {
    let path = root.join("tasks.md");
    let text = fs::read_to_string(&path).unwrap_or_else(|e| panic!("reading tasks.md: {e}"));
    let updated = task_status::with_status(&text).unwrap_or_else(|| {
        panic!(
            "tasks.md has no {} … {} block",
            task_status::START,
            task_status::END
        )
    });
    write(&path, &updated);
}

/// Rewrite the VS Code migration ledger's summary (T890) between its markers
/// in the VS Code guide.
fn write_vscode_ledger_summary(root: &Path) {
    let ledger = fs::read_to_string(root.join("spec/vscode-migration/index.md"))
        .unwrap_or_else(|e| panic!("reading spec/vscode-migration/index.md: {e}"));
    let guide_path = root.join("docs/vix-for-visual-studio-code-users/index.md");
    let guide = fs::read_to_string(&guide_path)
        .unwrap_or_else(|e| panic!("reading {}: {e}", guide_path.display()));
    let summary = vscode_ledger::summary(&vscode_ledger::ledger_rows(&ledger));
    let updated = vscode_ledger::with_summary(&guide, &summary).unwrap_or_else(|| {
        panic!(
            "{} has no {} … {} block",
            guide_path.display(),
            vscode_ledger::SUMMARY_START,
            vscode_ledger::SUMMARY_END
        )
    });
    write(&guide_path, &updated);
}

/// Rewrite the IDE parity ledger's statuses (T905) between their markers in
/// the IDE parity guide.
fn write_ide_parity_summary(root: &Path) {
    let ledger = fs::read_to_string(root.join(vscode_ledger::PARITY_LEDGER))
        .unwrap_or_else(|e| panic!("reading {}: {e}", vscode_ledger::PARITY_LEDGER));
    let guide_path = root.join(vscode_ledger::PARITY_GUIDE);
    let guide = fs::read_to_string(&guide_path)
        .unwrap_or_else(|e| panic!("reading {}: {e}", guide_path.display()));
    let summary = vscode_ledger::parity_summary(&vscode_ledger::parity_rows(&ledger));
    let updated = vscode_ledger::with_block(
        &guide,
        vscode_ledger::PARITY_START,
        vscode_ledger::PARITY_END,
        &summary,
    )
    .unwrap_or_else(|| {
        panic!(
            "{} has no {} … {} block",
            guide_path.display(),
            vscode_ledger::PARITY_START,
            vscode_ledger::PARITY_END
        )
    });
    write(&guide_path, &updated);
}

fn write(path: &Path, content: &str) {
    fs::write(path, content).unwrap_or_else(|e| panic!("writing {}: {e}", path.display()));
}

/// The title `App::action_title` (`src/app.rs`) would show for `id`, and
/// where it came from — the menu tree, this crate's catalog, or (for the
/// few ids the catalog explicitly doesn't duplicate) `palette::COMMANDS`.
/// Mirrors `App::action_title`'s own resolution order exactly, so the
/// generated reference always agrees with what F1 help/the keybinding
/// editor actually shows.
fn resolve_title(id: &str) -> (String, &'static str) {
    fn find(items: &[Item], action: &str) -> Option<String> {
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
    if let Some(label) = menu::menus().iter().find_map(|m| find(m.items, id)) {
        return (label, "Menu");
    }
    if let Some(key) = action_catalog::title_key(id) {
        return (t!(key).to_string(), "Catalog");
    }
    if let Some((key, mnemonic)) = action_catalog::dynamic_title_key(id) {
        return (t!(key, mnemonic = mnemonic).to_string(), "Catalog");
    }
    if let Some(&(label_key, _)) = COMMANDS.iter().find(|(_, action)| *action == id) {
        return (t!(label_key).to_string(), "Palette");
    }
    (id.to_string(), "Untitled")
}

fn render_actions(root: &Path) -> String {
    let dispatchable = dispatch_scan::every_dispatchable_action_id(root).unwrap_or_else(|e| {
        eprintln!("list_commands: {e}");
        std::process::exit(1);
    });
    let mut out = String::new();
    out.push_str("# Action Reference\n\n");
    out.push_str(
        "Generated by `cargo run --example list_commands -- --write` (T305, \
         `tasks.md`) — do not edit by hand. Every action id \
         [`App::run_action`](https://github.com/vixide/vix) can dispatch, with the \
         title it resolves to and where that title comes from: a **Menu** leaf, this \
         workspace's `vix-action-catalog` (**Catalog**, for ids with no menu leaf of \
         their own), or a `palette::COMMANDS` entry (**Palette**, the few ids titled \
         only there).\n\n",
    );
    let _ = writeln!(
        out,
        "A handful of ids are dynamically suffixed (`view.theme:Dark`, \
         `script:my_script`, …) rather than literal — their bare prefixes ({}) \
         are exempt from this list; see \
         `vix_action_catalog::dispatch_scan::DYNAMIC_PREFIXES`.\n",
        dispatch_scan::DYNAMIC_PREFIXES
            .iter()
            .map(|p| format!("`{p}`"))
            .collect::<Vec<_>>()
            .join(", ")
    );
    out.push_str("| Action ID | Title | Source |\n");
    out.push_str("| --- | --- | --- |\n");
    let mut rows = 0usize;
    for id in &dispatchable {
        if dispatch_scan::DYNAMIC_PREFIXES
            .iter()
            .any(|p| id.starts_with(p))
        {
            continue;
        }
        let (title, source) = resolve_title(id);
        let _ = writeln!(out, "| `{id}` | {} | {source} |", escape_cell(&title));
        rows += 1;
    }
    let _ = write!(out, "\n**{rows} actions.**\n");
    out
}

/// One `Settings` struct field: its name, its literal Rust type (as written
/// in `crates/vix-settings/src/lib.rs`), and its doc comment (joined into
/// one line).
#[derive(Clone)]
struct SettingsField {
    name: String,
    ty: String,
    doc: String,
    /// Marked `#[serde(flatten)]`: its own fields are top-level keys.
    flatten: bool,
}

/// Parse one `pub struct <Name> { .. }` body starting at `lines` (already
/// positioned just past the opening `{`, so `depth` starts at 1): each
/// field's doc comment (consecutive `///` lines immediately above it) and
/// its `name: Type` declaration, in source order. Stops (and leaves `lines`
/// positioned after the closing brace) once brace depth returns to 0.
fn parse_struct_body(lines: &mut std::iter::Peekable<std::str::Lines<'_>>) -> Vec<SettingsField> {
    let mut fields = Vec::new();
    let mut depth = 1i32;
    let mut doc_buf: Vec<String> = Vec::new();
    let mut flatten = false;
    for line in lines.by_ref() {
        let trimmed = line.trim();
        if trimmed == "#[serde(flatten)]" {
            flatten = true;
            continue;
        }
        if let Some(text) = trimmed.strip_prefix("///") {
            doc_buf.push(text.trim().to_string());
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("pub ")
            && let Some(colon) = rest.find(':')
        {
            let name = rest[..colon].trim().to_string();
            let ty = rest[colon + 1..]
                .trim()
                .trim_end_matches(',')
                .trim()
                .to_string();
            let doc = strip_intradoc_links(&doc_buf.join(" "));
            fields.push(SettingsField {
                name,
                ty,
                doc,
                flatten,
            });
            doc_buf.clear();
            flatten = false;
            continue;
        }
        // Any other line (an attribute like `#[serde(flatten)]`, a blank
        // line, a doc comment on the struct itself before its first field)
        // carries no field of its own — just keep tracking brace depth so
        // we know when this struct's body ends. Not clearing `doc_buf` here
        // is deliberate: an attribute line between a doc comment and its
        // `pub` field (e.g. `/// ...` then `#[serde(flatten)]` then
        // `pub gutter: GutterSettings,`) must not lose the doc.
        depth += i32::try_from(trimmed.matches('{').count()).unwrap_or(0);
        depth -= i32::try_from(trimmed.matches('}').count()).unwrap_or(0);
        if depth == 0 {
            break;
        }
    }
    fields
}

/// Parse every `pub struct <Name> { .. }` in `src` into its own field list,
/// keyed by struct name — including `Settings` itself and every small
/// `#[serde(flatten)]`-target sub-struct `Settings` groups its bools into
/// (T149; see `Settings`'s own doc comment in
/// `crates/vix-settings/src/lib.rs` for why they're split out at all).
fn parse_all_structs(src: &str) -> std::collections::HashMap<String, Vec<SettingsField>> {
    let mut structs = std::collections::HashMap::new();
    let mut lines = src.lines().peekable();
    while let Some(line) = lines.next() {
        let trimmed = line.trim();
        let Some(rest) = trimmed.strip_prefix("pub struct ") else {
            continue;
        };
        let Some(name_end) = rest.find([' ', '{']) else {
            continue;
        };
        let name = rest[..name_end].to_string();
        if !rest.trim_end().ends_with('{') {
            continue; // a tuple/unit struct, or the opening brace is on its own line — none of ours are
        }
        structs.insert(name, parse_struct_body(&mut lines));
    }
    structs
}

/// Parse `crates/vix-settings/src/lib.rs`'s own `pub struct Settings { .. }`
/// body: every field's doc comment and `name: Type` declaration, in source
/// order — with each `#[serde(flatten)]` sub-struct field (T149) expanded
/// in place into *its* fields, since those (not the wrapper field itself)
/// are the real flat TOML keys `config.toml` round-trips. A sub-struct that
/// is *not* flattened is its own TOML table (`[im]`, T752): its fields are
/// listed as dotted keys (`im.nick`).
///
/// # Panics
///
/// Panics if no fields are found — a signal this parser has drifted from a
/// real shape change in `Settings`, not a silently wrong scan.
fn parse_settings_fields(src: &str) -> Vec<SettingsField> {
    let structs = parse_all_structs(src);
    let settings_fields = structs
        .get("Settings")
        .expect("found no `pub struct Settings` at all — did it move or rename?");
    let mut fields = Vec::new();
    for f in settings_fields {
        match structs.get(f.ty.as_str()) {
            Some(inner) if f.flatten => fields.extend(inner.iter().cloned()),
            Some(inner) => fields.extend(inner.iter().map(|g| SettingsField {
                name: format!("{}.{}", f.name, g.name),
                ..g.clone()
            })),
            None => fields.push(f.clone()),
        }
    }
    assert!(
        !fields.is_empty(),
        "found no Settings fields — did the struct move or rename?"
    );
    fields
}

/// A JSON-serialized default value, formatted for a markdown table cell.
fn format_default(v: &serde_json::Value) -> String {
    match v {
        serde_json::Value::Null => "`null`".to_string(),
        serde_json::Value::String(s) if s.is_empty() => "`\"\"`".to_string(),
        serde_json::Value::String(s) => format!("`{s:?}`"),
        serde_json::Value::Array(a) if a.is_empty() => "`[]`".to_string(),
        serde_json::Value::Bool(_)
        | serde_json::Value::Number(_)
        | serde_json::Value::Array(_)
        | serde_json::Value::Object(_) => format!("`{v}`"),
    }
}

fn render_settings(root: &Path) -> String {
    let src_path = root.join("crates/vix-settings/src/lib.rs");
    let src = fs::read_to_string(&src_path)
        .unwrap_or_else(|e| panic!("reading {}: {e}", src_path.display()));
    let fields = parse_settings_fields(&src);

    let defaults =
        serde_json::to_value(Settings::default()).expect("Settings::default() always serializes");
    let defaults = defaults
        .as_object()
        .expect("Settings serializes to a JSON object");

    let mut out = String::new();
    out.push_str("# Settings Reference\n\n");
    out.push_str(
        "Generated by `cargo run --example list_commands -- --write` (T305, \
         `tasks.md`) — do not edit by hand. Every [`Settings`](../../crates/vix-settings/spec/index.md) \
         field: its persisted key (the flat TOML key in `config.toml`), its Rust type, \
         its default value, and its doc comment.\n\n",
    );
    out.push_str("| Key | Type | Default | Description |\n");
    out.push_str("| --- | --- | --- | --- |\n");
    for f in &fields {
        // A dotted key (`im.nick`) looks its default up inside its table.
        let mut path = f.name.split('.');
        let first = path.next().and_then(|k| defaults.get(k));
        let default = path
            .try_fold(first, |v, k| Some(v?.get(k)))
            .flatten()
            .map_or_else(|| "—".to_string(), format_default);
        let _ = writeln!(
            out,
            "| `{}` | `{}` | {default} | {} |",
            f.name,
            escape_cell(&f.ty),
            escape_cell(&f.doc)
        );
    }
    let _ = write!(out, "\n**{} settings.**\n", fields.len());
    out
}

/// One line for a single key binding: the key token, the action's resolved
/// title, and its id. The token is escaped too: a `|` ends a table cell even
/// inside a code span (Emacs `A-|`).
fn binding_row(token: &str, action_id: &str) -> String {
    let (title, _) = resolve_title(action_id);
    format!(
        "| `{}` | {} | `{action_id}` |\n",
        escape_cell(token),
        escape_cell(&title)
    )
}

fn render_shared_keybindings() -> String {
    let mut out = String::new();
    out.push_str("# Shared Keybindings\n\n");
    out.push_str(
        "Generated by `cargo run --example list_commands -- --write` (T305, \
         `tasks.md`) — do not edit by hand. Bindings every keymap shares \
         (`vix_keybindings::SHARED`), on top of whichever keymap-specific page \
         applies.\n\n",
    );
    out.push_str("| Key | Action | Action ID |\n");
    out.push_str("| --- | --- | --- |\n");
    for b in keybindings::SHARED {
        out.push_str(&binding_row(b.key_token, b.action_id));
    }
    let _ = write!(
        out,
        "\n**{} shared bindings.**\n",
        keybindings::SHARED.len()
    );
    out
}

/// The cheat sheet for `keymap` (T828), from its table, the shared
/// bindings and every menu.
fn render_cheat_sheet(keymap: &vix::keymap_model::Keymap) -> String {
    let table = keybindings::TABLES
        .iter()
        .find(|t| t.keymap_id == keymap.id)
        .unwrap_or_else(|| panic!("no vix_keybindings::TABLES entry for {}", keymap.id));
    cheat_sheet::render(
        keymap.id,
        keymap.name,
        table.contexts,
        keybindings::SHARED,
        menu::all_menus(),
    )
}

fn render_keymap_keybindings(keymap: &vix::keymap_model::Keymap) -> String {
    let table = keybindings::TABLES
        .iter()
        .find(|t| t.keymap_id == keymap.id)
        .unwrap_or_else(|| panic!("no vix_keybindings::TABLES entry for {}", keymap.id));

    let mut out = String::new();
    let _ = writeln!(out, "# {} Keybindings\n", keymap.name);
    let _ = writeln!(
        out,
        "Generated by `cargo run --example list_commands -- --write` (T305, \
         `tasks.md`) — do not edit by hand. {}. Every binding also gets the \
         [shared bindings](keybindings-shared.md) every keymap has.\n",
        keymap.tooltip
    );

    let mut total = 0usize;
    for ctx in table.contexts {
        let heading = if ctx.name.is_empty() {
            "Top level".to_string()
        } else {
            format!("After `{}`", ctx.name)
        };
        let _ = writeln!(out, "## {heading}\n");
        out.push_str("| Key | Action | Action ID |\n");
        out.push_str("| --- | --- | --- |\n");
        // Bindings carry no inherent order; sort by key token so the page is
        // stable and scannable rather than reflecting declaration order.
        let mut bindings: Vec<_> = ctx.bindings.iter().collect();
        bindings.sort_by_key(|b| b.key_token);
        for b in &bindings {
            out.push_str(&binding_row(b.key_token, b.action_id));
        }
        out.push('\n');
        total += ctx.bindings.len();
    }
    let _ = writeln!(
        out,
        "**{total} bindings** (plus the shared bindings above)."
    );
    if keymap.id.starts_with("intellij") {
        let path = workspace_root().join(vscode_ledger::INTELLIJ_TABLE);
        let table =
            fs::read_to_string(&path).unwrap_or_else(|e| panic!("reading {}: {e}", path.display()));
        let _ = writeln!(
            out,
            "\n{}",
            vscode_ledger::intellij_coverage(&table, keymap.id)
        );
    }
    out
}

/// Escape a value for a markdown table cell: `|` would otherwise end the
/// cell early, and a raw newline would break the row.
fn escape_cell(s: &str) -> String {
    s.replace('|', "\\|").replace('\n', " ")
}

/// Strip rustdoc intra-doc links (`` [`text`](Self::field) ``) out of field
/// doc text pulled verbatim from the source: they resolve inside rustdoc,
/// but `Self::field` means nothing as a markdown link target in a generated
/// reference page — `scripts/check-docs` (rightly) reports it as broken.
/// Keeps the link's own label text in place of the whole `[label](target)`.
fn strip_intradoc_links(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(link_start) = rest.find("](Self::") {
        let (Some(bracket_start), Some(paren_end_rel)) =
            (rest[..link_start].rfind('['), rest[link_start..].find(')'))
        else {
            break;
        };
        out.push_str(&rest[..bracket_start]);
        out.push_str(rest[bracket_start + 1..link_start].trim_matches('`'));
        rest = &rest[link_start + paren_end_rel + 1..];
    }
    out.push_str(rest);
    out
}
