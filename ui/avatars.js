"use strict";

const forgetPrompt = byId("forgetPrompt");
let context = { epoch: 0, running: false, available: false, account: null };
let role;
let revision = 0;
let active = false;
let invite;
let number;
let pending;
let paramQueue = [];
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
    text("cancel", sharing && editingAvatar ? "Cancel invite" : "Cancel");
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
  const editing = sharing && context.saved && paused;
  text("title", editing ? "Edit access" : !active ? "Avatar controls" : sharing ? "Sharing my avatar" : "Friend’s avatar");
  text("identity", sharing ? context.account || "VRChat" : "");
  sessionClock();
  visible("joinFriend", !context.saved && !active && panel === "expressions");
  visible("stop", editing || active || (context.saved && !paused && context.ready));
  visible("forget", context.saved);
  if (!context.saved && forgetPrompt.open) forgetPrompt.close();
  byId("stop").querySelector("use").setAttribute("href", editing ? "#glyph-arrow-left" : "#glyph-link-2-off");
  text("stopLabel", editing ? "Back" : context.saved ? "Pause" : sharing ? "Stop sharing" : "Disconnect");
  visible("tabs", active && !sharing && hasBoth);
  byId("showExpressions").setAttribute("aria-pressed", String(panel === "expressions"));
  byId("showLibrary").setAttribute("aria-pressed", String(panel === "library"));
  if (panel === "library") library.loadNext();
  if (panel === "expressions") expressions.loadIcons();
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
  const scope = invalid ? ["This link can’t reconnect."] : access ?
    [access.allToggles ? "All toggles on any avatar" : access.toggles === 1 ? "1 saved toggle" : access.toggles + " saved toggles",
      (access.owned || access.avatars) ? "Owned avatars on" : "Owned avatars off",
      access.public?.add ? "Can add public avatars" : access.public?.share ? "Public avatars on" : ""] :
    ["Your friend chooses which controls to share."];
  byId("savedScope").replaceChildren(...scope.filter(Boolean).map(value => element("li", "", value)));
  visible("savedExpiry", !invalid);
  visible("resume", context.ready && !role);
  visible("editAccess", paused && context.ready && !role && context.saved === "owner");
  display("saved");
}

function clearSession() {
  clearTimeout(reconnectTimer);
  reconnectTimer = undefined;
  clearTimeout(copyTimer);
  role = invite = number = pending = startQueue = undefined;
  paramQueue = [];
  revision = 0;
  editingAvatar = restoreDraft = undefined;
  active = hasBoth = false;
  expressions.reset();
  publicAvatars.reset();
  library.reset();
  byId("autoJoin").checked = byId("remember").checked = false;
  byId("code").value = "";
  byId("code").removeAttribute("aria-invalid");
  byId("join").disabled = true;
  text("digits", "");
  text("grant", "");
  text("avatarTabLabel", "Avatars");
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

function ownerDraft() {
  if (role !== "owner" || active || !editingAvatar || context.saved) return;
  const { selection, allToggles, avatars, public: access } = expressions.choices();
  return { avatar: editingAvatar, selected: new Set(selection), allToggles, avatars, access };
}

function changed(next) {
  if (next.epoch < context.epoch) return;
  const signedIn = !context.account && next.account && next.available && next.launch === context.launch;
  const restart = signedIn && role === "owner" && !paused;
  const draft = restart && !byId("expressions").hidden ? ownerDraft() : undefined;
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
    const next = await invoke(context.saved ? { kind: paused ? "edit" : "resume" } :
      code ? { kind: "join", code, remember } : { kind: "host" });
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

async function stop(reason) {
  if (stopping) return;
  const forget = reason === "forget";
  const join = reason === "join" || (reason === "cancel" && role === "guest");
  const draft = reason === "cancel" ? ownerDraft() : undefined;
  const before = context;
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
    return;
  } finally {
    byId("stop").disabled = byId("forget").disabled = stopping = false;
  }
  if (draft && !context.saved && context.available && context.launch === before.launch &&
      context.epoch === before.epoch + 1 && context.account === before.account) {
    connect("owner", undefined, draft);
  }
}

function finishChange() {
  pending = undefined;
  if (paramQueue.length && active && role === "guest") {
    const next = paramQueue.shift();
    return void change({ kind: "setParam", slot: next.slot, value: next.value });
  }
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
    if (action.kind === "menuIcon") return expressions.receiveIcon(action.slot, "");
    paramQueue = [];
    finishChange();
    expressions.saving(false);
    byId("approve").disabled = false;
    if (["addPublic", "removePublic"].includes(action.kind) &&
        publicAvatars.fail(typeof error === "string" ? error : "Couldn’t update the avatar list.")) return;
    report(error);
  }
}

function preview(slot) {
  send({ kind: "preview", slot, revision });
}

function requestMenuIcon(slot) {
  send({ kind: "menuIcon", slot, revision });
}

function sendParam(slot, value, isFloat, queueable = false) {
  if (role !== "guest" || !active) return;
  if (isFloat) return void send({ kind: "setParam", slot, value, revision });
  if (pending) {
    if (!queueable) return;
    if (paramQueue.length && paramQueue.at(-1).slot === slot) paramQueue[paramQueue.length - 1] = { slot, value };
    else if (paramQueue.length < 8) paramQueue.push({ slot, value });
    return;
  }
  change({ kind: "setParam", slot, value });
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
  }
  const notes = {
    wait: "Give VRChat a moment, then try again.",
    changing: "Changing avatar…",
    switched: context.saved ? "Avatar changed." : "Avatar changed. Toggle access has reset.",
    unchanged: "VRChat didn’t apply the change.",
    notPublic: "VRChat couldn’t find a public avatar at that link.",
    alreadyListed: "That avatar is already on the list.",
    listFull: "The public avatar list is full.",
    unavailable: "Couldn’t confirm the change with VRChat.",
    denied: "Public avatar access is off.",
    limited: "VRChat is busy. Try again later."
  };
  if (role === "guest" && publicAvatars.fail(notes[result] || "Couldn’t update the avatar list.")) return;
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
    const { selection, allToggles, avatars, public: access } = expressions.choices();
    const grants = [];
    if (allToggles) grants.push("All toggles on any avatar");
    else if (selection.length) grants.push(selection.length + (selection.length === 1 ? " toggle" : " toggles"));
    if (avatars) grants.push("Owned avatars");
    if (access.share) grants.push(access.add ? "Switch and add public avatars" : "Switch between listed public avatars");
    text("grant", grants.join("\n"));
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
  if (paused && context.saved === "owner") notifyUser(data.message || "Access saved.", !!data.message);
  else if (context.saved && context.saved !== "invalid") retrySaved();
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
      const changedAvatar = active && editingAvatar !== data.avatar && !data.selected.length && !data.allToggles;
      active = data.live;
      revision = data.revision;
      const restored = restoreDraft && !data.live && restoreDraft.avatar === data.avatar;
      if (restored) {
        data.allToggles = !!restoreDraft.allToggles;
        data.selected = data.allToggles ? data.toggles.map(([name]) => name) :
          data.toggles.map(([name]) => name).filter(name => restoreDraft.selected.has(name));
        data.avatars = restoreDraft.avatars && !!context.account;
        if (context.account) data.public = restoreDraft.access;
      }
      editingAvatar = data.avatar;
      restoreDraft = undefined;
      expressions.open(data, true);
      display("expressions");
      if (restored) byId("share").focus({ preventScroll: true });
      if (changedAvatar) notifyUser("No toggles shared. Choose any you want to allow.");
      break;
    }
    case "publicList":
      revision = data.revision;
      publicAvatars.update(data);
      break;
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
      paramQueue = [];
      text("digits", "");
      revision = data.revision;
      const keepLibrary = data.kind === "selection";
      const menu = keepLibrary ? data : data.menu;
      const hasMenu = !!(menu.expressionMenu && menu.expressionMenu.items?.length > 0) || (menu.toggles?.length > 0);
      const hasAvatars = keepLibrary || menu.avatars.length > 0 || menu.canAdd || !!menu.avatarsPending;
      publicAvatars.received(menu, keepLibrary);
      hasBoth = hasAvatars && hasMenu;
      if (!keepLibrary) text("avatarTabLabel", menu.avatars.length ? "Avatars (" + menu.avatars.length + ")" : "Avatars");
      expressions.open(menu, false);
      library.open(menu, keepLibrary);
      display(hasAvatars && (!hasMenu || wasBrowsing) ? "library" : "expressions");
      break;
    }
    case "feedback":
      feedback(data.result);
      break;
    case "values":
      expressions.values(data.values);
      break;
    case "paramValues":
      expressions.paramValues(data.values);
      break;
    case "image":
      if (data.revision === revision) library.receive(data.slot, data.jpeg);
      break;
    case "menuIcon":
      if (data.revision === revision) expressions.receiveIcon(data.slot, data.data);
      break;
    case "error":
      expressions.saving(false);
      paramQueue = [];
      if (role === "guest") finishChange();
      if (!publicAvatars.fail(data.message)) notifyUser(data.message, true);
      break;
    case "end":
      disconnected(data);
      break;
  }
}

click("dismiss", () => notifyUser(""));
click("host", () => connect("owner"));
click("joinFriend", () => stop("join"));
click("stop", () => stop());
click("resume", resume);
click("editAccess", () => {
  if (paused && context.ready && context.saved === "owner") connect("owner");
});
click("forget", () => {
  if (stopping || !context.saved || forgetPrompt.open) return;
  byId("forget").focus({ preventScroll: true });
  forgetPrompt.showModal();
});
click("keepFriend", () => forgetPrompt.close());
click("confirmForget", () => {
  if (!forgetPrompt.open || !context.saved) return;
  forgetPrompt.close();
  stop("forget");
});
byId("remember").addEventListener("change", () => {
  text("duration", byId("remember").checked ? "Until you forget this friend" : "One hour");
});
click("cancel", () => stop("cancel"));
byId("pairing").addEventListener("cancel", event => {
  event.preventDefault();
  stop("cancel");
});
click("showExpressions", () => display("expressions"));
click("showLibrary", () => display("library"));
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
  if (publicAvatars.needsAvatar()) return publicAvatars.open();
  if (expressions.endsSession()) return stop();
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
