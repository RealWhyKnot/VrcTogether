"use strict";

const avatarLibrary = (() => {
  const pageSize = 60;
  const previews = new Map();
  const visibleCards = new Set();
  let menu = null;
  let revision = 0;
  let selected = -1;
  let page = 0;
  let pending = null;
  let observer;

  function reset() {
    observer?.disconnect();
    visibleCards.clear();
    previews.clear();
    pending = null;
    menu = null;
    selected = -1;
    page = 0;
    byId("avatarSearch").value = "";
    byId("avatarCat").value = "all";
    byId("avatarGrid").replaceChildren();
    byId("previewImg").replaceChildren();
    byId("previewImg").image = null;
    text("previewName", "");
    text("previewKind", "");
    byId("wearBtn").disabled = true;
  }

  function thumbnail(box, slot) {
    const jpeg = previews.get(slot) || "";
    if (box.image === jpeg) return;
    box.image = jpeg;
    if (!jpeg) {
      box.replaceChildren(glyph("avatar"));
      return;
    }
    const img = element("img");
    img.decoding = "async";
    img.alt = "";
    img.addEventListener("error", () => {
      if (box.image === jpeg) box.replaceChildren(glyph("avatar"));
    }, { once: true });
    img.src = "data:image/jpeg;base64," + jpeg;
    box.replaceChildren(img);
  }

  function loadNext() {
    if (pending || !menu || !window.__TAURI__ || !byId("panelLib").getClientRects().length) return;
    const needed = slot => menu.avatars[slot]?.preview && !previews.has(slot);
    const slot = needed(selected) ? selected : [...visibleCards].find(needed);
    if (slot === undefined) return;
    const request = { kind: "preview", slot, revision };
    pending = request;
    avatarsUi.sendAction(request).then(ok => {
      if (!ok && pending === request) pending = null;
    });
  }

  function receiveImage(event) {
    if (!menu || revision !== event.revision || !menu.avatars[event.slot]) return;
    if (pending?.slot === event.slot) pending = null;
    previews.set(event.slot, event.jpeg);
    const card = byId("avatarGrid").querySelector(`[data-slot="${event.slot}"]`);
    if (card) thumbnail(card.querySelector(".avatar-thumb"), event.slot);
    if (selected === event.slot) thumbnail(byId("previewImg"), selected);
    loadNext();
  }

  function select(slot) {
    selected = slot;
    const item = menu.avatars[slot];
    for (const card of byId("avatarGrid").querySelectorAll(".avatar-card")) {
      const checked = Number(card.dataset.slot) === slot;
      card.setAttribute("aria-checked", String(checked));
      card.tabIndex = checked ? 0 : -1;
    }
    visible("avatarPreview", Boolean(item));
    if (!item) {
      byId("wearBtn").disabled = true;
      return;
    }
    const wearing = menu.current === slot;
    text("previewName", item.name);
    text("previewKind", categoryLabel(item));
    thumbnail(byId("previewImg"), slot);
    control("wearBtn", wearing ? "Wearing" : "Change avatar", wearing);
    loadNext();
  }

  function categoryLabel(item) {
    if (item.public) return "Public";
    if (item.favorite) return "Favorited";
    return item.purchased ? "Purchased" : "Uploaded";
  }

  function createCard(slot) {
    const entry = element("div", "avatar-entry");
    entry.setAttribute("role", "presentation");
    const button = element("button", "avatar-card");
    button.type = "button";
    button.setAttribute("role", "radio");
    button.dataset.slot = String(slot);
    button.append(element("span", "avatar-thumb"), element("span", "avatar-card-name clip"));
    button.addEventListener("click", () => select(slot));
    entry.append(button);
    return entry;
  }

  function render(reveal = false) {
    if (!menu) return;
    const category = byId("avatarCat").value;
    const query = byId("avatarSearch").value.trim().toLowerCase();
    const slots = [];
    const counts = { uploads: 0, purchases: 0, favorites: 0, public: 0 };
    menu.avatars.forEach((item, slot) => {
      const key = item.public ? "public" : item.favorite ? "favorites" : item.purchased ? "purchases" : "uploads";
      counts[key]++;
      if ((category === "all" || category === key) && (!query || item.name.toLowerCase().includes(query))) {
        slots.push(slot);
      }
    });
    const categories = ["All", "Uploaded", "Purchased", "Favorited", "Public"];
    const totals = [menu.avatars.length, counts.uploads, counts.purchases, counts.favorites, counts.public];
    Array.from(byId("avatarCat").options).forEach((option, i) => {
      const label = `${categories[i]} (${totals[i]})`;
      if (option.textContent !== label) option.textContent = label;
    });

    const pages = Math.max(1, Math.ceil(slots.length / pageSize));
    if (reveal) page = Math.max(0, Math.floor(slots.indexOf(selected) / pageSize));
    page = Math.max(0, Math.min(page, pages - 1));
    const shown = slots.slice(page * pageSize, (page + 1) * pageSize);
    const grid = byId("avatarGrid");
    observer.disconnect();
    visibleCards.clear();
    reconcileRows(grid, shown, slot => slot, createCard, (entry, slot) => {
      const card = entry.firstElementChild;
      const name = menu.avatars[slot].name;
      if (card.title !== name) card.lastElementChild.textContent = card.title = name;
      thumbnail(card.firstElementChild, slot);
      observer.observe(card);
    });
    grid.hidden = !slots.length;
    visible("avatarEmpty", !slots.length);
    if (!slots.length) {
      const empty = menu.avatarsPending ? "Loading avatars…" : "No avatars shared.";
      text("avatarEmpty", menu.avatars.length ? "No matching avatars." : empty);
    }
    paginate("avatar", page, pages);
    visible("guestAddPubBtn", Boolean(menu.canAdd));
    select(shown.includes(selected) ? selected : shown[0] ?? -1);
  }

  function changePage(next) {
    page = next;
    render();
    byId("avatarGrid").scrollTop = 0;
  }

  function update(next, rev, cached) {
    const previous = menu?.avatars[selected];
    if (menu !== next) {
      previews.clear();
      for (const [id, jpeg] of Object.entries(cached || {})) previews.set(Number(id), jpeg);
      const sameAvatar = item => item?.name === previous?.name && categoryLabel(item) === categoryLabel(previous);
      if (!previous || !next.avatars[selected] || !sameAvatar(next.avatars[selected])) {
        const match = previous ? next.avatars.findIndex(sameAvatar) : -1;
        const unique = match >= 0 && next.avatars.findLastIndex(sameAvatar) === match;
        selected = unique ? match : next.current ?? (next.avatars.length ? 0 : -1);
      }
    }
    if (rev !== revision || menu !== next) pending = null;
    menu = next;
    revision = rev;
    render(true);
  }

  function init() {
    observer = new IntersectionObserver(entries => {
      for (const entry of entries) {
        const slot = Number(entry.target.dataset.slot);
        if (entry.isIntersecting && entry.target.isConnected) visibleCards.add(slot);
        else visibleCards.delete(slot);
      }
      loadNext();
    }, { root: byId("avatarGrid") });
    arrowNavigation(byId("avatarGrid"), ".avatar-card", button => select(Number(button.dataset.slot)));
    byId("avatarSearch").addEventListener("input", () => changePage(0));
    byId("avatarCat").addEventListener("change", () => changePage(0));
    click("avatarPrev", () => changePage(page - 1));
    click("avatarNext", () => changePage(page + 1));
    click("wearBtn", () => {
      if (menu?.avatars[selected] && selected !== menu.current) {
        avatarsUi.sendAction({ kind: "wear", slot: selected, revision });
      }
    });
    click("guestAddPubBtn", () => {
      byId("guestPubInput").value = "";
      text("guestPubError", "");
      showDialog("guestPublicDialog");
    });
    formAction(byId("guestPubForm"), "guestPubError", fail => {
      const field = byId("guestPubInput");
      const value = field.value.trim();
      if (!value) return fail("Paste an avatar link or ID.", field);
      return avatarsUi.sendAction({ kind: "addPublic", value, revision }, fail);
    });
  }

  return { init, reset, update, loadNext, receiveImage };
})();
