"use strict";

function paginate(prefix, page, pages) {
  visible(prefix + "Pager", pages > 1);
  text(prefix + "Page", `${page + 1} / ${Math.max(1, pages)}`);
  byId(prefix + "Prev").disabled = page <= 0;
  byId(prefix + "Next").disabled = page + 1 >= pages;
}

const avatarPanels = (() => {
  const perWheel = 8;
  const perList = 64;
  let page = 0;

  function displayOscName(raw) {
    return raw.replace(/\\u([0-9a-fA-F]{4})/g, (_, hex) => String.fromCharCode(Number("0x" + hex)));
  }

  function filteredToggles(toggles) {
    const tokens = byId("toggleFilter").value.trim().toLowerCase().split(/\s+/).filter(Boolean);
    const items = [];
    toggles.forEach(([name, enabled], slot) => {
      const label = displayOscName(name);
      const haystack = tokens.length ? (name + " " + label + " " + label.replace(/[/_-]+/g, " ")).toLowerCase() : "";
      if (tokens.every(token => haystack.includes(token))) items.push({ name, label, enabled, slot });
    });
    return items;
  }

  function renderLooks(state) {
    const show = state.liveMode && Boolean(state.ownerDraft?.toggles.length || state.guestMenu?.toggles.length || state.guestMenu?.expressionMenu?.params?.length);
    visible("looksBar", show);
    if (!show) return;
    const hasLooks = state.looks.length > 0;
    const removing = hasLooks && !byId("doneLooksBtn").hidden;
    visible("looksMenuBtn", !removing);
    visible("doneLooksBtn", removing);
    visible("restoreLookBtn", state.canRestore);
    visible("editLooksBtn", hasLooks);
    visible("looksList", hasLooks);
    reconcileRows(byId("looksList"), state.looks, name => name, name => {
      const item = element("div");
      item.setAttribute("role", "listitem");
      const button = element("button", "look-apply sm");
      button.type = "button";
      button.append(element("span", "clip", name), glyph("x"));
      item.append(button);
      return item;
    }, (item, name, slot) => {
      const button = item.firstElementChild;
      button.lastElementChild.toggleAttribute("hidden", !removing);
      button.classList.toggle("danger", removing);
      labelButton(button, removing ? `Remove ${name}` : `Apply ${name}`);
      button.onclick = async () => {
        if (removing) {
          if (!await confirmAction("Remove look?", name, "Remove")) return;
          if (byId("looksList").children[slot] !== item || state.currentRev !== avatarsUi.revision()) return;
        }
        state.sendAction({ kind: removing ? "deleteLook" : "applyLook", slot, revision: state.currentRev });
      };
    });
  }

  function renderAccess(state) {
    const draft = state.ownerDraft;
    const osc = draft.osc || {};
    byId("allowAllToggles").checked = Boolean(draft.allToggles);
    byId("allowOwned").checked = Boolean(draft.avatars);
    byId("allowPublic").checked = Boolean(draft.public?.share);
    visible("allowPublicAddRow", Boolean(draft.public?.share));
    byId("allowPublicAdd").checked = Boolean(draft.public?.add);
    byId("allowHeight").checked = Boolean(osc.height);
    byId("allowChatbox").checked = Boolean(osc.chatbox);
    byId("allowMovement").checked = Boolean(osc.movement);
    byId("allowVoice").checked = Boolean(osc.voice);
    byId("allowCamera").checked = Boolean(osc.camera);
    const avatarsExprOn = Boolean(
      draft.allToggles && draft.avatars && draft.public?.share && draft.public?.add
    );
    byId("quickAvatarsExprBtn").setAttribute("aria-pressed", String(avatarsExprOn));
    const allOn = Boolean(
      avatarsExprOn
      && osc.height && osc.chatbox && osc.movement && osc.voice && osc.camera
    );
    text("toggleAllAccessBtn", allOn ? "Turn all off" : "Allow all");
    byId("pubAddCurrentBtn").disabled = !draft.avatar;
    reconcileRows(byId("pubList"), draft.items || [], item => item.id, item => {
      const row = element("div", "pub-row");
      const actions = element("div", "roster-actions");
      const copy = element("button", "ghost icon-btn sm");
      copy.type = "button";
      labelButton(copy, "Copy avatar link");
      copy.append(glyph("copy"));
      copyLink(copy, () => `https://vrchat.com/home/avatar/${item.id}`, "Copied avatar link");
      const remove = element("button", "ghost icon-btn sm");
      remove.type = "button";
      remove.append(glyph("x"));
      actions.append(copy, remove);
      row.append(element("span", "clip"), actions);
      return row;
    }, (row, item) => {
      const [name, actions] = row.children;
      if (name.textContent !== item.name) name.textContent = name.title = item.name;
      const remove = actions.lastElementChild;
      labelButton(remove, `Remove ${item.name}`);
      remove.onclick = () => state.sendAction({ kind: "removePublic", id: item.id, revision: state.currentRev });
    });
  }

  function renderScope(state, items, selected, filtered) {
    const draft = state.ownerDraft;
    const scope = byId("selectAllBox");
    scope.checked = items.length > 0 && items.every(item => selected.has(item.name));
    scope.indeterminate = !scope.checked && items.some(item => selected.has(item.name));
    scope.disabled = !items.length;
    text("selectAllLabel", (filtered ? "All matching" : "All toggles") + ` (${items.length})`);
    const canShare = selected.size
      || draft.allToggles
      || draft.avatars
      || draft.public?.share
      || oscControls.hasAny(draft.osc)
      || state.remembered;
    byId("ownerApplyBtn").disabled = state.applying || !canShare;
  }

  function makeRow(item, owner) {
    const row = element("label", "switch-row");
    const name = element("span", "clip", item.label);
    name.title = item.name;
    const input = element("input");
    input.type = "checkbox";
    if (!owner) input.setAttribute("role", "switch");
    row.append(name, input);
    return row;
  }

  function makeWedge(item) {
    if (!item) {
      const center = element("div", "wheel-center");
      center.setAttribute("aria-hidden", "true");
      center.append(element("span", "center-title"), element("span", "center-sub"));
      return center;
    }
    const button = element("button", "wedge");
    button.type = "button";
    button.setAttribute("role", "menuitemcheckbox");
    labelButton(button, item.label);
    const content = element("span", "wedge-content");
    const last = item.label.split("/").filter(Boolean).at(-1) || item.label;
    content.append(glyph("check"), element("span", "wedge-name", last));
    button.append(content);
    return button;
  }

  function renderFlat(state, nextPage = page) {
    const owner = state.ownerDraft;
    const guest = state.guestMenu;
    const toggles = (owner || guest).toggles;
    const items = filteredToggles(toggles);
    const filtered = Boolean(byId("toggleFilter").value.trim());
    const selected = new Set(owner?.selected);
    const pages = Math.ceil(items.length / perWheel);
    page = Math.max(0, Math.min(nextPage, pages - 1));
    paginate("toggle", page, pages);
    const first = page * perWheel;
    const start = Math.floor(first / perList) * perList;

    if (actionMenu.active()) actionMenu.reset();
    byId("expressions").dataset.vrcMenu = "false";
    visible("wheelCaption", false);
    visible("ownerScopeRow", Boolean(owner && items.length));
    visible("wheel", Boolean(items.length));
    visible("blankWheel", !items.length);
    text("noToggles", filtered ? "No matching controls" : owner ? "No toggles on this avatar" : "No controls shared");
    if (owner) renderScope(state, items, selected, filtered);

    const enabled = item => owner ? selected.has(item.name) : item.enabled;
    const change = (item, value) => {
      if (!owner) {
        state.sendAction({ kind: "set", slot: item.slot, enabled: value, revision: state.currentRev });
        return;
      }
      if (value) selected.add(item.name);
      else {
        selected.delete(item.name);
        owner.allToggles = false;
        byId("allowAllToggles").checked = false;
      }
      owner.selected = [...selected];
      renderFlat(state);
      if (owner.live) state.onLiveChange?.();
    };

    const list = byId("toggles");
    const key = item => item ? (owner ? "select:" : "control:") + item.name : "center";
    reconcileRows(list, items.slice(start, start + perList), key, item => makeRow(item, owner), (row, item) => {
      const input = row.lastElementChild;
      input.checked = enabled(item);
      input.onchange = () => change(item, input.checked);
    });
    const wheel = byId("wheel");
    wheel.setAttribute("role", "menu");
    wheel.classList.remove("vrc-wheel");
    const shown = items.slice(first, first + perWheel);
    const arc = 2 * Math.PI / Math.max(1, shown.length);
    wheel.classList.toggle("dense", shown.length >= 8);
    const focused = shown.findIndex(item => key(item) === document.activeElement.itemKey);
    reconcileRows(wheel, [...shown, null], key, makeWedge, (node, item, i) => {
      if (!item) {
        node.firstElementChild.textContent = owner ? "Shared" : "Expressions";
        node.lastElementChild.textContent = owner ? `${selected.size} / ${toggles.length}` : String(items.length);
        return;
      }
      node.tabIndex = Math.max(focused, 0) === i ? 0 : -1;
      const angle = i * arc;
      const [x, y] = actionPuppets.point(angle, 35);
      node.style.clipPath = shown.length > 1 ? actionPuppets.sector(angle, arc) : "";
      node.firstElementChild.style.left = x + "%";
      node.firstElementChild.style.top = y + "%";
      node.setAttribute("aria-checked", String(enabled(item)));
      node.onclick = () => change(item, !enabled(item));
    });
  }

  function renderExpressions(state, restart = false) {
    if (restart) page = 0;
    const menu = state.guestMenu?.expressionMenu;
    if (!menu?.items?.length) {
      renderFlat(state);
      return;
    }
    byId("expressions").dataset.vrcMenu = "true";
    byId("wheel").classList.add("vrc-wheel");
    visible("ownerScopeRow", false);
    actionMenu.open(menu, state.cachedIcons);
  }

  function step(state, offset) {
    if (actionMenu.active()) {
      if (offset < 0) actionMenu.prevPage();
      else actionMenu.nextPage();
      return;
    }
    renderFlat(state, page + offset);
    const list = byId("toggles");
    const target = list.children[(page * perWheel) % perList];
    if (target) list.scrollTop = target.getBoundingClientRect().top - list.getBoundingClientRect().top + list.scrollTop;
  }

  return { renderLooks, renderAccess, renderExpressions, renderFlat, filteredToggles, step };
})();
