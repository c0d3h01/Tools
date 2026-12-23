// The only hand-written JavaScript in the page. It starts the Rust islands:
// at once on a tool page, or when somebody reaches for search elsewhere.
const root = document.documentElement;
let started;
const start = () =>
  (started ??= import(`${root.dataset.ui}/ui.js`).then(async (ui) => {
    await ui.default();
    ui.hydrate();
    for (const el of document.querySelectorAll("leptos-island")) await ui[el.dataset.component](el);
    window.toolsReady = true;
    // early.js holds a form that was sent before its island could take it.
    window.toolsEarly?.requestSubmit();
  }));
const search = () => start().then(() => dispatchEvent(new Event("tools-search")));

document.addEventListener("click", (e) => {
  if (e.target.closest("[data-search]")) search();
  if (e.target.closest("[data-theme-toggle]")) {
    const dark = root.dataset.theme ? root.dataset.theme === "dark" : matchMedia("(prefers-color-scheme: dark)").matches;
    root.dataset.theme = dark ? "light" : "dark";
    try {
      localStorage.setItem("tools-theme", root.dataset.theme);
    } catch {}
  }
});
document.addEventListener("keydown", (e) => {
  if (e.key === "k" && (e.metaKey || e.ctrlKey)) {
    e.preventDefault();
    search();
  }
});
for (const type of ["pointerover", "focusin"]) document.addEventListener(type, (e) => e.target.closest?.("[data-search]") && start(), { passive: true });
if ("eager" in root.dataset) start();
