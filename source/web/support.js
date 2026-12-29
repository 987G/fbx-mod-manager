"use strict";
/* What came from the Switch manager: SETTINGS with SAVE BACKUPS, REPORT A PROBLEM, adding and removing mods, and the
 * picture, maker and version notes of a card. Loaded before app.js, whose h(), call(), say() and look() it uses. */
const Support = (() => {
  const el = (id) => document.getElementById(id);
  const para = (text) => h("p", { class: "modal-text" }, text);
  const warn = (error) => { news = () => [error.message, "error"]; return look(); };

  // ---- the words that need no page (supportview.js)
  /** 17 MB, 240 KB; never 0 for something. */
  function size(bytes) {
    if (bytes >= 1e6) return `${Math.round(bytes / 1e6).toLocaleString("en-US")} MB`;
    return bytes ? `${Math.max(1, Math.round(bytes / 1e3))} KB` : "empty";
  }
  /** "2026-12-23-0438" -> "23 December 2026, 04:38" */
  function date(stamp) {
    const months = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October",
      "November", "December"], [year, month, day, time] = stamp.split("-");
    return `${Number(day)} ${months[month - 1]} ${year}, ${time.slice(0, 2)}:${time.slice(2)}`;
  }
  const plain = (why) => why.replace(/ \(\d+\)$/, "");   // the number only keeps folder names apart
  const byHand = (b) => b.why.startsWith("by hand");
  const last = (saves) => {
    const b = saves.backups[0];
    return b ? `The last one was made on ${date(b.when)}${byHand(b) ? "" : ", " + plain(b.why)}.` : "None has been made yet.";
  };
  const backup = (b) => [date(b.when), `${byHand(b) ? "Made with BACK UP NOW" : "Made by itself, " + plain(b.why)} · ${size(b.size)}`];

  // ---- dialogs
  /** Shows a sheet; `buttons`: [{label, kind, act}]. A button closes it first. Returns the sheet. */
  function dialog(title, body, buttons, small) {
    const box = h("dialog", { class: "sheet" + (small ? " small" : ""), "aria-label": title });
    box.append(h("div", { class: "card modal-box" }, h("h2", { class: "card-title" }, title), ...body,
      h("div", { class: "row-actions modal-actions" }, ...buttons.map((b) =>
        h("button", { class: "btn " + (b.kind || "ghost"), type: "button", onclick: () => { box.close(); b.act?.(); } }, b.label)))));
    box.addEventListener("close", () => box.remove());
    document.body.append(box);
    box.showModal();
    return box;
  }
  const notice = (title, text) => dialog(title, [para(text)], [{ label: "CLOSE" }], true);

  // ---- REPORT A PROBLEM
  /** Save the file, after a look inside. The manager sends nothing. */
  async function report() {
    const list = h("div", { class: "report-list" }, para("Gathering the files …"));
    const text = h("pre", { class: "report-text", tabindex: "0", hidden: "" }), said = h("div", { class: "form-msg", role: "status" });
    let shown = null;
    const save = h("button", { class: "btn mint", type: "button", onclick: async () => {
      save.disabled = true;
      try { said.textContent = "Saved as " + (await call("report/save", {})).path; said.className = "form-msg ok"; }
      catch (e) { said.textContent = e.message; said.className = "form-msg bad"; }
      save.disabled = false;
    } }, "SAVE REPORT FILE");
    save.disabled = true;
    dialog("REPORT A PROBLEM", [
      para("The manager sends nothing by itself. It makes one file with its logs and the game's, and you decide who gets it."),
      para("Your name in Windows, your PC's name, what you typed in the game, and e-mail and network addresses are taken out. Names of mods and files can still be in it, so read it before you post it: press a file to see it."),
      list, text, h("div", { class: "row-actions" }, save), said,
      para("Write what went wrong and send the file with it, for example on Discord.")], [{ label: "CLOSE" }]);
    try {
      const { files } = await call("report/make", {});
      save.disabled = false;
      list.replaceChildren(...files.map((f) => {
        const row = h("button", { class: "report-file", type: "button", "aria-expanded": "false", onclick: async () => {
          for (const other of list.children) other.setAttribute("aria-expanded", "false");
          if (shown === f.name) { shown = null; text.hidden = true; return; }
          shown = f.name;
          row.setAttribute("aria-expanded", "true");
          const got = await call("report/file", { name: f.name }).then((r) => r.text, (e) => e.message);
          if (shown !== f.name) return;
          text.textContent = got;
          text.hidden = false;
          text.scrollTop = 0;
        } }, h("span", {}, f.name), h("span", {}, f.about), h("span", {}, size(f.size)));
        return row;
      }));
      save.focus();
    } catch (e) { list.replaceChildren(para(e.message)); }
  }

  // ---- SETTINGS > SAVE BACKUPS
  /** GAME FIXES: one switch, and what each of them mends. `keep`: what was just said stays. */
  async function renderFixes(keep) {
    try {
      const f = await call("fixes", {});
      el("fixes-on").checked = f.on;
      el("fixes-list").replaceChildren(...f.fixes.map((text) => h("li", {}, text)));
      if (!keep) { el("fixes-msg").textContent = f.note; el("fixes-msg").className = "form-msg"; }
    } catch (e) { el("fixes-msg").textContent = e.message; el("fixes-msg").className = "form-msg bad"; }
  }
  /** PICTURE: FastballX's resolution and V-Sync. `keep`: what was just said stays. */
  const SIZES = [["1080", "1080p"], ["1440", "1440p"], ["1800", "1800p"], ["2160", "4K"]];
  async function renderPicture(keep) {
    const said = el("picture-msg"), row = el("size-row");
    try {
      const p = await call("picture", {}), known = SIZES.some(([size]) => size === p.resolution);
      row.replaceChildren(...SIZES.map(([size, name]) => h("button", { class: "pill small" + (size === p.resolution ? " active" : ""), type: "button", "aria-pressed": String(size === p.resolution),
        disabled: p.resolution === null ? "" : null, onclick: () => picture("picture/resolution", { size }, `The game is drawn in ${name} from the next PLAY.`) }, name)));
      el("vsync-on").checked = p.vsync;
      if (!keep) { said.className = "form-msg"; said.textContent = p.resolution === null ? "Choose the folder of FastballX above first." : known ? "" : `FastballX's file says "${p.resolution}", which is none of these. Pick one.`; }
    } catch (e) { said.textContent = e.message; said.className = "form-msg bad"; }
  }
  async function picture(what, body, done) {
    if (busy) return;
    const said = el("picture-msg");
    busy = true;
    try { await call(what, body); said.textContent = done; said.className = "form-msg ok"; }
    catch (e) { said.textContent = e.message; said.className = "form-msg bad"; }
    busy = false;
    await renderPicture(true);
  }
  async function renderSaves() {
    try {
      const saves = await call("saves", {});
      el("saves-last").textContent = last(saves);
      el("saves-auto").checked = saves.auto;
      return saves;
    } catch (e) { el("saves-last").textContent = e.message; return null; }
  }
  /** Runs a change of the saves and says how it ended under the buttons. */
  async function change(what, body, doing, done) {
    if (busy) return;
    const said = el("saves-msg");
    busy = true;
    for (const b of el("saves-box").querySelectorAll("button")) b.disabled = true;
    said.className = "form-msg"; said.textContent = doing;
    try { said.textContent = done(await call(what, body)); said.className = "form-msg ok"; }
    catch (e) { said.textContent = e.message; said.className = "form-msg bad"; }
    busy = false;
    for (const b of el("saves-box").querySelectorAll("button")) b.disabled = false;
    await renderSaves();
  }
  /** Choose a backup, confirm, and put it back. */
  async function restore() {
    const saves = await renderSaves();
    if (!saves) return;
    if (!saves.backups.length) { notice("RESTORE A BACKUP", "There is no backup of your saves."); return; }
    const rows = saves.backups.map((b, i) => {
      const [when, what] = backup(b);
      return h("label", { class: "choice", for: "backup-" + i },
        h("input", { type: "radio", name: "backup", id: "backup-" + i, ...(i === 0 ? { checked: "" } : {}) }),
        h("span", { class: "choice-name" }, when), h("span", { class: "field-hint" }, what));
    });
    dialog("RESTORE A BACKUP", [para("These are the backups of your saves. Close the game and FastballX before you put one back."),
      h("div", { class: "backup-list", role: "radiogroup", "aria-label": "Backups" }, ...rows)],
    [{ label: "CONTINUE", kind: "mint", act: () => {
      const chosen = saves.backups[Math.max(0, rows.findIndex((row) => row.querySelector("input").checked))];
      dialog("RESTORE A BACKUP", [para(`Your saves go back to how they were on ${date(chosen.when)}.`),
        para("The saves you have now are backed up first, so you can go back to them the same way.")],
      [{ label: "PUT IT BACK", kind: "mint", act: () => change("saves/restore", { id: chosen.id }, "Putting the backup of your saves back …",
        () => "The backup is back in place; the saves you had before it are in a backup of their own.") }, { label: "CANCEL" }], true);
    } }, { label: "CANCEL" }]);
  }

  // ---- SETTINGS > FASTBALLX
  async function renderFbx() {
    const at = await call("fastballx/where", {}).catch(() => null);
    if (at) el("fbx-folder").value = at.folder;
    return at;
  }
  async function setFbx(what, body) {
    if (busy) return;
    const said = el("fbx-msg");
    busy = true; said.className = "form-msg"; said.textContent = "";
    try {
      const { chosen = true } = await call(what, body);
      if (chosen) { said.textContent = "FastballX is found."; said.className = "form-msg ok"; }
    } catch (e) { said.textContent = e.message; said.className = "form-msg bad"; }
    busy = false;
    if (said.className.endsWith("bad")) return;
    await renderFbx();
    renderPicture(); renderSaves(); renderCareers();
    look();
  }

  // ---- SETTINGS > ROAD TO THE SHOW CAREERS (careers.js, careersview.js)
  const tokens = (n) => (typeof n === "number" ? `${n.toLocaleString("en-US")} token${n === 1 ? "" : "s"}` : "");
  /** The number of tokens that was typed ("1,000" and "1000"), or null for anything that is no whole number from 1 on. */
  function amount(text) {
    const typed = String(text).trim(), n = Number(typed.replace(/,/g, ""));
    return /^(\d+|\d{1,3}(,\d{3})+)$/.test(typed) && Number.isSafeInteger(n) && n > 0 ? n : null;
  }
  const since1970 = (seconds) => {
    const d = new Date(seconds * 1000), two = (n) => String(n).padStart(2, "0");
    return date(`${d.getFullYear()}-${two(d.getMonth() + 1)}-${d.getDate()}-${two(d.getHours())}${two(d.getMinutes())}`);
  };
  async function renderCareers(saidFor, said, kind) {
    const list = el("careers-list");
    if (!list.children.length) list.replaceChildren(h("p", { class: "career-none" }, "Reading your careers …"));
    let all;
    try { all = await call("careers", {}); } catch (e) { list.replaceChildren(h("p", { class: "career-none" }, e.message)); return; }
    list.replaceChildren(...(all.careers.length ? all.careers.map((c) => {
      const id = "career-" + c.id, number = h("input", { type: "text", inputmode: "numeric", id, maxlength: "9", value: "1,000" });
      const go = h("button", { class: "btn mint", type: "submit" }, "ADD TOKENS");
      number.disabled = go.disabled = !!c.problem;
      const keep = h("input", { type: "checkbox", id: id + "-keep", onchange: async () => {
        let end = [keep.checked ? "Its tokens are filled up before every PLAY from now on." : "Its tokens are not filled up any more.", "ok"];
        try { await call("careers/keep", { id: c.id, on: keep.checked }); } catch (e) { end = [e.message, "bad"]; }
        await renderCareers(c.id, ...end);
        el(id + "-keep")?.focus({ preventScroll: true });
      } });
      keep.checked = c.keep;
      keep.disabled = !!c.problem && !c.keep;
      return h("form", { class: "career", autocomplete: "off", novalidate: "", "aria-label": c.label, onsubmit: async (ev) => {
        ev.preventDefault();
        const n = amount(number.value);
        if (n === null) { renderCareers(c.id, "Type a whole number of tokens, 1 or more.", "bad"); return; }
        if (busy) return;
        busy = true;
        for (const b of list.querySelectorAll("button")) b.disabled = true;
        go.textContent = "ADDING …";
        let end;
        try { end = [`Added. This career has ${tokens((await call("careers/tokens", { id: c.id, amount: n })).points)} now.`, "ok"]; } catch (e) { end = [e.message, "bad"]; }
        busy = false;
        renderSaves();
        await renderCareers(c.id, ...end);
      } },
      h("div", { class: "career-name" }, c.label), h("div", { class: "career-tokens" }, tokens(c.points)),
      h("div", { class: "field-hint career-when" }, c.saved ? `Last saved on ${since1970(c.saved)}` : ""),
      c.problem ? h("p", { class: "career-problem" }, `Its tokens cannot be read, because ${c.problem}.`) : null,
      h("div", { class: "career-does" }, h("div", { class: "career-go" },
        h("div", { class: "field career-add" }, h("label", { for: id }, "Tokens to add"), number), go),
      h("div", { class: "field check career-switches" }, keep, h("label", { for: id + "-keep" }, "Never run out")),
      saidFor === c.id ? h("div", { class: "form-msg " + kind, role: "status" }, said) : null));
    }) : [h("p", { class: "career-none" }, "There is no Road to the Show career in your saves.")]));
  }

  // ---- adding and removing mods
  /** Asks before a mod that changes the game's program is added. */
  const trusted = (name) => new Promise((resolve) => {
    let yes = false;
    dialog("ADD THIS MOD?", [para(`The mod in ${name} changes the game's program. Add it only if you trust the person who made it.`),
      para("It stays off until you switch it on.")], [{ label: "ADD IT", kind: "mint", act: () => { yes = true; } }, { label: "CANCEL" }], true)
      .addEventListener("close", () => setTimeout(() => resolve(yes)));
  });
  async function add(files) {
    if (busy || !files.length) return;
    const zips = [...files], added = [], problems = [];
    busy = true; asked++;
    for (const file of zips) {
      say(`Adding ${file.name} …`, "busy");
      if (!/\.zip$/i.test(file.name)) { problems.push(`${file.name} is not a zip.`); continue; }
      try {
        const send = async (sure) => (await fetch("import?name=" + encodeURIComponent(file.name) + sure, { method: "POST", body: file })).json();
        let json = await send("");
        if (json.ask) {
          if (!await trusted(file.name)) { problems.push(`${file.name} was not added.`); continue; }
          json = await send("&sure");
        }
        if (json.error) problems.push(json.error); else added.push(json.id);
      } catch { problems.push(`${file.name} could not be read, or it is larger than 2 GB.`); }
    }
    busy = false;
    if (added.length) picked = added[added.length - 1];
    news = () => {
      const names = added.map((id) => state.mods.find((m) => m.id === id)?.name ?? id);
      return [[names.length ? `${listed(names)} added. Switch ${names.length === 1 ? "it" : "them"} on to use ${names.length === 1 ? "it" : "them"}.` : "", ...problems].filter(Boolean).join(" "),
        problems.length ? "error" : ""];
    };
    show("home");
    await look();
  }
  function remove(mod) {
    dialog(`REMOVE ${mod.name}?`, [para("The mod's folder goes to the Recycle Bin. You can put it back from there.")],
      [{ label: "REMOVE", kind: "mint", act: async () => {
        if (busy) return;
        busy = true; asked++;
        try { const { name } = await call("mods/remove", { id: mod.id }); news = () => [`${name} is in the Recycle Bin.`, ""]; }
        catch (e) { news = () => [e.message, "error"]; }
        busy = false;
        await look();
      } }, { label: "CANCEL" }], true);
  }

  // ---- many mods at once
  /** Runs one job with the list greyed out; `done` gives the sentence, or [sentence, kind]. */
  async function job(what, body, doing, done) {
    if (busy) return null;
    busy = true; asked++; draw();
    say(doing, "busy");
    let said = null, answer = null;
    try { answer = await call(what, body); said = done(answer); } catch (e) { said = [e.message, "error"]; }
    busy = false;
    news = () => (Array.isArray(said) ? said : [said, ""]);
    await look();
    return answer;
  }
  const allOn = () => job("all", { on: true }, "Switching all mods on …", (r) => [[r.count ? `${many(r.count, "mod", "mods")} switched on.` : "No other mod could be switched on.", ...r.refused].join(" "), r.refused.length ? "error" : ""]);
  const allOff = () => job("all", { on: false }, "Switching all mods off …", (r) => (r.left.length
    ? [`Something else has changed what ${listed(r.left)} ${r.left.length === 1 ? "uses" : "use"}, so ${r.left.length === 1 ? "it was" : "they were"} left alone. The other mods are off.`, "error"] : "All mods are off."));
  function putBack() {
    dialog("PUT THE GAME BACK?", [para("This switches off every mod and checks that every file a mod changed is the game's own again."),
      para("Your mods stay here, so you can switch them on again later. Your saves are not touched.")],
    [{ label: "PUT IT BACK", kind: "mint", act: async () => {
      if (busy) return;
      const said = el("help-msg");
      busy = true; said.className = "form-msg"; said.textContent = "Putting the game back …";
      try { const { files } = await call("all/back", {}); said.textContent = `All mods are off.${files ? ` ${many(files, "file is", "files are")} the game's own again.` : ""}`; said.className = "form-msg ok"; }
      catch (e) { said.textContent = e.message; said.className = "form-msg bad"; }
      busy = false;
      look();
    } }, { label: "CANCEL" }], true);
  }
  /** Switching `mod` on failed because another mod is in the way: offers to switch that one off. Returns what to say. */
  async function swap(mod, said) {
    const other = state.mods.find((m) => said[0].endsWith(`Turn off ${m.id} first.`));
    if (!other) return said;
    const yes = await ask(`Switch off ${other.name}?`, `${mod.name} and ${other.name} change the same things in the game, so only one of them can be on.`, "SWITCH THEM");
    if (!yes) return [`${mod.name} stayed off.`, ""];
    busy = true;
    say(`Switching ${other.name} off and ${mod.name} on …`, "busy");
    try { await call("swap", { off: other.id, on: mod.id }); said = [`${mod.name} is on, and ${other.name} is off.`, ""]; }
    catch (e) { said = [e.message, "error"]; }
    busy = false;
    return said;
  }

  // ---- SETS OF MODS
  async function sets() {
    let all;
    try { all = (await call("sets", {})).sets; } catch (e) { warn(e); return; }
    const names = Object.keys(all), said = h("div", { class: "form-msg", role: "status" });
    const field = h("input", { type: "text", id: "set-name", maxlength: "40", spellcheck: "false" });
    const again = (box) => { box.close(); sets(); };
    const text = (set) => { const on = Object.keys(set.mods).filter((id) => set.mods[id]).map((id) => state.mods.find((m) => m.id === id)?.name ?? id); return on.length ? listed(on) : "No mods"; };
    const rows = names.map((name) => h("div", { class: "set-row" },
      h("div", { class: "set-text" }, h("div", { class: "choice-name" }, name), h("div", { class: "field-hint" }, text(all[name]))),
      h("button", { class: "btn mint small", type: "button", "aria-label": "Use " + name, onclick: () => {
        box.close();
        job("sets/use", { name }, `Switching to ${name} …`, (r) => (r.missing.length ? [`${name} is in use, but ${listed(r.missing)} ${r.missing.length === 1 ? "is" : "are"} not in your mods any more.`, "error"] : `${name} is in use.`));
      } }, "USE"),
      h("button", { class: "btn ghost small", type: "button", "aria-label": "Delete " + name, onclick: async () => {
        try { await call("sets/delete", { name }); again(box); } catch (e) { said.textContent = e.message; said.className = "form-msg bad"; }
      } }, "DELETE")));
    const keep = async () => {
      const name = field.value.trim();
      if (names.includes(name) && !field.dataset.sure) {
        field.dataset.sure = "1";
        said.textContent = `There is a set called ${name}. Press KEEP again to replace it.`;
        return;
      }
      try { await call("sets/save", { name }); again(box); } catch (e) { said.textContent = e.message; said.className = "form-msg bad"; }
    };
    field.oninput = () => { delete field.dataset.sure; said.textContent = ""; };
    field.onkeydown = (ev) => { if (ev.key === "Enter") keep(); };
    const box = dialog("SETS OF MODS", [para("A set remembers which mods and parts are on. USE switches everything the way it was when you kept it."),
      h("div", { class: "backup-list" }, ...(rows.length ? rows : [para("There are no sets yet.")])),
      h("div", { class: "field" }, h("label", { for: "set-name" }, "Keep what is on now as"),
        h("div", { class: "set-keep" }, field, h("button", { class: "btn mint small", type: "button", onclick: keep }, "KEEP"))), said], [{ label: "CLOSE" }]);
  }

  /** Saves a zip other players can add, and shows its folder. */
  const share = (mod) => call("mods/share", { id: mod.id }).then((r) => dialog("SHARE", [
    para("The zip is saved, and its folder is open. Nothing is sent. Other players can add it with ADD A MOD FROM A ZIP."),
    r.left.length ? para(`Left out, because a zip like this holds no programs and no whole files of the game: ${listed(r.left)}.`) : null].filter(Boolean),
  [{ label: "CLOSE" }], true), (e) => notice("SHARE", e.message));

  // ---- the card of a mod
  const address = (mod) => `picture?id=${encodeURIComponent(mod.id)}`;
  /** A list row's square picture; null: the mod's initials. */
  const thumb = (mod) => (mod.picture ? h("div", { class: "row-thumb pic", "aria-hidden": "true", style: `background-image: url("${address(mod)}")` }) : null);
  const top = (mod) => [mod.picture ? h("div", { class: "card-picture", role: "img", "aria-label": `Picture of ${mod.name}`, style: `background-image: url("${address(mod)}")` }) : null,
    mod.author ? h("p", { class: "lib-by" }, `By ${mod.author}`) : null].filter(Boolean);
  function bottom(mod) {
    const out = [];
    if (mod.added) out.push(h("p", { class: "mod-note" + (mod.places ? " warn" : "") }, mod.places
      ? "You added this mod from a zip, and it changes the game's program. Switch it on only if you trust the person who made it."
      : "You added this mod from a zip."));
    if (mod.changes) out.push(h("h3", { class: "sub-head" }, "What changed"), h("pre", { class: "notes" }, mod.changes));
    const buttons = [];
    if (!hasParts(mod) && !mod.files.length) buttons.push(h("button", { class: "btn ghost small", type: "button", "data-key": "share", onclick: () => share(mod) }, "SHARE AS A ZIP"));
    if (mod.mode === "off") buttons.push(h("button", { class: "btn ghost small", type: "button", "data-key": "remove", onclick: () => remove(mod) }, "REMOVE THIS MOD"));
    for (const b of buttons) b.disabled = busy;
    if (buttons.length) out.push(h("div", { class: "row-actions" }, ...buttons));
    return out;
  }

  // ---- the pages
  function show(name) {
    for (const page of ["home", "settings", "rosters", "music"]) {
      el("screen-" + page).hidden = page !== name;
      el("nav-" + page).classList.toggle("on", page === name);
      el("nav-" + page).setAttribute("aria-current", page === name ? "page" : "false");
    }
    if (name === "rosters") Rosters.open();
    if (name === "music") Music.open(); else Music.stop();
    if (name === "settings") { renderPicture(); renderFixes(); renderFbx(); renderCareers(); el("saves-msg").textContent = ""; el("help-msg").textContent = ""; renderSaves(); }
  }
  document.addEventListener("DOMContentLoaded", () => {
    el("nav-home").onclick = () => show("home");
    el("nav-settings").onclick = () => show("settings");
    el("nav-music").onclick = () => show("music");
    el("nav-rosters").onclick = () => show("rosters");
    el("fbx-choose").onclick = () => setFbx("fastballx/choose", {});
    el("fbx-form").onsubmit = (ev) => { ev.preventDefault(); setFbx("fastballx/set", { folder: el("fbx-folder").value }); };
    el("report").onclick = report;
    el("saves-make").onclick = () => change("saves/make", {}, "Backing up your saves …", (r) => (r.made ? "Your saves are backed up." : "There are no saves yet."));
    el("saves-restore").onclick = restore;
    el("vsync-on").onchange = () => picture("picture/vsync", { on: el("vsync-on").checked }, el("vsync-on").checked ? "V-Sync is on from the next PLAY." : "V-Sync is off from the next PLAY.");
    el("fixes-on").onchange = async () => {
      const box = el("fixes-on"), said = el("fixes-msg"), on = box.checked;
      box.disabled = true;
      try { await call("fixes/set", { on }); said.textContent = on ? "The fixes are on." : "The fixes are off."; said.className = "form-msg ok"; }
      catch (e) { said.textContent = e.message; said.className = "form-msg bad"; }
      box.disabled = false;
      await renderFixes(true);
    };
    el("saves-auto").onchange = () => change("saves/auto", { on: el("saves-auto").checked }, "", () => "");
    for (const b of document.querySelectorAll("[data-open]")) b.onclick = () => call("open", { what: b.dataset.open }).catch(warn);
    el("mods-folder").onclick = () => el("folder").click();
    el("sets").onclick = sets;
    el("all-on").onclick = allOn;
    el("all-off").onclick = allOff;
    el("put-back").onclick = putBack;
    el("add").onclick = () => el("zip-input").click();
    el("zip-input").onchange = (ev) => { const files = [...ev.target.files]; ev.target.value = ""; add(files); };
    // a zip dropped anywhere in the window is added
    const home = el("screen-home"), hasFiles = (ev) => [...(ev.dataTransfer?.types ?? [])].includes("Files");
    document.addEventListener("dragover", (ev) => { if (hasFiles(ev)) { ev.preventDefault(); home.classList.add("dropping"); } });
    document.addEventListener("dragleave", (ev) => { if (!ev.relatedTarget) home.classList.remove("dropping"); });
    document.addEventListener("drop", (ev) => {
      home.classList.remove("dropping");
      if (!hasFiles(ev)) return;
      ev.preventDefault();
      add(ev.dataTransfer.files);
    });
    show("home");
    // a first start: nothing works before the folder is known
    renderFbx().then((at) => { if (at && !at.found) { show("settings"); el("fbx-choose").focus(); } });
  });
  return { dialog, para, amount, swap, thumb, top, bottom, size, date, last, backup };
})();
