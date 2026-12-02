# DB Workbench demo (T406, T835; tasks.md): connect to the demo workspace's
# seeded SQLite database, run a join query, and view the results grid.
# Regenerate with scripts/render-demos.sh.
# Render: lite -- running the query needs Ctrl+Enter (or F5), and VHS's
# terminal sends Ctrl+Enter as a plain Enter and cannot send F5, so the GIF
# is drawn from the scripts/vhs_lite.py recording instead.

Output docs/demos/db-workbench.gif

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

# Open the connections list and add the seeded demo.sqlite. `a` opens the
# add-connection form on the Name field; Kind already defaults to sqlite
# (Space would cycle it if it didn't), so the two Downs move straight to
# the File field.
Ctrl+P
Type ">DB: Connections"
Sleep 400ms
Enter
Sleep 500ms
Type "a"
Sleep 300ms
Type "Demo"
Sleep 300ms
Down
Down
Type "db/demo.sqlite"
Sleep 300ms
Enter
Sleep 500ms
Enter
Sleep 1s

# In the workbench: a join across the two seeded tables.
Type "SELECT people.name, people.role, tasks.title FROM people JOIN tasks ON tasks.person_id = people.id;"
Sleep 500ms
Ctrl+Enter
Sleep 3s
