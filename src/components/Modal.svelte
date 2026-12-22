<script lang="ts">
  import type { Snippet } from "svelte";
  import Icon from "./Icon.svelte";

  // Native <dialog>: focus trapping, Escape and inertness come from the browser.
  let { open = $bindable(false), title, children }: { open: boolean; title: string; children: Snippet } = $props();
  let dialog: HTMLDialogElement;
  const titleId = `modal-${Math.random().toString(36).slice(2, 9)}`;
  $effect(() => {
    if (open && !dialog.open) dialog.showModal();
    else if (!open && dialog.open) dialog.close();
  });
</script>

<dialog bind:this={dialog} class="modal" aria-labelledby={titleId} onclose={() => (open = false)}>
  <header class="modal__head">
    <h2 id={titleId}>{title}</h2>
    <button class="btn btn--quiet btn--icon" type="button" aria-label="Close" onclick={() => (open = false)}><Icon name="close" /></button>
  </header>
  <div class="modal__body">{@render children()}</div>
</dialog>

<style>
  .modal {
    width: min(28rem, 100% - 2 * var(--space-4));
    max-width: none;
    padding: var(--space-4) var(--space-5) var(--space-5);
    border: var(--border-thin) solid var(--color-border-subtle);
    border-radius: var(--radius-lg);
    background: var(--color-surface);
    color: var(--color-text);
  }
  .modal::backdrop {
    background: var(--color-scrim);
  }
  .modal__head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    margin-right: calc(-1 * var(--space-3));
  }
  .modal__head h2 {
    font-size: var(--text-lg);
    font-weight: var(--weight-semibold);
  }
</style>
