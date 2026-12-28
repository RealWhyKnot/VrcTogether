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

function reconcileRows(container, values, key, create, update) {
  const previous = new Map(Array.from(container.children, row => [row.itemKey, row]));
  let cursor = container.firstElementChild;
  values.forEach((value, index) => {
    const id = key(value, index);
    const row = previous.get(id) || create(value, index);
    row.itemKey = id;
    previous.delete(id);
    update(row, value, index);
    if (row !== cursor) container.insertBefore(row, cursor);
    cursor = row.nextElementSibling;
  });
  while (cursor) {
    const next = cursor.nextElementSibling;
    cursor.remove();
    cursor = next;
  }
}

function arrowNavigation(container, selector, activate) {
  container.addEventListener("keydown", event => {
    if (!event.target.matches(selector) || event.altKey || event.ctrlKey || event.metaKey) return;
    const items = Array.from(container.querySelectorAll(selector)).filter(el => !el.hidden && !el.disabled);
    const current = items.indexOf(event.target);
    const keys = {
      ArrowRight: current + 1, ArrowLeft: current - 1, Home: 0, End: items.length - 1,
      ArrowDown: current + 1, ArrowUp: current - 1
    };
    if (current < 0 || !Object.hasOwn(keys, event.key)) return;
    event.preventDefault();
    const next = items[(keys[event.key] + items.length) % items.length];
    activate(next);
    next.focus();
  });
}

function formAction(form, errorId, run) {
  const dialog = form.closest("dialog");
  const submit = form.querySelector('[type="submit"]');
  const error = byId(errorId);
  form.addEventListener("submit", async event => {
    event.preventDefault();
    if (submit.disabled) return;
    const session = dialog.session;
    submit.disabled = true;
    submit.setAttribute("aria-busy", "true");
    error.textContent = "";
    const current = () => dialog.open && dialog.session === session;
    const fail = (message, field) => {
      if (!current()) return;
      error.textContent = message;
      if (field) {
        field.setAttribute("aria-invalid", "true");
        field.focus();
      }
    };
    try {
      const ok = await run(fail);
      if (ok && current()) closeDialog(dialog.id);
    } finally {
      if (dialog.session === session) {
        submit.disabled = false;
        submit.removeAttribute("aria-busy");
      }
    }
  });
  form.addEventListener("input", event => {
    event.target.removeAttribute("aria-invalid");
    error.textContent = "";
  });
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
  dialog.session = Symbol();
  for (const field of dialog.querySelectorAll('[aria-invalid]')) field.removeAttribute("aria-invalid");
  for (const submit of dialog.querySelectorAll('button[type="submit"][aria-busy]')) {
    submit.disabled = false;
    submit.removeAttribute("aria-busy");
  }
  dialog.__opener = document.activeElement instanceof HTMLElement ? document.activeElement : null;
  dialog.returnValue = "";
  dialog.showModal();
}

function closeDialog(id) {
  const dialog = byId(id);
  if (dialog?.suspended) {
    dialog.suspended = false;
    closeDialog("confirmDialog");
  }
  if (!dialog?.open) return;
  const opener = dialog.__opener;
  dialog.__opener = null;
  dialog.close();
  dialog.returnValue = "";
  if (opener?.isConnected && !document.querySelector("dialog[open]")) {
    opener.focus({ preventScroll: true });
  }
}
