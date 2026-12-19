<script lang="ts">
  import Icon from "./Icon.svelte";
  import { cssTimeToMs } from "../lib/css-time";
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
  // The new theme spreads in a circle from this button, on the smooth spring.
  // Under reduced motion the page cross-fades instead, so brightness never jumps.
  function toggle(e: MouseEvent) {
    if (!document.startViewTransition) return apply();
    const root = document.documentElement;
    const reveal = !matchMedia("(prefers-reduced-motion: reduce)").matches;
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    const x = r.left + r.width / 2;
    const y = r.top + r.height / 2;
    const radius = Math.hypot(Math.max(x, innerWidth - x), Math.max(y, innerHeight - y));
    // Set before the snapshot so the header joins the root and the default fade is off.
    if (reveal) root.dataset.themeReveal = "";
    // The browser aborts the transition if the page is busy or navigating;
    // the theme still changes, so the rejected promises are expected.
    const fade = document.startViewTransition(apply);
    fade.ready
      .then(() => {
        if (!reveal) return;
        const css = getComputedStyle(root);
        root.animate(
          { clipPath: [`circle(0px at ${x}px ${y}px)`, `circle(${radius}px at ${x}px ${y}px)`] },
          { duration: cssTimeToMs(css.getPropertyValue("--spring-smooth-duration")), easing: css.getPropertyValue("--spring-smooth"), pseudoElement: "::view-transition-new(root)" },
        );
      })
      .catch(() => {});
    fade.finished.catch(() => {}).finally(() => delete root.dataset.themeReveal);
    fade.updateCallbackDone.catch(() => {});
  }
</script>

<button class="btn btn--quiet btn--icon theme-toggle" type="button" onclick={toggle} aria-pressed={dark} aria-label="Dark theme" title={dark ? "Switch to light theme" : "Switch to dark theme"}>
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
    --_fg: var(--color-text);
  }
</style>
