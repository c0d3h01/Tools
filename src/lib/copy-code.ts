/* Gives every code sample on the page a Copy button. */
for (const pre of document.querySelectorAll<HTMLPreElement>("main pre")) {
  const frame = document.createElement("div");
  frame.className = "sample";
  pre.replaceWith(frame);
  pre.tabIndex = 0; // long lines scroll with the keyboard too
  const button = document.createElement("button");
  button.type = "button";
  button.className = "btn sample__copy";
  button.textContent = "Copy";
  button.addEventListener("click", async () => {
    try {
      await navigator.clipboard.writeText((pre.textContent ?? "").trimEnd());
      button.textContent = "Copied";
    } catch {
      // No access to the clipboard: select the code, ready to copy by hand.
      getSelection()?.selectAllChildren(pre);
      button.textContent = "Selected";
    }
    setTimeout(() => (button.textContent = "Copy"), 2000);
  });
  frame.append(pre, button);
}
