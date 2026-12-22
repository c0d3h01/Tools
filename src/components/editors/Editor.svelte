<script lang="ts">
  // Picks the editor for a tool. ToolRunner loads this once a file is chosen.
  import type { EditorKind } from "~/catalog/types";
  import type { PdfPreview } from "~/engine/preview";
  import type { Picked } from "~/lib/files";
  import CropImage from "./CropImage.svelte";
  import CropPage from "./CropPage.svelte";
  import PickPages from "./PickPages.svelte";
  import RedactPages from "./RedactPages.svelte";
  import TurnImage from "./TurnImage.svelte";

  let {
    kind,
    toolId,
    files,
    preview,
    values = $bindable(),
  }: { kind: EditorKind; toolId: string; files: Picked[]; preview: PdfPreview | null; values: Record<string, unknown> } = $props();
</script>

<section class="editor" aria-label="Preview">
  {#if kind === "crop-image"}
    {#if values.mode === "area"}<CropImage {files} bind:values />{/if}
  {:else if kind === "turn-image"}
    <TurnImage {files} {values} />
  {:else if preview}
    {#if kind === "crop-page"}
      <CropPage {preview} bind:values />
    {:else if kind === "redact"}
      <RedactPages {preview} bind:values />
    {:else}
      <PickPages {toolId} {preview} bind:values />
    {/if}
  {/if}
</section>

<style>
  .editor {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: var(--space-3);
  }
</style>
