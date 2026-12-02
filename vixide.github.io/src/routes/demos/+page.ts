import type { PageLoad } from './$types';

export const load: PageLoad = () => ({
  title: 'Demos — Vix',
  description:
    'Vix recorded in a real terminal: the command palette, find and replace, Git hunk staging, a language server, the database workbench, IM and more, each with a step-by-step description.'
});
