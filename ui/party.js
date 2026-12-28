"use strict";

const partyUi = (() => {
  let editingId = null;
  let manualMode = false;
  let pickerTimer = null;
  let highlighted = -1;
  let filteredContacts = [];
  const pendingContacts = new Set();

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
    visible("partyEmpty", !hasFriends);
    visible("partyHead", hasFriends);
    byId("partyHeading").title = `${activeCount} of ${members.length} selected`;
    visible("partyList", hasFriends);
    visible("partySwitches", hasFriends && Boolean(s.canAuto || s.autoInvite));

    visible("invitePartyBtn", hasFriends && Boolean(s.account && s.world) && !s.sending);
    visible("cancelInviteBtn", Boolean(s.sending));
    if (hasFriends && !s.sending) {
      const label = activeCount === 1 ? "Invite now" : "Invite party";
      control("invitePartyBtn", label, !s.canInvite);
      let hint = "";
      if (!s.account) hint = "Sign in to send invites";
      else if (!s.world) hint = "Join a world first";
      else if (!activeCount) hint = "Check a friend to invite";
      byId("invitePartyBtn").title = s.canInvite ? "" : hint;
    } else if (s.sending && s.inviteProgress) {
      text("cancelInviteBtn", `Cancel (${s.inviteProgress.current}/${s.inviteProgress.total})`);
    } else if (s.sending) {
      text("cancelInviteBtn", "Cancel");
    }

    const list = byId("partyList");
    reconcileRows(list, members, member => member.id, member => {
      const row = element("div", "roster-row");
      const check = element("input");
      check.type = "checkbox";
      check.id = "party-" + member.id;
      check.addEventListener("change", () => {
        send({ kind: "toggleFriend", id: member.id, active: check.checked });
      });
      const info = element("div", "roster-info");
      const name = element("button", "roster-name name-action");
      name.type = "button";
      name.setAttribute("aria-haspopup", "dialog");
      name.append(element("span", "clip"));
      name.addEventListener("click", () => openEdit(member.id));
      info.append(name, element("span", "roster-state"));
      const actions = element("div", "roster-actions");
      const invite = element("button", "sm", "Invite");
      invite.type = "button";
      invite.addEventListener("click", () => send({ kind: "invite", id: member.id }));
      const join = element("button", "sm");
      join.type = "button";
      actions.append(invite, join);
      row.append(check, info, actions);
      return row;
    }, (row, member) => {
      const [check, info, actions] = row.children;
      const [name, status] = info.children;
      const [invite, join] = actions.children;
      check.checked = Boolean(member.active);
      check.setAttribute("aria-label", `Include ${member.name}`);
      if (name.firstElementChild.textContent !== member.name) name.firstElementChild.textContent = member.name;
      labelButton(name, `Edit ${member.name}`);
      const label = statusText[member.status] || "";
      status.hidden = member.status === "inWorld" && Boolean(member.canInvite || member.joinLink || member.canAsk);
      info.title = [member.name, label].filter(Boolean).join(" · ");
      if (status.textContent !== label) status.textContent = label;
      status.className = "roster-state" + (statusClass[member.status] ? " " + statusClass[member.status] : "");
      invite.hidden = !member.canInvite || (s.canInvite && activeCount === 1 && member.active);
      invite.setAttribute("aria-label", `Invite ${member.name}`);
      join.hidden = !(member.joinLink || member.canAsk || member.asked);
      const direct = Boolean(member.joinLink);
      const title = direct ? "Join" : member.canAsk ? "Ask" : "Asked";
      if (join.textContent !== title) join.textContent = title;
      labelButton(join, direct ? `Join ${member.name}` : member.canAsk ? `Request an invite from ${member.name}` : "Invite requested");
      join.disabled = direct ? Boolean(s.opening) : !member.canAsk;
      join.onclick = () => send(direct ? { kind: "openInstance", link: member.joinLink } : { kind: "requestInvite", id: member.id });
    });

    const swAuto = byId("swAutoInvite");
    swAuto.checked = Boolean(s.autoInvite);
    swAuto.disabled = !s.canAuto && !s.autoInvite;
    swAuto.closest("label").title = swAuto.disabled ? "Sign in, start VRChat and check a friend" : "Until VRChat closes";
    byId("swOpenInvites").checked = Boolean(s.settings.openInvites);
    byId("swAutoAccept").checked = Boolean(s.settings.autoAcceptRequests);
  }

  function highlight(index, scroll = false) {
    const list = byId("directoryList");
    const input = byId("friendSearch");
    list.querySelector(".current")?.classList.remove("current");
    const row = list.children[index];
    highlighted = row ? index : -1;
    if (row) {
      row.classList.add("current");
      input.setAttribute("aria-activedescendant", row.id);
      list.setAttribute("aria-activedescendant", row.id);
      if (scroll) row.scrollIntoView({ block: "nearest" });
    } else {
      input.removeAttribute("aria-activedescendant");
      list.removeAttribute("aria-activedescendant");
    }
  }

  function renderPicker(s) {
    if (!byId("friendDialog").open || manualMode) return;
    const saved = new Set((s.settings?.friends || []).map(f => f.id));
    const search = byId("friendSearch");
    const query = search.value.trim().toLowerCase();
    const list = byId("directoryList");
    const selected = filteredContacts[highlighted]?.id;

    visible("pickerSignInBtn", !s.account);
    search.disabled = !s.account;
    byId("refreshFriendsBtn").disabled = !s.account || Boolean(s.directoryBusy);
    text("pickerError", s.directoryError || "");
    const loading = s.directoryBusy && !s.directoryLoaded;
    filteredContacts = !s.account || loading ? [] : (s.directory || []).filter(c => !query || c.name.toLowerCase().includes(query));
    const found = filteredContacts.length > 0;
    let status = "";
    if (!s.account) status = s.directoryError ? "" : "Sign in to search friends.";
    else if (loading) status = "Loading friends…";
    else if (!found && !s.directoryError) status = query ? "No matching friends." : "No friends found.";
    else if (saved.size >= 24) status = "Party full. Remove a friend to add another.";
    text("pickerStatus", status);
    visible("pickerStatus", Boolean(status));
    text("friendDlgTitle", saved.size ? `Add friends (${saved.size}/24)` : "Add friends");
    search.setAttribute("aria-expanded", String(found));
    list.setAttribute("aria-busy", String(Boolean(s.directoryBusy)));

    reconcileRows(list, filteredContacts, contact => contact.id, contact => {
      const row = element("div", "picker-row");
      row.id = "contact-" + contact.id;
      row.setAttribute("role", "option");
      const info = element("div", "roster-info");
      info.append(element("span", "clip"), element("span", "roster-state"));
      const action = element("span", "picker-action");
      action.append(glyph("plus"), element("span"));
      row.append(info, action);
      row.addEventListener("click", () => {
        const index = filteredContacts.findIndex(c => c.id === contact.id);
        if (index < 0) return;
        highlight(index);
        search.focus({ preventScroll: true });
        togglePickerContact(filteredContacts[index]);
      });
      return row;
    }, (row, contact) => {
      const [info, action] = row.children;
      const [name, presence] = info.children;
      const added = saved.has(contact.id);
      if (name.textContent !== contact.name) name.textContent = name.title = contact.name;
      const value = contact.presence === "inWorld" ? "In VRChat" : contact.presence === "web" ? "Online" : "Offline";
      if (presence.textContent !== value) {
        presence.textContent = value;
        presence.classList.toggle("in-world", contact.presence === "inWorld");
      }
      row.setAttribute("aria-disabled", String(!added && saved.size >= 24));
      if (row.getAttribute("aria-selected") === String(added)) return;
      row.setAttribute("aria-selected", String(added));
      row.title = added ? "Remove from party" : "Add to party";
      action.querySelector("use").setAttribute("href", added ? "#glyph-check" : "#glyph-plus");
      action.lastElementChild.textContent = added ? "Added" : "Add";
    });
    highlight(selected ? filteredContacts.findIndex(c => c.id === selected) : -1);
  }

  async function togglePickerContact(contact) {
    if (!contact || pendingContacts.has(contact.id)) return;
    const dialog = byId("friendDialog");
    const session = dialog.session;
    const saved = state.settings?.friends || [];
    const added = saved.some(f => f.id === contact.id);
    if (!added && saved.length >= 24) return;
    pendingContacts.add(contact.id);
    try {
      if (added && !await confirmAction(`Remove ${contact.name}?`, "They stay on your VRChat friends list.", "Remove")) return;
      if (!dialog.open || dialog.session !== session) return;
      const action = added
        ? { kind: "removeFriend", id: contact.id }
        : { kind: "addFriend", profile: contact.id, name: contact.name };
      await send(action, msg => {
        if (dialog.open && dialog.session === session) text("pickerError", msg);
      });
    } finally {
      pendingContacts.delete(contact.id);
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
      byId("directoryList").scrollTop = 0;
    });
    byId("friendSearch").addEventListener("keydown", e => {
      if (e.isComposing) return;
      const count = filteredContacts.length;
      if (count && (e.key === "ArrowDown" || e.key === "ArrowUp")) {
        e.preventDefault();
        const next = e.key === "ArrowDown" ? (highlighted + 1) % count : highlighted > 0 ? highlighted - 1 : count - 1;
        highlight(next, true);
      } else if (count && (e.key === "Enter" || (e.key === " " && highlighted >= 0))) {
        e.preventDefault();
        if (!e.repeat) togglePickerContact(filteredContacts[highlighted] || (count === 1 ? filteredContacts[0] : null));
      } else if (e.key === "Escape" && byId("friendSearch").value) {
        e.preventDefault();
        e.stopPropagation();
        byId("friendSearch").value = "";
        highlighted = -1;
        renderPicker(state);
        byId("directoryList").scrollTop = 0;
      }
    });
    formAction(byId("friendForm"), "friendFormError", fail => {
      const profile = byId("friendProfile").value.trim();
      const name = byId("friendName").value.trim();
      const action = editingId
        ? { kind: "editFriend", current: editingId, profile, name }
        : { kind: "addFriend", profile, name };
      return send(action, msg => fail(msg, byId("friendProfile")));
    });
    click("friendRemoveBtn", async () => {
      if (!editingId) return;
      const friend = (state.settings?.friends || []).find(f => f.id === editingId);
      const ok = await confirmAction(`Remove ${friend?.name || "friend"}?`, "They stay on your VRChat friends list.", "Remove");
      if (!ok) return;
      if (await send({ kind: "removeFriend", id: editingId }, msg => text("friendFormError", msg))) {
        closeDialog("friendDialog");
      }
    });
    byId("friendDialog").addEventListener("close", () => {
      if (byId("friendDialog").open || byId("friendDialog").suspended) return;
      byId("friendDialog").returnValue = "";
      stopPickerRefresh();
    });
  }

  return { init, renderRoster, renderPicker, openAdd };
})();
