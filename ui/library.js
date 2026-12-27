"use strict";

const library = (() => {
  const categories = { collection: "All avatars", uploads: "Uploaded", purchases: "Purchased", publicAvatars: "Public" };
  const categoryOf = item => item.public ? "publicAvatars" : item.purchased ? "purchases" : "uploads";
  const compact = matchMedia("(max-width: 56rem)");
  const short = matchMedia("(max-height: 39rem)");
  const collator = new Intl.Collator(undefined, { sensitivity: "base", numeric: true });
  const images = new Map();
  const tiles = new Map();
  let avatars = [];
  let current;
  let selected;
  let category = "collection";
  let alphabetical = false;
  let matches = [];
  let page = 0;
  let loading;
  let busy = false;
  let avatarsPending = false;

  function listView() {
    return byId("grid").classList.contains("rows");
  }

  function pageSize() {
    if (listView()) return short.matches ? 5 : 8;
    return (compact.matches ? 2 : 3) * (short.matches ? 2 : 3);
  }

  function photo(container, slot) {
    const src = images.get(slot);
    if (src) {
      const image = element("img");
      image.alt = "";
      image.decoding = "async";
      image.src = src;
      container.replaceChildren(image);
    } else {
      container.replaceChildren(glyph("user-round"));
    }
  }

  function receive(slot, jpeg) {
    if (loading !== slot) return;
    loading = undefined;
    if (images.size >= 48) images.delete(images.keys().next().value);
    images.set(slot, jpeg ? "data:image/jpeg;base64," + jpeg : "");
    if (selected === slot) photo(byId("portrait"), slot);
    if (tiles.has(slot)) photo(tiles.get(slot).firstElementChild, slot);
    loadNext();
  }

  function loadNext() {
    if (loading !== undefined || byId("library").hidden) return;
    const slot = [selected, ...tiles.keys()].find(i => avatars[i]?.preview && !images.has(i));
    if (slot === undefined) return;
    loading = slot;
    preview(slot);
  }

  function controls() {
    const wearing = selected === current;
    byId("wear").disabled = busy || wearing || selected === undefined;
    byId("addPublic").disabled = busy;
    if (byId("publicDialog").open) publicAvatars.ready();
    text("wearText", busy && pending === "wear" ? "Changing…" : wearing ? "Current Avatar" : "Change Into Avatar");
  }

  function select(slot) {
    selected = slot;
    visible("portrait", slot !== undefined);
    visible("wear", slot !== undefined);
    const avatar = avatars[slot];
    text("avatarName", avatar?.name);
    byId("avatarName").title = avatar?.name || "";
    text("source", avatar ? categories[categoryOf(avatar)] : "");
    for (const [i, tile] of tiles) {
      tile.setAttribute("aria-checked", String(i === slot));
      tile.tabIndex = i === slot ? 0 : -1;
    }
    if (avatar) photo(byId("portrait"), slot);
    else byId("portrait").replaceChildren();
    controls();
    loadNext();
  }

  function tile(slot) {
    const item = avatars[slot];
    const button = element("button", "tile");
    labelButton(button, item.name);
    button.setAttribute("role", "radio");
    const picture = element("span", "photo");
    photo(picture, slot);
    button.append(picture, element("span", "clip", item.name));
    if (slot === current) {
      const badge = element("span", "wearing");
      badge.append(glyph("check"));
      button.append(badge);
      button.setAttribute("aria-current", "true");
    }
    button.addEventListener("click", () => select(slot));
    tiles.set(slot, button);
    return button;
  }

  function draw() {
    const size = pageSize();
    const grid = byId("grid");
    const restoreFocus = grid.contains(document.activeElement) ||
      (matches.length <= size && byId("avatarPager").contains(document.activeElement));
    tiles.clear();
    const group = matches.slice(page * size, (page + 1) * size);
    grid.replaceChildren(...group.map(tile));
    visible("grid", group.length);
    visible("noAvatars", !group.length);
    byId("noAvatars").querySelector("use").setAttribute("href", avatars.length ? "#glyph-search" : avatarsPending ? "#glyph-book-user" : "#glyph-globe");
    text("emptyLibrary", avatars.length ? "No matching avatars" : avatarsPending ? "Waiting for avatar list" : "No public avatars yet");
    visible("emptyLibraryHint", !avatars.length && avatarsPending);
    text("emptyLibraryHint", !avatars.length && avatarsPending ? "Your friend needs to sign in to VRC Together once to load owned avatars." : "");
    visible("resetAvatarSearch", !!avatars.length);
    paginate("avatar", page, Math.ceil(matches.length / size));
    select(group.includes(selected) ? selected : group[0] ?? current);
    if (restoreFocus) tiles.get(selected)?.focus({ preventScroll: true });
  }

  function filter(focus) {
    const query = byId("avatarFilter").value.trim().toLowerCase();
    matches = [];
    for (const [slot, avatar] of avatars.entries()) {
      if (category !== "collection" && categoryOf(avatar) !== category) continue;
      if (avatar.name.toLowerCase().includes(query)) matches.push(slot);
    }
    if (alphabetical) matches.sort((a, b) => collator.compare(avatars[a].name, avatars[b].name));
    page = Math.floor(Math.max(0, matches.indexOf(focus)) / pageSize());
    selected = focus;
    text("categoryTitle", categories[category] + " (" + matches.length + ")");
    for (const id of Object.keys(categories)) byId(id).setAttribute("aria-pressed", String(category === id));
    draw();
  }

  function choose(id, focus) {
    category = id;
    byId("avatarFilter").value = "";
    filter(focus);
  }

  function sortLabel() {
    byId("sort").querySelector("use").setAttribute("href", "#glyph-arrow-down-" + (alphabetical ? "a-z" : "wide-narrow"));
    labelButton(byId("sort"), alphabetical ? "Restore default order" : "Sort by name");
    text("order", alphabetical ? "Name" : "Default");
  }

  function reset(keepFilter = false) {
    avatars = [];
    avatarsPending = false;
    current = selected = loading = undefined;
    matches = [];
    tiles.clear();
    images.clear();
    byId("grid").replaceChildren();
    byId("portrait").replaceChildren();
    if (!keepFilter) byId("avatarFilter").value = "";
    visible("publicAvatars", false);
    visible("addPublic", false);
    for (const id of ["wearing", "avatarName", "source", "categoryTitle"]) text(id, "");
    byId("avatarName").title = "";
    for (const id of Object.keys(categories)) byId(id).querySelector("span").textContent = "";
  }

  function open(menu, keep) {
    const preserving = !keep && avatars.length > 0 && !menu.added &&
      (menu.avatars.length > 0 || menu.canAdd || !!menu.avatarsPending);
    const prevCategory = category;
    const prevAlphabetical = alphabetical;
    const prevSelected = preserving && selected !== undefined ? avatars[selected] : undefined;
    if (!keep) {
      reset(preserving);
      avatarsPending = !!menu.avatarsPending;
      if (!menu.avatars.length && !menu.canAdd && !avatarsPending) return;
      avatars = menu.avatars;
    }
    loading = undefined;
    busy = false;
    current = menu.current ?? undefined;
    visible("current", current !== undefined);
    text("wearing", avatars[current]?.name);
    if (keep) return draw();
    alphabetical = preserving ? prevAlphabetical : false;
    const counts = { collection: avatars.length, uploads: 0, purchases: 0, publicAvatars: 0 };
    for (const avatar of avatars) counts[categoryOf(avatar)]++;
    visible("publicAvatars", counts.publicAvatars);
    visible("addPublic", menu.canAdd);
    visible("uploads", counts.uploads);
    visible("purchases", counts.purchases);
    visible("collection", avatars.length);
    byId("library").querySelector(".toolbar").hidden = !avatars.length;
    if (!avatars.length && menu.canAdd) publicAvatars.open(true);
    for (const [id, count] of Object.entries(counts)) {
      byId(id).querySelector("span").textContent = count;
      byId(id).disabled = !count;
    }
    sortLabel();
    if (menu.added) {
      choose("publicAvatars", avatars.length - 1);
      tiles.get(selected)?.focus({ preventScroll: true });
    } else if (preserving) {
      category = counts[prevCategory] ? prevCategory : "collection";
      const kept = prevSelected
        ? avatars.findIndex(item =>
            item.name === prevSelected.name &&
            item.purchased === prevSelected.purchased &&
            item.public === prevSelected.public)
        : -1;
      filter(kept >= 0 ? kept : current);
    } else choose("collection", current);
  }

  for (const id of Object.keys(categories)) click(id, () => choose(id));
  click("current", () => choose("collection", current));
  click("resetAvatarSearch", () => {
    choose(category);
    byId("avatarFilter").focus();
  });
  click("avatarPrev", () => { page--; draw(); });
  click("avatarNext", () => { page++; draw(); });
  click("layout", () => {
    const list = byId("grid").classList.toggle("rows");
    byId("layout").querySelector("use").setAttribute("href", list ? "#glyph-layout-grid" : "#glyph-list");
    labelButton(byId("layout"), list ? "Show grid" : "Show list");
    filter(selected);
  });
  click("sort", () => {
    alphabetical = !alphabetical;
    sortLabel();
    filter(selected);
  });
  click("wear", () => {
    if (!busy && selected !== undefined && selected !== current) change({ kind: "wear", slot: selected });
  });
  byId("avatarFilter").addEventListener("input", () => filter());
  for (const media of [compact, short]) media.addEventListener("change", () => {
    if (!avatars.length) return;
    page = Math.floor(Math.max(0, matches.indexOf(selected)) / pageSize());
    draw();
  });
  byId("grid").addEventListener("keydown", event => {
    const columns = listView() ? 1 : compact.matches ? 2 : 3;
    const step = { ArrowRight: 1, ArrowDown: columns, ArrowLeft: -1, ArrowUp: -columns }[event.key];
    if (!step) return;
    event.preventDefault();
    const grid = [...tiles.values()];
    const index = grid.indexOf(event.target);
    const next = grid[((index + step) % grid.length + grid.length) % grid.length];
    next?.focus();
    next?.click();
  });

  return { open, reset, loadNext, receive, busy(value) { busy = value; controls(); } };
})();
