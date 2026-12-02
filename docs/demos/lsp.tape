# LSP demo (T835, tasks.md): clangd on a small C file in the demo workspace
# -- hover, go to definition and back, then a live error and the
# Diagnostics list. No network; nothing is saved.
# Requires: clangd (on PATH). Regenerate with scripts/render-demos.sh.

Output docs/demos/lsp.gif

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
Type "cd $VIX_DEMO_WORKSPACE/c-app && H=$(mktemp -d) && export HOME=$H XDG_CONFIG_HOME=$H/.config XDG_DATA_HOME=$H/.local/share XDG_STATE_HOME=$H/.local/state XDG_CACHE_HOME=$H/.cache"
Enter
Type "clear && vix wordcount.c"
Enter
# A first run: the Welcome screen opens, and over it the "Trust Workspace?"
# question, since opening wordcount.c would start clangd. Trust it (y), then
# close the Welcome screen.
Wait+Screen@20s /Welcome to Vix!/
Wait+Screen@20s /Trust Workspace\?/
Sleep 1s
Type "y"
Sleep 1s
Escape
Sleep 500ms
# Hide the Messages and Output docks so the editor has room for hovers.
Ctrl+P
Type ">Right Dock"
Sleep 500ms
Enter
Sleep 300ms
Ctrl+P
Type ">Bottom Dock"
Sleep 500ms
Enter
Sleep 300ms
# Give clangd a moment to parse the file.
Sleep 3s
Show

# Put the cursor on the call to count_words (line 24): find it, then close
# the find box, which leaves the cursor at the match.
Ctrl+F
Type "count_words(text"
Sleep 500ms
Enter
Sleep 300ms
Escape
Sleep 700ms

# Hover: the function's signature and its comment, from clangd.
Ctrl+P
Type ">Hover"
Sleep 700ms
Enter
Sleep 3s
Escape
Sleep 500ms

# Go to Definition (F12) jumps to count_words; Back (Alt+Left) returns.
# Both from the palette: VHS cannot send F12 or Alt+Left.
Ctrl+P
Type ">Go to Definition"
Sleep 500ms
Enter
Sleep 2s
Ctrl+P
Type ">Back"
Sleep 500ms
Enter
Sleep 1.5s

# Type a mistake: a number where count_words wants a string. clangd reports
# it as you type.
Ctrl+P
Type ":24"
Sleep 500ms
Enter
Sleep 300ms
Ctrl+P
Type ">End of Line"
Sleep 500ms
Enter
Sleep 300ms
Enter
Type "int n = count_words(42);"
Sleep 4s

# Diagnostics... lists every problem; Enter jumps to one.
Ctrl+P
Type ">Diagnostics"
Sleep 700ms
Enter
Sleep 3s
Enter
Sleep 2s
