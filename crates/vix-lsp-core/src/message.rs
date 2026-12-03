//! JSON-RPC envelope + LSP parameter builders, and parsers for the responses and
//! notifications Vix consumes (diagnostics, hover, definition, completion).
//!
//! Builders return [`serde_json::Value`] envelopes the host frames with
//! [`crate::frame::encode`]; parsers take the already-decoded `result`/`params`
//! value and extract a small, host-friendly shape.

use serde_json::{Value, json};

use crate::{
    CompletionItem, CompletionList, Diagnostic, Location, Position, Range, SemanticToken, Severity,
};

/// One file's text edits within a workspace edit: `(uri, [(range, new_text)])`.
pub type UriEdits = (String, Vec<(Range, String)>);
/// One offered code action: `(title, [per-file edits])`.
pub type CodeActionEdit = (String, Vec<UriEdits>);

// ----- envelopes ----------------------------------------------------------

/// A JSON-RPC request envelope (expects a response with the same `id`).
#[must_use]
pub fn request(id: i64, method: &str, params: &Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params })
}

/// A JSON-RPC notification envelope (no response).
#[must_use]
pub fn notification(method: &str, params: &Value) -> Value {
    json!({ "jsonrpc": "2.0", "method": method, "params": params })
}

// ----- parameter builders -------------------------------------------------

/// `initialize` params, advertising the capabilities Vix supports.
///
/// `folders` is every workspace folder open at spawn time, as `(uri, name)`
/// pairs (T123f) -- `rootUri` (kept for servers that predate `workspaceFolders`,
/// LSP 3.6) is the first folder's URI, or `null` when there are none;
/// `workspaceFolders` carries the full list, or `null` when empty (per spec, not
/// an empty array).
#[must_use]
pub fn initialize_params(process_id: Option<u32>, folders: &[(String, String)]) -> Value {
    let root_uri = folders.first().map(|(uri, _)| uri.as_str());
    let workspace_folders = if folders.is_empty() {
        Value::Null
    } else {
        Value::Array(
            folders
                .iter()
                .map(|(uri, name)| json!({ "uri": uri, "name": name }))
                .collect(),
        )
    };
    json!({
        "processId": process_id,
        "rootUri": root_uri,
        "workspaceFolders": workspace_folders,
        "clientInfo": { "name": "vix" },
        "capabilities": {
            "general": { "positionEncodings": ["utf-16", "utf-8"] },
            "textDocument": {
                // `didSave` really is sent (`Lsp::did_save`) -- this used to
                // (wrongly) claim otherwise (T123 audit).
                "synchronization": { "dynamicRegistration": false, "didSave": true },
                "hover": { "contentFormat": ["markdown", "plaintext"] },
                "definition": { "linkSupport": true },
                "declaration": { "linkSupport": true },
                "typeDefinition": { "linkSupport": true },
                "implementation": { "linkSupport": true },
                "references": {},
                "documentHighlight": {},
                // The document-symbol parser already keeps a response's
                // nested `children`, so this is accurate, not aspirational.
                "documentSymbol": { "hierarchicalDocumentSymbolSupport": true },
                // T612: `textEdit` may be an `InsertReplaceEdit`, and
                // `commitCharacters` are honored; `contextSupport` because
                // requests carry a `CompletionContext`.
                "completion": {
                    "completionItem": {
                        // T613: format-2 bodies start a tabstop session.
                        "snippetSupport": true,
                        "documentationFormat": ["plaintext"],
                        "insertReplaceSupport": true,
                        "commitCharactersSupport": true
                    },
                    "contextSupport": true
                },
                "signatureHelp": {},
                // Code actions as literals with their edits (T902): without
                // this rust-analyzer answers none and clangd sends its fixes
                // as commands only it can run.
                "codeAction": {
                    "codeActionLiteralSupport": {
                        "codeActionKind": {
                            "valueSet": [
                                "", "quickfix", "refactor", "refactor.extract",
                                "refactor.inline", "refactor.rewrite", "source",
                                "source.organizeImports", "source.fixAll"
                            ]
                        }
                    },
                    "isPreferredSupport": true
                },
                "codeLens": {},
                "formatting": {},
                "rangeFormatting": {},
                // T624: format as you type.
                "onTypeFormatting": {},
                "rename": { "prepareSupport": true },
                "foldingRange": {},
                "selectionRange": {},
                "linkedEditingRange": {},
                "callHierarchy": {},
                // T620: supertypes / subtypes.
                "typeHierarchy": {},
                "inlayHint": {},
                // T621: color swatches and openable links.
                "colorProvider": {},
                "documentLink": {},
                // T618: ghost-text suggestions (LSP 3.18).
                "inlineCompletion": {},
                "publishDiagnostics": { "relatedInformation": true },
                // T123d, T619: opts into pull-based `textDocument/diagnostic`
                // / `workspace/diagnostic`, alongside push
                // (`publishDiagnostics`) — some servers only enable pull
                // support for clients that declare this.
                "diagnostic": { "relatedDocumentSupport": true },
                // T123a, T615: `full`, `full/delta` and `range` requests
                // (the host asks for the viewport when `range` is offered,
                // else a delta against the last full result). `tokenTypes`/
                // `tokenModifiers` list the LSP 3.17 standard set; per
                // spec a server may still report types/modifiers outside
                // it (its own `semanticTokensProvider.legend` is
                // authoritative regardless), so this is advisory, not a
                // hard filter — `parse_semantic_tokens` decodes against
                // whatever legend the server actually sent.
                "semanticTokens": {
                    "requests": { "full": { "delta": true }, "range": true },
                    "tokenTypes": [
                        "namespace", "type", "class", "enum", "interface",
                        "struct", "typeParameter", "parameter", "variable",
                        "property", "enumMember", "event", "function",
                        "method", "macro", "keyword", "modifier", "comment",
                        "string", "number", "regexp", "operator", "decorator"
                    ],
                    "tokenModifiers": [
                        "declaration", "definition", "readonly", "static",
                        "deprecated", "abstract", "async", "modification",
                        "documentation", "defaultLibrary"
                    ],
                    "formats": ["relative"]
                }
            },
            "workspace": {
                "applyEdit": true,
                "symbol": {},
                "executeCommand": {},
                // T619: a `workspace/diagnostic/refresh` request re-pulls
                // every open document from that server.
                "diagnostics": { "refreshSupport": true },
                // T726: lenses are re-requested on `workspace/codeLens/refresh`.
                "codeLens": { "refreshSupport": true },
                // T123f: Vix understands `workspaceFolders` and will send
                // `workspace/didChangeWorkspaceFolders` when the server's own
                // response asks for it (`changeNotifications`).
                "workspaceFolders": true,
                // T623: create, rename and delete notifications, and watcher
                // registration (`client/registerCapability`) for
                // `didChangeWatchedFiles`.
                "fileOperations": {
                    "willCreate": true, "didCreate": true,
                    "willRename": true, "didRename": true,
                    "willDelete": true, "didDelete": true
                },
                "didChangeWatchedFiles": { "dynamicRegistration": true }
            },
            // T123d: `$/progress` (e.g. an initial index build) is only
            // sent to clients that declare support for it.
            "window": { "workDoneProgress": true }
        }
    })
}

/// `textDocument/didOpen` params.
#[must_use]
pub fn did_open_params(uri: &str, language_id: &str, version: i64, text: &str) -> Value {
    json!({
        "textDocument": {
            "uri": uri,
            "languageId": language_id,
            "version": version,
            "text": text
        }
    })
}

/// `textDocument/didChange` params using full-document sync (one change covering
/// the whole text).
#[must_use]
pub fn did_change_full_params(uri: &str, version: i64, text: &str) -> Value {
    json!({
        "textDocument": { "uri": uri, "version": version },
        "contentChanges": [ { "text": text } ]
    })
}

/// `textDocument/didChange` params using incremental sync (T615): each
/// change replaces a range of the text the server last received.
#[must_use]
pub fn did_change_incremental_params(
    uri: &str,
    version: i64,
    changes: &[crate::sync::ContentChange],
) -> Value {
    let changes: Vec<Value> = changes
        .iter()
        .map(|c| json!({ "range": range_json(c.range), "text": c.text }))
        .collect();
    json!({
        "textDocument": { "uri": uri, "version": version },
        "contentChanges": changes
    })
}

/// An LSP `Range` object.
fn range_json(range: Range) -> Value {
    json!({
        "start": { "line": range.start.line, "character": range.start.character },
        "end": { "line": range.end.line, "character": range.end.character }
    })
}

/// `textDocument/semanticTokens/range` params (T615): the tokens for `range`
/// only, typically the visible part of the document.
#[must_use]
pub fn semantic_tokens_range_params(uri: &str, range: Range) -> Value {
    json!({ "textDocument": { "uri": uri }, "range": range_json(range) })
}

/// `textDocument/semanticTokens/full/delta` params (T615): the edits since
/// the result named `previous_result_id`.
#[must_use]
pub fn semantic_tokens_delta_params(uri: &str, previous_result_id: &str) -> Value {
    json!({ "textDocument": { "uri": uri }, "previousResultId": previous_result_id })
}

/// `textDocument/didClose` params.
#[must_use]
pub fn did_close_params(uri: &str) -> Value {
    json!({ "textDocument": { "uri": uri } })
}

/// A `TextDocumentPositionParams` body (shared by hover/definition/completion/
/// implementation/typeDefinition/signatureHelp/documentHighlight).
#[must_use]
pub fn position_params(uri: &str, line: u32, character: u32) -> Value {
    json!({
        "textDocument": { "uri": uri },
        "position": { "line": line, "character": character }
    })
}

/// A `ReferenceParams` body: a position plus whether to include the declaration.
#[must_use]
pub fn reference_params(uri: &str, line: u32, character: u32, include_declaration: bool) -> Value {
    json!({
        "textDocument": { "uri": uri },
        "position": { "line": line, "character": character },
        "context": { "includeDeclaration": include_declaration }
    })
}

/// A `RenameParams` body: a position plus the desired new name.
#[must_use]
pub fn rename_params(uri: &str, line: u32, character: u32, new_name: &str) -> Value {
    json!({
        "textDocument": { "uri": uri },
        "position": { "line": line, "character": character },
        "newName": new_name
    })
}

/// A `DocumentFormattingParams` body (spaces, `tab_size`-wide indentation).
#[must_use]
pub fn formatting_params(uri: &str, tab_size: u32) -> Value {
    json!({
        "textDocument": { "uri": uri },
        "options": { "tabSize": tab_size, "insertSpaces": true }
    })
}

/// A `DocumentRangeFormattingParams` body for the given range.
#[must_use]
pub fn range_formatting_params(
    uri: &str,
    start: (u32, u32),
    end: (u32, u32),
    tab_size: u32,
) -> Value {
    json!({
        "textDocument": { "uri": uri },
        "range": {
            "start": { "line": start.0, "character": start.1 },
            "end": { "line": end.0, "character": end.1 }
        },
        "options": { "tabSize": tab_size, "insertSpaces": true }
    })
}

/// A `DocumentOnTypeFormattingParams` body (T624): `ch` is the character
/// just typed, `(line, character)` the caret after it.
#[must_use]
pub fn on_type_formatting_params(
    uri: &str,
    line: u32,
    character: u32,
    ch: char,
    tab_size: u32,
) -> Value {
    json!({
        "textDocument": { "uri": uri },
        "position": { "line": line, "character": character },
        "ch": ch.to_string(),
        "options": { "tabSize": tab_size, "insertSpaces": true }
    })
}

/// The characters that trigger on-type formatting, read from an `initialize`
/// result (`capabilities.documentOnTypeFormattingProvider`, T624): the
/// `firstTriggerCharacter` followed by every `moreTriggerCharacter`. Empty
/// when the server has no such provider.
#[must_use]
pub fn parse_on_type_formatting_triggers(result: &Value) -> Vec<String> {
    let Some(p) = result
        .get("capabilities")
        .and_then(|c| c.get("documentOnTypeFormattingProvider"))
    else {
        return Vec::new();
    };
    let first = p
        .get("firstTriggerCharacter")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let more = p
        .get("moreTriggerCharacter")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_str().filter(|s| !s.is_empty()).map(str::to_string));
    first.into_iter().chain(more).collect()
}

/// A `DocumentSymbolParams` / text-document-only params body (also used for
/// `foldingRange` and `semanticTokens/full`, T123a).
#[must_use]
pub fn text_document_params(uri: &str) -> Value {
    json!({ "textDocument": { "uri": uri } })
}

/// A `workspace/executeCommand` params body.
#[must_use]
pub fn execute_command_params(command: &str, arguments: &Value) -> Value {
    json!({ "command": command, "arguments": arguments })
}

/// A `WorkspaceSymbolParams` body with the query string.
#[must_use]
pub fn workspace_symbol_params(query: &str) -> Value {
    json!({ "query": query })
}

/// A `WorkspaceDiagnosticParams` body (T123d): always requests a fresh, full
/// report — v1 tracks no `previousResultIds`, so there is nothing to ask the
/// server to skip re-sending.
#[must_use]
pub fn workspace_diagnostic_params() -> Value {
    json!({ "previousResultIds": [] })
}

/// A `DocumentDiagnosticParams` body (T619): the document, plus the
/// `resultId` of the last report this server sent for it, if any, so the
/// server can answer `unchanged` instead of resending the same report.
#[must_use]
pub fn document_diagnostic_params(uri: &str, previous_result_id: Option<&str>) -> Value {
    let mut params = json!({ "textDocument": { "uri": uri } });
    if let Some(id) = previous_result_id {
        params["previousResultId"] = Value::String(id.to_string());
    }
    params
}

/// Whether a server's `initialize` result offers per-document pull
/// diagnostics (T619): `capabilities.diagnosticProvider` is present and not
/// `null` or `false`.
#[must_use]
pub fn parse_diagnostic_provider(result: &Value) -> bool {
    result
        .get("capabilities")
        .and_then(|c| c.get("diagnosticProvider"))
        .is_some_and(|p| !p.is_null() && p.as_bool() != Some(false))
}

/// One document's part of a `textDocument/diagnostic` reply (T619).
#[derive(Clone, Debug)]
#[non_exhaustive]
pub enum DiagnosticReport {
    /// `kind: "full"`: these diagnostics replace the previous ones.
    Full {
        /// The id to send as `previousResultId` next time, if the server gave one.
        result_id: Option<String>,
        /// The document's diagnostics now (empty clears them).
        items: Vec<Diagnostic>,
    },
    /// `kind: "unchanged"`: the previous report still stands.
    Unchanged {
        /// The id to send as `previousResultId` next time.
        result_id: String,
    },
}

/// Parse one `FullDocumentDiagnosticReport` / `UnchangedDocumentDiagnosticReport`.
fn parse_diagnostic_report(v: &Value) -> Option<DiagnosticReport> {
    let result_id = v
        .get("resultId")
        .and_then(Value::as_str)
        .map(str::to_string);
    match v.get("kind").and_then(Value::as_str)? {
        "full" => Some(DiagnosticReport::Full {
            result_id,
            items: v
                .get("items")
                .and_then(Value::as_array)
                .map_or_default(|arr| arr.iter().filter_map(parse_one_diagnostic).collect()),
        }),
        "unchanged" => Some(DiagnosticReport::Unchanged {
            result_id: result_id?,
        }),
        _ => None,
    }
}

/// Parse a `textDocument/diagnostic` result (T619) into the asked-about
/// document's report and the reports for its `relatedDocuments`, as
/// `(uri, report)` pairs. `None` when the result is not a report.
#[must_use]
pub fn parse_document_diagnostic_report(
    result: &Value,
) -> Option<(DiagnosticReport, Vec<(String, DiagnosticReport)>)> {
    let main = parse_diagnostic_report(result)?;
    let related = result
        .get("relatedDocuments")
        .and_then(Value::as_object)
        .map_or_default(|docs| {
            docs.iter()
                .filter_map(|(uri, r)| Some((uri.clone(), parse_diagnostic_report(r)?)))
                .collect()
        });
    Some((main, related))
}

/// A `DidChangeWorkspaceFoldersParams` body (T123f): the folders newly added
/// and/or removed, as `(uri, name)` pairs -- sent only to a server whose own
/// `initialize` response asked for it (`parse_workspace_folders_change_support`).
#[must_use]
pub fn did_change_workspace_folders_params(
    added: &[(String, String)],
    removed: &[(String, String)],
) -> Value {
    let to_json = |folders: &[(String, String)]| -> Value {
        Value::Array(
            folders
                .iter()
                .map(|(uri, name)| json!({ "uri": uri, "name": name }))
                .collect(),
        )
    };
    json!({ "event": { "added": to_json(added), "removed": to_json(removed) } })
}

/// A `DidSaveTextDocumentParams` body including the full saved text.
#[must_use]
pub fn did_save_params(uri: &str, text: &str) -> Value {
    json!({ "textDocument": { "uri": uri }, "text": text })
}

/// An `InlayHintParams` body covering `[start, end)` of the document.
#[must_use]
pub fn inlay_hint_params(uri: &str, start: (u32, u32), end: (u32, u32)) -> Value {
    json!({
        "textDocument": { "uri": uri },
        "range": {
            "start": { "line": start.0, "character": start.1 },
            "end": { "line": end.0, "character": end.1 }
        }
    })
}

// ----- parsers ------------------------------------------------------------

/// Parse a `textDocument/inlayHint` result (`InlayHint[]`) into
/// `(line, character, label)`. The label may be a string or label parts;
/// `paddingLeft`/`paddingRight` become surrounding spaces.
#[must_use]
pub fn parse_inlay_hints(result: &Value) -> Vec<(u32, u32, String)> {
    let Value::Array(arr) = result else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|h| {
            let pos = h.get("position")?;
            let line = u32::try_from(pos.get("line")?.as_u64()?).ok()?;
            let character = u32::try_from(pos.get("character")?.as_u64()?).ok()?;
            let mut label = match h.get("label")? {
                Value::String(s) => s.clone(),
                Value::Array(parts) => parts
                    .iter()
                    .filter_map(|p| p.get("value").and_then(Value::as_str))
                    .collect(),
                _ => return None,
            };
            if h.get("paddingLeft").and_then(Value::as_bool) == Some(true) {
                label.insert(0, ' ');
            }
            if h.get("paddingRight").and_then(Value::as_bool) == Some(true) {
                label.push(' ');
            }
            (!label.is_empty()).then_some((line, character, label))
        })
        .collect()
}

/// The position encoding the server chose, read from an `initialize` result
/// (`capabilities.positionEncoding`). Defaults to UTF-16.
#[must_use]
pub fn parse_position_encoding(result: &Value) -> crate::Encoding {
    result
        .get("capabilities")
        .and_then(|c| c.get("positionEncoding"))
        .and_then(Value::as_str)
        .map_or(crate::Encoding::Utf16, crate::Encoding::from_lsp)
}

/// The server's semantic-token type legend, read from an `initialize`
/// result (`capabilities.semanticTokensProvider.legend.tokenTypes`, T123a) —
/// the index each token in a later `semanticTokens/full` response names by
/// number resolves against this list. Empty when the server doesn't
/// advertise semantic tokens support at all.
#[must_use]
pub fn parse_semantic_tokens_legend(result: &Value) -> Vec<String> {
    result
        .get("capabilities")
        .and_then(|c| c.get("semanticTokensProvider"))
        .and_then(|p| p.get("legend"))
        .and_then(|l| l.get("tokenTypes"))
        .and_then(Value::as_array)
        .map_or_default(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect()
        })
}

/// Whether the server's `initialize` response asked to be told about
/// workspace-folder changes (T123f): `capabilities.workspace.
/// workspaceFolders.changeNotifications`, truthy as either `true` or a
/// (dynamic-registration id) string -- both mean "yes, send me
/// `workspace/didChangeWorkspaceFolders`". A server that omits the whole
/// `workspaceFolders` object, or sets `changeNotifications` to `false` or
/// leaves it unset, gets none.
#[must_use]
pub fn parse_workspace_folders_change_support(result: &Value) -> bool {
    let Some(notifications) = result
        .get("capabilities")
        .and_then(|c| c.get("workspace"))
        .and_then(|w| w.get("workspaceFolders"))
        .and_then(|wf| wf.get("changeNotifications"))
    else {
        return false;
    };
    notifications.as_bool() == Some(true) || notifications.is_string()
}

/// What a server's `initialize` result says about code lenses (T726):
/// `(provides lenses, resolves them lazily)` from
/// `capabilities.codeLensProvider` and its `resolveProvider`.
#[must_use]
pub fn parse_code_lens_provider(result: &Value) -> (bool, bool) {
    let Some(provider) = result
        .get("capabilities")
        .and_then(|c| c.get("codeLensProvider"))
        .filter(|p| !p.is_null() && p.as_bool() != Some(false))
    else {
        return (false, false);
    };
    let resolve = provider.get("resolveProvider").and_then(Value::as_bool) == Some(true);
    (true, resolve)
}

/// The commands a server's `initialize` result says it runs through
/// `workspace/executeCommand` (`capabilities.executeCommandProvider.commands`).
#[must_use]
pub fn parse_execute_commands(result: &Value) -> Vec<String> {
    result
        .get("capabilities")
        .and_then(|c| c.get("executeCommandProvider"))
        .and_then(|p| p.get("commands"))
        .and_then(Value::as_array)
        .map_or_default(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .map(String::from)
                .collect()
        })
}

/// Parse a `textDocument/publishDiagnostics` notification into `(uri, diagnostics)`.
#[must_use]
pub fn parse_diagnostics(params: &Value) -> Option<(String, Vec<Diagnostic>)> {
    let uri = params.get("uri")?.as_str()?.to_string();
    let diags = params
        .get("diagnostics")
        .and_then(Value::as_array)
        .map_or_default(|arr| arr.iter().filter_map(parse_one_diagnostic).collect());
    Some((uri, diags))
}

/// Parse one LSP `Diagnostic`. A missing `severity` is treated as an error (the conservative choice); `None` when the range is malformed.
fn parse_one_diagnostic(v: &Value) -> Option<Diagnostic> {
    Some(Diagnostic {
        range: parse_range(v.get("range")?)?,
        severity: v
            .get("severity")
            .and_then(Value::as_i64)
            .map_or(Severity::Error, Severity::from_lsp),
        message: v
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        source: v.get("source").and_then(Value::as_str).map(str::to_string),
        related: parse_related_information(v),
    })
}

/// A diagnostic's `relatedInformation`: secondary `(location, message)`
/// pairs (e.g. "previous definition here" for a duplicate-symbol error).
/// Empty when the field is absent, not an array, or every entry fails to
/// parse.
fn parse_related_information(diagnostic: &Value) -> Vec<(Location, String)> {
    diagnostic
        .get("relatedInformation")
        .and_then(Value::as_array)
        .map_or_default(|entries| {
            entries
                .iter()
                .filter_map(|entry| {
                    let location = parse_location(entry.get("location")?)?;
                    let message = entry.get("message").and_then(Value::as_str)?.to_string();
                    Some((location, message))
                })
                .collect()
        })
}

/// Parse a `workspace/diagnostic` result's `items` into `(uri, diagnostics)`
/// pairs (T123d) — merges the same way a `(uri, diagnostics)` pair from
/// push-based `textDocument/publishDiagnostics` does. A
/// `WorkspaceUnchangedDocumentDiagnosticReport` (`kind: "unchanged"`) is
/// skipped: v1 tracks no `previousResultIds`, so the server never actually
/// sends one, but skipping it explicitly is still correct if one ever
/// arrives — there is nothing to update.
#[must_use]
pub fn parse_workspace_diagnostics(result: &Value) -> Vec<(String, Vec<Diagnostic>)> {
    result
        .get("items")
        .and_then(Value::as_array)
        .map_or_default(|items| {
            items
                .iter()
                .filter_map(|item| {
                    let uri = item.get("uri").and_then(Value::as_str)?.to_string();
                    if item.get("kind").and_then(Value::as_str) != Some("full") {
                        return None;
                    }
                    let diags = item
                        .get("items")
                        .and_then(Value::as_array)
                        .map_or_default(|arr| {
                            arr.iter().filter_map(parse_one_diagnostic).collect()
                        });
                    Some((uri, diags))
                })
                .collect()
        })
}

/// Decode a `textDocument/semanticTokens/full` result's delta-encoded
/// `data` array (T123a) into absolute [`SemanticToken`]s, resolved against
/// `legend` (the server's own `tokenTypes` list from `initialize`, via
/// [`parse_semantic_tokens_legend`]).
///
/// LSP encodes each token as 5 integers relative to the *previous* token:
/// `[deltaLine, deltaStartChar, length, tokenType, tokenModifiers]` —
/// `deltaStartChar` is relative to the previous token's start only when
/// `deltaLine` is 0 (same line); otherwise it's absolute from the new
/// line's start. Modifiers are deliberately not decoded in v1 (see
/// [`SemanticToken`]). A token whose type index is out of range for
/// `legend`, or a trailing group of fewer than 5 integers, is skipped
/// rather than treated as fatal to the rest.
#[must_use]
pub fn parse_semantic_tokens(result: &Value, legend: &[String]) -> Vec<SemanticToken> {
    let Some(data) = result.get("data") else {
        return Vec::new();
    };
    decode_semantic_tokens(&u32_array(data), legend)
}

/// A JSON array of unsigned integers; anything else is skipped.
fn u32_array(data: &Value) -> Vec<u32> {
    data.as_array().map_or_default(|arr| {
        arr.iter()
            .filter_map(|v| v.as_u64().and_then(|n| u32::try_from(n).ok()))
            .collect()
    })
}

/// Which `semanticTokens` requests a server offers
/// (`capabilities.semanticTokensProvider`, T615).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SemanticTokensSupport {
    /// `textDocument/semanticTokens/range` (`range` is `true` or an object).
    pub range: bool,
    /// `textDocument/semanticTokens/full/delta` (`full.delta` is `true`).
    pub delta: bool,
}

/// Read [`SemanticTokensSupport`] from an `initialize` result.
#[must_use]
pub fn parse_semantic_tokens_support(result: &Value) -> SemanticTokensSupport {
    let Some(provider) = result
        .get("capabilities")
        .and_then(|c| c.get("semanticTokensProvider"))
    else {
        return SemanticTokensSupport::default();
    };
    let offered = |v: Option<&Value>| v.is_some_and(|v| v.as_bool().unwrap_or(v.is_object()));
    SemanticTokensSupport {
        range: offered(provider.get("range")),
        delta: provider
            .get("full")
            .and_then(|f| f.get("delta"))
            .and_then(Value::as_bool)
            .unwrap_or(false),
    }
}

/// One `SemanticTokensEdit` of a `full/delta` reply: replace `delete_count`
/// integers of the previous `data` array at `start` with `data`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SemanticTokensEdit {
    /// Index into the previous `data` array.
    pub start: u32,
    /// How many integers to remove there.
    pub delete_count: u32,
    /// The integers to insert there.
    pub data: Vec<u32>,
}

/// A semantic-tokens reply in raw (still encoded) form (T615): a whole
/// `data` array, or a `full/delta` reply's edits against the previous one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SemanticTokensReply {
    /// A `SemanticTokens` result (`full` or `range`, or a delta request the
    /// server answered in full).
    Data {
        /// The result id to send as `previousResultId` next time, if any.
        result_id: Option<String>,
        /// The encoded tokens.
        data: Vec<u32>,
    },
    /// A `SemanticTokensDelta` result.
    Edits {
        /// The result id to send as `previousResultId` next time, if any.
        result_id: Option<String>,
        /// The edits, in the order the server sent them.
        edits: Vec<SemanticTokensEdit>,
    },
}

/// A non-negative JSON integer field as `u32`, or 0.
fn u32_field(v: &Value, key: &str) -> u32 {
    v.get(key)
        .and_then(Value::as_u64)
        .and_then(|n| u32::try_from(n).ok())
        .unwrap_or(0)
}

/// Parse a `semanticTokens/*` result into its raw form; `None` for `null` or
/// a result with neither `data` nor `edits`.
#[must_use]
pub fn parse_semantic_tokens_reply(result: &Value) -> Option<SemanticTokensReply> {
    let result_id = result
        .get("resultId")
        .and_then(Value::as_str)
        .map(str::to_string);
    if let Some(data) = result.get("data") {
        return Some(SemanticTokensReply::Data {
            result_id,
            data: u32_array(data),
        });
    }
    let edits = result
        .get("edits")?
        .as_array()?
        .iter()
        .map(|e| SemanticTokensEdit {
            start: u32_field(e, "start"),
            delete_count: u32_field(e, "deleteCount"),
            data: e.get("data").map_or_default(u32_array),
        })
        .collect();
    Some(SemanticTokensReply::Edits { result_id, edits })
}

/// Apply a `full/delta` reply's `edits` to the `previous` data array. The
/// edits all refer to `previous`, so they are applied from the highest
/// `start` down; `None` if one falls outside it or two overlap (the client
/// then asks for the full result again).
#[must_use]
pub fn apply_semantic_tokens_edits(
    previous: &[u32],
    edits: &[SemanticTokensEdit],
) -> Option<Vec<u32>> {
    let mut sorted: Vec<&SemanticTokensEdit> = edits.iter().collect();
    sorted.sort_by_key(|e| std::cmp::Reverse(e.start));
    let mut data = previous.to_vec();
    let mut limit = data.len();
    for e in sorted {
        let start = e.start as usize;
        let end = start.checked_add(e.delete_count as usize)?;
        if end > limit {
            return None;
        }
        data.splice(start..end, e.data.iter().copied());
        limit = start;
    }
    Some(data)
}

/// Decode an encoded semantic-tokens `data` array against `legend` — the
/// shared half of [`parse_semantic_tokens`] (T615: a delta reply is decoded
/// after its edits are applied).
#[must_use]
pub fn decode_semantic_tokens(nums: &[u32], legend: &[String]) -> Vec<SemanticToken> {
    let mut tokens = Vec::new();
    let mut line = 0_u32;
    let mut character = 0_u32;
    for &[delta_line, delta_start, length, token_type_idx, _modifiers] in nums.as_chunks::<5>().0 {
        if delta_line == 0 {
            character += delta_start;
        } else {
            line += delta_line;
            character = delta_start;
        }
        if let Some(token_type) = legend.get(token_type_idx as usize) {
            tokens.push(SemanticToken {
                line,
                character,
                length,
                token_type: token_type.clone(),
            });
        }
    }
    tokens
}

/// Parse a `$/progress` notification's `params` into a one-line status
/// message (T123d), or `None` for an `"end"` report (nothing more to show)
/// or a payload with neither a title nor a message.
#[must_use]
pub fn parse_progress(params: &Value) -> Option<String> {
    let value = params.get("value")?;
    if value.get("kind").and_then(Value::as_str) == Some("end") {
        return None;
    }
    let title = value.get("title").and_then(Value::as_str);
    let message = value.get("message").and_then(Value::as_str);
    let percentage = value.get("percentage").and_then(Value::as_u64);
    let mut out = match (title, message) {
        (Some(t), Some(m)) => format!("{t}: {m}"),
        (Some(t), None) => t.to_string(),
        (None, Some(m)) => m.to_string(),
        (None, None) => return None,
    };
    if let Some(p) = percentage {
        out = format!("{out} ({p}%)");
    }
    Some(out)
}

/// The phase of one `$/progress` work-done report (T732). Exhaustive: the
/// protocol defines exactly these three kinds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProgressKind {
    /// `"begin"`: a new task starts (carries its `title`).
    Begin,
    /// `"report"`: an update to a running task.
    Report,
    /// `"end"`: the task finished.
    End,
}

/// One decoded `$/progress` notification (T732), keyed by its `token` so the
/// client can track several concurrent tasks per server.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct ProgressUpdate {
    /// The task's token (a string or an integer in the protocol, normalized
    /// to a string).
    pub token: String,
    /// Which phase this report is.
    pub kind: ProgressKind,
    /// The task's title (normally sent only with `"begin"`).
    pub title: Option<String>,
    /// The optional detail message.
    pub message: Option<String>,
    /// The optional completion percentage, 0–100.
    pub percentage: Option<u64>,
}

/// Parse a `$/progress` notification's `params` into a [`ProgressUpdate`]
/// (T732), or `None` when it is not a work-done report (no token, or a
/// `value` without a recognized `kind`).
#[must_use]
pub fn parse_progress_update(params: &Value) -> Option<ProgressUpdate> {
    let token = match params.get("token")? {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        _ => return None,
    };
    let value = params.get("value")?;
    let kind = match value.get("kind").and_then(Value::as_str)? {
        "begin" => ProgressKind::Begin,
        "report" => ProgressKind::Report,
        "end" => ProgressKind::End,
        _ => return None,
    };
    let text = |key: &str| {
        value
            .get(key)
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    };
    Some(ProgressUpdate {
        token,
        kind,
        title: text("title"),
        message: text("message"),
        percentage: value.get("percentage").and_then(Value::as_u64),
    })
}

/// The capabilities a server advertised in its `initialize` result (T732):
/// every key of `capabilities` whose value is present and not `false`, with a
/// trailing `Provider` dropped for brevity (`hoverProvider` → `hover`),
/// sorted. Empty when the result carries no `capabilities` object.
#[must_use]
pub fn parse_capability_names(result: &Value) -> Vec<String> {
    let Some(caps) = result.get("capabilities").and_then(Value::as_object) else {
        return Vec::new();
    };
    let mut names: Vec<String> = caps
        .iter()
        .filter(|(_, v)| !matches!(v, Value::Null | Value::Bool(false)))
        .map(|(k, _)| k.strip_suffix("Provider").unwrap_or(k).to_string())
        .collect();
    names.sort();
    names
}

/// Parse a `textDocument/prepareRename` result into a placeholder decision.
///
/// - `None` — the server says this position cannot be renamed (a bare
///   `null` response, or `{"defaultBehavior": false}`).
/// - `Some(None)` — renameable, but the server left the placeholder text to
///   the client's own default (a bare `Range`, or
///   `{"defaultBehavior": true}`).
/// - `Some(Some(text))` — renameable, with the server's own placeholder
///   text (a `{"range": ..., "placeholder": "..."}` response).
#[must_use]
pub fn parse_prepare_rename(result: &Value) -> Option<Option<String>> {
    if result.is_null() {
        return None;
    }
    if let Some(default_behavior) = result.get("defaultBehavior").and_then(Value::as_bool) {
        return default_behavior.then_some(None);
    }
    if let Some(placeholder) = result.get("placeholder").and_then(Value::as_str) {
        return Some(Some(placeholder.to_string()));
    }
    // A bare `Range` (just `start`/`end`, no placeholder) -- still
    // renameable, no explicit placeholder text.
    Some(None)
}

/// Extract the plain text of a `textDocument/hover` result, or `None` when empty.
#[must_use]
pub fn parse_hover(result: &Value) -> Option<String> {
    let contents = result.get("contents")?;
    let text = hover_contents_text(contents);
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_string())
}

/// Flatten hover `contents` to text: a bare string, a `MarkupContent` `value`, or (for the legacy `MarkedString[]` form) the non-empty elements joined by newlines. Any other shape becomes the empty string. Markdown loses its code-fence lines (```` ```go ````), which the plain-text tooltip would otherwise show verbatim around every signature.
fn hover_contents_text(contents: &Value) -> String {
    match contents {
        // A bare string (markdown), or a MarkupContent { kind, value }.
        Value::String(s) => strip_code_fences(s),
        Value::Object(o) => {
            let value = o.get("value").and_then(Value::as_str).unwrap_or("");
            if o.get("kind").and_then(Value::as_str) == Some("plaintext") {
                value.to_string()
            } else {
                strip_code_fences(value)
            }
        }
        // MarkedString[] / mixed array: join each element's text.
        Value::Array(arr) => arr
            .iter()
            .map(hover_contents_text)
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

/// `markdown` without its fenced-code delimiter lines (```` ``` ```` or
/// `~~~`, with or without a language), keeping the code between them.
fn strip_code_fences(markdown: &str) -> String {
    markdown
        .lines()
        .filter(|line| {
            let t = line.trim_start();
            !(t.starts_with("```") || t.starts_with("~~~"))
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Parse a `textDocument/definition` result (`Location`, `Location[]`, or
/// `LocationLink[]`) into the first target location.
#[must_use]
pub fn parse_definition(result: &Value) -> Option<Location> {
    match result {
        Value::Object(_) => parse_location(result),
        Value::Array(arr) => arr.iter().find_map(parse_location),
        _ => None,
    }
}

/// A `completionItem/resolve` params body: the item to resolve (`label`, plus
/// the opaque `data` the server round-trips).
#[must_use]
pub fn completion_resolve_params(label: &str, data: Option<&Value>) -> Value {
    let mut item = json!({ "label": label });
    if let Some(d) = data {
        item["data"] = d.clone();
    }
    item
}

/// Parse a `completionItem/resolve` result into a one-block detail string
/// (`detail`, then `documentation`), or `None` when it adds nothing.
#[must_use]
pub fn parse_resolved_detail(result: &Value) -> Option<String> {
    let detail = result.get("detail").and_then(Value::as_str);
    let documentation = result.get("documentation").and_then(|d| {
        d.as_str()
            .or_else(|| d.get("value").and_then(Value::as_str))
    });
    match (detail, documentation) {
        (Some(d), Some(doc)) => Some(format!("{d}\n{doc}")),
        (Some(d), None) => Some(d.to_string()),
        (None, Some(doc)) => Some(doc.to_string()),
        (None, None) => None,
    }
}

/// One resolved code lens: `(line, title, command, arguments)`.
pub type CodeLens = (u32, String, String, Value);

/// A code lens the server sent without its command (T726), to be filled in
/// by `codeLens/resolve`: `(line, the lens object exactly as sent)`.
pub type UnresolvedLens = (u32, Value);

/// Parse a `textDocument/codeLens` result (`CodeLens[]`) into the lenses that
/// carry an invokable command: `(line, title, command, arguments)`.
#[must_use]
pub fn parse_code_lenses(result: &Value) -> Vec<CodeLens> {
    parse_code_lens_list(result).0
}

/// Parse a `textDocument/codeLens` result into its resolved lenses (those
/// that carry a command) and its unresolved ones (a range but no command
/// yet, kept verbatim for `codeLens/resolve`), T726.
#[must_use]
pub fn parse_code_lens_list(result: &Value) -> (Vec<CodeLens>, Vec<UnresolvedLens>) {
    let mut resolved = Vec::new();
    let mut unresolved = Vec::new();
    let Value::Array(arr) = result else {
        return (resolved, unresolved);
    };
    for lens in arr {
        if let Some(r) = parse_code_lens(lens) {
            resolved.push(r);
        } else if lens.get("command").is_none_or(Value::is_null)
            && let Some(line) = code_lens_line(lens)
        {
            unresolved.push((line, lens.clone()));
        }
    }
    (resolved, unresolved)
}

/// The 0-based line a code lens annotates (its range's start line).
#[must_use]
pub fn code_lens_line(lens: &Value) -> Option<u32> {
    u32::try_from(lens.get("range")?.get("start")?.get("line")?.as_u64()?).ok()
}

/// Parse one `CodeLens` object (a `textDocument/codeLens` element or a
/// `codeLens/resolve` result) into `(line, title, command, arguments)`, or
/// `None` when it has no command.
#[must_use]
pub fn parse_code_lens(lens: &Value) -> Option<CodeLens> {
    let line = code_lens_line(lens)?;
    let cmd = lens.get("command")?;
    let title = cmd.get("title")?.as_str()?.to_string();
    let command = cmd.get("command")?.as_str()?.to_string();
    let arguments = cmd
        .get("arguments")
        .cloned()
        .unwrap_or(Value::Array(Vec::new()));
    Some((line, title, command, arguments))
}

/// Parse the `WorkspaceEdit` from a server-initiated `workspace/applyEdit`
/// request's params (`{ edit: WorkspaceEdit, label? }`).
#[must_use]
pub fn parse_apply_edit(params: &Value) -> Vec<UriEdits> {
    params.get("edit").map_or_default(parse_workspace_edit)
}

/// Parse a `textDocument/foldingRange` result (`FoldingRange[]`) into
/// `(start_line, end_line)` pairs (0-based), keeping only multi-line ranges.
#[must_use]
pub fn parse_folding_ranges(result: &Value) -> Vec<(u32, u32)> {
    let Value::Array(arr) = result else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|r| {
            let start = u32::try_from(r.get("startLine")?.as_u64()?).ok()?;
            let end = u32::try_from(r.get("endLine")?.as_u64()?).ok()?;
            (end > start).then_some((start, end))
        })
        .collect()
}

/// Parse a `textDocument/linkedEditingRange` result into the ranges that should
/// be edited together (from the `ranges` array).
#[must_use]
pub fn parse_linked_editing_ranges(result: &Value) -> Vec<Range> {
    let Some(arr) = result.get("ranges").and_then(Value::as_array) else {
        return Vec::new();
    };
    arr.iter().filter_map(parse_range).collect()
}

/// Parse a `textDocument/documentHighlight` result (`DocumentHighlight[]`) into
/// the ranges to highlight.
#[must_use]
pub fn parse_document_highlights(result: &Value) -> Vec<Range> {
    let Value::Array(arr) = result else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|h| h.get("range").and_then(parse_range))
        .collect()
}

/// A `SelectionRangeParams` body querying the single position `(line, character)`.
#[must_use]
pub fn selection_range_params(uri: &str, line: u32, character: u32) -> Value {
    json!({
        "textDocument": { "uri": uri },
        "positions": [{ "line": line, "character": character }]
    })
}

/// Parse a `textDocument/selectionRange` result into the chain of ranges for the
/// first requested position, innermost first (following `parent` links).
#[must_use]
pub fn parse_selection_ranges(result: &Value) -> Vec<Range> {
    let mut ranges = Vec::new();
    let mut node = result.as_array().and_then(|a| a.first());
    while let Some(n) = node {
        if let Some(r) = n.get("range").and_then(parse_range) {
            ranges.push(r);
        }
        node = n.get("parent");
    }
    ranges
}

/// A `CodeActionParams` body for `[start, end)` with the overlapping
/// `diagnostics` (raw LSP objects) in the request context.
#[must_use]
pub fn code_action_params(
    uri: &str,
    start: (u32, u32),
    end: (u32, u32),
    diagnostics: &Value,
) -> Value {
    code_action_params_only(uri, start, end, diagnostics, &[])
}

/// Like [`code_action_params`], but asking the server for only the listed
/// `CodeActionKind`s (`context.only`), e.g. `["refactor"]` or
/// `["source.organizeImports"]`. An empty `only` asks for every kind.
#[must_use]
pub fn code_action_params_only(
    uri: &str,
    start: (u32, u32),
    end: (u32, u32),
    diagnostics: &Value,
    only: &[&str],
) -> Value {
    let mut context = json!({ "diagnostics": diagnostics });
    if !only.is_empty() {
        context["only"] = json!(only);
    }
    json!({
        "textDocument": { "uri": uri },
        "range": {
            "start": { "line": start.0, "character": start.1 },
            "end": { "line": end.0, "character": end.1 }
        },
        "context": context
    })
}

/// Parse a `textDocument/codeAction` result (`(Command | CodeAction)[]`) into
/// `(title, workspace_edit)` pairs. Actions that carry only a command (no inline
/// edit) yield an empty edit list.
#[must_use]
pub fn parse_code_actions(result: &Value) -> Vec<CodeActionEdit> {
    let Value::Array(arr) = result else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|item| {
            let title = item.get("title")?.as_str()?.to_string();
            let edit = item.get("edit").map_or_default(parse_workspace_edit);
            Some((title, edit))
        })
        .collect()
}

/// Parse a `textDocument/rename` `WorkspaceEdit` result into per-file edits:
/// `(uri, [(range, new_text)])`. Handles both the `changes` map and the
/// `documentChanges` array shapes.
#[must_use]
pub fn parse_workspace_edit(result: &Value) -> Vec<UriEdits> {
    let mut out = Vec::new();
    if let Some(Value::Object(changes)) = result.get("changes") {
        for (uri, edits) in changes {
            out.push((uri.clone(), parse_text_edits(edits)));
        }
    }
    if let Some(Value::Array(doc_changes)) = result.get("documentChanges") {
        for dc in doc_changes {
            if let Some(uri) = dc
                .get("textDocument")
                .and_then(|td| td.get("uri"))
                .and_then(Value::as_str)
                && let Some(edits) = dc.get("edits")
            {
                out.push((uri.to_string(), parse_text_edits(edits)));
            }
        }
    }
    out.retain(|(_, edits)| !edits.is_empty());
    out
}

/// Parse a `textDocument/documentSymbol` result into `(line, character, name)`
/// in document order. Handles both the hierarchical `DocumentSymbol[]` (with
/// nested `children`) and the flat `SymbolInformation[]` shapes.
#[must_use]
pub fn parse_document_symbols(result: &Value) -> Vec<(u32, u32, String)> {
    let mut out = Vec::new();
    if let Value::Array(arr) = result {
        for item in arr {
            collect_symbol(item, &mut out);
        }
    }
    out
}

/// Collect a symbol and, recursively, its `children` into `out` as `(line, character, name)`. Handles both `DocumentSymbol` (`selectionRange`, falling back to `range`) and flat `SymbolInformation` (`location.range`); an item without a usable range is skipped but its children are still visited.
fn collect_symbol(item: &Value, out: &mut Vec<(u32, u32, String)>) {
    let Some(name) = item.get("name").and_then(Value::as_str) else {
        return;
    };
    // DocumentSymbol uses `selectionRange`/`range`; SymbolInformation nests under
    // `location.range`.
    let range = item
        .get("selectionRange")
        .or_else(|| item.get("range"))
        .or_else(|| item.get("location").and_then(|l| l.get("range")))
        .and_then(parse_range);
    if let Some(range) = range {
        out.push((range.start.line, range.start.character, name.to_string()));
    }
    if let Some(Value::Array(children)) = item.get("children") {
        for child in children {
            collect_symbol(child, out);
        }
    }
}

/// Parse a `workspace/symbol` result (`SymbolInformation[]` / `WorkspaceSymbol[]`)
/// into `(uri, line, character, name)`.
#[must_use]
pub fn parse_workspace_symbols(result: &Value) -> Vec<(String, u32, u32, String)> {
    let Value::Array(arr) = result else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|item| {
            let name = item.get("name")?.as_str()?.to_string();
            let location = item.get("location")?;
            let uri = location.get("uri")?.as_str()?.to_string();
            let range = location
                .get("range")
                .and_then(parse_range)
                .unwrap_or_default();
            Some((uri, range.start.line, range.start.character, name))
        })
        .collect()
}

/// Parse a `textDocument/signatureHelp` result into a one-line summary of the
/// active signature (with the active parameter, when reported).
#[must_use]
pub fn parse_signature_help(result: &Value) -> Option<String> {
    let sigs = result.get("signatures")?.as_array()?;
    if sigs.is_empty() {
        return None;
    }
    let active = result
        .get("activeSignature")
        .and_then(Value::as_u64)
        .and_then(|n| usize::try_from(n).ok())
        .unwrap_or(0);
    let sig = sigs.get(active).or_else(|| sigs.first())?;
    let label = sig.get("label")?.as_str()?.to_string();
    let active_param = sig
        .get("activeParameter")
        .or_else(|| result.get("activeParameter"))
        .and_then(Value::as_u64)
        .and_then(|n| usize::try_from(n).ok());
    if let Some(p) = active_param
        && let Some(param) = sig
            .get("parameters")
            .and_then(Value::as_array)
            .and_then(|ps| ps.get(p))
        && let Some(plabel) = param.get("label").and_then(Value::as_str)
    {
        return Some(format!("{label}\n→ {plabel}"));
    }
    Some(label)
}

/// Parse a `textDocument/formatting`/`rangeFormatting` result (`TextEdit[]`)
/// into `(range, new_text)` pairs, in document order.
#[must_use]
pub fn parse_text_edits(result: &Value) -> Vec<(crate::Range, String)> {
    let Value::Array(arr) = result else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|e| {
            let range = parse_range(e.get("range")?)?;
            let new_text = e.get("newText")?.as_str()?.to_string();
            Some((range, new_text))
        })
        .collect()
}

/// Parse a `textDocument/references`/`implementation`/`typeDefinition` result
/// (`Location`, `Location[]`, or `LocationLink[]`) into all target locations.
#[must_use]
pub fn parse_locations(result: &Value) -> Vec<Location> {
    match result {
        Value::Object(_) => parse_location(result).into_iter().collect(),
        Value::Array(arr) => arr.iter().filter_map(parse_location).collect(),
        _ => Vec::new(),
    }
}

/// Parse a `LocationLink` (`targetUri` with `targetSelectionRange`, else `targetRange`) or a plain `Location` (`uri`/`range`) into a [`Location`]. A missing or malformed range defaults to the start of the file rather than dropping the result.
fn parse_location(v: &Value) -> Option<Location> {
    // A LocationLink uses targetUri / targetSelectionRange; a Location uses
    // uri / range.
    if let Some(uri) = v.get("targetUri").and_then(Value::as_str) {
        let range = v
            .get("targetSelectionRange")
            .or_else(|| v.get("targetRange"))
            .and_then(parse_range)
            .unwrap_or_default();
        return Some(Location {
            uri: uri.to_string(),
            range,
        });
    }
    let uri = v.get("uri")?.as_str()?.to_string();
    let range = v.get("range").and_then(parse_range).unwrap_or_default();
    Some(Location { uri, range })
}

/// The first item of a `textDocument/prepareCallHierarchy` or
/// `textDocument/prepareTypeHierarchy` result (the symbol to query), cloned
/// for round-tripping to `callHierarchy/*` or `typeHierarchy/*` (T620).
#[must_use]
pub fn first_hierarchy_item(result: &Value) -> Option<Value> {
    result.as_array()?.first().cloned()
}

/// A call- or type-hierarchy item's own location: its `uri` at its
/// `selectionRange` (the name), else its whole `range` (T620).
fn hierarchy_item_location(item: &Value) -> Option<Location> {
    let uri = item.get("uri").and_then(Value::as_str)?.to_string();
    let range = item
        .get("selectionRange")
        .and_then(parse_range)
        .or_else(|| item.get("range").and_then(parse_range))
        .unwrap_or_default();
    Some(Location { uri, range })
}

/// Parse a `callHierarchy/outgoingCalls` result into the callees' locations
/// (T620): each `to` item's `uri` at its `selectionRange` (else `range`). The
/// `fromRanges` are call sites inside the function already on screen, so the
/// list points at what is called instead.
#[must_use]
pub fn parse_outgoing_calls(result: &Value) -> Vec<Location> {
    result.as_array().map_or_default(|arr| {
        arr.iter()
            .filter_map(|call| hierarchy_item_location(call.get("to")?))
            .collect()
    })
}

/// Parse a `typeHierarchy/supertypes` or `typeHierarchy/subtypes` result
/// (`TypeHierarchyItem[]`) into each type's location (T620).
#[must_use]
pub fn parse_type_hierarchy_items(result: &Value) -> Vec<Location> {
    result
        .as_array()
        .map_or_default(|arr| arr.iter().filter_map(hierarchy_item_location).collect())
}

/// The `{ "item": item }` params of every call- and type-hierarchy follow-up
/// request (T620).
#[must_use]
pub fn hierarchy_item_params(item: &Value) -> Value {
    json!({ "item": item })
}

/// Parse a `callHierarchy/incomingCalls` result into the call-site locations:
/// each caller's `fromRanges` (falling back to its `selectionRange`/`range`).
#[must_use]
pub fn parse_incoming_calls(result: &Value) -> Vec<Location> {
    let Some(arr) = result.as_array() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for call in arr {
        let Some(from) = call.get("from") else {
            continue;
        };
        let Some(uri) = from.get("uri").and_then(Value::as_str) else {
            continue;
        };
        let range = call
            .get("fromRanges")
            .and_then(Value::as_array)
            .and_then(|r| r.first())
            .and_then(parse_range)
            .or_else(|| from.get("selectionRange").and_then(parse_range))
            .or_else(|| from.get("range").and_then(parse_range))
            .unwrap_or_default();
        out.push(Location {
            uri: uri.to_string(),
            range,
        });
    }
    out
}

/// Parse a `textDocument/completion` result (`CompletionItem[]` or a
/// `CompletionList` `{ isIncomplete, items: [...] }`) into a
/// [`CompletionList`] (T612: a bare array is complete).
#[must_use]
pub fn parse_completion(result: &Value) -> CompletionList {
    let (items, is_incomplete) = match result {
        Value::Array(arr) => (arr.as_slice(), false),
        Value::Object(o) => (
            o.get("items")
                .and_then(Value::as_array)
                .map_or(&[][..], |a| a.as_slice()),
            o.get("isIncomplete")
                .and_then(Value::as_bool)
                .unwrap_or(false),
        ),
        _ => (&[][..], false),
    };
    CompletionList::new(
        items.iter().filter_map(parse_completion_item).collect(),
        is_incomplete,
    )
}

/// Parse one completion item, preferring the explicit `textEdit` text, then `insertText`, then the label as what to insert.
fn parse_completion_item(v: &Value) -> Option<CompletionItem> {
    let label = v.get("label")?.as_str()?.to_string();
    let text_edit = v.get("textEdit");
    // Prefer an explicit textEdit/insertText; otherwise insert the label.
    let insert_text = text_edit
        .and_then(|e| e.get("newText"))
        .and_then(Value::as_str)
        .or_else(|| v.get("insertText").and_then(Value::as_str))
        .unwrap_or(&label)
        .to_string();
    // A `TextEdit` has `range`; an `InsertReplaceEdit` has `insert`/`replace`
    // -- take the insert range, the LSP default insert mode.
    let range = text_edit.and_then(|e| {
        e.get("range")
            .or_else(|| e.get("insert"))
            .and_then(parse_range)
    });
    let additional_edits = v
        .get("additionalTextEdits")
        .map_or_default(parse_text_edits);
    let string = |key: &str| v.get(key).and_then(Value::as_str).map(str::to_string);
    let commit_chars = v
        .get("commitCharacters")
        .and_then(Value::as_array)
        .map_or_default(|a| {
            a.iter()
                .filter_map(|c| c.as_str().map(str::to_string))
                .collect()
        });
    Some(CompletionItem {
        detail: string("detail"),
        filter_text: string("filterText"),
        sort_text: string("sortText"),
        data: v.get("data").cloned(),
        range,
        additional_edits,
        kind: v
            .get("kind")
            .and_then(Value::as_u64)
            .and_then(|k| u32::try_from(k).ok()),
        commit_chars,
        insert_text_format: v
            .get("insertTextFormat")
            .and_then(Value::as_u64)
            .and_then(|f| u32::try_from(f).ok()),
        label,
        insert_text,
    })
}

/// The server's completion trigger characters, read from an `initialize`
/// result (`capabilities.completionProvider.triggerCharacters`, T612) —
/// typing one asks for completion even outside a word (e.g. `.`). Empty
/// when the server lists none.
#[must_use]
pub fn parse_completion_trigger_characters(result: &Value) -> Vec<String> {
    result
        .get("capabilities")
        .and_then(|c| c.get("completionProvider"))
        .and_then(|p| p.get("triggerCharacters"))
        .and_then(Value::as_array)
        .map_or_default(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect()
        })
}

/// A `textDocument/completion` params body with a `CompletionContext`
/// (T612): `trigger` is the trigger character that prompted the request
/// (`triggerKind` 2), `for_incomplete` re-requests an incomplete list
/// (`triggerKind` 3), and neither is an explicit or identifier-typed
/// invocation (`triggerKind` 1).
#[must_use]
pub fn completion_params(
    uri: &str,
    line: u32,
    character: u32,
    trigger: Option<char>,
    for_incomplete: bool,
) -> Value {
    let mut params = position_params(uri, line, character);
    let context = match (trigger, for_incomplete) {
        (_, true) => json!({ "triggerKind": 3 }),
        (Some(c), false) => json!({ "triggerKind": 2, "triggerCharacter": c.to_string() }),
        (None, false) => json!({ "triggerKind": 1 }),
    };
    params["context"] = context;
    params
}

/// Parse an LSP `Position`; `None` if a field is missing or does not fit `u32` (negative included).
fn parse_position(v: &Value) -> Option<Position> {
    Some(Position {
        line: u32::try_from(v.get("line")?.as_i64()?).ok()?,
        character: u32::try_from(v.get("character")?.as_i64()?).ok()?,
    })
}

/// Parse an LSP `Range` from its `start` and `end` positions.
fn parse_range(v: &Value) -> Option<Range> {
    Some(Range {
        start: parse_position(v.get("start")?)?,
        end: parse_position(v.get("end")?)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_action_params_carry_the_only_filter_when_given() {
        let none = code_action_params("file:///a.rs", (0, 0), (1, 0), &json!([]));
        assert!(none["context"].get("only").is_none());
        let p = code_action_params_only(
            "file:///a.rs",
            (0, 0),
            (1, 0),
            &json!([]),
            &["refactor", "source.organizeImports"],
        );
        assert_eq!(
            p["context"]["only"],
            json!(["refactor", "source.organizeImports"])
        );
        assert_eq!(p["range"]["end"]["line"], 1);
    }

    #[test]
    fn incoming_calls_parse_to_call_sites() {
        let prep = json!([{ "name": "f", "uri": "file:///a.rs", "kind": 12,
            "range": {"start":{"line":1,"character":0},"end":{"line":1,"character":1}},
            "selectionRange": {"start":{"line":1,"character":3},"end":{"line":1,"character":4}} }]);
        assert!(first_hierarchy_item(&prep).is_some());
        assert!(first_hierarchy_item(&Value::Null).is_none());

        let incoming = json!([{
            "from": { "name": "caller", "uri": "file:///b.rs", "kind": 12,
                "range": {"start":{"line":9,"character":0},"end":{"line":9,"character":1}},
                "selectionRange": {"start":{"line":9,"character":0},"end":{"line":9,"character":6}} },
            "fromRanges": [ {"start":{"line":5,"character":4},"end":{"line":5,"character":9}} ]
        }]);
        let calls = parse_incoming_calls(&incoming);
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].uri, "file:///b.rs");
        assert_eq!(calls[0].range.start.line, 5, "uses the call-site fromRange");
        assert_eq!(calls[0].range.start.character, 4);
    }

    #[test]
    fn request_and_notification_envelopes() {
        let req = request(7, "textDocument/hover", &json!({}));
        assert_eq!(req["id"], 7);
        assert_eq!(req["method"], "textDocument/hover");
        let note = notification("initialized", &json!({}));
        assert!(note.get("id").is_none());
    }

    #[test]
    fn diagnostics_round_trip() {
        let params = json!({
            "uri": "file:///x.rs",
            "diagnostics": [
                { "range": {"start": {"line": 1, "character": 2}, "end": {"line": 1, "character": 5}},
                  "severity": 1, "message": "boom", "source": "rustc" },
                { "range": {"start": {"line": 0, "character": 0}, "end": {"line": 0, "character": 1}},
                  "severity": 2, "message": "careful" }
            ]
        });
        let (uri, diags) = parse_diagnostics(&params).unwrap();
        assert_eq!(uri, "file:///x.rs");
        assert_eq!(diags.len(), 2);
        assert_eq!(diags[0].severity, Severity::Error);
        assert_eq!(diags[0].message, "boom");
        assert_eq!(diags[0].range.start.line, 1);
        assert_eq!(diags[1].severity, Severity::Warning);
        assert!(diags[0].related.is_empty());
        assert!(diags[1].related.is_empty());
    }

    #[test]
    fn diagnostics_carry_related_information() {
        let params = json!({
            "uri": "file:///x.rs",
            "diagnostics": [{
                "range": {"start": {"line": 1, "character": 2}, "end": {"line": 1, "character": 5}},
                "severity": 1, "message": "duplicate definition",
                "relatedInformation": [
                    { "location": { "uri": "file:///y.rs",
                        "range": {"start": {"line": 4, "character": 0}, "end": {"line": 4, "character": 3}} },
                      "message": "previous definition here" },
                    // A malformed entry (no `message`) is skipped, not fatal to the rest.
                    { "location": { "uri": "file:///z.rs",
                        "range": {"start": {"line": 0, "character": 0}, "end": {"line": 0, "character": 1}} } }
                ]
            }]
        });
        let (_, diags) = parse_diagnostics(&params).unwrap();
        assert_eq!(diags[0].related.len(), 1);
        assert_eq!(diags[0].related[0].0.uri, "file:///y.rs");
        assert_eq!(diags[0].related[0].0.range.start.line, 4);
        assert_eq!(diags[0].related[0].1, "previous definition here");
    }

    #[test]
    fn prepare_rename_distinguishes_the_three_outcomes() {
        assert_eq!(
            parse_prepare_rename(&Value::Null),
            None,
            "null: not renameable"
        );
        assert_eq!(
            parse_prepare_rename(&json!({"defaultBehavior": false})),
            None
        );
        assert_eq!(
            parse_prepare_rename(&json!({"defaultBehavior": true})),
            Some(None),
            "renameable, client picks its own placeholder"
        );
        assert_eq!(
            parse_prepare_rename(
                &json!({"start": {"line": 0, "character": 0}, "end": {"line": 0, "character": 3}})
            ),
            Some(None),
            "a bare Range: still renameable, no explicit placeholder"
        );
        assert_eq!(
            parse_prepare_rename(&json!({
                "range": {"start": {"line": 0, "character": 0}, "end": {"line": 0, "character": 3}},
                "placeholder": "foo"
            })),
            Some(Some("foo".to_string()))
        );
    }

    #[test]
    fn capabilities_declare_prepare_rename_and_related_information() {
        let params = initialize_params(None, &[]);
        let text_document = &params["capabilities"]["textDocument"];
        assert_eq!(text_document["rename"]["prepareSupport"], true);
        assert_eq!(
            text_document["publishDiagnostics"]["relatedInformation"],
            true
        );
    }

    #[test]
    fn capabilities_declare_pull_diagnostics_and_progress() {
        let params = initialize_params(None, &[]);
        assert_eq!(
            params["capabilities"]["textDocument"]["diagnostic"],
            json!({ "relatedDocumentSupport": true })
        );
        assert_eq!(
            params["capabilities"]["workspace"]["diagnostics"]["refreshSupport"],
            true
        );
        assert_eq!(
            params["capabilities"]["textDocument"]["typeHierarchy"],
            json!({})
        );
        assert_eq!(params["capabilities"]["window"]["workDoneProgress"], true);
    }

    #[test]
    fn document_diagnostic_params_carry_the_previous_result_id() {
        let first = document_diagnostic_params("file:///a.rs", None);
        assert_eq!(first, json!({ "textDocument": { "uri": "file:///a.rs" } }));
        let next = document_diagnostic_params("file:///a.rs", Some("r1"));
        assert_eq!(next["previousResultId"], "r1");
    }

    #[test]
    fn diagnostic_provider_is_read_from_initialize() {
        let on = json!({ "capabilities": { "diagnosticProvider": {
            "interFileDependencies": false, "workspaceDiagnostics": false } } });
        assert!(parse_diagnostic_provider(&on));
        assert!(parse_diagnostic_provider(
            &json!({ "capabilities": { "diagnosticProvider": true } })
        ));
        assert!(!parse_diagnostic_provider(
            &json!({ "capabilities": { "diagnosticProvider": null } })
        ));
        assert!(!parse_diagnostic_provider(&json!({ "capabilities": {} })));
    }

    #[test]
    fn full_document_diagnostic_report_parses_items_and_result_id() {
        let result = json!({ "kind": "full", "resultId": "r1", "items": [
            { "range": {"start":{"line":0,"character":0},"end":{"line":0,"character":3}},
              "severity": 2, "message": "pulled" } ] });
        let (main, related) = parse_document_diagnostic_report(&result).expect("a report");
        assert!(matches!(
            main,
            DiagnosticReport::Full {
                result_id: Some(ref id),
                ref items,
            } if id == "r1"
                && items.len() == 1
                && items[0].message == "pulled"
                && items[0].severity == Severity::Warning
        ));
        assert!(related.is_empty());
    }

    #[test]
    fn unchanged_and_related_document_reports_parse() {
        let result = json!({ "kind": "unchanged", "resultId": "r2", "relatedDocuments": {
            "file:///h.rs": { "kind": "full", "items": [] },
            "file:///g.rs": { "kind": "unchanged", "resultId": "g1" },
            "file:///bad.rs": { "kind": "unchanged" } } });
        let (main, mut related) = parse_document_diagnostic_report(&result).expect("a report");
        assert!(matches!(main, DiagnosticReport::Unchanged { ref result_id } if result_id == "r2"));
        related.sort_by(|a, b| a.0.cmp(&b.0));
        assert_eq!(
            related.len(),
            2,
            "an unchanged report with no id is skipped"
        );
        assert!(matches!(
            &related[0],
            (uri, DiagnosticReport::Unchanged { result_id }) if uri == "file:///g.rs" && result_id == "g1"
        ));
        assert!(matches!(
            &related[1],
            (uri, DiagnosticReport::Full { items, result_id: None }) if uri == "file:///h.rs" && items.is_empty()
        ));
        assert!(parse_document_diagnostic_report(&Value::Null).is_none());
        assert!(parse_document_diagnostic_report(&json!({ "kind": "other" })).is_none());
    }

    #[test]
    fn outgoing_calls_and_type_hierarchy_items_parse_to_their_own_locations() {
        let outgoing = json!([{
            "to": { "name": "callee", "uri": "file:///c.rs", "kind": 12,
                "range": {"start":{"line":3,"character":0},"end":{"line":5,"character":1}},
                "selectionRange": {"start":{"line":3,"character":3},"end":{"line":3,"character":9}} },
            "fromRanges": [ {"start":{"line":1,"character":4},"end":{"line":1,"character":10}} ]
        }, { "fromRanges": [] }]);
        let calls = parse_outgoing_calls(&outgoing);
        assert_eq!(calls.len(), 1, "an entry with no `to` is skipped");
        assert_eq!(calls[0].uri, "file:///c.rs");
        assert_eq!(
            calls[0].range.start.line, 3,
            "the callee, not the call site"
        );
        assert_eq!(calls[0].range.start.character, 3);

        let types = json!([
            { "name": "Base", "uri": "file:///t.rs", "kind": 5,
              "range": {"start":{"line":7,"character":0},"end":{"line":9,"character":1}} },
            { "name": "Other", "uri": "file:///u.rs", "kind": 5,
              "range": {"start":{"line":1,"character":0},"end":{"line":2,"character":1}},
              "selectionRange": {"start":{"line":1,"character":6},"end":{"line":1,"character":11}} }
        ]);
        let items = parse_type_hierarchy_items(&types);
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].range.start.line, 7, "falls back to `range`");
        assert_eq!(
            items[1].range.start.character, 6,
            "prefers `selectionRange`"
        );
        assert!(parse_type_hierarchy_items(&Value::Null).is_empty());
        assert_eq!(
            hierarchy_item_params(&json!({"name": "f"})),
            json!({"item": {"name": "f"}})
        );
    }

    /// T902: without literal support rust-analyzer offered no code actions
    /// and clangd sent its fixes as commands only it can run.
    #[test]
    fn initialize_params_ask_for_code_action_literals() {
        let params = initialize_params(None, &[]);
        let code_action = &params["capabilities"]["textDocument"]["codeAction"];
        let kinds = code_action["codeActionLiteralSupport"]["codeActionKind"]["valueSet"]
            .as_array()
            .unwrap();
        for kind in ["quickfix", "refactor", "source"] {
            assert!(kinds.contains(&json!(kind)), "{kind}");
        }
        assert_eq!(code_action["isPreferredSupport"], true);
    }

    #[test]
    fn initialize_params_with_no_folders_sends_null_root_and_folders() {
        let params = initialize_params(None, &[]);
        assert_eq!(params["rootUri"], Value::Null);
        assert_eq!(params["workspaceFolders"], Value::Null);
        assert_eq!(
            params["capabilities"]["workspace"]["workspaceFolders"],
            true
        );
    }

    #[test]
    fn initialize_params_sends_every_folder_and_the_first_as_root() {
        let folders = vec![
            ("file:///a".to_string(), "a".to_string()),
            ("file:///b".to_string(), "b".to_string()),
        ];
        let params = initialize_params(None, &folders);
        assert_eq!(params["rootUri"], "file:///a");
        assert_eq!(
            params["workspaceFolders"],
            json!([
                {"uri": "file:///a", "name": "a"},
                {"uri": "file:///b", "name": "b"}
            ])
        );
    }

    #[test]
    fn workspace_folders_change_support_reads_change_notifications() {
        assert!(!parse_workspace_folders_change_support(&json!({})));
        assert!(!parse_workspace_folders_change_support(&json!({
            "capabilities": {}
        })));
        assert!(!parse_workspace_folders_change_support(&json!({
            "capabilities": {"workspace": {"workspaceFolders": {"supported": true}}}
        })));
        assert!(!parse_workspace_folders_change_support(&json!({
            "capabilities": {"workspace": {"workspaceFolders": {
                "supported": true, "changeNotifications": false
            }}}
        })));
        assert!(parse_workspace_folders_change_support(&json!({
            "capabilities": {"workspace": {"workspaceFolders": {
                "supported": true, "changeNotifications": true
            }}}
        })));
        assert!(
            parse_workspace_folders_change_support(&json!({
                "capabilities": {"workspace": {"workspaceFolders": {
                    "supported": true, "changeNotifications": "some-registration-id"
                }}}
            })),
            "a registration-id string also means yes, per spec"
        );
    }

    #[test]
    fn did_change_workspace_folders_params_names_added_and_removed() {
        let params = did_change_workspace_folders_params(
            &[("file:///new".to_string(), "new".to_string())],
            &[("file:///old".to_string(), "old".to_string())],
        );
        assert_eq!(
            params,
            json!({
                "event": {
                    "added": [{"uri": "file:///new", "name": "new"}],
                    "removed": [{"uri": "file:///old", "name": "old"}]
                }
            })
        );
    }

    #[test]
    fn workspace_diagnostics_parse_full_reports_and_skip_unchanged() {
        let result = json!({
            "items": [
                { "uri": "file:///a.rs", "kind": "full", "items": [
                    { "range": {"start": {"line": 0, "character": 0}, "end": {"line": 0, "character": 1}},
                      "severity": 1, "message": "boom" }
                ]},
                { "uri": "file:///b.rs", "kind": "unchanged", "resultId": "abc" },
                { "uri": "file:///c.rs", "kind": "full", "items": [] }
            ]
        });
        let pairs = parse_workspace_diagnostics(&result);
        assert_eq!(pairs.len(), 2, "the unchanged report is skipped");
        assert_eq!(pairs[0].0, "file:///a.rs");
        assert_eq!(pairs[0].1.len(), 1);
        assert_eq!(pairs[0].1[0].message, "boom");
        assert_eq!(pairs[1].0, "file:///c.rs");
        assert!(pairs[1].1.is_empty());
    }

    #[test]
    fn progress_update_reads_token_kind_and_fields() {
        let begin = parse_progress_update(&json!({
            "token": "ra/index",
            "value": {"kind": "begin", "title": "Indexing", "percentage": 0}
        }))
        .unwrap();
        assert_eq!(begin.token, "ra/index");
        assert_eq!(begin.kind, ProgressKind::Begin);
        assert_eq!(begin.title.as_deref(), Some("Indexing"));
        assert_eq!(begin.percentage, Some(0));
        let report = parse_progress_update(&json!({
            "token": 7,
            "value": {"kind": "report", "message": "3/9 crates"}
        }))
        .unwrap();
        assert_eq!(report.token, "7");
        assert_eq!(report.kind, ProgressKind::Report);
        assert_eq!(report.message.as_deref(), Some("3/9 crates"));
        let end = parse_progress_update(&json!({"token": 7, "value": {"kind": "end"}})).unwrap();
        assert_eq!(end.kind, ProgressKind::End);
        assert!(parse_progress_update(&json!({"value": {"kind": "end"}})).is_none());
        assert!(parse_progress_update(&json!({"token": 1, "value": {"kind": "x"}})).is_none());
    }

    #[test]
    fn capability_names_skip_false_and_drop_provider_suffix() {
        let result = json!({"capabilities": {
            "hoverProvider": true,
            "renameProvider": {"prepareProvider": true},
            "codeLensProvider": false,
            "textDocumentSync": 2,
            "foldingRangeProvider": null
        }});
        assert_eq!(
            parse_capability_names(&result),
            ["hover", "rename", "textDocumentSync"]
        );
        assert_eq!(parse_capability_names(&json!({})), Vec::<String>::new());
    }

    #[test]
    fn progress_formats_title_message_and_percentage() {
        assert_eq!(
            parse_progress(&json!({"value": {"kind": "begin", "title": "Indexing"}})),
            Some("Indexing".to_string())
        );
        assert_eq!(
            parse_progress(&json!({"value": {"kind": "report", "message": "3/10 crates"}})),
            Some("3/10 crates".to_string())
        );
        assert_eq!(
            parse_progress(&json!({"value": {
                "kind": "report", "title": "Indexing", "message": "3/10 crates", "percentage": 30
            }})),
            Some("Indexing: 3/10 crates (30%)".to_string())
        );
        assert_eq!(
            parse_progress(&json!({"value": {"kind": "end"}})),
            None,
            "an end report has nothing left to show"
        );
        assert_eq!(parse_progress(&json!({"value": {"kind": "begin"}})), None);
    }

    #[test]
    fn semantic_tokens_legend_reads_token_types() {
        let result = json!({"capabilities": {"semanticTokensProvider": {
            "legend": {"tokenTypes": ["variable", "function"], "tokenModifiers": []},
            "full": true
        }}});
        assert_eq!(
            parse_semantic_tokens_legend(&result),
            vec!["variable".to_string(), "function".to_string()]
        );
        assert_eq!(
            parse_semantic_tokens_legend(&json!({})),
            [] as [std::string::String; 0]
        );
    }

    #[test]
    fn semantic_tokens_decode_relative_deltas() {
        let legend = vec!["variable".to_string(), "function".to_string()];
        // Token 1: line 2, char 5, length 3, type 1 ("function"), no modifiers.
        // Token 2: same line (deltaLine 0), char 5+4=9, length 6, type 0 ("variable").
        // Token 3: deltaLine 1 -> line 3, char reset to the given deltaStartChar 0.
        let result = json!({"data": [
            2, 5, 3, 1, 0,
            0, 4, 6, 0, 0,
            1, 0, 4, 0, 0
        ]});
        let tokens = parse_semantic_tokens(&result, &legend);
        assert_eq!(tokens.len(), 3);
        assert_eq!(
            tokens[0],
            SemanticToken {
                line: 2,
                character: 5,
                length: 3,
                token_type: "function".into()
            }
        );
        assert_eq!(
            tokens[1],
            SemanticToken {
                line: 2,
                character: 9,
                length: 6,
                token_type: "variable".into()
            }
        );
        assert_eq!(
            tokens[2],
            SemanticToken {
                line: 3,
                character: 0,
                length: 4,
                token_type: "variable".into()
            }
        );
    }

    #[test]
    fn semantic_tokens_skip_out_of_range_types_and_malformed_data() {
        let legend = vec!["variable".to_string()];
        // Type index 5 doesn't exist in a 1-element legend -- skipped.
        let result = json!({"data": [0, 0, 3, 5, 0]});
        assert_eq!(
            parse_semantic_tokens(&result, &legend),
            [] as [SemanticToken; 0]
        );
        assert_eq!(
            parse_semantic_tokens(&json!({}), &legend),
            [] as [SemanticToken; 0]
        );
    }

    #[test]
    fn capabilities_declare_semantic_tokens_full_requests() {
        let params = initialize_params(None, &[]);
        let semantic = &params["capabilities"]["textDocument"]["semanticTokens"];
        assert_eq!(semantic["requests"]["full"]["delta"], true);
        assert_eq!(semantic["requests"]["range"], true);
        assert!(
            semantic["tokenTypes"]
                .as_array()
                .unwrap()
                .contains(&json!("function"))
        );
    }

    #[test]
    fn incremental_did_change_carries_ranged_changes() {
        let change = crate::sync::ContentChange {
            range: Range {
                start: Position {
                    line: 1,
                    character: 2,
                },
                end: Position {
                    line: 1,
                    character: 4,
                },
            },
            text: "xy".into(),
        };
        let params = did_change_incremental_params("file:///a.rs", 7, &[change]);
        assert_eq!(params["textDocument"]["version"], 7);
        let c = &params["contentChanges"][0];
        assert_eq!(c["range"]["start"], json!({ "line": 1, "character": 2 }));
        assert_eq!(c["range"]["end"], json!({ "line": 1, "character": 4 }));
        assert_eq!(c["text"], "xy");
    }

    #[test]
    fn semantic_tokens_support_reads_range_and_delta() {
        let support = |provider: Value| {
            parse_semantic_tokens_support(
                &json!({ "capabilities": { "semanticTokensProvider": provider } }),
            )
        };
        assert_eq!(
            support(json!({ "full": { "delta": true }, "range": true })),
            SemanticTokensSupport {
                range: true,
                delta: true
            }
        );
        assert_eq!(
            support(json!({ "full": true, "range": {} })),
            SemanticTokensSupport {
                range: true,
                delta: false
            }
        );
        assert_eq!(
            support(json!({ "full": true })),
            SemanticTokensSupport::default()
        );
        assert_eq!(
            parse_semantic_tokens_support(&json!({})),
            SemanticTokensSupport::default()
        );
    }

    #[test]
    fn semantic_tokens_range_and_delta_params() {
        let range = Range {
            start: Position {
                line: 3,
                character: 0,
            },
            end: Position {
                line: 40,
                character: 0,
            },
        };
        let p = semantic_tokens_range_params("file:///a.rs", range);
        assert_eq!(p["range"]["end"]["line"], 40);
        let p = semantic_tokens_delta_params("file:///a.rs", "r1");
        assert_eq!(p["previousResultId"], "r1");
    }

    #[test]
    fn semantic_tokens_delta_edits_apply_to_the_previous_data() {
        let reply = parse_semantic_tokens_reply(&json!({
            "resultId": "2",
            "edits": [
                { "start": 5, "deleteCount": 5 },
                { "start": 0, "deleteCount": 1, "data": [1] }
            ]
        }))
        .unwrap();
        let edits = vec![
            SemanticTokensEdit {
                start: 5,
                delete_count: 5,
                data: Vec::new(),
            },
            SemanticTokensEdit {
                start: 0,
                delete_count: 1,
                data: vec![1],
            },
        ];
        assert_eq!(
            reply,
            SemanticTokensReply::Edits {
                result_id: Some("2".into()),
                edits: edits.clone(),
            }
        );
        let previous = [0, 0, 3, 0, 0, 1, 2, 3, 1, 0];
        assert_eq!(
            apply_semantic_tokens_edits(&previous, &edits),
            Some(vec![1, 0, 3, 0, 0])
        );
        // An edit past the end means the client must ask for everything.
        let bad = [SemanticTokensEdit {
            start: 9,
            delete_count: 5,
            data: Vec::new(),
        }];
        assert_eq!(apply_semantic_tokens_edits(&previous, &bad), None);
        assert_eq!(
            parse_semantic_tokens_reply(&json!({ "resultId": "1", "data": [0, 0, 1, 0, 0] })),
            Some(SemanticTokensReply::Data {
                result_id: Some("1".into()),
                data: vec![0, 0, 1, 0, 0]
            })
        );
        assert_eq!(parse_semantic_tokens_reply(&Value::Null), None);
    }

    #[test]
    fn hover_markdown_loses_its_code_fence_lines() {
        // gopls and rust-analyzer wrap the signature in a fenced block.
        let md = json!({"contents": {"kind": "markdown",
            "value": "```go\nfunc computeTotal(values []int) int\n```\n\nSums values."}});
        assert_eq!(
            parse_hover(&md).unwrap(),
            "func computeTotal(values []int) int\n\nSums values."
        );
        assert_eq!(
            parse_hover(&json!({"contents": "~~~\nfn f()\n~~~"})).unwrap(),
            "fn f()"
        );
        // Plain text is shown as sent.
        let plain = json!({"contents": {"kind": "plaintext", "value": "```\nx"}});
        assert_eq!(parse_hover(&plain).unwrap(), "```\nx");
    }

    #[test]
    fn hover_handles_string_markup_and_array() {
        assert_eq!(parse_hover(&json!({"contents": "hi"})).unwrap(), "hi");
        assert_eq!(
            parse_hover(&json!({"contents": {"kind": "markdown", "value": "**x**"}})).unwrap(),
            "**x**"
        );
        assert_eq!(
            parse_hover(&json!({"contents": ["a", {"value": "b"}]})).unwrap(),
            "a\nb"
        );
        assert!(parse_hover(&json!({"contents": "   "})).is_none());
    }

    #[test]
    fn definition_handles_location_array_and_link() {
        let loc = parse_definition(&json!({
            "uri": "file:///a.rs",
            "range": {"start": {"line": 3, "character": 0}, "end": {"line": 3, "character": 4}}
        }))
        .unwrap();
        assert_eq!(loc.uri, "file:///a.rs");
        assert_eq!(loc.range.start.line, 3);

        let from_array = parse_definition(&json!([
            {"uri": "file:///b.rs", "range": {"start": {"line": 9, "character": 1}, "end": {"line": 9, "character": 2}}}
        ]))
        .unwrap();
        assert_eq!(from_array.uri, "file:///b.rs");

        let link = parse_definition(&json!([
            {"targetUri": "file:///c.rs",
             "targetSelectionRange": {"start": {"line": 2, "character": 2}, "end": {"line": 2, "character": 6}}}
        ]))
        .unwrap();
        assert_eq!(link.uri, "file:///c.rs");
        assert_eq!(link.range.start.character, 2);
    }

    #[test]
    fn completion_handles_list_and_array_and_insert_text() {
        let list = parse_completion(&json!({
            "items": [
                { "label": "push", "detail": "fn(self, T)" },
                { "label": "pop", "insertText": "pop()" },
                { "label": "len", "textEdit": { "newText": "len()", "range": {} } }
            ]
        }));
        assert!(!list.is_incomplete, "isIncomplete defaults to false");
        let items = list.items;
        assert_eq!(items.len(), 3);
        assert_eq!(items[0].insert_text, "push", "falls back to the label");
        assert_eq!(items[1].insert_text, "pop()");
        assert_eq!(items[2].insert_text, "len()", "textEdit wins");
        assert_eq!(items[0].detail.as_deref(), Some("fn(self, T)"));
    }

    #[test]
    fn position_encoding_defaults_to_utf16() {
        assert_eq!(parse_position_encoding(&json!({})), crate::Encoding::Utf16);
        assert_eq!(
            parse_position_encoding(&json!({"capabilities": {"positionEncoding": "utf-8"}})),
            crate::Encoding::Utf8
        );
    }

    #[test]
    fn locations_parse_single_array_and_links() {
        let one = parse_locations(&json!({
            "uri": "file:///a.rs", "range": {"start": {"line": 1, "character": 2}, "end": {"line": 1, "character": 5}}
        }));
        assert_eq!(one.len(), 1);
        assert_eq!(one[0].range.start.line, 1);
        let many = parse_locations(&json!([
            {"uri": "file:///a.rs", "range": {"start": {"line": 0, "character": 0}, "end": {"line": 0, "character": 1}}},
            {"targetUri": "file:///b.rs", "targetSelectionRange": {"start": {"line": 3, "character": 0}, "end": {"line": 3, "character": 4}}}
        ]));
        assert_eq!(many.len(), 2);
        assert_eq!(many[1].uri, "file:///b.rs");
        assert!(parse_locations(&Value::Null).is_empty());
    }

    #[test]
    fn text_edits_parse() {
        let edits = parse_text_edits(&json!([
            {"range": {"start": {"line": 0, "character": 0}, "end": {"line": 0, "character": 3}}, "newText": "let"},
            {"range": {"start": {"line": 2, "character": 1}, "end": {"line": 2, "character": 1}}, "newText": "  "}
        ]));
        assert_eq!(edits.len(), 2);
        assert_eq!(edits[0].1, "let");
        assert_eq!(edits[1].0.start.line, 2);
        assert_eq!(
            parse_text_edits(&Value::Null),
            [] as [(Range, std::string::String); 0]
        );
    }

    #[test]
    fn document_symbols_flatten_children() {
        let syms = parse_document_symbols(&json!([
            {"name": "Foo", "kind": 5,
             "range": {"start": {"line": 0, "character": 0}, "end": {"line": 9, "character": 0}},
             "selectionRange": {"start": {"line": 0, "character": 6}, "end": {"line": 0, "character": 9}},
             "children": [
                {"name": "bar", "kind": 6,
                 "selectionRange": {"start": {"line": 1, "character": 4}, "end": {"line": 1, "character": 7}}}
             ]}
        ]));
        assert_eq!(syms.len(), 2);
        assert_eq!(syms[0], (0, 6, "Foo".to_string()));
        assert_eq!(syms[1], (1, 4, "bar".to_string()));
    }

    #[test]
    fn workspace_symbols_and_signature_help() {
        let ws = parse_workspace_symbols(&json!([
            {"name": "main", "kind": 12,
             "location": {"uri": "file:///m.rs", "range": {"start": {"line": 3, "character": 3}, "end": {"line": 3, "character": 7}}}}
        ]));
        assert_eq!(ws.len(), 1);
        assert_eq!(ws[0].0, "file:///m.rs");
        assert_eq!(ws[0].3, "main");
        let help = parse_signature_help(&json!({
            "signatures": [{"label": "fn f(a: i32, b: i32)", "parameters": [{"label": "a: i32"}, {"label": "b: i32"}]}],
            "activeSignature": 0, "activeParameter": 1
        }));
        let help = help.unwrap();
        assert!(help.contains("fn f(a: i32, b: i32)"));
        assert!(help.contains("b: i32"));
        assert!(parse_signature_help(&json!({"signatures": []})).is_none());
    }

    #[test]
    fn completion_keeps_ranges_additional_edits_filter_sort_kind_commit_chars() {
        let list = parse_completion(&json!({
            "isIncomplete": true,
            "items": [
                {
                    "label": "HashMap",
                    "kind": 22,
                    "filterText": "HashMapStd",
                    "sortText": "0001",
                    "commitCharacters": [":", "("],
                    "textEdit": {
                        "newText": "HashMap",
                        "range": {
                            "start": { "line": 3, "character": 4 },
                            "end": { "line": 3, "character": 6 }
                        }
                    },
                    "additionalTextEdits": [{
                        "newText": "use std::collections::HashMap;\n",
                        "range": {
                            "start": { "line": 0, "character": 0 },
                            "end": { "line": 0, "character": 0 }
                        }
                    }]
                },
                {
                    "label": "Vec",
                    "textEdit": {
                        "newText": "Vec",
                        "insert": {
                            "start": { "line": 3, "character": 4 },
                            "end": { "line": 3, "character": 5 }
                        },
                        "replace": {
                            "start": { "line": 3, "character": 4 },
                            "end": { "line": 3, "character": 8 }
                        }
                    }
                }
            ]
        }));
        assert!(list.is_incomplete);
        let map = &list.items[0];
        let range = map.range.expect("textEdit range kept");
        assert_eq!((range.start.line, range.start.character), (3, 4));
        assert_eq!(range.end.character, 6);
        assert_eq!(map.additional_edits.len(), 1);
        assert_eq!(
            map.additional_edits[0].1,
            "use std::collections::HashMap;\n"
        );
        assert_eq!(map.filter_key(), "HashMapStd");
        assert_eq!(map.sort_key(), "0001");
        assert_eq!(map.kind, Some(22));
        assert!(map.is_commit_char('('));
        assert!(!map.is_commit_char('.'));
        // An InsertReplaceEdit keeps its insert range.
        let vec = &list.items[1];
        assert_eq!(vec.range.map(|r| r.end.character), Some(5));
        assert_eq!(vec.filter_key(), "Vec", "filter falls back to the label");
        assert_eq!(vec.additional_edits.len(), 0);
        // A bare array is a complete list.
        assert!(!parse_completion(&json!([{ "label": "x" }])).is_incomplete);
    }

    #[test]
    fn completion_keeps_insert_text_format_and_advertises_snippets() {
        let list = parse_completion(&json!([
            { "label": "fn", "insertText": "fn ${1:name}() {$0}", "insertTextFormat": 2 },
            { "label": "plain", "insertTextFormat": 1 },
            { "label": "bare" }
        ]));
        assert!(list.items[0].is_snippet());
        assert_eq!(list.items[0].insert_text, "fn ${1:name}() {$0}");
        assert_eq!(list.items[1].insert_text_format, Some(1));
        assert!(!list.items[1].is_snippet());
        assert_eq!(list.items[2].insert_text_format, None);
        let init = initialize_params(None, &[]);
        let snippets =
            &init["capabilities"]["textDocument"]["completion"]["completionItem"]["snippetSupport"];
        assert_eq!(snippets, &json!(true));
    }

    #[test]
    fn completion_trigger_characters_and_context_params() {
        let init = json!({ "capabilities": {
            "completionProvider": { "triggerCharacters": [".", ":"] }
        }});
        assert_eq!(parse_completion_trigger_characters(&init), vec![".", ":"]);
        assert_eq!(
            parse_completion_trigger_characters(&json!({ "capabilities": {} })).len(),
            0
        );
        let p = completion_params("file:///a.rs", 1, 2, Some('.'), false);
        assert_eq!(p["context"]["triggerKind"], 2);
        assert_eq!(p["context"]["triggerCharacter"], ".");
        assert_eq!(p["position"]["character"], 2);
        assert_eq!(
            completion_params("file:///a.rs", 1, 2, None, true)["context"]["triggerKind"],
            3
        );
        assert_eq!(
            completion_params("file:///a.rs", 1, 2, None, false)["context"]["triggerKind"],
            1
        );
    }

    #[test]
    fn completion_resolve_roundtrip() {
        let params = completion_resolve_params("push", Some(&json!({"id": 7})));
        assert_eq!(params["label"], json!("push"));
        assert_eq!(params["data"], json!({"id": 7}));
        assert!(completion_resolve_params("x", None).get("data").is_none());

        assert_eq!(
            parse_resolved_detail(
                &json!({"detail": "fn push(&mut self, T)", "documentation": "Appends."})
            ),
            Some("fn push(&mut self, T)\nAppends.".to_string())
        );
        assert_eq!(
            parse_resolved_detail(&json!({"documentation": {"kind": "markdown", "value": "docs"}})),
            Some("docs".to_string())
        );
        assert!(parse_resolved_detail(&json!({})).is_none());
    }

    #[test]
    fn inlay_hints_parse_string_and_parts() {
        let hints = parse_inlay_hints(&json!([
            {"position": {"line": 0, "character": 5}, "label": ": i32", "paddingLeft": true},
            {"position": {"line": 2, "character": 1}, "label": [{"value": "name"}, {"value": ":"}]}
        ]));
        assert_eq!(hints.len(), 2);
        assert_eq!(
            hints[0],
            (0, 5, " : i32".to_string()),
            "paddingLeft adds a space"
        );
        assert_eq!(hints[1], (2, 1, "name:".to_string()), "label parts joined");
        assert_eq!(
            parse_inlay_hints(&Value::Null),
            [] as [(u32, u32, std::string::String); 0]
        );
    }

    #[test]
    fn folding_ranges_parse_multiline_only() {
        let fr = parse_folding_ranges(&json!([
            {"startLine": 0, "endLine": 4, "kind": "region"},
            {"startLine": 7, "endLine": 7},
            {"startLine": 9, "endLine": 12}
        ]));
        assert_eq!(fr, vec![(0, 4), (9, 12)], "single-line range dropped");
        assert_eq!(parse_folding_ranges(&Value::Null), [] as [(u32, u32); 0]);
    }

    #[test]
    fn code_lenses_parse_commands() {
        let lenses = parse_code_lenses(&json!([
            {"range": {"start": {"line": 3, "character": 0}, "end": {"line": 3, "character": 1}},
             "command": {"title": "2 references", "command": "rust-analyzer.showReferences", "arguments": [1, 2]}},
            {"range": {"start": {"line": 9, "character": 0}, "end": {"line": 9, "character": 1}}}
        ]));
        assert_eq!(lenses.len(), 1, "only the lens with a command");
        assert_eq!(lenses[0].0, 3);
        assert_eq!(lenses[0].1, "2 references");
        assert_eq!(lenses[0].2, "rust-analyzer.showReferences");
        // workspace/applyEdit extraction.
        let edits = parse_apply_edit(&json!({
            "edit": {"changes": {"file:///x.rs": [
                {"range": {"start": {"line": 0, "character": 0}, "end": {"line": 0, "character": 0}}, "newText": "// "}
            ]}}
        }));
        assert_eq!(edits.len(), 1);
    }

    #[test]
    fn code_lens_list_splits_resolved_and_unresolved() {
        let (resolved, unresolved) = parse_code_lens_list(&json!([
            {"range": {"start": {"line": 3, "character": 0}, "end": {"line": 3, "character": 1}},
             "command": {"title": "Run", "command": "x.run"}},
            {"range": {"start": {"line": 9, "character": 0}, "end": {"line": 9, "character": 1}},
             "data": {"id": 7}}
        ]));
        assert_eq!(resolved.len(), 1);
        assert_eq!(resolved[0].3, json!([]), "missing arguments become []");
        assert_eq!(unresolved.len(), 1);
        assert_eq!(unresolved[0].0, 9);
        assert_eq!(
            unresolved[0].1["data"]["id"], 7,
            "kept verbatim for resolve"
        );
        assert_eq!(parse_code_lens_list(&Value::Null), (vec![], vec![]));
    }

    #[test]
    fn code_lens_provider_and_execute_commands_parse() {
        let caps = json!({"capabilities": {
            "codeLensProvider": {"resolveProvider": true},
            "executeCommandProvider": {"commands": ["a.run", "a.debug"]}
        }});
        assert_eq!(parse_code_lens_provider(&caps), (true, true));
        assert_eq!(parse_execute_commands(&caps), vec!["a.run", "a.debug"]);
        let plain = json!({"capabilities": {"codeLensProvider": {}}});
        assert_eq!(parse_code_lens_provider(&plain), (true, false));
        assert_eq!(
            parse_code_lens_provider(&json!({"capabilities": {}})),
            (false, false)
        );
        assert_eq!(parse_execute_commands(&plain), Vec::<String>::new());
    }

    #[test]
    fn on_type_formatting_triggers_and_params() {
        let init = json!({ "capabilities": { "documentOnTypeFormattingProvider": {
            "firstTriggerCharacter": "}", "moreTriggerCharacter": [";", "\n"]
        } } });
        assert_eq!(
            parse_on_type_formatting_triggers(&init),
            vec!["}", ";", "\n"]
        );
        assert_eq!(
            parse_on_type_formatting_triggers(&json!({ "capabilities": {} })).len(),
            0
        );
        let p = on_type_formatting_params("u", 3, 7, ';', 4);
        assert_eq!(p["ch"], json!(";"));
        assert_eq!(p["position"], json!({ "line": 3, "character": 7 }));
        assert_eq!(p["options"]["tabSize"], json!(4));
    }

    #[test]
    fn linked_editing_ranges_parse() {
        let ranges = parse_linked_editing_ranges(&json!({
            "ranges": [
                {"start": {"line": 1, "character": 1}, "end": {"line": 1, "character": 4}},
                {"start": {"line": 5, "character": 2}, "end": {"line": 5, "character": 5}}
            ],
            "wordPattern": "[a-z]+"
        }));
        assert_eq!(ranges.len(), 2);
        assert_eq!(ranges[1].start.line, 5);
        assert_eq!(parse_linked_editing_ranges(&json!({})), [] as [Range; 0]);
    }

    #[test]
    fn document_highlights_parse_ranges() {
        let hs = parse_document_highlights(&json!([
            {"range": {"start": {"line": 0, "character": 4}, "end": {"line": 0, "character": 7}}, "kind": 1},
            {"range": {"start": {"line": 3, "character": 0}, "end": {"line": 3, "character": 3}}}
        ]));
        assert_eq!(hs.len(), 2);
        assert_eq!(hs[1].start.line, 3);
        assert_eq!(parse_document_highlights(&Value::Null), [] as [Range; 0]);
    }

    #[test]
    fn selection_ranges_follow_parent_chain() {
        let ranges = parse_selection_ranges(&json!([
            {"range": {"start": {"line": 1, "character": 4}, "end": {"line": 1, "character": 7}},
             "parent": {"range": {"start": {"line": 1, "character": 0}, "end": {"line": 1, "character": 12}},
                        "parent": {"range": {"start": {"line": 0, "character": 0}, "end": {"line": 5, "character": 0}}}}}
        ]));
        assert_eq!(ranges.len(), 3, "innermost, middle, outermost");
        assert_eq!(ranges[0].start.character, 4);
        assert_eq!(ranges[2].end.line, 5);
        assert_eq!(parse_selection_ranges(&Value::Null), [] as [Range; 0]);
    }

    #[test]
    fn code_actions_parse_titles_and_edits() {
        let actions = parse_code_actions(&json!([
            {"title": "Import Foo", "kind": "quickfix",
             "edit": {"changes": {"file:///a.rs": [
                 {"range": {"start": {"line": 0, "character": 0}, "end": {"line": 0, "character": 0}}, "newText": "use foo;\n"}
             ]}}},
            {"title": "Run command only", "command": {"command": "x", "arguments": []}}
        ]));
        assert_eq!(actions.len(), 2);
        assert_eq!(actions[0].0, "Import Foo");
        assert_eq!(actions[0].1.len(), 1, "first action has an edit");
        assert!(actions[1].1.is_empty(), "command-only action has no edit");
        assert_eq!(
            parse_code_actions(&Value::Null),
            [] as [(
                std::string::String,
                std::vec::Vec<(
                    std::string::String,
                    std::vec::Vec<(Range, std::string::String)>
                )>
            ); 0]
        );
    }

    #[test]
    fn workspace_edit_parses_both_shapes() {
        let by_changes = parse_workspace_edit(&json!({
            "changes": {
                "file:///a.rs": [{"range": {"start": {"line": 0, "character": 0}, "end": {"line": 0, "character": 3}}, "newText": "baz"}]
            }
        }));
        assert_eq!(by_changes.len(), 1);
        assert_eq!(by_changes[0].0, "file:///a.rs");
        assert_eq!(by_changes[0].1[0].1, "baz");
        let by_doc = parse_workspace_edit(&json!({
            "documentChanges": [
                {"textDocument": {"uri": "file:///b.rs", "version": 2},
                 "edits": [{"range": {"start": {"line": 1, "character": 0}, "end": {"line": 1, "character": 2}}, "newText": "x"}]}
            ]
        }));
        assert_eq!(by_doc.len(), 1);
        assert_eq!(by_doc[0].0, "file:///b.rs");
        assert_eq!(
            parse_workspace_edit(&json!({})),
            [] as [(
                std::string::String,
                std::vec::Vec<(Range, std::string::String)>
            ); 0]
        );
    }

    #[test]
    fn param_builders_shape() {
        assert_eq!(
            reference_params("u", 1, 2, true)["context"]["includeDeclaration"],
            json!(true)
        );
        assert_eq!(rename_params("u", 1, 2, "x")["newName"], json!("x"));
        assert_eq!(workspace_symbol_params("foo")["query"], json!("foo"));
        assert_eq!(did_save_params("u", "hi")["text"], json!("hi"));
        assert_eq!(formatting_params("u", 4)["options"]["tabSize"], json!(4));
        // Non-array / non-matching JSON inputs for parsers return empty/None cleanly.
        assert_eq!(parse_text_edits(&Value::Null), Vec::new());
        assert_eq!(parse_folding_ranges(&Value::Null), Vec::new());
        assert_eq!(parse_code_lenses(&Value::Null), Vec::new());
        assert_eq!(parse_selection_ranges(&Value::Null), Vec::new());
        assert_eq!(parse_linked_editing_ranges(&Value::Null), Vec::new());
        assert_eq!(parse_workspace_symbols(&Value::Null), Vec::new());
        assert_eq!(
            parse_semantic_tokens_reply(&json!({"edits": "not-an-array"})),
            None
        );
        assert_eq!(
            parse_progress(&json!({"token": true, "value": {"kind": "end"}})),
            None
        );
        // Unresolved lens with missing/invalid range is ignored.
        let (resolved, unresolved) = parse_code_lens_list(&json!([{"data": 1}]));
        assert!(resolved.is_empty() && unresolved.is_empty());
        // Selection range node without `range` still walks `parent`.
        let sel = parse_selection_ranges(&json!([{
            "parent": {"range": {"start": {"line": 1, "character": 0}, "end": {"line": 1, "character": 3}}}
        }]));
        assert_eq!(sel.len(), 1);
        // Resource-op entry in `documentChanges` (no `textDocument`/`edits`) is ignored.
        let ws = parse_workspace_edit(&json!({
            "documentChanges": [{"kind": "create", "uri": "file:///new.rs"}]
        }));
        assert_eq!(ws, Vec::new());
    }
}
