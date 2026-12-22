<script lang="ts">
  import type { Picked } from "~/lib/files";
  import { formatBytes } from "~/engine/util/files";
  import Icon from "./Icon.svelte";

  let { files = $bindable(), ordered = false }: { files: Picked[]; ordered?: boolean } = $props();

  function move(i: number, d: number) {
    const j = i + d;
    if (j < 0 || j >= files.length) return;
    const next = [...files];
    [next[i], next[j]] = [next[j]!, next[i]!];
    files = next;
  }
</script>

<ol class="file-list list-plain" aria-label="Selected files">
  {#each files as f, i (f.id)}
    <li class="file-row">
      {#if ordered}<span class="file-row__index">{i + 1}</span>{/if}
      <span class="file-row__name" title={f.name}>{f.name}</span>
      <span class="file-row__size">{formatBytes(f.size)}</span>
      {#if ordered && files.length > 1}
        <button class="btn btn--quiet btn--icon" type="button" aria-label={`Move ${f.name} up`} disabled={i === 0} onclick={() => move(i, -1)}><Icon name="chevron" size={16} /></button>
        <button class="btn btn--quiet btn--icon down" type="button" aria-label={`Move ${f.name} down`} disabled={i === files.length - 1} onclick={() => move(i, 1)}><Icon name="chevron" size={16} /></button>
      {/if}
      <button class="btn btn--quiet btn--icon" type="button" aria-label={`Remove ${f.name}`} onclick={() => (files = files.filter((x) => x.id !== f.id))}><Icon name="close" size={16} /></button>
    </li>
  {/each}
</ol>

<style>
  /* minmax(0, 1fr): a long file name shortens with an ellipsis instead of
     widening the column past the screen. */
  .file-list {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
  }
  .file-row {
    display: flex;
    align-items: center;
    gap: var(--space-1);
    min-height: var(--size-control-lg);
    border-bottom: var(--border-thin) solid var(--color-divider);
  }
  .file-row__index {
    flex: none;
    min-width: 1.5rem;
    color: var(--color-text-muted);
    font-variant-numeric: tabular-nums;
  }
  .file-row__name {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-weight: var(--weight-medium);
  }
  .file-row__size {
    margin-inline: var(--space-3);
    color: var(--color-text-muted);
    font-size: var(--text-sm);
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }
  @media (max-width: 26rem) {
    .file-row__size {
      display: none;
    }
  }
  .file-row button[aria-label^="Move"] :global(.icon) {
    transform: rotate(-90deg);
  }
  .file-row button.down :global(.icon) {
    transform: rotate(90deg);
  }
</style>
