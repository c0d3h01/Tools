<script lang="ts">
  import Dropzone from "./Dropzone.svelte";
  import Icon from "./Icon.svelte";
  import ToolMark from "./ToolMark.svelte";
  import { toolHref, toolsForExtension } from "~/catalog/tools";
  import type { Tool } from "~/catalog/types";
  import { handOff, readFile, type Picked } from "~/lib/files";
  import { extOf } from "~/engine/util/files";
  import { toast } from "~/lib/toast.svelte";

  // Home-page drop target: reads the file, suggests tools for its type and
  // carries it to the chosen tool so it does not have to be picked twice.
  let picked = $state<Picked[]>([]);
  let suggestions = $state<Tool[]>([]);
  let going = $state("");

  const FEATURED = ["compress", "merge", "split", "pdf-to-word", "watermark", "compress-image", "jpg-to-pdf", "resize-image", "ocr", "protect", "pdf-to-jpg"];

  async function onfiles(files: File[]) {
    try {
      picked = await Promise.all(files.map((f) => readFile(f)));
    } catch (e) {
      toast((e as Error).message, "danger");
      return;
    }
    const exts = new Set(picked.map((f) => extOf(f.name)));
    const sets = [...exts].map((e) => toolsForExtension(e));
    let tools = sets.reduce<Tool[]>((acc, s, i) => (i === 0 ? s : acc.filter((t) => s.includes(t))), sets[0] ?? []);
    if (picked.length > 1) tools = tools.filter((t) => t.multiple);
    tools.sort((a, b) => rank(a) - rank(b));
    suggestions = tools.slice(0, 9);
    if (!suggestions.length) toast("There is no tool for that kind of file yet.", "warning");
  }
  function rank(t: Tool) {
    const i = FEATURED.indexOf(t.id);
    return i < 0 ? 100 + (t.popular ? 0 : 50) : i;
  }
  async function go(t: Tool) {
    going = t.id;
    try {
      await handOff(picked.slice(0, t.maxFiles));
    } catch {
      // Private browsing can block IndexedDB; the person picks the file again.
    }
    location.href = toolHref(t.id);
  }
</script>

{#if !suggestions.length}
  <Dropzone multiple label="Choose a file" hint="PDFs, Office files, images, ZIP, JSON, CSV or anything else. Nothing is uploaded." {onfiles} />
{:else}
  <div class="quick">
    <p class="picked">
      <span class="picked__icon"><Icon name="file" size={22} /></span>
      <span class="picked__text">
        <strong>{picked.length === 1 ? picked[0]!.name : `${picked.length} files`}</strong>
        <span class="muted">What would you like to do with {picked.length === 1 ? "it" : "them"}?</span>
      </span>
    </p>
    <ul class="suggest list-plain">
      {#each suggestions as t, i (t.id)}
        <li style:--i={i}>
          <button class="suggest__item" type="button" data-group={t.group} onclick={() => go(t)} aria-busy={going === t.id} disabled={Boolean(going)}>
            <span class="suggest__icon"><ToolMark id={t.id} /></span>
            <span>{t.name}</span>
          </button>
        </li>
      {/each}
    </ul>
    <button class="btn btn--quiet btn--sm" type="button" onclick={() => ((picked = []), (suggestions = []))}><Icon name="refresh" size={16} /> Choose a different file</button>
  </div>
{/if}

<style>
  .quick {
    display: grid;
    gap: var(--space-4);
    justify-items: start;
  }
  .picked {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    margin: 0;
    overflow-wrap: anywhere;
  }
  .picked__icon {
    display: grid;
    place-items: center;
    flex: none;
    width: 2.75rem;
    height: 2.75rem;
    border-radius: var(--radius-sm);
    background: var(--color-sunken-strong);
    color: var(--color-text-soft);
  }
  .picked__text {
    display: grid;
  }
  .suggest {
    display: grid;
    width: 100%;
    grid-template-columns: repeat(auto-fill, minmax(min(100%, 11rem), 1fr));
    gap: var(--space-2);
  }
  /* A dropped file turns into suggestions: the panel fades in and the
     choices follow one another in, 35ms apart (at most six steps). */
  .quick {
    transition: opacity var(--duration-base) var(--ease-out);
    @starting-style {
      opacity: 0;
    }
  }
  .suggest li {
    transition:
      opacity var(--duration-base) var(--ease-out) calc(min(var(--i, 0), 6) * 35ms),
      transform var(--motion-move) calc(min(var(--i, 0), 6) * 35ms);
    @starting-style {
      opacity: 0;
      transform: translateY(4px);
    }
  }
  .suggest__item {
    display: flex;
    align-items: center;
    gap: var(--space-2-5);
    width: 100%;
    min-height: var(--size-hit);
    padding: var(--space-1-5) var(--space-3) var(--space-1-5) var(--space-1-5);
    border: var(--border-thin) solid var(--color-divider);
    border-radius: var(--radius-sm);
    background: var(--color-surface);
    color: var(--color-text);
    font: inherit;
    font-size: var(--text-sm);
    font-weight: var(--weight-semibold);
    text-align: left;
    cursor: pointer;
    transition:
      border-color var(--duration-fast) var(--ease-out),
      background var(--duration-fast) var(--ease-out),
      transform var(--motion-snappy);
  }
  .suggest__item:active:not(:disabled) {
    transform: scale(0.98);
    transition-duration: var(--duration-fast), var(--duration-fast), var(--duration-instant);
  }
  @media (hover: hover) and (pointer: fine) {
    .suggest__item:hover {
      border-color: var(--color-accent);
      background: var(--color-accent-tint);
    }
  }
  .suggest__icon {
    display: grid;
    place-items: center;
    flex: none;
    width: 2rem;
    height: 2rem;
    border-radius: var(--radius-sm);
    color: var(--color-text); /* tool marks are ink, like the logo */
  }
</style>
