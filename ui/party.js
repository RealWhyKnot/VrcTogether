"use strict";

const MAX_PARTY = 24;
const PICKER_REFRESH_MS = 45_000;
let pickerRefreshTimer;

function stopPickerRefresh() {
  clearInterval(pickerRefreshTimer);
  pickerRefreshTimer = undefined;
}

function startPickerRefresh() {
  stopPickerRefresh();
  pickerRefreshTimer = setInterval(() => {
    if (!byId("picker").open || !state.account || byId("directorySection").hidden) {
      if (!byId("picker").open) stopPickerRefresh();
      return;
    }
    if (state.directoryBusy || busy.has("refreshFriends") || state.directoryError) return;
    act({ kind: "loadFriends", refresh: true }, "refreshFriends", "pickerError");
  }, PICKER_REFRESH_MS);
}

function presenceText(next) {
  const here = next.presentNames;
  if (here.length === 1) return here[0] + " is here";
  if (here.length > 1) {
    const names = here.slice(0, 3).join(", ");
    return here.length > 3 ? `${names} +${here.length - 3} here` : names + " here";
  }
  if (next.atHome) return "At shared home";
  if (next.running) return "In VRChat";
  return "Waiting for VRChat";
}

const statuses = {
  idle: "",
  here: "Here",
  sending: "Inviting…",
  queued: "Queued",
  invited: "Invited",
  offline: "Offline",
  failed: "Failed",
  yourself: "You"
};

function updateRows(list, template, items, update) {
  const existing = new Map(Array.from(list.children, row => [row.dataset.id, row]));
  let position = list.firstElementChild;
  for (const item of items) {
    const row = existing.get(item.id) || byId(template).content.firstElementChild.cloneNode(true);
    existing.delete(item.id);
    row.dataset.id = item.id;
    update(row, item);
    if (position !== row) list.insertBefore(row, position);
    position = row.nextElementSibling;
  }
  for (const row of existing.values()) row.remove();
}

function memberRow(row, member) {
  const { id, name, status, active } = member;
  const toggle = row.querySelector(".member-toggle");
  toggle.checked = active;
  toggle.disabled = busy.has("toggle:" + id);
  toggle.setAttribute("aria-label", `Include ${name} in party`);
  const title = row.querySelector(".member-name");
  if (title.textContent !== name) title.textContent = title.title = name;

  const badge = row.querySelector(".member-status");
  row.dataset.status = status;
  if (badge.textContent !== statuses[status]) badge.textContent = statuses[status];
  const invite = row.querySelector(".member-invite");
  labelButton(invite, "Invite " + name);
  invite.disabled = !member.canInvite || busy.has("invite:" + id);
  labelButton(row.querySelector(".member-edit"), "Edit " + name);
}

function renderParty(next, loginLabel) {
  const members = next.party;
  const total = members.length;
  const hasFriends = total > 0;
  visible("partyEmpty", !hasFriends);
  visible("partyList", hasFriends);
  visible("partyOptions", hasFriends);
  visible("addFriend", hasFriends && total < MAX_PARTY);
  text("partyCount", total > 1 ? ` (${next.activeCount}/${total})` : "");
  byId("partyTitle").title = `${next.activeCount} of ${total} selected`;
  updateRows(byId("partyList"), "memberRow", members, memberRow);

  let hint = "Until VRChat closes";
  if (!next.account) hint = "Sign in to send invites";
  else if (next.activeCount === 0) hint = "Check a friend to invite them";
  else if (!next.running) hint = "Start VRChat to invite friends";
  text("autoHint", hint);
  if (!hasFriends) {
    control("invite", "Add friends");
  } else if (next.sending) {
    const progress = next.inviteProgress;
    control("invite", progress ? `Cancel (${progress.current}/${progress.total})` : "Sending…", !progress);
  } else if (!next.account) {
    control("invite", next.authBusy ? loginLabel : "Sign in to invite", next.authBusy);
  } else {
    control("invite", next.activeCount === 1 ? "Invite now" : "Invite party", !next.canInvite);
  }
  const button = byId("invite");
  if (!next.account || !hasFriends || next.sending) button.title = button.textContent;
  else if (!next.canAuto) button.title = hint;
  else if (!next.worldLink) button.title = "Join a world to send invites";
  else if (next.activeCount === next.presentNames.length) button.title = "Everyone selected is here";
  else if (!next.canInvite) button.title = "Invites temporarily unavailable";
  else {
    const targets = members.filter(m => m.canInvite);
    const rest = targets.length > 3 ? ` +${targets.length - 3}` : "";
    button.title = "Invite " + targets.slice(0, 3).map(m => m.name).join(", ") + rest;
  }
}

function showDirectory(show) {
  const signedIn = !!state.account;
  const directory = signedIn && show;
  visible("directorySection", directory);
  visible("manualToggle", directory);
  visible("pickerBack", signedIn && !directory);
  visible("pickerSignIn", !signedIn);
  visible("manualForm", !directory);
  visible("manualAdd", !directory);
  visible("pickerLimit", directory || state.party.length >= MAX_PARTY);
  text("pickerDone", directory ? "Done" : "Cancel");
  text("pickerTitle", signedIn && !directory ? "Add by profile" : "Add to party");
}

function clearManualEntry() {
  fieldValue("manualValue", "");
  fieldValue("manualName", "");
  text("manualError", "");
}

function openPicker(resume = false) {
  if (byId("picker").open) return;
  if (!resume) {
    clearManualEntry();
    byId("friendSearch").value = "";
  }
  text("pickerError", "");
  showDirectory(!!state.account);
  renderPicker(state);
  showDialog("picker");
  if (state.account) {
    byId("friendSearch").focus();
    act({ kind: "loadFriends", refresh: false }, "refreshFriends", "pickerError");
    startPickerRefresh();
  } else {
    byId("manualValue").focus();
  }
}

function friendRow(row, contact) {
  row.id = "friend-" + contact.id;
  const name = row.querySelector(".clip");
  if (name.textContent !== contact.name) {
    name.textContent = name.title = contact.name;
    row.removeAttribute("aria-selected");
  }
  const status = row.querySelector(".dir-presence");
  row.dataset.presence = contact.presence;
  status.textContent = contact.presence === "inWorld" ? "In VRChat" : contact.presence === "web" ? "Web" : "Offline";
}

function selectResult(row, scroll = true) {
  const list = byId("directoryList");
  const previous = list.getAttribute("aria-activedescendant");
  if (previous !== (row?.id || null)) {
    if (previous) byId(previous)?.removeAttribute("data-current");
    if (row) {
      row.dataset.current = "";
      list.setAttribute("aria-activedescendant", row.id);
    } else list.removeAttribute("aria-activedescendant");
  }
  if (row && scroll) row.scrollIntoView({ block: "nearest" });
}

function updateSelection(row, contact, added, disabled) {
  const selected = String(added);
  if (row.getAttribute("aria-selected") !== selected) {
    row.setAttribute("aria-selected", selected);
    row.querySelector("use").setAttribute("href", added ? "#glyph-check" : "#glyph-plus");
    row.querySelector(".dir-action span").textContent = added ? "Added" : "Add";
    row.title = added ? `Remove ${contact.name} from party` : `Add ${contact.name} to party`;
  }
  if (row.getAttribute("aria-disabled") !== String(disabled)) row.setAttribute("aria-disabled", String(disabled));
}

function renderPicker(next, previous) {
  const list = byId("directoryList");
  const ids = new Set(next.settings.friends.map(f => f.id));
  const atLimit = ids.size >= MAX_PARTY;
  const showResults = byId("manualForm").hidden;
  showDirectory(showResults);
  byId("manualAdd").disabled = atLimit || busy.has("manualAdd");
  text("pickerLimit", atLimit ? `Party full (${MAX_PARTY})` : `${ids.size} of ${MAX_PARTY} saved`);
  if (!next.account) {
    text("pickerError", next.directoryError);
    if (showResults) byId("pickerLogin").focus();
    return;
  }

  const directory = next.directory;
  const changed = list.childElementCount !== directory.length || !previous || directory.some((c, i) => {
    const old = previous.directory[i];
    return old?.id !== c.id || old.name !== c.name || old.presence !== c.presence;
  });
  if (changed) updateRows(list, "friendRow", directory, friendRow);

  const refreshing = next.directoryBusy || busy.has("refreshFriends");
  const refresh = byId("refreshFriends");
  const retry = !!next.directoryError && !refreshing;
  refresh.disabled = refreshing;
  refresh.classList.toggle("icon", !retry);
  visible("retryLabel", retry);
  labelButton(refresh, retry ? "Retry loading friends" : "Refresh VRChat friends");
  list.setAttribute("aria-busy", String(refreshing));
  const query = byId("friendSearch").value.trim().toLowerCase();
  let first;
  let active;
  for (let i = 0; i < directory.length; i++) {
    const contact = directory[i];
    const row = list.children[i];
    const match = !query || contact.name.toLowerCase().includes(query);
    if (row.hidden === match) row.hidden = !match;
    if (!match) continue;
    const added = ids.has(contact.id);
    updateSelection(row, contact, added, busy.has("pick:" + contact.id) || (!added && atLimit));
    first ??= row;
    if (row.hasAttribute("data-current")) active = row;
  }
  selectResult(active || first, false);
  let message;
  if (refreshing) message = { text: directory.length ? "Refreshing friends…" : "Loading friends…" };
  else if (next.directoryError) message = { text: next.directoryError, error: true };
  else if (!next.directoryLoaded) message = { text: "Loading friends…" };
  else if (!first) message = { text: query ? "No matching friends." : "No VRChat friends found." };
  notice("directoryStatus", message);
  visible("directoryList", !!first);
}

function chooseResult(row) {
  if (!row || row.getAttribute("aria-disabled") === "true") return;
  const id = row.dataset.id;
  const contact = state.directory.find(c => c.id === id);
  if (!contact || busy.has("pick:" + id)) return;
  selectResult(row);
  if (state.settings.friends.some(f => f.id === id)) {
    const list = byId("directoryList");
    const scroll = list.scrollTop;
    byId("picker").close();
    confirmRemoval(id, () => {
      renderPicker(state);
      showDialog("picker");
      if (state.account) startPickerRefresh();
      if (state.account && !list.hidden) {
        list.focus({ preventScroll: true });
        list.scrollTop = scroll;
      }
    });
  } else {
    act({ kind: "addFriend", profile: id, name: contact.name }, "pick:" + id, "pickerError");
  }
}

function pickerKeys(event) {
  if (event.isComposing || event.altKey || event.ctrlKey || event.metaKey) return;
  const list = byId("directoryList");
  const search = byId("friendSearch");
  const fromSearch = event.target === search;
  if (list.hidden || (!fromSearch && event.target !== list)) return;
  const key = event.key;
  if (fromSearch && !["ArrowUp", "ArrowDown", "Enter"].includes(key)) return;
  const rows = Array.from(list.querySelectorAll("li:not([hidden])"));
  const active = byId(list.getAttribute("aria-activedescendant"));
  if (key === "Enter" || key === " ") {
    event.preventDefault();
    if (event.repeat) return;
    if (!fromSearch) chooseResult(active);
    else if (search.value.trim() && rows.length === 1 && active?.getAttribute("aria-selected") === "false") chooseResult(active);
    else {
      list.focus({ preventScroll: true });
      selectResult(active);
    }
    return;
  }
  const index = rows.indexOf(active);
  if (index === 0 && !fromSearch && key === "ArrowUp") {
    event.preventDefault();
    search.focus();
    return;
  }
  const last = rows.length - 1;
  const page = Math.max(1, Math.floor(list.clientHeight / rows[0].offsetHeight));
  const destination = {
    ArrowDown: fromSearch ? 0 : index + 1, ArrowUp: fromSearch ? last : index - 1,
    Home: 0, End: last, PageUp: index - page, PageDown: index + page
  };
  if (!Object.hasOwn(destination, key)) return;
  event.preventDefault();
  list.focus({ preventScroll: true });
  selectResult(rows[Math.min(last, Math.max(0, destination[key]))]);
}

function backToDirectory() {
  if (!state.account || byId("manualForm").hidden) return false;
  showDirectory(true);
  byId("friendSearch").focus();
  return true;
}

function setupParty() {
  click("addFriend", () => openPicker());
  click("invite", () => {
    if (!state.party.length) openPicker();
    else if (state.sending && state.inviteProgress) act({ kind: "cancelInvite" }, "invite");
    else if (!state.account) login();
    else act({ kind: "invite", id: null }, "invite");
  });
  byId("partyList").addEventListener("change", event => {
    const toggle = event.target;
    const id = toggle.closest("li").dataset.id;
    act({ kind: "toggleFriend", id, active: toggle.checked }, "toggle:" + id, "error", toggle);
  });
  byId("partyList").addEventListener("click", event => {
    const button = event.target.closest("button");
    if (!button) return;
    const id = button.closest("li").dataset.id;
    if (button.matches(".member-edit")) editFriend(id);
    else act({ kind: "invite", id }, "invite:" + id, "error", button);
  });
  click("manualToggle", () => {
    showDirectory(false);
    byId("manualValue").focus();
  });
  click("pickerBack", backToDirectory);
  click("pickerDone", () => byId("picker").close());
  byId("picker").addEventListener("close", stopPickerRefresh);
  byId("picker").addEventListener("cancel", event => {
    if (backToDirectory()) event.preventDefault();
  });
  click("pickerLogin", () => {
    byId("picker").close();
    login(() => openPicker(true));
  });
  click("refreshFriends", () => act({ kind: "loadFriends", refresh: true }, "refreshFriends", "pickerError"));
  byId("friendSearch").addEventListener("input", () => {
    selectResult(null);
    renderPicker(state, state);
    byId("directoryList").scrollTop = 0;
  });
  byId("directorySection").addEventListener("keydown", pickerKeys);
  byId("directoryList").addEventListener("click", event => {
    if (event.detail < 2) chooseResult(event.target.closest("li"));
  });
  byId("manualForm").addEventListener("submit", async event => {
    event.preventDefault();
    if (busy.has("manualAdd")) return;
    const input = byId("manualValue");
    const profile = input.value.trim();
    if (!profile) return invalid(input, "manualError", "Paste a VRChat profile link or user ID.");
    const name = byId("manualName").value.trim();
    const ok = await act({ kind: "addFriend", profile, name }, "manualAdd", "manualError");
    if (ok === null || byId("manualForm").hidden) return;
    if (!ok) return invalid(input);
    clearManualEntry();
    if (!backToDirectory()) byId("picker").close();
  });
}
