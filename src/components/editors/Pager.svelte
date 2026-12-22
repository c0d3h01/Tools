<script lang="ts">
  // Steps through pages or images.
  import Icon from "../Icon.svelte";
  let { index = $bindable(), count, noun }: { index: number; count: number; noun: string } = $props();
</script>

{#if count > 1}
  <div class="pager">
    <button class="btn btn--quiet btn--icon back" type="button" aria-label={`Previous ${noun}`} disabled={index === 0} onclick={() => index--}><Icon name="chevron" size={16} /></button>
    <span class="tabular" aria-live="polite">{noun[0]!.toUpperCase() + noun.slice(1)} {index + 1} of {count}</span>
    <button class="btn btn--quiet btn--icon" type="button" aria-label={`Next ${noun}`} disabled={index >= count - 1} onclick={() => index++}><Icon name="chevron" size={16} /></button>
  </div>
{/if}

<style>
  .pager {
    display: flex;
    align-items: center;
    gap: var(--space-1);
  }
  .back :global(.icon) {
    transform: rotate(180deg);
  }
</style>
