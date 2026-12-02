#!/usr/bin/env bash
# Regenerate every demo GIF under docs/demos/ from its .tape script,
# without a headless browser (improvement plan T406, tasks.md).
#
# `scripts/render-demos.sh` (real VHS) is the documented, primary way to do
# this -- use it if your machine can run headless Chrome/Chromium. This
# script is for the opposite case: an environment whose headless browser is
# killed outright (see scripts/vhs_lite.py's own docstring for the full
# story) and so cannot run VHS's screenshot-based pipeline at all. It
# produces the same docs/demos/*.gif outputs via a different pipeline that
# never touches a browser: a real pty (pexpect) drives Vix, a hand-written
# asciicast v2 recorder captures it, and agg
# <https://github.com/asciinema/agg> (pure-Rust font rendering) turns that
# into the GIF.
#
# Prerequisites:
#   - Python 3 with `pexpect` (pip install --user pexpect)
#   - `agg` on PATH -- crates.io's "agg" is a different, unrelated crate
#     (Anti-Grain Geometry), so install asciinema's from source:
#       git clone https://github.com/asciinema/agg /tmp/agg-src
#       cargo install --path /tmp/agg-src
#
# Not part of CI or `scripts/check`, same as scripts/render-demos.sh: run
# this by hand after a change that affects what a demo shows, review the
# refreshed GIF(s), and commit them.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."

# Without agg, scripts/cast_to_gif.py (pyte + Pillow) renders the GIF.
if command -v agg >/dev/null 2>&1; then
	render() { agg "$1" "$2"; }
elif python3 -c "import pyte, PIL" >/dev/null 2>&1; then
	render() { python3 scripts/cast_to_gif.py "$1" "$2"; }
else
	echo "neither agg nor pyte+Pillow found -- see this script's header" >&2
	exit 1
fi
if ! python3 -c "import pexpect" >/dev/null 2>&1; then
	echo "pexpect not importable -- install it: pip install --user pexpect" >&2
	exit 1
fi

# Tapes marked "# Requires: ai-agents" drive the real installed claude and
# codex (network, your logins, usage): only with VIX_DEMO_AGENTS=1, which
# also builds the feature (and isolated-user-dirs, so your own Vix settings
# stay out of the demo).
if [ "${VIX_DEMO_AGENTS:-0}" = 1 ]; then
	echo "==> cargo build --release (ai-agents)"
	cargo build --release -p vix-tui --features ai-agents,vix-fileops/isolated-user-dirs
else
	echo "==> cargo build --release"
	cargo build --release
fi
export PATH="$PWD/target/release:$PATH"

# Every tape gets its own fresh copy of tui/examples/demo-workspace in a new
# scratch git repository on branch main, exported as VIX_DEMO_WORKSPACE (the
# tapes cd there), exactly as scripts/render-demos.sh does: the status bar
# shows "main" whatever branch this checkout is on, and no tape can change the
# committed fixture.
root=$PWD
scratch=$(mktemp -d "${TMPDIR:-/tmp}/vix-demos.XXXXXX")
trap 'rm -rf "$scratch"' EXIT
new_workspace() {
	local ws
	ws=$(mktemp -d "$scratch/ws.XXXXXX")/demo-workspace
	mkdir "$ws"
	cp -R "$root/tui/examples/demo-workspace/." "$ws"
	(
		cd "$ws"
		export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1
		git init -q -b main
		git add -A
		git -c user.name=Vix -c user.email=demo@example.invalid commit -q -m "Demo workspace"
	)
	echo "$ws"
}

count=0
skipped=0
for tape in docs/demos/*.tape; do
	if grep -q '^# Requires: ai-agents' "$tape" && [ "${VIX_DEMO_AGENTS:-0}" != 1 ]; then
		echo "==> skip $tape (set VIX_DEMO_AGENTS=1 to record it)"
		continue
	fi
	need=$(sed -n 's/^# Requires: \([A-Za-z0-9_.-]*\).*/\1/p' "$tape" | head -n 1)
	if [ "$need" != ai-agents ] && [ -n "$need" ] && ! command -v "$need" >/dev/null 2>&1; then
		echo "==> skip $tape ($need not on PATH)"
		skipped=$((skipped + 1))
		continue
	fi
	out_gif=$(grep -m1 '^Output ' "$tape" | awk '{print $2}')
	cast="$(mktemp -t vhs-lite-XXXXXX).cast"
	echo "==> $tape -> $cast"
	VIX_DEMO_WORKSPACE=$(new_workspace) python3 scripts/vhs_lite.py "$tape" "$cast"
	echo "==> render $cast -> $out_gif"
	render "$cast" "$out_gif"
	rm -f "$cast"
	count=$((count + 1))
done

echo "OK: regenerated $count demo GIF(s) from docs/demos/*.tape (browser-free pipeline; $skipped skipped: a required program is missing)"
