"use strict";

const homesUi = (() => {
  let editingHomeLink = null;
  let pasted;
  let current;

  function renderWorldBar(s) {
    const last = s.recentRooms?.[0];
    const canRejoin = Boolean(last && (!s.world || !s.running));
    const title = s.world || (canRejoin ? last.name || "Last room" : "");
    const info = s.roomInfo;
    const people = s.presentNames || [];
    visible("worldBar", Boolean(title));
    text("worldName", title);
    byId("worldName").title = [title, info?.region, people.join(", ")].filter(Boolean).join(" · ");
    visible("roomInfo", Boolean(s.world && info?.capacity > 0));
    if (info?.capacity > 0) text("roomInfo", `${info.users}/${info.capacity}`);
    byId("roomInfo").title = info?.region || "";
    visible("rejoinBtn", canRejoin);
    byId("rejoinBtn").disabled = Boolean(s.opening);
    visible("copyWorldBtn", Boolean(s.worldLink && !s.atHome && !canRejoin));

    if (s.queueReady) {
      text("queueText", `Queue ready: ${s.queueReady.world}`);
      visible("queueBanner", true);
    } else {
      visible("queueBanner", false);
    }
  }

  function renderHomes(s, avatarCtx) {
    const enabled = Boolean(s.settings?.homeEnabled);
    visible("homesSection", enabled);
    if (!enabled) {
      expandHomes(false);
      return;
    }

    const active = s.settings.home || null;
    const saved = s.settings.homes?.length ? s.settings.homes : (active ? [active] : []);
    const hasHome = Boolean(active || saved.length);

    if (!hasHome) expandHomes(false);
    visible("homesEmpty", !hasHome);
    visible("addHomeBtn", hasHome);
    byId("addHomeBtn").disabled = saved.length >= 8;
    byId("addHomeBtn").title = saved.length >= 8 ? "All eight homes are in use" : "Add home";
    visible("activeHomeCard", Boolean(active));

    const canSync = Boolean(
      active && (avatarCtx?.links || []).some(l => l.live && l.syncHome)
    );
    visible("syncHomeBtn", canSync);

    if (active) {
      text("activeHomeName", active.name || "Shared home");
      const btn = byId("openHomeBtn");
      btn.disabled = Boolean(s.opening || s.atHome);
      btn.classList.toggle("primary", !s.canInvite && !s.sending && !btn.disabled);
      btn.querySelector("span").textContent = s.atHome ? "At home" : (s.running ? "Open home" : "Launch home");
      byId("swRedirectHome").checked = Boolean(s.settings.redirectHome);
    }

    const list = byId("homesList");
    const others = saved.filter(h => !active || h.link !== active.link);
    visible("homesList", others.length > 0);
    reconcileRows(list, others, home => home.link, home => {
      const row = element("div", "home-row");
      const actions = element("div", "roster-actions");
      const use = element("button", "ghost sm icon-btn");
      use.type = "button";
      use.append(glyph("pin"));
      use.addEventListener("click", async () => {
        if (await send({ kind: "selectHome", link: home.link })) {
          expandHomes(false);
          byId("manageHomesBtn").focus();
        }
      });
      const open = element("button", "sm", "Open");
      open.type = "button";
      open.addEventListener("click", () => send({ kind: "openInstance", link: home.link }));
      const edit = element("button", "ghost icon-btn sm");
      edit.type = "button";
      edit.append(glyph("edit"));
      edit.addEventListener("click", () => openEdit(state.settings.homes.find(h => h.link === home.link)));
      actions.append(open, use, edit);
      row.append(element("span", "home-row-name clip"), actions);
      return row;
    }, (row, home) => {
      const name = home.name || "Saved home";
      const [title, actions] = row.children;
      if (title.textContent !== name) title.textContent = title.title = name;
      const [open, use, edit] = actions.children;
      open.disabled = Boolean(s.opening);
      labelButton(open, `Open ${name}`);
      labelButton(use, `Set ${name} as active home`);
      labelButton(edit, `Edit ${name}`);
    });
  }

  function setHomeSource(useCurrent) {
    const link = byId("homeLinkInput");
    const name = byId("homeNameInput");
    if (byId("homeDialog").open) {
      const previous = link.readOnly ? current : pasted;
      previous.name = name.value;
      if (!link.readOnly) previous.link = link.value;
    }
    const draft = useCurrent ? current : pasted;
    byId("homeSrcCurrent").setAttribute("aria-pressed", String(useCurrent));
    byId("homeSrcLink").setAttribute("aria-pressed", String(!useCurrent));
    link.readOnly = useCurrent;
    visible("homeLinkField", !useCurrent);
    link.value = draft.link;
    name.value = draft.name;
    link.removeAttribute("aria-invalid");
    text("homeFormError", "");
    if (byId("homeDialog").open) (useCurrent ? name : link).focus();
  }

  function openHomeDialog(home) {
    editingHomeLink = home?.link || null;
    current = state.worldLink ? { link: formatLaunchHttps(state.worldLink), name: state.world || "" } : null;
    pasted = { link: formatLaunchHttps(home?.link), name: home?.name || "" };
    text("homeDlgTitle", home ? "Edit home" : state.settings?.home ? "Add home" : "Set home");
    visible("homeSourceRow", Boolean(current));
    visible("homeRemoveBtn", Boolean(home));
    visible("homeActivateRow", Boolean(!home && state.settings?.home));
    byId("homeActivateBox").checked = true;
    setHomeSource(Boolean(current && !home));
    showDialog("homeDialog");
    byId(home || current ? "homeNameInput" : "homeLinkInput").focus();
  }

  function openAdd() { openHomeDialog(null); }
  function openEdit(home) { if (home) openHomeDialog(home); }

  function expandHomes(expanded) {
    visible("savedHomes", expanded);
    byId("manageHomesBtn").setAttribute("aria-expanded", String(expanded));
  }

  function init() {
    click("manageHomesBtn", () => expandHomes(byId("savedHomes").hidden));
    click("addHomeBtn", openAdd);
    click("addFirstHomeBtn", openAdd);
    click("editActiveHomeBtn", () => openEdit(state.settings?.home));
    click("openHomeBtn", () => send({ kind: "openHome" }));
    click("syncHomeBtn", () => send({ kind: "syncHome", linkId: null }));
    click("rejoinBtn", () => {
      const target = state.recentRooms?.[0];
      if (target) send({ kind: "openInstance", link: target.link });
    });
    click("queueJoin", () => {
      if (state.queueReady) send({ kind: "openInstance", link: state.queueReady.link });
    });
    click("queueDismiss", () => send({ kind: "dismissQueue" }));
    copyLink(
      byId("copyWorldBtn"),
      () => formatLaunchHttps(state.worldLink),
      "Copied current world link",
      () => showFeedback("Couldn’t copy link.", true)
    );
    copyLink(
      byId("copyHomeBtn"),
      () => formatLaunchHttps(state.settings?.home?.link),
      "Copied home link",
      () => showFeedback("Couldn’t copy link.", true)
    );
    byId("swRedirectHome").addEventListener("change", e => {
      send({ kind: "switch", flag: "redirectHome", enabled: e.target.checked });
    });
    click("homeSrcCurrent", () => setHomeSource(true));
    click("homeSrcLink", () => setHomeSource(false));
    formAction(byId("homeForm"), "homeFormError", fail => {
      const link = byId("homeLinkInput").value.trim();
      const name = byId("homeNameInput").value.trim();
      const action = editingHomeLink
        ? { kind: "editHome", current: editingHomeLink, link, name }
        : { kind: "addHome", link, name, activate: byId("homeActivateBox").checked };
      return send(action, msg => fail(msg, byId("homeLinkField").hidden ? null : byId("homeLinkInput")));
    });
    click("homeRemoveBtn", async () => {
      if (!editingHomeLink) return;
      const name = state.settings.homes.find(home => home.link === editingHomeLink)?.name;
      const ok = await confirmAction("Remove saved home?", name || "This removes the home from your list.", "Remove");
      if (!ok) return;
      if (await send({ kind: "removeSavedHome", link: editingHomeLink }, msg => text("homeFormError", msg))) {
        closeDialog("homeDialog");
      }
    });
  }

  return { init, renderWorldBar, renderHomes, openAdd };
})();
