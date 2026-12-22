<script lang="ts">
  /*
   * Remove, Extract and Rotate: click pages instead of typing their numbers.
   * The Pages field stays the one source of truth, so both can be used.
   */
  import { onMount } from "svelte";
  import { parsePageList, range, writePageList } from "~/engine/util/pages";
  import type { PdfPreview } from "~/engine/preview";

  let { toolId, preview, values = $bindable() }: { toolId: string; preview: PdfPreview; values: Record<string, unknown> } = $props();

  const ordered = $derived(toolId === "extract-pages");
  const typed = $derived(String(values.pages ?? "").trim());
  // Half-typed lists don't parse; the thumbnails wait for the next keystroke.
  const chosen = $derived.by(() => {
    if (!typed) return [];
    try {
      return parsePageList(typed, preview.pages);
    } catch {
      return [];
    }
  });
  const picked = $derived(new Set(chosen));
  const turned = (i: number) => toolId === "rotate" && (typed ? picked.has(i) : true);

  let last = 0;
  function toggle(i: number, extend: boolean) {
    const block = extend ? range(last, i) : [i];
    const on = !picked.has(i);
    const rest = chosen.filter((p) => !block.includes(p));
    const next = on ? [...rest, ...block] : rest;
    if (!ordered) next.sort((a, b) => a - b);
    values.pages = writePageList(next);
    last = i;
  }

  function note(i: number): string {
    if (toolId === "remove-pages") return picked.has(i) ? "Remove" : "";
    if (toolId === "rotate") return turned(i) ? "Turn" : "";
    return picked.has(i) ? `Position ${chosen.indexOf(i) + 1}` : "";
  }

  /* Pages are drawn as they come into view, one at a time, and let go when
     they are far away, so a long document stays light. */
  let grid: HTMLUListElement;
  onMount(() => {
    const wanted = new Set<HTMLCanvasElement>();
    let busy = false;
    let alive = true;
    async function pump() {
      if (busy) return;
      busy = true;
      while (alive && wanted.size) {
        const canvas = wanted.values().next().value!;
        wanted.delete(canvas);
        const pixels = Math.round(Math.max(120, canvas.parentElement!.clientWidth) * Math.min(2, devicePixelRatio));
        try {
          const { bitmap } = await preview.page(Number(canvas.dataset.page), pixels);
          canvas.width = bitmap.width;
          canvas.height = bitmap.height;
          canvas.getContext("2d")!.drawImage(bitmap, 0, 0);
          bitmap.close();
        } catch {
          // A page that can't be drawn keeps its number and can still be picked.
        }
      }
      busy = false;
    }
    const observer = new IntersectionObserver(
      (entries) => {
        for (const { target, isIntersecting } of entries) {
          const canvas = target.querySelector("canvas")!;
          if (isIntersecting) wanted.add(canvas);
          else {
            wanted.delete(canvas);
            canvas.width = canvas.height = 0;
          }
        }
        pump();
      },
      { root: grid, rootMargin: "400px" },
    );
    for (const item of grid.children) observer.observe(item);
    return () => {
      alive = false;
      observer.disconnect();
    };
  });
</script>

<ul class="pages list-plain" bind:this={grid} aria-label="Pages">
  {#each { length: preview.pages } as _, i}
    <li>
      <button class="thumb" type="button" aria-pressed={picked.has(i)} aria-label={`Page ${i + 1}${note(i) ? `, ${note(i).toLowerCase()}` : ""}`} onclick={(e) => toggle(i, e.shiftKey)}>
        <span class="thumb__sheet"><canvas data-page={i} width="0" height="0" style:transform={turned(i) ? `rotate(${Number(values.angle ?? 0)}deg)` : undefined}></canvas></span>
        <span class="thumb__label tabular"><span>{i + 1}</span><span class="thumb__note">{note(i)}</span></span>
      </button>
    </li>
  {/each}
</ul>
<p class="field__help">Click pages to choose them. Shift-click chooses a run of pages.</p>

<style>
  .pages {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(8.5rem, 1fr));
    gap: var(--space-3);
    max-height: 65dvh;
    overflow-y: auto;
    padding: var(--space-1);
  }
  .thumb {
    display: block;
    width: 100%;
    padding: var(--space-2);
    border: var(--border-thin) solid transparent;
    border-radius: var(--radius-md);
    background: none;
    color: inherit;
    font: inherit;
    cursor: pointer;
  }
  .thumb[aria-pressed="true"] {
    border-color: var(--color-accent);
    background: var(--color-accent-tint);
  }
  @media (hover: hover) {
    .thumb:hover {
      background: var(--color-accent-tint);
    }
  }
  /* Square, so a page fits whichever way it lies or is turned. */
  .thumb__sheet {
    display: grid;
    place-items: center;
    aspect-ratio: 1;
  }
  .thumb__sheet canvas {
    max-width: 100%;
    max-height: 100%;
    min-width: 0;
    min-height: 0;
    outline: var(--border-thin) solid var(--color-border-subtle);
  }
  .thumb__label {
    display: flex;
    justify-content: space-between;
    gap: var(--space-2);
    margin-top: var(--space-2);
    font-size: var(--text-sm);
  }
  .thumb__note {
    font-weight: var(--weight-medium);
  }
</style>
