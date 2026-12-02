<script lang="ts">
  // One recording on /demos/: the terminal session replayed by
  // asciinema-player when the main repo rendered a .cast for it, with the
  // GIF (or, for reduced motion, its last-frame still) as the poster and the
  // fallback, and the steps written out beside it as the text alternative.
  //
  // The player is a pnpm dependency bundled by Vite into its own chunk, so
  // it is served from this site (no CDN) and fetched only when a replay
  // starts. Without reduced motion a replay starts when it scrolls into
  // view and pauses when it scrolls out; with reduced motion nothing moves
  // until the visitor presses Play. Without JavaScript, or with no .cast,
  // the figure stays the GIF or still.
  import { onMount } from 'svelte';
  import type { Player } from 'asciinema-player';
  import { mediaFor, type Demo } from '#lib/demos.ts';

  let { demo }: { demo: Demo } = $props();

  const media = $derived(mediaFor(demo.file));
  const castUrl = $derived(`/assets/demos/${demo.file}.cast`);

  let stage: HTMLDivElement | undefined = $state();
  let status: 'idle' | 'loading' | 'ready' | 'failed' = $state('idle');
  let reducedMotion = $state(false);
  let mounted = $state(false);
  let player: Player | undefined;
  let playing = false;
  let pausedOffscreen = false;

  async function start(autoPlay: boolean, focus: boolean): Promise<void> {
    if (status !== 'idle' || !stage) return;
    status = 'loading';
    try {
      const [{ create }] = await Promise.all([
        import('asciinema-player'),
        import('asciinema-player/dist/bundle/asciinema-player.css')
      ]);
      // Check the recording is there before swapping the figure out, so a
      // missing file leaves the GIF in place instead of an empty player.
      const response = await fetch(castUrl, { method: 'HEAD' });
      if (!response.ok) throw new Error(`${castUrl}: ${response.status}`);
      player = create(castUrl, stage, {
        autoPlay,
        preload: true,
        fit: 'width',
        idleTimeLimit: 2,
        controls: true,
        theme: 'auto/asciinema'
      });
      player.addEventListener('playing', () => (playing = true));
      player.addEventListener('pause', () => (playing = false));
      player.addEventListener('ended', () => (playing = false));
      status = 'ready';
      if (focus) {
        // The player's keyboard controls (Space, arrows, F) work once it
        // has focus; a Play button press means the visitor wants them now.
        requestAnimationFrame(() => stage?.querySelector<HTMLElement>('[tabindex]')?.focus());
      }
    } catch (error) {
      console.warn('Demo replay unavailable', error);
      status = 'failed';
    }
  }

  onMount(() => {
    mounted = true;
    reducedMotion = matchMedia('(prefers-reduced-motion: reduce)').matches;
    let observer: IntersectionObserver | undefined;
    if (media?.cast && !reducedMotion && stage) {
      observer = new IntersectionObserver(
        (entries) => {
          const visible = entries.some((e) => e.isIntersecting);
          if (visible && status === 'idle') {
            void start(true, false);
          } else if (visible && pausedOffscreen) {
            pausedOffscreen = false;
            void player?.play();
          } else if (!visible && playing) {
            pausedOffscreen = true;
            void player?.pause();
          }
        },
        { threshold: 0.4 }
      );
      observer.observe(stage.parentElement ?? stage);
    }
    return () => {
      observer?.disconnect();
      player?.dispose();
    };
  });
</script>

{#if media}
  <article class="site-demo-replay" id={demo.file} aria-labelledby={`${demo.file}-title`}>
    <div class="site-demo-text">
      <h2 id={`${demo.file}-title`}>{demo.title}</h2>
      <p>
        {demo.text}{#if demo.unreleased}{' '}<em>({demo.unreleased})</em>{/if}
      </p>
      <ol id={`${demo.file}-steps`} class="site-demo-steps">
        {#each demo.steps as step, i (i)}
          <li>{step}</li>
        {/each}
      </ol>
      <p class="site-demo-links">
        <a href={`https://github.com/vixide/vix/blob/main/docs/demos/${demo.file}.tape`}>The script that recorded it</a>
      </p>
    </div>
    <div class="site-demo-media">
      <div
        class="site-demo-stage"
        role="group"
        aria-label={`Terminal recording: ${demo.title}`}
        aria-describedby={`${demo.file}-steps`}
      >
        <div class="site-demo-player" class:site-demo-player-ready={status === 'ready'} bind:this={stage}></div>
        {#if status !== 'ready'}
          <picture>
            {#if media.poster}
              <source
                srcset={`/assets/demos/${demo.file}.png`}
                media="(prefers-reduced-motion: reduce)"
                width={media.width}
                height={media.height}
              />
            {/if}
            <img
              src={`/assets/demos/${demo.file}.gif`}
              width={media.width}
              height={media.height}
              loading="lazy"
              decoding="async"
              alt={`Vix demo, ${demo.title}: ${demo.text}`}
            />
          </picture>
        {/if}
      </div>
      {#if mounted && media.cast && reducedMotion && status === 'idle'}
        <p class="site-demo-actions">
          <button type="button" class="button button-primary" onclick={() => start(true, true)}>
            Play the recording<span class="visually-hidden">: {demo.title}</span>
          </button>
        </p>
      {/if}
      {#if status === 'failed'}
        <p class="site-demo-note" role="status">
          The replay could not be loaded; the animation shows the same session.
        </p>
      {/if}
    </div>
  </article>
{/if}
