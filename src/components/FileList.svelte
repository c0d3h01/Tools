<script lang="ts">
  import type { Picked } from "~/lib/files";
  import { formatBytes } from "~/engine/util/files";
  import Icon from "./Icon.svelte";
  import { flip } from "svelte/animate";
  import { fade, fly } from "svelte/transition";
  import { prefersReducedMotion } from "svelte/motion";
  // Reduced motion: rows still fade in and out, they just do not travel.
  const ms = (n: number) => (prefersReducedMotion.current ? 0 : n);
  const travel = (n: number) => (prefersReducedMotion.current ? 0 : n);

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
    <li class="file-row" animate:flip={{ duration: ms(220) }} in:fly={{ y: travel(6), duration: 200 }} out:fade={{ duration: 140 }}>
      {#if ordered}<span class="file-row__index">{i + 1}</span>{:else}<span class="file-row__icon"><Icon name="file" size={18} /></span>{/if}
      <span class="file-row__name" title={f.name}>{f.name}</span>
      <span class="file-row__size">{formatBytes(f.size)}</span>
      {#if ordered && files.length > 1}
        <button class="btn btn--quiet btn--icon btn--sm" type="button" aria-label={`Move ${f.name} up`} disabled={i === 0} onclick={() => move(i, -1)}><Icon name="chevron" size={16} /></button>
        <button class="btn btn--quiet btn--icon btn--sm down" type="button" aria-label={`Move ${f.name} down`} disabled={i === files.length - 1} onclick={() => move(i, 1)}><Icon name="chevron" size={16} /></button>
      {/if}
      <button class="btn btn--quiet btn--icon btn--sm" type="button" aria-label={`Remove ${f.name}`} onclick={() => (files = files.filter((x) => x.id !== f.id))}><Icon name="close" size={16} /></button>
    </li>
  {/each}
</ol>

<style>
  /* minmax(0, 1fr): a long file name shortens with an ellipsis instead of
     widening the column past the screen. */
  .file-list {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: var(--space-2);
  }
  .file-row {
    display: flex;
    align-items: center;
    gap: var(--space-2) var(--space-3);
    min-height: var(--size-control-lg);
    padding: var(--space-1-5) var(--space-1-5) var(--space-1-5) var(--space-2);
    border: var(--border-thin) solid var(--color-divider);
    border-radius: var(--radius-md);
    background: var(--color-surface);
  }
  .file-row__index,
  .file-row__icon {
    display: grid;
    place-items: center;
    flex: none;
    width: 2rem;
    height: 2rem;
    border-radius: var(--radius-sm);
    background: var(--color-sunken-strong);
    color: var(--color-text-soft);
    font-size: var(--text-sm);
    font-weight: var(--weight-bold);
    font-variant-numeric: tabular-nums;
  }
  .file-row__name {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-weight: var(--weight-semibold);
  }
  .file-row__size {
    font-size: var(--text-xs);
    color: var(--color-text-muted);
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
