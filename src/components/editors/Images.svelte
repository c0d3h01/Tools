<script lang="ts">
  // One picture at a time from the chosen images, for the image editors.
  import type { Snippet } from "svelte";
  import { openPicture, type Picture } from "~/engine/preview";
  import type { Picked } from "~/lib/files";
  import Pager from "./Pager.svelte";

  let { files, children }: { files: Picked[]; children: Snippet<[Picture, Picked]> } = $props();
  let index = $state(0);
  let shown = $state.raw<{ file: Picked; picture: Picture } | null>(null);
  let error = $state("");
  const file = $derived(files[Math.min(index, files.length - 1)]);

  $effect(() => {
    if (index > files.length - 1) index = Math.max(0, files.length - 1);
  });
  $effect(() => {
    const wanted = file;
    if (!wanted) return;
    let current = true;
    let picture: Picture | null = null;
    openPicture(wanted).then(
      (p) => {
        if (!current) return p.bitmap.close();
        picture = p;
        shown = { file: wanted, picture: p };
        error = "";
      },
      (e: Error) => {
        if (!current) return;
        shown = null;
        error = e.message;
      },
    );
    return () => {
      current = false;
      picture?.bitmap.close();
    };
  });
</script>

<Pager bind:index count={files.length} noun="image" />
{#if error}<p class="notice notice--danger" role="alert">{error}</p>{/if}
{#if shown && shown.file.id === file?.id}{@render children(shown.picture, shown.file)}{/if}
