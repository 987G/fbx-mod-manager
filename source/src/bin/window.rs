//! The window: a page on this PC only (127.0.0.1, a random address each time), shown by Chrome or Edge without the
//! browser around it. It ends when that window is closed.
#![windows_subsystem = "windows"]

use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::hash::{BuildHasher, RandomState};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime};

use ps5_mods::{front, port, Loader, Mode, Res};
use serde_json::{Value, json};

const BROWSERS: [&str; 3] =
    [r"Google\Chrome\Application\chrome.exe", r"Microsoft\Edge\Application\msedge.exe", r"BraveSoftware\Brave-Browser\Application\brave.exe"];

/// By then the library of a mod with parts has long written its report, which it does first of all.
/// A browser that ends this soon has passed the page on to one that was open already.
const HANDED_OVER: Duration = Duration::from_secs(15);
const SILENT: Duration = Duration::from_secs(90);
const REPORT_TIME: Duration = Duration::from_secs(60);

struct Server {
    home: PathBuf,
    host: String,
    token: String,
    /// One look or change at a time.
    turn: Arc<Mutex<()>>,
    /// The game PLAY started: whether it still runs, and what went wrong with the last one.
    game: Arc<Mutex<(bool, String)>>,
    /// The browser that shows the window.
    browser: AtomicU32,
    /// When the page asked for something the last time.
    asked: Mutex<Instant>,
}

impl Server {
    /// Whether the game runs, and what went wrong with the last one PLAY started. Reads no game files.
    fn game(&self, loader: &Loader) -> (bool, String) {
        let (ours, last) = self.game.lock().unwrap_or_else(PoisonError::into_inner).clone();
        (ours || loader.hold_game_closed().is_err(), last)
    }

    fn state(&self) -> Res<Value> {
        let mut loader = Loader::new(&self.home)?;
        let (folder, mut problem) = match loader.game() {
            Ok(folder) => (folder.display().to_string(), None),
            Err(e) => (String::new(), Some(e)),
        };
        let mut mods = Vec::new();
        let inside = loader.hidden()?;
        for id in loader.mods()?.into_iter().filter(|id| !inside.contains(id)) {
            let mut one = || -> Res<Value> {
                let info = loader.info(&id)?;
                let mode = match loader.mode(&id) {
                    Ok(Mode::On) => "on",
                    Ok(Mode::Partly) => "partly",
                    Ok(Mode::Foreign) => "foreign",
                    Ok(Mode::Off) | Err(_) => "off", // an error here is the missing game folder, said above the list
                };
                let files: Vec<String> = loader.files(&id)?.into_keys().collect();
                let mut value = json!({"id": id, "name": info.name, "version": info.version, "description": info.description,
                          "mode": mode, "files": files, "env": info.env, "places": loader.code(&id)?.len(), "parts": loader.data(&id)?.len(), "notes": loader.notes(&id)});
                if let Some((groups, parts)) = loader.show_parts(&id)? {
                    value["groups"] = json!(groups);
                    value["parts"] = json!(parts);
                    value["parts_note"] = json!(loader.parts_note(&id));
                    value["parts_problem"] = json!(loader.parts_problem(&id));
                    value["rosters"] = json!(loader.roster_choice(&id)?);
                }
                port::card(&self.home, &loader, &id, &mut value);
                Ok(value)
            };
            match one() {
                Ok(value) => mods.push(value),
                Err(e) => problem = Some(e), // a broken mod folder does not hide the others
            }
        }
        let (running, last) = self.game(&loader);
        Ok(json!({"mods": mods, "game": {"folder": folder, "fastballx": loader.fastballx_version(), "running": running,
                                         "problem": problem, "last": last}}))
    }

    fn act(&self, what: &str, body: &[u8]) -> Res<Value> {
        // Windows' own dialog can stand open for long, and nothing else has to wait for it
        let _turn = (what != "fastballx/choose").then(|| self.turn.lock().unwrap_or_else(PoisonError::into_inner));
        match what {
            "state" => return self.state(),
            "running" => return Ok(json!({"running": self.game(&Loader::new(&self.home)?).0})),
            "switch" => {
                let wish: Value = serde_json::from_slice(body).map_err(|e| e.to_string())?;
                let (Some(id), Some(on)) = (wish["id"].as_str(), wish["on"].as_bool()) else {
                    return Err("That is not a mod.".into());
                };
                let mut loader = Loader::new(&self.home)?;
                let count = if on { loader.install(id)? } else { loader.uninstall(id)? };
                return Ok(json!({"count": count}));
            }
            "parts" => {
                let wish: Value = serde_json::from_slice(body).map_err(|e| e.to_string())?;
                let set: Option<BTreeMap<String, bool>> = serde_json::from_value(wish["set"].clone()).ok();
                let (Some(id), Some(set)) = (wish["mod"].as_str(), set) else {
                    return Err("Those are not parts of a mod.".into());
                };
                return Ok(json!(Loader::new(&self.home)?.set_parts(id, &set)?));
            }
            "play" => {
                let started = SystemTime::now();
                let game = Loader::new(&self.home)?.play()?;
                let shared = self.game.clone();
                *shared.lock().unwrap_or_else(PoisonError::into_inner) = (true, String::new());
                let (pid, manager) = (game.pid, self.browser.load(Ordering::Relaxed));
                let note = self.home.join("window").join("front.txt");
                std::thread::spawn(move || fs::write(note, front::give_way(pid, manager)));
                let (home, turn) = (self.home.clone(), self.turn.clone());
                let look = move || {
                    let _turn = turn.lock().unwrap_or_else(PoisonError::into_inner);
                    let _ = Loader::new(&home).and_then(|mut loader| loader.look_for_report(started));
                };
                let (ended, end) = mpsc::channel::<()>();
                let early = look.clone();
                std::thread::spawn(move || {
                    if end.recv_timeout(REPORT_TIME) == Err(RecvTimeoutError::Timeout) {
                        early();
                    }
                });
                std::thread::spawn(move || {
                    let last = game.wait().err().unwrap_or_default();
                    drop(ended);
                    look(); // before the page hears of the end and asks for the state
                    *shared.lock().unwrap_or_else(PoisonError::into_inner) = (false, last);
                });
            }
            "fastballx" => Loader::new(&self.home)?.open_fastballx()?,
            "folder" => {
                Command::new("explorer.exe").arg(self.home.join("mods")).spawn().map_err(|e| e.to_string())?;
            }
            _ => return port::act(&self.home, what, body).unwrap_or_else(|| Err("There is nothing here.".into())),
        }
        Ok(json!({}))
    }

    /// act(), with a line in the manager's log.
    fn logged(&self, what: &str, body: &[u8]) -> Res<Value> {
        let result = self.act(what, body);
        port::log(&self.home, what, body, &result);
        result
    }

    /// (status, content type, body)
    fn answer(&self, method: &str, path: &str, host: &str, body: &[u8]) -> (&'static str, &'static str, Vec<u8>) {
        // other web pages can reach this port too: they know neither the address nor may they use another host name
        let ours = path.strip_prefix('/').and_then(|p| p.split_once('/')).filter(|(token, _)| *token == self.token);
        let Some((_, page)) = ours.filter(|_| host == self.host) else {
            return ("404 Not Found", "text/plain", Vec::new());
        };
        *self.asked.lock().unwrap_or_else(PoisonError::into_inner) = Instant::now();
        let (kind, file) = match (method, page) {
            ("GET", "") => ("text/html; charset=utf-8", include_str!("../../web/index.html")),
            ("GET", "style.css") => ("text/css", include_str!("../../web/style.css")),
            ("GET", "app.js") => ("text/javascript", include_str!("../../web/app.js")),
            ("GET", "alive") => ("text/plain", ""),
            ("GET", "smoke.js") => ("text/javascript", include_str!("../../web/smoke.js")),
            ("GET", "state" | "running") | ("POST", "switch" | "parts" | "play" | "fastballx" | "folder") => {
                let result = if method == "POST" { self.logged(page, body) } else { self.act(page, body) };
                let value = result.unwrap_or_else(|e| json!({"error": e}));
                return ("200 OK", "application/json", value.to_string().into_bytes());
            }
            ("POST", _) => {
                let value = self.logged(page, body).unwrap_or_else(|e| json!({"error": e}));
                return ("200 OK", "application/json", value.to_string().into_bytes());
            }
            ("GET", _) if let Some((kind, bytes)) = port::file(&self.home, page) => return ("200 OK", kind, bytes),
            _ => return ("404 Not Found", "text/plain", Vec::new()),
        };
        // "0.2.0" is shown as 0.2
        let version = env!("CARGO_PKG_VERSION").trim_end_matches(".0");
        ("200 OK", kind, file.replace("{version}", version).into_bytes())
    }

    fn serve(&self, stream: TcpStream) -> std::io::Result<()> {
        stream.set_read_timeout(Some(Duration::from_secs(20)))?;
        let mut reader = BufReader::new(stream.try_clone()?).take(64 << 10);
        let mut line = String::new();
        reader.read_line(&mut line)?;
        let mut words = line.split_whitespace();
        let (method, path) = (words.next().unwrap_or(""), words.next().unwrap_or(""));
        let (mut host, mut length) = (String::new(), 0);
        loop {
            let mut header = String::new();
            if reader.read_line(&mut header)? == 0 || header.trim().is_empty() {
                break;
            }
            let Some((key, value)) = header.split_once(':') else { continue };
            match key.to_ascii_lowercase().as_str() {
                "host" => host = value.trim().to_string(),
                "content-length" => length = value.trim().parse().unwrap_or(0),
                _ => {}
            }
        }
        let mut body = Vec::new();
        // only the page itself knows the address, and only a zip is long
        let long = path.starts_with(&format!("/{}/import?", self.token));
        reader.set_limit(length.min(if long { port::LONGEST } else { 64 << 10 }));
        reader.read_to_end(&mut body)?;
        if body.len() as u64 != length {
            return Ok(()); // cut off, or too long
        }
        let (status, kind, body) = self.answer(method, path, &host, &body);
        let mut stream = stream;
        write!(stream, "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nCache-Control: no-store\r\n\
                        X-Content-Type-Options: nosniff\r\nConnection: close\r\n\r\n", body.len())?;
        stream.write_all(&body)
    }
}

fn browser() -> Option<PathBuf> {
    BROWSERS.iter().find_map(|name| {
        ["ProgramFiles", "ProgramFiles(x86)", "LocalAppData"].iter()
            .filter_map(|var| std::env::var_os(var))
            .map(|folder| Path::new(&folder).join(name))
            .find(|exe| exe.is_file())
    })
}

fn open(home: &Path, url: &str) -> Res<std::process::Child> {
    let exe = browser().ok_or("This window needs Chrome, Edge or Brave, and none of them was found.")?;
    let profile = home.join("window").join(exe.file_stem().unwrap_or_default());
    Command::new(&exe)
        .args([format!("--app={url}"), format!("--user-data-dir={}", profile.display())])
        .args(["--window-size=1400,860", "--no-first-run", "--no-default-browser-check", "--disable-sync"])
        .arg("--disable-features=SigninInterceptBubble,ChromeWhatsNewUI")
        .spawn()
        .map_err(|e| format!("{} did not start: {e}", exe.display()))
}

fn run(home: &Path) -> Res<()> {
    let folder = home.join("window");
    let test = folder.join("write-test.txt");
    fs::create_dir_all(&folder).and_then(|()| fs::write(&test, "x")).and_then(|()| fs::remove_file(&test)).map_err(|e| {
        format!("FBX Mod Manager can't write into its own folder. Unpack the whole zip into a folder of your own, for example in Documents, and start it from there. ({e})")
    })?;
    // the first window keeps this file open for writing (others may read it); a second start shows the first one's page
    let note = folder.join("address.txt");
    let Ok(mut address) = OpenOptions::new().write(true).create(true).truncate(true).share_mode(1).open(&note) else {
        let url = fs::read_to_string(&note).map_err(|e| e.to_string())?;
        return open(home, &url).map(|_| ());
    };
    port::start(home);
    let listener = TcpListener::bind("127.0.0.1:0").map_err(|e| e.to_string())?;
    let host = listener.local_addr().map_err(|e| e.to_string())?.to_string();
    let token = format!("{:016x}{:016x}", RandomState::new().hash_one(1), RandomState::new().hash_one(2));
    let url = format!("http://{host}/{token}/");
    address.write_all(url.as_bytes()).map_err(|e| e.to_string())?;
    let server = Arc::new(Server { home: home.to_owned(), host, token, turn: Arc::default(), game: Arc::default(), browser: AtomicU32::new(0), asked: Mutex::new(Instant::now()) });
    let shared = server.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let server = shared.clone();
            std::thread::spawn(move || server.serve(stream));
        }
    });
    let mut window = open(home, &url)?;
    server.browser.store(window.id(), Ordering::Relaxed);
    let opened = Instant::now();
    window.wait().map_err(|e| e.to_string())?;
    if opened.elapsed() < HANDED_OVER {
        // a browser of an earlier start was still open and shows the page itself: stay as long as the page asks.
        // Browsers let a hidden page ask only once a minute.
        while server.asked.lock().unwrap_or_else(PoisonError::into_inner).elapsed() < SILENT {
            std::thread::sleep(Duration::from_secs(2));
        }
    }
    // never leave in the middle of a change
    let _turn = server.turn.lock().unwrap_or_else(PoisonError::into_inner);
    Ok(())
}

fn main() {
    let exe = std::env::current_exe().unwrap_or_default();
    let home = exe.parent().unwrap_or(Path::new("."));
    if let Err(e) = run(home) {
        let file = std::env::temp_dir().join("ps5-mods-problem.txt");
        let _ = fs::write(&file, e);
        let _ = Command::new("notepad.exe").arg(&file).spawn();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the page gets and sends, without a browser or a game.
    #[test]
    fn state_and_parts() {
        let root = std::env::temp_dir().join(format!("ps5-mods-{}-page", std::process::id()));
        let folder = root.join("mods/S");
        fs::create_dir_all(folder.join("native")).unwrap();
        fs::create_dir_all(root.join("fbx/game/_sd")).unwrap();
        fs::create_dir_all(root.join("mods/sync")).unwrap();
        for (path, text) in [("fbx/game/mlb26.exe", "x"), ("fbx/game/_sd/SAVE", "s"), ("mods/S/native/version.dll", "l"),
                             ("mods/sync/mod.json", r#"{"name":"V","version":"1","description":"d","env":{"KYTY_X":"1"}}"#)] {
            fs::write(root.join(path), text).unwrap();
        }
        fs::write(root.join("config.json"), json!({"fastballx": root.join("fbx")}).to_string()).unwrap();
        let part = |id: &str, needs: &[&str]| json!({"id": id, "group": "g", "name": id, "about": "", "needs": needs, "ready": true});
        fs::write(folder.join("mod.json"), json!({"name": "S", "version": "1", "description": "d", "groups": [{"id": "g", "name": "G"}],
            "parts": [part("a", &[]), part("b", &["a"])]}).to_string()).unwrap();
        let server = Server { home: root.clone(), host: String::new(), token: String::new(), turn: Arc::default(), game: Arc::default(), browser: AtomicU32::new(0), asked: Mutex::new(Instant::now()) };
        let act = |what: &str, body: Value| server.act(what, body.to_string().as_bytes());
        assert_eq!(act("switch", json!({"id": "S", "on": true})), Ok(json!({"count": 1})));
        assert_eq!(act("parts", json!({"mod": "S", "set": {"a": false}})), Ok(json!({"also_on": [], "also_off": ["b"]})));
        assert!(act("parts", json!({"mod": "S", "set": {"a": 1}})).is_err());
        Loader::new(&root).unwrap().before_play().unwrap();
        Loader::new(&root).unwrap().look_for_report(SystemTime::now()).unwrap();
        let state = act("state", json!({})).unwrap();
        let (sim, sync) = (&state["mods"][0], &state["mods"][1]);
        assert_eq!((&sim["mode"], &sim["files"], &sim["places"]), (&json!("on"), &json!([]), &json!(0)));
        assert_eq!(sim["groups"], json!([{"id": "g", "name": "G"}]));
        assert_eq!(sim["parts"][1], json!({"id": "b", "group": "g", "name": "b", "about": "", "needs": ["a"], "ready": true, "on": false, "problem": null, "remark": null}));
        assert_eq!(sim["parts_note"], "Your saves were backed up.");
        assert!(sim["parts_problem"].as_str().unwrap().starts_with("S did not run"));
        assert_eq!(sync["parts"], 0, "a number for the other kinds");
        assert_eq!(act("state", json!({})).unwrap()["mods"][0]["parts_note"], Value::Null);
        let _ = fs::remove_dir_all(&root);
    }
}
