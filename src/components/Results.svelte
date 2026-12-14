<script lang="ts">
  import Icon from "./Icon.svelte";
  import RichText from "./RichText.svelte";
  import { TOOL_MAP, toolHref } from "~/catalog/tools";
  import type { ToolResult } from "~/engine/types";
  import { formatBytes } from "~/engine/util/files";
  import { download, handOff } from "~/lib/files";
  import { toast } from "~/lib/toast.svelte";

  import {locale} from "~/catalog/locale";
  let { es=false,prefix="",result, toolId, onreset, resetLabel = "Start over" }: { es?:boolean;prefix?:string;result: ToolResult; toolId: string; onreset: () => void; resetLabel?: string } = $props();

  // A look at the first picture made, so a QR code or favicon can be checked before downloading.
  const previewFile = $derived(result.files.find((f) => /^image\/(png|jpeg|webp|svg\+xml)$/.test(f.type) && f.bytes.length < 8 * 1024 * 1024));
  let previewUrl = $state("");
  $effect(() => {
    if (!previewFile) return;
    const url = URL.createObjectURL(new Blob([previewFile.bytes as BlobPart], { type: previewFile.type }));
    previewUrl = url;
    return () => URL.revokeObjectURL(url);
  });

  function shareFile(f: ToolResult["files"][number]) {
    return new File([f.bytes as BlobPart], f.name, {type:f.type.split(";")[0]});
  }
  async function share(f: ToolResult["files"][number]) {
    try {
      await navigator.share({files:[shareFile(f)]});
    } catch (error) {
      if ((error as Error).name !== "AbortError") toast(es ? "Descarga el archivo para compartirlo." : "Download the file to share it.", "warning");
    }
  }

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


  const NEXT = ["compress", "merge", "protect", "page-numbers", "watermark", "ocr", "summarize", "pdf-to-word", "split", "rotate"];
  const pdfs = $derived(result.files.filter((f) => f.type === "application/pdf"));
  const next = $derived(NEXT.filter((id) => id !== toolId && TOOL_MAP[id]).map((id) => TOOL_MAP[id]!).slice(0, 6));

  async function continueWith(id: string) {
    const t = TOOL_MAP[id]!;
    try {
      await handOff(pdfs.slice(0, t.maxFiles));
    } catch {
      // Without IndexedDB the next tool simply starts empty.
    }
    location.href = prefix+toolHref(id);
  }
  function json() {
    const bytes = new TextEncoder().encode(JSON.stringify(result.data, null, 2));
    download({ name: `${toolId}-details.json`, type: "application/json", bytes });
  }
</script>

<section class="results" aria-labelledby="results-title">
  <div class="results__head">
    <span class="results__seal" aria-hidden="true"><Icon name="check" size={26} /></span>
    <div>
      <h2 id="results-title" class="results__title" tabindex="-1">{es ? "Proceso completado" : result.files.length === 1 ? "Your file is ready" : result.files.length > 1 ? `${result.files.length} files are ready` : "Done"}</h2>
      <p class="muted">{es?"Procesado en tu dispositivo.":"Made on this device. Nothing was uploaded."}</p>
    </div>
  </div>

  {#if previewFile}
    <figure class="preview">
      {#if previewUrl}<img src={previewUrl} alt={`Preview of ${previewFile.name}`} />{/if}
    </figure>
  {/if}

  {#if result.files.length}
    <ul class="downloads list-plain">
      {#each result.files as f, i (f.name + i)}
        <li class="download" style:--i={i}>
          <span class="download__icon"><Icon name="file" size={20} /></span>
          <span class="download__text">
            <span class="download__name" title={f.name}>{f.name}</span>
            <span class="download__size">{formatBytes(f.bytes.length)}</span>
          </span>
          <span class="download__actions">
            {#if typeof navigator !== "undefined" && navigator.canShare?.({files:[shareFile(f)]})}
              <button class="btn btn--ghost btn--sm" type="button" onclick={()=>share(f)}>{es?"Compartir":"Share"}</button>
            {/if}
            <button class={["btn", i === 0 ? "btn--primary" : "btn--ghost", "btn--sm"]} type="button" onclick={() => download(f)}><Icon name="download" size={16} /> {es?"Descargar":"Download"}</button>
          </span>
        </li>
      {/each}
    </ul>
  {/if}

  {#if result.report?.length}
    <dl class="report">
      {#each result.report as r, i}
        <div class="report__row" data-tone={r.tone ?? "neutral"} data-copy={r.copy ? "" : undefined}>
          <dt>{r.label}</dt>
          {#if r.copy}
            <dd class="report__copy">
              <code class="report__code">{r.value}</code>
              <button class="btn btn--ghost btn--sm" type="button" onclick={() => copy(r.value, i)} aria-label={`Copy ${r.label}`}>
                <Icon name={copied === i ? "check" : "copy"} size={16} />
                <span class="swap"><span data-off={copied === i ? "" : undefined}>{es?"Copiar":"Copy"}</span><span data-off={copied === i ? undefined : ""}>{es?"Copiado":"Copied"}</span></span>
              </button>
            </dd>
          {:else}
            <dd>{r.value}</dd>
          {/if}
        </div>
      {/each}
    </dl>
  {/if}

  {#if result.text}
    <div class="results__text"><RichText text={result.text} /></div>
  {/if}

  {#if result.data !== undefined}
    <button class="btn btn--sm btn--ghost results__json" type="button" onclick={json}><Icon name="export" size={16} /> Download details (JSON)</button>
  {/if}

  {#if pdfs.length && next.length}
    <div class="continue">
      <p class="label">{es?"Seguir con este archivo":"Keep going with this file"}</p>
      <div class="continue__list">
        {#each next as t (t.id)}
          <button class="btn btn--ghost btn--sm" type="button" data-group={t.group} onclick={() => continueWith(t.id)}><Icon name={t.icon} size={16} /> {locale(prefix).t(t.short)}</button>
        {/each}
      </div>
    </div>
  {/if}

  <button class="btn btn--ghost results__reset" type="button" onclick={onreset}><Icon name="refresh" size={16} /> {es?"Empezar de nuevo":resetLabel}</button>
</section>

<style>
  /* The payoff of every run: the results rise into place instead of
     replacing the form in one frame. Reduced motion keeps the fade only
     (the spring durations drop to 0). */
  .results {
    display: grid;
    gap: var(--space-6);
    transition:
      opacity var(--duration-base) var(--ease-out),
      transform var(--motion-move);
    @starting-style {
      opacity: 0;
      transform: translateY(8px);
    }
  }
  .results__head {
    display: flex;
    align-items: center;
    gap: var(--space-4);
  }
  .results__seal {
    display: grid;
    place-items: center;
    flex: none;
    width: 3.25rem;
    height: 3.25rem;
    border-radius: var(--radius-round);
    background: var(--color-success-tint);
    color: var(--color-success);
    animation: seal-in var(--duration-slow) var(--ease-out);
  }
  .results__title {
    font-size: var(--text-2xl);
  }
  .results__title:focus {
    outline: none;
  }
  .downloads {
    display: grid;
    gap: var(--space-2);
  }
  .download {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-3);
    padding: var(--space-2) var(--space-2) var(--space-2) var(--space-3);
    border: var(--border-thin) solid var(--color-divider);
    border-radius: var(--radius-md);
    background: var(--color-surface);
    /* Several files follow one another in, 40ms apart (at most six steps). */
    transition:
      opacity var(--duration-base) var(--ease-out) calc(min(var(--i, 0), 6) * 40ms),
      transform var(--motion-move) calc(min(var(--i, 0), 6) * 40ms);
    @starting-style {
      opacity: 0;
      transform: translateY(6px);
    }
  }
  .download__icon {
    display: grid;
    place-items: center;
    flex: none;
    width: 2.5rem;
    height: 2.5rem;
    border-radius: var(--radius-sm);
    background: var(--color-accent-tint);
    color: var(--color-accent-text);
  }
  .download__text {
    display: grid;
    flex: 1 1 10rem;
    min-width: 0;
  }
  .download__name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-weight: var(--weight-semibold);
  }
  .download__size {
    font-size: var(--text-xs);
    color: var(--color-text-muted);
    font-variant-numeric: tabular-nums;
  }
  .download__actions {
    display: flex;
    gap: var(--space-2);
    flex-wrap:wrap;
  }
  @media (max-width: 30rem) {
    .download__actions {
      width: 100%;
    }
    .download__actions :global(.btn) {
      flex: 1;
    }
  }
  .report {
    display: grid;
    margin: 0;
    padding: var(--space-1) var(--space-4);
    border-radius: var(--radius-md);
    background: var(--color-sunken);
  }
  .report__row {
    display: grid;
    grid-template-columns: minmax(7rem, 1fr) 2fr;
    gap: var(--space-4);
    padding: var(--space-2-5) 0;
    font-size: var(--text-sm);
  }
  .report__row + .report__row {
    border-top: var(--border-thin) solid var(--color-divider);
  }
  .report dt {
    color: var(--color-text-muted);
  }
  .report dd {
    margin: 0;
    font-weight: var(--weight-semibold);
    overflow-wrap: anywhere;
    font-variant-numeric: tabular-nums;
  }
  /* A fixed box from the first frame: the picture's size is only known once
     it decodes, and a box that grew to fit it pushed the downloads down. */
  .preview {
    display: grid;
    place-items: center;
    height: calc(16rem + 2 * var(--space-4));
    margin: 0;
    padding: var(--space-4);
    border-radius: var(--radius-lg);
    background: var(--color-sunken);
  }
  .preview img {
    max-width: 100%;
    max-height: 16rem;
    object-fit: contain;
  }
  .report__copy {
    display: flex;
    align-items: flex-start;
    gap: var(--space-3);
  }
  .report__code {
    flex: 1;
    min-width: 0;
    max-height: 10rem;
    overflow: auto;
    font-family: var(--font-mono);
    font-size: var(--text-xs);
    font-weight: var(--weight-regular);
    line-height: 1.6;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    user-select: all;
  }
  .report__copy .btn {
    flex: none;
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
  @media (max-width: 40rem) {
    .report__row[data-copy] {
      grid-template-columns: 1fr;
      gap: var(--space-1);
    }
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
    padding: var(--space-4) var(--space-5);
    border: var(--border-thin) solid var(--color-divider);
    border-radius: var(--radius-md);
  }
  .results__json,
  .results__reset {
    justify-self: start;
  }
  .continue {
    display: grid;
    gap: var(--space-2);
    padding-top: var(--space-5);
    border-top: var(--border-thin) solid var(--color-divider);
  }
  .continue__list {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
  }
  @keyframes seal-in {
    from {
      transform: scale(0.8) rotate(-20deg);
      opacity: 0;
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .results__seal {
      animation-name: seal-fade;
    }
  }
  @keyframes seal-fade {
    from {
      opacity: 0;
    }
  }
</style>
