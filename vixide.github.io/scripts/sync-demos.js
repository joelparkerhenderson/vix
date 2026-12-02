#!/usr/bin/env node
// Copy the recorded demos from the main repo into this site, and describe
// them for the pages (see "Demos" in index.md).
//
//   node scripts/sync-demos.js [SOURCE]   (pnpm run demos)
//   node scripts/sync-demos.js --check    (run by pnpm run check)
//
// SOURCE is the main repo's docs/demos/ directory: by default ../docs/demos,
// which is where it is when this site is the vix monorepo's
// vixide.github.io/ subproject; VIX_DEMOS or the first argument name
// another one. The sync mirrors, verbatim:
//
//   SOURCE/*.gif and SOURCE/*.cast  ->  static/assets/demos/
//   SOURCE/themes/*.png             ->  static/assets/demos/themes/
//   SOURCE/social-card.png          ->  static/assets/social-card.png
//
// and deletes a GIF, cast or theme screenshot the source no longer has.
// For each GIF it also makes static/assets/demos/<name>.png, a still of the
// GIF's last frame shown instead of the animation when the visitor asks
// for reduced motion; that needs ffmpeg on PATH, and is redone only when
// the GIF changed or the still is missing. Last, it writes
// src/lib/demo-media.json: each recording's GIF size and whether its
// still and its .cast exist, which src/lib/demos.ts reads.
//
// --check rebuilds that description from static/assets/demos/ alone and
// fails when src/lib/demo-media.json disagrees, so a file dropped in by
// hand without a sync is caught.

import { spawnSync } from 'node:child_process';
import {
  copyFileSync, existsSync, mkdirSync, readFileSync, readdirSync, rmSync, statSync, writeFileSync
} from 'node:fs';
import { basename, dirname, extname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const dest = join(root, 'static', 'assets', 'demos');
const manifestPath = join(root, 'src', 'lib', 'demo-media.json');

/** File names in dir with the given extension, sorted; [] if dir is missing. */
function filesWith(dir, ext) {
  if (!existsSync(dir)) return [];
  return readdirSync(dir).filter((f) => extname(f) === ext && statSync(join(dir, f)).isFile()).sort();
}

/** The logical screen size from a GIF's header (bytes 6-9, little-endian). */
function gifSize(path) {
  const head = readFileSync(path).subarray(0, 10);
  if (head.toString('latin1', 0, 3) !== 'GIF') throw new Error(`${path} is not a GIF`);
  return { width: head.readUInt16LE(6), height: head.readUInt16LE(8) };
}

/** What static/assets/demos/ holds, keyed by recording name. */
function describe() {
  const media = {};
  for (const gif of filesWith(dest, '.gif')) {
    const name = basename(gif, '.gif');
    media[name] = {
      ...gifSize(join(dest, gif)),
      poster: existsSync(join(dest, `${name}.png`)),
      cast: existsSync(join(dest, `${name}.cast`))
    };
  }
  return media;
}

const json = (value) => `${JSON.stringify(value, null, 2)}\n`;

/** Make dir/ hold exactly src's files with this extension; returns the names whose bytes changed. */
function mirror(src, dir, ext) {
  mkdirSync(dir, { recursive: true });
  const wanted = filesWith(src, ext);
  for (const stale of filesWith(dir, ext)) {
    if (!wanted.includes(stale)) {
      rmSync(join(dir, stale));
      console.log(`removed ${join(dir, stale)}`);
    }
  }
  const changed = [];
  for (const file of wanted) {
    const from = join(src, file);
    const to = join(dir, file);
    if (existsSync(to) && readFileSync(to).equals(readFileSync(from))) continue;
    copyFileSync(from, to);
    changed.push(file);
    console.log(`copied ${file}`);
  }
  return changed;
}

function check() {
  const want = json(describe());
  const have = existsSync(manifestPath) ? readFileSync(manifestPath, 'utf8') : '';
  if (want !== have) {
    console.error(
      'src/lib/demo-media.json does not match static/assets/demos/: run `pnpm run demos` to sync the demos.'
    );
    process.exit(1);
  }
  console.log(`demo media OK (${Object.keys(JSON.parse(want)).length} recordings)`);
}

function sync(src) {
  if (filesWith(src, '.gif').length === 0) {
    console.error(
      `No demo GIFs in ${src}. Pass the main repo's docs/demos/ directory (or set VIX_DEMOS).`
    );
    process.exit(1);
  }
  const changedGifs = mirror(src, dest, '.gif');
  mirror(src, dest, '.cast');
  mirror(join(src, 'themes'), join(dest, 'themes'), '.png');
  const card = join(src, 'social-card.png');
  const cardTo = join(root, 'static', 'assets', 'social-card.png');
  if (existsSync(card) && !(existsSync(cardTo) && readFileSync(cardTo).equals(readFileSync(card)))) {
    copyFileSync(card, cardTo);
    console.log('copied social-card.png');
  }

  // Stills: one per GIF, none for a GIF that is gone.
  const gifs = filesWith(dest, '.gif').map((g) => basename(g, '.gif'));
  for (const png of filesWith(dest, '.png')) {
    if (!gifs.includes(basename(png, '.png'))) rmSync(join(dest, png));
  }
  const hasFfmpeg = spawnSync('ffmpeg', ['-version'], { stdio: 'ignore' }).status === 0;
  for (const name of gifs) {
    const still = join(dest, `${name}.png`);
    if (existsSync(still) && !changedGifs.includes(`${name}.gif`)) continue;
    rmSync(still, { force: true });
    if (!hasFfmpeg) {
      console.warn(`ffmpeg is not on PATH: no reduced-motion still for ${name}.gif`);
      continue;
    }
    // -update 1 rewrites the one output image for every frame decoded, so
    // the file left behind is the last frame: the end of the recording.
    const run = spawnSync(
      'ffmpeg',
      ['-v', 'error', '-y', '-i', join(dest, `${name}.gif`), '-update', '1', '-pix_fmt', 'rgb24', still],
      { stdio: 'inherit' }
    );
    if (run.status !== 0) {
      rmSync(still, { force: true });
      console.warn(`ffmpeg failed: no reduced-motion still for ${name}.gif`);
    } else {
      console.log(`made ${name}.png`);
    }
  }

  writeFileSync(manifestPath, json(describe()));
  console.log(`wrote src/lib/demo-media.json (${gifs.length} recordings)`);
}

const args = process.argv.slice(2);
if (args.includes('--check')) {
  check();
} else {
  sync(resolve(args[0] ?? process.env.VIX_DEMOS ?? join(root, '..', 'docs', 'demos')));
}
