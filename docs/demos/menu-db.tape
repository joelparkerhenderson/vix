# DB menu: Database workbench capabilities (T984, tasks.md).
# Render: lite -- running the query needs Ctrl+Enter, which VHS cannot send,
# so the GIF is drawn from the scripts/vhs_lite.py recording.
# Regenerate with scripts/render-demos.sh --container --casts.

Output docs/demos/menu-db.gif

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
Type "clear && vix ."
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
Alt+d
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

# Connect to the demo workspace's SQLite database.
Ctrl+P
Type ">DB: Connections"
Sleep 900ms
Enter
Sleep 700ms
Type "a"
Sleep 300ms
Type "Demo"
Sleep 300ms
Down
Down
Type "db/demo.sqlite"
Sleep 500ms
Enter
Sleep 700ms
Enter
Sleep 1s
# A join across two tables, run with Ctrl+Enter.
Type "SELECT people.name, people.role, tasks.title FROM people JOIN tasks ON tasks.person_id = people.id;"
Sleep 700ms
Ctrl+Enter
Sleep 4s

Sleep 1s
