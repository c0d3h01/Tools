<script lang="ts">
  import { onMount, tick } from "svelte";
  import Dropzone from "./Dropzone.svelte";
  import Icon from "./Icon.svelte";
  import Modal from "./Modal.svelte";
  import RichText from "./RichText.svelte";
  import type { ChatTurn, DocIndex } from "~/engine/tools/ai";
  import { ToolError } from "~/engine/errors";
  import { download, readFile, takeHandOff, type Picked } from "~/lib/files";
  import { toast } from "~/lib/toast.svelte";

  interface Message extends ChatTurn {
    sources?: number[];
    local?: boolean;
    error?: boolean;
  }

  let file = $state<Picked | null>(null);
  let index = $state.raw<DocIndex | null>(null);
  let indexing = $state(false);
  let messages = $state<Message[]>([]);
  let question = $state("");
  let streaming = $state(false);
  let controller: AbortController | null = null;
  let log = $state<HTMLElement>();
  let askPassword = $state(false);
  let password = $state("");

  const STARTERS = ["Summarise this document in five bullet points.", "What are the key dates and deadlines?", "Who are the parties involved?", "What obligations or risks does it mention?"];

  onMount(async () => {
    const [carried] = await takeHandOff().catch(() => [] as Picked[]);
    if (carried) await open(carried);
  });

  async function onfiles([f]: File[]) {
    if (!f) return;
    try {
      await open(await readFile(f));
    } catch (e) {
      toast((e as Error).message, "danger");
    }
  }

  async function open(f: Picked, pw?: string) {
    file = f;
    messages = [];
    index = null;
    indexing = true;
    try {
      const { indexPdf } = await import("~/engine/tools/ai");
      index = await indexPdf(f, pw);
      if (!index.chunks.length) {
        toast("No text found. Run OCR PDF first if this is a scan.", "warning", 8000);
      }
    } catch (e) {
      if (e instanceof ToolError && (e.code === "password_required" || e.code === "password_wrong")) {
        password = "";
        askPassword = true;
      } else {
        toast((e as Error).message, "danger");
        file = null;
      }
    } finally {
      indexing = false;
    }
  }

  async function send(text = question) {
    const q = text.trim();
    if (!q || !index || streaming) return;
    question = "";
    const history: ChatTurn[] = messages.filter((m) => !m.error).map(({ role, content }) => ({ role, content }));
    messages.push({ role: "user", content: q });
    messages.push({ role: "assistant", content: "" });
    const reply = messages[messages.length - 1]!;
    streaming = true;
    controller = new AbortController();
    await scroll();
    const { ask, search } = await import("~/engine/tools/ai");
    try {
      for await (const part of ask(index, q, history, controller.signal)) {
        if (part.sources) reply.sources = part.sources;
        if (part.token) {
          reply.content += part.token;
          scroll();
        }
      }
      if (!reply.content.trim()) reply.content = "The model returned an empty answer. Try rephrasing the question.";
    } catch (e) {
      if (e instanceof ToolError && e.code === "cancelled") {
        reply.content ||= "Stopped.";
      } else if (e instanceof ToolError && e.code === "network" && !reply.content) {
        // AI unavailable: answer with the most relevant passages found locally.
        const hits = search(index, q, 3);
        reply.local = true;
        reply.sources = [...new Set(hits.map((h) => h.page))].sort((a, b) => a - b);
        reply.content = hits.length ? hits.map((h) => `- p. ${h.page}: ${h.text.slice(0, 420)}${h.text.length > 420 ? "…" : ""}`).join("\n") : "Nothing in the document matches that question.";
      } else {
        reply.error = true;
        reply.content = (e as Error).message;
      }
    } finally {
      streaming = false;
      controller = null;
      scroll();
    }
  }

  async function scroll() {
    await tick();
    log?.scrollTo({ top: log.scrollHeight, behavior: "smooth" });
  }

  function transcript() {
    const lines = [`# ${file?.name ?? "Document"} — Tools chat`, ""];
    for (const m of messages) {
      lines.push(`**${m.role === "user" ? "You" : "Assistant"}:** ${m.content}`);
      if (m.sources?.length) lines.push(`_Pages: ${m.sources.join(", ")}_`);
      lines.push("");
    }
    download({ name: `${(file?.name ?? "chat").replace(/\.pdf$/i, "")}-chat.md`, type: "text/markdown", bytes: new TextEncoder().encode(lines.join("\n")) });
  }
</script>

<div class="chat">
  {#if !file}
    <div class="chat__drop">
      <Dropzone accept=".pdf,application/pdf" label="Choose a PDF" hint="Text is indexed on this device. Only the passages relevant to each question are sent to Workers AI." {onfiles} />
    </div>
  {:else}
    <header class="chat__head">
      <span class="chat__fileicon"><Icon name="file" size={18} /></span>
      <span class="chat__meta">
        <span class="chat__file" title={file.name}>{file.name}</span>
        {#if indexing}<span class="tag"><span class="tag__dot"></span>Reading the document…</span>
        {:else if index}<span class="tag tag--success"><span class="tag__dot"></span>{index.pages} pages, {index.chunks.length} passages</span>{/if}
      </span>
      <span class="chat__tools">
        <!-- Always present, so the first question doesn't push "Change file" aside. -->
        <button class="btn btn--quiet btn--sm" type="button" onclick={transcript} disabled={!messages.length}><Icon name="download" size={16} /> Transcript</button>
        <button class="btn btn--quiet btn--sm" type="button" onclick={() => ((file = null), (index = null), (messages = []))}>Change file</button>
      </span>
    </header>

    <div class="chat__log" bind:this={log} aria-live="polite" aria-busy={streaming}>
      {#if !messages.length && index}
        <div class="starters">
          <p class="label">Try asking</p>
          {#each STARTERS as s}
            <button class="starter" type="button" onclick={() => send(s)}><Icon name="spark" size={16} /> {s}</button>
          {/each}
        </div>
      {/if}
      {#each messages as m, i (i)}
        <article class={["msg", `msg--${m.role}`, m.error && "msg--error"]}>
          <span class="msg__who">{m.role === "user" ? "You" : m.local ? "From the document (AI unavailable)" : "Assistant"}</span>
          {#if m.role === "assistant" && !m.content && streaming}
            <span class="typing" aria-label="Thinking"><span></span><span></span><span></span></span>
          {:else}
            <RichText text={m.content} />
          {/if}
          {#if m.sources?.length}
            <p class="msg__sources">Pages {m.sources.join(", ")}</p>
          {/if}
        </article>
      {/each}
    </div>

    <form
      class="chat__form"
      onsubmit={(e) => {
        e.preventDefault();
        send();
      }}
    >
      <label class="visually-hidden" for="chat-q">Your question</label>
      <textarea
        id="chat-q"
        class="textarea"
        rows="2"
        placeholder={index ? "Ask about this document…" : "Indexing the document…"}
        disabled={!index}
        bind:value={question}
        onkeydown={(e) => {
          if (e.key === "Enter" && !e.shiftKey) {
            e.preventDefault();
            send();
          }
        }}
      ></textarea>
      {#if streaming}
        <button class="btn" type="button" onclick={() => controller?.abort()}>Stop</button>
      {:else}
        <button class="btn btn--primary chat__send" type="submit" disabled={!index || !question.trim()} aria-label="Ask"><Icon name="arrow" /> <span>Ask</span></button>
      {/if}
    </form>
  {/if}
</div>

<Modal bind:open={askPassword} title="Password needed">
  <form
    class="stack"
    style="--stack-gap: var(--space-4)"
    onsubmit={(e) => {
      e.preventDefault();
      askPassword = false;
      if (file) open(file, password);
    }}
  >
    <p>This PDF is protected. Its password is used only on this device.</p>
    <div class="field">
      <label class="field__label" for="chat-password">Password</label>
      <input class="input" id="chat-password" type="password" autocomplete="off" bind:value={password} />
    </div>
    <button class="btn btn--primary" type="submit" disabled={!password}>Unlock</button>
  </form>
</Modal>

<style>
  .chat {
    display: grid;
    gap: var(--space-4);
  }
  /* Before a file is open the drop area fills the workspace. */
  .chat__drop {
    display: flex;
    flex-direction: column;
  }
  @media (min-width: 64rem) {
    .chat__drop {
      min-height: var(--workbench-height);
    }
    .chat__drop > :global(.dropzone) {
      flex: 1;
    }
  }
  .chat__head {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-2) var(--space-3);
  }
  .chat__fileicon {
    display: grid;
    place-items: center;
    flex: none;
    width: 2.5rem;
    height: 2.5rem;
    border-radius: var(--radius-sm);
    background: var(--color-accent-tint);
    color: var(--color-accent-text);
  }
  .chat__meta {
    display: grid;
    gap: var(--space-1);
    justify-items: start;
    flex: 1 1 12rem;
    min-width: 0;
  }
  .chat__file {
    max-width: 100%;
    font-weight: var(--weight-semibold);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .chat__tools {
    display: flex;
    gap: var(--space-1);
  }
  .chat__log {
    display: grid;
    align-content: start;
    gap: var(--space-4);
    /* A fixed height, so answers scroll inside the log instead of pushing
       the question box down as they arrive: the workbench's height, which
       leaves room for the page head and the box under it. */
    height: max(20rem, var(--workbench-height));
    overflow: auto;
    padding: var(--space-4);
    border-radius: var(--radius-md);
    background: var(--color-sunken);
    overscroll-behavior: contain;
  }
  @media (max-width: 39.99rem) {
    .chat__log {
      height: auto;
      min-height: 16rem;
      overflow: visible;
      padding: var(--space-3);
    }
  }
  .starters {
    display: grid;
    gap: var(--space-2);
    justify-items: start;
  }
  .starter {
    display: inline-flex;
    align-items: flex-start;
    gap: var(--space-2);
    max-width: 100%;
    padding: var(--space-2) var(--space-3);
    border: var(--border-thin) solid var(--color-divider);
    border-radius: var(--radius-md);
    background: var(--color-surface);
    color: var(--color-text);
    font: inherit;
    font-size: var(--text-sm);
    font-weight: var(--weight-medium);
    text-align: left;
    cursor: pointer;
    transition:
      border-color var(--duration-fast) ease,
      background-color var(--duration-fast) ease,
      transform var(--motion-snappy);
  }
  /* Hover only where a real pointer hovers; a tap would leave it stuck. */
  @media (hover: hover) and (pointer: fine) {
    .starter:hover {
      border-color: var(--color-accent);
      background: var(--color-accent-tint);
    }
  }
  .starter:active {
    transform: scale(0.98);
  }
  .starter :global(.icon) {
    margin-top: 0.15em;
    color: var(--color-accent-text);
  }
  .msg {
    display: grid;
    gap: var(--space-1-5);
    max-width: min(46rem, 92%);
    padding: var(--space-3) var(--space-4);
    border-radius: var(--radius-lg) var(--radius-lg) var(--radius-lg) var(--radius-paper);
    background: var(--color-surface);
    box-shadow: var(--shadow-sheet);
    overflow-wrap: anywhere;
    /* A new message settles in; the streamed text inside it never animates. */
    transition:
      opacity var(--duration-fast) var(--ease-out),
      transform var(--motion-snappy);
    @starting-style {
      opacity: 0;
      transform: translateY(4px);
    }
  }
  .msg--user {
    justify-self: end;
    border-radius: var(--radius-lg) var(--radius-lg) var(--radius-paper) var(--radius-lg);
    background: var(--color-accent);
    color: var(--color-on-accent);
    box-shadow: none;
  }
  .msg--user .msg__who {
    color: inherit;
    opacity: 0.85;
  }
  .msg--error {
    background: var(--color-danger-tint);
  }
  .msg__who {
    font-size: var(--text-xs);
    font-weight: var(--weight-bold);
    color: var(--color-text-muted);
  }
  .msg__sources {
    margin: 0;
    font-size: var(--text-xs);
    font-weight: var(--weight-semibold);
    color: var(--color-accent-text);
  }
  /* The question box stays in reach: on a short screen it sticks to the
     bottom edge over the log. */
  .chat__form {
    position: sticky;
    bottom: 0;
    z-index: var(--layer-sticky);
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    gap: var(--space-2);
    align-items: end;
    padding-block: var(--space-2);
    background: var(--material-page);
    backdrop-filter: var(--material-blur);
  }
  .chat__form .textarea {
    min-height: var(--size-control-lg);
    border-radius: var(--radius-md);
    resize: none;
  }
  .chat__send {
    min-height: var(--size-control-lg);
  }
  @media (max-width: 39.99rem) {
    .chat__form {
      bottom: calc(var(--tabbar-h) + var(--space-5) + env(safe-area-inset-bottom));
      padding: var(--space-2);
      border-radius: var(--radius-lg);
      background: var(--material-surface);
      backdrop-filter: var(--material-blur);
      box-shadow: 0 0 0 var(--border-thin) var(--material-edge);
    }
    .chat__send span {
      display: none;
    }
    .chat__send {
      min-width: var(--size-control-lg);
      padding: 0;
    }
  }
  .typing {
    display: inline-flex;
    gap: var(--space-1);
    padding: var(--space-2) 0;
  }
  .typing span {
    width: 0.4rem;
    height: 0.4rem;
    border-radius: var(--radius-round);
    background: var(--color-text-muted);
    animation: pl-pulse 1s var(--ease-in-out) infinite;
  }
  .typing span:nth-child(2) {
    animation-delay: 0.15s;
  }
  .typing span:nth-child(3) {
    animation-delay: 0.3s;
  }
  @keyframes pl-pulse {
    50% {
      opacity: 0.25;
    }
  }
</style>
