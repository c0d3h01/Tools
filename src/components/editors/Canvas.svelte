<script lang="ts">
  // Shows a decoded picture. The bitmap stays with its owner.
  let { bitmap, transform }: { bitmap: ImageBitmap; transform?: string } = $props();
  let canvas: HTMLCanvasElement;
  $effect(() => {
    canvas.width = bitmap.width;
    canvas.height = bitmap.height;
    canvas.getContext("2d")!.drawImage(bitmap, 0, 0);
  });
</script>

<canvas bind:this={canvas} style:transform={transform} aria-hidden="true"></canvas>

<style>
  canvas {
    display: block;
    max-width: 100%;
    max-height: 100%;
  }
</style>
