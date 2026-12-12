//! The welcome panel and the first message a new session shows, which
//! names the keys of the active keymap rather than one keymap's (T994).

use super::{App, WelcomePanel};

impl App {
    /// Open the welcome panel with the localized welcome text.
    pub(super) fn open_welcome(&mut self) {
        self.welcome = Some(WelcomePanel::open(Self::welcome_lines()));
    }

    /// The welcome text from the i18n catalog, split into lines.
    pub(super) fn welcome_lines() -> Vec<String> {
        t!("welcome.body").lines().map(str::to_string).collect()
    }
}

/// The first message: the command palette's and help's keys in `keymap`
/// (a keymap id), or, when the keymap has no single key for the palette,
/// where to find it in the menus.
pub(super) fn message(keymap: &str) -> String {
    let help = vix_keybindings::key_for(keymap, "help.shortcuts")
        .map_or_else(|| "F1".to_string(), vix_keybindings::key_label);
    match vix_keybindings::key_for(keymap, "tools.palette") {
        Some(token) => t!(
            "msg.welcome",
            palette = vix_keybindings::key_label(token),
            help = help
        )
        .to_string(),
        None => t!("msg.welcome_no_palette_key", help = help).to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::message;

    /// T994: each keymap's welcome names its own palette key.
    #[test]
    fn the_welcome_names_the_active_keymaps_keys() {
        assert_eq!(
            message("apple"),
            t!("msg.welcome", palette = "Ctrl+P", help = "F1").to_string()
        );
        assert_eq!(
            message("emacs"),
            t!("msg.welcome", palette = "Alt+X", help = "F1").to_string()
        );
        assert_eq!(
            message("vscode-macos"),
            t!("msg.welcome", palette = "Ctrl+Shift+P", help = "F1").to_string()
        );
        assert_eq!(
            message("vi"),
            t!("msg.welcome_no_palette_key", help = "F1").to_string()
        );
        assert_ne!(message("emacs"), message("apple"), "two keymaps, two keys");
    }
}
