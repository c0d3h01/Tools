<script lang="ts">
  // Rotate image: the picture as it will be saved.
  import type { Picked } from "~/lib/files";
  import Canvas from "./Canvas.svelte";
  import Images from "./Images.svelte";

  let { files, values }: { files: Picked[]; values: Record<string, unknown> } = $props();
  // The engine mirrors first and then turns; CSS applies the last function first.
  const transform = $derived(`rotate(${Number(values.angle ?? 0)}deg) scale(${values.flipH ? -1 : 1}, ${values.flipV ? -1 : 1})`);
</script>

<Images {files}>
  {#snippet children(picture)}
    <div class="turn"><Canvas bitmap={picture.bitmap} {transform} /></div>
  {/snippet}
</Images>

<style>
  /* Square, so the picture fits whichever way it is turned. */
  .turn {
    display: grid;
    place-items: center;
    width: min(100%, 60dvh);
    aspect-ratio: 1;
    margin-inline: auto;
  }
  .turn > :global(canvas) {
    min-width: 0;
    min-height: 0;
  }
</style>
