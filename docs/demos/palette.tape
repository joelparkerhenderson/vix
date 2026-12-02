# Command palette demo (T406, T835; tasks.md): the palette's file, command,
# symbol and line modes. Regenerate with scripts/render-demos.sh.

Output docs/demos/palette.gif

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
# sessions and hot-exit backups out of the demo and make this a first run.
Type "cd $VIX_DEMO_WORKSPACE && H=$(mktemp -d) && export HOME=$H XDG_CONFIG_HOME=$H/.config XDG_DATA_HOME=$H/.local/share XDG_STATE_HOME=$H/.local/state XDG_CACHE_HOME=$H/.cache"
Enter
# Language servers off, so whatever servers this machine has installed
# (and their "Trust Workspace?" question) never change what the demo shows.
Type "mkdir -p $XDG_CONFIG_HOME/vix && echo 'lsp_enabled = false' > $XDG_CONFIG_HOME/vix/config.toml"
Enter
Type "clear && vix ."
Enter
# Wait for the first-run Welcome screen, which would otherwise take the keys,
# then close it.
Wait+Screen@20s /Welcome to Vix!/
Sleep 1s
Escape
Sleep 500ms
Show

# Plain text: fuzzy file search across the whole workspace.
Ctrl+P
Type "hello"
Sleep 1s
Escape
Sleep 300ms

# ">" prefix: fuzzy command search.
Ctrl+P
Type ">theme"
Sleep 1s
Escape
Sleep 300ms

# Open a real file, then "@" to fuzzy-jump to one of its declarations.
Ctrl+P
Type "main.rs"
Sleep 500ms
Enter
Sleep 700ms
Ctrl+P
Type "@word"
Sleep 1s
Enter
Sleep 700ms

# ":" jumps straight to a line.
Ctrl+P
Type ":18"
Sleep 700ms
Enter
Sleep 1.5s
