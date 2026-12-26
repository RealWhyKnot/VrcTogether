"use strict";

let context = { epoch: 0, running: false, available: false, account: null };
let role;
let revision = 0;
let active = false;
let invite;
let number;
let pending;
let hasBoth = false;
let startQueue;
let stopping = false;
let editingAvatar;
let restoreDraft;
let statusTimer;
let copyTimer;
let deadlineTimer;
let sessionTimer;
let reconnectTimer;
let attempts = 0;
let paused = false;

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
  visible(prefix + "Pager", pages > 1);
  text(prefix + "Page", (page + 1) + " / " + pages);
  byId(prefix + "Prev").disabled = !page;
  byId(prefix + "Next").disabled = page + 1 >= pages;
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

function notifyUser(message, error = false) {
  clearTimeout(statusTimer);
  visible("message", !!message);
  byId("status").classList.toggle("error", error);
  text("status", message);
  if (message && !error) statusTimer = setTimeout(() => notifyUser(""), 4000);
}

function display(panel) {
  const sharing = role === "owner";
  const dialog = byId("pairing");
  const overlay = dialog.contains(byId(panel));
  clearTimeout(deadlineTimer);
  if (overlay) {
    visible("remaining", panel !== "waiting");
    visible("approve", panel === "confirm" && sharing);
    if (panel !== "confirm") visible("rememberOption", false);
    if (panel !== "waiting") countdown(panel === "invite" ? 300 : 120);
  }
  if (!overlay && dialog.open) {
    dialog.close();
    document.body.append(byId("message"));
  }
  for (const section of document.querySelectorAll("main > section, #pairing > section")) {
    section.hidden = section.id !== panel;
  }
  if (overlay && !dialog.open) {
    dialog.append(byId("message"));
    dialog.showModal();
  }
  text("title", !active ? "Avatar controls" : sharing ? "Sharing my avatar" : "Friend’s avatar");
  text("identity", sharing ? context.account || "VRChat" : "");
  sessionClock();
  visible("joinFriend", !active && panel === "expressions");
  visible("stop", active || (context.saved && !paused && context.ready));
  visible("forget", context.saved);
  text("stopLabel", context.saved ? "Pause" : sharing ? "Stop sharing" : "Disconnect");
  visible("tabs", active && hasBoth);
  byId("showExpressions").setAttribute("aria-pressed", String(panel === "expressions"));
  byId("showLibrary").setAttribute("aria-pressed", String(panel === "library"));
  if (panel === "library") library.loadNext();
}

function sessionClock() {
  const timed = active && !context.saved;
  visible("sessionLeft", timed);
  if (!timed) {
    clearTimeout(sessionTimer);
    sessionTimer = undefined;
    return;
  }
  if (sessionTimer !== undefined) return;
  const until = Date.now() + context.seconds * 1000;
  function showTime() {
    const ms = Math.max(0, until - Date.now());
    text("sessionLeft", ms >= 60_000 ? Math.ceil(ms / 60_000) + " min left" : "Less than a minute");
    if (ms > 60_000) sessionTimer = setTimeout(showTime, (ms - 1) % 60_000 + 51);
  }
  showTime();
}

function countdown(seconds) {
  const deadline = Date.now() + seconds * 1000;
  const label = seconds === 300 ? "Invite expires in " : "Time to approve ";
  function update() {
    const left = Math.max(0, Math.ceil((deadline - Date.now()) / 1000));
    text("remaining", label + Math.floor(left / 60) + ":" + String(left % 60).padStart(2, "0"));
    if (left) deadlineTimer = setTimeout(update, 1000);
    else byId("approve").disabled = byId("copyCode").disabled = true;
  }
  update();
}

function waiting(message) {
  text("pairTitle", role === "owner" ? "Share my avatar" : "Join a friend");
  text("duration", "");
  text("progress", message);
  display("waiting");
}

function configure() {
  byId("host").disabled = !context.available;
  text("oscHint", context.available ? "Choose what your friend can control." :
    context.running ? "In VRChat’s Action Menu, turn on OSC → Enabled." : "Start VRChat and enable OSC.");
}

function savedScreen() {
  const invalid = context.saved === "invalid";
  text("savedTitle", invalid ? "Can’t read saved access" : paused ? "Connection paused" :
    context.ready ? "Waiting for your friend" : "Waiting for VRChat");
  text("savedHint", invalid ? "Forget this connection and pair again." :
    paused ? "Reopen this window or start a new VRChat session." :
    !context.ready ? "Use the original VRChat account with OSC enabled." :
    attempts ? "Trying to reconnect…" : "Reconnecting automatically");
  text("accessTitle", invalid ? "Saved on this PC" : context.saved === "owner" ? "Friend access" : "Friend’s avatar");
  const access = context.access;
  text("savedScope", invalid ? "This link can’t reconnect." : access ?
    [access.toggles === 1 ? "1 saved toggle" : access.toggles + " saved toggles",
      access.avatars ? "Avatar switching on" : "Avatar switching off"].join("\n") :
    "Your friend chooses which controls to share.");
  visible("savedExpiry", !invalid);
  visible("resume", context.ready && !role);
  display("saved");
}

function clearSession() {
  clearTimeout(reconnectTimer);
  reconnectTimer = undefined;
  clearTimeout(copyTimer);
  role = invite = number = pending = startQueue = undefined;
  revision = 0;
  editingAvatar = restoreDraft = undefined;
  active = hasBoth = false;
  expressions.reset();
  library.reset();
  byId("autoJoin").checked = byId("remember").checked = false;
  byId("code").value = "";
  byId("join").disabled = true;
  text("digits", "");
  text("grant", "");
  notifyUser("");
  configure();
  if (context.saved) savedScreen();
  else display("welcome");
}

function resume() {
  if (!context.saved || !context.ready || role || stopping) return;
  paused = false;
  connect(context.saved);
}

function retrySaved() {
  if (!context.saved || !context.ready || paused) return;
  attempts++;
  savedScreen();
  reconnectTimer = setTimeout(resume, Math.min(30_000, 1000 * 2 ** Math.min(attempts, 5)));
}

function changed(next) {
  if (next.epoch < context.epoch) return;
  const signedIn = !context.account && next.account && next.available && next.launch === context.launch;
  const restart = signedIn && role === "owner" && !paused;
  const draft = restart && !active && editingAvatar && !byId("expressions").hidden ?
    { avatar: editingAvatar, selected: new Set(expressions.choices().selection) } : undefined;
  const ended = next.epoch !== context.epoch;
  const newGame = next.running && context.launch !== next.launch;
  const becameReady = !context.ready && next.ready;
  const signedOut = context.account && !next.account;
  context = next;
  configure();
  if (stopping) return;
  if (context.saved) {
    if (newGame) paused = false;
    else if (ended && (signedOut || (next.ready && !restart && !becameReady))) paused = true;
    if (ended || (!role && (newGame || becameReady || !next.ready || restart))) {
      clearSession();
      if (!paused && (newGame || becameReady || restart)) resume();
    }
  } else if (ended) {
    clearSession();
    if (draft) connect("owner", undefined, draft);
    else notifyUser("Avatar session ended.");
  }
}

function invoke(command) {
  return window.__TAURI__.core.invoke("avatar_controls", { epoch: context.epoch, command });
}

function report(error) {
  notifyUser(typeof error === "string" ? error : "Couldn’t reach VRC Together. Reopen this window.", true);
}

async function connect(nextRole, code, draft) {
  if (role || stopping) return;
  const remember = byId("autoJoin").checked;
  clearSession();
  role = nextRole;
  restoreDraft = draft;
  const queue = startQueue = [];
  if (context.saved) savedScreen();
  else waiting(code ? "Joining your friend…" : "Reading avatar toggles…");
  try {
    const next = await invoke(context.saved ? { kind: "resume" } : code ? { kind: "join", code, remember } : { kind: "host" });
    if (startQueue !== queue) return;
    context = next;
    startQueue = undefined;
    for (const data of queue) receive(data);
  } catch (error) {
    if (startQueue !== queue) return;
    clearSession();
    retrySaved();
    report(error);
  }
}

async function stop(join = false, forget = false) {
  if (stopping) return;
  stopping = true;
  clearTimeout(reconnectTimer);
  byId("stop").disabled = byId("forget").disabled = true;
  try {
    const next = await invoke({ kind: forget ? "forget" : "stop" });
    if (next.epoch >= context.epoch) context = next;
    paused = !!context.saved;
    attempts = 0;
    clearSession();
    if (join) byId("code").focus();
    if (forget) notifyUser("Friend forgotten. A new invite is required.");
  } catch (error) {
    if (forget) {
      paused = true;
      try {
        context = await invoke({ kind: "snapshot" });
      } catch {
        context.ready = false;
      }
      clearSession();
    }
    report(error);
  } finally {
    byId("stop").disabled = byId("forget").disabled = stopping = false;
  }
}

function finishChange() {
  pending = undefined;
  expressions.busy(false);
  library.busy(false);
}

async function send(action) {
  const epoch = context.epoch;
  const rev = revision;
  try {
    await invoke({ kind: "send", action });
  } catch (error) {
    if (!role || context.epoch !== epoch || revision !== rev) return;
    if (action.kind === "preview") return library.receive(action.slot, "");
    expressions.endBatch();
    finishChange();
    expressions.saving(false);
    byId("approve").disabled = false;
    report(error);
  }
}

function preview(slot) {
  send({ kind: "preview", slot, revision });
}

function change(action) {
  if (role !== "guest" || !active || pending) return;
  pending = action.kind;
  notifyUser("");
  expressions.busy(true);
  library.busy(true);
  send({ ...action, revision });
}

function feedback(result) {
  if (result !== "changing" && role === "guest") {
    finishChange();
    expressions.completed(result);
  }
  const notes = {
    wait: "Give VRChat a moment, then try again.",
    changing: "Changing avatar…",
    switched: context.saved ? "Avatar changed." : "Avatar changed. Toggle access has reset.",
    unchanged: "VRChat didn’t apply the change."
  };
  notifyUser(notes[result], result === "unchanged");
}

function confirmFriend(data) {
  clearTimeout(copyTimer);
  invite = undefined;
  number = data.number;
  text("digits", number.slice(0, 3) + " " + number.slice(3));
  text("checkHint", data.owner ? "Allow control only if your numbers match."
    : "Read these six digits aloud.");
  text("pairTitle", data.owner ? "Friend access" : "Waiting for approval");
  visible("rememberOption", data.owner && data.remember);
  byId("remember").checked = false;
  byId("remember").disabled = !data.remember;
  text("duration", data.owner ? data.remember ? "One hour" : "One hour · Reconnect unavailable" : "");
  if (!data.owner) text("grant", data.remember ? "Reconnect if your friend allows it." : "Access lasts up to one hour.");
  byId("approve").disabled = false;
  if (data.owner) {
    const { selection, avatars } = expressions.choices();
    const grants = [];
    if (selection.length) grants.push(selection.length + (selection.length === 1 ? " toggle" : " toggles"));
    if (avatars) grants.push("all owned avatars");
    text("grant", grants.join(" and "));
  }
  display("confirm");
  byId("cancel").focus({ preventScroll: true });
}

async function disconnected(data) {
  try {
    const next = await invoke({ kind: "status" });
    if (stopping || next.epoch !== context.epoch || data.epoch !== context.epoch) return;
    context = next;
  } catch {
    if (stopping || data.epoch !== context.epoch) return;
  }
  clearSession();
  if (context.saved && context.saved !== "invalid") retrySaved();
  else notifyUser(data.message || "Avatar session ended.", !!data.message);
}

function receive(data) {
  if (!role || stopping) return;
  if (startQueue) {
    startQueue.push(data);
    return;
  }
  if (data.epoch !== context.epoch) return;
  switch (data.kind) {
    case "remembered":
      context = { ...context, saved: role, ready: true };
      break;
    case "choose": {
      attempts = 0;
      number = undefined;
      text("digits", "");
      text("grant", "");
      const changedAvatar = active && !data.selected.length && data.avatars;
      active = data.live;
      revision = data.revision;
      if (restoreDraft && !data.live && restoreDraft.avatar === data.avatar) {
        data.selected = data.toggles.map(([name]) => name).filter(name => restoreDraft.selected.has(name));
      }
      editingAvatar = data.avatar;
      restoreDraft = undefined;
      expressions.open(data, true);
      display("expressions");
      if (changedAvatar) notifyUser("No toggles shared. Choose any you want to allow.");
      break;
    }
    case "loading":
      waiting(data.library ? "Loading owned avatars…" : "Creating invite…");
      break;
    case "invite":
      invite = data.code;
      byId("copyCode").disabled = false;
      text("pairTitle", "Waiting for your friend");
      text("grant", "Compare numbers when they join.");
      text("duration", "You decide when to allow control.");
      text("copyText", "Copy invite code");
      display("invite");
      break;
    case "confirm":
      confirmFriend(data);
      break;
    case "selection":
    case "control": {
      const wasBrowsing = !byId("library").hidden;
      active = true;
      attempts = 0;
      number = pending = undefined;
      text("digits", "");
      revision = data.revision;
      const keepLibrary = data.kind === "selection";
      const menu = keepLibrary ? data : data.menu;
      const hasAvatars = keepLibrary || menu.avatars.length > 0;
      hasBoth = hasAvatars && menu.toggles.length > 0;
      expressions.open(menu, false);
      library.open(menu, keepLibrary);
      display(hasAvatars && (!menu.toggles.length || wasBrowsing) ? "library" : "expressions");
      break;
    }
    case "feedback":
      feedback(data.result);
      break;
    case "values":
      expressions.values(data.values);
      break;
    case "image":
      if (data.revision === revision) library.receive(data.slot, data.jpeg);
      break;
    case "error":
      expressions.endBatch();
      expressions.saving(false);
      if (role === "guest") finishChange();
      notifyUser(data.message, true);
      break;
    case "end":
      disconnected(data);
      break;
  }
}

click("dismiss", () => notifyUser(""));
click("host", () => connect("owner"));
click("joinFriend", () => stop(true));
click("stop", () => stop());
click("resume", resume);
click("forget", () => stop(false, true));
byId("remember").addEventListener("change", () => {
  text("duration", byId("remember").checked ? "Until you forget this friend" : "One hour");
});
click("cancel", () => stop());
byId("pairing").addEventListener("cancel", event => {
  event.preventDefault();
  stop();
});
click("showExpressions", () => display("expressions"));
click("showLibrary", () => {
  expressions.endBatch();
  display("library");
});
click("signIn", async () => {
  try {
    await invoke({ kind: "signIn" });
  } catch (error) {
    report(error);
  }
});
click("scan", () => {
  expressions.saving(true);
  notifyUser("");
  send({ kind: "scan", ...expressions.choices(), revision });
});
click("share", () => {
  if (byId("share").disabled) return;
  expressions.saving(true);
  notifyUser("");
  send({ kind: "share", ...expressions.choices(), revision });
});
click("approve", () => {
  if (byId("approve").disabled || !number) return;
  byId("approve").disabled = true;
  send({ kind: "approve", number, remember: byId("remember").checked });
});
click("copyCode", async () => {
  if (!invite) return;
  const code = invite;
  try {
    await navigator.clipboard.writeText(code);
    if (invite !== code) return;
    text("copyText", "Copied");
    clearTimeout(copyTimer);
    copyTimer = setTimeout(() => text("copyText", "Copy invite code"), 1800);
  } catch {
    if (invite === code) notifyUser("Couldn’t copy the invite. Try again.", true);
  }
});
byId("code").addEventListener("input", event => {
  byId("join").disabled = !event.target.value.trim();
  event.target.removeAttribute("aria-invalid");
  notifyUser("");
});
byId("joinForm").addEventListener("submit", event => {
  event.preventDefault();
  const input = byId("code");
  const code = input.value.trim();
  if (!/^vt1-[A-Za-z0-9_-]{43}$/.test(code)) {
    input.setAttribute("aria-invalid", "true");
    input.focus();
    input.select();
    return notifyUser("Paste the complete invite from VRC Together.", true);
  }
  connect("guest", code);
});

async function start() {
  const { event } = window.__TAURI__;
  await event.listen("avatar-event", event => receive(event.payload));
  await event.listen("avatar-context", event => changed(event.payload));
  const next = await invoke({ kind: "snapshot" });
  if (next.epoch < context.epoch) return;
  context = next;
  if (next.saved) {
    clearSession();
    resume();
  } else if (next.available) connect("owner");
  else clearSession();
}
if (window.__TAURI__) start().catch(report);
