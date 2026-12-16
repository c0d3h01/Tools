<script lang="ts">
  import type { Field } from "~/catalog/types";
  import { readFile } from "~/lib/files";
  import type { InputFile } from "~/engine/types";

  let {
    field,
    value = $bindable(),
    asset = $bindable(),
    idPrefix = "f",
  }: { field: Field; value: unknown; asset?: InputFile | undefined; idPrefix?: string } = $props();

  const id = $derived(`${idPrefix}-${field.key}`);
  const helpId = $derived(field.help ? `${id}-help` : undefined);

  function fmt(v: number) {
    if (field.type !== "range") return String(v);
    if (field.format === "percent") return `${Math.round(v * 100)}%`;
    if (field.format === "degrees") return `${v}°`;
    return String(Math.round(v * 100) / 100);
  }
  function toggleCheck(v: string, on: boolean) {
    const list = Array.isArray(value) ? [...(value as string[])] : [];
    value = on ? [...new Set([...list, v])] : list.filter((x) => x !== v);
  }
</script>

<div class="field" data-width={field.width ?? "full"}>
  {#if field.type === "toggle"}
    <label class="switch">
      <input class="switch__input" type="checkbox" role="switch" {id} checked={Boolean(value)} onchange={(e) => (value = e.currentTarget.checked)} aria-describedby={helpId} />
      <span class="switch__text"><span>{field.label}</span>{#if field.help}<span class="field__help" id={helpId}>{field.help}</span>{/if}</span>
    </label>
  {:else if field.type === "segment" || field.type === "cards" || field.type === "checks"}
    <fieldset class="field__set">
      <legend class="field__label">{field.label}</legend>
      {#if field.type === "segment"}
        <div class="segmented">
          {#each field.options as o}
            <label class="segmented__option"><input type="radio" name={id} value={o.value} checked={value === o.value} onchange={() => (value = o.value)} /><span>{o.label}</span></label>
          {/each}
        </div>
      {:else if field.type === "cards"}
        <div class="choice-cards">
          {#each field.options as o}
            <label class="choice-card"><input type="radio" name={id} value={o.value} checked={value === o.value} onchange={() => (value = o.value)} /><span class="choice-card__label">{o.label}</span>{#if o.hint}<span class="choice-card__hint">{o.hint}</span>{/if}</label>
          {/each}
        </div>
      {:else}
        <div class="checks">
          {#each field.options as o}
            <label class="check"><input type="checkbox" checked={Array.isArray(value) && (value as string[]).includes(String(o.value))} onchange={(e) => toggleCheck(String(o.value), e.currentTarget.checked)} /> {o.label}</label>
          {/each}
        </div>
      {/if}
      {#if field.help}<p class="field__help">{field.help}</p>{/if}
    </fieldset>
  {:else}
    <label class="field__label" for={id}>{field.label}{#if field.required}<span class="field__required" aria-hidden="true">*</span>{/if}</label>
    {#if field.type === "textarea"}
      <textarea class="textarea" {id} rows="4" placeholder={field.placeholder} aria-describedby={helpId} bind:value={value as string}></textarea>
    {:else if field.type === "number"}
      <div class="input-group">
        <input class="input" {id} type="number" min={field.min} max={field.max} step={field.step ?? 1} aria-describedby={helpId} value={value as number} oninput={(e) => (value = e.currentTarget.valueAsNumber)} />
        {#if field.suffix}<span class="input-group__suffix">{field.suffix}</span>{/if}
      </div>
    {:else if field.type === "range"}
      <div class="range">
        <input {id} type="range" min={field.min} max={field.max} step={field.step} value={value as number} aria-describedby={helpId} oninput={(e) => (value = e.currentTarget.valueAsNumber)} />
        <output for={id} class="tabular">{fmt(Number(value))}</output>
      </div>
    {:else if field.type === "select"}
      <select class="select" {id} aria-describedby={helpId} onchange={(e) => (value = field.options.find((o) => String(o.value) === e.currentTarget.value)?.value)}>
        {#each field.options as o}<option value={o.value} selected={o.value === value}>{o.label}</option>{/each}
      </select>
    {:else if field.type === "color"}
      <input class="input color" {id} type="color" aria-describedby={helpId} bind:value={value as string} />
    {:else if field.type === "asset"}
      <input
        class="input"
        {id}
        type="file"
        accept={field.accept}
        aria-describedby={helpId}
        onchange={async (e) => {
          const f = e.currentTarget.files?.[0];
          asset = f ? await readFile(f) : undefined;
        }}
      />
    {:else}
      <input
        class="input"
        {id}
        type={field.type === "password" ? "password" : field.type === "url" ? "url" : "text"}
        placeholder={"placeholder" in field ? field.placeholder : undefined}
        autocomplete={field.type === "password" ? "off" : undefined}
        spellcheck={field.type === "pages" ? false : undefined}
        inputmode={field.type === "pages" ? "numeric" : undefined}
        aria-describedby={helpId}
        bind:value={value as string}
      />
    {/if}
    {#if field.help}<p class="field__help" id={helpId}>{field.help}</p>{/if}
  {/if}
</div>

<style>
  .field__set {
    border: 0;
    padding: 0;
    margin: 0;
    display: grid;
    gap: var(--space-2);
  }
  .range {
    display: flex;
    align-items: center;
    gap: var(--space-3);
  }
  .range input {
    flex: 1;
  }
  .range output {
    min-width: 3.5rem;
    padding: var(--space-1) var(--space-2);
    border-radius: var(--radius-sm);
    background: var(--color-sunken);
    text-align: center;
    font-size: var(--text-sm);
    font-weight: var(--weight-semibold);
  }
  .color {
    padding: var(--space-1);
    width: 5rem;
    cursor: pointer;
  }
  .checks {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2) var(--space-5);
  }
  .check {
    display: inline-flex;
    align-items: center;
    gap: var(--space-2);
    min-height: var(--size-hit);
  }
  .choice-cards {
    display: grid;
    gap: var(--space-2);
    grid-template-columns: repeat(auto-fit, minmax(8.5rem, 1fr));
  }
  .choice-card {
    position: relative;
    display: grid;
    gap: var(--space-1);
    padding: var(--space-3) var(--space-4);
    border: var(--border-thin) solid var(--color-divider);
    border-radius: var(--radius-md);
    background: var(--color-surface);
    cursor: pointer;
    transition:
      border-color var(--duration-fast) ease,
      background var(--duration-fast) ease,
      transform var(--motion-snappy);
  }
  /* Pressing in is immediate; letting go springs back. */
  .choice-card:active {
    transform: scale(0.98);
    transition-duration: var(--duration-fast), var(--duration-fast), var(--duration-instant);
  }
  @media (hover: hover) and (pointer: fine) {
    .choice-card:hover {
      border-color: var(--color-border);
    }
  }
  .choice-card input {
    position: absolute;
    opacity: 0;
  }
  .choice-card:has(input:checked) {
    border-color: var(--color-accent);
    box-shadow: inset 0 0 0 1px var(--color-accent);
    background: var(--color-accent-tint);
  }
  .choice-card:has(input:focus-visible) {
    outline: var(--border-thick) solid var(--color-focus);
    outline-offset: 2px;
  }
  .choice-card__label {
    font-weight: var(--weight-semibold);
  }
  .choice-card__hint {
    font-size: var(--text-xs);
    color: var(--color-text-muted);
  }
</style>
