# IM menu: Instant messaging capabilities (T984, tasks.md).
# Regenerate with scripts/render-demos.sh --container --casts.

Output docs/demos/menu-im.gif

Set Shell bash
Set FontSize 16
# A Nerd Font, for Vix's file and panel icons (the VHS image ships it).
Set FontFamily "JetBrainsMono Nerd Font Mono"
Set Width 1200
Set Height 700
Set Padding 20
Set TypingSpeed 60ms

Hide
# Isolate the run: a fresh HOME and XDG directories keep your own settings,
# sessions and git configuration out of the demo and make this a first run.
Type "SUPPORT=$PWD/docs/demos/support; cd $VIX_DEMO_WORKSPACE && H=$(mktemp -d) && export HOME=$H XDG_CONFIG_HOME=$H/.config XDG_DATA_HOME=$H/.local/share XDG_STATE_HOME=$H/.local/state XDG_CACHE_HOME=$H/.cache GIT_CONFIG_NOSYSTEM=1"
Enter
Type "mkdir -p $XDG_CONFIG_HOME/vix && echo 'lsp_enabled = false' > $XDG_CONFIG_HOME/vix/config.toml"
Enter
Type "clear && vix rust-app/src/main.rs"
Enter
# Wait for the first-run Welcome screen, which would otherwise take the keys,
# then close it.
Wait+Screen@20s /Welcome to Vix!/
Sleep 1s
Escape
Sleep 500ms
Show
Sleep 1s

# Open the menu (IM has no Alt letter: Git, then Right) and look through it.
Alt+g
Sleep 100ms
Right
Sleep 2s
Down
Sleep 700ms
Down
Sleep 700ms
Down
Sleep 700ms
Down
Sleep 1.2s
Escape
Sleep 700ms

# Select a function and share it; Vix shows what will be sent, and to whom.
Ctrl+P
Type ":22"
Sleep 500ms
Enter
Sleep 500ms
Ctrl+P
Type ">Select Paragraph"
Sleep 900ms
Enter
Sleep 700ms
Ctrl+P
Type ">Share Selection"
Sleep 900ms
Enter
Sleep 2s
Type "y"
Sleep 1s
Ctrl+P
Type ">Chat Panel"
Sleep 900ms
Enter
Sleep 4s

Sleep 1s
