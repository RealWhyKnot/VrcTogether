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
