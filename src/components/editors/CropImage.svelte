<script lang="ts">
  // Crop image, by hand: one frame per image, kept while you step through them.
  import { untrack } from "svelte";
  import { core } from "~/engine/core";
  import type { Picture } from "~/engine/preview";
  import type { Picked } from "~/lib/files";
  import AreaStage, { type Area } from "./AreaStage.svelte";
  import Images from "./Images.svelte";

  let { files, values = $bindable() }: { files: Picked[]; values: Record<string, unknown> } = $props();
  const shape = $derived(String(values.shape ?? "free"));

  // Frames people have changed. The engine starts every other image from the
  // same frame the editor would show, so those need no entry.
  let frames = $state<Record<string, { area: Area; width: number; height: number }>>({});

  const stageOf = (p: { width: number; height: number }) => ({ stageWidth: p.width, stageHeight: p.height });
  const frame = (p: Picture, file: Picked) => frames[file.id]?.area ?? core<Area>("editor.start", { ...stageOf(p), shape });
  function text(p: Picture, area: Area) {
    const r = core<Area>("editor.pixels", { ...stageOf(p), area: { ...area } });
    return `${r.width} × ${r.height} px`;
  }

  $effect(() => {
    const locked = shape;
    untrack(() => {
      for (const f of Object.values(frames)) f.area = core<Area>("editor.reshape", { ...stageOf(f), area: { ...f.area }, shape: locked });
    });
  });
  $effect(() => {
    values.areas = files.map((f) => (frames[f.id] ? { ...frames[f.id]!.area } : null));
  });
</script>

<Images {files}>
  {#snippet children(picture, file)}
    {@const area = frame(picture, file)}
    <AreaStage
      {picture}
      areas={[area]}
      {shape}
      name={() => `Crop frame, ${text(picture, area)}`}
      describedby="crop-help"
      onchange={([next]) => (frames[file.id] = { area: next!, width: picture.width, height: picture.height })}
    />
    <p class="field__help" id="crop-help"><strong class="tabular">{text(picture, area)}</strong>. Drag the frame or its edges. With a keyboard, use the arrow keys to move it and Shift with the arrows to size it.</p>
  {/snippet}
</Images>
