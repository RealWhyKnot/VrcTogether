"use strict";

function iconSvg(symbolId) {
  const ns = "http://www.w3.org/2000/svg";
  const svg = document.createElementNS(ns, "svg");
  svg.setAttribute("aria-hidden", "true");
  const use = document.createElementNS(ns, "use");
  use.setAttribute("href", "#" + symbolId);
  svg.appendChild(use);
  return svg;
}

function presenceText(next) {
  const here = next.presentNames || [];
  if (here.length === 1) return here[0] + " is here";
  if (here.length === 2 || here.length === 3) return here.join(", ") + " here";
  if (here.length > 3) return here.slice(0, 3).join(", ") + " +" + (here.length - 3) + " here";
  if (next.atHome) return "At shared home";
  if (next.running) return "In VRChat";
  return "Waiting for VRChat";
}

function statusMeta(status) {
  switch (status) {
    case "here": return { label: "Here", cls: "here" };
    case "sending": return { label: "Inviting…", cls: "" };
    case "queued": return { label: "Queued", cls: "" };
    case "invited": return { label: "Invited", cls: "" };
    case "offline": return { label: "Offline", cls: "" };
    case "failed": return { label: "Failed", cls: "error" };
    case "yourself": return { label: "Your profile", cls: "error" };
    default: return { label: "", cls: "" };
  }
}

function focusKey() {
  const el = document.activeElement;
  if (!el || !el.dataset || !el.dataset.focusKey) return null;
  return el.dataset.focusKey;
}

function restoreFocus(key) {
  if (!key || document.activeElement !== document.body) return;
  const target = document.querySelector(`[data-focus-key="${CSS.escape(key)}"]`);
  if (target && !target.disabled && !target.hidden) target.focus({ preventScroll: true });
}

function renderParty(next) {
  const list = byId("partyList");
  const members = next.party || [];
  const total = members.length;
  visible("partyEmpty", total === 0);
  visible("partyList", total > 0);
  visible("addFriend", total > 0 && total < MAX_PARTY);
  text("partyTitle", total > 1 ? `Party (${next.activeCount}/${total})` : "Party");
  const focused = focusKey();
  const scrollTop = list.scrollTop;
  const frag = document.createDocumentFragment();
  const showSingleInvite = total > 1;
  for (const m of members) {
    const li = document.createElement("li");
    li.className = "member" + (m.active ? "" : " inactive");
    li.dataset.id = m.id;

    const pick = document.createElement("label");
    pick.className = "pick";
    const toggle = document.createElement("input");
    toggle.type = "checkbox";
    toggle.className = "member-toggle";
    toggle.checked = m.active;
    toggle.disabled = busy.has("toggle:" + m.id);
    toggle.dataset.focusKey = "toggle:" + m.id;
    toggle.setAttribute("aria-label", `Include ${m.name} in party`);
    toggle.addEventListener("change", () => {
      act({ kind: "toggleFriend", id: m.id, active: toggle.checked }, "toggle:" + m.id, "error", toggle);
    });
    const name = document.createElement("span");
    name.className = "member-name clip";
    name.textContent = m.name;
    name.title = m.name;
    pick.append(toggle, name);
    li.appendChild(pick);

    const meta = statusMeta(m.status);
    if (meta.label) {
      const badge = document.createElement("span");
      badge.className = "member-status" + (meta.cls ? " " + meta.cls : "");
      badge.textContent = meta.label;
      li.appendChild(badge);
    }

    if (showSingleInvite) {
      const sendBtn = document.createElement("button");
      sendBtn.type = "button";
      sendBtn.className = "icon member-invite";
      sendBtn.title = "Invite " + m.name;
      sendBtn.setAttribute("aria-label", "Invite " + m.name);
      sendBtn.dataset.focusKey = "invite:" + m.id;
      sendBtn.disabled = !m.canInvite || busy.has("invite:" + m.id);
      sendBtn.appendChild(iconSvg("glyph-send"));
      sendBtn.addEventListener("click", () => {
        act({ kind: "invite", id: m.id }, "invite:" + m.id, "error", sendBtn);
      });
      li.appendChild(sendBtn);
    }

    const editBtn = document.createElement("button");
    editBtn.type = "button";
    editBtn.className = "icon edit member-edit";
    editBtn.title = "Edit " + m.name;
    editBtn.setAttribute("aria-label", "Edit " + m.name);
    editBtn.dataset.focusKey = "edit:" + m.id;
    editBtn.appendChild(iconSvg("glyph-edit"));
    editBtn.addEventListener("click", () => editFriend(m.id));
    li.appendChild(editBtn);

    frag.appendChild(li);
  }
  list.replaceChildren(frag);
  list.scrollTop = scrollTop;
  restoreFocus(focused);
}

function renderPicker(next) {
  const signedIn = !!next.account;
  const friends = next.settings.friends || [];
  const partyIds = new Set(friends.map(f => f.id));
  const atLimit = friends.length >= MAX_PARTY;
  visible("directorySection", signedIn);
  visible("refreshFriends", signedIn);
  visible("pickerSignIn", !signedIn);
  byId("refreshFriends").disabled = next.directoryBusy || busy.has("refreshFriends");
  byId("manualAdd").disabled = atLimit || busy.has("manualAdd");
  text("pickerLimit", `${friends.length} of ${MAX_PARTY} saved`);
  if (!signedIn) return;

  const list = byId("directoryList");
  const query = byId("friendSearch").value.trim().toLowerCase();
  const directory = next.directory || [];
  const filtered = query
    ? directory.filter(c => c.name.toLowerCase().includes(query))
    : directory;

  if (next.directoryError) {
    notice("directoryStatus", { text: next.directoryError, error: true });
  } else if (next.directoryBusy && !next.directoryLoaded) {
    notice("directoryStatus", { text: "Loading your VRChat friends…", error: false });
  } else if (next.directoryLoaded && directory.length === 0) {
    notice("directoryStatus", { text: "No VRChat friends found.", error: false });
  } else if (next.directoryLoaded && filtered.length === 0) {
    notice("directoryStatus", { text: "No matching friends.", error: false });
  } else {
    notice("directoryStatus", null);
  }

  visible("directoryList", filtered.length > 0);
  const focused = focusKey();
  const scrollTop = list.scrollTop;
  const frag = document.createDocumentFragment();
  for (const c of filtered) {
    const inParty = partyIds.has(c.id);
    const li = document.createElement("li");
    li.className = "dir-row";

    const name = document.createElement("span");
    name.className = "clip grow";
    name.textContent = c.name;
    name.title = c.name;

    const pres = document.createElement("span");
    pres.className = "dir-presence" + (c.presence === "inWorld" ? " in-world" : "");
    pres.textContent = c.presence === "inWorld" ? "In VRChat" : c.presence === "web" ? "Web" : "Offline";

    const btn = document.createElement("button");
    btn.type = "button";
    btn.className = "dir-action" + (inParty ? " added" : "");
    btn.textContent = inParty ? "Added" : "Add";
    btn.setAttribute("aria-pressed", inParty ? "true" : "false");
    btn.dataset.focusKey = "pick:" + c.id;
    const key = "pick:" + c.id;
    btn.disabled = busy.has(key) || (!inParty && atLimit);
    if (!inParty && atLimit) btn.title = "Party limit reached";
    btn.addEventListener("click", () => {
      const action = inParty
        ? { kind: "removeFriend", id: c.id }
        : { kind: "addFriend", profile: c.id, name: c.name };
      act(action, key, "pickerError", btn);
    });

    li.append(name, pres, btn);
    frag.appendChild(li);
  }
  list.replaceChildren(frag);
  list.scrollTop = scrollTop;
  restoreFocus(focused);
}
