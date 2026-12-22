<script lang="ts" module>
  // A type, not an interface, so it can be handed to the core as a plain map.
  export type Area = { x: number; y: number; width: number; height: number };
</script>

<script lang="ts">
  /*
   * A picture with areas to move, size and draw. Tools' Rust core decides what
   * the pointer is on and where an area goes (core/crates/editor); this only
   * reports the pointer and shows the answer. Load the core before mounting.
   */
  import { core } from "~/engine/core";
  import type { Picture } from "~/engine/preview";
  import Canvas from "./Canvas.svelte";

  let {
    picture,
    areas,
    shape = "free",
    multiple = false,
    selected = $bindable(0),
    name,
    describedby,
    onchange,
  }: {
    picture: Picture;
    areas: Area[];
    shape?: string;
    /** Several solid areas that can be added and removed, instead of one frame. */
    multiple?: boolean;
    selected?: number;
    /** What to call area `i`, for people who can't see it. */
    name: (i: number) => string;
    describedby?: string;
    onchange: (areas: Area[]) => void;
  } = $props();

  type Hit = { index: number; handle: string } | null;
  interface Drag {
    pointer: number;
    x: number;
    y: number;
    /** The areas when the drag began: every step is worked out from these. */
    before: Area[];
    hit: Hit;
  }

  const HANDLES = ["nw", "n", "ne", "e", "se", "s", "sw", "w"];
  /** Screen pixels: how near counts as on a handle, and the smallest side. */
  const REACH = { mouse: 10, touch: 22 };
  const SMALLEST = 8;
  const STEP = 4;

  let stage: HTMLDivElement;
  let buttons = $state<HTMLButtonElement[]>([]);
  let drag: Drag | null = null;
  let cursor = $state("crosshair");

  const size = $derived({ stageWidth: picture.width, stageHeight: picture.height });
  const unit = () => picture.width / stage.getBoundingClientRect().width;
  const percent = (a: Area) =>
    `left:${(a.x / picture.width) * 100}%;top:${(a.y / picture.height) * 100}%;width:${(a.width / picture.width) * 100}%;height:${(a.height / picture.height) * 100}%`;

  function at(e: PointerEvent) {
    const r = stage.getBoundingClientRect();
    return { x: ((e.clientX - r.left) / r.width) * picture.width, y: ((e.clientY - r.top) / r.height) * picture.height };
  }
  function hitAt(e: PointerEvent, p: { x: number; y: number }): Hit {
    const reach = (e.pointerType === "mouse" ? REACH.mouse : REACH.touch) * unit();
    return core<Hit>("editor.hit", { ...size, areas: areas.map((a) => ({ ...a })), ...p, reach });
  }
  const cursorFor = (hit: Hit) => (!hit ? "crosshair" : hit.handle === "move" ? "move" : `${hit.handle}-resize`);

  function down(e: PointerEvent) {
    if (e.button !== 0 || drag) return;
    e.preventDefault();
    const p = at(e);
    const hit = hitAt(e, p);
    drag = { pointer: e.pointerId, ...p, before: areas.map((a) => ({ ...a })), hit };
    stage.setPointerCapture(e.pointerId);
    if (hit) selected = hit.index;
    buttons[hit ? hit.index : selected]?.focus({ preventScroll: true });
  }

  function move(e: PointerEvent) {
    const p = at(e);
    if (!drag) {
      cursor = cursorFor(hitAt(e, p));
      return;
    }
    if (e.pointerId !== drag.pointer) return;
    const { before, hit } = drag;
    const min = SMALLEST * unit();
    if (hit) {
      const next = core<Area>("editor.drag", { ...size, area: before[hit.index]!, handle: hit.handle, dx: p.x - drag.x, dy: p.y - drag.y, shape, min });
      onchange(before.map((a, i) => (i === hit.index ? next : a)));
      return;
    }
    const drawn = core<Area>("editor.draw", { ...size, x0: drag.x, y0: drag.y, x1: p.x, y1: p.y, shape });
    // Until it is big enough to be meant, the areas stay as they were.
    const real = drawn.width >= min && drawn.height >= min;
    if (multiple) {
      onchange(real ? [...before, drawn] : before);
      if (real) selected = before.length;
    } else onchange(real ? [drawn] : before);
  }

  function up(e: PointerEvent) {
    if (e.pointerId !== drag?.pointer) return;
    if (e.type === "pointercancel") onchange(drag.before);
    else if (!drag.hit) buttons[selected]?.focus({ preventScroll: true });
    drag = null;
  }

  function key(e: KeyboardEvent, i: number) {
    const direction = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] }[e.key];
    if (direction) {
      e.preventDefault();
      const step = STEP * unit();
      const handle = e.shiftKey ? (direction[0] ? "e" : "s") : "move";
      const next = core<Area>("editor.drag", { ...size, area: { ...areas[i]! }, handle, dx: direction[0]! * step, dy: direction[1]! * step, shape, min: SMALLEST * unit() });
      onchange(areas.map((a, k) => (k === i ? next : a)));
    } else if (multiple && (e.key === "Delete" || e.key === "Backspace")) {
      e.preventDefault();
      onchange(areas.filter((_, k) => k !== i));
      selected = Math.max(0, i - 1);
    }
  }
</script>

<!-- The areas are the controls, and take the keyboard. The stage only adds the pointer. -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
  class="stage"
  bind:this={stage}
  style:aspect-ratio={`${picture.width} / ${picture.height}`}
  style:--_ratio={picture.width / picture.height}
  style:cursor
  onpointerdown={down}
  onpointermove={move}
  onpointerup={up}
  onpointercancel={up}
>
  <Canvas bitmap={picture.bitmap} />
  {#if !multiple && areas[0]}
    <div class="shade" aria-hidden="true"><div style={percent(areas[0])}></div></div>
  {/if}
  {#each areas as area, i}
    <button
      class={["area", multiple && "area--solid", (!multiple || selected === i) && "area--selected"]}
      type="button"
      bind:this={buttons[i]}
      style={percent(area)}
      aria-label={name(i)}
      aria-describedby={describedby}
      onfocus={() => (selected = i)}
      onkeydown={(e) => key(e, i)}
    >
      {#if !multiple || selected === i}
        {#each HANDLES as h}<span class={`handle handle--${h}`}></span>{/each}
      {/if}
    </button>
  {/each}
</div>

<style>
  /* As large as fits the pane and most of the screen's height, so the page
     can still be scrolled from beside it on a phone. */
  .stage {
    position: relative;
    width: min(100%, 65dvh * var(--_ratio));
    margin-inline: auto;
    touch-action: none;
    user-select: none;
    -webkit-user-select: none;
    outline: var(--border-thin) solid var(--color-divider);
  }
  .stage > :global(canvas) {
    width: 100%;
    height: 100%;
  }
  .shade {
    position: absolute;
    inset: 0;
    overflow: hidden;
  }
  .shade div {
    position: absolute;
    box-shadow: 0 0 0 200vmax var(--color-scrim);
  }
  /* A light line inside a dark one shows on any picture. */
  .area {
    position: absolute;
    padding: 0;
    border: 0;
    border-radius: 0;
    background: none;
    pointer-events: none;
    outline: var(--border-thin) solid var(--color-on-accent);
    box-shadow: 0 0 0 var(--border-thick) var(--color-accent);
  }
  .area--solid {
    background: var(--color-redact);
  }
  .area:focus-visible {
    outline: var(--border-thick) solid var(--color-on-accent);
    box-shadow: 0 0 0 calc(2 * var(--border-thick)) var(--color-focus);
  }
  .handle {
    position: absolute;
    width: var(--space-3);
    height: var(--space-3);
    margin: calc(-0.5 * var(--space-3));
    border: var(--border-thin) solid var(--color-accent);
    border-radius: var(--radius-round);
    background: var(--color-on-accent);
  }
  .handle--nw,
  .handle--n,
  .handle--ne {
    top: 0;
  }
  .handle--e,
  .handle--w {
    top: 50%;
  }
  .handle--sw,
  .handle--s,
  .handle--se {
    top: 100%;
  }
  .handle--nw,
  .handle--w,
  .handle--sw {
    left: 0;
  }
  .handle--n,
  .handle--s {
    left: 50%;
  }
  .handle--ne,
  .handle--e,
  .handle--se {
    left: 100%;
  }
</style>
