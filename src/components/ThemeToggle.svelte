<script lang="ts">
  import Icon from "./Icon.svelte";
  let {es=false}: {es?:boolean} = $props();
  let dark = $state(typeof document !== "undefined" && document.documentElement.dataset.theme === "dark");
  let spun = $state(false); // only animate the icon after a real toggle
  function apply() {
    spun = true;
    dark = !dark;
    document.documentElement.dataset.theme = dark ? "dark" : "light";
    try {
      localStorage.setItem("tools-theme", dark ? "dark" : "light");
      localStorage.removeItem("paperlab-theme"); // the key used before the rename
    } catch {
      // storage may be blocked; the choice lasts for this page only
    }
  }
  // Cross-fade the page between themes where the browser can, so the
  // brightness never jumps. A fade, not movement, so reduced motion keeps it.
  function toggle() {
    if (!document.startViewTransition) return apply();
    // The browser aborts the cross-fade if the page is busy or navigating;
    // the theme still changes, so the rejected promises are expected.
    const fade = document.startViewTransition(apply);
    fade.ready.catch(() => {});
    fade.finished.catch(() => {});
    fade.updateCallbackDone.catch(() => {});
  }
</script>

<button class="btn btn--quiet btn--icon theme-toggle" type="button" onclick={toggle} aria-pressed={dark} aria-label={es?"Tema oscuro":"Dark theme"} title={es?(dark?"Tema claro":"Tema oscuro"):dark ? "Switch to light theme" : "Switch to dark theme"}>
  {#key dark}<span class="theme-toggle__icon" class:spin={spun}><Icon name={dark ? "sun" : "moon"} /></span>{/key}
</button>

<style>
  .theme-toggle {
    border-radius: var(--radius-pill);
  }
  .theme-toggle__icon {
    display: grid;
  }
  .theme-toggle__icon.spin {
    animation: theme-spin var(--duration-base) var(--ease-out);
  }
  @keyframes theme-spin {
    from {
      opacity: 0;
      transform: rotate(-60deg) scale(0.85);
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .theme-toggle__icon.spin {
      animation-name: theme-fade;
    }
  }
  @keyframes theme-fade {
    from {
      opacity: 0;
    }
  }
  .theme-toggle[aria-pressed="true"] {
    --_bg: transparent;
    --_shadow: none;
  }
</style>
