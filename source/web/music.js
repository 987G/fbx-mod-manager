"use strict";
/* MUSIC+, after the Switch manager's music.js: songs of the player's own for batters, relievers, the Road to the Show
 * player and the clubs' parks, and where each song starts. Shown only with a mod that plays them. Loaded before app.js. */
const Music = (() => {
  const el = (id) => document.getElementById(id);
  const LABEL = { walkup: "Walk-up", entrance: "Coming in to pitch", homer: "Home run", inning: "Between innings" };
  // The moments the page offers: those that have been heard or measured in a real game. All four: "walkup", "homer", "entrance", "inning".
  const PLAYED = ["walkup", "homer", "entrance", "inning"];
  const WHEN = { walkup: "when a batter walks up", entrance: "when a reliever comes in", homer: "for a home run", inning: "between innings" };
  const mu = { data: null, club: null, man: null, query: "", song: null, said: ["", ""], busy: false };
  const audio = new Audio();
  let loaded = null;   // the song in `audio`

  const title = (file) => file.replace(/\.mp3$/i, "");
  const tenths = (s) => Math.max(0, Math.round(s * 10));
  const clock = (s) => { const t = tenths(s); return `${Math.floor(t / 600)}:${String(Math.floor(t / 10) % 60).padStart(2, "0")}.${t % 10}`; };
  const nameOf = (p) => `${p.first} ${p.shown}`;
  const start = (file) => mu.data.starts[file] ?? 0;
  const same = (a, b) => a.number === b.number && a.last === b.last;
  const songsOf = (whose) => (whose === "rtts" ? mu.data.rtts : whose.man ? mu.data.player_songs.find((x) => same(x, whose.man))?.songs : mu.data.club_songs[whose.club]) ?? {};

  async function load() {
    try { mu.data = await call("music", {}); } catch (e) { mu.data = null; mu.said = [e.message, "bad"]; }
    if (mu.data && !mu.data.songs.includes(mu.song)) mu.song = null;
    render();
  }
  async function send(what, body, text) {
    if (mu.busy) return;
    mu.busy = true;
    try { await call(what, body); mu.said = [text, "ok"]; } catch (e) { mu.said = [e.message, "bad"]; }
    mu.busy = false;
    await load();
  }
  let wish = 0, watch = null;   // which PLAY counts; the look whether a game was started
  const stop = () => { wish++; clearInterval(watch); audio.pause(); };
  /** A game that starts while a song plays here ends the song, also one that was not started with the manager's PLAY. */
  function watchGame() {
    clearInterval(watch);
    if (state.game.running) return;   // it runs already: the player listens on purpose
    watch = setInterval(async () => {
      if (audio.paused) { clearInterval(watch); return; }
      if (!await call("running").then((r) => r.running, () => false) || audio.paused) return;
      stop();
      look();
    }, 1000);
  }
  const plays = (file) => loaded === file && !audio.paused && !audio.ended;
  /** The big number runs along with the song; without sound it is the saved start. */
  function tick() {
    const big = el("mu-clock"), here = document.querySelector('[data-key="mu-start:here"]');
    if (!big) return;
    const on = plays(mu.song);
    big.textContent = clock(on ? Math.floor(audio.currentTime * 10) / 10 : start(mu.song));
    big.classList.toggle("running", on);
    if (here) here.disabled = !on;
  }
  let timer = null;
  for (const what of ["play", "playing", "pause", "ended", "seeked"]) audio.addEventListener(what, () => {
    clearInterval(timer);
    timer = audio.paused || audio.ended ? null : setInterval(tick, 50);
    tick();
  });
  /** Saves where a song starts. The page shows it at once and the sound goes on; of quick presses the last one counts. */
  let saving = null, next = null;
  function setStart(file, seconds) {
    const to = tenths(seconds) / 10;
    if (to) mu.data.starts[file] = to; else delete mu.data.starts[file];
    mu.said = [`${title(file)} starts at ${clock(to)}.`, "ok"];
    render();
    next = { song: file, seconds: to };
    saving ??= (async () => {
      while (next) {
        const body = next;
        next = null;
        try { await call("music/start", body); } catch (e) { mu.said = [e.message, "bad"]; next = null; await load(); }
      }
      saving = null;
    })();
    return to;
  }
  /** Plays a song from its start, or from `at`. */
  async function play(file, at) {
    const mine = ++wish;
    try {
      if (loaded !== file) {
        const reply = await fetch("song?name=" + encodeURIComponent(file));
        if (!reply.ok) throw new Error(`${file} cannot be read.`);
        const sound = await reply.blob();
        if (mine !== wish) return;   // stopped, or another song, while it was read
        if (audio.src) URL.revokeObjectURL(audio.src);
        audio.src = URL.createObjectURL(sound);
        loaded = file;
      }
      audio.currentTime = at ?? start(file);
      await audio.play();
      if (mine === wish) watchGame();
    } catch (e) { if (mine !== wish) return; loaded = null; mu.said = [e.message, "bad"]; render(); }
  }

  /** One moment with its songs, and a choice to add another. */
  function role(whose, name, who) {
    const mine = songsOf(whose)[name] ?? [], set = (songs, text) => send("music/pick", { whose, role: name, songs }, text), k = JSON.stringify(whose) + name;
    const add = h("select", { "aria-label": `Add a song: ${LABEL[name]}, ${who}`, "data-key": "mu-add:" + k, onchange: () => set([...mine, add.value], `${title(add.value)} plays for ${who}.`) },
      h("option", { value: "" }, mu.data.songs.length ? "Add a song …" : "No songs in the folder yet"), ...mu.data.songs.filter((s) => !mine.includes(s)).map((s) => h("option", { value: s }, title(s))));
    add.disabled = !mu.data.songs.length;
    return h("div", { class: "mu-role" }, h("div", { class: "ros-h" }, LABEL[name].toUpperCase()),
      ...mine.map((s) => h("div", { class: "mu-song" }, h("button", { class: "ros-row" + (mu.song === s ? " lit" : ""), type: "button", "data-key": "mu-song:" + k + s, onclick: () => { mu.song = s; render(); } },
        h("span", { class: "ros-name" }, title(s)), h("span", { class: "ros-meta" }, mu.data.songs.includes(s) ? "starts at " + clock(start(s)) : "not in the folder")),
      h("button", { class: "btn ghost small", type: "button", "aria-label": `Take ${title(s)} away`, "data-key": "mu-off:" + k + s, onclick: () => set(mine.filter((x) => x !== s && mu.data.songs.includes(x)), `${title(s)} is taken away.`) }, "REMOVE"))),
      add);
  }

  function left() {
    const d = mu.data, words = mu.query.trim().toLowerCase();
    const search = h("input", { class: "code-search", type: "search", placeholder: "Search clubs and players", "aria-label": "Search clubs and players", "data-key": "mu-search", value: mu.query });
    search.oninput = () => { mu.query = search.value; render(); };
    const club = (c) => h("button", { class: "ros-row" + (mu.club === c.t && !mu.man ? " lit" : ""), type: "button", "data-key": "mu-club:" + c.t, onclick: () => { mu.club = c.t; mu.man = null; render(); } }, h("span", { class: "ros-name" }, c.full), d.club_songs[c.t] ? h("span", { class: "part" }, "SONGS") : null);
    const rows = words ? [...d.clubs.filter((c) => c.full.toLowerCase().includes(words)).map(club), ...d.players.filter((p) => nameOf(p).toLowerCase().includes(words)).slice(0, 60).map(player)] : d.clubs.filter((c) => c.level === "MLB").map(club);
    return h("section", { class: "panel ros-teams" }, h("div", { class: "panel-head" }, h("h2", { class: "panel-h" }, "MUSIC+"), h("span", { class: "panel-count" }, `${d.songs.length} ${d.songs.length === 1 ? "SONG" : "SONGS"}`)),
      h("p", { class: "lib-hint" }, `Your songs play for the home club ${listed(PLAYED.map((r) => WHEN[r]))}. Put MP3s into the songs folder, then pick them here. All of this is new and still being tested.`),
      h("div", { class: "lib-bar" }, h("button", { class: "btn mint small", type: "button", "data-key": "mu-folder", onclick: () => call("open", { what: "songs" }).catch((e) => { mu.said = [e.message, "bad"]; render(); }) }, "OPEN SONGS FOLDER"),
        h("button", { class: "btn ghost small", type: "button", "data-key": "mu-again", onclick: load }, "LOOK AGAIN")),
      h("button", { class: "ros-row mu-rtts" + (mu.man === "rtts" ? " lit" : ""), type: "button", "data-key": "mu-rtts", onclick: () => { mu.man = "rtts"; render(); } }, h("span", { class: "ros-name" }, "Your Road to the Show player"), Object.keys(d.rtts).length ? h("span", { class: "part" }, "SONGS") : null),
      search, h("div", { class: "ros-list" }, ...rows),
      h("div", { class: "ros-foot" }, h("p", { class: "field-hint" }, "Changes play from the next game you start with PLAY."), h("div", { class: "form-msg " + mu.said[1], role: "status" }, mu.said[0])));
  }
  function player(p) {
    return h("button", { class: "ros-row" + (mu.man !== "rtts" && mu.man && same(mu.man, p) ? " lit" : ""), type: "button", "data-key": "mu-man:" + p.row, onclick: () => { mu.man = p; if (p.club !== null) mu.club = p.club; render(); } },
      h("span", { class: "ros-pos" }, p.pos), h("span", { class: "ros-num" }, "#" + p.jersey), h("span", { class: "ros-name" }, nameOf(p)), p.changed ? h("span", { class: "part" }, "SONGS") : null);
  }
  function middle() {
    const d = mu.data, club = d.clubs.find((c) => c.t === mu.club);
    if (!club) return h("section", { class: "panel ros-team" }, h("div", { class: "list-empty" }, "Pick a club."));
    const men = d.players.filter((p) => p.club === club.t).sort((a, b) => a.slot - b.slot), part = (head, list) => [h("h3", { class: "ros-h" }, head), h("div", { class: "ros-roster" }, ...list.map(player))];
    return h("section", { class: "panel ros-team" }, h("div", { class: "panel-head" }, h("h2", { class: "panel-h" }, club.full.toUpperCase())), ...part("POSITION PLAYERS", men.filter((p) => p.slot >= 30)), ...part("PITCHERS", men.filter((p) => p.slot < 30)));
  }
  function right() {
    const d = mu.data, club = d.clubs.find((c) => c.t === mu.club), man = mu.man;
    if (!man && !club) return h("aside", { class: "panel ros-player" }, h("div", { class: "list-empty" }, "Pick a player or a club."));
    const who = man === "rtts" ? "your player" : man ? nameOf(man) : club.full, whose = man === "rtts" ? "rtts" : man ? { man: { number: man.number, last: man.last } } : { club: club.t };
    const roles = (!man ? ["homer", "inning"] : man === "rtts" ? ["walkup", "homer", "entrance"] : man.pos === "P" ? ["entrance"] : ["walkup", "homer"]).filter((r) => PLAYED.includes(r));
    return h("aside", { class: "panel ros-player" }, h("div", { class: "panel-head" }, h("h2", { class: "panel-h" }, who.toUpperCase())),
      h("p", { class: "lib-hint" }, !roles.length ? (man ? "There are no songs for pitchers yet." : "Pick a batter to give them a song.")
        : (man ? "" : "These play in the club's own park. " + (roles.includes("homer") ? "A home run plays the player's own song first, if there is one. " : "")) + "Several songs take turns."),
      ...roles.map((r) => role(whose, r, who)), mu.song && d.songs.includes(mu.song) ? startBox(mu.song) : null);
  }
  /** Where a song starts, for everybody who has it. */
  function startBox(file) {
    const from = (s) => play(file, setStart(file, s));
    const button = (label, press, k) => h("button", { class: "btn ghost small", type: "button", "data-key": "mu-start:" + k, onclick: press }, label);
    return h("div", { class: "mu-start" }, h("h3", { class: "ros-h" }, "WHERE IT STARTS"), h("p", { class: "lib-hint" }, title(file)), h("div", { class: "mu-now" }, h("span", { class: "mu-clock", id: "mu-clock" }, clock(start(file))), h("span", { class: "mu-saved" }, "starts at " + clock(start(file)))),
      h("div", { class: "lib-bar" }, button("PLAY", () => play(file), "play"), button("STOP", stop, "stop"), ...[-5, -0.5, 0.5, 5].map((by) => button((by > 0 ? "+" : "−") + Math.abs(by) + " s", () => from(start(file) + by), String(by))),
        button("START HERE", () => { if (plays(file)) setStart(file, Math.floor(audio.currentTime * 10) / 10); }, "here")),
      h("p", { class: "lib-hint" }, "Press PLAY, and START HERE when the song is at the right place. It plays on, so you can press again."));
  }

  function render() {
    const root = el("music-root"), focus = document.activeElement?.dataset?.key, tops = [...root.children].map((c) => [c.scrollTop, c.querySelector(".ros-list")?.scrollTop ?? 0]);
    if (!mu.data) { root.replaceChildren(h("section", { class: "panel" }, h("p", { class: "lib-hint", role: "status" }, mu.said[0] || "Reading the songs …"))); return; }
    root.replaceChildren(left(), middle(), right());
    [...root.children].forEach((c, n) => { if (!tops[n]) return; c.scrollTop = tops[n][0]; const list = c.querySelector(".ros-list"); if (list) list.scrollTop = tops[n][1]; });
    tick();
    if (focus) { const again = root.querySelector(`[data-key="${CSS.escape(focus)}"]`); again?.focus({ preventScroll: true }); if (again?.type === "search") again.setSelectionRange(again.value.length, again.value.length); }
  }
  return { open: () => { mu.said = ["", ""]; render(); return load(); }, stop };
})();
