<script lang="ts">
  import { onMount, untrack } from "svelte";
  import Dropzone from "./Dropzone.svelte";
  import FileList from "./FileList.svelte";
  import Field from "./Field.svelte";
  import FormFiller, { type FormField } from "./FormFiller.svelte";
  import Icon from "./Icon.svelte";
  import Modal from "./Modal.svelte";
  import Results from "./Results.svelte";
  import { defaultOptions, fieldVisible } from "~/catalog/tools";
  import type { Tool } from "~/catalog/types";
  import { haptic } from "~/lib/haptics";
  import { runTool } from "~/engine/client";
  import { ToolError } from "~/engine/errors";
  import type { InputFile, Progress, ToolResult } from "~/engine/types";
  import { accepts, readFile, takeHandOff, type Picked } from "~/lib/files";
  import { toast } from "~/lib/toast.svelte";

  let { tool, es=false, prefix="" }: { tool: Tool; es?:boolean; prefix?:string } = $props();

  let files = $state<Picked[]>([]);
  let values = $state<Record<string, unknown>>(untrack(() => defaultOptions(tool)));
  let assets = $state<Record<string, InputFile | undefined>>({});
  let showAdvanced = $state(false);
  let running = $state(false);
  let progress = $state<Progress | null>(null);
  let result = $state<ToolResult | null>(null);
  let error = $state<string | null>(null);
  let controller: AbortController | null = null;

  // Password prompt
  let askPassword = $state(false);
  let passwordWrong = $state(false);
  let passwordDraft = $state("");

  // Special panels
  let formFields = $state<FormField[] | null>(null);
  let formValues = $state<Record<string, unknown>>({});

  const hasPasswordField = $derived(tool.fields.some((f) => f.key === "password"));
  const visible = $derived(tool.fields.filter((f) => f.key !== "password" && fieldVisible(f, values)));
  const basic = $derived(visible.filter((f) => !f.advanced));
  const advanced = $derived(visible.filter((f) => f.advanced));
  const needsFiles = $derived(!tool.allowNoInput);
  const ready = $derived(
    (!needsFiles || files.length >= tool.minFiles) &&
      (tool.allowNoInput ? files.length > 0 || Boolean(String(values.text ?? "").trim()) : true) &&
      tool.fields.every((f) => !f.required || !fieldVisible(f, values) || (f.type === "asset" ? assets[f.key] : String(values[f.key] ?? "").trim())),
  );

  onMount(async () => {
    const carried = await takeHandOff().catch(() => [] as Picked[]);
    if (carried.length) await add(carried, "handoff");
  });

  async function onfiles(list: File[]) {
    const read: Picked[] = [];
    for (const f of list) {
      try {
        read.push(await readFile(f, "device"));
      } catch (e) {
        toast((e as Error).message, "danger");
      }
    }
    await add(read, "device");
  }

  async function add(list: Picked[], source: Picked["source"]) {
    const ok = list.filter((f) => accepts(tool.accept, f.name, f.type));
    if (ok.length < list.length) toast(es?`Formato no compatible. Elige archivos de tipo ${tool.accept}.`:`${list.length - ok.length} file(s) skipped: ${tool.name} accepts ${tool.accept.replaceAll(",", ", ")}.`, "warning");
    if (!ok.length) return;
    files = tool.multiple ? [...files, ...ok].slice(0, tool.maxFiles) : ok.slice(0, 1);
    result = null;
    error = null;
    if (source === "handoff") toast(es?"Archivos del paso anterior añadidos.":`Brought ${ok.length === 1 ? `“${ok[0]!.name}”` : `${ok.length} files`} from your last step.`, "neutral");
    await inspect();
  }

  /** Reads the file for tools whose form depends on it. */
  async function inspect() {
    const f = files[0];
    if (!f || !tool.special) return;
    try {
      if (tool.special === "metadata") {
        const { inspectMetadata } = await import("~/engine/tools/document");
        const m = await inspectMetadata(f, String(values.password ?? "") || undefined);
        values = { ...values, title: m.title, author: m.author, subject: m.subject, creator: m.creator, keywords: m.keywords };
      } else if (tool.special === "fill-form") {
        const { inspectForm } = await import("~/engine/tools/document");
        formFields = (await inspectForm(f, String(values.password ?? "") || undefined)) as FormField[];
        formValues = Object.fromEntries(formFields.map((x) => [x.name, x.value]));
      }
    } catch (e) {
      if (e instanceof ToolError && (e.code === "password_required" || e.code === "password_wrong")) promptPassword(e.code === "password_wrong", "inspect");
      else error = (e as Error).message;
    }
  }

  let afterPassword: "run" | "inspect" = "run";
  function promptPassword(wrong: boolean, then: "run" | "inspect") {
    passwordWrong = wrong;
    passwordDraft = "";
    afterPassword = then;
    askPassword = true;
  }
  async function submitPassword(e: SubmitEvent) {
    e.preventDefault();
    values.password = passwordDraft;
    askPassword = false;
    if (afterPassword === "inspect") await inspect();
    else await run();
  }

  async function run() {
    if (running) return;
    running = true;
    error = null;
    result = null;
    progress = { label: "Starting" };
    controller = new AbortController();
    const started = performance.now();
    try {
      const options = { ...$state.snapshot(values) } as Record<string, unknown>;
      if (tool.special === "fill-form") options.values = $state.snapshot(formValues);
      const attached = Object.fromEntries(Object.entries($state.snapshot(assets)).filter(([, v]) => v)) as Record<string, InputFile>;
      result = await runTool(tool.id, $state.snapshot(files) as Picked[], options, {
        signal: controller.signal,
        assets: attached,
        onProgress: (p) => (progress = p),
      });
      const seconds = (performance.now() - started) / 1000;
      result.report = [...(result.report ?? []), { label: es?"Tiempo":"Time", value: `${seconds < 10 ? seconds.toFixed(1) : Math.round(seconds)} s ${es?"en este dispositivo":"on this device"}` }];
      haptic("success");
      requestAnimationFrame(() => document.getElementById("results-title")?.focus());
    } catch (e) {
      if (e instanceof ToolError && (e.code === "password_required" || e.code === "password_wrong") && hasPasswordField) promptPassword(e.code === "password_wrong", "run");
      else if (!(e instanceof ToolError && e.code === "cancelled")) {
        error = (e as Error).message || "Something went wrong.";
        haptic("error");
      }
    } finally {
      running = false;
      progress = null;
      controller = null;
    }
  }

  function reset() {
    files = [];
    values = defaultOptions(tool);
    assets = {};
    result = null;
    error = null;
    formFields = null;
  }
</script>

<div class="runner">
  {#if result}
    <Results {es} {prefix} {result} toolId={tool.id} onreset={reset} />
  {:else}
    <form
      class="stack"
      style="--stack-gap: var(--space-6)"
      onsubmit={(e) => {
        e.preventDefault();
        run();
      }}
    >
      {#if (needsFiles || tool.allowNoInput) && tool.maxFiles > 0}
        <section class="stack" style="--stack-gap: var(--space-3)" aria-label="Files">
          {#if files.length}
            <FileList {es} bind:files ordered={tool.multiple} />
          {/if}
          {#if !files.length || (tool.multiple && files.length < tool.maxFiles)}
            <Dropzone {es}
              accept={tool.accept}
              multiple={tool.multiple}
              compact={files.length > 0}
              label={es ? (files.length?"Añadir más":tool.multiple?"Elegir archivos":"Elegir archivo") : files.length ? "Add more" : tool.multiple ? "Choose files" : "Choose a file"}
              hint={es ? "Se procesa en tu dispositivo." : tool.multiple ? `Up to ${tool.maxFiles} files${tool.minFiles > 1 ? "; use the arrows to set the order" : ""}. Nothing is uploaded.` : "Processed on this device. Nothing is uploaded."}
              {onfiles}
            />
          {/if}
        </section>
      {/if}

      {#if tool.special === "fill-form" && formFields}
        <FormFiller fields={formFields} bind:values={formValues} />
      {/if}

      {#if basic.length}
        <div class="fields">
          {#each basic as field (field.key)}
            <Field {field} bind:value={values[field.key]} bind:asset={assets[field.key]} idPrefix={tool.id} />
          {/each}
        </div>
      {/if}

      {#if advanced.length}
        <div class="stack" style="--stack-gap: var(--space-4)">
          <button class="btn btn--quiet btn--sm advanced-toggle" type="button" aria-expanded={showAdvanced} onclick={() => (showAdvanced = !showAdvanced)}>
            <Icon name="chevron" size={16} /> {showAdvanced ? (es?"Menos opciones":"Fewer options") : `${es?"Más opciones":"More options"} (${advanced.length})`}
          </button>
          {#if showAdvanced}
            <div class="fields fields--more">
              {#each advanced as field (field.key)}
                <Field {field} bind:value={values[field.key]} bind:asset={assets[field.key]} idPrefix={tool.id} />
              {/each}
            </div>
          {/if}
        </div>
      {/if}

      {#if error}
        <div class="notice notice--danger" role="alert"><Icon name="warning" /> <span>{error}</span></div>
      {/if}

      {#if running}
        <div class="running" aria-live="polite">
          <div class="running__row">
            <span class="running__label">{es?"Procesando":progress?.label ?? "Working"}…</span>
            {#if progress?.value !== undefined}<span class="tabular">{Math.round(progress.value * 100)}%</span>{/if}
          </div>
          <div class={["progress", progress?.value === undefined && "progress--indeterminate"]} role="progressbar" aria-label="Progress" aria-valuemin={0} aria-valuemax={100} aria-valuenow={progress?.value !== undefined ? Math.round(progress.value * 100) : undefined}>
            <div class="progress__bar" style:width={progress?.value !== undefined ? `${Math.max(2, progress.value * 100)}%` : undefined}></div>
          </div>
          <button class="btn btn--ghost btn--sm" type="button" onclick={() => controller?.abort()}>{es?"Cancelar":"Cancel"}</button>
        </div>
      {:else}
        <div class="actions">
          <button class="btn btn--primary btn--lg actions__run" type="submit" disabled={!ready}>
            <Icon name={tool.icon} /> {tool.name}
          </button>
          {#if !ready && needsFiles && files.length < tool.minFiles}
            <span class="actions__hint">{es ? (tool.minFiles>1?`Añade al menos ${tool.minFiles} archivos.`:"Elige un archivo para continuar.") : tool.minFiles > 1 ? `Add at least ${tool.minFiles} files to continue.` : "Choose a file to continue."}</span>
          {/if}
        </div>
      {/if}
    </form>
  {/if}
</div>

<Modal bind:open={askPassword} title={es ? (passwordWrong?"Contraseña incorrecta":"Contraseña necesaria") : passwordWrong ? "Wrong password" : "Password needed"}>
  <form class="stack" style="--stack-gap: var(--space-4)" onsubmit={submitPassword}>
    <p>{es ? (passwordWrong?"Inténtalo de nuevo.":"El PDF está protegido. La contraseña se usa solo en este dispositivo.") : passwordWrong ? "That password did not open the file. Try again." : `“${files[0]?.name ?? "This PDF"}” is protected. Its password is used only on this device.`}</p>
    <div class="field">
      <label class="field__label" for="pdf-password">{es?"Contraseña":"Password"}</label>
      <!-- svelte-ignore a11y_autofocus -->
      <input class="input" id="pdf-password" type="password" autocomplete="off" autofocus bind:value={passwordDraft} />
    </div>
    <div class="actions">
      <button class="btn btn--primary" type="submit" disabled={!passwordDraft}>{es?"Desbloquear y continuar":"Unlock and continue"}</button>
      <button class="btn btn--quiet" type="button" onclick={() => (askPassword = false)}>{es?"Cancelar":"Cancel"}</button>
    </div>
  </form>
</Modal>

<style>
  .actions {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-2) var(--space-4);
  }
  .actions__hint {
    font-size: var(--text-sm);
    color: var(--color-text-muted);
  }
  /* On phones the main action rides above the tab bar, always in reach. */
  @media (max-width: 39.99rem) {
    .actions {
      position: sticky;
      bottom: calc(var(--tabbar-h) + var(--space-5) + env(safe-area-inset-bottom));
      z-index: var(--layer-sticky);
      margin-inline: calc(-1 * var(--space-2));
      padding: var(--space-2);
      border-radius: var(--radius-lg);
      background: var(--material-surface);
      backdrop-filter: var(--material-blur);
      box-shadow: 0 0 0 var(--border-thin) var(--material-edge);
    }
    .actions__run {
      flex: 1 1 100%;
    }
    .actions__hint {
      width: 100%;
      text-align: center;
    }
  }
  .running {
    display: grid;
    gap: var(--space-3);
    padding: var(--space-4);
    border-radius: var(--radius-md);
    background: var(--color-sunken);
  }
  /* The run button and the progress row take turns in the same spot, so
     they fade in place rather than move. */
  .running,
  .actions {
    transition: opacity var(--duration-fast) var(--ease-out);
    @starting-style {
      opacity: 0;
    }
  }
  /* Extra options drop in under the toggle that revealed them. Collapsing
     is instant: the person has already moved on. */
  .fields--more {
    transition:
      opacity var(--duration-fast) var(--ease-out),
      transform var(--motion-snappy);
    @starting-style {
      opacity: 0;
      transform: translateY(-4px);
    }
  }
  .running__row {
    display: flex;
    justify-content: space-between;
    gap: var(--space-3);
    font-weight: var(--weight-semibold);
  }
  .running .btn {
    justify-self: start;
  }
  .advanced-toggle {
    justify-self: start;
    color: var(--color-accent-text);
  }
  .advanced-toggle :global(.icon) {
    transform: rotate(90deg);
    transition: transform var(--motion-snappy);
  }
  .advanced-toggle[aria-expanded="true"] :global(.icon) {
    transform: rotate(-90deg);
  }
  .notice {
    display: flex;
    gap: var(--space-2);
    align-items: flex-start;
  }
</style>
