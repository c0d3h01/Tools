<script lang="ts">
  import { onMount, untrack } from "svelte";
  import Dropzone from "./Dropzone.svelte";
  import FileList from "./FileList.svelte";
  import Field from "./Field.svelte";
  import FormFiller, { type FormField } from "./FormFiller.svelte";
  import Icon from "./Icon.svelte";
  import ToolMark from "./ToolMark.svelte";
  import Modal from "./Modal.svelte";
  import Results from "./Results.svelte";
  import Toaster from "./Toaster.svelte";
  import { defaultOptions, fieldVisible } from "~/catalog/tools";
  import type { Tool } from "~/catalog/types";
  import { haptic } from "~/lib/haptics";
  import { runTool, warmTool } from "~/engine/client";
  import { ToolError } from "~/engine/errors";
  import type { InputFile, Progress, ToolResult } from "~/engine/types";
  import { accepts, readFile, takeHandOff, type Picked } from "~/lib/files";
  import { toast } from "~/lib/toast.svelte";

  let { tool }: { tool: Tool } = $props();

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
  // Text areas hold what the tool works on (pasted text, terms to find),
  // so they sit with the files; every other field is an option in the rail.
  const content = $derived(visible.filter((f) => !f.advanced && f.type === "textarea"));
  const basic = $derived(visible.filter((f) => !f.advanced && f.type !== "textarea"));
  const advanced = $derived(visible.filter((f) => f.advanced));
  const needsFiles = $derived(!tool.allowNoInput);
  const ready = $derived(
    (!needsFiles || files.length >= tool.minFiles) &&
      (tool.allowNoInput ? files.length > 0 || Boolean(String(values.url ?? values.text ?? "").trim()) : true) &&
      tool.fields.every((f) => !f.required || !fieldVisible(f, values) || (f.type === "asset" ? assets[f.key] : String(values[f.key] ?? "").trim())),
  );

  // Load the engine while the person chooses a file, once the page is idle.
  // On a metered connection it waits until they run the tool.
  onMount(() => {
    if ((navigator as { connection?: { saveData?: boolean } }).connection?.saveData) return;
    const start = () => warmTool(tool.id);
    if (!window.requestIdleCallback) {
      const timer = setTimeout(start, 1000);
      return () => clearTimeout(timer);
    }
    const idle = requestIdleCallback(start, { timeout: 3000 });
    return () => cancelIdleCallback(idle);
  });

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
    if (ok.length < list.length) toast(`${list.length - ok.length} file(s) skipped: ${tool.name} accepts ${tool.accept.replaceAll(",", ", ")}.`, "warning");
    if (!ok.length) return;
    files = tool.multiple ? [...files, ...ok].slice(0, tool.maxFiles) : ok.slice(0, 1);
    result = null;
    error = null;
    if (source === "handoff") toast(`Brought ${ok.length === 1 ? `“${ok[0]!.name}”` : `${ok.length} files`} from your last step.`, "neutral");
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
      // Not $state.snapshot: it would clone every file, and runTool already
      // copies what it hands to the worker.
      const inputs = files.map(({ name, type, bytes }) => ({ name, type, bytes }));
      result = await runTool(tool.id, inputs, options, {
        signal: controller.signal,
        assets: attached,
        onProgress: (p) => (progress = p),
      });
      const seconds = (performance.now() - started) / 1000;
      result.report = [...(result.report ?? []), { label: "Time", value: `${seconds < 10 ? seconds.toFixed(1) : Math.round(seconds)} s on this device` }];
      haptic("success");
      requestAnimationFrame(() => document.getElementById("results-title")?.focus());
    } catch (e) {
      if (e instanceof ToolError && (e.code === "password_required" || e.code === "password_wrong") && hasPasswordField) promptPassword(e.code === "password_wrong", "run");
      else if (!(e instanceof ToolError && e.code === "cancelled")) {
        // Only ToolError messages are written for people; anything else is a library's own text, kept for the console.
        if (!(e instanceof ToolError)) console.error(e);
        error =
          e instanceof ToolError && e.message
            ? e.message
            : "This file could not be processed. Check that it opens in another app and that you are online, then try again.";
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
    <Results {result} toolId={tool.id} onreset={reset} />
  {:else}
    <form
      class="runner__form"
      onsubmit={(e) => {
        e.preventDefault();
        run();
      }}
    >
      <div class="runner__main">
        {#if (needsFiles || tool.allowNoInput) && tool.maxFiles > 0}
          <section class="runner__files" aria-label="Files">
            {#if files.length}
              <FileList bind:files ordered={tool.multiple} />
            {/if}
            {#if !files.length || (tool.multiple && files.length < tool.maxFiles)}
              <Dropzone
                accept={tool.accept}
                multiple={tool.multiple}
                compact={files.length > 0}
                label={files.length ? "Add more" : tool.multiple ? "Choose files" : "Choose a file"}
                hint={tool.multiple ? `Up to ${tool.maxFiles} files${tool.minFiles > 1 ? "; use the arrows to set the order" : ""}. Nothing is uploaded.` : "Processed on this device. Nothing is uploaded."}
                {onfiles}
              />
            {/if}
          </section>
        {/if}

        {#if tool.special === "fill-form" && formFields}
          <FormFiller fields={formFields} bind:values={formValues} />
        {/if}

        {#each content as field (field.key)}
          <Field {field} bind:value={values[field.key]} bind:asset={assets[field.key]} idPrefix={tool.id} />
        {/each}
      </div>

      <div class="runner__rail">
        {#if basic.length || advanced.length || error}
          <div class="runner__options">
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
                  <Icon name="chevron" size={16} /> {showAdvanced ? "Fewer options" : `More options (${advanced.length})`}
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
          </div>
        {/if}

        {#if running}
          <div class="running" aria-live="polite">
            <div class="running__row">
              <span class="running__label">{progress?.label ?? "Working"}…</span>
              {#if progress?.value !== undefined}<span class="tabular">{Math.round(progress.value * 100)}%</span>{/if}
            </div>
            <div class={["progress", progress?.value === undefined && "progress--indeterminate"]} role="progressbar" aria-label="Progress" aria-valuemin={0} aria-valuemax={100} aria-valuenow={progress?.value !== undefined ? Math.round(progress.value * 100) : undefined}>
              <div class="progress__bar" style:width={progress?.value !== undefined ? `${Math.max(2, progress.value * 100)}%` : undefined}></div>
            </div>
            <button class="btn btn--ghost btn--sm" type="button" onclick={() => controller?.abort()}>Cancel</button>
          </div>
        {:else}
          <div class="actions">
            <button class="btn btn--primary btn--lg actions__run" type="submit" disabled={!ready}>
              <ToolMark id={tool.id} size={20} /> {tool.name}
            </button>
            {#if !ready && needsFiles && files.length < tool.minFiles}
              <span class="actions__hint">{tool.minFiles > 1 ? `Add at least ${tool.minFiles} files to continue.` : "Choose a file to continue."}</span>
            {/if}
          </div>
        {/if}
      </div>
    </form>
  {/if}
</div>

<Modal bind:open={askPassword} title={passwordWrong ? "Wrong password" : "Password needed"}>
  <form class="stack" style="--stack-gap: var(--space-4)" onsubmit={submitPassword}>
    <p>{passwordWrong ? "That password did not open the file. Try again." : `“${files[0]?.name ?? "This PDF"}” is protected. Its password is used only on this device.`}</p>
    <div class="field">
      <label class="field__label" for="pdf-password">Password</label>
      <!-- svelte-ignore a11y_autofocus -->
      <input class="input" id="pdf-password" type="password" autocomplete="off" autofocus bind:value={passwordDraft} />
    </div>
    <div class="actions">
      <button class="btn btn--primary" type="submit" disabled={!passwordDraft}>Unlock and continue</button>
      <button class="btn btn--quiet" type="button" onclick={() => (askPassword = false)}>Cancel</button>
    </div>
  </form>
</Modal>

<Toaster />

<style>
  /* One column on phones and tablets: files, then options, then the run
     button. From 64rem the files take the width and the options sit in a
     rail beside them, with the run button always in view. */
  .runner__form {
    display: flex;
    flex-direction: column;
    gap: var(--space-6);
  }
  .runner__main,
  .runner__files,
  .runner__options {
    display: flex;
    flex-direction: column;
    gap: var(--space-5);
    min-width: 0;
  }
  .runner__files {
    gap: var(--space-3);
  }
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
  /* The rail's parts join the form's column below 64rem, so the phone run
     bar can stick for the whole length of the form. */
  .runner__rail {
    display: contents;
  }
  @media (min-width: 64rem) {
    .runner__form {
      display: grid;
      grid-template-columns: minmax(0, 1fr) var(--rail-width);
      gap: var(--space-8);
    }
    .runner__main {
      min-height: var(--workbench-height);
    }
    /* Until files arrive the drop area grows to fill the pane, its
       contents centred. */
    .runner__files:has(> :global(.dropzone:not(.dropzone--compact))) {
      flex: 1;
    }
    .runner__files > :global(.dropzone:not(.dropzone--compact)) {
      flex: 1;
    }
    .runner__rail {
      position: sticky;
      top: calc(var(--topbar-h) + var(--space-4));
      align-self: start;
      display: flex;
      flex-direction: column;
      gap: var(--space-5);
      max-height: calc(100dvh - var(--topbar-h) - var(--space-8));
      padding-left: var(--space-6);
      border-left: var(--border-thin) solid var(--color-divider);
    }
    /* The rail is one field wide: a segmented row or a select needs it. */
    .runner__options :global(.fields > .field) {
      grid-column: 1 / -1;
    }
    /* Long option lists scroll inside the rail; the run button stays put.
       The padding keeps focus rings clear of the scroller's edge. */
    .runner__options {
      min-height: 0;
      overflow-y: auto;
      overscroll-behavior: contain;
      margin: calc(-1 * var(--space-1));
      padding: var(--space-1);
    }
    .actions {
      flex-direction: column;
      align-items: stretch;
    }
    .actions__hint {
      text-align: center;
    }
  }
  /* On phones the main action rides at the bottom of the screen, always in reach. */
  @media (max-width: 39.99rem) {
    .actions {
      position: sticky;
      bottom: calc(var(--tabbar-h) + var(--space-5) + env(safe-area-inset-bottom));
      z-index: var(--layer-sticky);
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
    /* Optical alignment: the chevron lines up with the field labels above, not the button's padding box. */
    margin-inline-start: calc(-1 * var(--button-padding-x));
    color: var(--color-text-soft);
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
