#!/usr/bin/env bash
# Regenerate every demo GIF under docs/demos/ from its .tape script
# (improvement plan T406, tasks.md), and optionally an asciinema .cast of
# each for the website's asciinema-player.
#
#   scripts/render-demos.sh [--container] [--casts] [--no-build] [TAPE...]
#
# With no TAPE, every docs/demos/*.tape is rendered.
#
#   --container  Do everything in containers (the `docker` CLI; Podman,
#                Colima or OrbStack behind it): build a Linux release `vix`
#                in the official rust image of the host's toolchain (or
#                vix-check-linux:<version>, from scripts/check-linux, when it
#                is present), reusing scripts/check-linux's named cargo
#                volumes; then run real VHS (ghcr.io/charmbracelet/vhs, plus
#                clangd, git, pexpect and pyte) on the tapes with that `vix`
#                first on PATH. Nothing is installed on the host. This is the
#                recommended way: VHS needs ttyd and headless Chromium, which
#                the image brings along.
#   --casts      Also record docs/demos/<name>.cast (asciicast v2) for each
#                tape with scripts/vhs_lite.py (a real pty; VHS itself writes
#                no casts). Needs python3 with pexpect and pyte.
#   --no-build   Use the `vix` already on PATH (what --container runs inside).
#
# Without --container the prerequisites are on the host: vhs
# <https://github.com/charmbracelet/vhs> with ttyd, ffmpeg and a
# headless-capable Chrome/Chromium, and cargo.
#
# How every tape runs: each one gets its own fresh copy of
# tui/examples/demo-workspace in a new scratch git repository on branch
# `main` (the fixture committed once), exported as VIX_DEMO_WORKSPACE; the
# tapes `cd "$VIX_DEMO_WORKSPACE"`. So the status bar always shows branch
# "main", whatever branch this checkout is on, no tape can change the
# committed fixture, and run order never matters. The tapes also give Vix a
# fresh HOME and XDG directories, so your own settings, sessions and git
# configuration never reach a demo. A tape that needs a program
# (`# Requires: clangd` in lsp.tape) is skipped, with a note, when the program
# is not on PATH. A tape marked `# Render: lite` needs a key VHS's terminal
# cannot send (db-workbench.tape runs its query with Ctrl+Enter), so its GIF is
# drawn from the scripts/vhs_lite.py recording (agg, else
# scripts/cast_to_gif.py) instead of by VHS. ai-agents.tape drives the real claude and codex and is
# recorded only with VIX_DEMO_AGENTS=1 scripts/render-demos-lite.sh.
#
# Not part of CI or `scripts/check`: recording a real terminal session is
# comparatively slow -- run this by hand after a change that affects what a
# demo shows, review the refreshed GIF(s) and casts, and commit them.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
root=$PWD

container=0
casts=0
build=1
tapes=()
while [ $# -gt 0 ]; do
	case "$1" in
	--container) container=1 ;;
	--casts) casts=1 ;;
	--no-build) build=0 ;;
	-h | --help)
		sed -n '2,/^set -euo/p' "$0" | sed '$d'
		exit 0
		;;
	-*)
		echo "scripts/render-demos.sh: unknown option '$1'" >&2
		exit 2
		;;
	*) tapes+=("$1") ;;
	esac
	shift
done
if [ ${#tapes[@]} -eq 0 ]; then
	tapes=(docs/demos/*.tape)
fi

if [ "$container" = 1 ]; then
	cli=${VIX_CONTAINER_CLI:-docker}
	rust=${VIX_LINUX_RUST:-$(rustc --version 2>/dev/null | sed -n 's/^rustc \([0-9][0-9.]*\)[ -].*/\1/p')}
	if [ -z "$rust" ]; then
		echo "scripts/render-demos.sh: no host rustc; set VIX_LINUX_RUST" >&2
		exit 1
	fi
	build_image=${VIX_LINUX_IMAGE:-vix-check-linux:$rust}
	if ! "$cli" image inspect "$build_image" >/dev/null 2>&1; then
		build_image="rust:$rust-bookworm"
	fi
	out=$root/target/demo-linux
	mkdir -p "$out"
	echo "==> cargo build --release -p vix-tui (Linux, in $build_image)"
	"$cli" run --rm --user "$(id -u):$(id -g)" \
		--cap-drop ALL --security-opt no-new-privileges \
		-v "$root:/src:ro" -v "$out:/out" \
		-v vix-check-linux-target:/cache/target \
		-v vix-check-linux-cargo:/cache/cargo \
		--tmpfs /tmp:exec \
		-e HOME=/tmp/home -e CARGO_HOME=/cache/cargo -e CARGO_TARGET_DIR=/cache/target \
		-e RUSTC_WRAPPER= -e CARGO_TERM_COLOR=never \
		-w /src "$build_image" \
		sh -c 'cargo build --release --locked -p vix-tui && cp /cache/target/release/vix /out/vix'

	vhs_base=${VIX_VHS_IMAGE:-ghcr.io/charmbracelet/vhs:latest}
	render_image=vix-render-demos:latest
	jj_version=${VIX_DEMO_JJ_VERSION:-0.48.0}
	echo "==> building $render_image on $vhs_base (cached after the first run)"
	load=""
	if "$cli" build --help 2>/dev/null | grep -q -- '--load'; then
		load="--load"
	fi
	# shellcheck disable=SC2086 # $load is empty or one flag
	"$cli" build -q $load -t "$render_image" - >/dev/null <<DOCKERFILE
# jj for menu-jj.tape, built from crates.io: the VHS image has no package.
FROM docker.io/library/rust:$rust-bookworm AS jj
RUN CARGO_HOME=/tmp/cargo CARGO_TARGET_DIR=/tmp/jj-target RUSTC_WRAPPER= cargo install --locked --version $jj_version jj-cli --root /jj
FROM $vhs_base
COPY --from=jj /jj/bin/jj /usr/local/bin/jj
RUN apt-get update \\
 && apt-get install -y --no-install-recommends clangd libc6-dev git python3 python3-pexpect python3-pyte python3-pil \\
 && rm -rf /var/lib/apt/lists/*
DOCKERFILE
	flags=(--no-build)
	if [ "$casts" = 1 ]; then
		flags+=(--casts)
	fi
	echo "==> rendering in $render_image"
	# shellcheck disable=SC2016 # $PATH and "$@" expand in the container's bash
	exec "$cli" run --rm --pull=never \
		-v "$root:/vix" -w /vix \
		-e VIX_DEMO_AGENTS=0 -e TERM=xterm-256color -e VIX_DEMO_SCRATCH=/home/demo \
		--entrypoint bash "$render_image" \
		-c 'PATH=/vix/target/demo-linux:$PATH exec scripts/render-demos.sh "$@"' \
		render-demos "${flags[@]}" "${tapes[@]}"
fi

if ! command -v vhs >/dev/null 2>&1; then
	echo "vhs not found on PATH -- use --container, or install vhs" >&2
	echo "(see https://github.com/charmbracelet/vhs#installation)" >&2
	exit 1
fi
if [ "$build" = 1 ]; then
	echo "==> cargo build --release -p vix-tui"
	cargo build --release -p vix-tui
	export PATH="$root/target/release:$PATH"
fi

# Where the workspace copies go: VIX_DEMO_SCRATCH (the container uses
# /home/demo, so paths in a demo read /home/demo/demo-workspace/...), else a
# new temporary directory.
if [ -n "${VIX_DEMO_SCRATCH:-}" ]; then
	scratch=$VIX_DEMO_SCRATCH
	mkdir -p "$scratch"
	trap 'rm -rf "$scratch/demo-workspace"' EXIT
else
	scratch=$(mktemp -d "${TMPDIR:-/tmp}/vix-demos.XXXXXX")
	trap 'rm -rf "$scratch"' EXIT
fi

# A fresh copy of the demo workspace, committed in a new git repository on
# branch main, with none of your git configuration involved. Each call
# replaces the previous copy (the tapes run one at a time).
new_workspace() {
	local ws=$scratch/demo-workspace
	rm -rf "$ws"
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
for tape in "${tapes[@]}"; do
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
	cast="docs/demos/$(basename "$tape" .tape).cast"
	if grep -q '^# Render: lite' "$tape"; then
		# A key VHS cannot send (see the tape): draw the GIF from the
		# vhs_lite.py recording, with agg or else scripts/cast_to_gif.py.
		[ "$casts" = 1 ] || cast="$scratch/$(basename "$tape" .tape).cast"
		gif=$(sed -n 's/^Output \(.*\)$/\1/p' "$tape" | head -n 1)
		echo "==> vhs_lite.py $tape -> $cast -> $gif"
		VIX_DEMO_WORKSPACE=$(new_workspace) python3 scripts/vhs_lite.py "$tape" "$cast"
		if command -v agg >/dev/null 2>&1; then
			agg "$cast" "$gif"
		else
			python3 scripts/cast_to_gif.py "$cast" "$gif"
		fi
		count=$((count + 1))
		continue
	fi
	echo "==> vhs $tape"
	VIX_DEMO_WORKSPACE=$(new_workspace) vhs "$tape"
	if [ "$casts" = 1 ]; then
		echo "==> vhs_lite.py $tape -> $cast"
		VIX_DEMO_WORKSPACE=$(new_workspace) python3 scripts/vhs_lite.py "$tape" "$cast"
	fi
	count=$((count + 1))
done

echo "OK: regenerated $count demo(s) from docs/demos/*.tape ($skipped skipped: a required program is missing)"
