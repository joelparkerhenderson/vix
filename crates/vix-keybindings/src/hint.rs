//! Naming an action's key in the active keymap, for hints in the UI (T994):
//! text names an action and asks for its key here, instead of spelling a key
//! that another keymap binds to something else.

use crate::{SHARED, TABLES};

/// The key token `keymap_id` binds to `action_id` at the top level (its own
/// table first, then the [`SHARED`] bindings every keymap has), or `None`
/// when no single key runs it there (a chord, a mode, or the menus only).
///
/// # Examples
/// ```
/// use vix_keybindings::key_for;
/// assert_eq!(key_for("emacs", "tools.palette"), Some("A-x"));
/// assert_eq!(key_for("vscode-macos", "tools.palette"), Some("C-S-p"));
/// assert_eq!(key_for("vi", "help.shortcuts"), Some("F1"));
/// ```
#[must_use]
pub fn key_for(keymap_id: &str, action_id: &str) -> Option<&'static str> {
    TABLES
        .iter()
        .find(|t| t.keymap_id == keymap_id)
        .and_then(|t| t.contexts.iter().find(|c| c.name.is_empty()))
        .and_then(|c| c.bindings.iter().find(|b| b.action_id == action_id))
        .or_else(|| SHARED.iter().find(|b| b.action_id == action_id))
        .map(|b| b.key_token)
}

/// A key token as a person reads it: `C-S-p` is `Ctrl+Shift+P`, `A-x` is
/// `Alt+X`, `F1` stays `F1`, `" "` is `Space`. A typed sequence (`gd`) or a
/// lone symbol (`?`) is shown as it is.
///
/// # Examples
/// ```
/// use vix_keybindings::key_label;
/// assert_eq!(key_label("C-S-p"), "Ctrl+Shift+P");
/// assert_eq!(key_label("A-x"), "Alt+X");
/// assert_eq!(key_label("?"), "?");
/// ```
#[must_use]
pub fn key_label(token: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    let mut rest = token;
    loop {
        let modifier = [
            ("C-", "Ctrl"),
            ("A-", "Alt"),
            ("S-", "Shift"),
            ("M-", "Meta"),
            ("s-", "Cmd"),
        ]
        .into_iter()
        .find(|(prefix, _)| rest.len() > prefix.len() && rest.starts_with(prefix));
        let Some((prefix, name)) = modifier else {
            break;
        };
        parts.push(name);
        rest = rest.strip_prefix(prefix).unwrap_or(rest);
    }
    let key = match rest {
        " " => "Space".to_string(),
        k if !parts.is_empty() && k.chars().count() == 1 => k.to_uppercase(),
        k => k.to_string(),
    };
    if parts.is_empty() {
        key
    } else {
        format!("{}+{key}", parts.join("+"))
    }
}

#[cfg(test)]
mod tests {
    use super::{key_for, key_label};

    #[test]
    fn labels_read_as_people_say_them() {
        assert_eq!(key_label("C-p"), "Ctrl+P");
        assert_eq!(key_label("C-S-p"), "Ctrl+Shift+P");
        assert_eq!(key_label("A-Down"), "Alt+Down");
        assert_eq!(key_label("S-F5"), "Shift+F5");
        assert_eq!(key_label("C-]"), "Ctrl+]");
        assert_eq!(key_label(" "), "Space");
        assert_eq!(key_label("gd"), "gd");
        assert_eq!(key_label("-"), "-", "a lone dash is a key, not a modifier");
        assert_eq!(key_label("C--"), "Ctrl+-");
    }

    /// T994: the palette has a different key per keymap, help is shared, and
    /// an action with no key at the top level has none here.
    #[test]
    fn the_key_comes_from_the_active_keymap() {
        assert_eq!(key_for("vscode-macos", "tools.palette"), Some("C-S-p"));
        assert_eq!(key_for("emacs", "tools.palette"), Some("A-x"));
        assert_eq!(key_for("ttt", "tools.palette"), Some("C-p"));
        for keymap in ["vi", "emacs", "helix", "vscode-macos"] {
            assert_eq!(key_for(keymap, "help.shortcuts"), Some("F1"), "{keymap}");
        }
        assert_eq!(key_for("vscode-macos", "no.such.action"), None);
        assert_eq!(key_for("no-such-keymap", "help.shortcuts"), Some("F1"));
    }
}
