# Git hunk staging demo (T406, T835; tasks.md): two separate changes in one
# file, staged one hunk at a time, with a look at the Changes panel after
# each. Runs in a throwaway repository made under a fresh temporary
# directory (the demo workspace sits inside the Vix repository, and a demo
# must never stage anything there). Regenerate with scripts/render-demos.sh.

Output docs/demos/git-hunks.gif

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
Type "H=$(mktemp -d) && export HOME=$H XDG_CONFIG_HOME=$H/.config XDG_DATA_HOME=$H/.local/share XDG_STATE_HOME=$H/.local/state XDG_CACHE_HOME=$H/.cache GIT_CONFIG_NOSYSTEM=1"
Enter
Type "mkdir -p $XDG_CONFIG_HOME/vix && echo 'lsp_enabled = false' > $XDG_CONFIG_HOME/vix/config.toml"
Enter
Type "mkdir $H/repo && cd $H/repo && git init -q -b main && git config user.name Vix && git config user.email demo@example.invalid"
Enter
Type "printf 'line one\nline two\nline three\nline four\nline five\n' > notes.txt && git add notes.txt && git commit -q -m initial"
Enter
Type "printf 'line ONE\nline two\nline three\nline four\nline FIVE\n' > notes.txt"
Enter
Type "clear && vix notes.txt"
Enter
# Wait for the first-run Welcome screen, which would otherwise take the keys,
# then close it.
Wait+Screen@20s /Welcome to Vix!/
Sleep 1s
Escape
Sleep 500ms
Show

# Two separate hunks: the first and the last line both changed.
Sleep 1s

# Stage just the first hunk (the cursor starts on line 1).
Ctrl+P
Type ">Stage Hunk"
Sleep 700ms
Enter
Sleep 700ms

# Open the Changes panel and commit what is staged: only the first hunk.
Ctrl+P
Type ">Git: Changes"
Sleep 700ms
Enter
Sleep 1.5s
Type "c"
Sleep 1s
Type "Capitalize the first line"
Sleep 1s
Enter
Sleep 2s

# Move to the second hunk and stage it too.
Down 4
Sleep 300ms
Ctrl+P
Type ">Stage Hunk"
Sleep 700ms
Enter
Sleep 700ms

# Now the whole file is staged.
Ctrl+P
Type ">Git: Changes"
Sleep 700ms
Enter
Sleep 2.5s
