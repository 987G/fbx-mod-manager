"use strict";
const $ = (id) => document.getElementById(id);
let state = { mods: [], game: {} }, picked = null, busy = false, asking = false;
let asked = 0;       // counts the looks and presses: the answer to an older look is not drawn over a newer press
let kept = false;    // the status line holds an error: it stays until the next click or key
let news = null;     // what the next look says instead of "Ready.": a function that gives the text and its kind
let notes = [];      // the program's notes (parts_note) that the status line has not shown yet
const noted = {};    // the last note of each mod, so that it is shown once

function h(tag, attrs = {}, ...kids) {
  const el = document.createElement(tag);
  for (const [k, v] of Object.entries(attrs)) {
    if (k.startsWith("on")) el[k] = v; else if (v !== null) el.setAttribute(k, v);
  }
  el.append(...kids.filter((kid) => kid !== null));
  return el;
}

async function call(what, body) {
  const reply = await fetch(what, body === undefined ? {} : { method: "POST", body: JSON.stringify(body) });
  const json = await reply.json();
  if (json.error) throw new Error(json.error);
  return json;
}

function say(text, kind = "") {
  if (kind !== "busy" && notes.length) text = notes.splice(0).join(" ") + " " + text;
  // the program speaks of folders, the page of names
  for (const m of state?.mods ?? []) if (m.id !== m.name && !m.name.includes(m.id)) text = text.replaceAll(m.id, m.name);
  kept = kind === "error";
  $("status").className = "status wrap " + kind;
  $("status").querySelector(".status-text").textContent = text;
}

const initials = (name) => name.split(/\s+/).map((w) => w[0]).join("").slice(0, 2).toUpperCase();
const FLAGS = { on: "ON", off: "OFF", partly: "PARTLY ON", foreign: "CHANGED" };

function row(mod) {
  const on = mod.mode !== "off", focused = mod.id === picked;
  return h("div", {
    class: "mod-row" + (on ? " on" : "") + (focused ? " focused" : ""), role: "option", "aria-selected": String(focused),
    tabindex: focused ? "0" : "-1", "data-key": "row:" + mod.id, onclick: () => pick(mod.id), onkeydown: (ev) => rowKey(ev, mod),
  },
  Support.thumb(mod) ?? h("div", { class: "row-thumb initials", "aria-hidden": "true" }, h("span", {}, initials(mod.name))),
  h("div", { class: "row-main" },
    h("div", { class: "row-name" }, mod.name),
    h("div", { class: "row-desc", title: mod.description }, mod.description),
    h("div", { class: "row-parts" },
      mod.mode === "partly" || mod.mode === "foreign" ? h("span", { class: "badge-s warn" }, FLAGS[mod.mode]) : null,
      h("span", { class: "part" }, mod.files.length ? `${mod.files.length} ${mod.files.length === 1 ? "FILE" : "FILES"}` : mod.places ? "GAME CODE" : hasParts(mod) ? many(mod.parts.filter((p) => p.ready).length, "PART", "PARTS") : mod.parts ? "PICTURES AND DATA" : "SETTING"))),
  h("button", {
    class: "switch" + (on ? " on" : ""), type: "button", role: "switch", tabindex: "-1", "aria-checked": String(on),
    "aria-label": (on ? "Switch off " : "Switch on ") + mod.name, onmousedown: (ev) => ev.preventDefault(),
    onclick: (ev) => { ev.stopPropagation(); toggle(mod); },
  }, h("span", {}, on ? "ON" : "OFF"), h("span", { class: "switch-knob" })));
}

function detail(mod) {
  const on = mod.mode !== "off";
  const go = h("button", { class: "btn " + (on ? "ghost" : "mint"), type: "button", "data-key": "go", onclick: () => toggle(mod) },
    on ? "SWITCH OFF" : "SWITCH ON");
  go.disabled = busy;
  return h("div", { class: "detail-body" },
    h("div", { class: "detail-head" },
      h("h2", { class: "detail-name" }, mod.name, h("span", { class: "chip detail-version" }, mod.version)),
      h("div", { class: "detail-actions" }, h("span", { class: "detail-flag" + (mod.mode === "on" ? " on" : "") }, FLAGS[mod.mode]), go)),
    ...Support.top(mod),
    h("p", { class: "detail-desc" }, mod.description),
    mod.mode === "partly" ? h("p", { class: "mod-note warn" }, "Only some of its files are in the game. Switch it off, then on again.") : null,
    mod.mode === "foreign" ? h("p", { class: "mod-note warn" }, mod.places ? "The game's program holds something else at its places. It is left alone." : "Something else has changed its files since. They are left alone.") : null,
    hasParts(mod) ? partsBox(mod) : null,
    mod.notes ? h("h3", { class: "sub-head" }, "Notes") : null,
    mod.notes ? h("pre", { class: "notes" }, mod.notes) : null,
    mod.files.length ? h("h3", { class: "sub-head" }, "Files it replaces") : null,
    mod.files.length ? h("pre", { class: "notes" }, mod.files.join("\n")) : null,
    mod.places ? h("h3", { class: "sub-head" }, "What it changes") : null,
    mod.places ? h("p", { class: "mod-note" }, `${mod.places === 1 ? "1 place" : mod.places + " places"} in the game's program. After a repair or update of FastballX it is off: switch it on again.`) : null,
    mod.parts && !hasParts(mod) ? h("h3", { class: "sub-head" }, "What it changes") : null,
    mod.parts && !hasParts(mod) ? h("p", { class: "mod-note" }, `${mod.parts === 1 ? "1 small part" : mod.parts + " small parts"} inside the game's files. The old parts are kept in "originals", so switching it off brings them back exactly.`) : null,
    ...Support.bottom(mod));
}

// ---- the parts of a mod: a switch for each and one for each group ----
const hasParts = (mod) => Array.isArray(mod.parts);   // for a mod that changes the game's data, "parts" is a number
const many = (n, one, more) => `${n} ${n === 1 ? one : more}`;
const listed = (names) => (names.length < 2 ? names.join("") : names.slice(0, -1).join(", ") + " and " + names[names.length - 1]);

function partSwitch(look, name, key, described, press) {
  return h("button", {
    class: "switch" + (look === "off" ? "" : " " + look), type: "button", role: "switch", "aria-checked": String(look === "on"),
    "aria-label": name, "aria-describedby": described.join(" "), "aria-disabled": busy ? "true" : null, "data-key": key, onclick: press,
    onkeydown: (ev) => { if (ev.repeat && (ev.key === " " || ev.key === "Enter")) ev.preventDefault(); },   // a held key switches once
  }, h("span", { "aria-hidden": "true" }, look === "mixed" ? "" : look.toUpperCase()), h("span", { class: "switch-knob" }));
}

function partRow(mod, p) {
  const id = "part-" + p.id, needs = p.needs.map((n) => mod.parts.find((q) => q.id === n)?.name ?? n);
  const problem = p.ready && p.problem;
  const remark = p.ready && !problem && p.remark;   // it runs, but something is missing
  const described = [id + "-about", needs.length ? id + "-needs" : null, problem ? id + "-problem" : null, remark ? id + "-remark" : null].filter(Boolean);
  return h("div", { class: "part-row" + (p.ready && p.on ? "" : " idle") },
    h("div", { class: "part-info" },
      h("div", { class: "part-name" }, p.name),
      h("div", { class: "part-about", id: id + "-about" }, p.about),
      needs.length ? h("div", { class: "part-about", id: id + "-needs" }, `Needs ${listed(needs)}.`) : null,
      problem ? h("div", { class: "part-problem", id: id + "-problem" }, "Did not start: " + problem) : null,
      remark ? h("div", { class: "part-remark", id: id + "-remark" }, remark) : null),
    p.ready ? partSwitch(p.on ? "on" : "off", p.name, "part:" + p.id, described, () => pressPart(mod.id, p.id))
      : h("span", { class: "part-later" }, "Coming later"));
}

/** The roster is a choice of one; it goes in and out with the mod. */
function rosterRow(mod) {
  const c = mod.rosters, now = c.options.find((o) => o.id === c.picked);
  return h("div", { class: "part-row roster-row" },
    h("div", { class: "part-info" },
      h("div", { class: "part-name", id: "roster-name" }, "Roster"),
      h("div", { class: "part-about", id: "roster-about" }, "Counts for franchises, careers and exhibitions you start from now on. Running saves keep their players."),
      h("div", { class: "ros-levels", role: "radiogroup", "aria-labelledby": "roster-name", "aria-describedby": "roster-about" }, ...c.options.map((o) => h("button", {
        class: "pill small" + (o === now ? " active" : ""), type: "button", role: "radio", "aria-checked": String(o === now), "aria-disabled": busy ? "true" : null,
        "data-key": "roster:" + o.id, onclick: () => pickRoster(mod, o),
      }, o.name)))));
}

async function pickRoster(mod, o) {
  if (busy || asking || o.id === mod.rosters.picked) return;
  busy = true; asked++; news = null; draw();
  say(`Putting in ${o.name} …`, "busy");
  try {
    await call("roster/choose", { id: o.id });
    news = () => [mod.mode === "off" ? `Roster: ${o.name}. It goes in once ${mod.name} is on.` : `Roster: ${o.name}. It counts for what you start from now on.`, ""];
  } catch (e) { news = () => [e.message, "error"]; }
  busy = false;
  await look();
}

function partGroup(mod, g) {
  const parts = mod.parts.filter((p) => p.group === g.id), ready = parts.filter((p) => p.ready), on = ready.filter((p) => p.on);
  if (!parts.length) return null;
  const look = !on.length ? "off" : on.length === ready.length ? "on" : "mixed", id = "group-" + g.id;
  const count = !ready.length ? "COMING LATER" : { on: "ALL ON", off: "ALL OFF", mixed: `${on.length} OF ${ready.length} ON` }[look];
  return h("div", { class: "part-group", role: "group", "aria-labelledby": id },
    h("div", { class: "part-head" },
      h("div", { class: "part-title" },
        h("h3", { class: "sub-head", id }, g.name),
        h("span", { class: "part-count", id: id + "-count" }, count)),
      ready.length ? partSwitch(look, "All of " + g.name, "group:" + g.id, [id + "-count"], () => pressGroup(mod.id, g.id)) : null),
    ...parts.map((p) => partRow(mod, p)), mod.rosters && g.id === "franchise" ? rosterRow(mod) : null);
}

function partsBox(mod) {
  const off = mod.mode === "off";
  return h("div", { class: "parts" + (off ? " mod-off" : "") + (busy ? " busy" : "") },
    h("p", { class: "mod-note" }, "We test with everything on."),
    mod.parts_problem ? h("p", { class: "mod-note warn" }, mod.parts_problem) : null,
    off ? h("p", { class: "mod-note" }, "The mod is off. What you set here counts once it is on.") : null,
    ...mod.groups.map((g) => partGroup(mod, g)).filter(Boolean));
}

/** The parts that are on and need one of `ids`, directly or through another part. */
function needing(mod, ids) {
  const found = new Set(ids);
  for (let before = -1; before !== found.size;) {
    before = found.size;
    for (const p of mod.parts) if (p.ready && p.on && p.needs.some((n) => found.has(n))) found.add(p.id);
  }
  return mod.parts.filter((p) => found.has(p.id) && !ids.includes(p.id));
}

/** Asks inside the page; true when the user presses `yes`. The focus starts on the button that changes nothing. */
function ask(title, text, yes) {
  asking = true;
  return new Promise((resolve) => {
    const box = $("ask"), close = (answer) => (ev) => { ev.preventDefault(); asking = false; box.close(); resolve(answer); };
    const no = h("button", { class: "btn ghost", type: "button", onclick: close(false) }, "CHANGE NOTHING");
    box.replaceChildren(h("div", { class: "card modal-box" },
      h("h2", { class: "card-title", id: "ask-title" }, title),
      h("p", { class: "modal-text", id: "ask-text" }, text),
      h("div", { class: "row-actions modal-actions" }, h("button", { class: "btn mint", type: "button", onclick: close(true) }, yes), no)));
    // Escape is read here: the dialog's own "close" event can come late, and would then answer the next question.
    box.onkeydown = (ev) => { if (ev.key === "Escape") close(false)(ev); };
    box.oncancel = close(false);
    box.showModal();
    no.focus();
  });
}

const modOf = (id) => state.mods.find((m) => m.id === id);

function pressPart(id, part) {
  const p = modOf(id)?.parts.find((q) => q.id === part);
  if (p) setParts(id, p.name, [part], !p.on, "part:" + part);
}

/** All of the group on; off when all of it is on already. */
function pressGroup(id, group) {
  const mod = modOf(id), g = mod?.groups.find((q) => q.id === group);
  if (!g) return;
  const ready = mod.parts.filter((p) => p.group === group && p.ready), on = ready.some((p) => !p.on);
  setParts(id, g.name, ready.filter((p) => p.on !== on).map((p) => p.id), on, "group:" + group, true);
}

async function setParts(id, name, ids, on, key, group = false) {
  if (busy || asking) return;
  const mod = modOf(id), others = on ? [] : needing(mod, ids);
  if (others.length) {
    const one = others.length === 1, names = listed(others.map((p) => p.name));
    const yes = await ask(`Switch off ${name}?`,
      `${names} ${one ? "needs" : "need"} ${group ? "parts of " : ""}${name}. ${one ? "It goes" : "They go"} off as well.`,
      group || !one ? "SWITCH ALL OFF" : "SWITCH BOTH OFF");
    $("detail").querySelector(`[data-key="${CSS.escape(key)}"]`)?.focus({ preventScroll: true });   // drawn again behind the question, perhaps
    if (!yes || busy) return;
  }
  const set = Object.fromEntries([...ids, ...others.map((p) => p.id)].map((part) => [part, on]));
  busy = true; asked++; news = null;
  for (const p of modOf(id)?.parts ?? []) if (p.id in set) p.on = on;   // shown at once; the look after it brings the program's word
  draw();
  try {
    const { also_on = [], also_off = [] } = await call("parts", { mod: id, set });
    const off = [...new Set([...others.map((p) => p.name), ...also_off])];
    const too = (names, word) => (names.length ? ` ${listed(names)} went ${word} as well.` : "");
    news = () => [`${name} is ${on ? "on" : "off"}.` + too(also_on, "on") + too(off, "off")
      + (modOf(id)?.mode === "off" ? ` It counts once ${mod.name} is on.` : state.game.running ? " The game is running: this counts from its next start." : ""), ""];
  } catch (e) { news = () => [e.message, "error"]; }
  busy = false;
  await look();
}

function draw(focus) {
  const had = document.activeElement?.dataset?.key, places = [$("detail"), document.querySelector("main")].map((el) => [el, el.scrollTop]);
  const shown = $("detail").dataset.mod;
  if (!state.mods.some((m) => m.id === picked)) picked = state.mods[0]?.id ?? null;
  const g = state.game, on = state.mods.filter((m) => m.mode !== "off");
  $("game").replaceChildren(...[["GAME FOLDER", g.folder || "Not found"], ["FASTBALLX", g.fastballx || "Not found"],
    ["GAME", g.running ? "Running" : "Closed"], ["MODS ON", on.map((m) => m.name).join(", ") || "None"]]
    .map(([k, v]) => h("div", { class: "gc-cell" }, h("div", { class: "gc-k" }, k), h("div", { class: "gc-v", title: v }, v))));
  $("count").textContent = `${on.length} OF ${state.mods.length} ON`;
  $("error").hidden = !g.problem;
  $("error").textContent = g.problem || "";
  $("list").classList.toggle("busy", busy);
  $("list").replaceChildren(...(state.mods.length ? state.mods.map(row) : [h("div", { class: "list-empty" }, "No mods in the mods folder.")]));
  $("nav-music").hidden = !state.mods.some((m) => m.music);
  const mod = state.mods.find((m) => m.id === picked);
  $("detail").replaceChildren(...(mod ? [detail(mod)] : []));
  $("play").disabled = busy || !!g.running;
  $("detail").dataset.mod = picked ?? "";
  if (shown === $("detail").dataset.mod) for (const [el, top] of places) el.scrollTop = top;
  else $("detail").scrollTop = 0;
  if (focus) $("list").querySelector(".focused")?.focus();
  else if (had) document.querySelector(`[data-key="${CSS.escape(had)}"]`)?.focus({ preventScroll: true });
}

function pick(id) { picked = id; draw(true); }

function rowKey(ev, mod) {
  if (ev.altKey || ev.ctrlKey || ev.metaKey || ev.target !== ev.currentTarget) return;
  if (ev.key === " " || ev.key === "Enter") { ev.preventDefault(); if (!ev.repeat) toggle(mod); return; }
  const at = state.mods.indexOf(mod);
  const to = { ArrowUp: at - 1, ArrowDown: at + 1, Home: 0, End: state.mods.length - 1 }[ev.key];
  if (to === undefined) return;
  ev.preventDefault();
  if (state.mods[to]) pick(state.mods[to].id);
}

for (const what of ["pointerdown", "keydown"]) addEventListener(what, () => { kept = false; }, true);

async function look() {
  const nr = ++asked;
  let fresh = null, problem = null;
  try { fresh = await call("state"); } catch (e) { problem = e.message; }
  for (const m of fresh?.mods ?? []) {
    if (m.parts_note && m.parts_note !== noted[m.id]) notes.push(m.parts_note);
    noted[m.id] = m.parts_note;
  }
  if (nr !== asked) return;
  if (fresh) state = fresh;
  const g = state.game, said = news;
  news = null;
  if (said) say(...said());
  else if (problem) say(problem, "error");
  else if (kept) { /* still being read */ }
  else if (g.running) say(state.mods.some(hasParts) ? "The game is running. Parts you switch now count from its next start. Close it before you switch other mods."
    : "The game is running. Close it before you switch mods that change files or game code.");
  else say(g.last || "Ready.", g.last ? "error" : "");
  draw();
}

async function toggle(mod) {
  if (busy) return;
  const on = mod.mode === "off";
  busy = true; asked++; news = null; picked = mod.id; draw(true);
  say(`Switching ${mod.name} ${on ? "on" : "off"} …`, "busy");
  let said = null;
  try { const n = (await call("switch", { id: mod.id, on })).count; said = [`${mod.name} is ${on ? "on" : "off"}. ` + (mod.files.length ? `${n} ${n === 1 ? "file" : "files"} changed and checked.`
      : mod.places ? `${n} ${n === 1 ? "place" : "places"} in the game's program changed and checked.`
      : mod.parts && !hasParts(mod) ? `${n} ${n === 1 ? "part" : "parts"} of the game's files changed and checked.` : "It counts from the next time you press PLAY."), ""]; }
  catch (e) { said = [e.message, "error"]; }
  busy = false;
  if (on && said[1]) said = await Support.swap(mod, said);
  news = () => said;
  await look();
  $("list").querySelector(".focused")?.focus();
}

$("refresh").onclick = look;
$("folder").onclick = () => call("folder", {}).catch((e) => say(e.message, "error"));
$("fastballx").onclick = () => call("fastballx", {}).catch((e) => say(e.message, "error"));
$("play").onclick = async () => {
  if (busy) return;
  Music.stop();   // before the game starts
  busy = true; asked++; news = null; draw();
  say("Starting the game …", "busy");
  let problem = null;
  try { await call("play", {}); } catch (e) { problem = e.message; }
  busy = false;
  if (problem) news = () => [problem, "error"];
  await look();
};
// While the game runs only that is asked, so its files are not read beside it; after it, everything is looked at again.
async function check() {
  if (busy) return;
  if (state.game.running && await call("running").then((r) => r.running, () => true)) return;
  if (!busy) look();
}
// A fade along the card's bottom edge while more of it is below.
const more = () => $("detail").classList.toggle("more-below", $("detail").scrollHeight - $("detail").scrollTop - $("detail").clientHeight > 4);
$("detail").addEventListener("scroll", more, { passive: true });
new ResizeObserver(more).observe($("detail"));
new MutationObserver(more).observe($("detail"), { childList: true });
window.addEventListener("focus", check);
setInterval(() => { if (state.game.running && !document.hidden) check(); }, 5000);
setInterval(() => fetch("alive").catch(() => {}), 5000);   // the program ends when nobody asks any more
look().then(() => $("list").querySelector(".focused")?.focus());
