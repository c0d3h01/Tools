<script lang="ts">
  // One page at a time from a PDF, for the page editors.
  import type { Snippet } from "svelte";
  import type { PdfPreview, Picture } from "~/engine/preview";
  import Pager from "./Pager.svelte";

  let { preview, index = $bindable(0), children }: { preview: PdfPreview; index?: number; children: Snippet<[Picture]> } = $props();
  let shown = $state.raw<{ index: number; picture: Picture } | null>(null);
  let error = $state("");

  $effect(() => {
    const wanted = index;
    let current = true;
    let bitmap: ImageBitmap | null = null;
    preview.page(wanted, 1400).then(
      (picture) => {
        if (!current) return picture.bitmap.close();
        bitmap = picture.bitmap;
        shown = { index: wanted, picture };
        error = "";
      },
      (e: Error) => {
        if (current) error = e.message;
      },
    );
    return () => {
      current = false;
      bitmap?.close();
    };
  });
</script>

<Pager bind:index count={preview.pages} noun="page" />
{#if error}<p class="notice notice--danger" role="alert">{error}</p>{/if}
{#if shown?.index === index}{@render children(shown.picture)}{/if}
