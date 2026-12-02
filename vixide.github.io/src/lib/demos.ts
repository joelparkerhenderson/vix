// The recorded demos: the main repo's docs/demos/<file>.tape VHS scripts,
// rendered against its demo workspace to docs/demos/<file>.gif (and, from
// the real-VHS re-render on, a docs/demos/<file>.cast terminal recording),
// copied into static/assets/demos/ by scripts/sync-demos.js. The copy here
// describes each recording; `media` (written by that script, never by
// hand) says which files exist and the GIF's size.
import media from './demo-media.json';

/** What one sync found for a recording: its GIF's size, and which of the
 *  still poster (`<file>.png`, the GIF's last frame) and the terminal
 *  recording (`<file>.cast`) exist. */
export type DemoMedia = { width: number; height: number; poster: boolean; cast: boolean };

export type Demo = {
  /** The file name, without extension, under docs/demos/ and static/assets/demos/. */
  file: string;
  title: string;
  /** One sentence: the caption, and the GIF's alt text after the title. */
  text: string;
  /** The text alternative: what happens, step by step, keys included. */
  steps: string[];
  /** Set when the feature shown is not in a release yet (CHANGELOG [Unreleased]). */
  unreleased?: string;
};

export const demos: Demo[] = [
  {
    file: 'overview',
    title: 'Overview',
    text: 'Open a file, edit, save, find, and browse the keyboard shortcuts.',
    steps: [
      'Vix opens on the demo workspace; Ctrl+B hides the file explorer and shows it again.',
      'Ctrl+P, then main.rs and Enter, opens the file by fuzzy name.',
      'A comment line is typed into the file and Ctrl+S saves it.',
      'Ctrl+F finds word_counts in the file.',
      'F1 shows the keyboard-shortcuts overlay.'
    ]
  },
  {
    file: 'palette',
    title: 'Command palette',
    text: 'Fuzzy file search, then commands with >, symbols with @ and lines with :.',
    steps: [
      'Ctrl+P opens the command palette; typing hello fuzzy-searches file names across the workspace.',
      'Typing >theme instead searches commands.',
      'main.rs is opened from the palette, then @word jumps to the word_counts function.',
      'Finally :18 jumps straight to line 18.'
    ]
  },
  {
    file: 'find',
    title: 'Find and replace',
    text: 'Find in the file, Find Next, replace every match, then search the whole workspace.',
    steps: [
      'Ctrl+F opens the find box in main.rs; typing counts highlights every match, and Enter moves to the next one.',
      'With the box closed, Ctrl+G (Find Next) repeats the search.',
      'Ctrl+R opens find and replace: word_counts is replaced with count_words everywhere in the file.',
      'Search in Workspace, from the command palette, lists every TODO in the workspace as path:line: text; Enter opens one at its line.'
    ]
  },
  {
    file: 'multi-cursor',
    title: 'Multiple cursors',
    text: 'Select every occurrence of a word and edit them all at once.',
    steps: [
      'Ctrl+F finds word_counts, and the word is selected.',
      'Select All Occurrences puts a cursor on every other occurrence in the file.',
      'Typing counts_per_word renames all of them at once.'
    ]
  },
  {
    file: 'git-hunks',
    title: 'Git hunk staging',
    text: 'Two changes in one file, staged one hunk at a time.',
    steps: [
      'notes.txt in a new Git repository has two separate changes: its first and its last line.',
      'Stage Hunk, from the command palette, stages only the first change.',
      'The Changes panel commits what is staged, with the message “Capitalize the first line”, so the second change is still a change.',
      'The cursor moves to the second change and Stage Hunk stages it too; the Changes panel shows the file staged.'
    ]
  },
  {
    file: 'lsp',
    title: 'Language server',
    text: 'Hover, go to definition and back, then a live error and the Diagnostics list, from clangd.',
    steps: [
      'Vix opens wordcount.c, a small C file, and asks whether to trust the workspace before it starts clangd; the answer is yes.',
      'Hover on the call to count_words shows the function’s signature and comment, from clangd.',
      'F12 goes to the definition and Alt+Left comes back.',
      'A mistake is typed, count_words(42), and clangd reports the wrong argument type as it is typed.',
      'Diagnostics… lists every problem; Enter jumps to one.'
    ]
  },
  {
    file: 'db-workbench',
    title: 'Database workbench',
    text: 'Connect to a SQLite database, run a join, view the grid.',
    steps: [
      'DB: Connections, from the command palette, lists the connections; a adds one called Demo for the file db/demo.sqlite.',
      'In the workbench a join of the people and tasks tables is typed and run with Ctrl+Enter.',
      'The results grid shows each person’s name and role beside the title of their task.'
    ]
  },
  {
    file: 'im-share',
    title: 'Share code in IM',
    text: 'Share a selection in the local Notes conversation, then jump back to the code from its path:line reference.',
    steps: [
      'The word_counts function, lines 22 to 28 of main.rs, is selected.',
      'IM → Share Selection shows exactly what will be sent, and to whom; nothing is sent until y.',
      'After moving to another file, IM → Chat Panel shows the snippet in Notes, a local conversation that needs no network or account.',
      'Up highlights the message and Enter opens its path:line reference, back at the code.'
    ]
  },
  {
    file: 'org-roam',
    title: 'Org-roam',
    text: 'Follow a link between notes, check backlinks, view the node graph.',
    steps: [
      'An Org-roam note opens; Follow Link on its first id: link opens the linked note.',
      'Backlinks lists the notes that link to it.',
      'Graph shows every note and link as a Mermaid diagram.'
    ]
  },
  {
    file: 'edit-surfaces',
    title: 'Table editor',
    text: 'Edit a CSV file as an interactive table.',
    steps: [
      'A CSV file opens as plain text; Edit Table, from the command palette, shows it as a grid.',
      'The arrow keys move to a cell, Enter edits it, and the new value 94 replaces the old one.'
    ]
  },
  {
    file: 'themes',
    title: 'Syntax highlighting',
    text: 'The default theme across a range of Rust constructs.',
    steps: [
      'A Rust file scrolls past doc comments, an attribute, string and number literals, keywords and a test module, each colored by the default theme.'
    ]
  },
  {
    file: 'ai-agents',
    title: 'Claude Code and Codex',
    text: 'Ask your installed Claude Code about the code, then let Codex fix it after you allow its edit.',
    steps: [
      'AI → Agent Conversations… starts a Claude Code conversation in a Vix panel, and Claude Code answers a question about the word_counts function.',
      'A Codex conversation in the same window is asked to fix the FIXME; Codex asks before it writes, showing the request in full, and Ctrl+Y allows it.',
      'Closing the conversation shows the file, already reloaded with the fix.'
    ],
    unreleased: 'an opt-in build feature, not released yet'
  }
];

const known = media as Record<string, DemoMedia>;

/** The media found for one recording, or undefined when its GIF is missing. */
export function mediaFor(file: string): DemoMedia | undefined {
  return known[file];
}

/** Every described recording whose GIF the last sync copied, in order. */
export const availableDemos = demos.filter((d) => known[d.file]);

/** One recording by file name; throws at build time if it is not described. */
export function demo(file: string): Demo {
  const found = demos.find((d) => d.file === file);
  if (!found) throw new Error(`No demo is described for docs/demos/${file}.gif`);
  return found;
}
