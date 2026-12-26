"use strict";

const byId = id => document.getElementById(id);

function text(id, message) {
  const el = byId(id);
  const value = message || "";
  if (el.textContent !== value) el.textContent = value;
  if (el.classList.contains("clip")) el.title = value;
}

function visible(id, show) {
  byId(id).hidden = !show;
}

function click(id, fn) {
  byId(id).addEventListener("click", fn);
}

function labelButton(button, label) {
  button.title = label;
  button.setAttribute("aria-label", label);
}

let restoreCopy;

function copyLink(button, source, copied, error) {
  const label = button.title;
  const caption = button.querySelector("span");
  const original = caption?.textContent;
  const toggle = value => {
    button.toggleAttribute("data-copied", value);
    button.querySelector("use").setAttribute("href", value ? "#glyph-check" : "#glyph-copy");
    labelButton(button, value ? copied : label);
    if (caption) caption.textContent = value ? "Copied" : original;
  };
  button.addEventListener("click", async () => {
    if (button.hidden || button.disabled) return;
    try {
      const link = source();
      if (!link) return;
      await navigator.clipboard.writeText(link);
      if (!button.isConnected || source() !== link) return;
      restoreCopy?.();
      toggle(true);
      const timer = setTimeout(() => restoreCopy?.(), 1500);
      restoreCopy = () => {
        clearTimeout(timer);
        toggle(false);
        restoreCopy = undefined;
      };
    } catch {
      if (button.isConnected) error();
    }
  });
}
