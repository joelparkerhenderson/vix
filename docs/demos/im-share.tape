# IM demo (T757, tasks.md): share a selection in the local Notes
# conversation, then press Enter on its path:line reference to jump back
# to the code. Notes needs no network or account. Regenerate with
# scripts/render-demos.sh (or scripts/render-demos-lite.sh).

Output docs/demos/im-share.gif

Set Shell bash
Set FontSize 16
# A Nerd Font, for Vix's file and panel icons (the VHS image ships it).
Set FontFamily "JetBrainsMono Nerd Font Mono"
Set Width 1200
Set Height 700
Set Padding 20
Set TypingSpeed 60ms

Hide
Type "cd $VIX_DEMO_WORKSPACE && HOME=$(mktemp -d) vix rust-app/src/main.rs"
Enter
# A fresh HOME (above) keeps your own settings and session out of the
# demo, and makes this a first run: wait for the Welcome screen, which
# would otherwise take the keys. When rust-analyzer is installed, a "Trust
# Workspace?" question opens over it a moment later; the first Escape skips
# that (or is harmless without it), the second closes the Welcome screen.
Wait+Screen@15s /Welcome to Vix!/
Sleep 2s
Escape
Sleep 300ms
Escape
Sleep 300ms
# Hide the explorer and the Messages and Output docks so the editor and
# the IM panel both have room.
Ctrl+B
Sleep 300ms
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
Show

# Go to line 22 and select the whole word_counts function (lines 22-28):
# Select Paragraph takes the blank-line-delimited block under the cursor.
Ctrl+P
Type ":22"
Sleep 500ms
Enter
Sleep 500ms
Ctrl+P
Type ">Select Paragraph"
Sleep 500ms
Enter
Sleep 700ms

# IM -> Share Selection shows exactly what will be sent, and to whom;
# nothing is sent until y.
Ctrl+P
Type ">Share Selection"
Sleep 500ms
Enter
Sleep 1.5s
Type "y"
Sleep 700ms

# Move somewhere else, so the jump back is visible.
Ctrl+P
Type "notes.md"
Sleep 500ms
Enter
Sleep 700ms

# IM -> Chat Panel: the snippet is in Notes. Up highlights it; Enter
# opens its path:line reference.
Ctrl+P
Type ">Chat Panel"
Sleep 500ms
Enter
Sleep 1s
Up
Sleep 700ms
Enter
Sleep 2s
