<script lang="ts">
  import { onMount, untrack } from "svelte";
  import Dropzone from "./Dropzone.svelte";
  import FileList from "./FileList.svelte";
  import Field from "./Field.svelte";
  import FormFiller, { type FormField } from "./FormFiller.svelte";
  import Icon from "./Icon.svelte";
  import Modal from "./Modal.svelte";
  import Results from "./Results.svelte";
  import Toaster from "./Toaster.svelte";
  import { defaultOptions, fieldVisible } from "~/catalog/form";
  import type { EditorKind, NextTool, RunnerTool } from "~/catalog/types";
  import { haptic } from "~/lib/haptics";
  import { runTool, warmTool } from "~/engine/client";
  import { loadCore } from "~/engine/core";
  import { ToolError } from "~/engine/errors";
  import type { PdfPreview } from "~/engine/preview";
  import type { InputFile, Progress, ToolResult } from "~/engine/types";
  import { accepts, readFile, takeHandOff, type Picked } from "~/lib/files";
  import { toast } from "~/lib/toast.svelte";

  let { tool, next }: { tool: RunnerTool; next: NextTool[] } = $props();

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

  // The editor for tools you use on a picture of the file, and the PDF it shows.
  const editorKind = $derived(tool.special && tool.special !== "metadata" && tool.special !== "fill-form" ? tool.special : null);
  let editor = $state.raw<{ Editor: typeof import("./editors/Editor.svelte").default; kind: EditorKind; preview: PdfPreview | null; key: string } | null>(null);
  let opening = 0;

  const hasPasswordField = $derived(tool.fields.some((f) => f.key === "password"));
  const visible = $derived(tool.fields.filter((f) => f.key !== "password" && fieldVisible(f, values)));
  // Text areas hold what the tool works on (pasted text, terms to find),
  // so they sit with the files; every other field is an option in the rail.
  const content = $derived(visible.filter((f) => !f.advanced && f.type === "textarea"));
  const basic = $derived(visible.filter((f) => !f.advanced && f.type !== "textarea"));
  const advanced = $derived(visible.filter((f) => f.advanced));
  // The one tool that can send a file says when; every other never does.
  const privacy = $derived(tool.runtime === "device" ? "Nothing is uploaded." : "An HTML file stays on this device unless you turn on Chrome rendering.");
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
      if (editorKind) await openEditor(f, editorKind);
      else if (tool.special === "metadata") {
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

  /** Loads the editor, and opens the PDF it draws. Without one the form still works. */
  async function openEditor(f: Picked, kind: EditorKind) {
    const images = kind === "crop-image" || kind === "turn-image";
    if (images && editor) return; // It follows the file list by itself.
    const turn = ++opening;
    const { openPreview } = await import("~/engine/preview");
    const [{ default: Editor }, preview] = await Promise.all([
      import("./editors/Editor.svelte"),
      images ? null : openPreview(f, String(values.password ?? "") || undefined),
      loadCore(),
    ]);
    if (turn !== opening) return preview?.close();
    editor?.preview?.close();
    editor = { Editor, kind, preview, key: images ? tool.id : f.id };
  }

  function closeEditor() {
    opening++;
    editor?.preview?.close();
    editor = null;
    delete values.areas; // they belong to the file that was open
  }
  // Removing the last file closes what it opened.
  $effect(() => {
    if (!files.length) untrack(closeEditor);
  });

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
    <Results {result} {next} toolId={tool.id} onreset={reset} />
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
                hint={tool.multiple ? `Up to ${tool.maxFiles} files. ${privacy}` : privacy}
                {onfiles}
              />
            {/if}
          </section>
        {/if}

        {#if editor && files.length}
          {#key editor.key}
            <editor.Editor kind={editor.kind} toolId={tool.id} {files} preview={editor.preview} bind:values />
          {/key}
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
                <button class="btn btn--quiet advanced-toggle" type="button" aria-expanded={showAdvanced} onclick={() => (showAdvanced = !showAdvanced)}>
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
            <button class="btn btn--ghost" type="button" onclick={() => controller?.abort()}>Cancel</button>
          </div>
        {:else}
          <div class="actions">
            <button class="btn btn--primary btn--lg actions__run" type="submit" disabled={!ready}>
              {tool.name}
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
    <div class="password-actions">
      <button class="btn btn--primary" type="submit" disabled={!passwordDraft}>Unlock and continue</button>
      <button class="btn btn--quiet" type="button" onclick={() => (askPassword = false)}>Cancel</button>
    </div>
  </form>
</Modal>

<Toaster />

<style>
  /* One column on phones and tablets: files, then options, then the run
     button. From 64rem the files take the width and the options sit beside
     them, with the run button always in view. */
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
    color: var(--color-text-muted);
    font-size: var(--text-sm);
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
      gap: var(--space-10);
      min-height: var(--workbench-height);
    }
    /* Until files arrive the drop area fills the pane. */
    .runner__files:has(> :global(.dropzone:not(.dropzone--compact))),
    .runner__files > :global(.dropzone:not(.dropzone--compact)) {
      flex: 1;
    }
    .runner__rail {
      position: sticky;
      top: var(--space-6);
      align-self: start;
      display: flex;
      flex-direction: column;
      gap: var(--space-6);
      max-height: calc(100dvh - 2 * var(--space-6));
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
      margin: calc(-1 * var(--space-1));
      padding: var(--space-1);
    }
    .actions {
      flex-direction: column;
      align-items: stretch;
    }
  }
  /* On phones the run button stays at the bottom of the screen, in reach. */
  @media (max-width: 39.99rem) {
    .actions {
      position: sticky;
      bottom: 0;
      z-index: var(--layer-sticky);
      margin-inline: calc(-1 * var(--gutter));
      padding: var(--space-3) var(--gutter) calc(var(--space-3) + env(safe-area-inset-bottom));
      background: var(--color-page);
    }
    .actions__run {
      flex: 1 1 100%;
    }
  }
  .password-actions {
    display: flex;
    gap: var(--space-2);
  }
  .running {
    display: grid;
    gap: var(--space-3);
  }
  .running__row {
    display: flex;
    justify-content: space-between;
    gap: var(--space-3);
  }
  .running .btn {
    justify-self: start;
  }
  .advanced-toggle {
    margin-inline-start: calc(-1 * var(--button-padding-x)); /* lines up with the field labels */
  }
  .advanced-toggle :global(.icon) {
    transform: rotate(90deg);
  }
  .advanced-toggle[aria-expanded="true"] :global(.icon) {
    transform: rotate(-90deg);
  }
</style>
