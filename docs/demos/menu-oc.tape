# OC menu: Open Container capabilities (T984, tasks.md).
# docker here is a stand-in (docs/demos/support/docker) listing made-up
# sample containers, so the recording needs no container engine.
# Regenerate with scripts/render-demos.sh --container --casts.

Output docs/demos/menu-oc.gif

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
Type "cp $SUPPORT/docker $H/ && export PATH=$H:$PATH"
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

# Open the menu (OC has no Alt letter: Org, then Right twice) and look through it.
Alt+o
Sleep 100ms
Right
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

# The containers panel; Tab moves on to images and volumes.
Ctrl+P
Type ">Containers"
Sleep 900ms
Enter
Sleep 3s
Tab
Sleep 2s
Tab
Sleep 2s
Escape

Sleep 1s
