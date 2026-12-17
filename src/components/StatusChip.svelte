<script lang="ts">
  import { onMount } from "svelte";
  import { health } from "~/engine/api";

  // The device always works; the chip says whether the optional web capture is reachable.
  let title = $state("Files are processed on this device. Checking the optional web-capture service…");
  onMount(async () => {
    const h = await health(AbortSignal.timeout(6000));
    const capture = Boolean(h?.features.urlCapture);
    title = `Files are processed on this device. Web capture: ${capture ? "available" : "offline"}.`;
  });
</script>

<span class="status-chip" {title}>
  <span class="status-chip__dot" aria-hidden="true"></span>
  <span class="status-chip__label">On your device</span>
  <span class="visually-hidden">{title}</span>
</span>
