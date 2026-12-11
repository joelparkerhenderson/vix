# vixide.github.io

The public site for [Vix](https://github.com/vixide/vix), a keyboard-friendly
terminal text editor and IDE — <https://vixide.github.io/>.

A SvelteKit project prerendered with `@sveltejs/adapter-static` and deployed
by GitHub Actions to GitHub Pages. It doesn't implement or ship any part of
the editor itself; it's the landing page, feature tour, and install
instructions.

Styled with [Lily Design System](https://lilydesignsystem.com/)'s
headless Svelte components (`@lilydesignsystem/svelte-headless`) — semantic
HTML and ARIA from the library, page CSS hand-written in
[`static/assets/style.css`](static/assets/style.css) against Lily's class
hooks and tokens. See [AGENTS.md](AGENTS.md) for the theme-file and
page-title conventions.

## Audience and content

The site is for a visitor deciding in about 30 seconds whether to try Vix.
The home page leads with what Vix is (a terminal text editor and IDE in
Rust, with familiar Ctrl/Cmd keys and a menu bar rather than modal editing
by default), a copyable install command, a real screenshot, a six-card
"Why Vix" grid, a short "New in 2.0" list followed, while `main` has any, by a
short "On main, not released yet" list of user-facing changes from the
changelog's `[Unreleased]` section (emptied when they ship), recorded demos and then one recording for each menu in the menu bar (captioned
"<Menu> menu: <what> capabilities"), each recording on its own row at every
width, the keys to
start with, links to the documentation's `for-*-users` guides and feature
comparison, the desktop GUIs, and the open-source/licensing facts.
`/whats-new/` is the 2.0 launch page (T745): highlights, upgrading notes and
an honest "not in 2.0 yet" list, drawn only from `CHANGELOG.md` and `tasks.md`.
A version is labelled as not released until it is; 2.0 shipped on
2026-11-06 and 3.2.0 is the current release. `/features/` is the grouped feature list with an on-page contents nav, a
"New in 2.0" section, a theme gallery, six demos beside the features they
show (command palette, find and replace, language server, Git hunk staging,
database workbench, IM share) and the rest in a Demos section; `/demos/`
has every recording with its steps written out and, once the main repo
ships `.cast` files, an in-page replay (see "Demos" below); `/install/` has every
published install route (Homebrew, installer script, Linux packages,
PowerShell, npm, cargo, direct download, the minimal build, the desktop
GUIs, building from source, with or without Cowork), a short list of the
channels that are templates only and not yet published, and a first-run
section. Every claim is checked against the main `vix`
repo (its `index.md`, `docs/`, crate specs and `CHANGELOG.md`); no number or
feature appears here that the repo doesn't state. Features from the
`vix` changelog's `[Unreleased]` section (work on `main` since the latest
release) are labelled as not released yet wherever they appear, and the only performance numbers
quoted are ones in the repo's `docs/performance/index.md`, with the machine
and conditions it gives.

Screenshots and demos are the main repo's `docs/demos/*.gif` recordings,
copied verbatim into `static/assets/demos/` (the site is exported as its
own repository, so it can't read them from `../docs` at build time).
Every image carries `width`/`height` and alt text; all but the hero image
and the theme gallery's first slide load lazily.

## Demos

The recordings are rendered in the main repo from its `docs/demos/*.tape`
VHS scripts, against its demo workspace: `<name>.gif` for each, and, from
the real-VHS re-render on, `<name>.cast`, the same terminal session as an
asciicast. The site never edits them.

- **Sync** — `pnpm run demos` (`scripts/sync-demos.js`) mirrors
  `../docs/demos/*.gif` and `*.cast` into `static/assets/demos/`,
  `../docs/demos/themes/*.png` into `static/assets/demos/themes/` and
  `../docs/demos/social-card.png` to `static/assets/social-card.png`,
  verbatim, and deletes any the source no longer has. `../docs/demos` is
  the main repo's directory when this site is its `vixide.github.io/`
  subproject; another path can be given as an argument or in `VIX_DEMOS`.
- **Stills** — for each GIF the sync also writes `<name>.png`, the GIF's
  last frame (made with `ffmpeg`, redone only when the GIF changed). It is
  what a visitor who asks for reduced motion sees instead of the
  animation, chosen by a `<picture>` media query, so it works without
  JavaScript.
- **Description** — the sync writes `src/lib/demo-media.json` (each
  recording's GIF size and whether its still and `.cast` exist; never
  edited by hand). `src/lib/demos.ts` holds the words: title, one-line
  caption (also the alt text) and the steps, each taken from the
  recording's `.tape` (`menuDemos` there lists the sixteen `menu-*`
  recordings in menu order); a recording whose feature is in the changelog's
  `[Unreleased]` section says so. A GIF with no entry there is not shown.
  `pnpm run check` runs `sync-demos.js --check`, which fails when the JSON
  does not match the files.
- **Features page** — `src/lib/DemoFigure.svelte` puts a recording inside
  the feature's list item, its caption linking to `/demos/#<name>`.
- **Demos page** — `src/lib/DemoReplay.svelte` shows, per recording, the
  heading, caption and numbered steps (the text alternative, read before
  the media and tied to it with `aria-describedby`), and the GIF or still.
  When a `.cast` exists the figure becomes an
  [asciinema-player](https://github.com/asciinema/asciinema-player) replay:
  the player is a pnpm dependency that Vite bundles into its own chunk, so
  it is served from this site, never a CDN, and is loaded only when a
  replay starts. Without reduced motion a replay starts when it scrolls
  into view and pauses when it scrolls out; with reduced motion nothing
  moves until the visitor presses **Play the recording**, which then moves
  focus into the player. The player's own keys work once it has focus
  (Space, arrow keys, F). Without JavaScript, with no `.cast`, or if the
  cast fails to load, the GIF or still stays. The page's intro only
  describes replays once some `.cast` exists.

The theme gallery (`src/lib/ThemeGallery.svelte`) shows one real
screenshot of Vix per bundled theme — the main repo's
`docs/demos/themes/*.png`, made by its `scripts/render-theme-gallery.py`
from the real `vix` binary in a pseudo-terminal, copied into
`static/assets/demos/themes/`. The slides sit in Lily's headless
`Carousel`, which the themes style as a scroll-snap row, so it works by
swiping with JavaScript off; previous/next buttons and a button per theme
scroll to a slide.

## Social cards

Every page carries Open Graph and Twitter card tags, rendered once by
`+layout.svelte` from the page's `title` and `description` (see
[AGENTS.md](AGENTS.md)). The image is `static/assets/social-card.png`, a
1200×630 PNG of a real Vix screenshot under a title band, copied from the
main repo's `docs/demos/social-card.png`. The same file is meant to be the
GitHub repository's social preview, which is uploaded by hand in the
repository settings.

Install commands are shown by `src/lib/CopyCommand.svelte`: a code block
plus Lily's headless `ClipboardCopyButton`, with a polite live region that
announces "Copied".

## Header: PickerBar

The header's controls are one `@lilydesignsystem/svelte-picker-bar`
`PickerBar` (0.5), which renders, in order:

- **Search** — searches the Vix documentation, the mdBook build of the main
  repo's `docs/` published at <https://vixide.github.io/vix/>. The query is
  sent as mdBook's own `?search=` parameter, so it opens real results; the
  site builds no search index of its own.
- **Theme** — all 57 Lily reference themes (`DEFAULT_THEMES`).
- **Language** — the 15 languages the Vix editor is fully translated into.
  It sets `lang`/`dir` on `<html>` (Arabic gets `dir="rtl"`) and reports
  its choice to the home page's text, see "Localized home page" below.
- **Text size** — Lily's seven-step scale (`DEFAULT_SIZES`).
- **Share** — Email, LinkedIn, Reddit, Bluesky, Mastodon, and Copy Link.

The bar's optional link picker and time-zone picker are not used: the nav
beside it already lists every page, and the site shows no times.

## Localized home page

The home page's plain text is translated into the editor's 15 languages
(`ar bn cy de en es fr ga gd hi ja pl pt ru zh`), per the repository's
Worldwide spec (T748). The page shows the language chosen in the header's
language picker, and on a first visit the picker's own navigator detection
(`detectFromNavigator`, stored under `vix:locale`) picks it.

- **Catalogs** — `src/lib/i18n/locales/<code>.json`, flat `key: string`
  files, one per language. `en.json` is the source of truth and defines
  every key; another language may omit a key and the page then shows the
  English string for it (per string, not per page).
- **Runtime** — `src/lib/i18n/index.svelte.ts` holds the current language
  in a Svelte 5 `$state` and exports `t(key, params)` (`{name}`
  placeholders). The layout passes `setLocale` as the picker's `onChange`,
  which fires when the picker mounts (after navigator/storage detection)
  and on every later change, so the helper follows exactly the state the
  picker writes. Text elements call `t()` directly and update reactively.
- **Inline markup** — a message may contain `<k>…</k>` (rendered as
  `<kbd>`), `<c>…</c>` (`<code>`) and `<a>…</a>` (a link to the `href` the
  page passes to `src/lib/Rich.svelte`). Nothing else is interpreted, and
  the text is never inserted as HTML.
- **Static prerender** — the state starts as English, so the prerendered
  HTML and the first client render are identical English (no hydration
  mismatch, no layout shift for English); other languages swap in after
  hydration. `<title>`, `<meta>` description and Open Graph tags stay
  English.
- **Right-to-left** — Arabic needs no extra code: the picker sets
  `dir="rtl"` on `<html>` and the page's logical CSS follows it.
- **Check** — `scripts/check-i18n.js` (run first by `pnpm run check`, or
  alone as `pnpm run check:i18n`) fails if a catalog has a key `en.json`
  lacks, a `{placeholder}` or markup tag its English string does not have,
  an empty string, or a missing or unexpected locale file.
- **Stays English** — Vix, command names and commands (`brew install …`,
  `cargo install vix-tui`, `vix ssh://host/path`), key names (`Ctrl+S`),
  license identifiers and the names of other editors. Menu names inside a
  sentence use the editor's own translation (`crates/vix-i18n/locales`).

Translated: the hero (eyebrow, heading, tagline, install note, buttons),
the at-a-glance labels, "Who it's for", the "switching editors" heading and
link texts, the FAQ, the open-source section and the closing call to
action. Not translated yet: the six "Why Vix" cards, "New in 2.0", the
demo captions and alt text, the keys table, the comparison table, the
desktop section, the header navigation and PickerBar labels, the footer,
the shared copy button's "Copy"/"Copied", and the other pages
(`/features/`, `/whats-new/`, `/install/`). The translations are the
editor's terminology in idiomatic prose, but no native speaker has
reviewed them.

## Themes

The theme stylesheets come from the `@lilydesignsystem/themes` npm package
rather than vendored copies. `scripts/copy-lily-themes.js` (run by `pnpm
run dev` and `pnpm run build`, or alone as `pnpm run themes`) copies the
package's `dist/*.css` into `static/assets/themes/`, which is gitignored,
so the site always serves exactly the installed package's themes and a
theme update is a version bump. The package's 57 files match PickerBar's
`DEFAULT_THEMES` slug for slug. Each theme also styles Lily's own
components (including every picker) in `@layer lily`, so `style.css` no
longer styles the pickers itself beyond laying out the bar.

## Develop

```sh
pnpm install
pnpm run dev       # http://localhost:5173
pnpm run build     # copies the Lily themes, then prerenders to build/
pnpm run preview   # serve the prerendered build locally
pnpm run check     # i18n catalog check, demo media check, then svelte-check
pnpm run demos     # copy the demos from ../docs/demos and describe them
```

## Routes

- `/` — home
- `/features/` — the grouped feature list, with demos beside six features
- `/demos/` — every recorded demo, its steps, and its replay where there is a `.cast`
- `/whats-new/` — what is new in 2.0: highlights, upgrading, and what is not done yet (launch kit, T745)
- `/install/` — every install option, the minimal build, desktop GUIs, and first run

## License

Licensed under your choice of Apache-2.0, BSD-3-Clause, MIT, GPL-2.0,
GPL-3.0, OGL-UK-3.0, or CC-BY-SA-4.0 — see [LICENSE](LICENSE).

---

Vix™ and Vix IDE™ are trademarks.
