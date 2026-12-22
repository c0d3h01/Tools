<script lang="ts">
  import Icon from "./Icon.svelte";
  import RichText from "./RichText.svelte";
  import { TOOL_MAP, toolHref } from "~/catalog/tools";
  import type { ToolResult } from "~/engine/types";
  import { formatBytes } from "~/engine/util/files";
  import { download, handOff } from "~/lib/files";
  import { toast } from "~/lib/toast.svelte";

  let { result, toolId, onreset }: { result: ToolResult; toolId: string; onreset: () => void } = $props();

  // A look at the first picture made, so a QR code or favicon can be checked before downloading.
  const previewFile = $derived(result.files.find((f) => /^image\/(png|jpeg|webp|svg\+xml)$/.test(f.type) && f.bytes.length < 8 * 1024 * 1024));
  let previewUrl = $state("");
  $effect(() => {
    if (!previewFile) return;
    const url = URL.createObjectURL(new Blob([previewFile.bytes as BlobPart], { type: previewFile.type }));
    previewUrl = url;
    return () => URL.revokeObjectURL(url);
  });

  let copied = $state(-1);
  async function copy(value: string, i: number) {
    try {
      await navigator.clipboard.writeText(value);
      copied = i;
      setTimeout(() => copied === i && (copied = -1), 1600);
    } catch {
      toast("Copying is blocked here. Select the text and copy it instead.", "warning");
    }
  }

  const NEXT = ["compress", "merge", "protect", "page-numbers", "watermark", "ocr", "pdf-to-word", "split", "rotate"];
  const pdfs = $derived(result.files.filter((f) => f.type === "application/pdf"));
  const next = $derived(NEXT.filter((id) => id !== toolId && TOOL_MAP[id]).map((id) => TOOL_MAP[id]!).slice(0, 6));

  async function continueWith(id: string) {
    const t = TOOL_MAP[id]!;
    try {
      await handOff(pdfs.slice(0, t.maxFiles));
    } catch {
      // Without IndexedDB the next tool simply starts empty.
    }
    location.href = toolHref(id);
  }
  function json() {
    const bytes = new TextEncoder().encode(JSON.stringify(result.data, null, 2));
    download({ name: `${toolId}-details.json`, type: "application/json", bytes });
  }
</script>

<section class="results" aria-labelledby="results-title">
  <div class="results__main">
    <h2 id="results-title" class="results__title" tabindex="-1">{result.files.length === 1 ? "Your file is ready" : result.files.length > 1 ? `${result.files.length} files are ready` : "Done"}</h2>

    {#if previewFile}
      <figure class="preview">
        {#if previewUrl}<img src={previewUrl} alt={`Preview of ${previewFile.name}`} />{/if}
      </figure>
    {/if}

    {#if result.files.length}
      <ul class="downloads list-plain">
        {#each result.files as f, i (f.name + i)}
          <li class="download">
            <span class="download__text">
              <span class="download__name" title={f.name}>{f.name}</span>
              <span class="download__size">{formatBytes(f.bytes.length)}</span>
            </span>
            <button class={["btn", i === 0 ? "btn--primary" : "btn--ghost"]} type="button" onclick={() => download(f)}>Download</button>
          </li>
        {/each}
      </ul>
    {/if}

    {#if result.text}
      <div class="results__text"><RichText text={result.text} /></div>
    {/if}
  </div>

  <div class="results__side">
    {#if result.report?.length}
      <dl class="report">
        {#each result.report as r, i}
          <div class="report__row" data-tone={r.tone ?? "neutral"} data-copy={r.copy ? "" : undefined}>
            <dt>{r.label}</dt>
            {#if r.copy}
              <dd class="report__copy">
                <code class="report__code">{r.value}</code>
                <button class="btn btn--ghost" type="button" onclick={() => copy(r.value, i)} aria-label={`Copy ${r.label}`}>
                  <Icon name={copied === i ? "check" : "copy"} size={16} />
                  <span class="swap"><span data-off={copied === i ? "" : undefined}>Copy</span><span data-off={copied === i ? undefined : ""}>Copied</span></span>
                </button>
              </dd>
            {:else}
              <dd>{r.value}</dd>
            {/if}
          </div>
        {/each}
      </dl>
    {/if}

    {#if result.data !== undefined}
      <button class="btn btn--ghost results__json" type="button" onclick={json}>Download details (JSON)</button>
    {/if}

    {#if pdfs.length && next.length}
      <div class="continue">
        <h3>Do more with this file</h3>
        <div class="continue__list">
          {#each next as t (t.id)}
            <button class="link-button" type="button" onclick={() => continueWith(t.id)}>{t.name}</button>
          {/each}
        </div>
      </div>
    {/if}

    <button class="btn btn--ghost results__reset" type="button" onclick={onreset}>Start over</button>
  </div>
</section>

<style>
  .results {
    display: grid;
    gap: var(--space-8);
  }
  .results__main,
  .results__side {
    display: grid;
    align-content: start;
    gap: var(--space-5);
    min-width: 0;
  }
  /* From 64rem the results keep the workbench's shape: what was made on
     the left, the report and the next steps on the right. */
  @media (min-width: 64rem) {
    .results {
      grid-template-columns: minmax(0, 1fr) var(--rail-width);
      gap: var(--space-10);
      min-height: var(--workbench-height);
    }
  }
  .results__title {
    font-size: var(--text-lg);
    font-weight: var(--weight-semibold);
  }
  .results__title:focus {
    outline: none;
  }
  .downloads {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
  }
  .download {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    padding-block: var(--space-3);
    border-bottom: var(--border-thin) solid var(--color-divider);
  }
  .download__text {
    display: grid;
    flex: 1;
    min-width: 0;
  }
  .download__name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-weight: var(--weight-medium);
  }
  .download__size {
    color: var(--color-text-muted);
    font-size: var(--text-sm);
    font-variant-numeric: tabular-nums;
  }
  /* A fixed box from the first frame: the picture's size is only known once
     it decodes, and a box that grew to fit it pushed the downloads down. */
  .preview {
    display: grid;
    place-items: center;
    height: 18rem;
    padding: var(--space-4);
    border-radius: var(--radius-lg);
    background: var(--color-sunken-strong);
  }
  .preview img {
    max-height: 16rem;
    object-fit: contain;
  }
  .report {
    display: grid;
  }
  .report__row {
    display: grid;
    grid-template-columns: minmax(7rem, 1fr) 2fr;
    gap: var(--space-4);
    padding-block: var(--space-2);
    font-size: var(--text-sm);
  }
  .report dt {
    color: var(--color-text-muted);
  }
  .report dd {
    overflow-wrap: anywhere;
    font-variant-numeric: tabular-nums;
  }
  /* A checksum or code reads on its own line, under its label. */
  .report__row[data-copy] {
    grid-template-columns: 1fr;
    gap: var(--space-1);
  }
  .report__copy {
    display: flex;
    align-items: flex-start;
    gap: var(--space-3);
  }
  .report__copy .btn {
    flex: none;
  }
  .report__code {
    flex: 1;
    min-width: 0;
    max-height: 10rem;
    overflow: auto;
    white-space: pre-wrap;
    user-select: all;
  }
  /* Both labels share one cell, so the button is always as wide as
     "Copied" and the code beside it never re-wraps on a click. */
  .swap {
    display: inline-grid;
  }
  .swap > * {
    grid-area: 1 / 1;
  }
  .swap > [data-off] {
    visibility: hidden;
  }
  .report__row[data-tone="good"] dd {
    color: var(--color-success);
  }
  .report__row[data-tone="warn"] dd {
    color: var(--color-warning);
  }
  .report__row[data-tone="bad"] dd {
    color: var(--color-danger);
  }
  .results__text {
    max-height: 28rem;
    overflow: auto;
  }
  .results__json,
  .results__reset {
    justify-self: start;
  }
  .continue h3 {
    font-size: var(--text-sm);
  }
  .continue__list {
    display: flex;
    flex-wrap: wrap;
    column-gap: var(--space-4);
  }
  .link-button {
    min-height: var(--size-hit);
    padding: 0;
    border: 0;
    background: none;
    text-decoration: underline;
    text-underline-offset: 0.2em;
  }
</style>
