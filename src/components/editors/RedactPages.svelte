<script lang="ts">
  // Redact PDF: areas drawn on pages, kept as fractions of each page.
  import type { PdfPreview, Picture } from "~/engine/preview";
  import AreaStage, { type Area } from "./AreaStage.svelte";
  import Page from "./Page.svelte";

  let { preview, values = $bindable() }: { preview: PdfPreview; values: Record<string, unknown> } = $props();
  let index = $state(0);
  let selected = $state(0);
  let byPage = $state<Record<number, Area[]>>({});

  const here = $derived(byPage[index] ?? []);
  const all = $derived(Object.entries(byPage).flatMap(([page, areas]) => areas.map((a) => ({ page: Number(page), ...a }))));
  const pages = $derived(new Set(all.map((a) => a.page)).size);
  $effect(() => {
    values.areas = all.map((a) => ({ ...a }));
  });

  const scale = (a: Area, w: number, h: number): Area => ({ x: a.x * w, y: a.y * h, width: a.width * w, height: a.height * h });
  function remove() {
    byPage[index] = here.filter((_, i) => i !== selected);
    selected = Math.max(0, selected - 1);
  }
</script>

<Page {preview} bind:index>
  {#snippet children(picture: Picture)}
    <AreaStage
      {picture}
      multiple
      bind:selected
      areas={here.map((a) => scale(a, picture.width, picture.height))}
      name={(i) => `Area ${i + 1} of ${here.length} to black out`}
      describedby="redact-help"
      onchange={(next) => (byPage[index] = next.map((a) => scale(a, 1 / picture.width, 1 / picture.height)))}
    />
  {/snippet}
</Page>
<div class="summary">
  <p class="field__help" id="redact-help">
    <span aria-live="polite">{all.length ? `${all.length} area${all.length === 1 ? "" : "s"} on ${pages} page${pages === 1 ? "" : "s"}.` : "Drag over anything you want to hide."}</span>
    {#if all.length}Pages you draw on are saved as pictures. Delete removes the selected area.{/if}
  </p>
  {#if here[selected]}<button class="btn btn--ghost" type="button" onclick={remove}>Remove area</button>{/if}
</div>

<style>
  .summary {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2) var(--space-4);
    min-height: var(--size-hit);
  }
</style>
