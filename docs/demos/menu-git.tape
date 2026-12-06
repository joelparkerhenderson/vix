# Git menu: Git version control capabilities (T984, tasks.md).
# Regenerate with scripts/render-demos.sh --container --casts.

Output docs/demos/menu-git.gif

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
Type "export GIT_AUTHOR_NAME=Vix GIT_AUTHOR_EMAIL=demo@example.invalid GIT_COMMITTER_NAME=Vix GIT_COMMITTER_EMAIL=demo@example.invalid"
Enter
Sleep 500ms
Type "sed -i 's/quick brown/slow brown/' rust-app/src/main.rs"
Enter
Sleep 500ms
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

# Open the menu and look through it.
Alt+g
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

# Stage the changed hunk, then commit it from the Changes panel.
Ctrl+P
Type ":8"
Sleep 700ms
Enter
Sleep 700ms
Ctrl+P
Type ">Stage Hunk"
Sleep 900ms
Enter
Sleep 1.5s
Ctrl+P
Type ">Git: Changes"
Sleep 900ms
Enter
Sleep 2s
Type "c"
Sleep 1s
Type "Make the fox slow"
Sleep 1s
Enter
Sleep 2.5s

Sleep 1s
