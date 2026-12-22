<script lang="ts">
  import { dismiss, toasts } from "~/lib/toast.svelte";
  import Icon from "./Icon.svelte";
</script>

<div class="toaster" role="status" aria-live="polite">
  {#each toasts as t (t.id)}
    <div class="toast">
      <span>{t.message}</span>
      <button class="btn btn--quiet btn--icon" type="button" aria-label="Dismiss" onclick={() => dismiss(t.id)}><Icon name="close" size={16} /></button>
    </div>
  {/each}
</div>

<style>
  .toaster {
    position: fixed;
    right: var(--space-4);
    bottom: var(--space-4);
    z-index: var(--layer-toast);
    display: grid;
    gap: var(--space-2);
    max-width: min(26rem, 100% - 2 * var(--space-4));
    pointer-events: none; /* only the messages take clicks */
  }
  /* Phones: at the top, clear of the run button at the bottom. */
  @media (max-width: 39.99rem) {
    .toaster {
      top: calc(var(--space-4) + env(safe-area-inset-top));
      bottom: auto;
      left: var(--space-4);
    }
  }
  .toast {
    pointer-events: auto;
    display: flex;
    align-items: center;
    gap: var(--space-2);
    padding: var(--space-1) var(--space-1) var(--space-1) var(--space-4);
    border-radius: var(--radius-md);
    background: var(--color-inverse);
    color: var(--color-on-inverse);
    font-size: var(--text-sm);
  }
  .toast span {
    flex: 1;
    overflow-wrap: anywhere;
  }
  .toast :global(.btn) {
    --_fg: var(--color-on-inverse);
    --_bg: transparent;
  }
</style>
