<script lang="ts">
  import { MARKS } from "./marks";
  // A tool's mark. `tile` draws it like the logo, on an ink tile with its ruler;
  // without, the bare shape takes the text colour, for lists.
  let { id, size = 18, tile = false }: { id: string; size?: number; tile?: boolean } = $props();
  const mark = $derived(MARKS[id]);
</script>

{#if mark}
  {#if tile}
    <svg class="mark mark--tile" width={size} height={size} viewBox="0 0 64 64" aria-hidden="true">
      <rect width="64" height="64" rx="15" fill="var(--color-inverse)" />
      <path d={mark.d} fill="var(--color-on-inverse)" />
      {#if mark.t && size >= 32}<path d={mark.t} fill="var(--color-inverse)" />{/if}
    </svg>
  {:else}
    <svg class="icon mark" width={size} height={size} viewBox="10 10 44 44" aria-hidden="true"><path d={mark.d} fill="currentColor" /></svg>
  {/if}
{/if}
