//! One Esc closes every overlay and gives focus back (T925,
//! `spec/accessibility` section 5), for the overlays no action opens on a
//! fresh App: each is opened here by hand from the editor, the explorer and
//! the bottom dock, one Esc is pressed through `App::on_key`, and the overlay
//! must be closed with the same pane focused. Every other overlay is checked
//! through the real actions by the escape sweep
//! (`tui/tests/action_sweep.rs`), whose `OPENED_BY_HAND` list names exactly
//! the overlays below.

use std::path::PathBuf;

use vix_input::{KeyCode, KeyEvent, KeyModifiers};

use super::OverlayId;
use crate::app::{App, Focus};
use crate::settings::Settings;
use crate::test_scratch::ScratchApp;

/// How an overlay is opened by hand, and from which panes.
struct ByHand {
    /// The overlay.
    id: OverlayId,
    /// What must be in place first (a file opened, a panel under it), done
    /// before the pane is focused and the open overlays are noted.
    setup: fn(&mut App),
    /// Opens it on an App with one text buffer.
    open: fn(&mut App),
    /// Only from the editor: a popup that exists only while typing or
    /// hovering in the editor (completion, hover), so no other pane can
    /// have focus under it.
    editor_only: bool,
}

const fn by_hand(id: OverlayId, open: fn(&mut App)) -> ByHand {
    ByHand {
        id,
        setup: |_| {},
        open,
        editor_only: false,
    }
}

fn esc() -> KeyEvent {
    KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)
}

fn file(a: &App, name: &str, body: &str) -> PathBuf {
    let path = a.root.join(name);
    std::fs::write(&path, body).unwrap();
    path
}

fn replace_confirm() -> crate::app::ReplaceConfirm {
    crate::app::ReplaceConfirm {
        plan: vec![(PathBuf::from("a.txt"), "x".to_string())],
        replaced: 1,
        lines: vec!["a.txt (1)".to_string()],
        scroll: 0,
    }
}

/// Rows for the prompts, confirmations and choosers.
fn dialogs() -> Vec<ByHand> {
    vec![
        ByHand {
            id: OverlayId::Notebook,
            setup: |_| {},
            // Opening a notebook file shows it; that focuses the editor, as
            // opening any file does, and Esc returns there.
            open: |a| {
                let nb = r#"{"cells":[{"cell_type":"code","metadata":{},"source":["1"],"outputs":[],"execution_count":null}],"metadata":{},"nbformat":4,"nbformat_minor":5}"#;
                let path = file(a, "n.ipynb", nb);
                a.open_initial(&path);
            },
            editor_only: false,
        },
        by_hand(OverlayId::QueryReplace, |a| {
            a.query_replace = Some(crate::app::QueryReplace {
                re: regex::Regex::new("alpha").unwrap(),
                template: "omega".into(),
                regex: false,
                current: (0, 5),
                replaced: 0,
                label: "alpha".into(),
            });
        }),
        by_hand(OverlayId::Confirm, |a| {
            a.confirm = Some(crate::app::Confirm {
                message: String::new(),
                paths: Vec::new(),
                kind: crate::app::ConfirmKind::StageAllAndCommit,
            });
        }),
        by_hand(OverlayId::ReplaceConfirm, |a| {
            a.replace_confirm = Some(replace_confirm());
        }),
        by_hand(OverlayId::Unsaved, |a| {
            a.unsaved = Some(crate::app::UnsavedPrompt {
                mode: crate::app::UnsavedMode::Quit,
                name: String::new(),
            });
        }),
        by_hand(OverlayId::SpellSuggest, |a| {
            a.spell_suggest = Some(crate::app::SpellSuggest {
                word: "teh".into(),
                span: (0, 3),
                suggestions: vec!["the".into()],
                selected: 0,
            });
        }),
        by_hand(OverlayId::ContextMenu, |a| {
            a.context_menu = Some(crate::app::ContextMenu {
                selected: 0,
                x: 5,
                y: 5,
            });
        }),
        by_hand(OverlayId::LocationChooser, |a| {
            let path = file(a, "loc.txt", "x\n");
            crate::app::chooser::ChooserSlot::open_location(
                &mut a.chooser,
                crate::app::LocationChooser {
                    entries: vec![crate::app::Location {
                        path,
                        line: 1,
                        col: 1,
                    }],
                    selected: 0,
                },
            );
        }),
        by_hand(OverlayId::RefileChooser, |a| {
            crate::app::chooser::ChooserSlot::open_refile(
                &mut a.chooser,
                crate::app::RefileChooser {
                    targets: vec![(0, "* Target".to_string())],
                    selected: 0,
                },
            );
        }),
        by_hand(OverlayId::ColumnView, |a| {
            let path = file(a, "c.org", "* TODO One\n* DONE Two\n");
            a.open_initial(&path);
            a.run_action("org.column_view");
        }),
        by_hand(OverlayId::LargeFile, |a| {
            let path = file(a, "big.log", "line one\nline two\n");
            a.large_file = Some(crate::large_file::Viewer::open(&path).unwrap());
        }),
    ]
}

/// Rows for the panels and pickers.
fn panels() -> Vec<ByHand> {
    vec![
        by_hand(OverlayId::CoworkConfirm, |a| {
            a.confirm = Some(crate::app::Confirm {
                message: String::new(),
                paths: Vec::new(),
                kind: crate::app::ConfirmKind::CoworkShareTerminal,
            });
        }),
        by_hand(OverlayId::UndoTree, |a| {
            for i in 0..3 {
                a.editor
                    .active_tab_mut()
                    .unwrap()
                    .editor
                    .insert_str_action(&format!("step {i}\n"));
            }
            a.run_action("edit.undo_tree");
        }),
        by_hand(OverlayId::WhichKey, |a| {
            a.settings.keymap = "emacs".to_string();
            a.on_key(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::CONTROL));
        }),
        by_hand(OverlayId::WgrepConfirm, |a| {
            a.wgrep_confirm = Some(replace_confirm());
        }),
        by_hand(OverlayId::DirEditConfirm, |a| {
            a.dir_edit_confirm = Some(crate::app::dir_edit::DirEditConfirm::empty("ws".into()));
        }),
        by_hand(OverlayId::Hl7Panel, |a| {
            let msg = crate::hl7::Message::parse("MSH|^~\\&|A|B|C|D|2026||ADT|1|P|2.5\r");
            a.hl7_panel = Some(crate::hl7::Panel::open(&msg, 0));
        }),
        by_hand(OverlayId::FhirBundle, |a| {
            let json = r#"{"resourceType":"Bundle","type":"searchset","entry":[]}"#;
            let bundle = crate::fhir::parse_bundle(json).unwrap();
            a.fhir_bundle = Some(crate::fhir::BundlePanel::open(bundle));
        }),
        by_hand(OverlayId::ChoiceList, |a| {
            a.choice_list = Some(crate::app::ide_parity::ChoiceList {
                panel: vix_choice_list::Panel::new(
                    "Choose".to_string(),
                    String::new(),
                    vec!["one".to_string()],
                ),
                purpose: crate::app::ide_parity::ChoicePurpose::LocalHistory {
                    file: a.root.join("a.txt"),
                    ids: vec![1],
                    lines: (0, 1),
                },
            });
        }),
    ]
}

/// Rows for the editor popups and the rest.
fn popups() -> Vec<ByHand> {
    vec![
        by_hand(OverlayId::StructuralReplace, |a| {
            a.structural_replace = Some(crate::app::StructuralReplace {
                pattern: vix_structural_replace::Pattern::compile("foo($X)").unwrap(),
                template: "bar($X)".into(),
                current: (0, 3),
                bounds: None,
                replaced: 0,
                label: "foo($X)".into(),
            });
        }),
        by_hand(OverlayId::ClipboardChooser, |a| {
            crate::app::chooser::ChooserSlot::open_clipboard(
                &mut a.chooser,
                crate::app::ClipboardChooser {
                    entries: vec!["one".into()],
                    selected: 0,
                },
            );
        }),
        by_hand(OverlayId::WorkspaceChooser, |a| {
            crate::app::chooser::ChooserSlot::open_workspace(
                &mut a.chooser,
                crate::app::WorkspaceChooser {
                    roots: vec!["/tmp/alpha".to_string()],
                    selected: 0,
                },
            );
        }),
        ByHand {
            id: OverlayId::MarkdownToc,
            // Opened from the Markdown preview (`t`), which stays open.
            setup: |a| {
                let path = file(a, "t.md", "# One\n\ntext\n\n## Two\n");
                a.open_initial(&path);
                a.run_action("tools.markdown_preview");
            },
            open: App::open_markdown_toc,
            editor_only: false,
        },
        by_hand(OverlayId::Vcard, |a| {
            a.vcard = Some(crate::app::VcardPanel::open(crate::vcard_parser::parse(
                "BEGIN:VCARD\nFN:Ada\nEND:VCARD\n",
            )));
        }),
        ByHand {
            id: OverlayId::Completion,
            setup: |_| {},
            open: |a| {
                let mut item = crate::lsp_core::CompletionItem::default();
                item.label = "alphabet".into();
                item.insert_text = "alphabet".into();
                a.completion = Some(crate::app::completion::CompletionPopup::new(
                    vec![item],
                    false,
                    0,
                    "",
                ));
            },
            editor_only: true,
        },
        ByHand {
            id: OverlayId::Hover,
            setup: |_| {},
            open: |a| {
                a.hover = Some(crate::app::HoverPopup {
                    text: "fn alpha()".into(),
                });
            },
            editor_only: true,
        },
        by_hand(OverlayId::Paste, |a| {
            let target = a.root.clone();
            a.paste = Some(crate::app::PasteOp {
                queue: std::collections::VecDeque::new(),
                target: target.clone(),
                cut: false,
                overwrite_all: false,
                skip_all: false,
                conflict: Some(target.join("a.txt")),
            });
        }),
        by_hand(OverlayId::CodeActions, |a| {
            a.code_actions = Some(crate::app::CodeActionMenu {
                actions: Vec::new(),
                selected: 0,
                refactor: false,
            });
        }),
        by_hand(OverlayId::ScriptTrust, |a| {
            a.script_trust = Some(crate::app::ScriptTrustPrompt {
                count: 1,
                settings: false,
                env: false,
                language_server: None,
            });
        }),
    ]
}

/// Every overlay opened by hand, in table order.
fn table() -> Vec<ByHand> {
    let mut rows = dialogs();
    rows.extend(panels());
    rows.extend(popups());
    #[cfg(feature = "git")]
    rows.push(by_hand(OverlayId::GitRebase, |a| {
        a.git_rebase = Some(crate::git::RebaseTodo::new(
            "base".to_string(),
            "main~1".to_string(),
            vec![crate::git::TodoCommit::pick("1111111aaaa", "first")],
        ));
    }));
    #[cfg(feature = "git")]
    rows.push(by_hand(OverlayId::GitMerge, |a| {
        a.git_merge = Some(crate::conflict_tool::merge::MergeEditor::new(
            "f.txt".to_string(),
            crate::conflict_tool::merge::merge3("a\n", "b\n", "c\n"),
            true,
        ));
    }));
    #[cfg(feature = "git")]
    rows.push(by_hand(OverlayId::ConflictList, |a| {
        a.conflict_list = Some(crate::conflict_tool::List::new(Vec::new()));
    }));
    #[cfg(feature = "http")]
    rows.push(by_hand(OverlayId::HttpEnvChooser, |a| {
        crate::app::chooser::ChooserSlot::open_http_env(
            &mut a.chooser,
            crate::app::HttpEnvChooser {
                names: vec!["dev".into()],
                selected: 0,
            },
        );
    }));
    #[cfg(feature = "ai")]
    rows.push(by_hand(OverlayId::AiDiff, |a| {
        let review = crate::ai_diff::Review::from_texts("a\nb\n", "a\nB\n")
            .unwrap()
            .unwrap();
        a.ai_diff = Some(crate::app::AiDiffState {
            review,
            tab: 0,
            target: crate::app::AiTarget::Whole,
        });
    }));
    #[cfg(feature = "script")]
    rows.push(by_hand(OverlayId::ScriptChooser, |a| {
        crate::app::chooser::ChooserSlot::open_script(
            &mut a.chooser,
            crate::app::ScriptChooser {
                commands: Vec::new(),
                selected: 0,
            },
        );
    }));
    #[cfg(feature = "script")]
    rows.push(by_hand(OverlayId::PluginChooser, |a| {
        crate::app::chooser::ChooserSlot::open_plugin(
            &mut a.chooser,
            crate::app::PluginChooser {
                rows: Vec::new(),
                selected: 0,
            },
        );
    }));
    rows.sort_by_key(|r| r.id as usize);
    rows
}

/// Give `focus` to its pane the way the escape sweep does.
fn focus_pane(a: &mut App, focus: Focus) {
    match focus {
        Focus::Explorer => a.run_action("view.toggle_explorer_focus"),
        Focus::BottomDock => {
            a.visible.set(crate::app::Visible::BOTTOM_DOCK, true);
            a.focus = Focus::BottomDock;
        }
        _ => a.focus = focus,
    }
}

#[test]
fn every_overlay_no_action_opens_closes_on_one_escape_and_gives_focus_back() {
    let mut failures = Vec::new();
    for row in table() {
        for from in [Focus::Editor, Focus::Explorer, Focus::BottomDock] {
            if row.editor_only && from != Focus::Editor {
                continue;
            }
            let mut a = ScratchApp::new(Settings::default());
            a.layout.editor = ratatui::layout::Rect::new(0, 0, 80, 24);
            a.editor.new_tab_with_content("alpha beta alpha\n");
            (row.setup)(&mut a);
            focus_pane(&mut a, from);
            assert_eq!(a.focus, from);
            let before: Vec<OverlayId> = a.open_overlays().map(|o| o.id).collect();
            (row.open)(&mut a);
            if !a.open_overlays().any(|o| o.id == row.id) {
                failures.push(format!("{:?} did not open from {from:?}", row.id));
                continue;
            }
            // An opener may move the focus as well (opening a file focuses
            // the editor): Esc returns to where the opening left it.
            let opened_from = a.focus;
            a.on_key(esc());
            let after: Vec<OverlayId> = a.open_overlays().map(|o| o.id).collect();
            if after != before {
                failures.push(format!(
                    "{:?} from {from:?}: still open {after:?} (before {before:?})",
                    row.id
                ));
            }
            if a.focus != opened_from {
                failures.push(format!(
                    "{:?} from {from:?}: focus moved from {opened_from:?} to {:?}",
                    row.id, a.focus
                ));
            }
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

/// The escape sweep's `OPENED_BY_HAND` names exactly the overlays this file
/// opens, so between them every overlay is checked (in a build with every
/// capability; some rows need a feature).
#[cfg(all(feature = "full", feature = "script"))]
#[test]
fn the_sweep_lists_exactly_the_overlays_opened_here() {
    let sweep = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/action_sweep.rs"),
    )
    .unwrap();
    let start = sweep.find("const OPENED_BY_HAND").unwrap();
    let list = &sweep[start..];
    let list = &list[..list.find("];").unwrap()];
    let mut listed: Vec<String> = list
        .lines()
        .filter_map(|l| {
            let l = l.trim();
            let name = l.strip_prefix('"')?.split('"').next()?;
            Some(name.to_string())
        })
        .collect();
    listed.sort();
    let mut here: Vec<String> = table().iter().map(|r| format!("{:?}", r.id)).collect();
    here.sort();
    assert_eq!(listed, here);
}
