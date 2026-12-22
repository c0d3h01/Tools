<script lang="ts">
  let {
    accept = "",
    multiple = false,
    label = "Choose files",
    hint = "",
    compact = false,
    onfiles,
  }: { accept?: string; multiple?: boolean; label?: string; hint?: string; compact?: boolean; onfiles: (files: File[]) => void } = $props();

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
  <button class={["btn", compact ? "btn--ghost" : "btn--primary btn--lg"]} type="button" onclick={() => input.click()}>{label}</button>
  <p class="dropzone__or">or drop {multiple ? "files" : "it"} here</p>
  {#if hint && !compact}<p class="dropzone__hint">{hint}</p>{/if}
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
  .dropzone {
    display: grid;
    justify-items: center;
    align-content: center;
    gap: var(--space-2);
    min-height: 18rem;
    padding: var(--space-6);
    border: var(--border-thin) dashed var(--color-border);
    border-radius: var(--radius-lg);
    color: var(--color-text-muted);
    text-align: center;
  }
  .dropzone--over {
    border: var(--border-thin) solid var(--color-accent);
    background: var(--color-accent-tint);
  }
  .dropzone__hint {
    margin-top: var(--space-4);
    font-size: var(--text-sm);
  }
  .dropzone--compact {
    grid-auto-flow: column;
    justify-content: start;
    align-items: center;
    gap: var(--space-3);
    min-height: 0;
    padding: var(--space-2);
  }
  @media (max-width: 39.99rem) {
    .dropzone {
      min-height: 14rem;
    }
    .dropzone--compact {
      min-height: 0;
    }
  }
</style>
