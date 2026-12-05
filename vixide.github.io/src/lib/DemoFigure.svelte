<script lang="ts">
  // One recording as a figure beside the feature it shows (features page).
  // The GIF animates; a visitor who asks for reduced motion gets the still
  // of its last frame instead, chosen by <picture> with no script at all.
  // The caption links to the recording's entry on /demos/, which has the
  // step-by-step description and, where there is a .cast, the replay.
  import { demo as describeDemo, mediaFor } from '#lib/demos.ts';

  let { file }: { file: string } = $props();

  const d = $derived(describeDemo(file));
  const media = $derived(mediaFor(file));
</script>

{#if media}
  <figure class="demo site-demo-figure">
    <picture>
      {#if media.poster}
        <source
          srcset={`/assets/demos/${file}.png`}
          media="(prefers-reduced-motion: reduce)"
          width={media.width}
          height={media.height}
        />
      {/if}
      <img
        src={`/assets/demos/${file}.gif`}
        width={media.width}
        height={media.height}
        loading="lazy"
        decoding="async"
        alt={`Vix demo, ${d.title}: ${d.text}`}
      />
    </picture>
    <figcaption>
      <strong>{d.title}{d.title.endsWith(' menu') ? ':' : '.'}</strong>
      {d.text}{#if d.unreleased}{' '}({d.unreleased}){/if}
      <a href={`/demos/#${file}`}>{media.cast ? 'Replay it and read the steps' : 'Read the steps'}</a>
    </figcaption>
  </figure>
{/if}
