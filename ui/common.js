"use strict";

const byId = id => document.getElementById(id);

function element(tag, className, value) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (value !== undefined && value !== null) node.textContent = String(value);
  return node;
}

function glyph(name) {
  const ns = "http://www.w3.org/2000/svg";
  const svg = document.createElementNS(ns, "svg");
  svg.setAttribute("aria-hidden", "true");
  const use = document.createElementNS(ns, "use");
  use.setAttribute("href", "#glyph-" + name);
  svg.append(use);
  return svg;
}

function text(id, message) {
  const el = byId(id);
  if (!el) return;
  const value = message || "";
  if (el.textContent !== value) el.textContent = value;
  if (el.classList.contains("clip")) el.title = value;
}

function visible(id, show) {
  const el = byId(id);
  if (el) el.hidden = !show;
}

function click(id, fn) {
  const el = byId(id);
  if (el) el.addEventListener("click", fn);
}

function labelButton(button, label) {
  button.title = label;
  button.setAttribute("aria-label", label);
}

function formatLaunchHttps(raw) {
  if (!raw) return "";
  try {
    const parsed = new URL(raw);
    const loc = parsed.searchParams.get("id") || "";
    const idx = loc.indexOf(":");
    if (idx <= 0) return raw;
    const worldId = loc.slice(0, idx);
    const instanceId = loc.slice(idx + 1);
    const shortName = parsed.searchParams.get("shortName");
    const out = new URL("https://vrchat.com/home/launch");
    out.searchParams.set("worldId", worldId);
    out.searchParams.set("instanceId", instanceId);
    if (shortName) out.searchParams.set("shortName", shortName);
    return out.toString();
  } catch {
    return raw;
  }
}

let restoreCopy;

function copyLink(button, source, copied, error) {
  const baseLabel = button.title || button.getAttribute("aria-label") || "Copy link";
  const caption = button.querySelector("span");
  const original = caption?.textContent;
  const toggle = value => {
    button.toggleAttribute("data-copied", value);
    const use = button.querySelector("use");
    if (use) use.setAttribute("href", value ? "#glyph-check" : "#glyph-copy");
    labelButton(button, value ? copied : baseLabel);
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
      if (button.isConnected) error?.();
    }
  });
}

function showDialog(id) {
  const dialog = byId(id);
  if (!dialog || dialog.open) return;
  dialog.__opener = document.activeElement instanceof HTMLElement ? document.activeElement : null;
  dialog.returnValue = "";
  dialog.showModal();
}

function closeDialog(id) {
  const dialog = byId(id);
  if (!dialog || !dialog.open) return;
  const opener = dialog.__opener;
  dialog.__opener = null;
  dialog.close();
  dialog.returnValue = "";
  if (opener?.isConnected && !document.querySelector("dialog[open]")) {
    opener.focus({ preventScroll: true });
  }
}
