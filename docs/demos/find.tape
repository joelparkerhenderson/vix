# Find demo (T835, tasks.md): find in the buffer, find next after the box
# has closed, replace every match in the buffer, and search the whole
# workspace. Regenerate with scripts/render-demos.sh.

Output docs/demos/find.gif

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
Type "clear && vix rust-app/src/main.rs"
Enter
# Wait for the first-run Welcome screen, which would otherwise take the keys,
# then close it.
Wait+Screen@20s /Welcome to Vix!/
Sleep 1s
Escape
Sleep 500ms
Show

# Ctrl+F opens the find box; matches highlight as you type, and Enter
# moves to the next one.
Ctrl+F
Type "counts"
Sleep 1s
Enter
Sleep 700ms
Enter
Sleep 700ms
Escape
Sleep 500ms

# Find Next (Ctrl+G) repeats the last search after the box has closed.
Ctrl+G
Sleep 1s

# Ctrl+R opens find and replace: Tab moves to the Replace field, and Enter
# there replaces every match in the buffer.
Ctrl+R
Type "word_counts"
Sleep 700ms
Tab
Type "count_words"
Sleep 700ms
Enter
Sleep 1.5s
Escape
Sleep 500ms

# Search in Workspace: every TODO under the workspace root, as
# path:line: text. Down picks one; Enter opens it at that line.
Ctrl+P
Type ">Search in Workspace"
Sleep 700ms
Enter
Sleep 500ms
Type "TODO"
Sleep 1.5s
Down
Sleep 700ms
Enter
Sleep 2s
