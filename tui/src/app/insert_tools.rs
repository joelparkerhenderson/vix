//! Tools → Insert: Markdown/HTML/SQL/LaTeX/Org snippets, inline
//! markers/blocks, dynamic date/time/UUID/ZID insertion; and the small
//! calculator tools (color/unit converters, a calculator, a regex tester)
//! that share the same "open an input overlay, insert its result" shape.
//!
//! Moved out of `app.rs` verbatim (T141, slice 10 -- the first sub-slice
//! of "tools", another large scattered area like "org" was). Clean
//! contiguous block, minus two interlopers that stayed in `app.rs`:
//! `surround`/`toggle_wrap` are general editing operations, not
//! tools-menu snippets, despite sitting in the middle of this range.
//!
//! Also carries [`App::run_tools_action`] (T141, the epic's final piece:
//! the `run_action` match split): every `tools.*` action that is a plain
//! "open this overlay" call with no other logic, gathered into one
//! dispatcher regardless of which sub-slice (`insert_tools`,
//! `picker_panels`, `info_panels`) or `app.rs` itself now owns the method
//! it calls -- `pub(super)` visibility makes the cross-module calls free.
//! `tools.calendar`/`tools.clock` stayed inline in `run_action` (they toggle
//! more than one field, not a single call) and so did the prefix-matched
//! actions (`view.theme:`, `script:`, …).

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

use vix_input::{KeyCode, KeyEvent};

use super::{App, SQL_CREATE_EXTENSION, SQL_CREATE_TABLE};

impl App {
    /// Dispatch a plain "open this Tools overlay" action. Returns `true` if
    /// `action` was handled. Extracted from [`App::run_action`] to keep that
    /// function within the line limit -- the last piece of T141's `run_action`
    /// split, gathering the `tools.*` arms left un-delegated after every
    /// feature module already had its own dispatcher.
    pub(super) fn run_tools_action(&mut self, action: &str) -> bool {
        match action {
            "tools.nerd_palette" => self.open_nerd_palette(),
            "tools.ascii" => self.open_ascii_panel(),
            "tools.qrcode" => self.open_qrcode(),
            "tools.x11_colors" => self.open_x11_panel(),
            "tools.media_types" => self.open_media_type_panel(),
            "tools.html_chars" => self.open_html_panel(),
            "tools.system_info" => self.open_system_info(),
            "tools.file_info" => self.open_file_info(),
            "git.code_owners" => self.show_code_owners(),
            "tools.text_info" => self.open_text_info(),
            "tools.markdown_preview" => self.open_markdown_preview(),
            "tools.snippets" => self.open_snippets(),
            "tools.snippet_new_from_selection" => self.new_snippet_from_selection(),
            "tools.load_coverage_file" => self.open_load_coverage_prompt(),
            "tools.toggle_coverage_gutter" => self.toggle_coverage_gutter(),
            "tools.contacts" => self.open_contacts(),
            "tools.dashboard" => self.open_dashboard(),
            "tools.color_converter" => self.open_color_converter(),
            "tools.calculator" => self.open_calculator(),
            "tools.regex_tester" => self.open_regex_tester(),
            "tools.pomodoro" => self.open_pomodoro(),
            _ => return false,
        }
        true
    }

    /// Insert generator output (a UUID, ZID, …) at the cursor in the active
    /// editor, reporting it in the status line. No-op when no buffer is editable.
    pub(super) fn insert_content(&mut self, text: &str) {
        let area = self.layout.editor;
        if self.editor.insert_str(text, area) {
            self.status = t!("status.generated", text = text).to_string();
        }
    }

    /// Insert a Markdown snippet for a `tools.insert.markdown.*` action at the
    /// cursor. Returns `true` if `action` was a known Markdown snippet.
    pub(super) fn insert_markdown(&mut self, action: &str) -> bool {
        let snippet = match action {
            "tools.insert.markdown.headline1" => "# Headline 1\n\n",
            "tools.insert.markdown.headline2" => "## Headline 2\n\n",
            "tools.insert.markdown.headline3" => "### Headline 3\n\n",
            "tools.insert.markdown.link" => "[Example](https://www.example.com)",
            "tools.insert.markdown.list" => "- Item\n- Item\n- Item\n\n",
            "tools.insert.markdown.table" => {
                "| x | x | x |\n|---|---|---|\n| x | x | x |\n| x | x | x |\n\n"
            }
            "tools.insert.markdown.todos" => "- [ ] Todo\n- [ ] Todo\n- [ ] Todo\n\n",
            _ => return false,
        };
        self.insert_content(snippet);
        true
    }

    /// Insert an HTML snippet for a `tools.insert.html.*` action at the cursor.
    /// Returns `true` if `action` was a known HTML snippet.
    pub(super) fn insert_html(&mut self, action: &str) -> bool {
        let snippet = match action {
            "tools.insert.html.headline1" => "<h1>Headline</h1>\n\n",
            "tools.insert.html.headline2" => "<h2>Headline</h2>\n\n",
            "tools.insert.html.headline3" => "<h3>Headline</h3>\n\n",
            "tools.insert.html.link" => "<a href=\"https://www.example.com\">Example</a>",
            "tools.insert.html.list" => {
                "<ul>\n  <li>Item</li>\n  <li>Item</li>\n  <li>Item</li>\n</ul>\n\n"
            }
            "tools.insert.html.table" => concat!(
                "<table>\n",
                "  <thead>\n",
                "    <tr><th>x</th><th>x</th><th>x</th></tr>\n",
                "  </thead>\n",
                "  <tbody>\n",
                "    <tr><td>x</td><td>x</td><td>x</td></tr>\n",
                "    <tr><td>x</td><td>x</td><td>x</td></tr>\n",
                "  </tbody>\n",
                "  <tfoot>\n",
                "    <tr><th>x</th><th>x</th><th>x</th></tr>\n",
                "  </tfoot>\n",
                "</table>\n\n",
            ),
            _ => return false,
        };
        self.insert_content(snippet);
        true
    }

    /// Insert a SQL (`PostgreSQL`) snippet for a `tools.insert.sql.*` action at the
    /// cursor. Returns `true` if `action` was a known SQL snippet.
    pub(super) fn insert_sql(&mut self, action: &str) -> bool {
        let snippet = match action {
            "tools.insert.sql.alter_role" => {
                "-- Enable a user to create a database.\nALTER ROLE alice WITH CREATEDB;\n"
            }
            "tools.insert.sql.create_extension" => SQL_CREATE_EXTENSION,
            "tools.insert.sql.create_function" => concat!(
                "CREATE FUNCTION updated_at()\n",
                "RETURNS TRIGGER AS $$\n",
                "BEGIN\n",
                "    NEW.updated_at = NOW();\n",
                "    RETURN NEW;\n",
                "END;\n",
                "$$ LANGUAGE plpgsql;\n",
            ),
            "tools.insert.sql.create_user" => {
                "CREATE USER alice\nWITH LOGIN\nENCRYPTED PASSWORD 'secret';\n"
            }
            "tools.insert.sql.grant_create" => concat!(
                "-- Enable a user to create new tables, views, etc. inside the public schema.\n",
                "GRANT CREATE ON SCHEMA public TO alice;\n",
            ),
            "tools.insert.sql.grant_usage" => concat!(
                "-- Enable a user to see and use objects in the public schema.\n",
                "GRANT USAGE ON SCHEMA public TO alice;\n",
            ),
            "tools.insert.sql.create_table" => SQL_CREATE_TABLE,
            _ => return false,
        };
        self.insert_content(snippet);
        true
    }

    /// Insert an Org/LaTeX markup snippet for a `tools.insert.latex.*` action at
    /// the cursor. Returns `true` if `action` was a known snippet.
    pub(super) fn insert_latex(&mut self, action: &str) -> bool {
        let snippet = match action {
            "tools.insert.latex.headline" => "* Headline\n",
            "tools.insert.latex.subheadline" => "** Subheadline\n",
            "tools.insert.latex.link" => "[[https://org.mode][Org]]",
            "tools.insert.latex.bold" => "*hello*",
            "tools.insert.latex.italic" => "/hello/",
            "tools.insert.latex.underline" => "_hello_",
            "tools.insert.latex.table" => {
                "| x | x | x |\n|---|---|---|\n| x | x | x |\n| x | x | x |\n"
            }
            "tools.insert.latex.deadline" => "DEADLINE: <YYYY-MM-DD Day>\n",
            "tools.insert.latex.scheduled" => "SCHEDULED: <YYYY-MM-DD Day>\n",
            "tools.insert.latex.time_range" => {
                "<2004-08-23 Mon 10:00-11:00>--<2004-08-26 Thu 10:00-11:00>"
            }
            "tools.insert.latex.timestamp" => "<2006-11-02 Thu 10:00-12:00>",
            "tools.insert.latex.timestamp_repeater" => "<2006-11-02 Thu 10:00-12:00 +1w>",
            "tools.insert.latex.quote" => concat!(
                "#+BEGIN_QUOTE\n",
                "Everything should be made\n",
                "as simple as possible,\n",
                "but not any simpler.\n",
                "---Albert Einstein\n",
                "#+END_QUOTE\n",
            ),
            "tools.insert.latex.verse" => concat!(
                "#+BEGIN_VERSE\n",
                "I write, erase, rewrite\n",
                "Erase again, and then\n",
                "A poppy blooms.\n",
                "---Katsushika Hokusai\n",
                "#+END_VERSE\n",
            ),
            "tools.insert.latex.center" => concat!(
                "#+BEGIN_CENTER\n",
                "Nature is an infinite sphere\n",
                "of which the center is everywhere\n",
                "and the circumference nowhere.\n",
                "--- Blaise Pascal\n",
                "#+END_CENTER\n",
            ),
            "tools.insert.latex.drawer" => {
                concat!(":DRAWERNAME:\n", "This is inside the drawer.\n", ":END:\n",)
            }
            _ => return false,
        };
        self.insert_content(snippet);
        true
    }

    /// Insert a ditaa ASCII-art shape for a `tools.draw.*` action at the cursor.
    /// Returns `true` if `action` was a known shape. See <https://ditaa.sourceforge.net/>.
    #[allow(
        clippy::too_many_lines,
        reason = "one match arm per insert tool, so length tracks the tool count"
    )]
    pub(super) fn draw_insert(&mut self, action: &str) -> bool {
        let art = match action {
            "tools.draw.rectangle" => "+-------+\n|       |\n+-------+\n",
            "tools.draw.rounded" => "/-------\\\n|       |\n\\-------/\n",
            "tools.draw.document" => "+-------+\n|{d}    |\n+-------+\n",
            "tools.draw.storage" => "+-------+\n|{s}    |\n+-------+\n",
            "tools.draw.line_h" => "--------",
            "tools.draw.line_v" => "|\n|\n|\n",
            "tools.draw.dashed_h" => "========",
            "tools.draw.dashed_v" => ":\n:\n:\n",
            "tools.draw.arrow_right" => "------->",
            "tools.draw.arrow_left" => "<-------",
            "tools.draw.arrow_up" => "^\n|\n|\n",
            "tools.draw.arrow_down" => "|\n|\nv\n",
            "tools.draw.point" => "*",
            "tools.draw.flow" => concat!(
                "+--------+      +--------+\n",
                "| Box A  +----->| Box B  |\n",
                "+--------+      +--------+\n",
            ),
            "tools.draw.color_box" => concat!(
                "/--------\\\n",
                "|cBLU    |\n",
                "| Box    |\n",
                "\\--------/\n",
            ),
            _ => return false,
        };
        self.insert_content(art);
        true
    }

    /// Insert an Org-mode snippet for a `tools.insert.org.*` action at the cursor.
    /// Returns `true` if `action` was a known Org snippet.
    pub(super) fn insert_org(&mut self, action: &str) -> bool {
        let snippet = match action {
            "tools.insert.org.title" => "#+title: Hello World\n",
            "tools.insert.org.author" => "#+author: Alice Adams\n",
            "tools.insert.org.headline" => "* Headline\n",
            "tools.insert.org.subheadline" => "** Subheadline\n",
            "tools.insert.org.link" => "[[https://org.mode][Org]]",
            "tools.insert.org.image" => "[[https://example.com]]",
            "tools.insert.org.list" => "- Alfa\n- Bravo\n- Charlie\n",
            "tools.insert.org.ordered_list" => "1. Alfa\n2. Bravo\n3. Charlie\n",
            "tools.insert.org.check_list" => concat!(
                "- [ ] Alfa work ready to do\n",
                "- [-] Bravo work in progress\n",
                "- [x] Charlie work complete\n",
            ),
            "tools.insert.org.table" => {
                "| x | x | x |\n|---|---|---|\n| x | x | x |\n| x | x | x |\n"
            }
            "tools.insert.org.todo" => "**** TODO A todo item.\n",
            "tools.insert.org.done" => "**** DONE A todo item that has been done.\n",
            "tools.insert.org.deadline" => "DEADLINE: <YYYY-MM-DD Day>\n",
            "tools.insert.org.scheduled" => "SCHEDULED: <YYYY-MM-DD Day>\n",
            "tools.insert.org.time_range" => {
                "<2004-08-23 Mon 10:00-11:00>--<2004-08-26 Thu 10:00-11:00>"
            }
            "tools.insert.org.timestamp" => "<2006-11-02 Thu 10:00-12:00>",
            "tools.insert.org.timestamp_repeater" => "<2006-11-02 Thu 10:00-12:00 +1w>",
            "tools.insert.org.drawer" => ":DRAWERNAME:\nThis is inside the drawer.\n:END:\n",
            "tools.insert.org.properties" => concat!(
                ":PROPERTIES:\n",
                ":Title:     Goldberg Variations\n",
                ":Composer:  J.S. Bach\n",
                ":Publisher: Deutsche Grammophon\n",
                ":NDisks:    1\n",
                ":END:\n",
            ),
            _ => return false,
        };
        self.insert_content(snippet);
        true
    }

    /// Toggle an Org inline emphasis marker for a `tools.insert.marker.*` action.
    /// Returns `true` if `action` was a known marker.
    pub(super) fn insert_marker(&mut self, action: &str) -> bool {
        let ch = match action {
            "tools.insert.marker.tag" => ":",
            "tools.insert.marker.bold" => "*",
            "tools.insert.marker.italic" => "/",
            "tools.insert.marker.underline" => "_",
            "tools.insert.marker.strikethrough" => "+",
            "tools.insert.marker.code" => "~",
            "tools.insert.marker.verbatim" => "=",
            _ => return false,
        };
        self.toggle_wrap(ch, ch);
        true
    }

    /// Toggle an Org `#+BEGIN_…`/`#+END_…` block for a `tools.insert.block.*`
    /// action. Returns `true` if `action` was a known block.
    pub(super) fn insert_block(&mut self, action: &str) -> bool {
        let name = match action {
            "tools.insert.block.comment" => "COMMENT",
            "tools.insert.block.center" => "CENTER",
            "tools.insert.block.quote" => "QUOTE",
            "tools.insert.block.verse" => "VERSE",
            _ => return false,
        };
        self.toggle_wrap(&format!("#+BEGIN_{name}\n"), &format!("\n#+END_{name}"));
        true
    }

    /// Insert dynamically-generated content (Lorem ipsum, date/time presets) for
    /// a `tools.insert.*` action. Returns `true` if `action` was handled.
    pub(super) fn insert_dynamic(&mut self, action: &str) -> bool {
        let text = match action {
            "tools.insert.lorem.words" => crate::lorem::words(8),
            "tools.insert.lorem.sentence" => crate::lorem::sentence(),
            "tools.insert.lorem.paragraph" => format!("{}\n\n", crate::lorem::paragraph()),
            "tools.insert.datetime.iso8601" => crate::clock::iso8601(&crate::clock::now_local()),
            "tools.insert.datetime.rfc3339" => crate::clock::rfc3339(&crate::clock::now_local()),
            "tools.insert.datetime.epoch" => {
                crate::clock::epoch_seconds(&crate::clock::now_local())
            }
            _ => return false,
        };
        self.insert_content(&text);
        true
    }

    /// Open the Color Converter dialog, seeding it from the selection when that
    /// text parses as a HEX/RGB/HSL color.
    pub(super) fn open_color_converter(&mut self) {
        let mut conv = crate::color_converter_tool::Converter::new();
        if let Some(sel) = self
            .editor
            .active_tab_mut()
            .and_then(|t| t.editor.get_selection_text())
        {
            let s = sel.trim();
            let color = crate::color_converter_tool::Color::from_hex(s)
                .or_else(|| crate::color_converter_tool::Color::from_rgb(s))
                .or_else(|| crate::color_converter_tool::Color::from_hsl(s));
            if let Some(c) = color {
                conv.set_color(c);
            }
        }
        self.color_converter = Some(conv);
    }

    /// Handle a key for the Color Converter dialog: type into the focused field
    /// (live-updating the others), Tab/arrows to switch fields, Enter to insert
    /// the focused value into the editor, Esc to close.
    pub(super) fn color_converter_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Esc => self.color_converter = None,
            KeyCode::Tab | KeyCode::Down => {
                if let Some(c) = self.color_converter.as_mut() {
                    c.focus_next();
                }
            }
            KeyCode::BackTab | KeyCode::Up => {
                if let Some(c) = self.color_converter.as_mut() {
                    c.focus_prev();
                }
            }
            KeyCode::Backspace => {
                if let Some(c) = self.color_converter.as_mut() {
                    c.backspace();
                }
            }
            KeyCode::Enter => self.insert_color_value(),
            KeyCode::Char(ch) if !Self::ctrl(&key) && !Self::alt(&key) => {
                if let Some(c) = self.color_converter.as_mut() {
                    c.push(ch);
                }
            }
            _ => {}
        }
    }

    /// Insert the focused field's value into the editor and close the dialog.
    fn insert_color_value(&mut self) {
        let Some(value) = self
            .color_converter
            .as_ref()
            .map(|c| c.current().to_string())
        else {
            return;
        };
        if value.is_empty() {
            self.color_converter = None;
            return;
        }
        let area = self.layout.editor;
        self.editor.insert_str(&value, area);
        self.status = t!("status.generated", text = value).to_string();
        self.color_converter = None;
    }

    /// Open the Unit Converter dialog (seeded with `1 m → km`).
    pub(super) fn open_unit_converter(&mut self) {
        self.unit_converter = Some(crate::unit_converter_tool::Converter::new());
    }

    /// Handle a key for the Unit Converter dialog: type a number into the value
    /// field, Tab/Up/Down to switch field, Left/Right to cycle the focused unit
    /// selector, Enter to insert the result, Esc to close.
    pub(super) fn unit_converter_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Esc => self.unit_converter = None,
            KeyCode::Tab | KeyCode::Down => {
                if let Some(c) = self.unit_converter.as_mut() {
                    c.focus_next();
                }
            }
            KeyCode::BackTab | KeyCode::Up => {
                if let Some(c) = self.unit_converter.as_mut() {
                    c.focus_prev();
                }
            }
            KeyCode::Left | KeyCode::Right => {
                let step = if key.code == KeyCode::Left { -1 } else { 1 };
                let refused = self
                    .unit_converter
                    .as_mut()
                    .and_then(|c| c.cycle(step).err());
                if let Some(e) = refused {
                    self.messages
                        .error(t!("msg.command_failed", error = e.to_string()).to_string());
                }
            }
            KeyCode::Backspace => {
                if let Some(c) = self.unit_converter.as_mut() {
                    c.backspace();
                }
            }
            KeyCode::Enter => self.insert_unit_value(),
            KeyCode::Char(ch) if !Self::ctrl(&key) && !Self::alt(&key) => {
                if let Some(c) = self.unit_converter.as_mut() {
                    c.push(ch);
                }
            }
            _ => {}
        }
    }

    /// Insert the converted `<value> <unit>` into the editor and close the dialog.
    fn insert_unit_value(&mut self) {
        let Some(text) = self
            .unit_converter
            .as_ref()
            .map(crate::unit_converter_tool::Converter::insert_text)
        else {
            return;
        };
        if !text.is_empty() {
            let area = self.layout.editor;
            self.editor.insert_str(&text, area);
            self.status = t!("status.generated", text = text).to_string();
        }
        self.unit_converter = None;
    }

    /// Open the Calculator dialog, seeding the formula from the selection.
    pub(super) fn open_calculator(&mut self) {
        let mut calc = crate::calculator_tool::Calculator::new();
        if let Some(sel) = self
            .editor
            .active_tab_mut()
            .and_then(|t| t.editor.get_selection_text())
        {
            calc.input = sel.trim().to_string();
        }
        self.calculator = Some(calc);
    }

    /// Handle a key for the Calculator dialog: type the formula, Enter runs it
    /// (or, with the Insert button focused, inserts the result), Tab cycles the
    /// Input/Run/Insert controls, Esc closes.
    pub(super) fn calculator_key(&mut self, key: KeyEvent) {
        use crate::calculator_tool::Focus;
        match key.code {
            KeyCode::Esc => self.calculator = None,
            KeyCode::Tab => {
                if let Some(c) = self.calculator.as_mut() {
                    c.focus_next();
                }
            }
            KeyCode::BackTab => {
                if let Some(c) = self.calculator.as_mut() {
                    c.focus_prev();
                }
            }
            KeyCode::Enter => {
                let focus = self.calculator.as_ref().map(|c| c.focus);
                match focus {
                    Some(Focus::Insert) => self.insert_calculator_result(),
                    Some(_) => {
                        if let Some(c) = self.calculator.as_mut() {
                            c.run();
                        }
                    }
                    None => {}
                }
            }
            KeyCode::Backspace => {
                if let Some(c) = self.calculator.as_mut() {
                    c.backspace();
                }
            }
            KeyCode::Char(ch) if !Self::ctrl(&key) && !Self::alt(&key) => {
                if let Some(c) = self.calculator.as_mut()
                    && c.focus == Focus::Input
                {
                    c.push(ch);
                }
            }
            _ => {}
        }
    }

    /// Insert the Calculator's current result into the editor and close it.
    pub(super) fn insert_calculator_result(&mut self) {
        let result = self
            .calculator
            .as_ref()
            .and_then(|c| c.result().map(str::to_string));
        if let Some(value) = result {
            let area = self.layout.editor;
            self.editor.insert_str(&value, area);
            self.status = t!("status.generated", text = value).to_string();
            self.calculator = None;
        }
    }

    /// Open the regex tester, seeding the subject from the selection.
    pub(super) fn open_regex_tester(&mut self) {
        let subject = self
            .editor
            .active_tab_mut()
            .and_then(|t| t.editor.get_selection_text())
            .unwrap_or_default();
        self.regex_tester = Some(crate::regex_tool::Tester::new(subject));
    }

    /// Handle a key for the regex tester: type into the focused field, Tab
    /// switches pattern/subject, Esc closes.
    pub(super) fn regex_tester_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Esc => self.regex_tester = None,
            KeyCode::Tab => {
                if let Some(t) = self.regex_tester.as_mut() {
                    t.toggle_field();
                }
            }
            KeyCode::Backspace => {
                if let Some(t) = self.regex_tester.as_mut() {
                    t.backspace();
                }
            }
            KeyCode::Char(c) if !Self::ctrl(&key) && !Self::alt(&key) => {
                if let Some(t) = self.regex_tester.as_mut() {
                    t.push(c);
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::cov4::*;

    /// An app on a scratch buffer holding `text` with its cursor at the end.
    fn app_with_text(tag: &str, text: &str) -> App {
        let mut app = app_at(&temp(tag));
        buffer_with(&mut app, text, text.chars().count());
        app
    }

    fn select(app: &mut App, from: usize, to: usize) {
        app.editor
            .active_tab_mut()
            .unwrap()
            .editor
            .set_selection_range(from, to);
    }

    fn type_into(app: &mut App, f: fn(&mut App, KeyEvent), text: &str) {
        for c in text.chars() {
            f(app, key(c));
        }
    }

    #[test]
    fn plain_tool_actions_are_dispatched_and_unknown_ones_are_not() {
        let mut app = app_at(&temp("tools-dispatch"));
        assert!(!app.run_tools_action("tools.no_such_thing"));
        assert!(app.run_tools_action("tools.calculator"));
        assert!(app.calculator.is_some());
        assert!(app.run_tools_action("tools.regex_tester"));
        assert!(app.regex_tester.is_some());
        assert!(app.run_tools_action("tools.color_converter"));
        assert!(app.color_converter.is_some());
    }

    #[test]
    fn markdown_and_html_snippets_land_at_the_cursor_and_unknown_ids_do_not() {
        let mut app = app_with_text("snippets", "");
        assert!(app.insert_markdown("tools.insert.markdown.headline2"));
        assert_eq!(content(&mut app), "## Headline 2\n\n");
        assert_eq!(
            app.status,
            t!("status.generated", text = "## Headline 2\n\n").to_string()
        );
        assert!(app.insert_markdown("tools.insert.markdown.todos"));
        assert!(content(&mut app).ends_with("- [ ] Todo\n- [ ] Todo\n- [ ] Todo\n\n"));
        assert!(!app.insert_markdown("tools.insert.markdown.nope"));
        let before = content(&mut app);
        assert!(app.insert_html("tools.insert.html.link"));
        assert_eq!(
            content(&mut app),
            format!("{before}<a href=\"https://www.example.com\">Example</a>")
        );
        assert!(!app.insert_html("tools.insert.html.nope"));
    }

    #[test]
    fn dynamic_inserts_produce_text_and_unknown_ids_are_refused() {
        let mut app = app_with_text("dynamic", "");
        assert!(app.insert_dynamic("tools.insert.lorem.words"));
        assert_eq!(content(&mut app).split_whitespace().count(), 8);
        assert!(app.insert_dynamic("tools.insert.datetime.epoch"));
        assert!(
            content(&mut app).chars().any(|c| c.is_ascii_digit()),
            "the epoch seconds were inserted"
        );
        assert!(app.insert_dynamic("tools.insert.datetime.iso8601"));
        assert!(app.insert_dynamic("tools.insert.datetime.rfc3339"));
        assert!(app.insert_dynamic("tools.insert.lorem.sentence"));
        assert!(app.insert_dynamic("tools.insert.lorem.paragraph"));
        assert!(!app.insert_dynamic("tools.insert.lorem.nope"));
    }

    #[test]
    fn markers_and_blocks_wrap_the_selection_and_unknown_ids_are_refused() {
        let mut app = app_with_text("wrap", "word");
        select(&mut app, 0, 4);
        assert!(app.insert_marker("tools.insert.marker.bold"));
        assert_eq!(content(&mut app), "*word*");
        assert!(!app.insert_marker("tools.insert.marker.nope"));
        let mut app = app_with_text("block", "body");
        select(&mut app, 0, 4);
        assert!(app.insert_block("tools.insert.block.quote"));
        assert_eq!(content(&mut app), "#+BEGIN_QUOTE\nbody\n#+END_QUOTE");
        assert!(!app.insert_block("tools.insert.block.nope"));
    }

    #[test]
    fn the_color_converter_seeds_from_a_selected_color_and_inserts_the_focused_field() {
        let mut app = app_with_text("color", "#ff8000");
        select(&mut app, 0, 7);
        app.open_color_converter();
        let conv = app.color_converter.as_ref().unwrap();
        let color = conv.color().expect("the selection parsed");
        assert_eq!((color.r, color.g, color.b), (0xff, 0x80, 0x00));
        // Tab moves focus; typing edits the focused field and live-updates the rest.
        app.color_converter_key(code(KeyCode::Tab));
        let rgb_focus = app.color_converter.as_ref().unwrap().focus;
        assert_ne!(rgb_focus, crate::color_converter_tool::Field::Hex);
        app.color_converter_key(code(KeyCode::BackTab));
        app.color_converter_key(code(KeyCode::Down));
        app.color_converter_key(code(KeyCode::Up));
        assert_eq!(
            app.color_converter.as_ref().unwrap().focus,
            crate::color_converter_tool::Field::Hex
        );
        // Ctrl/Alt characters and unrelated keys are not typed.
        app.color_converter_key(ctrl('z'));
        app.color_converter_key(alt('z'));
        app.color_converter_key(code(KeyCode::F(5)));
        assert_eq!(app.color_converter.as_ref().unwrap().current(), "#ff8000");
        app.color_converter_key(code(KeyCode::Backspace));
        app.color_converter_key(key('f'));
        let expected = app.color_converter.as_ref().unwrap().current().to_string();
        app.color_converter_key(code(KeyCode::Enter));
        assert!(app.color_converter.is_none(), "Enter closes the dialog");
        assert!(content(&mut app).contains(&expected));
        assert_eq!(
            app.status,
            t!("status.generated", text = expected).to_string()
        );
    }

    #[test]
    fn an_empty_color_field_closes_without_inserting_and_escape_closes() {
        let mut app = app_with_text("color-empty", "x");
        app.open_color_converter();
        // Empty the focused field.
        for _ in 0..20 {
            app.color_converter_key(code(KeyCode::Backspace));
        }
        app.color_converter_key(code(KeyCode::Enter));
        assert!(app.color_converter.is_none());
        assert_eq!(content(&mut app), "x", "nothing was inserted");
        app.open_color_converter();
        app.color_converter_key(code(KeyCode::Esc));
        assert!(app.color_converter.is_none());
        // Keys with no dialog open are harmless.
        app.color_converter_key(code(KeyCode::Enter));
    }

    #[test]
    fn the_unit_converter_cycles_units_and_inserts_the_result() {
        let mut app = app_with_text("unit", "");
        app.open_unit_converter();
        let start = app.unit_converter.as_ref().unwrap().clone();
        type_into(&mut app, App::unit_converter_key, "5");
        // Tab to the From selector, then Right/Left cycle it.
        app.unit_converter_key(code(KeyCode::Tab));
        let from0 = app.unit_converter.as_ref().unwrap().from;
        app.unit_converter_key(code(KeyCode::Right));
        let from1 = app.unit_converter.as_ref().unwrap().from;
        assert_ne!(from0, from1);
        app.unit_converter_key(code(KeyCode::Left));
        assert_eq!(app.unit_converter.as_ref().unwrap().from, from0);
        app.unit_converter_key(code(KeyCode::BackTab));
        app.unit_converter_key(code(KeyCode::Down));
        app.unit_converter_key(code(KeyCode::Up));
        app.unit_converter_key(ctrl('q'));
        app.unit_converter_key(code(KeyCode::F(1)));
        app.unit_converter_key(code(KeyCode::Backspace));
        app.unit_converter_key(key('7'));
        let text = app.unit_converter.as_ref().unwrap().insert_text();
        assert_ne!(text, "");
        assert_ne!(start.value, app.unit_converter.as_ref().unwrap().value);
        app.unit_converter_key(code(KeyCode::Enter));
        assert!(app.unit_converter.is_none());
        assert_eq!(content(&mut app), text);
        assert_eq!(app.status, t!("status.generated", text = text).to_string());
    }

    #[test]
    fn a_unit_converter_with_nothing_to_convert_just_closes() {
        let mut app = app_with_text("unit-empty", "");
        app.open_unit_converter();
        for _ in 0..8 {
            app.unit_converter_key(code(KeyCode::Backspace));
        }
        app.unit_converter_key(code(KeyCode::Enter));
        assert!(app.unit_converter.is_none());
        assert_eq!(content(&mut app), "");
        app.unit_converter_key(code(KeyCode::Right)); // no dialog: nothing
        app.unit_converter_key(code(KeyCode::Esc));
        app.open_unit_converter();
        app.unit_converter_key(code(KeyCode::Esc));
        assert!(app.unit_converter.is_none());
    }

    #[test]
    fn a_unit_converter_selector_past_the_table_reports_the_error() {
        let mut app = app_with_text("unit-bad", "");
        app.open_unit_converter();
        app.unit_converter_key(code(KeyCode::Tab));
        app.unit_converter.as_mut().unwrap().from = usize::MAX;
        app.unit_converter_key(code(KeyCode::Right));
        let shown = last_message(&app).expect("the refusal is shown");
        let expected = crate::unit_converter_tool::ConverterError::OutOfRange {
            figure: "unit",
            len: crate::unit_converter_tool::UNITS.len(),
        };
        assert_eq!(
            shown,
            t!("msg.command_failed", error = expected.to_string()).to_string()
        );
    }

    #[test]
    fn the_calculator_seeds_from_the_selection_runs_and_inserts_the_result() {
        let mut app = app_with_text("calc", "2+3*4");
        select(&mut app, 0, 5);
        app.open_calculator();
        assert_eq!(app.calculator.as_ref().unwrap().input, "2+3*4");
        // Enter on the input focus runs the formula.
        app.calculator_key(code(KeyCode::Enter));
        assert_eq!(app.calculator.as_ref().unwrap().result(), Some("14"));
        // Editing discards the stale result; typing is only for the input control.
        app.calculator_key(key('1'));
        assert_eq!(app.calculator.as_ref().unwrap().result(), None);
        app.calculator_key(code(KeyCode::Backspace));
        app.calculator_key(code(KeyCode::Enter));
        // Tab to Run, then to Insert: typing there is ignored.
        app.calculator_key(code(KeyCode::Tab));
        app.calculator_key(key('9'));
        assert_eq!(app.calculator.as_ref().unwrap().input, "2+3*4");
        app.calculator_key(code(KeyCode::Tab));
        app.calculator_key(code(KeyCode::BackTab));
        app.calculator_key(code(KeyCode::Tab));
        assert_eq!(
            app.calculator.as_ref().unwrap().focus,
            crate::calculator_tool::Focus::Insert
        );
        app.calculator_key(ctrl('x'));
        app.calculator_key(alt('x'));
        app.calculator_key(code(KeyCode::F(3)));
        app.calculator_key(code(KeyCode::Enter));
        assert!(app.calculator.is_none(), "inserting closes the dialog");
        assert!(content(&mut app).ends_with("14"));
        assert_eq!(app.status, t!("status.generated", text = "14").to_string());
    }

    #[test]
    fn the_calculator_keeps_open_without_a_result_and_escape_closes() {
        let mut app = app_with_text("calc-none", "");
        app.open_calculator();
        type_into(&mut app, App::calculator_key, "1+");
        app.calculator_key(code(KeyCode::Enter));
        assert!(
            matches!(
                app.calculator.as_ref().unwrap().outcome,
                Some(crate::calculator_tool::Outcome::Err(_))
            ),
            "a bad formula reports its error"
        );
        app.insert_calculator_result();
        assert!(app.calculator.is_some(), "no result: nothing inserted");
        assert_eq!(content(&mut app), "");
        app.calculator_key(code(KeyCode::Esc));
        assert!(app.calculator.is_none());
        app.calculator_key(code(KeyCode::Enter)); // no dialog: nothing
        app.insert_calculator_result();
    }

    #[test]
    fn the_regex_tester_edits_pattern_and_subject() {
        let mut app = app_with_text("regex", "abc123");
        select(&mut app, 0, 6);
        app.open_regex_tester();
        assert_eq!(app.regex_tester.as_ref().unwrap().subject, "abc123");
        type_into(&mut app, App::regex_tester_key, "[0-9]+");
        assert_eq!(app.regex_tester.as_ref().unwrap().pattern, "[0-9]+");
        assert_eq!(
            app.regex_tester.as_ref().unwrap().result(),
            crate::regex_tool::Outcome::Matches(vec!["123".to_string()])
        );
        app.regex_tester_key(code(KeyCode::Tab));
        app.regex_tester_key(code(KeyCode::Backspace));
        assert_eq!(app.regex_tester.as_ref().unwrap().subject, "abc12");
        app.regex_tester_key(ctrl('z'));
        app.regex_tester_key(alt('z'));
        app.regex_tester_key(code(KeyCode::Enter));
        assert_eq!(app.regex_tester.as_ref().unwrap().subject, "abc12");
        app.regex_tester_key(code(KeyCode::Esc));
        assert!(app.regex_tester.is_none());
        app.regex_tester_key(key('x')); // no dialog: nothing
        // Without a selection the subject starts empty.
        let mut app = app_with_text("regex-empty", "zzz");
        app.open_regex_tester();
        assert_eq!(app.regex_tester.as_ref().unwrap().subject, "");
    }
}
