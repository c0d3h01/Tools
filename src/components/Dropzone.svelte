<script lang="ts">
  import Icon from "./Icon.svelte";

  let {
    es = false,
    accept = "",
    multiple = false,
    label = "Choose files",
    hint = "",
    compact = false,
    onfiles,
  }: { es?: boolean; accept?: string; multiple?: boolean; label?: string; hint?: string; compact?: boolean; onfiles: (files: File[]) => void } = $props();

  let over = $state(false);
  let input: HTMLInputElement;

  function drop(e: DragEvent) {
    e.preventDefault();
    over = false;
    const files = [...(e.dataTransfer?.files ?? [])];
    if (files.length) onfiles(multiple ? files : files.slice(0, 1));
  }
</script>

<div
  class="dropzone"
  class:dropzone--over={over}
  class:dropzone--compact={compact}
  role="presentation"
  ondragenter={(e) => (e.preventDefault(), (over = true))}
  ondragover={(e) => e.preventDefault()}
  ondragleave={(e) => {
    if (!(e.currentTarget as HTMLElement).contains(e.relatedTarget as Node)) over = false;
  }}
  ondrop={drop}
>
  {#if !compact}<span class="dropzone__sheets" aria-hidden="true"><i></i><i></i><i></i></span>{/if}
  {#if compact}
    <button class="btn btn--ghost dropzone__add" type="button" onclick={() => input.click()}><Icon name="plus" size={18} /> {label}</button>
    <span class="dropzone__hint">{es?"o arrastra archivos aquí":"or drop files here"}</span>
  {:else}
    <span class="dropzone__badge"><Icon name="upload" size={26} /></span>
    <p class="dropzone__title">{es?"Arrastra aquí tus archivos":multiple?"Drop files here":"Drop a file here"}</p>
    <div class="dropzone__actions">
      <button class="btn btn--primary btn--lg" type="button" onclick={() => input.click()}>{label}</button>
    </div>
    {#if hint}<p class="dropzone__hint"><Icon name="lock" size={14} /> {hint}</p>{/if}
  {/if}
  <input
    bind:this={input}
    type="file"
    {accept}
    {multiple}
    hidden
    onchange={() => {
      const files = [...(input.files ?? [])];
      input.value = "";
      if (files.length) onfiles(files);
    }}
  />
</div>

<style>
  /* A dashed outline that firms up and tints when a file is held over it. */
  .dropzone {
    position: relative;
    isolation: isolate;
    display: grid;
    justify-items: center;
    gap: var(--space-3);
    padding: var(--space-8) var(--space-5);
    text-align: center;
    color: var(--color-text-muted);
  }
  .dropzone__sheets,
  .dropzone__sheets i {
    position: absolute;
    inset: 0;
    border-radius: var(--radius-lg);
    pointer-events: none;
  }
  .dropzone__sheets {
    z-index: -1;
  }
  .dropzone__sheets i:not(:last-child) {
    display: none;
  }
  .dropzone__sheets i:last-child {
    border: var(--border-thin) dashed var(--color-border-subtle);
    background: var(--color-surface);
    transition: border-color var(--duration-fast) ease, background-color var(--duration-fast) ease, transform var(--motion-move);
  }
  .dropzone--over .dropzone__sheets i:last-child {
    border-style: solid;
    border-color: var(--color-text);
    background: var(--color-sunken);
    transform: scale(1.01);
  }
  .dropzone__badge {
    display: grid;
    place-items: center;
    width: 2.75rem;
    height: 2.75rem;
    border-radius: var(--radius-md);
    background: var(--color-sunken);
    color: var(--color-text);
    box-shadow: inset 0 0 0 1px var(--color-divider);
    transition: background-color var(--duration-fast) ease, transform var(--motion-move);
  }
  .dropzone--over .dropzone__badge {
    background: var(--color-marker);
    color: var(--color-on-marker);
    transform: translateY(-3px);
  }
  .dropzone__title {
    font-family: var(--font-display);
    font-size: var(--text-lg);
    font-weight: var(--weight-semibold);
    letter-spacing: var(--tracking-tight);
    line-height: var(--leading-snug);
    color: var(--color-text);
  }
  .dropzone__actions {
    display: flex;
    flex-wrap: wrap;
    justify-content: center;
    gap: var(--space-2);
  }
  .dropzone__hint {
    max-width: 34rem;
    font-size: var(--text-xs);
    line-height: var(--leading-snug);
  }
  .dropzone__hint :global(.icon) {
    display: inline-block;
    vertical-align: -0.2em;
    margin-right: var(--space-1);
  }
  .dropzone--compact {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-items: start;
    gap: var(--space-2) var(--space-3);
    padding: var(--space-2);
    border-radius: var(--radius-md);
    background: var(--color-sunken);
    box-shadow: inset 0 0 0 1px var(--color-edge);
    text-align: left;
    transition: background-color var(--duration-fast) ease, box-shadow var(--duration-fast) ease;
  }
  .dropzone--compact.dropzone--over {
    background: var(--color-accent-tint);
    box-shadow: inset 0 0 0 1px var(--color-edge-hover);
  }
  .dropzone--compact .dropzone__hint {
    padding-right: var(--space-2);
  }
</style>
