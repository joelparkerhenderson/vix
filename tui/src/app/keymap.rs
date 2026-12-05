//! Keyboard dispatch: the modal-overlay routing chain (`on_key`,
//! `route_overlay_key` over the one table in `overlays.rs`), the ten
//! keymap-specific dispatchers (Apple/VSCode/Emacs/Vi/Spacemacs/IntelliJ/
//! Eclipse/Sublime/Zed and their `*_token` helpers; Helix's own lives in
//! `helix.rs`), and the small pieces that
//! read the active keymap for display (`mode_indicator`, `which_key`).
//!
//! Moved out of `app.rs` verbatim (T141, first slice); every other feature's
//! own `_key` handler (`git_panel_key`, `db_key`, ...) still lives in
//! `app.rs` today and is called from here exactly as before -- an inherent
//! `impl App` block can live in any module of the crate, so splitting where
//! a method is *defined* never has to happen in lockstep with everything it
//! calls.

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

use crate::geo::Geo;
use vix_input::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

use super::{App, AppFlags, Focus, Keymap, display_key, menu_index_for_alt};
use crate::editor_core::actions::Copy as CopyAction;

impl App {
    // ----- top-level event entry -----------------------------------------

    /// A key while the help panel is open: type to filter, arrows and paging
    /// scroll, `Esc`/`F1` closes. It takes every key.
    pub(super) fn help_key(&mut self, key: KeyEvent) {
        let page = (usize::from(self.layout.help_body.height)).max(1);
        match key.code {
            KeyCode::Esc | KeyCode::F(1) => self.help = None,
            KeyCode::Backspace => {
                if let Some(h) = self.help.as_mut() {
                    h.backspace();
                }
            }
            KeyCode::Up => {
                if let Some(h) = self.help.as_mut() {
                    h.scroll_up(1);
                }
            }
            KeyCode::Down => {
                if let Some(h) = self.help.as_mut() {
                    h.scroll_down(1);
                }
            }
            KeyCode::PageUp => {
                if let Some(h) = self.help.as_mut() {
                    h.scroll_up(page);
                }
            }
            KeyCode::PageDown => {
                if let Some(h) = self.help.as_mut() {
                    h.scroll_down(page);
                }
            }
            KeyCode::Char(c) if !Self::ctrl(&key) && !Self::alt(&key) => {
                if let Some(h) = self.help.as_mut() {
                    h.push(c);
                }
            }
            _ => {}
        }
    }

    /// A key while the info dialog is open. A plain dialog (About) closes on
    /// Enter/Esc/Space/O. A text-field dialog (Website/Email) closes on Esc;
    /// Ctrl+C copies the selection, and other keys drive selection/navigation
    /// in the field. It takes every key.
    pub(super) fn dialog_key(&mut self, key: KeyEvent) {
        let has_field = self.dialog.as_ref().is_some_and(|d| d.editor.is_some());
        if !has_field {
            if matches!(
                key.code,
                KeyCode::Enter | KeyCode::Esc | KeyCode::Char(' ' | 'o' | 'O')
            ) {
                self.dialog = None;
            }
            return;
        }
        if key.code == KeyCode::Esc {
            self.dialog = None;
            return;
        }
        let area = self.dialog_field_area();
        if let Some(ed) = self.dialog.as_mut().and_then(|d| d.editor.as_mut()) {
            if Self::ctrl(&key) && matches!(key.code, KeyCode::Char('c')) {
                ed.apply(CopyAction {});
            } else {
                let _ = ed.input(key, &area);
            }
        }
    }

    /// A key while the clock box is open: up/down pick a time row, Enter
    /// inserts it, `Esc`/`q` closes.
    pub(super) fn clock_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Up => self.clock.up(),
            KeyCode::Down => self.clock.down(),
            KeyCode::Enter => {
                let now = crate::clock::now_local();
                match self.clock.selected_value(&now) {
                    Some(Ok(text)) => {
                        let area = self.editor_view();
                        self.editor.insert_str(&text, area);
                    }
                    Some(Err(e)) => self
                        .messages
                        .error(t!("msg.command_failed", error = e.to_string()).to_string()),
                    None => {}
                }
                self.visible.set(crate::app::Visible::CLOCK, false);
            }
            KeyCode::Esc | KeyCode::Char('q') => {
                self.visible.set(crate::app::Visible::CLOCK, false);
            }
            _ => {}
        }
    }

    /// A key while the dashboard is open: `Esc`/`Enter` close it; it takes
    /// every key.
    pub(super) fn dashboard_key(&mut self, key: KeyEvent) {
        if matches!(key.code, KeyCode::Esc | KeyCode::Enter) {
            self.close_dashboard();
        }
    }

    /// A key while the QR-code box is open: `Esc`/`Enter`/`q` close it; it
    /// takes every key.
    pub(super) fn qrcode_key(&mut self, key: KeyEvent) {
        if matches!(key.code, KeyCode::Esc | KeyCode::Enter | KeyCode::Char('q')) {
            self.qrcode = None;
        }
    }

    /// Handle a key while the calendar overlay is open: arrows page the day/
    /// month/year (with Ctrl / Ctrl+Shift), Enter accepts, Esc/`q` closes. Split
    /// out of [`App::route_overlay_key`] to keep it within the line limit.
    pub(super) fn calendar_key(&mut self, key: KeyEvent) {
        let ctrl = Self::ctrl(&key);
        let shift = Self::shift(&key);
        match key.code {
            KeyCode::Left | KeyCode::Right | KeyCode::Up | KeyCode::Down => {
                let sign: i64 = if matches!(key.code, KeyCode::Right | KeyCode::Down) {
                    1
                } else {
                    -1
                };
                let moved = if ctrl && shift {
                    self.calendar.move_years(sign) // Ctrl+Shift+arrows: year
                } else if ctrl {
                    self.calendar.move_months(sign) // Ctrl+arrows: month
                } else {
                    // Plain arrows move the selected day: Left/Right by a day,
                    // Up/Down by a week.
                    let step = if matches!(key.code, KeyCode::Up | KeyCode::Down) {
                        7
                    } else {
                        1
                    };
                    self.calendar.move_days(sign.times(step))
                };
                if let Err(e) = moved {
                    self.messages
                        .error(t!("msg.command_failed", error = e.to_string()).to_string());
                }
            }
            KeyCode::Enter => self.calendar_accept(),
            KeyCode::Esc | KeyCode::Char('q') => {
                self.visible.set(crate::app::Visible::CALENDAR, false);
                self.flags.remove(AppFlags::CALENDAR_DAILIES);
            }
            _ => {}
        }
    }

    /// Fold macOS's `Command` modifier into `Control`, so `Cmd+C` drives the
    /// same binding as `Ctrl+C` and every other keymap chord works from the key
    /// Mac users reach for. Other modifiers on the chord (`Shift`, `Alt`) are
    /// kept, so `Cmd+Shift+Z` becomes `Ctrl+Shift+Z`.
    ///
    /// Off macOS the key is returned untouched: `Super` there is the window
    /// manager's key, not an editor modifier.
    ///
    /// A terminal only reports `Command` at all when the kitty keyboard
    /// protocol is on (see `src/main.rs`, which asks for it) *and* the terminal
    /// does not keep that particular `Cmd` shortcut for its own menus — which
    /// most do, `Cmd+C` and `Cmd+V` included. Whatever does arrive is folded
    /// here.
    #[must_use]
    pub(super) fn command_as_control(mut key: KeyEvent) -> KeyEvent {
        if cfg!(target_os = "macos") && key.modifiers.contains(KeyModifiers::SUPER) {
            key.modifiers.remove(KeyModifiers::SUPER);
            key.modifiers.insert(KeyModifiers::CONTROL);
        }
        key
    }

    /// Handle a key event, routing it to the active modal layer or focused pane.
    pub fn on_key(&mut self, key: KeyEvent) {
        // Any local key ends Cowork follow mode (T693).
        if key.kind != KeyEventKind::Release {
            self.cowork_local_input();
        }
        // A Vi Insert-mode session being recorded for `.` (T837) notices an
        // edit that bypassed Insert-mode typing.
        let watched = self.modal_insert_watch();
        self.dispatch_key(key);
        self.modal_insert_unwatch(watched);
        // Keeps the tutorial's status-bar progress indicator live as the
        // learner types (`crates/vix-tutor/spec/index.md`, § Progress
        // checks) -- a cheap no-op whenever no tutorial tab is active, so
        // this costs nothing for every other keystroke in the app.
        self.update_tutor_status();
    }

    /// The real key dispatch chain, wrapped by [`Self::on_key`] above.
    fn dispatch_key(&mut self, key: KeyEvent) {
        // A replace still being planned takes every key (T972).
        if key.kind == KeyEventKind::Release || self.replace_plan_key(key) {
            return;
        }
        // macOS: `Command` stands in for `Control` throughout.
        let key = Self::command_as_control(key);
        // Jump-to-line mode captures all keys until a label matches or Esc.
        if self.jump.is_some() && self.jump_key(key) {
            return;
        }
        // LSP completion popup captures navigation/accept/cancel keys; any other
        // key dismisses it and falls through to normal handling.
        if self.completion.is_some() && self.completion_key(key) {
            return;
        }
        // Inline ghost text (T618): Tab / Ctrl+Right accept, Esc dismisses.
        if self.ghost_key(key) {
            return;
        }
        // A hover tooltip is dismissed by the next keypress (Esc just dismisses).
        if self.hover.is_some() {
            self.hover = None;
            if key.code == KeyCode::Esc {
                return;
            }
        }
        // Modal layers, in priority order; then Enter / Esc in the diff tab
        // of a previewed multi-file edit (T819).
        // A PDF tab's page view then takes its plain keys (T803) before any
        // keymap.
        if self.route_overlay_key(key) || self.pending_preview_key(key) || self.pdf_key(key) {
            return;
        }
        // The IM panel takes plain keys while it has focus; chords fall
        // through to the keymap so menus and shortcuts still work (T752).
        if self.focus == Focus::Im && self.im_key(key) {
            return;
        }
        // The Debug panel likewise (T617).
        if self.focus == Focus::Debug && self.debug_panel_key(key) {
            return;
        }
        // Org table context-sensitive keys (Tab/S-Tab/RET field & row nav,
        // Meta-/Shift-arrow structural edits) take priority over every
        // keymap's own bindings for the same keys — including `Alt`+arrow and
        // `Ctrl+Shift`+arrow, which `global_shared_key` below would otherwise
        // claim first — but only while the cursor is actually inside a pipe
        // table; see `org_table_key`.
        if self.org_table_key(key) {
            return;
        }
        // Persisted key binding overrides (T104i) take priority over every
        // keymap's own dispatch below — that's what "override" means. See
        // `override_key`.
        if self.override_key(key) {
            return;
        }
        // Keymap-specific dispatch. Each keymap first gets a chance to consume the
        // key; `Emacs`/`Vim` then fall back to the shared keys (menu mnemonics and
        // function keys) before the focused pane handles it.
        match self.active_keymap() {
            Keymap::Apple => {
                if self.global_key(key) {
                    return;
                }
            }
            Keymap::Vscode => {
                if self.vscode_key(key) {
                    return;
                }
            }
            Keymap::Emacs => {
                if self.emacs_key(key) || self.function_or_shared_key(key) {
                    return;
                }
            }
            Keymap::Vi => {
                if self.vim_key(key) || self.function_or_shared_key(key) {
                    return;
                }
            }
            Keymap::Spacemacs => {
                if self.spacemacs_key(key) || self.function_or_shared_key(key) {
                    return;
                }
            }
            Keymap::IntelliJMacOS => {
                if self.intellij_key(key, false) || self.function_or_shared_key(key) {
                    return;
                }
            }
            Keymap::IntelliJWindows => {
                if self.intellij_key(key, true) || self.function_or_shared_key(key) {
                    return;
                }
            }
            Keymap::Eclipse => {
                if self.eclipse_key(key) || self.function_or_shared_key(key) {
                    return;
                }
            }
            table @ (Keymap::Sublime | Keymap::Zed | Keymap::Fresh | Keymap::Ttt) => {
                if self.table_ctrl_key(table.id(), key) || self.function_or_shared_key(key) {
                    return;
                }
            }
            Keymap::Helix => {
                if self.helix_key(key) || self.function_or_shared_key(key) {
                    return;
                }
            }
        }
        match self.focus {
            Focus::Editor => {
                self.editor_key(key);
                // Auto-complete Org-roam/Node `[[` wiki-links with node titles.
                if matches!(key.code, KeyCode::Char('[')) {
                    self.maybe_complete_wiki_link();
                }
            }
            Focus::Explorer => self.explorer_key(key),
            Focus::Messages => self.messages_key(key),
            Focus::BottomDock => self.bottomdock_key(key),
            // Chords the keymap did not take; the panel ignores them.
            Focus::Im | Focus::Debug => {}
        }
    }

    /// Handle a bracketed paste: text the terminal hands over in one piece
    /// (`Event::Paste`) rather than as individual key events.
    ///
    /// With the editor focused the whole chunk is inserted as **one** edit, so
    /// undo removes the paste in a single step, and verbatim, so auto-indent and
    /// auto-pairing cannot mangle it on the way in. That is the point of asking
    /// the terminal to bracket pastes: delivered as keystrokes, a paste left one
    /// undo entry per character, and every pasted newline re-indented the line
    /// after it.
    ///
    /// Anything layered over the editor — a prompt, the palette, the search bar,
    /// a panel — still receives the paste as keystrokes, which is what those
    /// inputs expect; the same goes for the explorer and the docks.
    pub fn on_paste(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        if self.focus == Focus::Editor && !self.overlay_capturing_keys() {
            if self.active_read_only() {
                self.status = t!("status.read_only_blocked").to_string();
                return;
            }
            let area = self.editor_view();
            self.editor.paste_str(text, area);
            return;
        }
        #[cfg(feature = "ai-agents")]
        if matches!(
            self.choice_list.as_ref().map(|c| &c.purpose),
            Some(super::ide_parity::ChoicePurpose::AgentHandoff { .. })
        ) {
            // Newlines in a paste must not select a source and confirm sending.
            return;
        }
        #[cfg(feature = "ai-agents")]
        if self.open_overlays().next_back().map(|o| o.id)
            == Some(super::overlays::OverlayId::AgentConversation)
        {
            if let Some(native) = &mut self.native_panel
                && !native.awaiting_approval()
                && native.handoff.is_none()
                && native.queue_list.is_none()
            {
                native.panel.input.push_str(&text.replace("\r\n", "\n"));
            }
            return;
        }
        // The DB connection form takes a pasted connection string whole
        // (T781): it fills the form, and its password never reaches a field.
        if self.open_overlays().next_back().map(|o| o.id) == Some(super::overlays::OverlayId::Db)
            && self.db_paste(text)
        {
            return;
        }
        // The IM panel's input takes a paste as one line, never as Enter.
        if self.focus == Focus::Im && !self.overlay_capturing_keys() {
            self.im_paste(text);
            return;
        }
        // Replay for every other target. `\r\n` is one line break, not two.
        for ch in text.replace("\r\n", "\n").chars() {
            let code = match ch {
                '\n' | '\r' => KeyCode::Enter,
                '\t' => KeyCode::Tab,
                c => KeyCode::Char(c),
            };
            self.on_key(KeyEvent::new(code, KeyModifiers::NONE));
        }
    }

    /// The keyboard navigation style currently in effect. Falls back to
    /// [`Keymap::Apple`] on an unrecognized `settings.keymap` purely as a
    /// last-resort safety net — `App::new` already validates and corrects
    /// that field once at startup (T146), so every real call here sees a
    /// known id.
    fn active_keymap(&self) -> Keymap {
        Keymap::from_id(&self.settings.keymap).unwrap_or(Keymap::Apple)
    }

    /// A short keymap-mode indicator for the status bar (Vim's mode / command
    /// line, or Emacs's pending chord prefix), or `None` when there is nothing to
    /// show (e.g. the Apple keymap).
    #[must_use]
    pub fn mode_indicator(&self) -> Option<String> {
        match self.active_keymap() {
            Keymap::Vi => Some(if let Some(cmd) = &self.vim_cmd {
                format!(":{cmd}")
            } else {
                self.modal_mode_indicator()
            }),
            Keymap::Emacs if self.emacs_chord == crate::app::EmacsChord::CtrlX => {
                Some("C-x-".to_string())
            }
            Keymap::Emacs if self.emacs_chord == crate::app::EmacsChord::CtrlCCtrlX => {
                Some("C-c C-x-".to_string())
            }
            Keymap::Emacs if self.emacs_chord == crate::app::EmacsChord::CtrlCPCM => {
                Some("C-c p c m-".to_string())
            }
            Keymap::Emacs if self.emacs_chord == crate::app::EmacsChord::CtrlCPC => {
                Some("C-c p c-".to_string())
            }
            Keymap::Emacs if self.emacs_chord == crate::app::EmacsChord::CtrlCP => {
                Some("C-c p-".to_string())
            }
            Keymap::Emacs if self.emacs_chord == crate::app::EmacsChord::CtrlC => {
                Some("C-c-".to_string())
            }
            Keymap::Spacemacs => Some(if let Some(seq) = &self.spacemacs_leader {
                format!("SPC {seq}")
            } else {
                self.modal_mode_indicator()
            }),
            // Helix calls Visual "Select" mode (`v`, motions extend).
            Keymap::Helix => Some(if let Some(cmd) = &self.vim_cmd {
                format!(":{cmd}")
            } else if self.modal_mode == vix_modal::Mode::Visual {
                self.with_pending_keys(t!("status.helix_select").to_string())
            } else {
                self.modal_mode_indicator()
            }),
            // A table keymap's pending chord prefix (ttt's or Zed's `Ctrl+K`).
            Keymap::Sublime | Keymap::Zed | Keymap::Fresh | Keymap::Ttt => {
                self.table_chord.map(|c| format!("{c}-"))
            }
            _ => None,
        }
    }

    /// `indicator` followed by the keys typed so far toward a modal command
    /// (Vim's `showcmd`): a pending operator with its count, then the count
    /// being typed, as in `-- NORMAL -- 2d3`. Just `indicator` when nothing
    /// is pending.
    fn with_pending_keys(&self, indicator: String) -> String {
        let mut keys = String::new();
        if let Some(op) = self.modal_pending_operator {
            if self.modal_operator_count > 1 {
                keys.push_str(&self.modal_operator_count.to_string());
            }
            keys.push(op);
        }
        if !self.modal_count.is_empty() {
            keys.push_str(&self.modal_count.value().to_string());
        }
        if keys.is_empty() {
            indicator
        } else {
            format!("{indicator} {keys}")
        }
    }

    /// The Vi/Spacemacs mode text `mode_indicator` shows once there's no `:`
    /// command line or Spacemacs leader in progress -- every
    /// [`vix_modal::Mode`], not just Insert/Normal, so this stays correct
    /// once `Settings::modal_engine` starts producing Visual states too.
    fn modal_mode_indicator(&self) -> String {
        let indicator = match self.modal_mode {
            vix_modal::Mode::Insert => t!("status.vim_insert").to_string(),
            vix_modal::Mode::Visual => t!("status.vim_visual").to_string(),
            vix_modal::Mode::VisualLine => t!("status.vim_visual_line").to_string(),
            vix_modal::Mode::Normal => t!("status.vim_normal").to_string(),
        };
        self.with_pending_keys(indicator)
    }

    /// The which-key hint for a pending key prefix: `(title, [(keys, action)])`.
    /// `None` when no prefix is pending. Drives the which-key popup so chorded
    /// keymaps are discoverable.
    #[must_use]
    pub fn which_key(&self) -> Option<(String, Vec<(String, String)>)> {
        match self.active_keymap() {
            Keymap::Emacs if self.emacs_chord == crate::app::EmacsChord::CtrlX => {
                Some(("C-x".to_string(), Self::emacs_context_rows("C-x")))
            }
            Keymap::Emacs if self.emacs_chord == crate::app::EmacsChord::CtrlCCtrlX => {
                Some(("C-c C-x".to_string(), Self::emacs_context_rows("C-c C-x")))
            }
            Keymap::Emacs if self.emacs_chord == crate::app::EmacsChord::CtrlCPCM => Some((
                "C-c p c m".to_string(),
                Self::emacs_context_rows("C-c p c m"),
            )),
            Keymap::Emacs if self.emacs_chord == crate::app::EmacsChord::CtrlCPC => {
                // `m` continues into the subproject family; shown here as a
                // hint row even though it is not itself a dispatchable
                // action (so not itself in the "C-c p c" table).
                let mut rows = Self::emacs_context_rows("C-c p c");
                rows.push(("m".to_string(), "project.subproject.*".to_string()));
                Some(("C-c p c".to_string(), rows))
            }
            Keymap::Emacs if self.emacs_chord == crate::app::EmacsChord::CtrlCP => Some((
                "C-c p".to_string(),
                vec![("c".to_string(), "project.*".to_string())],
            )),
            Keymap::Emacs if self.emacs_chord == crate::app::EmacsChord::CtrlC => {
                Some(("C-c".to_string(), Self::emacs_context_rows("C-c")))
            }
            Keymap::Spacemacs => {
                let seq = self.spacemacs_leader.as_ref()?;
                // Candidates whose sequence extends what's typed; show the next key.
                let rows = Self::spacemacs_leader_bindings()
                    .iter()
                    .filter(|b| {
                        b.key_token.starts_with(seq.as_str()) && b.key_token.len() > seq.len()
                    })
                    .map(|b| {
                        (
                            display_key(b.key_token.get(seq.len()..).unwrap_or("")),
                            b.action_id.to_string(),
                        )
                    })
                    .collect();
                Some((format!("SPC {seq}"), rows))
            }
            Keymap::Helix => self.helix_which_key(),
            table @ (Keymap::Sublime | Keymap::Zed | Keymap::Fresh | Keymap::Ttt) => self
                .table_chord
                .map(|c| (c.to_string(), Self::context_rows(table.id(), c))),
            _ => None,
        }
    }

    /// Every `(key_token, action_id)` binding in Emacs's `context`
    /// (`vix-keybindings`, T104a), as owned strings for display — feeds
    /// [`App::which_key`] and (via [`App::shortcut_rows`]) the F1 help
    /// overlay from the one registry instead of each walking its own copy
    /// of the table.
    fn emacs_context_rows(context: &str) -> Vec<(String, String)> {
        Self::context_rows("emacs", context)
    }

    /// Every `(key_token, action_id)` binding in keymap `keymap_id`'s
    /// `context`, as owned strings for display.
    fn context_rows(keymap_id: &str, context: &str) -> Vec<(String, String)> {
        vix_keybindings::TABLES
            .iter()
            .find(|t| t.keymap_id == keymap_id)
            .into_iter()
            .flat_map(|t| t.contexts)
            .find(|c| c.name == context)
            .map_or_default(|c| {
                c.bindings
                    .iter()
                    .map(|b| (b.key_token.to_string(), b.action_id.to_string()))
                    .collect()
            })
    }

    /// Every binding in Spacemacs's leader context (`vix-keybindings`,
    /// T104b) — feeds [`App::which_key`] and [`App::shortcut_rows`].
    pub(super) fn spacemacs_leader_bindings() -> &'static [vix_keybindings::Binding] {
        vix_keybindings::TABLES
            .iter()
            .find(|t| t.keymap_id == "spacemacs")
            .into_iter()
            .flat_map(|t| t.contexts)
            .find(|c| c.name.is_empty())
            .map_or(&[], |c| c.bindings)
    }

    /// Whether `key` carries the Control modifier.
    pub(super) fn ctrl(key: &KeyEvent) -> bool {
        key.modifiers.contains(KeyModifiers::CONTROL)
    }

    /// Whether `key` carries the Alt modifier.
    pub(super) fn alt(key: &KeyEvent) -> bool {
        key.modifiers.contains(KeyModifiers::ALT)
    }

    /// Whether `key` carries the Shift modifier.
    pub(super) fn shift(key: &KeyEvent) -> bool {
        key.modifiers.contains(KeyModifiers::SHIFT)
    }

    /// Whether the welcome panel lets `key` go on to the keymap (T932): a
    /// command, never text. That is a `Ctrl` or `Alt` chord (`Ctrl+Q`,
    /// Emacs's `C-x C-c`, a menu's `Alt` mnemonic), a function key other
    /// than `F1` (which closes the panel), and in a modal keymap the key that
    /// opens its command line, `:` (Vi, Spacemacs and Helix quit with `:q`),
    /// plus Spacemacs's `SPC` leader (`SPC q q`).
    pub(super) fn welcome_passes_key(&self, key: &KeyEvent) -> bool {
        if Self::ctrl(key) || Self::alt(key) {
            return true;
        }
        match key.code {
            KeyCode::F(n) => n != 1,
            KeyCode::Char(':') => matches!(
                self.active_keymap(),
                Keymap::Vi | Keymap::Spacemacs | Keymap::Helix
            ),
            KeyCode::Char(' ') => self.active_keymap() == Keymap::Spacemacs,
            _ => false,
        }
    }

    /// Whether `key` alone is bound to `file.quit` at the top level of the
    /// active keymap's table: `Ctrl+Q` in the Apple, VS Code, Zed, Fresh and
    /// ttt keymaps. The workspace-trust question quits on it (T932).
    pub(super) fn is_quit_chord(&self, key: &KeyEvent) -> bool {
        Self::ctrl_token(key, false).is_some_and(|t| {
            vix_keybindings::lookup(&self.settings.keymap, "", &t) == Some("file.quit")
        })
    }

    /// Global shortcuts available when no modal is active (Apple keymap). Returns
    /// true if the key was consumed.
    fn global_key(&mut self, key: KeyEvent) -> bool {
        self.apple_ctrl_key(key) || self.function_or_shared_key(key)
    }

    /// The `vix-macros` token for a `Ctrl`-chord lookup shared by every
    /// keymap whose dispatch is "just" `Ctrl` (+ optionally `Alt`) held
    /// `Char` keys with `Shift` read from the modifier bit — Apple, VS
    /// Code, `IntelliJ`, Sublime, and Eclipse's own `Ctrl` branch (T104c–g
    /// each hand-wrote a near-identical copy of this; T145 consolidated
    /// them once the epic settled, one copy per slice having been the
    /// right call while each conversion was still being reviewed on its
    /// own). Returns `None` if `key` isn't a `Ctrl`-held `Char`.
    ///
    /// `encode_alt` is the one axis that actually varies across callers —
    /// `true` for `IntelliJ` (`Ctrl+Alt+L`/`Ctrl+Alt+O` are a single
    /// keystroke's modifier combination, not a chord), `false` for every
    /// other caller (Alt is either irrelevant to them, or — Apple's
    /// `Ctrl+Alt+R`, Eclipse's `Alt+/` — genuinely handled host-side
    /// instead, see each one's own dispatch function). There's no
    /// equivalent `encode_shift` parameter: every caller here needs Shift
    /// encoded from the modifier bit — a terminal can report
    /// `Ctrl+Shift+p` as a lowercase `p` with the bit set, not an
    /// uppercase `P` — so unlike `Alt`, that choice never actually
    /// varies; adding a knob nothing exercises would just be
    /// unexercised complexity.
    fn ctrl_token(key: &KeyEvent, encode_alt: bool) -> Option<String> {
        if !Self::ctrl(key) {
            return None;
        }
        let KeyCode::Char(c) = key.code else {
            return None;
        };
        let mut token = String::from("C-");
        if encode_alt && Self::alt(key) {
            token.push_str("A-");
        }
        if Self::shift(key) {
            token.push_str("S-");
        }
        token.push(c.to_ascii_lowercase());
        Some(token)
    }

    /// The Apple keymap's `Ctrl`-letter shortcuts, looked up in
    /// `vix-keybindings`' `"apple"` table (T104g — see
    /// `crates/vix-keybindings/src/apple.rs`). Two bindings are handled
    /// before the table lookup, since neither fits a static
    /// `(token, action_id)` row: `Ctrl+Alt+R` (query replace) is the only
    /// binding here that keys off `Alt` (the table's token function is
    /// otherwise Alt-agnostic, matching the original dispatch); `Ctrl+D`
    /// (forward delete) only claims the key while the editor pane is
    /// focused — macOS convention, removing the character to the right of
    /// the cursor like the `Delete` key — so it never reaches
    /// `editor_core`'s own `Ctrl+D` (add next occurrence, kept in the
    /// keymaps modeled on VS Code and Sublime) while claiming nothing
    /// outside the editor, letting other panes keep their own `Ctrl+D`.
    /// Returns true if consumed.
    fn apple_ctrl_key(&mut self, key: KeyEvent) -> bool {
        if Self::ctrl(&key) && Self::alt(&key) && matches!(key.code, KeyCode::Char('r' | 'R')) {
            self.run_action("edit.query_replace");
            return true;
        }
        if Self::ctrl(&key)
            && !Self::shift(&key)
            && matches!(key.code, KeyCode::Char('d'))
            && self.focus == Focus::Editor
        {
            self.run_action("motion.delete_forward");
            return true;
        }
        let Some(token) = Self::ctrl_token(&key, false) else {
            return false;
        };
        if let Some(action) = vix_keybindings::lookup("apple", "", &token) {
            self.run_action(action);
            return true;
        }
        false
    }

    // ----- keymap: VS Code (macOS) ----------------------------------------

    /// VS Code (macOS) keymap dispatch: VS Code's signature shortcuts — Quick
    /// Open (`Ctrl+P`), Command Palette (`Ctrl+Shift+P`), Go to Symbol
    /// (`Ctrl+Shift+O`), Go to Line (`Ctrl+G`) — plus the familiar editing
    /// chords, then the shared menu mnemonics and function keys. Returns true if
    /// the key was consumed.
    fn vscode_key(&mut self, key: KeyEvent) -> bool {
        self.vscode_ctrl_key(key) || self.function_or_shared_key(key)
    }

    /// The active keymap's own function keys, from its `vix-keybindings`
    /// table (`vix_keybindings::lookup_function_key`), ahead of the shared
    /// function keys: `F5` Start or Continue and `Shift+F5` Stop in every
    /// keymap but `IntelliJ`'s (T821 for VS Code), whose `Shift+F9`/`F9`/
    /// `Ctrl+F2` debug, resume and stop instead. Returns true if consumed.
    fn keymap_function_key(&mut self, key: KeyEvent) -> bool {
        if !matches!(key.code, KeyCode::F(_)) {
            return false;
        }
        let Some(token) = Self::shared_token(&key) else {
            return false;
        };
        if let Some(action) = vix_keybindings::lookup_function_key(&self.settings.keymap, &token) {
            self.run_action(action);
            return true;
        }
        false
    }

    /// The VS Code keymap's `Ctrl`-key shortcuts (VS Code's `Cmd` bindings,
    /// with `Ctrl` standing in for `Cmd`), looked up in `vix-keybindings`'
    /// `"vscode-macos"`/`"vscode-windows"` table (T104c — one shared table
    /// underneath, see `crates/vix-keybindings/src/vscode.rs`). Returns
    /// true if consumed.
    fn vscode_ctrl_key(&mut self, key: KeyEvent) -> bool {
        let Some(token) = Self::ctrl_token(&key, false) else {
            return false;
        };
        if let Some(action) = vix_keybindings::lookup(&self.settings.keymap, "", &token) {
            self.run_action(action);
            return true;
        }
        false
    }

    // ----- keymap: IntelliJ (macOS / Windows) -----------------------

    /// `IntelliJ` IDEA keymap dispatch (`Ctrl` stands in for `Cmd` on
    /// macOS), looked up in `vix-keybindings`' `"intellij-macos"`/
    /// `"intellij-windows"` tables (T104d — two genuinely different
    /// tables this time, unlike VS Code's shared one; see
    /// `crates/vix-keybindings/src/intellij.rs`). Editing chords (undo/
    /// cut/copy/paste/select-all) fall through to the editor widget.
    /// Returns true if consumed.
    fn intellij_key(&mut self, key: KeyEvent, win: bool) -> bool {
        // `Ctrl+Alt+L`/`Ctrl+Alt+O` are a single keystroke's modifier
        // combination, not a chord prefix, so `encode_alt: true` folds
        // them into this same lookup rather than a separate context.
        let Some(token) = Self::ctrl_token(&key, true) else {
            return false;
        };
        let keymap_id = if win {
            "intellij-windows"
        } else {
            "intellij-macos"
        };
        if let Some(action) = vix_keybindings::lookup(keymap_id, "", &token) {
            self.run_action(action);
            return true;
        }
        false
    }

    // ----- keymap: Eclipse ------------------------------------------------

    /// Eclipse (Windows) keymap dispatch, looked up in `vix-keybindings`'
    /// `"eclipse"` table (T104e — see `crates/vix-keybindings/src/
    /// eclipse.rs`). Editing chords fall through to the editor widget.
    /// Returns true if consumed.
    fn eclipse_key(&mut self, key: KeyEvent) -> bool {
        let Some(token) = Self::eclipse_token(&key) else {
            return false;
        };
        if let Some(action) = vix_keybindings::lookup("eclipse", "", &token) {
            self.run_action(action);
            return true;
        }
        false
    }

    /// The `vix-macros` token for an Eclipse lookup, or `None` if `key` is
    /// neither a `Ctrl`-held nor an `Alt`-held `Char` (every Eclipse
    /// binding is one or the other). `Ctrl` takes priority over `Alt` —
    /// a `Ctrl`-held key builds its token via [`Self::ctrl_token`]
    /// (`encode_alt: false`, so `Alt` is ignored there too) regardless of
    /// whether `Alt` is also held, exactly mirroring the original
    /// dispatch's `Self::alt(&key) && !Self::ctrl(&key)` guard on its one
    /// `Alt`-only binding (word completion) — that one binding is the
    /// reason this keymap needs its own small wrapper instead of calling
    /// `ctrl_token` directly like every other simple `Ctrl`-only keymap.
    fn eclipse_token(key: &KeyEvent) -> Option<String> {
        if let Some(token) = Self::ctrl_token(key, false) {
            return Some(token);
        }
        let KeyCode::Char(c) = key.code else {
            return None;
        };
        if Self::alt(key) {
            Some(format!("A-{c}"))
        } else {
            None
        }
    }

    // ----- keymaps: Sublime, Zed, Fresh and ttt --------------------------

    /// Dispatch for a table-driven `Ctrl` keymap (`Ctrl` stands in for
    /// `Cmd` on macOS): Sublime (T104f), Zed, Fresh and ttt, looked up in
    /// `keymap_id`'s `vix-keybindings` table (`crates/vix-keybindings/src/
    /// {sublime,zed,fresh,ttt}.rs`). A `Ctrl` key that names one of the
    /// table's chord contexts (ttt's `Ctrl+K` and `Ctrl+L`) starts a chord;
    /// the next key is looked up in that context and always ends it.
    /// Editing chords (undo/cut/copy/paste/select-all) fall through to the
    /// editor widget. Returns true if consumed.
    fn table_ctrl_key(&mut self, keymap_id: &str, key: KeyEvent) -> bool {
        if let Some(context) = self.table_chord.take() {
            let token = Self::ctrl_token(&key, false).or_else(|| match key.code {
                KeyCode::Char(c) => Some(c.to_string()),
                _ => None,
            });
            if let Some(action) =
                token.and_then(|t| vix_keybindings::lookup(keymap_id, context, &t))
            {
                self.run_action(action);
            }
            return true;
        }
        // `Alt` with punctuation or a non-character key (`Alt+.`, `Alt+Up`)
        // is looked up as itself; `Alt`+letter stays a menu mnemonic.
        if Self::alt(&key)
            && !Self::ctrl(&key)
            && !matches!(key.code, KeyCode::Char(c) if c.is_alphanumeric())
        {
            let token = crate::macros::encode_key(key);
            if let Some(action) = vix_keybindings::lookup(keymap_id, "", &token) {
                self.run_action(action);
                return true;
            }
            return false;
        }
        let Some(token) = Self::ctrl_token(&key, false) else {
            return false;
        };
        let prefix = vix_keybindings::TABLES
            .iter()
            .filter(|t| t.keymap_id == keymap_id)
            .flat_map(|t| t.contexts)
            .find(|c| !c.name.is_empty() && c.name == token);
        if let Some(context) = prefix {
            self.table_chord = Some(context.name);
            return true;
        }
        if let Some(action) = vix_keybindings::lookup(keymap_id, "", &token) {
            self.run_action(action);
            return true;
        }
        false
    }

    /// The active keymap's own function keys ([`Self::keymap_function_key`]),
    /// then the keys every keymap shares ([`Self::global_shared_key`]).
    /// Returns true if consumed.
    fn function_or_shared_key(&mut self, key: KeyEvent) -> bool {
        self.keymap_function_key(key) || self.global_shared_key(key)
    }

    /// Keys shared by every keymap: menu-bar mnemonics and function keys,
    /// looked up in `vix-keybindings`' keymap-agnostic `SHARED` table
    /// (T104g — see `crates/vix-keybindings/src/shared.rs`) for the
    /// bindings that don't need any extra runtime state. Three things stay
    /// host-side, ahead of or around that lookup:
    /// - The menu-bar `Alt+letter` mnemonics (live in
    ///   [`menu_index_for_alt`]) — a dynamic lookup into the current menu
    ///   structure, not static table data.
    /// - `Ctrl+Shift+Right`/`Left` (extend/shrink selection) — focus-gated,
    ///   checked before the table so the rare case of `Ctrl+Alt+Shift+
    ///   Left`/`Right` (also matching the table's Alt-only `nav.back`/
    ///   `nav.forward` rows) resolves in the same order the original
    ///   dispatch did.
    /// - `Ctrl+Shift+Enter` (Jupyter Run, T734c) — focus-gated the same way,
    ///   and only with the `jupyter` capability built in.
    /// - `Alt+Up`/`Down` and `Alt+n`/`p` (line move/column-select,
    ///   next/prev search selection) — also focus-gated, checked after the
    ///   table since they never share a key with anything in it.
    ///
    /// Returns true if consumed.
    fn global_shared_key(&mut self, key: KeyEvent) -> bool {
        if Self::alt(&key)
            && let KeyCode::Char(c) = key.code
            && let Some(i) = menu_index_for_alt(self.menu.defs(), c)
        {
            self.toggle_menu(i);
            return true;
        }
        if Self::ctrl(&key) && Self::shift(&key) && self.focus == Focus::Editor {
            match key.code {
                KeyCode::Right => {
                    self.run_action("edit.select_more");
                    return true;
                }
                KeyCode::Left => {
                    self.run_action("edit.select_less");
                    return true;
                }
                // Jupyter Run (T734c; Zed's REPL key). Only with the
                // capability built in, so the key keeps its old meaning
                // otherwise. Terminals deliver it only with the kitty
                // keyboard protocol.
                KeyCode::Enter if crate::capability::Capability::Jupyter.enabled() => {
                    self.run_action("jupyter.run");
                    return true;
                }
                _ => {}
            }
        }
        if let Some(token) = Self::shared_token(&key)
            && let Some(action) = vix_keybindings::lookup_shared(&token)
        {
            self.run_action(action);
            return true;
        }
        if self.focus == Focus::Editor {
            match key.code {
                KeyCode::Up if Self::alt(&key) => {
                    let a = if Self::shift(&key) {
                        "edit.column_select_up"
                    } else {
                        "edit.move_line_up"
                    };
                    self.run_action(a);
                    return true;
                }
                KeyCode::Down if Self::alt(&key) => {
                    let a = if Self::shift(&key) {
                        "edit.column_select_down"
                    } else {
                        "edit.move_line_down"
                    };
                    self.run_action(a);
                    return true;
                }
                KeyCode::Char('n' | 'N') if Self::alt(&key) => {
                    self.run_action("search.next_selection");
                    return true;
                }
                KeyCode::Char('p' | 'P') if Self::alt(&key) => {
                    self.run_action("search.prev_selection");
                    return true;
                }
                _ => {}
            }
        }
        false
    }

    /// The `vix-macros`-flavored token for a [`vix_keybindings::SHARED`]
    /// lookup, or `None` if `key` doesn't map to one of that table's key
    /// shapes (`Ctrl+Space`, `Ctrl+Tab`/`BackTab`, `Alt+Left`/`Right`/`j`,
    /// or an `F`-key). Only `F`-keys ever encode `Shift` (`F3` vs
    /// `Shift+F3`) — every other shape ignores the Shift bit entirely,
    /// matching the original dispatch's own guards (or lack of one).
    ///
    /// Deliberately **not** folded into [`Self::ctrl_token`] (T145): that
    /// helper only ever builds `Ctrl`-held `Char` tokens; this one also
    /// covers `Alt`-only bindings (no `Ctrl` required at all) and several
    /// non-`Char` key codes (`Tab`, `BackTab`, `Left`, `Right`, `F`-keys),
    /// with Shift gated on the key's *type* rather than a per-keymap
    /// policy. A genuinely different shape, not a `ShiftRule`/`AltRule`
    /// variation of the same one.
    fn shared_token(key: &KeyEvent) -> Option<String> {
        let mut token = String::new();
        if Self::ctrl(key) {
            token.push_str("C-");
        }
        if Self::alt(key) {
            token.push_str("A-");
        }
        if Self::shift(key) && matches!(key.code, KeyCode::F(_)) {
            token.push_str("S-");
        }
        match key.code {
            KeyCode::Char(' ') => token.push_str("Space"),
            KeyCode::Char(c) => token.push(c.to_ascii_lowercase()),
            KeyCode::Tab => token.push_str("Tab"),
            KeyCode::BackTab => token.push_str("BackTab"),
            KeyCode::Left => token.push_str("Left"),
            KeyCode::Right => token.push_str("Right"),
            KeyCode::F(n) => {
                use std::fmt::Write as _;
                let _ = write!(token, "F{n}");
            }
            _ => return None,
        }
        Some(token)
    }

    /// Move focus between the explorer and the editor; going to the explorer first makes the
    /// explorer pane visible if it was hidden.
    pub(super) fn toggle_focus_explorer_editor(&mut self) {
        self.focus = if self.focus == Focus::Explorer {
            Focus::Editor
        } else {
            if !self.visible.contains(crate::app::Visible::EXPLORER) {
                self.visible.set(crate::app::Visible::EXPLORER, true);
            }
            Focus::Explorer
        };
    }

    // ----- keymap: Emacs --------------------------------------------------

    /// Feed a key to the editor as if it were typed with no modifiers, but only
    /// when the editor pane is focused. Used to translate keymap motions
    /// (`Ctrl+F`, `l`, …) into the editor's existing handling.
    pub(super) fn editor_motion(&mut self, code: KeyCode) {
        if self.focus == Focus::Editor {
            self.editor_key(KeyEvent::new(code, KeyModifiers::NONE));
        }
    }

    /// Emacs keymap dispatch: the `Ctrl+X` prefix, `Ctrl`-key chords, and the
    /// `Meta` (Alt) bindings. Returns true if the key was consumed (so it should
    /// not fall through).
    fn emacs_key(&mut self, key: KeyEvent) -> bool {
        // Second key of a `Ctrl+X …` chord.
        if self.emacs_chord == crate::app::EmacsChord::CtrlX {
            self.emacs_chord = crate::app::EmacsChord::None;
            return self.emacs_chord_key(key);
        }
        // Third key of a `Ctrl+C Ctrl+X …` chord (the extended Org family).
        if self.emacs_chord == crate::app::EmacsChord::CtrlCCtrlX {
            self.emacs_chord = crate::app::EmacsChord::None;
            return self.emacs_c_x_chord_key(key);
        }
        // Fifth key of a `Ctrl+C p c m …` chord (the `project.subproject.*`
        // family).
        if self.emacs_chord == crate::app::EmacsChord::CtrlCPCM {
            self.emacs_chord = crate::app::EmacsChord::None;
            return self.emacs_c_p_c_m_chord_key(key);
        }
        // Fourth key of a `Ctrl+C p c …` chord (the `project.*` family).
        if self.emacs_chord == crate::app::EmacsChord::CtrlCPC {
            self.emacs_chord = crate::app::EmacsChord::None;
            return self.emacs_c_p_c_chord_key(key);
        }
        // Third key of a `Ctrl+C p …` chord.
        if self.emacs_chord == crate::app::EmacsChord::CtrlCP {
            self.emacs_chord = crate::app::EmacsChord::None;
            return self.emacs_c_p_chord_key(key);
        }
        // Second key of a `Ctrl+C …` chord (the Org command family).
        if self.emacs_chord == crate::app::EmacsChord::CtrlC {
            self.emacs_chord = crate::app::EmacsChord::None;
            return self.emacs_c_chord_key(key);
        }
        // `Ctrl+U` starts a universal argument, applied to the next command
        // (here: `C-u C-c C-t` closes a task with a note instead of just cycling).
        if Self::ctrl(&key) && matches!(key.code, KeyCode::Char('u')) {
            self.flags.insert(AppFlags::EMACS_UNIVERSAL);
            self.status = t!("status.emacs_universal").to_string();
            return true;
        }
        // Any key other than the `Ctrl+C` prefix cancels a pending universal arg.
        if self.flags.contains(AppFlags::EMACS_UNIVERSAL)
            && !(Self::ctrl(&key) && matches!(key.code, KeyCode::Char('c')))
        {
            self.flags.remove(AppFlags::EMACS_UNIVERSAL);
        }
        // `Ctrl+X`/`Ctrl+C` start a chord — a mode transition, not a
        // dispatchable action, so these two stay special-cased rather than
        // living in the table. Everything else at the top level (Ctrl
        // chords and Meta/Alt bindings alike) is one registry lookup —
        // see `crates/vix-keybindings/spec/index.md`.
        if Self::ctrl(&key) && matches!(key.code, KeyCode::Char('x')) {
            self.emacs_chord = crate::app::EmacsChord::CtrlX;
            return true;
        }
        if Self::ctrl(&key) && matches!(key.code, KeyCode::Char('c')) {
            self.emacs_chord = crate::app::EmacsChord::CtrlC;
            return true;
        }
        if Self::ctrl(&key) || Self::alt(&key) {
            let token = Self::emacs_top_level_token(&key);
            if let Some(action) = vix_keybindings::lookup("emacs", "", &token) {
                self.run_action(action);
                return true;
            }
        }
        false
    }

    /// The `vix-macros` token for a top-level Emacs (Ctrl or Meta) binding
    /// lookup. Ctrl-chord letters are matched case-insensitively (terminals
    /// normally already send `Ctrl+<letter>` lowercase regardless of Shift,
    /// and the dispatch this replaced defensively lowercased too); Meta
    /// (Alt) bindings are case-sensitive, matching that same original
    /// dispatch (`emacs_meta_key`, since folded into this one table).
    ///
    /// Deliberately **not** folded into [`Self::ctrl_token`] (T145): Emacs
    /// needs `Alt`-only bindings too (no `Ctrl` required), delegates to
    /// `crate::macros::encode_key`'s general grammar rather than
    /// hand-building a `"C-"`-prefixed string, and — unlike every
    /// `ctrl_token` caller — never encodes `Shift` explicitly at all
    /// (Emacs bindings don't need the Shift-bit-vs-char-case
    /// disambiguation those keymaps do). A different problem, not a
    /// parameter of the same one.
    fn emacs_top_level_token(key: &KeyEvent) -> String {
        if Self::ctrl(key)
            && let KeyCode::Char(c) = key.code
        {
            crate::macros::encode_key(KeyEvent::new(
                KeyCode::Char(c.to_ascii_lowercase()),
                key.modifiers,
            ))
        } else {
            crate::macros::encode_key(*key)
        }
    }

    /// The second key of an Emacs `Ctrl+X …` chord. Always consumes the key.
    fn emacs_chord_key(&mut self, key: KeyEvent) -> bool {
        let KeyCode::Char(c) = key.code else {
            self.status = t!("status.emacs_no_chord").to_string();
            return true;
        };
        let pressed = Self::chord_key_name(&key, c);
        if let Some(action) = vix_keybindings::lookup("emacs", "C-x", &pressed) {
            self.run_action(action);
        } else {
            self.status = t!("status.emacs_no_chord").to_string();
        }
        true
    }

    /// The second key of an Emacs `Ctrl+C …` chord — the Org command family.
    /// Always consumes the key. `C-c C-t` cycles a headline's TODO state (or,
    /// after `C-u`, closes it with a note), and `C-c C-c` runs the context action
    /// (toggle a checkbox / refresh statistics).
    pub(super) fn emacs_c_chord_key(&mut self, key: KeyEvent) -> bool {
        let universal = self.flags.contains(AppFlags::EMACS_UNIVERSAL);
        self.flags.remove(AppFlags::EMACS_UNIVERSAL);
        // `C-c RET` / `org-table-hline-and-move`: RET arrives as `KeyCode::Enter`,
        // not a `Char`, so it cannot go through the "C-c" context's table lookup.
        if key.code == KeyCode::Enter {
            self.run_action("org.table.hline_and_move");
            return true;
        }
        let KeyCode::Char(c) = key.code else {
            self.status = t!("status.emacs_no_chord").to_string();
            return true;
        };
        // `C-c C-x` opens the third-key chord family.
        if Self::ctrl(&key) && c.eq_ignore_ascii_case(&'x') {
            self.emacs_chord = crate::app::EmacsChord::CtrlCCtrlX;
            return true;
        }
        let pressed = Self::chord_key_name(&key, c);
        // `C-c p` opens the `project.*` chord family (see the "C-c p c"
        // context's doc comment, `crates/vix-keybindings/src/emacs.rs`, for
        // why `p` is plain, not `C-p`).
        if pressed == "p" {
            self.emacs_chord = crate::app::EmacsChord::CtrlCP;
            return true;
        }
        if pressed == "C-t" {
            // The universal-argument variant closes with a note.
            self.run_action(if universal {
                "org.close_note"
            } else {
                "org.cycle_todo"
            });
            return true;
        }
        if pressed == "C-c" && universal {
            // `C-u C-c C-c`: force-apply `#+TBLFM:` formulas (org-table-recalc's
            // universal-argument variant), instead of the plain context action.
            self.run_action("org.table.recalc");
            return true;
        }
        if let Some(action) = vix_keybindings::lookup("emacs", "C-c", &pressed) {
            self.run_action(action);
        } else {
            self.status = t!("status.emacs_no_chord").to_string();
        }
        true
    }

    /// Third key of an Emacs `Ctrl+C Ctrl+X …` chord (the extended Org family).
    /// Inside a pipe table, `C-w`/`C-y`/`M-w` mean the table's own rectangle
    /// clipboard (`org-table-cut/paste/copy-rectangle`) instead of their usual
    /// subtree cut/paste/copy meanings, matching how Org itself
    /// context-sensitively shadows these same chords inside a table.
    pub(super) fn emacs_c_x_chord_key(&mut self, key: KeyEvent) -> bool {
        if self.org_table_active_at_cursor() {
            let (alt, ctrl) = (Self::alt(&key), Self::ctrl(&key));
            match key.code {
                KeyCode::Char('w') if alt && !ctrl => {
                    self.run_action("org.table.copy_rectangle");
                    return true;
                }
                KeyCode::Char('w') if ctrl && !alt => {
                    self.run_action("org.table.cut_rectangle");
                    return true;
                }
                KeyCode::Char('y') if ctrl && !alt => {
                    self.run_action("org.table.paste_rectangle");
                    return true;
                }
                _ => {}
            }
        }
        let KeyCode::Char(c) = key.code else {
            self.status = t!("status.emacs_no_chord").to_string();
            return true;
        };
        let pressed = Self::chord_key_name(&key, c);
        if let Some(action) = vix_keybindings::lookup("emacs", "C-c C-x", &pressed) {
            self.run_action(action);
        } else {
            self.status = t!("status.emacs_no_chord").to_string();
        }
        true
    }

    /// Third key of an Emacs `Ctrl+C p …` chord. The only recognized
    /// continuation is a plain `c`, opening the fourth-key `project.*`
    /// family; any other key cleanly cancels back to normal editing, like an
    /// unrecognized key at any other chord depth.
    pub(super) fn emacs_c_p_chord_key(&mut self, key: KeyEvent) -> bool {
        if key.code == KeyCode::Char('c') && !Self::ctrl(&key) {
            self.emacs_chord = crate::app::EmacsChord::CtrlCPC;
        } else {
            self.status = t!("status.emacs_no_chord").to_string();
        }
        true
    }

    /// Fourth key of an Emacs `Ctrl+C p c …` chord — the `project.*` family
    /// (`vix_keybindings`'s `"C-c p c"` context). A plain `m` opens the
    /// fifth-key `project.subproject.*` family (the `"C-c p c m"` context);
    /// any other key is looked up in this one.
    pub(super) fn emacs_c_p_c_chord_key(&mut self, key: KeyEvent) -> bool {
        if key.code == KeyCode::Char('m') && !Self::ctrl(&key) {
            self.emacs_chord = crate::app::EmacsChord::CtrlCPCM;
            return true;
        }
        let KeyCode::Char(c) = key.code else {
            self.status = t!("status.emacs_no_chord").to_string();
            return true;
        };
        let pressed = Self::chord_key_name(&key, c);
        if let Some(action) = vix_keybindings::lookup("emacs", "C-c p c", &pressed) {
            self.run_action(action);
        } else {
            self.status = t!("status.emacs_no_chord").to_string();
        }
        true
    }

    /// Fifth key of an Emacs `Ctrl+C p c m …` chord — the
    /// `project.subproject.*` family (`vix_keybindings`'s `"C-c p c m"`
    /// context).
    pub(super) fn emacs_c_p_c_m_chord_key(&mut self, key: KeyEvent) -> bool {
        let KeyCode::Char(c) = key.code else {
            self.status = t!("status.emacs_no_chord").to_string();
            return true;
        };
        let pressed = Self::chord_key_name(&key, c);
        if let Some(action) = vix_keybindings::lookup("emacs", "C-c p c m", &pressed) {
            self.run_action(action);
        } else {
            self.status = t!("status.emacs_no_chord").to_string();
        }
        true
    }

    /// The chord-table name of a pressed key: `C-<char>` with Ctrl held, the
    /// bare char otherwise.
    fn chord_key_name(key: &KeyEvent, c: char) -> String {
        if Self::ctrl(key) {
            format!("C-{}", c.to_ascii_lowercase())
        } else {
            c.to_string()
        }
    }

    // ----- keymap: Vim ----------------------------------------------------

    /// Vim keymap dispatch: Normal-mode motions/commands, Insert mode, and the
    /// `:` command line. Returns true if the key was consumed.
    fn vim_key(&mut self, key: KeyEvent) -> bool {
        if self.vim_cmd.is_some() {
            self.vim_cmd_key(key);
            return true;
        }
        if self.flags.contains(AppFlags::MODAL_INSERT) {
            // `Esc` leaves Insert mode; typing and shared keys flow
            // through to the editor, recorded for `.` (T837).
            return self.modal_insert_key(key);
        }
        if self.vi_redo_key(key) {
            return true;
        }
        // Normal mode. Defer modifier combos and function keys to the shared
        // handler (menu mnemonics, F10, …).
        if Self::ctrl(&key) || Self::alt(&key) || matches!(key.code, KeyCode::F(_)) {
            return false;
        }
        // `:` opens the command line from any pane (shown in the mode indicator).
        if key.code == KeyCode::Char(':') {
            self.vim_cmd = Some(String::new());
            return true;
        }
        // Other Normal-mode keys only make sense over the editor; elsewhere let the
        // focused pane keep its own navigation.
        if self.focus != Focus::Editor {
            return false;
        }
        // The modal engine (Settings::modal_engine) gets first refusal on
        // Visual/Visual Line entry and movement; everything it doesn't
        // recognize falls through to the table below unchanged (T112;
        // T113+ narrow this fallback as real motions/operators land).
        if !self.modal_key(key) {
            self.vim_normal_key(key);
        }
        // A key that entered Insert mode starts recording the session (T837).
        self.modal_after_normal_key();
        // Swallow every other Normal-mode key so it never types into the buffer.
        true
    }

    /// One Normal-mode key for the Vi keymap (the editor is focused).
    /// Handles the pending two-key operators (`gg`, `dd`, `yy`) first, then
    /// looks everything else up in `vix-keybindings`' `"vi"` table
    /// (T104b) — shared with Spacemacs, which delegates its own
    /// Normal-mode vocabulary to this same function.
    pub(super) fn vim_normal_key(&mut self, key: KeyEvent) {
        // Second key of a pending `g` / `d` / `y` operator: a one-entry
        // context per operator (only `gg`/`dd`/`yy` continue it; anything
        // else silently cancels, matching the original dispatch, which had
        // no fallback for a miss here either).
        if let Some(op) = self.vim_pending.take() {
            let token = crate::macros::encode_key(key);
            if let Some(action) = vix_keybindings::lookup("vi", &op.to_string(), &token) {
                self.run_action(action);
            }
            return;
        }
        // `g`/`d`/`y` start a pending operator — a mode transition, not a
        // dispatchable action, so (like Emacs's `C-x`/`C-c` prefix-entry,
        // T104a) stays special-cased rather than living in the table.
        if let KeyCode::Char(c @ ('g' | 'd' | 'y')) = key.code {
            self.vim_pending = Some(c);
            return;
        }
        let token = crate::macros::encode_key(key);
        if let Some(action) = vix_keybindings::lookup("vi", "", &token) {
            self.run_action(action);
        }
    }

    /// `Ctrl-R` over the editor in Vi/Spacemacs Normal (or Visual) mode is
    /// redo (T846) — the modal engine's, which moves the cursor as Vim does,
    /// or Edit → Redo with the engine off. Before this it fell through to
    /// the editor widget, which typed an `r`. Returns `true` if consumed.
    fn vi_redo_key(&mut self, key: KeyEvent) -> bool {
        if self.focus != Focus::Editor
            || !Self::ctrl(&key)
            || Self::alt(&key)
            || key.code != KeyCode::Char('r')
        {
            return false;
        }
        if !self.modal_key(key) {
            self.run_action("edit.redo");
        }
        true
    }

    /// Whether the Vi or Spacemacs keymap is active and out of Insert mode
    /// (Normal, Visual or Visual Line).
    pub(super) fn vi_normal_mode(&self) -> bool {
        matches!(self.active_keymap(), Keymap::Vi | Keymap::Spacemacs)
            && !self.flags.contains(AppFlags::MODAL_INSERT)
    }

    /// Whether `key` is a Ctrl- or Alt-held character the editor widget
    /// would type as plain text: every one but the widget's own Ctrl chords
    /// (`vix-editor-core`'s `editor_input.rs`: undo/redo, copy, paste, cut,
    /// delete line, duplicate/add occurrence, select all). In Vi Normal mode
    /// such a key must not edit the buffer (T846).
    pub(super) fn modified_char_types_itself(key: &KeyEvent) -> bool {
        let KeyCode::Char(c) = key.code else {
            return false;
        };
        if !Self::ctrl(key) && !Self::alt(key) {
            return false;
        }
        let widget_chord = Self::ctrl(key)
            && matches!(
                c.to_ascii_lowercase(),
                'z' | 'c' | 'v' | 'x' | 'k' | 'd' | 'a'
            );
        !widget_chord
    }

    /// Enter Insert mode from Vim/Spacemacs Normal mode — `i`/`a`/`o`/…
    /// (`run_vim_action`, this file), and `c{motion}` (T114,
    /// `src/app/modal.rs`, once the deleted range is gone).
    pub(super) fn vim_enter_insert(&mut self) {
        self.flags.insert(AppFlags::MODAL_INSERT);
        self.modal_mode = vix_modal::Mode::Insert;
    }

    /// Dispatch a `vim.*` action — the Vim/Spacemacs insert-mode-entry
    /// commands (`i`/`a`/`A`/`I`/`o`/`O`), each a compound of an
    /// `editor_motion` (or two) plus entering Insert mode. Added (T104b)
    /// so `vim_normal_key`'s table lookup has a real action id for what
    /// used to be a bespoke method call per key. Returns `true` if
    /// `action` was handled.
    pub(super) fn run_vim_action(&mut self, action: &str) -> bool {
        match action {
            "vim.insert" => self.vim_enter_insert(),
            "vim.append" => {
                self.editor_motion(KeyCode::Right);
                self.vim_enter_insert();
            }
            "vim.append_end" => {
                self.editor_motion(KeyCode::End);
                self.vim_enter_insert();
            }
            "vim.insert_line_start" => {
                self.editor_motion(KeyCode::Home);
                self.vim_enter_insert();
            }
            "vim.open_below" => {
                self.editor_motion(KeyCode::End);
                self.editor_motion(KeyCode::Enter);
                self.vim_enter_insert();
            }
            "vim.open_above" => {
                self.editor_motion(KeyCode::Home);
                self.editor_motion(KeyCode::Enter);
                self.editor_motion(KeyCode::Up);
                self.vim_enter_insert();
            }
            _ => return false,
        }
        true
    }

    /// Handle a key while the Vim `:` command line is open. The in-progress text
    /// is reflected live by the mode indicator, so this only mutates state.
    pub(super) fn vim_cmd_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Esc => self.vim_cmd = None,
            KeyCode::Enter => {
                let cmd = self.vim_cmd.take().unwrap_or_default();
                // Vim ignores leading blanks and colons; trailing blanks
                // can be part of the command (an unterminated `:s`
                // replacement), so each command trims its own end (T847).
                let cmd = cmd.trim_start_matches([' ', '\t', ':']);
                // Helix shares this command line, with its own long names.
                if self.active_keymap() == Keymap::Helix {
                    self.run_helix_command(cmd);
                } else {
                    self.run_vim_command(cmd);
                }
            }
            KeyCode::Backspace => {
                // Backspacing past the empty `:` closes the command line.
                if let Some(s) = self.vim_cmd.as_mut()
                    && s.pop().is_none()
                {
                    self.vim_cmd = None;
                }
            }
            KeyCode::Char(c) => {
                if let Some(s) = self.vim_cmd.as_mut() {
                    s.push(c);
                }
            }
            _ => {}
        }
    }

    /// Run a Vim ex command (the text after `:`).
    pub(super) fn run_vim_command(&mut self, cmd: &str) {
        // `:s` / `:%s` (T841): claimed, run or refused before anything else.
        if self.try_ex_substitute(cmd) {
            return;
        }
        // Every other command ignores trailing blanks (`:w `, `:q `).
        let cmd = cmd.trim_end();
        // Quickfix (T841): the task problems are Vim's quickfix list.
        if ex_abbrev(cmd, "cn", "cnext") {
            self.run_action("go.next_error");
            return;
        }
        if ex_abbrev(cmd, "cp", "cprevious") || ex_abbrev(cmd, "cN", "cNext") {
            self.run_action("go.prev_error");
            return;
        }
        if ex_abbrev(cmd, "cope", "copen") {
            self.open_task_problems_panel();
            return;
        }
        match cmd {
            "w" => self.run_action("file.save"),
            "q" => self.run_action("file.close"),
            // `:q!` abandons the current buffer's edits and closes only it
            // (Vim closes the current window); whole-session commands are
            // the explicit `:qa` / `:qa!`.
            "q!" => self.do_close_active(),
            "qa" | "qall" => self.run_action("file.quit"),
            "qa!" | "qall!" => self.flags.insert(AppFlags::SHOULD_QUIT),
            "wq" | "x" => {
                self.run_action("file.save");
                self.run_action("file.close");
            }
            "Ex" => {
                self.visible.set(crate::app::Visible::EXPLORER, true);
                self.focus = Focus::Explorer;
            }
            "e" => self.run_action("file.open"),
            "" => {}
            other => {
                // `:N` — go to line N. `:e path` — open path.
                if let Ok(line) = other.parse::<usize>() {
                    let area = self.editor_view();
                    self.editor.goto(line, None, area);
                } else if let Some(path) = other.strip_prefix("e ") {
                    let path = self.resolve(path.trim());
                    self.open_path(&path, false);
                } else {
                    self.status = t!("status.vim_no_command", cmd = other).to_string();
                }
            }
        }
    }

    // ----- Spacemacs keymap ----------------------------------------------

    /// Spacemacs dispatch: Vi-style modal editing in Normal/Insert, plus a
    /// `Space` leader that opens menu-like command sequences. Returns true if the
    /// key was consumed.
    fn spacemacs_key(&mut self, key: KeyEvent) -> bool {
        // A leader sequence is in progress (after `SPC` in Normal mode).
        if self.spacemacs_leader.is_some() {
            self.spacemacs_leader_key(key);
            return true;
        }
        // Shared `:` command line (reuses the Vim command machinery).
        if self.vim_cmd.is_some() {
            self.vim_cmd_key(key);
            return true;
        }
        if self.flags.contains(AppFlags::MODAL_INSERT) {
            return self.modal_insert_key(key);
        }
        if self.vi_redo_key(key) {
            return true;
        }
        if Self::ctrl(&key) || Self::alt(&key) || matches!(key.code, KeyCode::F(_)) {
            return false;
        }
        // `SPC` opens the leader from the editor; elsewhere it types normally.
        if key.code == KeyCode::Char(' ') && self.focus == Focus::Editor {
            self.spacemacs_leader = Some(String::new());
            return true;
        }
        if key.code == KeyCode::Char(':') {
            self.vim_cmd = Some(String::new());
            return true;
        }
        if self.focus != Focus::Editor {
            return false;
        }
        // The modal engine gets first refusal (see vim_key's own comment),
        // then the shared Vi Normal-mode vocabulary (motions, operators,
        // insert entry).
        if !self.modal_key(key) {
            self.vim_normal_key(key);
        }
        self.modal_after_normal_key();
        true
    }

    /// Handle a key while a Spacemacs `SPC` leader sequence is accumulating. Runs
    /// the action when the sequence matches, keeps waiting while it is a prefix,
    /// and aborts (with a status note) otherwise.
    fn spacemacs_leader_key(&mut self, key: KeyEvent) {
        if key.code == KeyCode::Esc {
            self.spacemacs_leader = None;
            return;
        }
        let KeyCode::Char(c) = key.code else { return };
        let mut seq = self.spacemacs_leader.take().unwrap_or_default();
        seq.push(c);
        match vix_keybindings::lookup_sequence("spacemacs", "", &seq) {
            vix_keybindings::SequenceMatch::Action(action) => self.run_action(action),
            vix_keybindings::SequenceMatch::Prefix => self.spacemacs_leader = Some(seq),
            vix_keybindings::SequenceMatch::None => {
                self.status = t!("status.spacemacs_no_leader", seq = seq).to_string();
            }
        }
    }
}

/// Whether `cmd` names the Ex command `full` by one of Vim's abbreviations: at
/// least `min`, at most `full`, and a prefix of it (`:cn`, `:cne`, … `:cnext`).
fn ex_abbrev(cmd: &str, min: &str, full: &str) -> bool {
    cmd.len() >= min.len() && cmd.starts_with(min) && full.starts_with(cmd)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::cov4::*;
    use crate::app::{EmacsChord, Visible};
    use ratatui::layout::Rect;

    fn with_keymap(tag: &str, keymap: &str) -> App {
        let dir = temp(tag);
        let mut s = crate::settings::Settings::default();
        s.keymap = keymap.to_string();
        app_with(&dir, s)
    }

    fn open_help(app: &mut App) {
        app.run_action("help.shortcuts");
        assert!(app.help.is_some());
    }

    #[test]
    fn help_panel_keys_filter_scroll_and_close() {
        let mut app = with_keymap("km-help", "apple");
        open_help(&mut app);
        app.layout.help_body = Rect::new(0, 0, 40, 5);
        for c in "sav".chars() {
            app.help_key(key(c));
        }
        assert_eq!(app.help.as_ref().unwrap().query, "sav");
        app.help_key(code(KeyCode::Backspace));
        assert_eq!(app.help.as_ref().unwrap().query, "sa");
        // Modified characters are not typed into the filter.
        app.help_key(ctrl('x'));
        app.help_key(alt('x'));
        assert_eq!(app.help.as_ref().unwrap().query, "sa");
        app.help.as_mut().unwrap().query.clear();
        app.help.as_mut().unwrap().scroll = 3;
        app.help_key(code(KeyCode::Up));
        assert_eq!(app.help.as_ref().unwrap().scroll, 2);
        app.help_key(code(KeyCode::Down));
        assert_eq!(app.help.as_ref().unwrap().scroll, 3);
        app.help_key(code(KeyCode::PageUp));
        assert_eq!(app.help.as_ref().unwrap().scroll, 0);
        app.help_key(code(KeyCode::PageDown));
        assert_eq!(app.help.as_ref().unwrap().scroll, 5);
        app.help_key(code(KeyCode::Tab)); // ignored
        assert!(app.help.is_some());
        app.help_key(code(KeyCode::Esc));
        assert!(app.help.is_none());
        open_help(&mut app);
        app.help_key(code(KeyCode::F(1)));
        assert!(app.help.is_none());
        // With no panel the handlers are no-ops.
        app.help_key(key('a'));
        app.help_key(code(KeyCode::Up));
        app.help_key(code(KeyCode::Backspace));
    }

    #[test]
    fn plain_and_text_field_dialogs_close_on_their_own_keys() {
        let mut app = with_keymap("km-dialog", "apple");
        for close in [
            KeyCode::Enter,
            KeyCode::Esc,
            KeyCode::Char(' '),
            KeyCode::Char('o'),
        ] {
            app.dialog = Some(crate::app::Dialog {
                title: "About".into(),
                body: "v".into(),
                editor: None,
            });
            app.dialog_key(code(KeyCode::Tab));
            assert!(app.dialog.is_some(), "Tab does not close a plain dialog");
            app.dialog_key(code(close));
            assert!(app.dialog.is_none(), "{close:?}");
        }
        app.open_text_dialog("Website".into(), "https://example.invalid");
        app.layout.dialog_body = Rect::new(0, 0, 30, 1);
        app.dialog_key(code(KeyCode::Right)); // navigates the field
        assert!(app.dialog.is_some());
        app.dialog_key(ctrl('c')); // copies the (empty) selection
        assert!(app.dialog.is_some());
        app.dialog_key(code(KeyCode::Enter)); // not a close key for a field
        assert!(app.dialog.is_some());
        app.dialog_key(code(KeyCode::Esc));
        assert!(app.dialog.is_none());
    }

    #[test]
    fn clock_box_moves_inserts_the_selected_time_and_closes() {
        let mut app = with_keymap("km-clock", "apple");
        buffer_with(&mut app, "", 0);
        app.visible.set(Visible::CLOCK, true);
        app.clock_key(code(KeyCode::Down));
        app.clock_key(code(KeyCode::Up));
        app.clock_key(code(KeyCode::Tab)); // ignored
        assert!(app.visible.contains(Visible::CLOCK));
        app.clock_key(code(KeyCode::Enter));
        assert!(!app.visible.contains(Visible::CLOCK));
        assert!(!content(&mut app).is_empty(), "the time was inserted");
        for close in [KeyCode::Esc, KeyCode::Char('q')] {
            app.visible.set(Visible::CLOCK, true);
            app.clock_key(code(close));
            assert!(!app.visible.contains(Visible::CLOCK));
        }
    }

    #[test]
    fn dashboard_and_qr_boxes_close_on_their_keys_only() {
        let mut app = with_keymap("km-boxes", "apple");
        app.dashboard = Some(crate::app::Dashboard::new("w"));
        app.dashboard_key(key('x'));
        assert!(app.dashboard.is_some());
        app.dashboard_key(code(KeyCode::Enter));
        assert!(app.dashboard.is_none());
        app.dashboard = Some(crate::app::Dashboard::new("w"));
        app.dashboard_key(code(KeyCode::Esc));
        assert!(app.dashboard.is_none());
        for close in [KeyCode::Esc, KeyCode::Enter, KeyCode::Char('q')] {
            app.qrcode = Some("data".into());
            app.qrcode_key(key('x'));
            assert!(app.qrcode.is_some());
            app.qrcode_key(code(close));
            assert!(app.qrcode.is_none());
        }
    }

    #[test]
    fn calendar_arrows_page_days_weeks_months_and_years() {
        let mut app = with_keymap("km-cal", "apple");
        app.visible.set(Visible::CALENDAR, true);
        let d0 = app.calendar.selected();
        app.calendar_key(code(KeyCode::Right));
        assert_eq!(app.calendar.selected(), d0.tomorrow().unwrap());
        app.calendar_key(code(KeyCode::Left));
        assert_eq!(app.calendar.selected(), d0);
        app.calendar_key(code(KeyCode::Down));
        assert_eq!(
            app.calendar.selected(),
            d0.checked_add(jiff::Span::new().days(7)).unwrap()
        );
        app.calendar_key(code(KeyCode::Up));
        assert_eq!(app.calendar.selected(), d0);
        app.calendar_key(KeyEvent::new(KeyCode::Right, KeyModifiers::CONTROL));
        assert_eq!(
            app.calendar.selected(),
            d0.checked_add(jiff::Span::new().months(1)).unwrap()
        );
        app.calendar_key(KeyEvent::new(KeyCode::Left, KeyModifiers::CONTROL));
        assert_eq!(app.calendar.selected(), d0);
        app.calendar_key(KeyEvent::new(
            KeyCode::Right,
            KeyModifiers::CONTROL | KeyModifiers::SHIFT,
        ));
        assert_eq!(
            app.calendar.selected(),
            d0.checked_add(jiff::Span::new().years(1)).unwrap()
        );
        app.calendar_key(key('z')); // ignored
        assert!(app.visible.contains(Visible::CALENDAR));
        app.flags.insert(AppFlags::CALENDAR_DAILIES);
        app.calendar_key(code(KeyCode::Esc));
        assert!(!app.visible.contains(Visible::CALENDAR));
        assert!(!app.flags.contains(AppFlags::CALENDAR_DAILIES));
        app.visible.set(Visible::CALENDAR, true);
        app.calendar_key(key('q'));
        assert!(!app.visible.contains(Visible::CALENDAR));
    }

    #[test]
    fn calendar_enter_inserts_the_selected_date_at_the_cursor() {
        let mut app = with_keymap("km-cal-enter", "apple");
        buffer_with(&mut app, "", 0);
        app.visible.set(Visible::CALENDAR, true);
        app.calendar_key(code(KeyCode::Enter));
        assert!(!app.visible.contains(Visible::CALENDAR));
        let text = content(&mut app);
        let year = app.calendar.selected().year().to_string();
        assert!(text.contains(&year), "{text}");
    }

    #[test]
    fn the_mode_indicator_shows_each_pending_emacs_chord() {
        let mut app = with_keymap("km-indicator", "emacs");
        assert_eq!(app.mode_indicator(), None);
        for (chord, text) in [
            (EmacsChord::CtrlX, "C-x-"),
            (EmacsChord::CtrlCCtrlX, "C-c C-x-"),
            (EmacsChord::CtrlCPCM, "C-c p c m-"),
            (EmacsChord::CtrlCPC, "C-c p c-"),
            (EmacsChord::CtrlCP, "C-c p-"),
            (EmacsChord::CtrlC, "C-c-"),
        ] {
            app.emacs_chord = chord;
            assert_eq!(app.mode_indicator().as_deref(), Some(text));
        }
    }

    #[test]
    fn which_key_titles_the_pending_emacs_chord_with_its_bindings() {
        let mut app = with_keymap("km-whichkey", "emacs");
        assert!(app.which_key().is_none());
        for (chord, title) in [
            (EmacsChord::CtrlX, "C-x"),
            (EmacsChord::CtrlCCtrlX, "C-c C-x"),
            (EmacsChord::CtrlCPCM, "C-c p c m"),
            (EmacsChord::CtrlCPC, "C-c p c"),
            (EmacsChord::CtrlCP, "C-c p"),
            (EmacsChord::CtrlC, "C-c"),
        ] {
            app.emacs_chord = chord;
            let (got, rows) = app.which_key().expect("a hint for a pending chord");
            assert_eq!(got, title);
            assert!(!rows.is_empty(), "{title} lists its continuations");
        }
        app.emacs_chord = EmacsChord::CtrlCPC;
        let (_, rows) = app.which_key().unwrap();
        assert!(rows.contains(&("m".to_string(), "project.subproject.*".to_string())));
        // A non-chorded keymap shows nothing.
        let apple = with_keymap("km-whichkey-apple", "apple");
        assert!(apple.which_key().is_none());
    }

    #[test]
    fn a_non_character_key_ends_every_emacs_chord_with_a_no_chord_status() {
        let mut app = with_keymap("km-nochord", "emacs");
        for chord in [
            EmacsChord::CtrlX,
            EmacsChord::CtrlC,
            EmacsChord::CtrlCCtrlX,
            EmacsChord::CtrlCP,
            EmacsChord::CtrlCPC,
            EmacsChord::CtrlCPCM,
        ] {
            app.status.clear();
            app.emacs_chord = chord;
            app.on_key(code(KeyCode::F(5)));
            assert_eq!(app.emacs_chord, EmacsChord::None);
            assert_eq!(
                app.status,
                t!("status.emacs_no_chord").to_string(),
                "{chord:?}"
            );
        }
    }

    #[test]
    fn an_unbound_character_ends_an_emacs_chord_with_a_no_chord_status() {
        let mut app = with_keymap("km-unbound", "emacs");
        for chord in [
            EmacsChord::CtrlX,
            EmacsChord::CtrlC,
            EmacsChord::CtrlCCtrlX,
            EmacsChord::CtrlCP,
            EmacsChord::CtrlCPC,
            EmacsChord::CtrlCPCM,
        ] {
            app.status.clear();
            app.emacs_chord = chord;
            app.on_key(key('~'));
            assert_eq!(app.emacs_chord, EmacsChord::None);
            assert_eq!(
                app.status,
                t!("status.emacs_no_chord").to_string(),
                "{chord:?}"
            );
        }
    }

    #[test]
    fn emacs_chord_prefixes_walk_the_c_c_p_c_m_tree() {
        let mut app = with_keymap("km-prefix", "emacs");
        app.on_key(ctrl('c'));
        assert_eq!(app.emacs_chord, EmacsChord::CtrlC);
        app.on_key(key('p'));
        assert_eq!(app.emacs_chord, EmacsChord::CtrlCP);
        app.on_key(key('c'));
        assert_eq!(app.emacs_chord, EmacsChord::CtrlCPC);
        app.on_key(key('m'));
        assert_eq!(app.emacs_chord, EmacsChord::CtrlCPCM);
        app.on_key(key('~'));
        assert_eq!(app.emacs_chord, EmacsChord::None);
        app.on_key(ctrl('c'));
        app.on_key(ctrl('x'));
        assert_eq!(app.emacs_chord, EmacsChord::CtrlCCtrlX);
    }

    #[test]
    fn ctrl_u_arms_a_universal_argument_that_any_other_key_cancels() {
        let mut app = with_keymap("km-universal", "emacs");
        app.on_key(ctrl('u'));
        assert!(app.flags.contains(AppFlags::EMACS_UNIVERSAL));
        assert_eq!(app.status, t!("status.emacs_universal").to_string());
        app.on_key(key('a'));
        assert!(!app.flags.contains(AppFlags::EMACS_UNIVERSAL));
    }

    #[test]
    fn vim_command_line_edits_cancels_and_runs_commands() {
        let mut app = with_keymap("km-vimcmd", "vi");
        app.vim_cmd = Some(String::new());
        assert_eq!(app.mode_indicator().as_deref(), Some(":"));
        app.vim_cmd_key(key('q'));
        app.vim_cmd_key(key('!'));
        assert_eq!(app.vim_cmd.as_deref(), Some("q!"));
        assert_eq!(app.mode_indicator().as_deref(), Some(":q!"));
        app.vim_cmd_key(code(KeyCode::Tab)); // ignored
        app.vim_cmd_key(code(KeyCode::Backspace));
        app.vim_cmd_key(code(KeyCode::Backspace));
        assert_eq!(app.vim_cmd.as_deref(), Some(""));
        app.vim_cmd_key(code(KeyCode::Backspace));
        assert!(
            app.vim_cmd.is_none(),
            "backspacing past the colon closes it"
        );
        // Esc cancels.
        app.vim_cmd = Some("w".into());
        app.vim_cmd_key(code(KeyCode::Esc));
        assert!(app.vim_cmd.is_none());
        // Keys with no command line open do nothing.
        app.vim_cmd_key(key('x'));
        app.vim_cmd_key(code(KeyCode::Backspace));
        assert!(app.vim_cmd.is_none());
        // `:q!` closes the tab; `:qa!` force-quits the session.
        app.vim_cmd = Some(" q! ".into());
        app.vim_cmd_key(code(KeyCode::Enter));
        assert!(!app.flags.contains(AppFlags::SHOULD_QUIT));
        app.vim_cmd = Some(" qa! ".into());
        app.vim_cmd_key(code(KeyCode::Enter));
        assert!(app.flags.contains(AppFlags::SHOULD_QUIT));
    }

    #[test]
    fn vim_ex_commands_go_to_a_line_open_the_explorer_or_report_unknowns() {
        let mut app = with_keymap("km-vimex", "vi");
        buffer_with(&mut app, "a\nb\nc\nd\n", 0);
        app.run_vim_command("3");
        let cursor = app.editor.active_tab_mut().unwrap().editor.get_cursor();
        assert_eq!(cursor, 4, "line 3 starts after \"a\\nb\\n\"");
        app.visible.set(Visible::EXPLORER, false);
        app.run_vim_command("Ex");
        assert!(app.visible.contains(Visible::EXPLORER));
        assert_eq!(app.focus, Focus::Explorer);
        app.run_vim_command("");
        app.run_vim_command("frobnicate");
        assert_eq!(
            app.status,
            t!("status.vim_no_command", cmd = "frobnicate").to_string()
        );
        let file = app.root.join("opened.txt");
        std::fs::write(&file, "from disk").unwrap();
        app.run_vim_command("e opened.txt");
        assert_eq!(content(&mut app), "from disk");
        // `:wq` saves the file and closes the tab.
        app.run_vim_command("wq");
    }

    #[test]
    fn vim_pending_operators_complete_with_a_repeat_or_cancel() {
        let mut app = with_keymap("km-vimop", "vi");
        buffer_with(&mut app, "one\ntwo\n", 0);
        app.vim_normal_key(key('d'));
        assert_eq!(app.vim_pending, Some('d'));
        app.vim_normal_key(key('x')); // not a continuation: silently cancels
        assert_eq!(app.vim_pending, None);
        assert_eq!(content(&mut app), "one\ntwo\n");
        app.vim_normal_key(key('d'));
        app.vim_normal_key(key('d'));
        assert_eq!(app.vim_pending, None);
        assert_eq!(content(&mut app), "two\n");
        app.vim_normal_key(key('g'));
        assert_eq!(app.vim_pending, Some('g'));
        app.vim_normal_key(key('g'));
        assert_eq!(app.vim_pending, None);
    }

    #[test]
    fn paste_goes_to_the_editor_unless_read_only_or_an_overlay_wants_keys() {
        let mut app = with_keymap("km-paste", "apple");
        buffer_with(&mut app, "", 0);
        app.on_paste("");
        assert_eq!(content(&mut app), "");
        app.on_paste("hello\nworld");
        assert_eq!(content(&mut app), "hello\nworld");
        app.editor.active_tab_mut().unwrap().read_only = true;
        app.on_paste("more");
        assert_eq!(content(&mut app), "hello\nworld");
        assert_eq!(app.status, t!("status.read_only_blocked").to_string());
    }

    #[test]
    fn paste_into_a_prompt_replays_as_keystrokes_with_line_breaks_as_enter() {
        let mut app = with_keymap("km-paste-prompt", "apple");
        app.prompt = Some(crate::app::Prompt::new(
            crate::app::PromptKind::AiInstruction,
            "Title".into(),
        ));
        app.on_paste("abc");
        assert_eq!(app.prompt.as_ref().unwrap().input, "abc");
        app.on_paste("\td");
        assert!(app.prompt.is_some());
        // A CRLF is one Enter, which submits (closes) the prompt once.
        app.on_paste("\r\nxyz");
        assert!(app.prompt.is_none());
    }

    #[test]
    fn editing_keys_in_other_keymaps_reach_the_editor() {
        for keymap in [
            "vscode-windows",
            "intellij-macos",
            "sublime",
            "zed",
            "eclipse",
        ] {
            let mut app = with_keymap("km-others", keymap);
            buffer_with(&mut app, "x", 1);
            app.on_key(key('y'));
            assert_eq!(content(&mut app), "xy", "{keymap}");
            assert_eq!(app.mode_indicator(), None, "{keymap}");
        }
    }

    #[test]
    fn command_folds_into_control_only_on_macos() {
        let k = KeyEvent::new(
            KeyCode::Char('c'),
            KeyModifiers::SUPER | KeyModifiers::SHIFT,
        );
        let folded = App::command_as_control(k);
        #[cfg(target_os = "macos")]
        {
            assert!(folded.modifiers.contains(KeyModifiers::CONTROL));
            assert!(!folded.modifiers.contains(KeyModifiers::SUPER));
            assert!(folded.modifiers.contains(KeyModifiers::SHIFT));
        }
        #[cfg(not(target_os = "macos"))]
        assert_eq!(folded.modifiers, k.modifiers);
    }

    #[test]
    fn editor_motion_only_moves_when_the_editor_has_focus() {
        let mut app = with_keymap("km-motion", "apple");
        buffer_with(&mut app, "abc", 0);
        app.focus = Focus::Editor;
        app.editor_motion(KeyCode::Right);
        assert_eq!(app.editor.active_tab_mut().unwrap().editor.get_cursor(), 1);
        app.focus = Focus::Explorer;
        app.editor_motion(KeyCode::Right);
        assert_eq!(app.editor.active_tab_mut().unwrap().editor.get_cursor(), 1);
    }

    #[test]
    fn alt_arrows_move_lines_and_alt_shift_arrows_add_a_column_cursor() {
        let mut app = with_keymap("km-altarrows", "apple");
        buffer_with(&mut app, "one\ntwo\nthree\n", 4);
        app.on_key(KeyEvent::new(KeyCode::Up, KeyModifiers::ALT));
        assert_eq!(content(&mut app), "two\none\nthree\n");
        app.on_key(KeyEvent::new(KeyCode::Down, KeyModifiers::ALT));
        assert_eq!(content(&mut app), "one\ntwo\nthree\n");
        app.on_key(KeyEvent::new(
            KeyCode::Down,
            KeyModifiers::ALT | KeyModifiers::SHIFT,
        ));
        assert_eq!(app.editor.active_tab().unwrap().editor.caret_count(), 2);
        app.on_key(KeyEvent::new(
            KeyCode::Up,
            KeyModifiers::ALT | KeyModifiers::SHIFT,
        ));
        assert_eq!(
            content(&mut app),
            "one\ntwo\nthree\n",
            "selecting never edits"
        );
    }

    #[test]
    fn ctrl_shift_arrows_grow_and_shrink_the_structural_selection() {
        let mut app = with_keymap("km-selmore", "apple");
        buffer_with(&mut app, "foo(bar, baz)", 5);
        let ctrl_shift = KeyModifiers::CONTROL | KeyModifiers::SHIFT;
        app.on_key(KeyEvent::new(KeyCode::Right, ctrl_shift));
        let first = app
            .editor
            .active_tab_mut()
            .unwrap()
            .editor
            .get_selection_text();
        assert!(first.is_some(), "select_more selected something");
        app.on_key(KeyEvent::new(KeyCode::Right, ctrl_shift));
        let wider = app
            .editor
            .active_tab_mut()
            .unwrap()
            .editor
            .get_selection_text();
        assert!(wider.as_ref().unwrap().len() >= first.as_ref().unwrap().len());
        app.on_key(KeyEvent::new(KeyCode::Left, ctrl_shift));
        let back = app
            .editor
            .active_tab_mut()
            .unwrap()
            .editor
            .get_selection_text();
        assert!(back.as_ref().unwrap().len() < wider.as_ref().unwrap().len());
    }

    #[test]
    fn the_mode_indicator_names_every_modal_mode() {
        let mut app = with_keymap("km-modes", "vi");
        for (mode, text) in [
            (vix_modal::Mode::Insert, t!("status.vim_insert")),
            (vix_modal::Mode::Visual, t!("status.vim_visual")),
            (vix_modal::Mode::VisualLine, t!("status.vim_visual_line")),
            (vix_modal::Mode::Normal, t!("status.vim_normal")),
        ] {
            app.modal_mode = mode;
            assert_eq!(app.mode_indicator(), Some(text.to_string()));
        }
        app.vim_cmd = Some("wq".into());
        assert_eq!(app.mode_indicator(), Some(":wq".to_string()));
        let mut helix = with_keymap("km-helix", "helix");
        helix.modal_mode = vix_modal::Mode::Visual;
        assert_eq!(
            helix.mode_indicator(),
            Some(t!("status.helix_select").to_string())
        );
        helix.modal_mode = vix_modal::Mode::Normal;
        assert_eq!(
            helix.mode_indicator(),
            Some(t!("status.vim_normal").to_string())
        );
        assert_eq!(with_keymap("km-apple", "apple").mode_indicator(), None);
    }

    #[test]
    fn vim_ex_commands_save_quit_navigate_and_report_unknown_ones() {
        let mut app = with_keymap("km-ex", "vi");
        buffer_with(&mut app, "a\nb\nc\nd\n", 0);
        app.run_vim_command("3");
        assert_eq!(app.editor.cursor_line(), 2, ":N goes to line N");
        app.run_vim_command("");
        app.run_vim_command("bogus");
        assert_eq!(
            app.status,
            t!("status.vim_no_command", cmd = "bogus").to_string()
        );
        app.run_vim_command("Ex");
        assert_eq!(app.focus, Focus::Explorer);
        assert!(app.visible.contains(Visible::EXPLORER));
        app.run_vim_command("q!");
        assert!(!app.flags.contains(AppFlags::SHOULD_QUIT));
        app.run_vim_command("qa!");
        assert!(app.flags.contains(AppFlags::SHOULD_QUIT));
        // `:e path` opens that file, relative to the workspace.
        let dir = temp("km-ex-open");
        std::fs::write(dir.join("opened.txt"), "contents\n").unwrap();
        let mut app = app_with(&dir, {
            let mut s = crate::settings::Settings::default();
            s.keymap = "vi".into();
            s
        });
        app.run_vim_command("e opened.txt");
        assert_eq!(content(&mut app), "contents\n");
    }

    /// Type `:` + `line` + Enter into the Vi command line.
    fn type_ex(app: &mut App, line: &str) {
        app.on_key(key(':'));
        for c in line.chars() {
            app.on_key(key(c));
        }
        app.on_key(code(KeyCode::Enter));
    }

    /// Trailing blanks reach the Ex command (an unterminated `:s`
    /// replacement keeps them, as in Vim); leading blanks and colons are
    /// ignored, and a plain command with a trailing blank still runs (T847).
    #[test]
    fn the_command_line_keeps_trailing_blanks_and_ignores_leading_ones() {
        let mut app = with_keymap("km-ex-blanks", "vi");
        app.modal_mode = vix_modal::Mode::Normal;
        buffer_with(&mut app, "abc\nd\ne\n", 0);
        type_ex(&mut app, "s/b/X  ");
        assert_eq!(content(&mut app), "aX  c\nd\ne\n");
        type_ex(&mut app, " ::s/X/Y");
        assert_eq!(content(&mut app), "aY  c\nd\ne\n");
        type_ex(&mut app, "3 ");
        assert_eq!(app.editor.cursor_line(), 2, "`:3 ` still goes to line 3");
        type_ex(&mut app, "Ex ");
        assert_eq!(app.focus, Focus::Explorer);
        type_ex(&mut app, "qa! ");
        assert!(app.flags.contains(AppFlags::SHOULD_QUIT));
    }

    #[test]
    fn colon_opens_the_vim_command_line_from_any_pane_and_enter_runs_it() {
        let mut app = with_keymap("km-colon", "vi");
        app.modal_mode = vix_modal::Mode::Normal;
        buffer_with(&mut app, "a\nb\nc\n", 0);
        app.on_key(key(':'));
        assert_eq!(app.vim_cmd.as_deref(), Some(""));
        app.on_key(key('2'));
        app.on_key(code(KeyCode::Enter));
        assert!(app.vim_cmd.is_none());
        assert_eq!(app.editor.cursor_line(), 1);
        // Outside the editor, other Normal-mode keys are left to the pane.
        app.focus = Focus::Explorer;
        assert!(!app.vim_key(key('j')) || app.focus == Focus::Explorer);
    }

    #[test]
    fn spacemacs_leader_sequences_run_wait_or_abort() {
        let mut app = with_keymap("km-spacemacs", "spacemacs");
        app.modal_mode = vix_modal::Mode::Normal;
        buffer_with(&mut app, "text", 0);
        app.focus = Focus::Editor;
        app.on_key(key(' '));
        assert_eq!(app.spacemacs_leader.as_deref(), Some(""));
        app.on_key(code(KeyCode::Esc));
        assert!(app.spacemacs_leader.is_none(), "Esc abandons the leader");
        app.on_key(key(' '));
        app.on_key(code(KeyCode::Tab)); // not a character: ignored, still waiting
        assert!(app.spacemacs_leader.is_some());
        app.on_key(key('~')); // no such leader sequence
        assert!(app.spacemacs_leader.is_none());
        assert_eq!(
            app.status,
            t!("status.spacemacs_no_leader", seq = "~").to_string()
        );
        // `:` opens the shared command line, and a pane other than the editor
        // keeps its own keys.
        app.on_key(key(':'));
        assert_eq!(app.vim_cmd.as_deref(), Some(""));
        app.on_key(code(KeyCode::Esc));
        app.vim_cmd = None;
        app.focus = Focus::Explorer;
        assert!(!app.spacemacs_key(key('j')));
    }

    #[test]
    fn emacs_org_chords_run_table_commands() {
        let mut app = with_keymap("km-cc", "emacs");
        buffer_with(&mut app, "| a | b |\n| 1 | 2 |\n", 2);
        // `C-c RET` adds a horizontal line and moves on.
        assert!(app.emacs_c_chord_key(code(KeyCode::Enter)));
        // A key that is not a character is no chord.
        assert!(app.emacs_c_chord_key(code(KeyCode::F(5))));
        assert_eq!(app.status, t!("status.emacs_no_chord").to_string());
        // `C-c C-x` opens the third-key family, `C-c p` the project family.
        assert!(app.emacs_c_chord_key(ctrl('x')));
        assert_eq!(app.emacs_chord, EmacsChord::CtrlCCtrlX);
        assert!(app.emacs_c_chord_key(key('p')));
        assert_eq!(app.emacs_chord, EmacsChord::CtrlCP);
        // Unknown second keys report instead of acting.
        app.emacs_chord = EmacsChord::None;
        assert!(app.emacs_c_chord_key(key('~')));
        assert_eq!(app.status, t!("status.emacs_no_chord").to_string());
        // `C-u C-c C-c` force-recalculates the table; `C-u C-c C-t` closes with a note.
        app.flags.insert(AppFlags::EMACS_UNIVERSAL);
        assert!(app.emacs_c_chord_key(ctrl('c')));
        assert!(
            !app.flags.contains(AppFlags::EMACS_UNIVERSAL),
            "the prefix is consumed"
        );
        app.flags.insert(AppFlags::EMACS_UNIVERSAL);
        assert!(app.emacs_c_chord_key(ctrl('t')));
    }

    #[test]
    fn the_org_table_rectangle_chords_only_apply_inside_a_table() {
        let mut app = with_keymap("km-cx", "emacs");
        let dir = temp("km-cx-org");
        let file = dir.join("t.org");
        std::fs::write(&file, "| a | b |\n| 1 | 2 |\n\ntext\n").unwrap();
        app.open_path(&file, false);
        app.editor.active_tab_mut().unwrap().editor.set_cursor(2);
        assert!(app.org_table_active_at_cursor());
        for k in [
            KeyEvent::new(KeyCode::Char('w'), KeyModifiers::ALT),
            KeyEvent::new(KeyCode::Char('w'), KeyModifiers::CONTROL),
            KeyEvent::new(KeyCode::Char('y'), KeyModifiers::CONTROL),
        ] {
            assert!(app.emacs_c_x_chord_key(k), "{k:?} is a table chord");
        }
        // An unrelated key inside a table falls through to the general lookup.
        assert!(app.emacs_c_x_chord_key(key('~')));
    }

    #[test]
    fn k4_keymap_edge_branches() {
        // Apple Ctrl+Alt+R (edit.query_replace)
        let mut app = with_keymap("km-k4", "apple");
        buffer_with(&mut app, "hello world", 0);
        assert!(app.apple_ctrl_key(KeyEvent::new(
            KeyCode::Char('r'),
            KeyModifiers::CONTROL | KeyModifiers::ALT,
        )));

        // global_shared_key: Ctrl+Shift+Enter (jupyter.run) & Alt+n (search.next_selection)
        app.focus = Focus::Editor;
        let _ = app.global_shared_key(KeyEvent::new(
            KeyCode::Enter,
            KeyModifiers::CONTROL | KeyModifiers::SHIFT,
        ));
        assert!(app.global_shared_key(KeyEvent::new(KeyCode::Char('n'), KeyModifiers::ALT)));

        // table_ctrl_key: non-alphanumeric Alt key that is not bound in table
        let mut vs = with_keymap("km-k4-vs", "vscode-mac");
        assert!(!vs.table_ctrl_key(
            "vscode-mac",
            KeyEvent::new(KeyCode::Char(']'), KeyModifiers::ALT),
        ));

        // dialog_key when dialog is None (hits false branch of dialog.as_mut())
        vs.dialog = None;
        vs.dialog_key(key('x'));

        // Focus::Debug ignores unhandled chord in dispatch_focused (L351)
        vs.focus = Focus::Debug;
        vs.on_key(KeyEvent::new(KeyCode::Char('z'), KeyModifiers::NONE));

        // vi_redo_key with modal_engine disabled falls back to edit.redo
        let mut vi_app = with_keymap("km-k4-vi", "vi");
        vi_app.settings.subsystems.modal_engine = false;
        vi_app.focus = Focus::Editor;
        assert!(vi_app.vi_redo_key(ctrl('r')));

        // modified_char_types_itself with plain char (neither ctrl nor alt)
        assert!(!App::modified_char_types_itself(&key('a')));

        // run_vim_command("e") opens file prompt
        vi_app.run_vim_command("e");
    }
}

#[cfg(test)]
#[path = "keymap_tests_r4.rs"]
mod tests_r4;
