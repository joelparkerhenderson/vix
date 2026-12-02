# Overview tour (T406, tasks.md): launch Vix on the demo workspace, open a
# file via quick-open, edit it, save, and take a quick look at Find and the
# keyboard-shortcuts overlay. Regenerate with scripts/render-demos.sh.

Output docs/demos/overview.gif

Set Shell bash
Set FontSize 16
# A Nerd Font, for Vix's file and panel icons (the VHS image ships it).
Set FontFamily "JetBrainsMono Nerd Font Mono"
Set Width 1200
Set Height 700
Set Padding 20
Set TypingSpeed 60ms

Hide
Type "cd $VIX_DEMO_WORKSPACE && HOME=$(mktemp -d) vix ."
Enter
Sleep 1s
# A fresh HOME (above) keeps your own settings and session out of the
# demo, and makes this a first run: close the Welcome screen.
Escape
Sleep 300ms
Show

# Toggle the file explorer off and back on.
Ctrl+B
Sleep 500ms
Ctrl+B
Sleep 500ms

# Quick-open a real file by name (Ctrl+P, plain text = fuzzy file search).
Ctrl+P
Type "main.rs"
Sleep 500ms
Enter
Sleep 500ms

# Make a real edit and save it.
Down 3
Enter
Type "    // edited during the overview demo"
Sleep 300ms
Ctrl+S
Sleep 500ms

# In-file find.
Ctrl+F
Type "word_counts"
Sleep 500ms
Escape
Sleep 300ms

# The keyboard-shortcuts overlay (F1, or Help -> Keyboard Shortcuts; VHS
# cannot send F1, so the tape opens it from the palette).
Ctrl+P
Type ">Keyboard Shortcuts"
Sleep 500ms
Enter
Sleep 1.5s
Escape

Sleep 1s
