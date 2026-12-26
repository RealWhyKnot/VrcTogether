"use strict";

const publicAvatars = (() => {
  const dialog = byId("publicDialog");
  const input = byId("publicInput");
  const submit = byId("publicSubmit");
  const share = byId("sharePublic");
  const allow = byId("friendAdds");
  const list = byId("publicItems");
  const find = byId("findPublic");
  let items = [];
  let request;
  let sharing = false;

  function choices() {
    return { share: share.checked, add: share.checked && allow.checked };
  }

  function available() {
    return !!context.account && role === "owner";
  }

  function controls(pending) {
    visible("publicAccess", available() || sharing);
    const checked = share.checked;
    visible("addPermission", checked);
    share.disabled = pending || (!available() && !sharing);
    allow.disabled = pending || !checked || (!available() && !allow.checked);
    byId("managePublic").disabled = pending || !available() || !!request;
    text("publicCount", available() ? "(" + items.length + ")" : "");
  }

  function needsAvatar() {
    return share.checked && !sharing && !allow.checked && !items.length && available();
  }

  function canSubmit() {
    submit.disabled = !!request || (role === "guest" && !!pending) || !input.value.trim();
  }

  function ready() {
    canSubmit();
    input.disabled = !!request;
    text("publicSubmit", request?.type === "add" ? "Checking…" : "Add");
    byId("addCurrent").disabled = !!request;
    list.inert = !!request;
    if (role === "owner") expressions.refresh();
  }

  function clear() {
    input.removeAttribute("aria-invalid");
    text("publicError", "");
    text("publicResult", "");
  }

  function filter() {
    const query = find.value.trim().toLowerCase();
    let matches = 0;
    for (const [index, item] of items.entries()) {
      const match = item.name.toLowerCase().includes(query);
      list.children[index].hidden = !match;
      if (match) matches++;
    }
    visible("noPublicMatches", !!query && !matches);
  }

  function populate() {
    const rows = items.map(({ id, name }, index) => {
      const row = element("li", "row");
      const title = element("span", "clip", name);
      title.title = name;
      const copy = element("button", "icon");
      copy.type = "button";
      copy.append(glyph("copy"));
      labelButton(copy, "Copy link to " + name);
      copyLink(copy, () => "https://vrchat.com/home/avatar/" + id, "Avatar link copied",
        () => text("publicError", "Couldn’t copy the avatar link."));
      const remove = element("button", "icon removePublic");
      remove.type = "button";
      remove.append(glyph("x"));
      labelButton(remove, "Remove " + name);
      remove.addEventListener("click", () => {
        if (!available() || request || !dialog.open) return;
        clear();
        request = { type: "remove", index };
        ready();
        send({ kind: "removePublic", id, revision });
      });
      row.append(glyph("user-round"), title, copy, remove);
      return row;
    });
    restoreCopy?.();
    list.replaceChildren(...rows);
    list.hidden = !rows.length;
    find.hidden = rows.length <= 8;
    if (find.hidden) find.value = "";
    filter();
    text("publicHint", context.saved && paused ? "List changes apply when you reconnect." :
      sharing ? "Your friend sees changes right away." : "Only you can see this list.");
  }

  function open(first = false) {
    if (dialog.open) return input.focus();
    if (request) return;
    const owner = role === "owner";
    if (owner ? !available() : role !== "guest" || !active || pending || byId("addPublic").hidden) return;
    input.value = "";
    clear();
    text("publicTitle", owner ? "Public avatars" : "Add a public avatar");
    visible("publicTools", owner);
    find.value = "";
    visible("closePublic", !first);
    if (owner) {
      byId("expressions").prepend(dialog);
      populate();
    } else {
      byId("library").querySelector(".browse").prepend(dialog);
      visible("noPublicMatches", false);
      list.hidden = true;
      text("publicHint", "Adding an avatar won’t switch to it.");
    }
    ready();
    dialog.show();
    if (!first) input.focus();
  }

  function close() {
    if (!dialog.open || byId("closePublic").hidden) return;
    dialog.close();
    byId(role === "owner" ? "managePublic" : "addPublic").focus();
  }

  function add(value) {
    if (!dialog.open || request || !value || (role === "guest" && pending)) return;
    const action = { kind: "addPublic", value };
    clear();
    request = { type: "add" };
    ready();
    if (role === "owner") send({ ...action, revision });
    else change(action);
  }

  function fail(message) {
    if (!request) return false;
    request = undefined;
    ready();
    if (!dialog.open) return false;
    text("publicError", message);
    input.setAttribute("aria-invalid", "true");
    input.focus();
    input.select();
    return true;
  }

  function update(data) {
    const action = request;
    const previous = items.length;
    request = undefined;
    items = data.items;
    if (dialog.open) {
      if (action?.type === "add") find.value = "";
      populate();
      clear();
      if (action) input.value = "";
      ready();
      if (action?.type === "remove") {
        text("publicResult", "Avatar removed.");
        const index = Math.min(action.index, list.children.length - 1);
        const nearby = list.children[index]?.closest("li:not([hidden])") || list.querySelector("li:not([hidden])");
        (nearby?.querySelector(".removePublic") || (find.hidden ? input : find)).focus();
      } else if (items.length > previous) {
        text("publicResult", items.at(-1).name + " added.");
        if (action) input.focus();
      }
    } else if (items.length > previous) {
      notifyUser(items.at(-1).name + " added to public avatars.");
    }
    if (!dialog.open) expressions.refresh();
  }

  function reset() {
    restoreCopy?.();
    if (dialog.open) dialog.close();
    clear();
    input.value = "";
    request = undefined;
    items = [];
    visible("noPublicMatches", false);
    find.value = "";
    list.replaceChildren();
    sharing = share.checked = allow.checked = false;
  }

  function set(data) {
    reset();
    items = data.items || [];
    sharing = !!(data.live || context.saved) && !!data.public?.share;
    share.checked = !!data.public?.share;
    allow.checked = share.checked && !!data.public?.add;
  }

  function received(menu, keep) {
    if (!dialog.open && !request) return;
    if (keep || (dialog.open && menu.canAdd && !menu.added)) {
      if (!keep) visible("closePublic", menu.avatars.length > 0);
      if (request) fail("The list changed. Try again.");
      return;
    }
    request = undefined;
    if (dialog.open) dialog.close();
    input.value = "";
    if (menu.added) notifyUser("Public avatar added.");
    else if (!menu.canAdd) notifyUser("Your friend changed avatar access.");
  }

  click("managePublic", () => dialog.open ? close() : open());
  click("addPublic", () => dialog.open ? close() : open());
  click("addCurrent", () => add(editingAvatar));
  click("closePublic", close);
  dialog.addEventListener("keydown", event => {
    if (event.key === "Escape") close();
  });
  input.addEventListener("input", () => { clear(); canSubmit(); });
  find.addEventListener("input", filter);
  byId("publicForm").addEventListener("submit", event => {
    event.preventDefault();
    add(input.value.trim());
  });
  share.addEventListener("change", () => {
    if (!share.checked) allow.checked = false;
    expressions.refresh();
  });
  allow.addEventListener("change", () => expressions.refresh());
  return { choices, controls, needsAvatar, set, open, update, fail, received, reset, ready, busy: () => !!request };
})();
