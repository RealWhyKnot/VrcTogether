"use strict";

const partyUi = (() => {
  let editingId = null;
  let manualMode = false;
  let pickerTimer = null;
  let highlighted = -1;
  let filteredContacts = [];

  const statusText = {
    here: "Here",
    inWorld: "In VRChat",
    online: "Online",
    traveling: "Traveling",
    queued: "Queued",
    sending: "Inviting…",
    invited: "Invited",
    offline: "Offline",
    failed: "Failed",
    yourself: "You",
    idle: ""
  };

  const statusClass = {
    here: "here",
    inWorld: "in-world",
    sending: "sending",
    invited: "invited",
    failed: "failed"
  };

  function stopPickerRefresh() {
    if (pickerTimer) {
      clearInterval(pickerTimer);
      pickerTimer = null;
    }
  }

  function startPickerRefresh() {
    stopPickerRefresh();
    pickerTimer = setInterval(() => {
      if (byId("friendDialog").open && !manualMode && state.account && !state.directoryBusy) {
        send({ kind: "loadFriends", refresh: true }).catch(() => {});
      }
    }, 45000);
  }

  function renderRoster(s) {
    const enabled = Boolean(s.settings?.partyEnabled);
    visible("partySection", enabled);
    if (!enabled) return;

    const members = s.party || [];
    const hasFriends = members.length > 0;
    const activeCount = s.activeCount || 0;
    text("partyCount", hasFriends ? `${activeCount}/${members.length}` : "");
    visible("partyEmpty", !hasFriends);
    visible("partyList", hasFriends);
    visible("partySwitches", hasFriends);
    visible("autoAcceptRow", Boolean(s.account));

    visible("invitePartyBtn", hasFriends && !s.sending);
    visible("cancelInviteBtn", Boolean(s.sending));
    if (hasFriends && !s.sending) {
      const label = activeCount === 1 ? "Invite now" : "Invite party";
      control("invitePartyBtn", label, !s.canInvite);
    } else if (s.sending && s.inviteProgress) {
      text("cancelInviteBtn", `Cancel (${s.inviteProgress.current}/${s.inviteProgress.total})`);
    } else if (s.sending) {
      text("cancelInviteBtn", "Cancel");
    }

    const list = byId("partyList");
    const existing = new Map([...list.children].map(el => [el.dataset.id, el]));
    const keep = new Set();

    for (const member of members) {
      keep.add(member.id);
      let row = existing.get(member.id);
      if (!row) {
        row = element("div", "roster-row");
        row.dataset.id = member.id;
        const check = element("input");
        check.type = "checkbox";
        check.addEventListener("change", () => {
          send({ kind: "toggleFriend", id: member.id, active: check.checked }).catch(() => {});
        });
        const info = element("div", "roster-info");
        const nameEl = element("span", "roster-name clip");
        const stateEl = element("span", "roster-state");
        info.append(nameEl, stateEl);
        const actions = element("div", "roster-actions");
        const actBtn = element("button", "sm");
        actBtn.type = "button";
        const editBtn = element("button", "ghost icon-btn sm");
        editBtn.type = "button";
        labelButton(editBtn, "Edit friend");
        editBtn.append(glyph("edit"));
        editBtn.addEventListener("click", () => openEdit(member.id));
        actions.append(actBtn, editBtn);
        row.append(check, info, actions);
        list.append(row);
      }

      const [check, info, actions] = row.children;
      const [nameEl, stateEl] = info.children;
      const [actBtn] = actions.children;
      check.checked = Boolean(member.active);
      check.setAttribute("aria-label", `Include ${member.name}`);
      if (nameEl.textContent !== member.name) {
        nameEl.textContent = member.name;
        nameEl.title = member.name;
      }
      const label = statusText[member.status] || "";
      stateEl.textContent = label;
      stateEl.className = "roster-state" + (statusClass[member.status] ? " " + statusClass[member.status] : "");

      if (member.canInvite) {
        actBtn.hidden = false;
        actBtn.disabled = false;
        actBtn.textContent = "Invite";
        actBtn.onclick = () => send({ kind: "invite", id: member.id }).catch(() => {});
      } else if (member.joinLink) {
        actBtn.hidden = false;
        actBtn.disabled = Boolean(s.opening);
        actBtn.textContent = "Join";
        actBtn.onclick = () => send({ kind: "openInstance", link: member.joinLink }).catch(() => {});
      } else if (member.canAsk) {
        actBtn.hidden = false;
        actBtn.disabled = false;
        actBtn.textContent = "Ask";
        actBtn.title = "Request invite";
        actBtn.onclick = () => send({ kind: "requestInvite", id: member.id }).catch(() => {});
      } else if (member.asked) {
        actBtn.hidden = false;
        actBtn.disabled = true;
        actBtn.textContent = "Asked";
        actBtn.onclick = null;
      } else {
        actBtn.hidden = true;
        actBtn.onclick = null;
      }
    }

    for (const [id, el] of existing) {
      if (!keep.has(id)) el.remove();
    }

    const swAuto = byId("swAutoInvite");
    swAuto.checked = Boolean(s.autoInvite);
    swAuto.disabled = !s.canAuto && !s.autoInvite;
    byId("swOpenInvites").checked = Boolean(s.settings.openInvites);
    byId("swAutoAccept").checked = Boolean(s.settings.autoAcceptRequests);
  }

  function renderPicker(s) {
    if (!byId("friendDialog").open || manualMode) return;
    const saved = new Set((s.settings?.friends || []).map(f => f.id));
    const query = byId("friendSearch").value.trim().toLowerCase();
    const list = byId("directoryList");

    visible("pickerSignInBtn", !s.account);
    byId("refreshFriendsBtn").disabled = !s.account || Boolean(s.directoryBusy);
    text("pickerError", s.directoryError || "");

    if (!s.account) {
      list.replaceChildren();
      const empty = element("div", "picker-row", "Sign in to search your VRChat friends, or add by link.");
      list.append(empty);
      filteredContacts = [];
      return;
    }
    if (s.directoryBusy && !s.directoryLoaded) {
      list.replaceChildren(element("div", "picker-row", "Loading friends…"));
      filteredContacts = [];
      return;
    }

    filteredContacts = (s.directory || []).filter(c => !query || c.name.toLowerCase().includes(query));
    if (!filteredContacts.length) {
      list.replaceChildren(element("div", "picker-row", query ? "No matching friends." : "No friends found."));
      highlighted = -1;
      return;
    }
    if (highlighted >= filteredContacts.length) highlighted = filteredContacts.length - 1;

    const nodes = filteredContacts.map((contact, idx) => {
      const row = element("div", "picker-row");
      row.id = `dir-opt-${idx}`;
      row.setAttribute("role", "option");
      row.setAttribute("aria-selected", String(idx === highlighted));
      const left = element("div", "roster-info");
      left.append(
        element("span", "clip", contact.name),
        element("span", "roster-state" + (contact.presence === "inWorld" ? " in-world" : ""),
          contact.presence === "inWorld" ? "In VRChat" : contact.presence === "web" ? "Online" : "Offline")
      );
      const added = saved.has(contact.id);
      const btn = element("button", added ? "sm" : "primary sm", added ? "Added" : "Add");
      btn.type = "button";
      btn.addEventListener("click", () => togglePickerContact(contact, added));
      row.append(left, btn);
      return row;
    });
    if (highlighted >= 0 && highlighted < filteredContacts.length) {
      list.setAttribute("aria-activedescendant", `dir-opt-${highlighted}`);
    } else {
      list.removeAttribute("aria-activedescendant");
    }
    list.replaceChildren(...nodes);
  }

  async function togglePickerContact(contact, added) {
    if (added) {
      const ok = await confirmAction(`Remove ${contact.name}?`, "They stay on your VRChat friends list.", "Remove");
      if (!ok) return;
      await send({ kind: "removeFriend", id: contact.id });
    } else {
      await send({ kind: "addFriend", profile: contact.id, name: contact.name });
    }
  }

  function openAdd() {
    editingId = null;
    manualMode = !state.account;
    text("friendDlgTitle", "Add friends");
    visible("pickerPane", !manualMode);
    visible("friendForm", manualMode);
    visible("friendBackBtn", Boolean(state.account));
    visible("friendRemoveBtn", false);
    byId("friendProfile").value = "";
    byId("friendName").value = "";
    text("friendFormError", "");
    byId("friendSearch").value = "";
    highlighted = -1;
    showDialog("friendDialog");
    if (state.account) {
      send({ kind: "loadFriends", refresh: false }).catch(() => {});
      renderPicker(state);
      startPickerRefresh();
      byId("friendSearch").focus();
    } else {
      byId("friendProfile").focus();
    }
  }

  function openEdit(id) {
    const friend = (state.settings?.friends || []).find(f => f.id === id);
    if (!friend) return;
    editingId = id;
    manualMode = true;
    text("friendDlgTitle", "Edit friend");
    visible("pickerPane", false);
    visible("friendForm", true);
    visible("friendBackBtn", false);
    visible("friendRemoveBtn", true);
    byId("friendProfile").value = friend.id;
    byId("friendName").value = friend.name || "";
    text("friendFormError", "");
    showDialog("friendDialog");
    byId("friendName").focus();
  }

  function init() {
    click("addFriendBtn", openAdd);
    click("addFirstFriendBtn", openAdd);
    click("invitePartyBtn", () => send({ kind: "invite", id: null }));
    click("cancelInviteBtn", () => send({ kind: "cancelInvite" }));
    byId("swAutoInvite").addEventListener("change", e => {
      send({ kind: "switch", flag: "autoInvite", enabled: e.target.checked });
    });
    byId("swOpenInvites").addEventListener("change", e => {
      send({ kind: "switch", flag: "openInvites", enabled: e.target.checked });
    });
    byId("swAutoAccept").addEventListener("change", e => {
      send({ kind: "switch", flag: "autoAcceptRequests", enabled: e.target.checked });
    });
    click("manualModeBtn", () => {
      manualMode = true;
      visible("pickerPane", false);
      visible("friendForm", true);
      visible("friendBackBtn", true);
      visible("friendRemoveBtn", false);
      text("friendFormError", "");
      byId("friendProfile").focus();
    });
    click("friendBackBtn", () => {
      manualMode = false;
      visible("pickerPane", true);
      visible("friendForm", false);
      renderPicker(state);
      byId("friendSearch").focus();
    });
    click("refreshFriendsBtn", () => send({ kind: "loadFriends", refresh: true }));
    click("pickerSignInBtn", () => {
      closeDialog("friendDialog");
      openLogin(() => openAdd());
    });
    byId("friendSearch").addEventListener("input", () => {
      highlighted = -1;
      renderPicker(state);
    });
    byId("friendSearch").addEventListener("keydown", e => {
      if (e.key === "ArrowDown" && filteredContacts.length) {
        e.preventDefault();
        highlighted = (highlighted + 1) % filteredContacts.length;
        renderPicker(state);
      } else if (e.key === "ArrowUp" && filteredContacts.length) {
        e.preventDefault();
        highlighted = (highlighted - 1 + filteredContacts.length) % filteredContacts.length;
        renderPicker(state);
      } else if (e.key === "Enter" && filteredContacts.length) {
        e.preventDefault();
        const pick = highlighted >= 0 ? filteredContacts[highlighted] : filteredContacts.length === 1 ? filteredContacts[0] : null;
        if (pick) {
          const added = (state.settings?.friends || []).some(f => f.id === pick.id);
          togglePickerContact(pick, added);
        }
      } else if (e.key === "Escape" && byId("friendSearch").value) {
        e.preventDefault();
        e.stopPropagation();
        byId("friendSearch").value = "";
        renderPicker(state);
      }
    });
    byId("friendForm").addEventListener("submit", async e => {
      e.preventDefault();
      const profile = byId("friendProfile").value.trim();
      const name = byId("friendName").value.trim();
      const action = editingId
        ? { kind: "editFriend", current: editingId, profile, name }
        : { kind: "addFriend", profile, name };
      const ok = await send(action, null, msg => text("friendFormError", msg));
      if (ok) closeDialog("friendDialog");
    });
    click("friendRemoveBtn", async () => {
      if (!editingId) return;
      const friend = (state.settings?.friends || []).find(f => f.id === editingId);
      const ok = await confirmAction(`Remove ${friend?.name || "friend"}?`, "They stay on your VRChat friends list.", "Remove");
      if (!ok) return;
      if (await send({ kind: "removeFriend", id: editingId }, null, msg => text("friendFormError", msg))) {
        closeDialog("friendDialog");
      }
    });
    byId("friendDialog").addEventListener("close", () => {
      byId("friendDialog").returnValue = "";
      stopPickerRefresh();
    });
  }

  return { init, renderRoster, renderPicker, openAdd };
})();
