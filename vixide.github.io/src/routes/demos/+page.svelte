<script lang="ts">
  import DemoReplay from '#lib/DemoReplay.svelte';
  import { availableDemos, mediaFor } from '#lib/demos.ts';

  // Whether the last sync found any .cast, i.e. whether the replays exist yet.
  const anyReplay = availableDemos.some((d) => mediaFor(d.file)?.cast);
</script>

<section class="section prose centered">
  <h1>Demos</h1>
  <p>
    Each recording is the real <code>vix</code> program in a terminal, working
    on the demo workspace that ships in the repository, driven by a script
    you can read and run yourself (<code>docs/demos/*.tape</code>). Beside
    each one, the steps say what happens and which keys do it.
  </p>
  {#if anyReplay}
    <p>
      Where a recording has a replay, it plays in this page as a terminal
      session you can pause and seek, and starts when you scroll to it. If
      your system asks for reduced motion, nothing moves until you press
      <strong>Play the recording</strong>. With the player focused,
      <kbd>Space</kbd> plays or pauses, <kbd>←</kbd> and <kbd>→</kbd> seek,
      and <kbd>F</kbd> toggles full screen.
    </p>
  {:else}
    <p>
      If your system asks for reduced motion, each recording shows its last
      frame as a still picture instead of an animation.
    </p>
  {/if}
  <nav class="toc" aria-label="On this page">
    <ul>
      {#each availableDemos as demo (demo.file)}
        <li><a href={`#${demo.file}`}>{demo.title}</a></li>
      {/each}
    </ul>
  </nav>
</section>

<section class="section site-demo-list" aria-label="Recordings">
  {#each availableDemos as demo (demo.file)}
    <DemoReplay {demo} />
  {/each}
  <p class="section-more">
    <a class="button button-primary" href="/install/">Install Vix</a>
  </p>
</section>
