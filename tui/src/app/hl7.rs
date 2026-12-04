//! Tools → HL7 View / HL7 Send: the structured view of the active HL7 v2
//! message, and an MLLP sender whose acknowledgement opens in a read-only tab.
//!
//! The parser, view model and framing live in `vix-hl7`; this module is the
//! App glue. Sending is an outward network action: it is gated by the `http`
//! capability, goes only to a `host:port` the user types, runs on a
//! background thread (a channel polled each event-loop tick, like the HTTP
//! client), and keeps nothing -- message text and replies are never logged or
//! written to disk, and the last endpoint is remembered in memory only. An
//! `mllps://host:port` target goes inside TLS (T810) with the material the
//! `[hl7]` settings table names; `hl7.require_tls` keeps plaintext on
//! loopback (the local end of a managed tunnel).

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
use vix_input::{KeyCode, KeyEvent, MouseButton, MouseEvent, MouseEventKind};

use super::{App, Focus, rect_contains};

/// An in-flight HL7 send.
#[cfg(feature = "http")]
pub(super) struct Hl7Pending {
    /// The `host:port` shown to the user.
    endpoint: String,
    /// `MSH-10` of the outbound message; the reply's `MSA-2` must equal it.
    control_id: Option<String>,
    /// The background thread's outcome: the reply and, for a TLS target,
    /// what was learned about the session.
    rx: std::sync::mpsc::Receiver<Hl7Outcome>,
}

/// What a background HL7 send hands back.
#[cfg(feature = "http")]
type Hl7Outcome =
    Result<(Vec<u8>, Option<crate::hl7::tls::TlsSession>), crate::hl7::net::SendError>;

impl App {
    /// Dispatch the HL7 actions. Returns `true` if handled.
    pub(super) fn run_hl7_action(&mut self, action: &str) -> bool {
        match action {
            "tools.hl7_view" => self.open_hl7_view(),
            #[cfg(feature = "http")]
            "tools.hl7_send" => self.begin_hl7_send(),
            _ => return false,
        }
        true
    }

    // ----- View -----------------------------------------------------------

    /// Parse the active buffer and open the numbered segment/field view on it.
    fn open_hl7_view(&mut self) {
        let Some(text) = self.editor.active_tab().map(crate::editor::Tab::text) else {
            return;
        };
        let msg = crate::hl7::Message::parse(&text);
        if !msg.has_msh() {
            self.status = t!("status.hl7_no_message").to_string();
            return;
        }
        self.hl7_panel = Some(crate::hl7::Panel::open(&msg, self.editor.cursor_line()));
    }

    /// Handle a key in the HL7 segment panel: move/page, filter-by-typing (Backspace edits the
    /// filter), Enter jumps the editor to the segment's line, Esc closes.
    pub(super) fn hl7_key(&mut self, key: KeyEvent) {
        let page = (usize::from(self.layout.hl7_panel.height)).max(1);
        let Some(p) = self.hl7_panel.as_mut() else {
            return;
        };
        match key.code {
            KeyCode::Up => p.up(),
            KeyCode::Down => p.down(),
            KeyCode::PageUp => p.page_up(page),
            KeyCode::PageDown => p.page_down(page),
            KeyCode::Backspace => p.backspace(),
            KeyCode::Char(c) => p.push(c),
            KeyCode::Enter => self.jump_to_hl7_row(),
            KeyCode::Esc => self.hl7_panel = None,
            _ => {}
        }
    }

    /// Handle a mouse event in the HL7 panel: a left click on a row selects it and jumps to its
    /// location.
    pub(super) fn hl7_mouse(&mut self, mouse: MouseEvent) {
        if !matches!(mouse.kind, MouseEventKind::Down(MouseButton::Left)) {
            return;
        }
        let rect = self.layout.hl7_panel;
        if !rect_contains(rect, mouse.column, mouse.row) {
            return;
        }
        let Some(p) = self.hl7_panel.as_mut() else {
            return;
        };
        let idx = p.scroll.plus(usize::from(mouse.row.minus(rect.y)));
        if p.select_index(idx) {
            self.jump_to_hl7_row();
        }
    }

    /// Close the view and move the cursor to the highlighted segment/field.
    fn jump_to_hl7_row(&mut self) {
        let Some((line, col)) = self
            .hl7_panel
            .as_ref()
            .and_then(crate::hl7::Panel::selected_row)
            .map(|r| (r.line, r.col))
        else {
            return;
        };
        self.hl7_panel = None;
        let area = self.layout.editor;
        self.editor.goto(line.plus(1), Some(col.plus(1)), area);
        self.focus = Focus::Editor;
    }
}

#[cfg(feature = "http")]
impl App {
    // ----- Send -----------------------------------------------------------

    /// Ask for the `host:port` to send the active message to.
    fn begin_hl7_send(&mut self) {
        if self.hl7_rx.is_some() {
            self.status = t!("status.hl7_busy").to_string();
            return;
        }
        let Some(text) = self.editor.active_tab().map(crate::editor::Tab::text) else {
            return;
        };
        if !crate::hl7::Message::parse(&text).has_msh() {
            self.status = t!("status.hl7_no_message").to_string();
            return;
        }
        self.prompt = Some(
            super::Prompt::new(
                super::PromptKind::Hl7Send,
                t!("prompt.hl7_send").to_string(),
            )
            .with_input(self.hl7_endpoint.clone()),
        );
    }

    /// The prompt's accept handler: validate the endpoint (the port is
    /// required) and start the send on a background thread.
    pub(super) fn accept_hl7_send(&mut self, input: &str) {
        let Ok(target) = crate::hl7::tls::Target::parse(input) else {
            self.status = t!("status.hl7_bad_endpoint").to_string();
            return;
        };
        let Some(text) = self.editor.active_tab().map(crate::editor::Tab::text) else {
            return;
        };
        if !crate::hl7::Message::parse(&text).has_msh() {
            self.status = t!("status.hl7_no_message").to_string();
            return;
        }
        self.hl7_endpoint = target.to_string();
        // The approved route (T810): with `hl7.require_tls`, plaintext stays
        // on this machine (a tunnel's local end); anything else needs TLS.
        if !target.tls && self.settings.hl7.require_tls && !target.is_loopback() {
            self.status = t!("status.hl7_tls_required", endpoint = target.to_string()).to_string();
            return;
        }
        let policy = if target.tls {
            match self.hl7_tls_policy() {
                Ok(policy) => Some(policy),
                Err(why) => {
                    self.status = why;
                    return;
                }
            }
        } else {
            None
        };
        // Encode in the set MSH-18 declares; never guess (T809).
        let payload = match crate::hl7::encode_message(&text) {
            Ok(p) => p,
            Err(e) => {
                self.refuse_hl7_encoding(&e);
                return;
            }
        };
        self.status = t!("status.hl7_sending", endpoint = target.to_string()).to_string();
        let control_id = crate::hl7::control_id_of(&crate::hl7::Message::parse(&text));
        let (tx, rx) = std::sync::mpsc::channel();
        let ep = target.endpoint.clone();
        let opts = self.hl7_send_options;
        std::thread::spawn(move || {
            let outcome = match &policy {
                Some(policy) => crate::hl7::tls::send_tls(&ep, &payload, &opts, policy)
                    .map(|(reply, session)| (reply, Some(session))),
                None => crate::hl7::net::send(&ep, &payload, &opts).map(|reply| (reply, None)),
            };
            let _ = tx.send(outcome);
        });
        self.hl7_rx = Some(Hl7Pending {
            endpoint: target.to_string(),
            control_id,
            rx,
        });
    }

    /// Build the TLS policy from the `[hl7]` settings: read each named PEM
    /// file (`~/` from the home directory, a relative path from the
    /// workspace root). On failure, the translated reason for the status
    /// line; nothing is sent.
    fn hl7_tls_policy(&self) -> Result<crate::hl7::tls::TlsPolicy, String> {
        use crate::hl7::tls::{TlsMaterial, TlsPolicy, TlsSetupError};
        let hl7 = &self.settings.hl7;
        let read = |setting: &str, value: &str| -> Result<Option<Vec<u8>>, String> {
            let value = value.trim();
            if value.is_empty() {
                return Ok(None);
            }
            let path = hl7_setting_path(&self.root, value);
            std::fs::read(&path).map(Some).map_err(|_| {
                t!(
                    "status.hl7_tls_unreadable",
                    setting = setting,
                    path = path.display().to_string()
                )
                .to_string()
            })
        };
        let mut material = TlsMaterial::new();
        material.ca_pem = read("hl7.tls_ca_file", &hl7.tls_ca_file)?;
        material.client_cert_pem = read("hl7.tls_client_cert", &hl7.tls_client_cert)?;
        material.client_key_pem = read("hl7.tls_client_key", &hl7.tls_client_key)?;
        let pin = hl7.tls_pin_sha256.trim();
        if !pin.is_empty() {
            material = material.with_pin_sha256(pin);
        }
        TlsPolicy::new(&material).map_err(|e| {
            let unusable = |setting: &str| t!("status.hl7_tls_unusable", setting = setting);
            match e {
                TlsSetupError::Ca => unusable("hl7.tls_ca_file"),
                TlsSetupError::ClientCert => unusable("hl7.tls_client_cert"),
                TlsSetupError::ClientKey => unusable("hl7.tls_client_key"),
                TlsSetupError::Pin => unusable("hl7.tls_pin_sha256"),
                TlsSetupError::ClientIncomplete => t!("status.hl7_tls_client_incomplete"),
                _ => t!("status.hl7_tls_client_mismatch"),
            }
            .to_string()
        })
    }

    /// Say why the active message cannot be put into bytes, and nothing is
    /// sent. An unencodable character also moves the cursor onto it.
    fn refuse_hl7_encoding(&mut self, e: &crate::hl7::WireError) {
        let supported = crate::hl7::charset::SUPPORTED
            .iter()
            .map(|c| c.hl7_name())
            .collect::<Vec<_>>()
            .join(", ");
        match e {
            crate::hl7::WireError::Unencodable(u) => {
                let area = self.layout.editor;
                self.editor
                    .goto(u.line.plus(1), Some(u.column.plus(1)), area);
                self.status = t!(
                    "status.hl7_charset_unencodable",
                    line = u.line.plus(1),
                    column = u.column.plus(1),
                    charset = u.charset.hl7_name()
                )
                .to_string();
            }
            crate::hl7::WireError::Unsupported(name) => {
                self.status = t!(
                    "status.hl7_charset_unsupported",
                    charset = name.as_str(),
                    supported = supported
                )
                .to_string();
            }
            _ => {
                self.status = t!(
                    "status.hl7_charset_unsupported",
                    charset = "?",
                    supported = supported
                )
                .to_string();
            }
        }
    }

    /// Whether an HL7 send is in flight (keeps the event loop polling fast).
    #[must_use]
    pub fn hl7_running(&self) -> bool {
        self.hl7_rx.is_some()
    }

    /// Drain a finished HL7 send: the reply opens in a read-only tab. Called
    /// each event-loop iteration; cheap when none is running.
    pub fn poll_hl7(&mut self) {
        let Some(pending) = self.hl7_rx.as_ref() else {
            return;
        };
        let outcome = match pending.rx.try_recv() {
            Ok(r) => r,
            Err(std::sync::mpsc::TryRecvError::Empty) => return,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                Err(crate::hl7::net::SendError::Closed)
            }
        };
        let endpoint = pending.endpoint.clone();
        let control_id = pending.control_id.clone();
        self.hl7_rx = None;
        match outcome {
            Ok((bytes, session)) => {
                self.show_hl7_reply(&endpoint, control_id.as_deref(), &bytes, session.as_ref());
            }
            Err(e) => {
                let why = match e.code() {
                    "resolve" => t!("msg.hl7_err_resolve"),
                    "connect" => t!("msg.hl7_err_connect"),
                    "timeout" => t!("msg.hl7_err_timeout"),
                    "closed" => t!("msg.hl7_err_closed"),
                    "framing" => t!("msg.hl7_err_framing"),
                    "tls_certificate" => t!("msg.hl7_err_tls_certificate"),
                    "tls_refused" => t!("msg.hl7_err_tls_refused"),
                    "tls_handshake" => t!("msg.hl7_err_tls_handshake"),
                    "tls_pin" => t!("msg.hl7_err_tls_pin"),
                    "tls_server_name" => t!("msg.hl7_err_tls_server_name"),
                    _ => t!("msg.hl7_err_io"),
                };
                self.messages
                    .error(t!("msg.hl7_error", error = why).to_string());
            }
        }
    }

    /// Open the reply as a read-only tab: an acknowledgement summary line,
    /// the outcome lines (whether `MSA-2` names the message sent, then the
    /// commit and application stages each on its own line, T808), the
    /// character set it was read in, the numbered field view of the
    /// reply, and its original bytes as a hex dump (T809). The transport
    /// lines (T810) say whether it travelled in plaintext or inside TLS, and
    /// how the peer was identified.
    fn show_hl7_reply(
        &mut self,
        endpoint: &str,
        sent_id: Option<&str>,
        bytes: &[u8],
        session: Option<&crate::hl7::tls::TlsSession>,
    ) {
        let reply = crate::hl7::decode_message(bytes);
        let msg = crate::hl7::Message::parse(&reply.decoded.text);
        let ack = crate::hl7::Ack::from_message(&msg);
        let summary = match &ack {
            Some(a) => t!(
                "ui.hl7_ack_summary",
                code = a.code_text.as_str(),
                id = a.control_id.as_str()
            )
            .to_string(),
            None => t!("ui.hl7_ack_none").to_string(),
        };
        let outcome = ack
            .as_ref()
            .map_or_else(String::new, |a| hl7_outcome_lines(a, sent_id));
        let charset = hl7_charset_line(&reply);
        let transport = hl7_transport_lines(session);
        if let crate::hl7::Declared::Unsupported(name) = &reply.declared {
            self.messages
                .warn(t!("msg.hl7_reply_charset_unsupported", charset = name.as_str()).to_string());
        }
        let content = format!(
            "{summary}\n{outcome}{charset}\n{transport}\n\n{}\n\n{}\n{}",
            crate::hl7::pretty(&msg),
            t!("ui.hl7_reply_bytes", count = bytes.len()),
            crate::hl7::hex_dump(bytes)
        );
        let title = t!("ui.hl7_ack_title", endpoint = endpoint).to_string();
        self.open_readonly_text_tab(&title, &content);
        self.status = match ack {
            // A reply that does not name the message we sent is never success.
            Some(a) if a.correlation(sent_id) == crate::hl7::Correlation::Missing => t!(
                "status.hl7_reply_unnamed",
                expected = sent_id.unwrap_or("-")
            )
            .to_string(),
            Some(a) if !a.acknowledges(sent_id.unwrap_or_default()) => t!(
                "status.hl7_reply_mismatch",
                expected = sent_id.unwrap_or("-"),
                got = a.control_id.as_str()
            )
            .to_string(),
            Some(a) if a.code.is_commit_stage() && a.code.is_accept() => {
                t!("status.hl7_reply_commit", code = a.code_text).to_string()
            }
            Some(a) if a.code.is_accept() => {
                t!("status.hl7_reply_accept", code = a.code_text).to_string()
            }
            Some(a) if a.code.is_nak() => {
                t!("status.hl7_reply_nak", code = a.code_text).to_string()
            }
            Some(a) => t!("status.hl7_reply_other", code = a.code_text).to_string(),
            None => t!("ui.hl7_ack_none").to_string(),
        };
    }
}

/// The reply tab's outcome lines, each ending in a newline: whether `MSA-2`
/// names the message sent, then the commit stage and the application stage
/// labelled separately (T808), so a commit-only `CA` never reads as the
/// application having accepted the message.
#[cfg(feature = "http")]
fn hl7_outcome_lines(ack: &crate::hl7::Ack, sent_id: Option<&str>) -> String {
    use crate::hl7::{Correlation, StageOutcome};
    let expected = sent_id.unwrap_or("-");
    let got = ack.control_id.trim();
    let id = match ack.correlation(sent_id) {
        Correlation::Matches => t!("ui.hl7_ack_id_match", id = got),
        Correlation::Missing => t!("ui.hl7_ack_id_missing", expected = expected),
        Correlation::Differs => t!("ui.hl7_ack_id_differs", got = got, expected = expected),
        _ => t!("ui.hl7_ack_id_unchecked", got = got),
    };
    let stage = |s: StageOutcome, not_reported: &str| match s {
        StageOutcome::Accepted => t!("ui.hl7_stage_accepted").to_string(),
        StageOutcome::Error => t!("ui.hl7_stage_error").to_string(),
        StageOutcome::Rejected => t!("ui.hl7_stage_rejected").to_string(),
        StageOutcome::NotReported => not_reported.to_string(),
        _ => t!("ui.hl7_stage_unrecognized").to_string(),
    };
    let commit = stage(
        ack.code.commit_outcome(),
        &t!("ui.hl7_stage_commit_not_reported"),
    );
    let application = stage(
        ack.code.application_outcome(),
        &t!("ui.hl7_stage_application_not_reported"),
    );
    format!(
        "{id}\n{}\n{}\n",
        t!("ui.hl7_ack_commit", outcome = commit),
        t!("ui.hl7_ack_application", outcome = application)
    )
}

/// The reply tab's transport lines (T810): plaintext, or the TLS version,
/// cipher suite and server certificate fingerprint, then how the peer was
/// identified (which trust anchors, the pin, the client certificate).
#[cfg(feature = "http")]
fn hl7_transport_lines(session: Option<&crate::hl7::tls::TlsSession>) -> String {
    let Some(s) = session else {
        return t!("ui.hl7_transport_plain").to_string();
    };
    let trust = if s.private_ca {
        t!("ui.hl7_tls_trust_ca")
    } else {
        t!("ui.hl7_tls_trust_web")
    };
    let pin = if s.pinned {
        t!("ui.hl7_tls_pin_matched")
    } else {
        t!("ui.hl7_tls_pin_none")
    };
    let client = if s.client_certificate {
        t!("ui.hl7_tls_client_sent")
    } else {
        t!("ui.hl7_tls_client_none")
    };
    format!(
        "{}\n{}",
        t!(
            "ui.hl7_transport_tls",
            protocol = format!("{}, {}", s.protocol, s.key_exchange),
            cipher = s.cipher_suite.as_str(),
            sha256 = s.peer_sha256.as_str()
        ),
        t!("ui.hl7_tls_peer", trust = trust, pin = pin, client = client)
    )
}

/// A path from the `[hl7]` settings: `~/` from the home directory, an
/// absolute path as itself, anything else from the workspace root.
#[cfg(feature = "http")]
fn hl7_setting_path(root: &std::path::Path, value: &str) -> std::path::PathBuf {
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" });
    if let Some(rest) = value
        .strip_prefix("~/")
        .or_else(|| value.strip_prefix("~\\"))
        && let Some(home) = home
    {
        return std::path::PathBuf::from(home).join(rest);
    }
    let path = std::path::Path::new(value);
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        root.join(path)
    }
}

/// The reply tab's character-set line: what `MSH-18` declared, how the
/// bytes were read, and how many could not be decoded.
#[cfg(feature = "http")]
fn hl7_charset_line(reply: &crate::hl7::Reply) -> String {
    let mut line = match &reply.declared {
        crate::hl7::Declared::Supported(cs) => {
            t!("ui.hl7_reply_charset", charset = cs.hl7_name()).to_string()
        }
        crate::hl7::Declared::Unsupported(name) => {
            t!("ui.hl7_reply_charset_unsupported", charset = name.as_str()).to_string()
        }
        _ => t!("ui.hl7_reply_charset_undeclared").to_string(),
    };
    if reply.decoded.replaced > 0 {
        line.push(' ');
        line.push_str(&t!("ui.hl7_reply_replaced", count = reply.decoded.replaced));
    }
    line
}

#[cfg(not(feature = "http"))]
impl App {
    /// Never running: this build has no HL7 sender.
    #[must_use]
    pub fn hl7_running(&self) -> bool {
        false
    }

    /// No reply to drain.
    pub fn poll_hl7(&mut self) {
        debug_assert!(self.layout.hl7_panel.width < u16::MAX);
    }
}

#[cfg(test)]
#[path = "tests_r3_hl7.rs"]
mod r3_tests;

#[cfg(test)]
mod l1_hl7_tests {
    use crate::app::cov4::{app_at, click, temp};

    #[test]
    fn l1_hl7_mouse_oob_and_empty_tab_edges() {
        let dir = temp("l1-hl7");
        let mut app = app_at(&dir);

        // jump_to_hl7_row when hl7_panel is None (L113): focus does not move.
        app.hl7_panel = None;
        app.focus = crate::app::Focus::Explorer;
        app.jump_to_hl7_row();
        assert_eq!(app.focus, crate::app::Focus::Explorer);

        // hl7_mouse clicking an out-of-bounds row (L102): the view stays open
        // with its selection unchanged.
        let msg = crate::hl7::Message::parse("MSH|^~\\&|A|B|C|D|2026||ADT|1|P|2.5\r");
        app.hl7_panel = Some(crate::hl7::Panel::open(&msg, 0));
        let selected = app
            .hl7_panel
            .as_ref()
            .and_then(|p| p.selected_row())
            .map(|r| (r.line, r.col));
        app.layout.hl7_panel = ratatui::layout::Rect::new(0, 0, 60, 40);
        app.hl7_mouse(click(2, 35));
        let panel = app.hl7_panel.as_ref().expect("view stays open");
        assert_eq!(panel.selected_row().map(|r| (r.line, r.col)), selected);
        assert_eq!(app.focus, crate::app::Focus::Explorer);

        // accept_hl7_send with no active tab (L156): nothing sent, nothing said.
        app.editor.tabs.clear();
        #[cfg(feature = "http")]
        {
            app.status = "before".into();
            app.accept_hl7_send("127.0.0.1:2575");
            assert_eq!(app.status, "before");
            assert!(!app.hl7_running());
        }

        let _ = std::fs::remove_dir_all(&dir);
    }
}
