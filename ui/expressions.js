"use strict";

const expressions = (() => {
  const perPage = 8;
  let toggles = [];
  let selected = new Set();
  let shared = new Set();
  let owner = false;
  let live = false;
  let sharedAllToggles = false;
  let sharedAvatars = false;
  let sharedPublic;
  let prefix = "";
  let page = 0;
  let entries = [];
  let pageItems = [];
  let pending = false;
  let sending = false;
  let scope = [];
  let batch;
  let nextChange = 0;
  const icons = [
    [/glasses|goggles|shades/, "glasses"],
    [/crown|hat|cap\b|headdress/, "crown"],
    [/\bears?\b|tail|paw|\bcat\b|puppy/, "dog"],
    [/wing|feather/, "feather"],
    [/shoe|foot|boot|feet|sock/, "footprints"],
    [/heart|love/, "heart"],
    [/headphone|headset/, "headphones"],
    [/audio|sound|music/, "music"],
    [/glow|light|brightness/, "sun"],
    [/fire|flame/, "flame"],
    [/spark|particle|magic|effect/, "sparkles"],
    [/eye|blink|wink/, "eye"],
    [/smil|face|mouth|laugh|expression|blush/, "smile"],
    [/color|colour|hue|tint|dye/, "palette"],
    [/hand|gesture|finger|glove/, "hand"],
    [/coat|shirt|top\b|jacket|pants|shorts|dress|outfit|cloth|hood|skirt|sweater/, "shirt"]
  ];

  function choices() {
    return {
      selection: [...selected],
      allToggles: byId("allowAllToggles").checked,
      avatars: byId("allowAvatars").checked,
      public: publicAvatars.choices()
    };
  }

  function canApply() {
    const allToggles = byId("allowAllToggles").checked;
    const avatars = byId("allowAvatars").checked;
    const access = publicAvatars.choices();
    if (!live && !context.saved) return avatars || access.share || selected.size > 0;
    return sharedAllToggles !== allToggles || sharedPublic.share !== access.share ||
      sharedPublic.add !== access.add || sharedAvatars !== avatars || shared.size !== selected.size ||
      [...shared].some(name => !selected.has(name));
  }

  function endsSession() {
    return owner && live && !context.saved &&
      !selected.size && !byId("allowAvatars").checked && !publicAvatars.choices().share;
  }

  function bulkControls() {
    if (owner) {
      const count = scope.length === toggles.length ? selected.size :
        scope.reduce((total, slot) => total + Number(selected.has(toggles[slot][0])), 0);
      byId("all").checked = count > 0 && count === scope.length;
      byId("all").indeterminate = count > 0 && count < scope.length;
      byId("all").disabled = pending || !scope.length;
    }
    const group = !owner && scope.length > 1;
    visible("bulk", group);
    byId("toggleFilter").disabled = !!batch;
    byId("up").disabled = !!batch;
    if (!group) return;
    const area = byId("toggleFilter").value.trim() ? " matches" : prefix ? " in folder" : " shared";
    text("bulkScope", batch ? batch.index + " / " + batch.slots.length + " changed" : scope.length + area);
    visible("cancelBatch", batch);
    visible("allOn", !batch);
    visible("allOff", !batch);
    byId("allOn").disabled = sending || !!batch || scope.every(slot => toggles[slot][1]);
    byId("allOff").disabled = sending || !!batch || scope.every(slot => !toggles[slot][1]);
  }

  function endBatch() {
    if (!batch) return;
    clearTimeout(batch.timer);
    batch = undefined;
    updateControls();
  }

  function sendNext() {
    const work = batch;
    if (!work) return;
    while (work.index < work.slots.length && toggles[work.slots[work.index]][1] === work.enabled) work.index++;
    if (work.index === work.slots.length) return endBatch();
    updateControls();
    work.timer = setTimeout(() => {
      if (batch !== work) return;
      change({ kind: "set", slot: work.slots[work.index], enabled: work.enabled });
    }, Math.max(0, nextChange - performance.now()));
  }

  function startBatch(enabled) {
    if (owner || pending || sending || batch || scope.length < 2) return;
    const slots = scope.filter(slot => toggles[slot][1] !== enabled);
    if (!slots.length) return;
    batch = { slots, index: 0, enabled };
    sendNext();
    byId("cancelBatch").focus({ preventScroll: true });
  }

  function updateControls() {
    bulkControls();
    const count = toggles.length;
    text("toggleCount", owner ? selected.size + " of " + count :
      count ? toggles.reduce((sum, [, on]) => sum + Number(on), 0) + " on" : "");
    byId("allowAllToggles").disabled = pending;
    byId("allowAvatars").disabled = pending || (!sharedAvatars && !context.account);
    if (owner) publicAvatars.controls(pending);
    const editingList = owner && publicAvatars.busy();
    byId("scan").disabled = pending || editingList;
    const end = endsSession();
    const add = owner && publicAvatars.needsAvatar();
    byId("share").querySelector("use").setAttribute("href", add ? "#glyph-plus" : end ? "#glyph-link-2-off" : "#glyph-link-2");
    text("shareText", add ? "Add a public avatar" : end ? "Stop sharing" : pending && !sharedAvatars && byId("allowAvatars").checked ?
      "Loading avatars…" : live ? "Apply changes" : context.saved ? "Save changes" : "Create invite");
    byId("share").disabled = pending || (editingList && (!live || add)) || (!add && !canApply());
    for (const item of pageItems) {
      if (item.folder) {
        item.wedge.disabled = item.row.disabled = !!batch;
        continue;
      }
      const [name, value] = toggles[item.slot];
      const checked = owner ? selected.has(name) : value;
      item.wedge.setAttribute("aria-checked", String(checked));
      item.wedge.setAttribute("aria-disabled", String(pending || sending || !!batch));
      item.input.checked = checked;
      item.input.disabled = pending || !!batch;
      item.input.setAttribute("aria-disabled", String(pending || sending || !!batch));
      item.badge.hidden = !checked;
      if (!owner) item.state.textContent = value ? "On" : "Off";
      item.row.classList.toggle("on", checked);
    }
  }

  function toggle(slot) {
    const [name, value] = toggles[slot];
    if (pending || sending || batch) return updateControls();
    if (owner) {
      if (selected.has(name)) {
        selected.delete(name);
        byId("allowAllToggles").checked = false;
      } else {
        selected.add(name);
      }
      updateControls();
    } else {
      change({ kind: "set", slot, enabled: !value });
    }
  }

  function words(text) {
    return text.replace(/\\u([a-f0-9]{4})/gi, (_, hex) => String.fromCharCode(Number.parseInt(hex, 16)))
      .toLowerCase().replace(/[_/\\\s]+/g, " ").trim();
  }

  function collect(returnTo = "") {
    const filter = byId("toggleFilter").value.trim().toLowerCase();
    const query = words(filter);
    const groups = new Map();
    entries = [];
    scope = [];
    for (const [slot, [name]] of toggles.entries()) {
      if (filter && !name.toLowerCase().includes(filter) && !(query && words(name).includes(query))) continue;
      if (!filter && !name.startsWith(prefix)) continue;
      scope.push(slot);
      const label = filter ? name : name.slice(prefix.length);
      const slash = filter ? -1 : label.indexOf("/");
      if (slash < 0) {
        entries.push({ label, name, slot });
        continue;
      }
      const folder = label.slice(0, slash);
      if (!groups.has(folder)) {
        const item = { label: folder, folder: prefix + folder + "/", count: 0 };
        groups.set(folder, item);
        entries.push(item);
      }
      groups.get(folder).count++;
    }
    visible("selectAll", owner && scope.length > 1);
    text("scopeLabel", filter ? "All " + scope.length + " matches" :
      prefix ? "All " + scope.length + " in folder" : "All toggles");
    const index = returnTo ? entries.findIndex(item => item.folder === returnTo) : 0;
    page = Math.floor(Math.max(0, index) / perPage);
    draw();
  }

  function navigate(folder) {
    if (batch) return;
    const returnTo = prefix.startsWith(folder) ? prefix : "";
    prefix = folder;
    byId("toggleFilter").value = "";
    collect(returnTo);
    const target = pageItems.find(item => item.folder === returnTo)?.wedge;
    (target || byId("wheel").querySelector("button"))?.focus({ preventScroll: true });
  }

  function back() {
    navigate(prefix.slice(0, prefix.lastIndexOf("/", prefix.length - 2) + 1));
  }

  function point(angle, radius) {
    return [50 + Math.sin(angle) * radius, 50 - Math.cos(angle) * radius];
  }

  function sector(angle, arc) {
    const points = ["50% 50%"];
    const steps = Math.ceil(arc * 20);
    for (let i = 0; i <= steps; i++) {
      const [x, y] = point(angle + (arc - .008) * (i / steps - .5), 51);
      points.push(x.toFixed(3) + "% " + y.toFixed(3) + "%");
    }
    return "polygon(" + points.join(",") + ")";
  }

  function wedge(item, index, count) {
    const arc = Math.PI * 2 / count;
    const angle = index * arc;
    const button = element("button", "wedge");
    const label = item.name || item.label;
    labelButton(button, item.folder || item.back ? item.label : (owner ? "Share " : "") + label);
    if (!item.folder && !item.back) button.setAttribute("role", owner ? "checkbox" : "switch");
    if (count > 1) button.style.clipPath = sector(angle, arc);
    const content = element("span", "wedge-content");
    const [x, y] = point(angle, 34.5);
    content.style.left = x + "%";
    content.style.top = y + "%";
    const icon = item.back ? "arrow-left" : item.folder ? "folder-open" :
      icons.find(([pattern]) => pattern.test(label.toLowerCase()))?.[1] || "circle-dot";
    const badge = element("span", "badge");
    badge.append(glyph("check"));
    badge.hidden = true;
    const caption = item.label.slice(item.label.lastIndexOf("/") + 1);
    content.append(glyph(icon), element("span", "wedge-name", caption), badge);
    button.append(content);
    button.addEventListener("click", () => {
      if (item.back) back();
      else if (item.folder) navigate(item.folder);
      else toggle(item.slot);
    });
    item.wedge = button;
    item.badge = badge;
    return button;
  }

  function row(item) {
    if (item.folder) {
      const button = element("button", "row folder");
      button.title = item.label;
      button.append(glyph("folder-open"), element("span", "clip", item.label + " (" + item.count + ")"),
        glyph("chevron-right"));
      button.addEventListener("click", () => navigate(item.folder));
      item.row = button;
      return button;
    }
    const label = element("label", "row parameter" + (owner ? "" : " switch"));
    label.title = item.name;
    const input = element("input");
    input.type = "checkbox";
    input.setAttribute("aria-label", (owner ? "Share " : "") + item.name);
    if (!owner) input.setAttribute("role", "switch");
    input.addEventListener("change", () => toggle(item.slot));
    const state = element("small");
    label.append(element("span", "clip", item.label));
    if (!owner) label.append(state);
    label.append(input);
    item.input = input;
    item.state = state;
    item.row = label;
    return label;
  }

  function draw() {
    const wheel = byId("wheel");
    const list = byId("toggles");
    const filter = byId("toggleFilter").value.trim();
    const parent = prefix && !filter;
    const start = page * perPage;
    pageItems = entries.slice(start, start + perPage).map(item => ({ ...item }));
    const slices = parent ? [{ label: "Back", back: true }, ...pageItems] : pageItems;
    wheel.replaceChildren(...slices.map((item, i) => wedge(item, i, slices.length)));
    wheel.classList.toggle("dense", slices.length >= 8);
    list.replaceChildren(...pageItems.map(row));
    list.scrollTop = 0;
    visible("up", parent);
    text("folder", filter ? "Search results" : prefix.slice(0, -1) || "Expressions");
    paginate("toggle", page, Math.ceil(entries.length / perPage));
    visible("wheel", entries.length);
    visible("blankWheel", !entries.length);
    visible("noMatches", !!filter && !entries.length);
    text("noToggles", filter ? "No toggles match your search" : owner ? "No writable toggles" : "No toggles shared");
    text("retained", owner && selected.size ?
      selected.size === 1 ? "1 toggle is still selected." : selected.size + " toggles are still selected." : "");
    text("toggleHint", filter || entries.length ? "" : owner ?
      "Try another avatar with on/off controls that support OSC." :
      "Your friend can share toggles while you’re connected.");
    updateControls();
  }

  function open(data, isOwner) {
    endBatch();
    owner = isOwner;
    live = !!data.live;
    sharedAllToggles = !!data.allToggles && owner;
    sharedAvatars = !!data.avatars && owner;
    sharedPublic = data.public || { share: false, add: false };
    if (owner) publicAvatars.set(data);
    pending = sending = false;
    toggles = data.toggles;
    shared = new Set(sharedAllToggles ? toggles.map(([name]) => name) : data.selected);
    selected = new Set(shared);
    prefix = "";
    byId("toggleFilter").value = "";
    byId("allowAllToggles").checked = sharedAllToggles;
    byId("allowAvatars").checked = sharedAvatars;
    visible("access", owner);
    visible("shareBar", owner);
    text("listTitle", owner ? "Share toggles" : "Toggles");
    byId("toggleFilter").parentElement.hidden = !toggles.length;
    visible("scan", owner && !live && !context.saved);
    visible("signIn", owner && context.verified && !context.account && (!live || context.saved));
    text("signIn", sharedPublic.share ? "Sign in to use public avatars" :
      sharedAvatars ? "Sign in to refresh avatars" : "Sign in to share avatars");
    text("avatarHint", !context.verified ? "Sign in inside VRChat first" :
      sharedAvatars && !context.account ? "Saved uploads and purchases" :
      live && !context.saved && !context.account ? "Sign in before creating an invite" : "All uploads and purchases");
    collect();
  }

  click("allOn", () => startBatch(true));
  click("allOff", () => startBatch(false));
  click("cancelBatch", endBatch);
  click("up", back);
  click("resetToggleSearch", () => {
    byId("toggleFilter").value = "";
    collect();
    byId("toggleFilter").focus();
  });
  click("togglePrev", () => { page--; draw(); });
  click("toggleNext", () => { page++; draw(); });
  byId("toggleFilter").addEventListener("input", () => collect());
  byId("all").addEventListener("change", () => {
    const checked = byId("all").checked;
    if (!checked) byId("allowAllToggles").checked = false;
    for (const slot of scope) {
      const [name] = toggles[slot];
      if (checked) selected.add(name);
      else selected.delete(name);
    }
    updateControls();
  });
  byId("allowAllToggles").addEventListener("change", () => {
    if (byId("allowAllToggles").checked) {
      for (const [name] of toggles) selected.add(name);
    }
    updateControls();
  });
  byId("allowAvatars").addEventListener("change", updateControls);
  byId("wheel").addEventListener("keydown", event => {
    const buttons = [...event.currentTarget.children];
    const step = { ArrowRight: 1, ArrowDown: 1, ArrowLeft: -1, ArrowUp: -1 }[event.key];
    if ((event.key === "Backspace" || event.key === "Escape") && !byId("up").hidden) {
      event.preventDefault();
      return back();
    }
    if (!step) return;
    event.preventDefault();
    buttons[(buttons.indexOf(event.target) + step + buttons.length) % buttons.length]?.focus();
  });

  return {
    open, choices, endsSession, refresh: updateControls,
    saving(value) { pending = value; updateControls(); },
    busy(value) {
      sending = value;
      if (value) nextChange = performance.now() + 210;
      updateControls();
    },
    endBatch,
    completed(result) {
      if (!batch) return;
      if (result !== "updated") return endBatch();
      batch.index++;
      sendNext();
    },
    values(values) {
      if (values.length !== toggles.length) return;
      for (const [index, value] of values.entries()) toggles[index][1] = value;
      updateControls();
    },
    reset() {
      endBatch();
      toggles = entries = pageItems = scope = [];
      selected.clear();
      shared.clear();
      byId("wheel").replaceChildren();
      byId("toggles").replaceChildren();
      byId("toggleFilter").value = "";
    }
  };
})();
