<script lang="ts">
  // Crop PDF: a frame on the page that sets the four margins, and follows them.
  import type { PdfPreview, Picture } from "~/engine/preview";
  import AreaStage, { type Area } from "./AreaStage.svelte";
  import Page from "./Page.svelte";

  let { preview, values = $bindable() }: { preview: PdfPreview; values: Record<string, unknown> } = $props();
  const margin = (key: string) => Math.min(98, Math.max(0, Number(values[key]) || 0)) / 100;
  const tenth = (part: number) => Math.min(98, Math.max(0, Math.round(part * 1000) / 10));

  const area = (p: Picture): Area => ({
    x: margin("left") * p.width,
    y: margin("top") * p.height,
    width: Math.max(0.02, 1 - margin("left") - margin("right")) * p.width,
    height: Math.max(0.02, 1 - margin("top") - margin("bottom")) * p.height,
  });
  function set(a: Area, p: Picture) {
    values.left = tenth(a.x / p.width);
    values.top = tenth(a.y / p.height);
    values.right = tenth(1 - (a.x + a.width) / p.width);
    values.bottom = tenth(1 - (a.y + a.height) / p.height);
  }
</script>

<Page {preview}>
  {#snippet children(picture)}
    <AreaStage
      {picture}
      areas={[area(picture)]}
      name={() => `Crop frame. Margins: top ${values.top}%, right ${values.right}%, bottom ${values.bottom}%, left ${values.left}%`}
      describedby="crop-help"
      onchange={([next]) => set(next!, picture)}
    />
    <p class="field__help" id="crop-help">Drag the frame or its edges, or type the margins. The same margins apply to every page you crop. With a keyboard, use the arrow keys to move it and Shift with the arrows to size it.</p>
  {/snippet}
</Page>
