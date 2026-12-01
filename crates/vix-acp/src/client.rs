//! The ACP session state machine. No IO: feed it the agent's messages, send
//! whatever it returns.
//!
//! The flow is `initialize` -> `session/new` (or `session/load` when resuming)
//! -> any number of `session/prompt` turns. Each call to [`Client::handle`]
//! returns a [`Step`]: [`Event`]s for the host UI plus JSON-RPC messages for
//! the host to write to the agent (see [`crate::process`]). Because the machine
//! does no IO it can be driven entirely by canned messages in tests.
//!
//! Security note: the client never touches the file system. Agent requests to
//! read or write files, and permission prompts, are surfaced as events that the
//! host answers after consulting [`crate::policy`]; unknown methods and
//! requests for a session other than ours are rejected here, before the host
//! sees them.
//!
//! Owning spec: `crates/vix-acp/spec/index.md`.

use std::collections::HashMap;

use serde_json::{Value, json};

use crate::wire::{self, Incoming, RpcError};

/// The ACP protocol version this client speaks.
pub const PROTOCOL_VERSION: u64 = 1;

/// The text of an absent optional text field of an agent message: the empty
/// string (ACP-F1).
const ABSENT_TEXT: &str = "";

/// What kind of grant a permission option is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OptionKind {
    /// Allow this one call.
    AllowOnce,
    /// Allow this and later calls.
    AllowAlways,
    /// Reject this one call.
    RejectOnce,
    /// Reject this and later calls.
    RejectAlways,
}

/// One choice offered with a permission request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PermOption {
    /// The id to answer with.
    pub id: String,
    /// The label the agent suggests.
    pub name: String,
    /// What choosing it means.
    pub kind: OptionKind,
}

/// One line of the agent's plan.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlanEntry {
    /// What the step is.
    pub content: String,
    /// `pending`, `in_progress` or `completed`.
    pub status: String,
}

/// How a terminal's command ended.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct TerminalExit {
    /// The exit code, when it exited normally.
    pub code: Option<u32>,
    /// The signal that ended it, when it was killed by one.
    pub signal: Option<String>,
}

impl TerminalExit {
    /// The ACP `TerminalExitStatus` object.
    #[must_use]
    pub fn to_json(&self) -> Value {
        json!({"exitCode": self.code, "signal": self.signal})
    }
}

/// Something the host should show or answer.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// The session exists; prompts are accepted.
    Ready {
        /// The agent's session id.
        session_id: String,
    },
    /// A chunk of the agent's reply.
    AgentText(String),
    /// A chunk of the agent's reasoning.
    Thought(String),
    /// A tool call started or changed.
    ToolCall {
        /// The agent's id for the call.
        id: String,
        /// Its title (may be empty on an update that did not change it).
        title: String,
        /// `pending`, `in_progress`, `completed` or `failed`; may be empty.
        status: String,
    },
    /// The agent's plan, replacing any earlier one.
    Plan(Vec<PlanEntry>),
    /// The agent asks permission; answer with [`Client::answer_permission`].
    Permission {
        /// The request id to answer.
        req_id: Value,
        /// What it wants to do.
        title: String,
        /// The choices.
        options: Vec<PermOption>,
    },
    /// The agent wants a file's text; answer with [`Client::answer_read`].
    ReadFile {
        /// The request id to answer.
        req_id: Value,
        /// The path it named (unchecked).
        path: String,
        /// First line to return (1-based), if limited.
        line: Option<u64>,
        /// Maximum number of lines, if limited.
        limit: Option<u64>,
    },
    /// The agent wants to write a file; answer with [`Client::answer_write`].
    WriteFile {
        /// The request id to answer.
        req_id: Value,
        /// The path it named (unchecked).
        path: String,
        /// The full new text.
        content: String,
    },
    /// The agent asks to run a command in a terminal; answer with
    /// [`Client::answer_terminal_created`] or [`Client::answer_denied`]. The
    /// host must ask the user first: nothing here is checked.
    TerminalCreate {
        /// The request id to answer.
        req_id: Value,
        /// The program to run (no shell is involved).
        command: String,
        /// Its arguments.
        args: Vec<String>,
        /// The working directory it named (unchecked), if any.
        cwd: Option<String>,
        /// Extra environment variables as `(name, value)`.
        env: Vec<(String, String)>,
        /// The most output bytes to keep, if it named a limit.
        output_limit: Option<u64>,
    },
    /// The agent wants a terminal's output so far.
    TerminalOutput {
        /// The request id to answer.
        req_id: Value,
        /// The terminal it named (unchecked).
        terminal_id: String,
    },
    /// The agent waits for a terminal to exit; the host answers when it does.
    TerminalWait {
        /// The request id to answer.
        req_id: Value,
        /// The terminal it named (unchecked).
        terminal_id: String,
    },
    /// The agent wants a terminal's command killed (the terminal stays).
    TerminalKill {
        /// The request id to answer.
        req_id: Value,
        /// The terminal it named (unchecked).
        terminal_id: String,
    },
    /// The agent is done with a terminal: kill it and forget it.
    TerminalRelease {
        /// The request id to answer.
        req_id: Value,
        /// The terminal it named (unchecked).
        terminal_id: String,
    },
    /// A prompt turn finished.
    TurnEnded {
        /// Why: `end_turn`, `cancelled`, `refusal`, ...
        stop_reason: String,
    },
    /// The agent reported an error or sent an unusable reply.
    Failed(String),
}

/// Where the conversation stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// `start` has not been called.
    Idle,
    /// `initialize` is in flight.
    Initializing,
    /// `session/new` is in flight.
    CreatingSession,
    /// A session exists and no turn is running.
    Ready,
    /// A prompt turn is running.
    Prompting,
}

/// Which of our outstanding requests a response id belongs to.
#[derive(Clone, Copy)]
enum Pending {
    /// The `initialize` handshake.
    Initialize,
    /// `session/new`.
    NewSession,
    /// `session/load` (resume); on error we fall back to `session/new`.
    LoadSession,
    /// A `session/prompt` turn.
    Prompt,
}

/// The ACP client state machine.
pub struct Client {
    /// Next JSON-RPC request id; ids are never reused within a client.
    next_id: u64,
    /// Where the conversation stands.
    phase: Phase,
    /// Requests awaiting a response, keyed by id.
    pending: HashMap<u64, Pending>,
    /// The active session id; set early on resume (see `on_response`).
    session_id: Option<String>,
    /// Workspace root sent as the session's `cwd`.
    cwd: String,
    /// A session to load instead of creating one (T635 resume).
    resume: Option<String>,
    /// Whether the session we are in was loaded rather than created.
    resumed: bool,
}

/// What [`Client::handle`] produced: events for the host, messages to send.
#[derive(Default, Debug)]
pub struct Step {
    /// For the host to show or answer.
    pub events: Vec<Event>,
    /// To write to the agent.
    pub out: Vec<Value>,
}

impl Client {
    /// A client whose session will be rooted at `cwd`.
    #[must_use]
    pub fn new(cwd: &str) -> Self {
        Self {
            next_id: 1,
            phase: Phase::Idle,
            pending: HashMap::new(),
            session_id: None,
            cwd: cwd.to_string(),
            resume: None,
            resumed: false,
        }
    }

    /// A client that tries to resume `session_id` (`session/load`) when the
    /// agent advertises `loadSession`, and otherwise (or if the agent
    /// refuses the id) starts a fresh session.
    #[must_use]
    pub fn resuming(cwd: &str, session_id: &str) -> Self {
        let mut c = Self::new(cwd);
        c.resume = Some(session_id.to_string());
        c
    }

    /// Whether the current session was loaded from an earlier one rather than
    /// created new. Meaningful once [`Event::Ready`] has been seen.
    #[must_use]
    pub fn resumed(&self) -> bool {
        self.resumed
    }

    /// The conversation phase.
    #[must_use]
    pub fn phase(&self) -> Phase {
        self.phase
    }

    /// The session id, once there is one.
    #[must_use]
    pub fn session_id(&self) -> Option<&str> {
        self.session_id.as_deref()
    }

    /// Allocate an id, remember what it is for, and build the request.
    fn send(&mut self, method: &str, params: &Value, kind: Pending) -> Value {
        let id = self.next_id;
        #[expect(
            clippy::arithmetic_side_effects,
            reason = "RCA-EXC-2: one id per request sent in one session, so a u64 cannot overflow"
        )]
        {
            self.next_id += 1;
        }
        self.pending.insert(id, kind);
        wire::request(id, method, params)
    }

    /// Begin: the `initialize` request to write first.
    ///
    /// Advertises the `fs` read/write capabilities and `terminal`. The terminal
    /// capability lets the agent *ask* to run a command; the host still asks
    /// the user before every one (see the crate spec). Returns nothing if
    /// already started.
    pub fn start(&mut self) -> Vec<Value> {
        if self.phase != Phase::Idle {
            return Vec::new();
        }
        self.phase = Phase::Initializing;
        let params = json!({
            "protocolVersion": PROTOCOL_VERSION,
            "clientCapabilities": {
                "fs": {"readTextFile": true, "writeTextFile": true},
                "terminal": true,
            },
        });
        vec![self.send("initialize", &params, Pending::Initialize)]
    }

    /// Send a prompt, or `None` unless a session is ready and idle.
    ///
    /// Moves the phase to [`Phase::Prompting`] until the matching response
    /// arrives as [`Event::TurnEnded`] (or [`Event::Failed`]).
    pub fn prompt(&mut self, text: &str) -> Option<Value> {
        if self.phase != Phase::Ready {
            return None;
        }
        let sid = self.session_id.clone()?;
        self.phase = Phase::Prompting;
        let params = json!({"sessionId": sid, "prompt": [{"type": "text", "text": text}]});
        Some(self.send("session/prompt", &params, Pending::Prompt))
    }

    /// Ask the agent to stop the running turn, or `None` if none is running.
    #[must_use]
    pub fn cancel(&self) -> Option<Value> {
        if self.phase != Phase::Prompting {
            return None;
        }
        let sid = self.session_id.as_deref()?;
        Some(wire::notification(
            "session/cancel",
            &json!({"sessionId": sid}),
        ))
    }

    /// Answer a [`Event::Permission`]: `Some(option_id)` selects it, `None`
    /// cancels. An id that was not offered is sent as `cancelled`.
    #[must_use]
    pub fn answer_permission(
        req_id: &Value,
        offered: &[PermOption],
        choice: Option<&str>,
    ) -> Value {
        let outcome = match choice.filter(|c| offered.iter().any(|o| o.id == *c)) {
            Some(id) => json!({"outcome": "selected", "optionId": id}),
            None => json!({"outcome": "cancelled"}),
        };
        wire::response(req_id, &json!({"outcome": outcome}))
    }

    /// Answer a [`Event::ReadFile`] with the text, or `Err(reason)`.
    #[must_use]
    pub fn answer_read(req_id: &Value, text: Result<&str, &str>) -> Value {
        match text {
            Ok(t) => wire::response(req_id, &json!({"content": t})),
            Err(e) => wire::error_response(req_id, -32602, e),
        }
    }

    /// Answer a [`Event::WriteFile`]: success, or `Err(reason)`.
    #[must_use]
    pub fn answer_write(req_id: &Value, result: Result<(), &str>) -> Value {
        match result {
            Ok(()) => wire::response(req_id, &Value::Null),
            Err(e) => wire::error_response(req_id, -32602, e),
        }
    }

    /// Answer a [`Event::TerminalCreate`] with the new terminal's id.
    #[must_use]
    pub fn answer_terminal_created(req_id: &Value, terminal_id: &str) -> Value {
        wire::response(req_id, &json!({"terminalId": terminal_id}))
    }

    /// Answer a [`Event::TerminalOutput`]: the output kept so far, whether the
    /// front of it was dropped for the byte limit, and the exit status once the
    /// command has ended.
    #[must_use]
    pub fn answer_terminal_output(
        req_id: &Value,
        output: &str,
        truncated: bool,
        exit: Option<&TerminalExit>,
    ) -> Value {
        let mut result = json!({"output": output, "truncated": truncated});
        if let Some(e) = exit {
            #[expect(
                clippy::indexing_slicing,
                reason = "RCA-EXC-2: result is the object literal built above; assigning to a key of an object inserts it"
            )]
            {
                result["exitStatus"] = e.to_json();
            }
        }
        wire::response(req_id, &result)
    }

    /// Answer a [`Event::TerminalWait`] once the command has exited.
    #[must_use]
    pub fn answer_terminal_exit(req_id: &Value, exit: &TerminalExit) -> Value {
        wire::response(req_id, &exit.to_json())
    }

    /// Answer a kill or release request: success with no payload.
    #[must_use]
    pub fn answer_unit(req_id: &Value) -> Value {
        wire::response(req_id, &Value::Null)
    }

    /// Refuse a request (a declined terminal, an unknown terminal id, a
    /// command that would not start).
    #[must_use]
    pub fn answer_denied(req_id: &Value, reason: &str) -> Value {
        wire::error_response(req_id, -32000, reason)
    }

    /// Feed one decoded message from the agent.
    ///
    /// Messages that are not JSON-RPC, responses to ids we never issued, and
    /// unknown notifications are ignored (an empty [`Step`]).
    pub fn handle(&mut self, msg: &Value) -> Step {
        let mut step = Step::default();
        match wire::parse_incoming(msg) {
            Some(Incoming::Response { id, result }) => self.on_response(id, result, &mut step),
            Some(Incoming::Notification { method, params }) => {
                if method == "session/update" {
                    self.on_update(&params, &mut step);
                }
            }
            Some(Incoming::Request { id, method, params }) => {
                self.on_request(&id, &method, &params, &mut step);
            }
            None => {}
        }
        step
    }

    /// Advance the state machine on a response to request `id`.
    fn on_response(&mut self, id: u64, result: Result<Value, RpcError>, step: &mut Step) {
        let Some(kind) = self.pending.remove(&id) else {
            return;
        };
        let value = match result {
            Ok(v) => v,
            // Any error to `session/load` (not just "not found") falls back to
            // a fresh session so a stale saved id never strands the user.
            Err(_) if matches!(kind, Pending::LoadSession) => {
                // The agent no longer knows that session: start a fresh one.
                self.session_id = None;
                self.resume = None;
                let params = json!({"cwd": self.cwd, "mcpServers": []});
                step.out
                    .push(self.send("session/new", &params, Pending::NewSession));
                return;
            }
            Err(e) => {
                // A failed prompt must free the turn, else the UI would wait
                // forever for a `TurnEnded` that will not come.
                if matches!(kind, Pending::Prompt) {
                    self.phase = Phase::Ready;
                }
                step.events.push(Event::Failed(e.message));
                return;
            }
        };
        match kind {
            Pending::Initialize => {
                self.phase = Phase::CreatingSession;
                let can_load = value
                    .pointer("/agentCapabilities/loadSession")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let params = json!({"cwd": self.cwd, "mcpServers": []});
                match self.resume.clone().filter(|_| can_load) {
                    Some(sid) => {
                        // Set before the reply: the agent replays history as
                        // `session/update`s first, and those carry this id.
                        self.session_id = Some(sid.clone());
                        let params = json!({
                            "sessionId": sid, "cwd": self.cwd, "mcpServers": []
                        });
                        step.out
                            .push(self.send("session/load", &params, Pending::LoadSession));
                    }
                    None => step
                        .out
                        .push(self.send("session/new", &params, Pending::NewSession)),
                }
            }
            Pending::LoadSession => {
                // The session id was already set when `session/load` was sent.
                self.resumed = true;
                self.phase = Phase::Ready;
                // The id was set when `session/load` was sent; without one there
                // is no session to report as ready.
                if let Some(session_id) = self.session_id.clone() {
                    step.events.push(Event::Ready { session_id });
                }
            }
            Pending::NewSession => {
                if let Some(sid) = value.get("sessionId").and_then(Value::as_str) {
                    self.session_id = Some(sid.to_string());
                    self.phase = Phase::Ready;
                    step.events.push(Event::Ready {
                        session_id: sid.to_string(),
                    });
                } else {
                    step.events
                        .push(Event::Failed("session/new returned no sessionId".into()));
                }
            }
            Pending::Prompt => {
                self.phase = Phase::Ready;
                let stop_reason = value
                    .get("stopReason")
                    .and_then(Value::as_str)
                    // ACP requires `stopReason`; tolerate an agent that omits it.
                    .unwrap_or("end_turn")
                    .to_string();
                step.events.push(Event::TurnEnded { stop_reason });
            }
        }
    }

    /// Whether `params.sessionId` names our session. Anything else (including
    /// no session yet) is untrusted and must not produce events.
    fn session_matches(&self, params: &Value) -> bool {
        match (
            &self.session_id,
            params.get("sessionId").and_then(Value::as_str),
        ) {
            (Some(ours), Some(theirs)) => ours == theirs,
            _ => false,
        }
    }

    /// Translate a `session/update` notification into an [`Event`].
    /// Unrecognised `sessionUpdate` kinds are skipped, so newer agents that add
    /// kinds do not break older clients.
    fn on_update(&self, params: &Value, step: &mut Step) {
        if !self.session_matches(params) {
            return;
        }
        let Some(update) = params.get("update") else {
            return;
        };
        let text = || {
            update
                .pointer("/content/text")
                .and_then(Value::as_str)
                .unwrap_or(ABSENT_TEXT)
                .to_string()
        };
        let field = |k: &str| {
            update
                .get(k)
                .and_then(Value::as_str)
                .unwrap_or(ABSENT_TEXT)
                .to_string()
        };
        match update.get("sessionUpdate").and_then(Value::as_str) {
            Some("agent_message_chunk") => step.events.push(Event::AgentText(text())),
            Some("agent_thought_chunk") => step.events.push(Event::Thought(text())),
            Some("tool_call" | "tool_call_update") => step.events.push(Event::ToolCall {
                id: field("toolCallId"),
                title: field("title"),
                status: field("status"),
            }),
            Some("plan") => {
                let entries = update
                    .get("entries")
                    .and_then(Value::as_array)
                    .map_or_default(|a| {
                        a.iter()
                            .map(|e| PlanEntry {
                                content: e
                                    .get("content")
                                    .and_then(Value::as_str)
                                    .unwrap_or(ABSENT_TEXT)
                                    .to_string(),
                                status: e
                                    .get("status")
                                    .and_then(Value::as_str)
                                    .unwrap_or("pending")
                                    .to_string(),
                            })
                            .collect()
                    });
                step.events.push(Event::Plan(entries));
            }
            _ => {}
        }
    }

    /// Handle a request from the agent. Unsupported methods get `-32601`,
    /// foreign sessions and malformed params `-32602`; valid ones become events
    /// the host must answer via the `answer_*` functions.
    fn on_request(&self, id: &Value, method: &str, params: &Value, step: &mut Step) {
        let known = matches!(
            method,
            "session/request_permission"
                | "fs/read_text_file"
                | "fs/write_text_file"
                | "terminal/create"
                | "terminal/output"
                | "terminal/wait_for_exit"
                | "terminal/kill"
                | "terminal/release"
        );
        if !known {
            step.out
                .push(wire::error_response(id, -32601, "method not found"));
            return;
        }
        if !self.session_matches(params) {
            step.out
                .push(wire::error_response(id, -32602, "unknown session"));
            return;
        }
        let s = |k: &str| params.get(k).and_then(Value::as_str).map(str::to_string);
        match method {
            "session/request_permission" => {
                step.events.push(Event::Permission {
                    req_id: id.clone(),
                    title: params
                        .pointer("/toolCall/title")
                        .and_then(Value::as_str)
                        .unwrap_or(ABSENT_TEXT)
                        .to_string(),
                    options: parse_options(params),
                });
            }
            "fs/read_text_file" => match s("path") {
                Some(path) => step.events.push(Event::ReadFile {
                    req_id: id.clone(),
                    path,
                    line: params.get("line").and_then(Value::as_u64),
                    limit: params.get("limit").and_then(Value::as_u64),
                }),
                None => step
                    .out
                    .push(wire::error_response(id, -32602, "missing path")),
            },
            "terminal/create" => match terminal_create(id, params) {
                Some(event) => step.events.push(event),
                None => step
                    .out
                    .push(wire::error_response(id, -32602, "missing command")),
            },
            "terminal/output" | "terminal/wait_for_exit" | "terminal/kill" | "terminal/release" => {
                match s("terminalId") {
                    Some(terminal_id) => {
                        let req_id = id.clone();
                        step.events.push(match method {
                            "terminal/output" => Event::TerminalOutput {
                                req_id,
                                terminal_id,
                            },
                            "terminal/wait_for_exit" => Event::TerminalWait {
                                req_id,
                                terminal_id,
                            },
                            "terminal/kill" => Event::TerminalKill {
                                req_id,
                                terminal_id,
                            },
                            _ => Event::TerminalRelease {
                                req_id,
                                terminal_id,
                            },
                        });
                    }
                    None => step
                        .out
                        .push(wire::error_response(id, -32602, "missing terminalId")),
                }
            }
            _ => match (s("path"), s("content")) {
                (Some(path), Some(content)) => step.events.push(Event::WriteFile {
                    req_id: id.clone(),
                    path,
                    content,
                }),
                _ => step
                    .out
                    .push(wire::error_response(id, -32602, "missing path or content")),
            },
        }
    }
}

/// Parse a `terminal/create` request, or `None` without a command.
fn terminal_create(id: &Value, params: &Value) -> Option<Event> {
    let command = params
        .get("command")
        .and_then(Value::as_str)
        .filter(|c| !c.trim().is_empty())?
        .to_string();
    let strings = |k: &str| -> Vec<String> {
        params.get(k).and_then(Value::as_array).map_or_default(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
    };
    let env = params
        .get("env")
        .and_then(Value::as_array)
        .map_or_default(|a| {
            a.iter()
                .filter_map(|e| {
                    Some((
                        e.get("name")?.as_str()?.to_string(),
                        e.get("value")?.as_str()?.to_string(),
                    ))
                })
                .collect()
        });
    Some(Event::TerminalCreate {
        req_id: id.clone(),
        command,
        args: strings("args"),
        cwd: params
            .get("cwd")
            .and_then(Value::as_str)
            .map(str::to_string),
        env,
        output_limit: params.get("outputByteLimit").and_then(Value::as_u64),
    })
}

/// Parse the `options` array of a permission request, dropping entries with an
/// unknown `kind` or missing `optionId` so the host never offers a choice it
/// cannot classify.
fn parse_options(params: &Value) -> Vec<PermOption> {
    params
        .get("options")
        .and_then(Value::as_array)
        .map_or_default(|a| {
            a.iter()
                .filter_map(|o| {
                    let kind = match o.get("kind").and_then(Value::as_str)? {
                        "allow_once" => OptionKind::AllowOnce,
                        "allow_always" => OptionKind::AllowAlways,
                        "reject_once" => OptionKind::RejectOnce,
                        "reject_always" => OptionKind::RejectAlways,
                        _ => return None,
                    };
                    Some(PermOption {
                        id: o.get("optionId").and_then(Value::as_str)?.to_string(),
                        name: o
                            .get("name")
                            .and_then(Value::as_str)
                            .unwrap_or(ABSENT_TEXT)
                            .to_string(),
                        kind,
                    })
                })
                .collect()
        })
}

/// Apply ACP's `line`/`limit` (1-based first line, max line count) to `text`.
///
/// Lines keep their terminators (`split_inclusive`). Absent both parameters the
/// text is returned whole. `line` is 1-based, so a `line` of `0` is an error
/// rather than being moved to 1; a `line` past the end of the text, or a
/// `limit` of `0`, selects no lines, and a `limit` beyond the end selects all.
///
/// # Errors
///
/// A message naming the invalid `line`, when it is `0`.
///
/// # Examples
///
/// ```
/// use vix_acp::client::slice_lines;
/// assert_eq!(slice_lines("a\nb\nc\n", Some(2), Some(1)).unwrap(), "b\n");
/// assert_eq!(slice_lines("a\nb\n", None, None).unwrap(), "a\nb\n");
/// assert!(slice_lines("a\n", Some(0), None).is_err());
/// ```
pub fn slice_lines(text: &str, line: Option<u64>, limit: Option<u64>) -> Result<String, String> {
    if line.is_none() && limit.is_none() {
        return Ok(text.to_string());
    }
    let first = line.unwrap_or(1);
    let Some(skip) = first.checked_sub(1) else {
        return Err(format!("line {first} is not a line: lines start at 1"));
    };
    // A count beyond the address space is beyond any text: no lines are
    // skipped past the end, and every line is taken.
    let skip = usize::try_from(skip).unwrap_or(usize::MAX);
    let take = limit.map_or(usize::MAX, |l| usize::try_from(l).unwrap_or(usize::MAX));
    Ok(text.split_inclusive('\n').skip(skip).take(take).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A client driven through initialize and session/new.
    fn ready() -> Client {
        let mut c = Client::new("/w");
        let out = c.start();
        assert_eq!(out[0]["method"], "initialize");
        assert_eq!(out[0]["params"]["protocolVersion"], 1);
        let s = c.handle(&json!({"id":1,"result":{"protocolVersion":1}}));
        assert_eq!(s.out[0]["method"], "session/new");
        assert_eq!(s.out[0]["params"]["cwd"], "/w");
        let s = c.handle(&json!({"id":2,"result":{"sessionId":"S"}}));
        assert_eq!(
            s.events,
            vec![Event::Ready {
                session_id: "S".into()
            }]
        );
        assert_eq!(c.phase(), Phase::Ready);
        c
    }

    #[test]
    fn resume_loads_the_session_when_the_agent_can() {
        let mut c = Client::resuming("/w", "OLD");
        c.start();
        let s = c.handle(&json!({"id":1,"result":{"agentCapabilities":{"loadSession":true}}}));
        assert_eq!(s.out[0]["method"], "session/load");
        assert_eq!(s.out[0]["params"]["sessionId"], "OLD");
        let s = c.handle(&json!({"id":2,"result":null}));
        assert_eq!(
            s.events,
            vec![Event::Ready {
                session_id: "OLD".into()
            }]
        );
        assert!(c.resumed());
        assert_eq!(c.phase(), Phase::Ready);
    }

    #[test]
    fn resume_without_the_capability_starts_a_new_session() {
        let mut c = Client::resuming("/w", "OLD");
        c.start();
        let s = c.handle(&json!({"id":1,"result":{"protocolVersion":1}}));
        assert_eq!(s.out[0]["method"], "session/new");
        c.handle(&json!({"id":2,"result":{"sessionId":"NEW"}}));
        assert!(!c.resumed());
        assert_eq!(c.session_id(), Some("NEW"));
    }

    #[test]
    fn a_refused_load_falls_back_to_a_new_session() {
        let mut c = Client::resuming("/w", "OLD");
        c.start();
        c.handle(&json!({"id":1,"result":{"agentCapabilities":{"loadSession":true}}}));
        let s = c.handle(&json!({"id":2,"error":{"code":-32602,"message":"unknown"}}));
        assert_eq!(s.events.len(), 0);
        assert_eq!(s.out[0]["method"], "session/new");
        c.handle(&json!({"id":3,"result":{"sessionId":"NEW"}}));
        assert!(!c.resumed());
        assert_eq!(c.session_id(), Some("NEW"));
    }

    fn update(u: &Value) -> Value {
        json!({"method":"session/update","params":{"sessionId":"S","update":u}})
    }

    #[test]
    fn prompt_turn_streams_updates_then_ends() {
        let mut c = ready();
        let p = c.prompt("hi").unwrap();
        assert_eq!(p["params"]["prompt"][0]["text"], "hi");
        assert_eq!(c.phase(), Phase::Prompting);
        assert!(c.prompt("again").is_none());
        let s = c.handle(&update(&json!({
            "sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"yo"}})));
        assert_eq!(s.events, vec![Event::AgentText("yo".into())]);
        let s = c.handle(&update(&json!({
            "sessionUpdate":"tool_call","toolCallId":"t1","title":"Edit","status":"pending"})));
        assert_eq!(
            s.events,
            vec![Event::ToolCall {
                id: "t1".into(),
                title: "Edit".into(),
                status: "pending".into()
            }]
        );
        let s = c.handle(&update(&json!({
            "sessionUpdate":"plan","entries":[{"content":"a","status":"pending","priority":"high"}]})));
        assert_eq!(
            s.events,
            vec![Event::Plan(vec![PlanEntry {
                content: "a".into(),
                status: "pending".into()
            }])]
        );
        let s = c.handle(&json!({"id":3,"result":{"stopReason":"end_turn"}}));
        assert_eq!(
            s.events,
            vec![Event::TurnEnded {
                stop_reason: "end_turn".into()
            }]
        );
        assert_eq!(c.phase(), Phase::Ready);
    }

    #[test]
    fn updates_for_another_session_are_ignored() {
        let mut c = ready();
        let s = c.handle(&json!({"method":"session/update","params":{"sessionId":"X",
            "update":{"sessionUpdate":"agent_message_chunk","content":{"text":"no"}}}}));
        assert_eq!(s.events.len(), 0);
    }

    #[test]
    fn unknown_agent_request_gets_method_not_found() {
        let mut c = ready();
        let s = c.handle(&json!({"id":"r","method":"editor/launch","params":{}}));
        assert_eq!(s.out[0]["error"]["code"], -32601);
        assert_eq!(s.out[0]["id"], "r");
    }

    #[test]
    fn terminal_requests_become_events_and_answers_carry_the_ids() {
        let mut c = ready();
        let s = c.handle(&json!({"id":5,"method":"terminal/create","params":{
            "sessionId":"S","command":"cargo","args":["test","-q"],
            "env":[{"name":"A","value":"1"},{"name":"B"}],
            "cwd":"/w/sub","outputByteLimit":100}}));
        assert_eq!(
            s.events,
            vec![Event::TerminalCreate {
                req_id: json!(5),
                command: "cargo".into(),
                args: vec!["test".into(), "-q".into()],
                cwd: Some("/w/sub".into()),
                env: vec![("A".into(), "1".into())],
                output_limit: Some(100),
            }]
        );
        let s = c.handle(&json!({"id":6,"method":"terminal/wait_for_exit",
            "params":{"sessionId":"S","terminalId":"t1"}}));
        assert_eq!(
            s.events,
            vec![Event::TerminalWait {
                req_id: json!(6),
                terminal_id: "t1".into()
            }]
        );
        let none = c.handle(&json!({"id":7,"method":"terminal/create","params":{
            "sessionId":"S","command":"  "}}));
        assert_eq!(none.events.len(), 0);
        assert_eq!(none.out[0]["error"]["code"], -32602);
        let foreign = c.handle(&json!({"id":8,"method":"terminal/create","params":{
            "sessionId":"X","command":"ls"}}));
        assert_eq!(foreign.events.len(), 0);
        let made = Client::answer_terminal_created(&json!(5), "t1");
        assert_eq!(made["result"]["terminalId"], "t1");
        let done = TerminalExit {
            code: Some(3),
            signal: None,
        };
        let out = Client::answer_terminal_output(&json!(9), "hi", true, Some(&done));
        assert_eq!(out["result"]["exitStatus"]["exitCode"], 3);
        assert_eq!(out["result"]["truncated"], true);
        assert_eq!(
            Client::answer_denied(&json!(1), "no")["error"]["code"],
            -32000
        );
    }

    #[test]
    fn request_for_another_session_is_refused() {
        let mut c = ready();
        let s = c.handle(&json!({"id":9,"method":"fs/write_text_file",
            "params":{"sessionId":"X","path":"/w/a","content":"c"}}));
        assert_eq!(s.events.len(), 0);
        assert_eq!(s.out[0]["error"]["code"], -32602);
    }

    #[test]
    fn permission_round_trip_and_unoffered_id_cancels() {
        let mut c = ready();
        let s = c.handle(
            &json!({"id":7,"method":"session/request_permission","params":{
            "sessionId":"S","toolCall":{"toolCallId":"t","title":"rm"},
            "options":[{"optionId":"y","name":"Yes","kind":"allow_once"},
                       {"optionId":"n","name":"No","kind":"reject_once"}]}}),
        );
        let Event::Permission {
            req_id,
            title,
            options,
        } = &s.events[0]
        else {
            panic!("{:?}", s.events)
        };
        assert_eq!(title, "rm");
        assert_eq!(options.len(), 2);
        let a = Client::answer_permission(req_id, options, Some("y"));
        assert_eq!(
            a["result"]["outcome"],
            json!({"outcome":"selected","optionId":"y"})
        );
        let a = Client::answer_permission(req_id, options, Some("zzz"));
        assert_eq!(a["result"]["outcome"], json!({"outcome":"cancelled"}));
        let a = Client::answer_permission(req_id, options, None);
        assert_eq!(a["result"]["outcome"]["outcome"], "cancelled");
    }

    #[test]
    fn file_requests_surface_as_events_and_answers_have_the_right_shape() {
        let mut c = ready();
        let s = c.handle(&json!({"id":4,"method":"fs/read_text_file",
            "params":{"sessionId":"S","path":"/w/a","line":2,"limit":1}}));
        assert_eq!(
            s.events,
            vec![Event::ReadFile {
                req_id: json!(4),
                path: "/w/a".into(),
                line: Some(2),
                limit: Some(1)
            }]
        );
        assert_eq!(
            Client::answer_read(&json!(4), Ok("x"))["result"]["content"],
            "x"
        );
        assert!(
            Client::answer_read(&json!(4), Err("no"))
                .get("error")
                .is_some()
        );
        let s = c.handle(&json!({"id":5,"method":"fs/write_text_file",
            "params":{"sessionId":"S","path":"/w/a","content":"new"}}));
        assert!(matches!(&s.events[0], Event::WriteFile { content, .. } if content == "new"));
        assert!(Client::answer_write(&json!(5), Ok(()))["result"].is_null());
    }

    #[test]
    fn errors_surface_and_a_failed_prompt_frees_the_session() {
        let mut c = ready();
        c.prompt("x").unwrap();
        let s = c.handle(&json!({"id":3,"error":{"code":-1,"message":"boom"}}));
        assert_eq!(s.events, vec![Event::Failed("boom".into())]);
        assert_eq!(c.phase(), Phase::Ready);
        assert!(c.cancel().is_none());
    }

    #[test]
    fn cancel_only_while_prompting() {
        let mut c = ready();
        assert!(c.cancel().is_none());
        c.prompt("x").unwrap();
        assert_eq!(c.cancel().unwrap()["method"], "session/cancel");
    }

    #[test]
    fn slice_lines_is_one_based() {
        let t = "a\nb\nc\n";
        assert_eq!(slice_lines(t, None, None).unwrap(), t);
        assert_eq!(slice_lines(t, Some(2), None).unwrap(), "b\nc\n");
        assert_eq!(slice_lines(t, Some(2), Some(1)).unwrap(), "b\n");
        assert_eq!(slice_lines(t, None, Some(1)).unwrap(), "a\n");
        assert_eq!(slice_lines(t, Some(9), None).unwrap(), "");
        assert_eq!(slice_lines(t, Some(1), Some(u64::MAX)).unwrap(), t);
        // Line 0 does not exist: an error naming it, not line 1.
        assert!(
            slice_lines(t, Some(0), Some(1))
                .unwrap_err()
                .contains("line 0")
        );
    }

    #[test]
    fn start_is_a_no_op_once_started() {
        let mut c = Client::new("/w");
        assert_eq!(c.start().len(), 1);
        assert_eq!(c.start().len(), 0);
    }

    #[test]
    fn a_session_new_reply_without_an_id_fails_and_a_prompt_reply_may_omit_the_stop_reason() {
        let mut c = Client::new("/w");
        c.start();
        c.handle(&json!({"id":1,"result":{"protocolVersion":1}}));
        let s = c.handle(&json!({"id":2,"result":{}}));
        assert_eq!(
            s.events,
            vec![Event::Failed("session/new returned no sessionId".into())]
        );
        assert_ne!(c.phase(), Phase::Ready);

        let mut c = ready();
        c.prompt("hi").unwrap();
        let s = c.handle(&json!({"id":3,"result":{}}));
        assert_eq!(
            s.events,
            vec![Event::TurnEnded {
                stop_reason: "end_turn".into()
            }]
        );
        assert_eq!(c.phase(), Phase::Ready);
    }

    #[test]
    fn thought_chunks_and_plans_become_events_and_unknown_updates_are_skipped() {
        let mut c = ready();
        let s = c.handle(&update(&json!({
            "sessionUpdate":"agent_thought_chunk","content":{"type":"text","text":"hm"}})));
        assert_eq!(s.events, vec![Event::Thought("hm".into())]);
        let s = c.handle(&update(&json!({
            "sessionUpdate":"plan","entries":[{"content":"do it","status":"done"},{}]})));
        let Event::Plan(entries) = &s.events[0] else {
            panic!("{:?}", s.events)
        };
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].content, "do it");
        assert_eq!(entries[0].status, "done");
        assert_eq!(entries[1].status, "pending");
        let s = c.handle(&update(&json!({"sessionUpdate":"future_kind"})));
        assert!(s.events.is_empty() && s.out.is_empty());
        // An update with no `update` object is ignored.
        let s = c.handle(&json!({"method":"session/update","params":{"sessionId":"S"}}));
        assert_eq!(s.events.len(), 0);
        // An update for a foreign session is ignored.
        let s = c.handle(&json!({"method":"session/update","params":{
            "sessionId":"other","update":{"sessionUpdate":"agent_message_chunk"}}}));
        assert_eq!(s.events.len(), 0);
    }

    #[test]
    fn responses_to_unknown_ids_and_other_notifications_are_ignored() {
        let mut c = ready();
        let s = c.handle(&json!({"id":999,"result":{}}));
        assert!(s.events.is_empty() && s.out.is_empty());
        let s = c.handle(&json!({"method":"some/other","params":{}}));
        assert!(s.events.is_empty() && s.out.is_empty());
        let s = c.handle(&json!("not json-rpc"));
        assert!(s.events.is_empty() && s.out.is_empty());
    }

    #[test]
    fn terminal_requests_become_events_and_malformed_ones_are_refused() {
        let mut c = ready();
        for (method, expect) in [
            ("terminal/output", "output"),
            ("terminal/wait_for_exit", "wait"),
            ("terminal/kill", "kill"),
            ("terminal/release", "release"),
        ] {
            let s = c.handle(&json!({"id":11,"method":method,
                "params":{"sessionId":"S","terminalId":"T1"}}));
            let ev = s.events.first().expect(method);
            assert!(
                matches!(
                    (expect, ev),
                    ("output", Event::TerminalOutput { terminal_id, .. })
                        | ("wait", Event::TerminalWait { terminal_id, .. })
                        | ("kill", Event::TerminalKill { terminal_id, .. })
                        | ("release", Event::TerminalRelease { terminal_id, .. })
                        if terminal_id == "T1"
                ),
                "{method}: {ev:?}"
            );
            let s = c.handle(&json!({"id":12,"method":method,
                "params":{"sessionId":"S"}}));
            assert_eq!(s.out[0]["error"]["code"], -32602, "{method}");
            assert_eq!(s.out[0]["error"]["message"], "missing terminalId");
        }
    }

    #[test]
    fn malformed_file_and_terminal_create_requests_are_refused_with_invalid_params() {
        let mut c = ready();
        let s = c.handle(&json!({"id":5,"method":"fs/read_text_file",
            "params":{"sessionId":"S"}}));
        assert_eq!(s.out[0]["error"]["message"], "missing path");
        let s = c.handle(&json!({"id":6,"method":"fs/write_text_file",
            "params":{"sessionId":"S","path":"/w/a"}}));
        assert_eq!(s.out[0]["error"]["message"], "missing path or content");
        let s = c.handle(&json!({"id":7,"method":"fs/write_text_file",
            "params":{"sessionId":"S","path":"/w/a","content":"x"}}));
        assert_eq!(
            s.events,
            vec![Event::WriteFile {
                req_id: json!(7),
                path: "/w/a".into(),
                content: "x".into()
            }]
        );
        let s = c.handle(&json!({"id":8,"method":"terminal/create",
            "params":{"sessionId":"S","command":"   "}}));
        assert_eq!(s.out[0]["error"]["message"], "missing command");
    }

    #[test]
    fn terminal_answers_have_the_acp_shapes() {
        let id = json!(3);
        assert_eq!(Client::answer_unit(&id)["result"], Value::Null);
        assert_eq!(
            Client::answer_denied(&id, "no")["error"],
            json!({"code": -32000, "message": "no"})
        );
        let exit = TerminalExit {
            code: Some(2),
            signal: None,
        };
        assert_eq!(
            Client::answer_terminal_exit(&id, &exit)["result"],
            json!({"exitCode": 2, "signal": null})
        );
        assert_eq!(
            Client::answer_read(&id, Err("nope"))["error"]["message"],
            "nope"
        );
        assert_eq!(
            Client::answer_write(&id, Err("ro"))["error"]["code"],
            -32602
        );
    }

    #[test]
    fn permission_options_with_an_unknown_kind_or_no_id_are_dropped() {
        let mut c = ready();
        let s = c.handle(
            &json!({"id":9,"method":"session/request_permission","params":{
            "sessionId":"S","toolCall":{"title":"x"},
            "options":[{"optionId":"a","kind":"allow_always"},
                       {"optionId":"b","kind":"reject_always","name":"Never"},
                       {"optionId":"c","kind":"mystery"},
                       {"kind":"allow_once"}]}}),
        );
        let Event::Permission { options, .. } = &s.events[0] else {
            panic!("{:?}", s.events)
        };
        let kinds: Vec<_> = options.iter().map(|o| (o.id.as_str(), o.kind)).collect();
        assert_eq!(
            kinds,
            vec![
                ("a", OptionKind::AllowAlways),
                ("b", OptionKind::RejectAlways)
            ]
        );
        assert_eq!(options[1].name, "Never");
    }

    #[test]
    fn prompt_error_recovers_phase_and_terminal_output_without_exit_omits_status() {
        let mut c = ready();
        let req = c.prompt("hello").expect("prompt sent");
        assert_eq!(c.phase(), Phase::Prompting);
        let req_id = req["id"].as_u64().unwrap();
        let step = c.handle(&json!({
            "jsonrpc": "2.0",
            "id": req_id,
            "error": {"code": -32000, "message": "model overloaded"}
        }));
        assert_eq!(c.phase(), Phase::Ready);
        assert_eq!(step.events, vec![Event::Failed("model overloaded".into())]);

        // Update missing `sessionId` is ignored.
        let ignored = c.handle(&json!({
            "jsonrpc": "2.0",
            "method": "session/update",
            "params": {"sessionUpdate": "agent_message_chunk"}
        }));
        assert_eq!(ignored.events, Vec::new());

        // `answer_terminal_output` with `exit: None` omits `exitStatus`.
        let out = Client::answer_terminal_output(&json!(7), "hi", false, None);
        assert_eq!(out["result"], json!({"output": "hi", "truncated": false}));

        // Non-Prompt request error emits `Event::Failed` without forcing `Phase::Ready`.
        let mut init_client = Client::new("/tmp");
        let init_req = init_client.start().pop().unwrap();
        let init_id = init_req["id"].as_u64().unwrap();
        let err_step = init_client.handle(&json!({
            "jsonrpc": "2.0",
            "id": init_id,
            "error": {"code": -32001, "message": "init denied"}
        }));
        assert_eq!(err_step.events, vec![Event::Failed("init denied".into())]);
        assert_eq!(init_client.phase(), Phase::Initializing);

        // `Pending::LoadSession` reply when `session_id` is absent emits no Ready event.
        init_client.pending.insert(99, Pending::LoadSession);
        init_client.session_id = None;
        let load_step = init_client.handle(&json!({
            "jsonrpc": "2.0",
            "id": 99,
            "result": {}
        }));
        assert_eq!(load_step.events, Vec::new());
    }
}
