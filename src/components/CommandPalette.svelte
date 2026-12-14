<script lang="ts">
  import { onMount, tick } from "svelte";
  import { MediaQuery } from "svelte/reactivity";
  import Icon from "./Icon.svelte";
  import type { GroupId } from "~/catalog/types";
  import { highlight, search, type SearchIndex, type SearchTool } from "~/lib/search";

  let {es=false,prefix=""}: {es?:boolean;prefix?:string} = $props();
  const narrow = new MediaQuery("max-width: 39.99rem");

  /*
   * Site search: "/" or Ctrl/⌘+K, or any [data-palette] button.
   *
   * A modal <dialog> laid over the floating header, the same width as the
   * bar, with a category rail, grouped results and a preview of the active
   * result. The tool list is fetched once from /search-index.json rather
   * than repeated in every page's HTML.
   *
   * Opening and closing are plain dialog.showModal() and dialog.close(),
   * with no animation: the palette is a keyboard tool opened many times a
   * day, and any motion on it reads as lag. The same goes for the result
   * rows and the preview, which change on every keystroke.
   */
  interface Item {
    key: string;
    href: string;
    name: string;
    tagline: string;
    icon: string;
    group?: GroupId;
    tool?: SearchTool;
    page?: string;
  }
  interface Section {
    id: string;
    title: string;
    items: Item[];
  }

  const PAGES: Item[] = $derived([
    { key: "page-tools", href: prefix+"/tools/", name: es?"Todas las herramientas":"All tools", tagline: es?"Explorar por categoría":"Browse every tool by job", icon: "tools", page: es?"Todas las herramientas agrupadas por categoría.":"Every Tools tool on one page, grouped by what you want to do, with a filter." },
    { key: "page-privacy", href: "/privacy/", name: es?"Privacidad (inglés)":"Privacy policy", tagline: es?"Qué datos se quedan en tu dispositivo":"What stays on your device and what doesn't", icon: "lock", page: es?"Tus archivos se procesan en el navegador.":"How Tools handles your files and data. In short: files are processed in your browser and never uploaded." },
    { key: "page-about", href: "/about/", name: es?"Acerca de Tools (inglés)":"About Tools", tagline: es?"Cómo funciona el proyecto":"Why it works this way and who builds it", icon: "book", page: es?"Cómo funciona Tools y cómo colaborar.":"The principles behind Tools, how it works, and how to take part." },
  ]);
  const RUNTIME: Record<string, string> = {
    device: "Runs on your device",

  };

  let dialog: HTMLDialogElement;
  let input = $state<HTMLInputElement>();
  let list = $state<HTMLElement>();
  let open = $state(false);
  let query = $state("");
  let group = $state<GroupId | null>(null);
  let active = $state(0);
  let index = $state<SearchIndex | null>(null);
  let failed = $state(false);
  let loading: Promise<void> | null = null;

  function load() {
    loading ??= fetch(prefix+"/search-index.json")
      .then((r) => {
        if (!r.ok) throw new Error(String(r.status));
        return r.json();
      })
      .then((data: SearchIndex) => {
        index = data;
        failed = false;
      })
      .catch(() => {
        failed = true;
        loading = null;
      });
    return loading;
  }

  const asItem = (t: SearchTool): Item => ({ key: t.id, href: t.href, name: t.name, tagline: t.tagline, icon: t.icon, group: t.group, tool: t });

  const sections = $derived.by<Section[]>(() => {
    if (!index) return [];
    const q = query.trim();
    const byId = new Map(index.tools.map((t) => [t.id, t]));
    if (!q && !group) {
      return [
        { id: "popular", title: "Popular", items: index.popular.map((id) => byId.get(id)).filter((t): t is SearchTool => !!t).map(asItem) },
        { id: "pages", title: es ? "Ir a" : "Go to", items: PAGES },
      ];
    }
    const hits = search(index.tools, q, group);
    if (group) {
      const name = index.groups.find((g) => g.id === group)?.name ?? "";
      return hits.length ? [{ id: group, title: q ? `${name} matches` : name, items: hits.map((h) => asItem(h.tool)) }] : [];
    }
    // Group by category, best-matching category first.
    const groups = new Map<string, { title: string; best: number; items: Item[] }>();
    for (const h of hits) {
      const g = groups.get(h.tool.group) ?? { title: h.tool.groupName, best: h.score, items: [] };
      g.items.push(asItem(h.tool));
      groups.set(h.tool.group, g);
    }
    const out: Section[] = [...groups.entries()].sort((a, b) => a[1].best - b[1].best).map(([id, g]) => ({ id, title: g.title, items: g.items }));
    const lower = q.toLowerCase();
    const pages = PAGES.filter((p) => `${p.name} ${p.tagline}`.toLowerCase().includes(lower));
    if (pages.length) out.push({ id: "pages", title: es?"Páginas":"Pages", items: pages });
    return out;
  });
  const flat = $derived(sections.flatMap((s) => s.items));
  const current = $derived(flat[active]);
  const total = $derived(index?.tools.length ?? 0);
  const offsets = $derived.by(() => {
    let n = 0;
    return sections.map((s) => {
      const at = n;
      n += s.items.length;
      return at;
    });
  });

  $effect(() => {
    void query;
    void group;
    active = 0;
    list?.scrollTo({ top: 0 });
  });

  async function show() {
    if (open) return;
    document.dispatchEvent(new CustomEvent("tools:palette-open"));
    open = true;
    query = "";
    group = null;
    dialog.showModal();
    void load();
    await tick();
    input?.focus();
  }
  function hide() {
    if (dialog.open) dialog.close();
    open = false;
  }
  function go(item: Item | undefined) {
    if (item) location.href = item.href;
  }
  function move(by: number) {
    if (!flat.length) return;
    active = (active + by + flat.length) % flat.length;
    document.getElementById(`palette-${active}`)?.scrollIntoView({ block: "nearest" });
  }
  function pick(id: GroupId | null) {
    group = group === id ? null : id;
    input?.focus();
  }

  onMount(() => {
    const click = (e: MouseEvent) => {
      if ((e.target as HTMLElement).closest("[data-palette]")) {
        e.preventDefault();
        show();
      }
    };
    const key = (e: KeyboardEvent) => {
      const typing = (e.target as HTMLElement).closest("input, textarea, select, [contenteditable]");
      if ((e.key === "k" && (e.metaKey || e.ctrlKey)) || (e.key === "/" && !typing && !e.metaKey && !e.ctrlKey)) {
        e.preventDefault();
        if (open) hide();
        else show();
      }
    };
    // Warm the index when someone heads for search, or once the page is idle.
    const warm = (e: Event) => {
      if ((e.target as HTMLElement).closest?.("[data-palette]")) void load();
    };
    const idle = window.requestIdleCallback ?? ((cb: () => void) => window.setTimeout(cb, 2500));
    idle(() => void load());
    document.addEventListener("click", click);
    document.addEventListener("keydown", key);
    document.addEventListener("pointerover", warm, { passive: true });
    document.addEventListener("focusin", warm);
    return () => {
      document.removeEventListener("click", click);
      document.removeEventListener("keydown", key);
      document.removeEventListener("pointerover", warm);
      document.removeEventListener("focusin", warm);
    };
  });

  function onkey(e: KeyboardEvent) {
    if (e.key === "ArrowDown") {
      e.preventDefault();
      move(1);
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      move(-1);
    } else if (e.key === "Enter") {
      e.preventDefault();
      go(current);
    } else if (e.key === "Backspace" && !query && group) {
      group = null;
    }
  }
</script>

{#snippet marked(text: string)}{#each highlight(text, query) as s}{#if s.match}<mark>{s.text}</mark>{:else}{s.text}{/if}{/each}{/snippet}

<dialog
  bind:this={dialog}
  class="palette"
  aria-label={es?"Buscar herramientas":"Search Tools"}
  onclose={() => (open = false)}
  onclick={(e) => {
    if (e.target === dialog) hide();
  }}
>
  <div class="palette__box">
    <div class="palette__search">
      <Icon name="search" size={20} />
      {#if group && index}
        <button class="palette__scope" type="button" data-group={group} onclick={() => pick(null)} aria-label="Remove the {index.groups.find((g) => g.id === group)?.name} filter">
          <span class="palette__dot" aria-hidden="true"></span>{index.groups.find((g) => g.id === group)?.name}<Icon name="close" size={14} />
        </button>
      {/if}
      <input
        bind:this={input}
        bind:value={query}
        class="palette__input"
        type="search"
        placeholder={es ? "Buscar herramientas" : narrow.current ? `Search ${total || 53} tools` : `Search ${total || 53} tools, or describe the job`}
        aria-label={es?"Buscar herramientas":"Search tools"}
        aria-controls="palette-list"
        aria-activedescendant={flat.length ? `palette-${active}` : undefined}
        aria-autocomplete="list"
        role="combobox"
        aria-expanded="true"
        autocomplete="off"
        spellcheck="false"
        onkeydown={onkey}
      />
      <button class="palette__esc" type="button" onclick={hide} aria-label={es?"Cerrar búsqueda":"Close search"}><kbd class="kbd">Esc</kbd><Icon name="close" size={18} /></button>
    </div>

    <div class="palette__body">
      <div class="palette__rail" role="group" aria-label={es?"Filtrar por categoría":"Filter by category"}>
        <button class="palette__filter" type="button" aria-pressed={group === null} onclick={() => pick(null)}>
          <Icon name="tools" size={16} />
          <span>{es?"Todas":"All"}<span class="palette__wide">{es?"":" tools"}</span></span>
          <span class="palette__count">{total || ""}</span>
        </button>
        {#each index?.groups ?? [] as g (g.id)}
          <button class="palette__filter" type="button" data-group={g.id} aria-pressed={group === g.id} onclick={() => pick(g.id)}>
            <span class="palette__dot" aria-hidden="true"></span>
            <span>{g.name}</span>
            <span class="palette__count">{g.count}</span>
          </button>
        {/each}
      </div>

      <div class="palette__results" bind:this={list}>
        {#if !index}
          <p class="palette__empty" role="status">
            {#if failed}Search couldn't load. Check your connection and try again.{:else}{es?"Cargando…":"Loading tools…"}{/if}
          </p>
        {:else if !flat.length}
          <p class="palette__empty" role="status">{#if es}Sin resultados para «{query}». Prueba con otro formato o categoría.{:else}No tool matches “{query}”{group ? " in this category" : ""}. Try a file type, like “word” or “jpg”, or what you want to do, like “smaller” or “sign”.{/if}</p>
        {:else}
          <div id="palette-list" role="listbox" aria-label={es?"Resultados":"Results"}>
            {#each sections as s, si (s.id)}
              <div class="palette__section" role="group" aria-labelledby="palette-h-{s.id}">
                <p class="palette__heading" id="palette-h-{s.id}">{s.title}</p>
                {#each s.items as item, j (item.key)}
                  {@const i = offsets[si]! + j}
                  <a
                    id="palette-{i}"
                    role="option"
                    aria-selected={i === active}
                    tabindex="-1"
                    class="palette__item"
                    href={item.href}
                    data-group={item.group}
                    onpointermove={() => (active = i)}
                  >
                    <span class="palette__icon"><Icon name={item.icon} size={18} /></span>
                    <span class="palette__text">
                      <span class="palette__name">{@render marked(item.name)}</span>
                      <span class="palette__tagline">{item.tagline}</span>
                    </span>
                    <Icon name="arrow" size={16} class="palette__go" />
                  </a>
                {/each}
              </div>
            {/each}
          </div>
        {/if}
      </div>

      <aside class="palette__preview" aria-label={es?"Resultado seleccionado":"Selected result"}>
        {#if current}
          {#key current.key}
            <div class="preview" data-group={current.group}>
              <span class="preview__icon"><Icon name={current.icon} size={26} /></span>
              <h2 class="preview__name">{current.name}</h2>
              {#if current.tool}
                <p class="preview__meta">
                  <span class="palette__dot" aria-hidden="true"></span>{current.tool.groupName}
                  <span aria-hidden="true">·</span>
                  <span class:preview__remote={current.tool.runtime !== "device"}>{es?"Procesamiento local":RUNTIME[current.tool.runtime]}</span>
                </p>
                <p class="preview__text">{current.tool.description}</p>
                <dl class="preview__facts">
                  <div><dt>{es?"Entrada":"Takes"}</dt><dd>{current.tool.input}{current.tool.files > 1 ? (es?`, hasta ${current.tool.files} archivos`:`, up to ${current.tool.files} files`) : ""}</dd></div>
                  <div><dt>{es?"Salida":"Gives"}</dt><dd>{current.tool.outputs.join(", ")}</dd></div>
                </dl>
              {:else}
                <p class="preview__text">{current.page}</p>
              {/if}
              <a class="btn btn--primary btn--sm preview__open" href={current.href} tabindex="-1">
                {es?"Abrir":current.tool?"Open tool":"Open page"} <kbd class="kbd kbd--on-accent">Enter</kbd>
              </a>
            </div>
          {/key}
        {/if}
      </aside>
    </div>

    <div class="palette__foot">
      <span class="palette__keys" aria-hidden="true"><kbd class="kbd">↑</kbd><kbd class="kbd">↓</kbd> {es?"mover":"move"} <kbd class="kbd">Enter</kbd> {es?"abrir":"open"} <kbd class="kbd">Esc</kbd> {es?"cerrar":"close"}</span>
      <span class="palette__status" role="status">{index ? (query.trim() || group ? `${flat.length} ${es?"resultado":"result"}${flat.length === 1 ? "" : "s"}` : "") : ""}</span>
    </div>
  </div>
</dialog>

<style>
  /* ---- Frame and motion ------------------------------------------------- */
  .palette {
    width: min(var(--shell), calc(100vw - 2 * var(--gutter)));
    max-width: none;
    max-height: min(42rem, calc(100dvh - 2 * var(--topbar-gap) - var(--space-6)));
    margin: var(--topbar-gap) auto auto;
    padding: 0;
    border: 0;
    border-radius: var(--radius-xl);
    background: var(--material-thick);
    backdrop-filter: var(--material-thick-blur);
    color: var(--color-text);
    box-shadow: var(--shadow-float), var(--material-sheen);
    overflow: hidden;
  }
  .palette::backdrop {
    background: color-mix(in srgb, var(--color-chrome) 40%, transparent);
    backdrop-filter: var(--scrim-blur);
  }

  .palette__box {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    grid-template-rows: auto minmax(0, 1fr) auto;
    max-height: inherit;
  }

  /* ---- Search row --------------------------------------------------------- */
  .palette__search {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    min-height: var(--topbar-bar);
    padding: 0 var(--space-2) 0 var(--space-4);
    border-bottom: var(--border-thin) solid var(--color-divider);
    color: var(--color-text-muted);
  }
  .palette__input {
    flex: 1 1 0;
    width: 0;
    min-width: 0;
    min-height: var(--size-control-md);
    border: 0;
    background: transparent;
    font-size: var(--text-lg);
    color: var(--color-text);
  }
  .palette__input:focus-visible {
    outline: none;
  }
  .palette__input::-webkit-search-cancel-button {
    display: none;
  }
  .palette__scope {
    display: inline-flex;
    align-items: center;
    gap: var(--space-1-5);
    min-height: var(--size-control-sm);
    padding: 0 var(--space-2);
    border: var(--border-thin) solid var(--color-border-subtle);
    border-radius: var(--radius-pill);
    background: color-mix(in srgb, var(--_fill) 10%, var(--color-surface));
    color: var(--_ink);
    font-size: var(--text-sm);
    font-weight: var(--weight-semibold);
  }
  .palette__esc {
    display: grid;
    place-items: center;
    min-width: var(--size-control-sm);
    min-height: var(--size-control-sm);
    border: 0;
    border-radius: var(--radius-md);
    background: transparent;
    transition: background-color var(--duration-fast) var(--ease-out);
  }
  .palette__esc:hover {
    background: var(--color-sunken-strong);
  }
  .palette__esc :global(.icon) {
    display: none;
  }

  /* ---- Body: rail, results, preview -------------------------------------- */
  .palette__body {
    display: grid;
    grid-template-columns: 13rem minmax(0, 1fr) 19rem;
    min-height: 0;
  }
  .palette__rail {
    display: grid;
    align-content: start;
    gap: var(--space-0-5);
    padding: var(--space-3);
    border-right: var(--border-thin) solid var(--color-divider);
    background: color-mix(in srgb, var(--color-sunken) 60%, transparent);
    overflow-y: auto;
  }
  .palette__filter {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr) auto;
    align-items: center;
    gap: var(--space-2-5);
    width: 100%;
    min-height: var(--size-control-sm);
    padding: 0 var(--space-2-5);
    border: 0;
    border-radius: var(--radius-md);
    background: transparent;
    color: var(--color-text-soft);
    font-size: var(--text-sm);
    font-weight: var(--weight-medium);
    text-align: left;
    transition:
      background-color var(--duration-fast) var(--ease-out),
      box-shadow var(--duration-fast) var(--ease-out),
      color var(--duration-fast) var(--ease-out);
  }
  .palette__filter:hover {
    background: var(--color-sunken-strong);
    color: var(--color-text);
  }
  .palette__filter[aria-pressed="true"] {
    background: var(--color-surface);
    box-shadow: var(--shadow-sheet);
    color: var(--color-text);
    font-weight: var(--weight-semibold);
  }
  .palette__filter :global(.icon) {
    color: var(--color-text-muted);
  }
  .palette__dot {
    width: 0.625rem;
    height: 0.625rem;
    flex: none;
    border-radius: 3px; /* token-exempt: matches the tools panel dots */
    background: var(--_fill, var(--color-text-muted));
  }
  .palette__count {
    font-size: var(--text-2xs);
    font-variant-numeric: tabular-nums;
    color: var(--color-text-muted);
  }

  .palette__results {
    min-height: 0;
    overflow-y: auto;
    overscroll-behavior: contain;
    padding: var(--space-1) var(--space-2) var(--space-3);
    scroll-padding-block: var(--space-8) var(--space-2);
  }
  .palette__section + .palette__section {
    margin-top: var(--space-2);
  }
  .palette__heading {
    position: sticky;
    top: 0;
    z-index: var(--layer-raised);
    padding: var(--space-2-5) var(--space-3) var(--space-1);
    background: var(--color-surface);
    font-size: var(--text-2xs);
    font-weight: var(--weight-semibold);
    color: var(--color-text-muted);
  }
  .palette__item {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    padding: var(--space-2) var(--space-3);
    border-radius: var(--radius-md);
    color: inherit;
    text-decoration: none;
  }
  .palette__item[aria-selected="true"] {
    background: var(--color-sunken-strong);
  }
  .palette__icon {
    display: grid;
    place-items: center;
    flex: none;
    width: 2.25rem;
    height: 2.25rem;
    border-radius: var(--radius-md);
    color: var(--_ink, var(--color-text-soft));
    background: color-mix(in srgb, var(--_fill, var(--color-text)) 11%, transparent);
  }
  .palette__text {
    display: grid;
    flex: 1;
    min-width: 0;
  }
  .palette__name {
    font-size: var(--text-sm);
    font-weight: var(--weight-semibold);
  }
  .palette__name :global(mark) {
    border-radius: 2px; /* token-exempt: tight highlight */
    background: var(--color-accent-tint);
    color: var(--color-accent-text);
  }
  .palette__tagline {
    overflow: hidden;
    font-size: var(--text-xs);
    color: var(--color-text-muted);
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  .palette__item :global(.palette__go) {
    color: var(--color-text-muted);
    opacity: 0;
    transform: translateX(-4px);
    transition:
      opacity var(--duration-fast) var(--ease-out),
      transform var(--motion-snappy);
  }
  .palette__item[aria-selected="true"] :global(.palette__go) {
    opacity: 1;
    transform: none;
  }
  .palette__empty {
    padding: var(--space-10) var(--space-6);
    color: var(--color-text-muted);
    text-align: center;
    text-wrap: balance;
  }

  .palette__preview {
    min-height: 0;
    overflow-y: auto;
    padding: var(--space-5);
    border-left: var(--border-thin) solid var(--color-divider);
  }
  .preview {
    display: grid;
    gap: var(--space-3);
  }
  .preview__icon {
    display: grid;
    place-items: center;
    width: 3.25rem;
    height: 3.25rem;
    border-radius: var(--radius-lg);
    color: var(--_ink, var(--color-text-soft));
    background: color-mix(in srgb, var(--_fill, var(--color-text)) 12%, transparent);
  }
  .preview__name {
    font-size: var(--text-xl);
    font-weight: var(--weight-bold);
    letter-spacing: var(--tracking-tight);
  }
  .preview__meta {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-1-5);
    margin-top: calc(-1 * var(--space-2));
    font-size: var(--text-xs);
    color: var(--color-text-muted);
  }
  .preview__remote {
    color: var(--color-warning);
  }
  .preview__text {
    font-size: var(--text-sm);
    line-height: var(--leading-normal);
    color: var(--color-text-soft);
  }
  .preview__facts {
    display: grid;
    gap: var(--space-2);
    padding: var(--space-3);
    border-radius: var(--radius-md);
    background: var(--color-sunken);
    font-size: var(--text-xs);
  }
  .preview__facts div {
    display: grid;
    grid-template-columns: 3.5rem minmax(0, 1fr);
    gap: var(--space-2);
  }
  .preview__facts dt {
    color: var(--color-text-muted);
  }
  .preview__open {
    justify-self: start;
  }
  .preview__open :global(.kbd--on-accent) {
    border-color: color-mix(in srgb, var(--color-on-accent) 35%, transparent);
    background: transparent;
    color: inherit;
  }

  .palette__foot {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
    padding: var(--space-2-5) var(--space-4);
    border-top: var(--border-thin) solid var(--color-divider);
    font-size: var(--text-xs);
    color: var(--color-text-muted);
  }
  .palette__keys {
    display: inline-flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-1);
  }

  /* ---- Smaller screens --------------------------------------------------- */
  @media (max-width: 63.99rem) {
    .palette__body {
      grid-template-columns: 12rem minmax(0, 1fr);
    }
    .palette__preview {
      display: none;
    }
  }
  /* Phones keep the same floating box: a narrow tile rail beside the results. */
  @media (max-width: 39.99rem) {
    .palette {
      --_h: calc(100dvh - 2 * var(--topbar-gap) - var(--space-4));
      width: calc(100vw - 2 * var(--gutter));
      height: min(40rem, var(--_h));
      max-height: var(--_h);
    }
    .palette__box {
      height: 100%;
    }
    .palette__search {
      padding-left: var(--space-3);
    }
    .palette__input {
      font-size: var(--text-md);
    }
    .palette__esc :global(.kbd) {
      display: none;
    }
    .palette__esc :global(.icon) {
      display: block;
    }
    .palette__esc {
      min-width: var(--size-control-md);
      min-height: var(--size-control-md);
    }
    .palette__body {
      grid-template-columns: 4.75rem minmax(0, 1fr);
    }
    .palette__rail {
      gap: var(--space-1);
      padding: var(--space-2) var(--space-1-5);
      scrollbar-width: none;
    }
    .palette__filter {
      grid-template-columns: minmax(0, 1fr);
      justify-items: center;
      gap: var(--space-1);
      min-height: 3.75rem;
      padding: var(--space-2) var(--space-1);
      font-size: var(--text-2xs);
      line-height: var(--leading-tight);
      text-align: center;
    }
    .palette__filter > span:not(.palette__dot, .palette__count) {
      max-width: 100%;
      overflow: hidden;
      text-overflow: ellipsis;
    }
    .palette__wide {
      display: none;
    }
    .palette__count {
      display: none;
    }
    .palette__results {
      padding-inline: var(--space-1-5);
    }
    .palette__item {
      gap: var(--space-2-5);
      padding: var(--space-2) var(--space-2);
    }
    .palette__icon {
      width: 2rem;
      height: 2rem;
    }
    .palette__item :global(.palette__go),
    .palette__keys {
      display: none;
    }
    .palette__foot {
      justify-content: center;
      padding-block: var(--space-2);
    }
    .palette__foot:has(.palette__status:empty) {
      display: none;
    }
  }

</style>
