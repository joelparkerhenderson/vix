#!/usr/bin/env bash
# Regenerate every demo GIF under docs/demos/ from its .tape script
# (improvement plan T406, tasks.md).
#
# Prerequisites: vhs <https://github.com/charmbracelet/vhs>, which in turn
# needs ttyd and a headless-capable Chrome/Chromium on PATH -- on macOS/
# Linux, `brew install vhs` pulls in ttyd and ffmpeg as formula
# dependencies (Chrome/Chromium is expected to already be installed
# separately). See vhs's own README for other platforms.
#
# Not part of CI or `scripts/check`: recording a real terminal session
# needs a real (or headless-capable) display and is comparatively slow --
# run this by hand after a change that affects what a demo shows, review
# the refreshed GIF(s), and commit them.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."

if ! command -v vhs >/dev/null 2>&1; then
	echo "vhs not found on PATH -- install it first: brew install vhs" >&2
	echo "(or see https://github.com/charmbracelet/vhs#installation)" >&2
	exit 1
fi

echo "==> cargo build --release"
cargo build --release
export PATH="$PWD/target/release:$PATH"

# overview.tape and themes.tape both edit tui/examples/demo-workspace/rust-app/
# tui/src/main.rs; overview.tape saves its edit to disk, so themes.tape (which
# runs after it, alphabetically) would otherwise open the file mid-batch
# already carrying that edit. Reset the whole demo workspace first so every
# tape starts from its own clean, committed state, run order notwithstanding.
git checkout -- tui/examples/demo-workspace

# Every tape runs Vix with a fresh HOME and XDG directories, so your own
# settings, sessions and git configuration never reach a demo. A tape that
# needs a program (`# Requires: clangd` in lsp.tape) is skipped, with a note,
# when the program is not on PATH.
count=0
skipped=0
for tape in docs/demos/*.tape; do
	# ai-agents.tape drives the real claude and codex and needs Wait,
	# which only scripts/render-demos-lite.sh is set up for here.
	if grep -q '^# Requires: ai-agents' "$tape"; then
		echo "==> skip $tape (record it with VIX_DEMO_AGENTS=1 scripts/render-demos-lite.sh)"
		continue
	fi
	need=$(sed -n 's/^# Requires: \([A-Za-z0-9_.-]*\).*/\1/p' "$tape" | head -n 1)
	if [ -n "$need" ] && ! command -v "$need" >/dev/null 2>&1; then
		echo "==> skip $tape ($need not on PATH)"
		skipped=$((skipped + 1))
		continue
	fi
	echo "==> vhs $tape"
	vhs "$tape"
	count=$((count + 1))
done

echo "OK: regenerated $count demo GIF(s) from docs/demos/*.tape ($skipped skipped: a required program is missing)"
