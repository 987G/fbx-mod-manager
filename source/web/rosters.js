"use strict";
/* ROSTERS, after the Switch manager's rosters.js: clubs by level, a club's players, a player's values, and trades. Two ways:
 * the roster new saves start with (the changes are kept beside it; USE THIS ROSTER builds the mod "My roster" from them),
 * and the players inside a running save (kept in this page until WRITE INTO THE SAVE). Loaded before app.js. */
const Rosters = (() => {
  const el = (id) => document.getElementById(id);
  const LEVELS = ["MLB", "AAA", "AA", "A+", "NO CLUB"];
  const POS = ["R", "L", "S"];
  const ros = { data: null, level: "MLB", club: null, man: null, player: null, query: "", trade: null, said: ["", ""], busy: false,
    way: "new", saves: null, save: null, pending: new Map(), undo: false, typed: null, naming: null };   // pending: a player's row -> what to write for him; typed: a name not kept yet
  const running = () => ros.way === "save";
  const key = (p) => (running() ? "row " + p.row : p.number + " " + p.last), manOf = (p) => ({ number: p.number, last: p.last });
  const find = (man) => ros.data.players.find((p) => key(p) === key(man));
  const nameOf = (p) => `${p.first} ${p.shown}`;

  /** The players of the save that is picked, with what waits to be written. */
  async function loadSave() {
    try {
      ros.saves = (await call("running/list", {})).saves;
      if (!ros.saves.some((s) => s.id === ros.save)) { ros.save = ros.saves[0]?.id ?? null; ros.pending.clear(); }
      ros.data = null;
      if (ros.save) {
        ros.said = ["Opening the save …", ""];
        render();
        ros.data = await call("running/open", { id: ros.save });
        ros.said = ["", ""];
        for (const p of ros.data.players) if (ros.pending.has(p.row)) show(p);
      }
    } catch (e) { ros.data = null; ros.said = [e.message, "bad"]; }
  }
  /** Puts the waiting values of a player into his row of the list. */
  function show(p) {
    const v = ros.pending.get(p.row)?.values ?? {};
    p.changed = ros.pending.has(p.row);
    p.first = v.FIRST_NAME ?? p.first; p.shown = v.LAST_NAME ?? p.shown; p.jersey = v.JERSEY ?? p.jersey; p.bats = v.BATS ?? p.bats; p.throws = v.THROWS ?? p.throws;
  }
  async function playerOf(p) {
    if (!running()) return call("roster/player", { man: manOf(p) });
    const d = await call("running/player", { id: ros.save, row: p.row });
    d.now = { ...d.was, ...ros.pending.get(p.row)?.values };
    return d;
  }
  async function load() {
    if (running()) {
      const kept = ros.said;
      await loadSave();
      if (ros.data) ros.said = kept;
      if (ros.data && ros.man) { try { ros.player = find(ros.man) ? await playerOf(ros.man) : null; } catch { ros.player = null; } }
      render();
      return;
    }
    try { ros.data = await call("roster", {}); } catch (e) { ros.data = null; ros.said = [e.message, "bad"]; }
    if (ros.data && ros.man) {
      try { ros.player = find(ros.man) ? await playerOf(ros.man) : null; } catch { ros.player = null; }
    }
    render();
  }
  async function send(what, body, done) {
    if (ros.busy || busy) return false;
    ros.busy = busy = true;
    let ok = true;
    try { ros.said = [done(await call(what, body)), "ok"]; } catch (e) { ros.said = [e.message, "bad"]; ok = false; }
    ros.busy = busy = false;
    await load();
    return ok;
  }
  async function pickMan(p) {
    if (ros.trade) {
      const a = ros.trade;
      ros.trade = null;
      await send("roster/trade", { a: manOf(a), b: manOf(p) }, () => `${nameOf(a)} and ${nameOf(p)} change clubs.`);
      return;
    }
    ros.man = p; ros.said = ["", ""];
    try { ros.player = await playerOf(p); } catch (e) { ros.player = null; ros.said = [e.message, "bad"]; }
    render();
  }

  // ---- left: clubs
  const row = (cls, lit, k, press, ...kids) => h("button", { class: "ros-row" + (lit ? " lit" : ""), type: "button", "data-key": k, onclick: press }, ...kids);
  function playerRow(p, role) {
    return row("", ros.man && key(ros.man) === key(p), "ros-player:" + key(p), () => pickMan(p),
      h("span", { class: "ros-pos" }, role || p.pos), h("span", { class: "ros-num" }, "#" + p.jersey), h("span", { class: "ros-name" }, nameOf(p)),
      h("span", { class: "ros-meta" }, `${p.bats}/${p.throws} · ${p.overall}`), p.changed ? h("span", { class: "part" }, "CHANGED") : null);
  }
  function clubsPanel() {
    const d = ros.data, many = (n, one) => `${n} ${one}${n === 1 ? "" : "s"}`;
    const search = h("input", { class: "code-search", type: "search", placeholder: "Search clubs and players", spellcheck: "false", "aria-label": "Search clubs and players", "data-key": "ros-search", value: ros.query });
    search.oninput = () => { ros.query = search.value; render(); };
    const levels = h("div", { class: "ros-levels" }, ...LEVELS.map((lv) => h("button", { class: "pill small" + (ros.level === lv && !ros.query ? " active" : ""), type: "button", "data-key": "ros-level:" + lv,
      onclick: () => { ros.level = lv; ros.query = ""; if (lv === "NO CLUB") ros.club = null; render(); } }, lv)));
    const club = (c) => row("", ros.club === c.t, "ros-club:" + c.t, () => { ros.club = c.t; render(); }, h("span", { class: "ros-name" }, c.full), h("span", { class: "ros-meta" }, c.short));
    const words = ros.query.trim().toLowerCase();
    let rows;
    if (words) {
      rows = [...d.clubs.filter((c) => c.full.toLowerCase().includes(words)).map(club), ...d.players.filter((p) => nameOf(p).toLowerCase().includes(words)).slice(0, 60).map((p) => playerRow(p))];
      if (!rows.length) rows = [h("div", { class: "list-empty" }, "Nothing found.")];
    } else rows = ros.level === "NO CLUB" ? d.players.filter((p) => p.club === null).sort((a, b) => b.overall - a.overall).map((p) => playerRow(p)) : d.clubs.filter((c) => c.level === ros.level).map(club);
    if (running()) return h("section", { class: "panel ros-teams" }, ...head(many(ros.pending.size, "PLAYER")),
      h("div", { class: "ros-saving" }, h("label", { for: "ros-base" }, "SAVE"), saveSelect()), search, levels, h("div", { class: "ros-list" }, ...rows), saveFoot());
    const base = h("select", { id: "ros-base", onchange: (ev) => send("roster/base", { id: ev.target.value }, () => "Your changes are shown on this roster now.") }, ...d.bases.map((b) => h("option", { value: b.id }, b.name)));
    base.value = d.base;
    return h("section", { class: "panel ros-teams" },
      ...head(many(d.changes, "CHANGE")),
      h("div", { class: "ros-saving" }, h("label", { for: "ros-base" }, "START FROM"), base), nameRow(), search, levels, h("div", { class: "ros-list" }, ...rows),
      d.trades.length ? h("div", { class: "ros-trades" }, h("h3", { class: "ros-h" }, "TRADES"), ...d.trades.map(([a, b], n) => h("div", {},
        h("span", {}, `${find(a) ? nameOf(find(a)) : a.last} for ${find(b) ? nameOf(find(b)) : b.last}`),
        h("button", { class: "btn ghost small", type: "button", "data-key": "ros-untrade:" + n, onclick: () => send("roster/untrade", { at: n }, () => "The trade is taken back.") }, "TAKE BACK")))) : null,
      d.newer ? h("p", { class: "mod-note warn lib-hint" }, `${d.bases.find((b) => b.id === d.base)?.name ?? "The roster"} was updated. Press USE THIS ROSTER to get your changes on the new version.`) : null,
      ...d.notes.map((n) => h("p", { class: "mod-note warn lib-hint" }, n)),
      h("div", { class: "ros-foot" },
        h("p", { class: "field-hint" }, "Close the game first. It counts for what you start after that; running saves keep their players."),
        h("button", { class: "btn mint", type: "button", "data-key": "ros-use", onclick: useIt }, d.on && !d.waiting && !d.newer ? "PUT IT IN AGAIN" : "USE THIS ROSTER"),
        h("div", { class: "form-msg " + ros.said[1], role: "status" }, ros.said[0])));
  }
  const NAME_RULE = "Use letters, numbers, spaces and - ' . , & ( ) + only, up to 30 characters.";
  /** The same rule as in the program, which has the last word. */
  const nameFits = (text) => { const t = text.replace(/ +/g, " ").trim(); return !t || (t.length <= 30 && /^[A-Za-z\u00c0-\u024f0-9 \-'.,&()+]+$/.test(t) && !/[\u00d7\u00f7]/.test(t) && /[A-Za-z\u00c0-\u024f0-9]/.test(t)); };
  function nameRow() {
    const field = h("input", { id: "ros-name", class: "ros-name-field", type: "text", maxlength: "30", spellcheck: "false", autocomplete: "off", placeholder: "My roster", "aria-describedby": "ros-name-said", "data-key": "ros-name", value: ros.typed ?? ros.data.name });
    const said = h("p", { class: "ros-name-said", id: "ros-name-said", role: "status" });
    const tell = (text) => { said.textContent = text; said.hidden = !text; field.setAttribute("aria-invalid", String(!!text)); };
    tell(nameFits(field.value) ? "" : NAME_RULE);
    field.oninput = () => { ros.typed = field.value; tell(nameFits(field.value) ? "" : NAME_RULE); };
    field.onkeydown = (ev) => { if (ev.key === "Enter") field.blur(); };
    // kept quietly, without drawing the page again: a press on a button right after it must not get lost
    field.onchange = () => { if (nameFits(field.value)) ros.naming = keepName(field.value).then((name) => { field.value = name; }, (e) => tell(e.message)); };
    return h("div", { class: "ros-naming" }, h("div", { class: "ros-saving" }, h("label", { for: "ros-name" }, "NAME"), field), said);
  }
  async function keepName(text) {
    const { name } = await call("roster/name", { name: text });
    ros.data.name = name;
    ros.typed = null;
    return name;
  }

  /** The title and the choice between the two ways. */
  const head = (count) => [h("div", { class: "panel-head" }, h("h2", { class: "panel-h" }, "ROSTERS"), h("span", { class: "panel-count" }, count.toUpperCase())),
    h("div", { class: "ros-levels" }, ...[["new", "FOR NEW SAVES"], ["save", "IN A RUNNING SAVE"]].map(([way, label]) => h("button", { class: "pill small" + (ros.way === way ? " active" : ""), type: "button",
      "data-key": "ros-way:" + way, "aria-pressed": String(ros.way === way), onclick: () => change(way) }, label))),
    h("p", { class: "lib-hint" }, running() ? "You change players inside a franchise or career you are playing. Clubs, contracts and statistics stay as they are. New: try it on a save you can spare first. Your saves are backed up before every change."
      : "Your changes make a roster of your own. The one you start from stays as it is.")];
  /** Leaves what is not written yet only when the player says so. */
  async function leave() {
    if (!ros.pending.size) return true;
    if (!await ask("Leave these changes?", "Your changes to this save are not written yet. They are lost if you go on.", "GO ON")) return false;
    ros.pending.clear();
    return true;
  }
  async function change(way) {
    if (ros.way === way || ros.busy || busy || !await leave()) return;
    Object.assign(ros, { way, data: null, man: null, player: null, club: null, trade: null, query: "", level: "MLB", undo: false, said: ["", ""] });
    render();
    await load();
  }
  function saveSelect() {
    const s = h("select", { id: "ros-base", onchange: async () => {
      const id = s.value;
      if (!await leave()) { s.value = ros.save; return; }
      Object.assign(ros, { save: id, man: null, player: null, undo: false, said: ["", ""] });
      await load();
    } }, ...(ros.saves ?? []).map((x) => h("option", { value: x.id }, x.name)));
    s.value = ros.save ?? "";
    return s;
  }
  const saveFoot = () => h("div", { class: "ros-foot" },
    h("p", { class: "field-hint" }, "Close the game and FastballX first. The manager backs up your saves before it writes."),
    ros.pending.size ? h("button", { class: "btn mint", type: "button", "data-key": "ros-write", onclick: writeSave }, "WRITE INTO THE SAVE") : null,
    ros.undo && !ros.pending.size ? h("button", { class: "btn ghost", type: "button", "data-key": "ros-undo", onclick: undo }, "UNDO") : null,
    h("div", { class: "form-msg " + ros.said[1], role: "status" }, ros.said[0]));
  async function writeSave() {
    const changes = [...ros.pending.values()], n = changes.length;
    ros.said = ["Writing into the save …", ""];
    render();
    if (await send("running/write", { id: ros.save, changes }, () => `${n} ${n === 1 ? "player is" : "players are"} changed in the save.`)) {
      ros.pending.clear();
      ros.undo = true;
      const said = ros.said;
      await load();
      ros.said = said;
      render();
    }
  }
  async function undo() {
    if (!await ask("Take the last change back?", "All your saves go back to how they were right before it. If you have played since, that is gone too; it is kept in a backup.", "TAKE IT BACK")) return;
    if (await send("running/undo", {}, () => "The change is taken back.")) { ros.undo = false; render(); }
  }
  async function useIt() {
    await ros.naming;
    const typed = el("ros-name")?.value ?? ros.data.name;
    if (!nameFits(typed)) { ros.said = [NAME_RULE, "bad"]; render(); el("ros-name")?.focus(); return; }
    if (typed !== ros.data.name) { try { await keepName(typed); } catch (e) { ros.said = [e.message, "bad"]; render(); el("ros-name")?.focus(); return; } }
    ros.said = ["Building your roster …", ""];
    render();
    const name = ros.data.name, ok = await send("roster/use", {}, (r) => [`${name} is on.`, ...r.notes].join(" "));
    if (ok) look();
  }

  // ---- middle: a club
  function clubPanel() {
    const club = ros.data.clubs.find((c) => c.t === ros.club);
    if (!club) return h("section", { class: "panel ros-team" }, h("div", { class: "list-empty" }, "Pick a club."));
    const men = ros.data.players.filter((p) => p.club === club.t).sort((a, b) => a.slot - b.slot);
    const role = (p) => (p.slot < 5 ? "SP" : p.slot === 5 ? "CP" : "RP");
    const part = (head, list, name) => [h("h3", { class: "ros-h" }, head), h("div", { class: "ros-roster" }, ...list.map((p) => playerRow(p, name?.(p))))];
    return h("section", { class: "panel ros-team" }, h("div", { class: "panel-head" }, h("h2", { class: "panel-h" }, club.full.toUpperCase()), h("span", { class: "panel-count" }, club.level)),
      ros.trade ? h("p", { class: "mod-note lib-hint" }, `Pick the ${ros.trade.pos} who comes for ${nameOf(ros.trade)}, from any club.`) : null,
      ...part("PITCHERS", men.filter((p) => p.slot < 30), role), ...part("POSITION PLAYERS", men.filter((p) => p.slot >= 30)));
  }

  // ---- right: a player
  /** Notes values for the save, after the rules the program has too. */
  async function keep(p, d, values) {
    const bad = Object.entries(values).find(([f, v]) => (["FIRST_NAME", "LAST_NAME"].includes(f) ? !v || v.length > 15 || /[^\x20-\xff]/.test(v) : ["BATS", "THROWS"].includes(f) ? false
      : !Number.isInteger(v) || v < (f === "HEIGHT" ? 60 : 0) || v > (f === "HEIGHT" ? 90 : 99)));
    if (bad) { ros.said = [bad[0].endsWith("NAME") ? "A name has 1 to 15 plain letters." : bad[0] === "HEIGHT" ? "The height goes from 60 to 90 inches." : "Type whole numbers from 0 to 99.", "bad"]; render(); return; }
    if ("POTENTIAL" in values && values.POTENTIAL < d.overall) { ros.said = ["The potential cannot be below the overall.", "bad"]; render(); return; }
    const all = { ...ros.pending.get(p.row)?.values, ...values };
    for (const f of Object.keys(all)) if (all[f] === d.was[f]) delete all[f];
    forget(p, d);
    if (Object.keys(all).length) ros.pending.set(p.row, { row: p.row, number: p.number, last: p.last, values: all });
    show(p);
    ros.player = await playerOf(p);
    ros.said = [`${nameOf(p)} is noted. WRITE INTO THE SAVE puts it in.`, ""];
    render();
  }
  function forget(p, d) {
    ros.pending.delete(p.row);
    Object.assign(p, { first: d.was.FIRST_NAME, shown: d.was.LAST_NAME, jersey: d.was.JERSEY, bats: d.was.BATS, throws: d.was.THROWS, changed: false });
  }
  function playerPanel() {
    const p = ros.man && find(ros.man), d = ros.player;
    if (!p || !d) return h("aside", { class: "panel ros-player" }, h("div", { class: "list-empty" }, "Pick a player."));
    const changed = (field) => (d.now[field] !== d.was[field] ? "changed" : "");
    const title = (field) => (changed(field) ? (running() ? "In the save: " : "In the roster itself: ") + d.was[field] : null);
    const number = (field, label, min, max) => h("div", { class: "field ros-n" }, h("label", { for: "ros-" + field }, label),
      h("input", { type: "number", id: "ros-" + field, "data-field": field, min, max, value: d.now[field], class: changed(field), title: title(field) }));
    const text = (field, label) => h("div", { class: "field ros-wide" }, h("label", { for: "ros-" + field }, label),
      h("input", { type: "text", id: "ros-" + field, "data-field": field, maxlength: "15", spellcheck: "false", value: d.now[field], class: changed(field), title: title(field) }));
    const hand = (field, label, hands) => {
      const s = h("select", { id: "ros-" + field, "data-field": field, class: changed(field), title: title(field) }, ...hands.map((v) => h("option", { value: v }, v)));
      s.value = d.now[field];
      return h("div", { class: "field ros-n" }, h("label", { for: "ros-" + field }, label), s);
    };
    const pitching = ["STAMINA", "PITCHING_CLUTCH", "HITS_PER_BF", "HITS_PER_BF_RGHT", "HR_PER_BF", "K_PER_BF_LEFT", "K_PER_BF_RIGHT", "BB_PER_BF"];
    const own = (f) => pitching.includes(f) === (p.pos === "P") || ["POTENTIAL", "DURABILITY"].includes(f);
    const save = async (ev) => {
      ev.preventDefault();
      const values = {};
      for (const i of ev.target.querySelectorAll("[data-field]")) {
        const v = i.type === "number" ? (/^\d+$/.test(i.value) ? Number(i.value) : i.value) : i.value.trim();
        if (v !== d.now[i.dataset.field]) values[i.dataset.field] = v;
      }
      if (!Object.keys(values).length) { ros.said = ["Nothing was changed.", ""]; render(); return; }
      if (("FIRST_NAME" in values || "LAST_NAME" in values) && !await ask("Change the name?",
        `Simulation++ knows real players by their name. If ${nameOf(p)} gets another one, the real pitches and the real swing are lost.`, "CHANGE THE NAME")) return;
      if (running()) { await keep(p, d, values); return; }
      send("roster/edit", { man: manOf(p), values }, () => `${nameOf(p)} is changed. USE THIS ROSTER puts it into the game.`);
    };
    const club = ros.data.clubs.find((c) => c.t === p.club);
    return h("aside", { class: "panel ros-player" },
      h("div", { class: "panel-head" }, h("h2", { class: "panel-h" }, nameOf(p).toUpperCase()), h("span", { class: "panel-count" }, `${p.pos} · #${p.jersey} · ${p.overall}`)),
      h("p", { class: "lib-hint" }, club ? club.full : "No club"),
      h("form", { class: "ros-grid", autocomplete: "off", novalidate: "", onsubmit: save },
        text("FIRST_NAME", "First name"), text("LAST_NAME", "Last name"), number("JERSEY", "Number", 0, 99), hand("BATS", "Bats", POS), hand("THROWS", "Throws", POS.slice(0, 2)), number("HEIGHT", "Height (inches)", 60, 90),
        ...ros.data.fields.filter(([f]) => own(f)).map(([f, label]) => number(f, label, 0, 99)),
        state.mods.some((m) => m.name.startsWith("Simulation++")) ? h("p", { class: "field-hint ros-wide" }, p.pos === "P"
          ? "With Simulation++, a real pitcher's speed, break and pitches come from real life. Ratings you change count on top of the MLB numbers."
          : "With Simulation++, real players start from their MLB numbers. A higher rating counts on top of them.") : null,
        h("p", { class: "field-hint ros-wide" }, running() ? "The overall in the save stays as it is until the game works it out again." : "The game works out the overall itself from the ratings when it loads a roster."),
        h("button", { class: "btn mint small", type: "submit", "data-key": "ros-save" }, "SAVE PLAYER")),
      h("div", { class: "lib-bar" },
        club && !running() ? h("button", { class: "btn ghost small", type: "button", "data-key": "ros-trade", onclick: () => { ros.trade = ros.trade ? null : p; render(); } }, ros.trade ? "STOP THE TRADE" : "TRADE THIS PLAYER") : null,
        Object.keys(d.now).some(changed) ? h("button", { class: "btn ghost small", type: "button", "data-key": "ros-forget", onclick: async () => {
          if (running()) { forget(p, d); ros.player = await playerOf(p); ros.said = [`${nameOf(p)} is back to how it was.`, ""]; render(); } else send("roster/forget", { man: manOf(p) }, () => `${nameOf(p)} is back to how it was.`);
        } }, "PUT THIS PLAYER BACK") : null));
  }

  function render() {
    const root = el("rosters-root"), focus = document.activeElement?.dataset?.key, tops = [...root.children].map((c) => [c.scrollTop, c.querySelector(".ros-list")?.scrollTop ?? 0]);
    if (!ros.data) {
      const none = running() && ros.saves && !ros.saves.length;
      root.replaceChildren(h("section", { class: "panel ros-teams" }, ...head(""), running() && ros.saves?.length ? h("div", { class: "ros-saving" }, h("label", { for: "ros-base" }, "SAVE"), saveSelect()) : null,
        h("p", { class: "lib-hint " + (ros.said[1] === "bad" ? "mod-note warn" : ""), role: "status" }, none ? "There is no franchise or career in your saves." : ros.said[0] || "Reading the rosters …")));
      return;
    }
    root.replaceChildren(clubsPanel(), clubPanel(), playerPanel());
    [...root.children].forEach((c, n) => { if (!tops[n]) return; c.scrollTop = tops[n][0]; const list = c.querySelector(".ros-list"); if (list) list.scrollTop = tops[n][1]; });
    if (focus) {
      const again = root.querySelector(`[data-key="${CSS.escape(focus)}"]`);
      again?.focus({ preventScroll: true });
      if (again?.type === "search") again.setSelectionRange(again.value.length, again.value.length);
    }
  }
  return { open: () => { if (!ros.pending.size) ros.said = ["", ""]; render(); return load(); } };
})();
