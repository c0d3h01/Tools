<script lang="ts" module>
  // Inputs for every AcroForm field in the chosen PDF (Fill PDF form).
  export interface FormField {
    name: string;
    type: string;
    value: unknown;
    readOnly: boolean;
    required: boolean;
    pages: number[];
    options?: string[];
    multiline?: boolean;
    maxLength?: number;
  }
</script>

<script lang="ts">
  let { fields, values = $bindable() }: { fields: FormField[]; values: Record<string, unknown> } = $props();
  const editable = $derived(fields.filter((f) => !["signature", "button"].includes(f.type)));
  const id = (i: number) => `form-field-${i}`;
  function label(name: string) {
    // Field names are often dotted paths ("form1.page1.name"); show the last part.
    return name.split(".").pop()!.replace(/[_-]+/g, " ").replace(/\[\d+\]$/, "").trim() || name;
  }
</script>

{#if !editable.length}
  <p class="notice notice--warning">This PDF has no fillable fields, so there is nothing to fill in.</p>
{:else}
  <fieldset class="form-filler">
    <legend class="muted">{editable.length} field{editable.length === 1 ? "" : "s"}</legend>
    {#each editable as f, i (f.name)}
      <div class="field">
        {#if f.type === "checkbox"}
          <label class="switch">
            <input class="switch__input" type="checkbox" role="switch" checked={Boolean(values[f.name])} disabled={f.readOnly} onchange={(e) => (values[f.name] = e.currentTarget.checked)} />
            <span class="switch__text"><span>{label(f.name)}</span><span class="field__help">Page {f.pages.join(", ")}</span></span>
          </label>
        {:else}
          <label class="field__label" for={id(i)}>{label(f.name)}{#if f.required}<span class="field__required" aria-hidden="true">*</span>{/if} <span class="muted">· p. {f.pages.join(", ")}</span></label>
          {#if f.type === "text" && f.multiline}
            <textarea class="textarea" id={id(i)} rows="3" maxlength={f.maxLength} disabled={f.readOnly} required={f.required} bind:value={values[f.name] as string}></textarea>
          {:else if f.type === "text"}
            <input class="input" id={id(i)} maxlength={f.maxLength} disabled={f.readOnly} required={f.required} bind:value={values[f.name] as string} />
          {:else if f.type === "list"}
            <select class="select" id={id(i)} multiple disabled={f.readOnly} onchange={(e) => (values[f.name] = [...e.currentTarget.selectedOptions].map((o) => o.value))}>
              {#each f.options ?? [] as o}<option value={o} selected={Array.isArray(values[f.name]) && (values[f.name] as string[]).includes(o)}>{o}</option>{/each}
            </select>
          {:else}
            <select class="select" id={id(i)} disabled={f.readOnly} onchange={(e) => (values[f.name] = e.currentTarget.value || null)}>
              <option value="">—</option>
              {#each f.options ?? [] as o}<option value={o} selected={values[f.name] === o}>{o}</option>{/each}
            </select>
          {/if}
        {/if}
      </div>
    {/each}
  </fieldset>
{/if}

<style>
  /* The fields flow into as many columns as the pane has room for. */
  .form-filler {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(min(100%, 16rem), 1fr));
    align-items: start;
    gap: var(--space-4) var(--space-6);
    margin: 0;
    padding: 0;
    border: 0;
    max-height: 32rem;
    overflow: auto;
  }
  .form-filler legend {
    margin-bottom: var(--space-3);
  }
</style>
