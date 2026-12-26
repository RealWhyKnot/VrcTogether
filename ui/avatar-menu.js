"use strict";

function element(tag, className = "", value = "") {
  const el = document.createElement(tag);
  if (className) el.className = className;
  if (value) el.textContent = value;
  return el;
}

function glyph(name) {
  const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  const use = document.createElementNS(svg.namespaceURI, "use");
  use.setAttribute("href", "#glyph-" + name);
  svg.setAttribute("aria-hidden", "true");
  svg.append(use);
  return svg;
}

function paginate(prefix, page, pages) {
  const prev = byId(prefix + "Prev");
  const next = byId(prefix + "Next");
  const focused = document.activeElement;
  visible(prefix + "Pager", pages > 1);
  text(prefix + "Page", pages ? (page + 1) + " / " + pages : "");
  prev.disabled = !page;
  next.disabled = page + 1 >= pages;
  if (focused === next && next.disabled) prev.focus({ preventScroll: true });
  if (focused === prev && prev.disabled) next.focus({ preventScroll: true });
}

function bindPages(id, prefix) {
  const area = byId(id);
  let lastTurn = -Infinity;
  function turn(direction) {
    const button = byId(prefix + (direction > 0 ? "Next" : "Prev"));
    if (byId(prefix + "Pager").hidden || button.disabled) return;
    const focused = area.contains(document.activeElement);
    button.click();
    if (focused) {
      const next = area.querySelector('[role="radio"][aria-checked="true"]') || area.querySelector("button");
      next?.focus({ preventScroll: true });
    }
  }
  area.addEventListener("keydown", event => {
    if (event.altKey || event.metaKey || event.ctrlKey || event.shiftKey) return;
    if (event.key !== "PageDown" && event.key !== "PageUp") return;
    event.preventDefault();
    turn(event.key === "PageDown" ? 1 : -1);
  });
  area.addEventListener("wheel", event => {
    if (event.ctrlKey || event.shiftKey || !event.deltaY || byId(prefix + "Pager").hidden) return;
    event.preventDefault();
    const now = performance.now();
    if (now - lastTurn < 220) return;
    lastTurn = now;
    turn(event.deltaY);
  }, { passive: false });
}

bindPages("wheel", "toggle");
bindPages("grid", "avatar");
