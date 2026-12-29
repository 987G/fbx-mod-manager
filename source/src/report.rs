//! REPORT A PROBLEM (from the Switch manager's report.py): one zip with a summary and the logs, cleaned of what names the
//! player. Nothing is sent; the player reads it and decides who gets it. Only the files named here are ever read.

use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use windows_sys::Win32::Security::Authentication::Identity::{GetUserNameExW, NameDisplay};
use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows_sys::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW};
use windows_sys::Win32::Foundation::SYSTEMTIME;
use windows_sys::Win32::System::SystemInformation::GetLocalTime;

use crate::clean::Cleaner;
use crate::{Loader, Mode, Res, at, zip};

const KB: u64 = 1024;
/// The start of a game's log: its version, settings and graphics card.
const HEAD: u64 = 48 * KB;
const LOG: &str = "manager.log";
const LOG_SIZE: u64 = 1024 * KB;
const CLASS: &str = r"SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}"; // display adapters

/// One file of the report, as it is saved.
pub struct Item {
    pub name: String,
    pub about: &'static str,
    pub text: String,
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

fn registry(key: &str, name: &str) -> String {
    let (key, name, mut out, mut size) = (wide(key), wide(name), [0u16; 256], 512u32);
    // SAFETY: the texts end with zero, and `size` is the size of `out` in bytes.
    let code = unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, key.as_ptr(), name.as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), out.as_mut_ptr().cast(), &raw mut size) };
    if code != 0 { return String::new() }
    String::from_utf16_lossy(&out).split('\0').next().unwrap_or("").trim().to_string()
}

/// The name behind the Windows account, or nothing.
pub fn full_name() -> String {
    let (mut out, mut size) = ([0u16; 256], 256u32);
    // SAFETY: `size` is the size of `out` in characters.
    if !unsafe { GetUserNameExW(NameDisplay, out.as_mut_ptr(), &raw mut size) } { return String::new() }
    String::from_utf16_lossy(&out).split('\0').next().unwrap_or("").trim().to_string()
}

/// None: Windows does not say.
pub(crate) fn free_bytes(folder: &Path) -> Option<u64> {
    let (path, mut bytes) = (wide(&folder.display().to_string()), 0u64);
    // SAFETY: the text ends with zero; the two numbers not wanted may be null.
    let ok = unsafe { GetDiskFreeSpaceExW(path.as_ptr(), &raw mut bytes, std::ptr::null_mut(), std::ptr::null_mut()) };
    (ok != 0).then_some(bytes)
}

fn free(folder: &Path) -> String {
    free_bytes(folder).map_or_else(|| "unknown".into(), |bytes| format!("{} GB free", bytes / 1_000_000_000))
}

/// Year-month-day hour:minute:second on this PC's clock.
fn now() -> String {
    let mut t = SYSTEMTIME::default();
    // SAFETY: the call only fills in the struct it is given.
    unsafe { GetLocalTime(&raw mut t) };
    format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond)
}

/// Adds a line to the manager's own log. A full log is kept once as manager.previous.log.
pub fn note(home: &Path, line: &str) {
    let path = home.join(LOG);
    if fs::metadata(&path).is_ok_and(|m| m.len() > LOG_SIZE) {
        let _ = fs::rename(&path, home.join("manager.previous.log"));
    }
    if let Ok(mut file) = OpenOptions::new().append(true).create(true).open(&path) {
        let _ = writeln!(file, "{} {}", now(), line.replace(['\r', '\n'], " "));
    }
}

/// The first `head` and the last `cap` bytes of a file, whole lines, or all of it.
fn read(path: &Path, cap: u64, head: u64) -> std::io::Result<String> {
    let mut file = File::open(path)?;
    let size = file.metadata()?.len();
    let mut take = |from: u64, count: u64| -> std::io::Result<String> {
        file.seek(SeekFrom::Start(from))?;
        let mut out = Vec::new();
        Read::by_ref(&mut file).take(count).read_to_end(&mut out)?;
        Ok(String::from_utf8_lossy(&out).into_owned())
    };
    if size <= cap + head {
        return take(0, size);
    }
    let (first, last) = (take(0, head)?, take(size - cap, cap)?);
    let first = first.rfind('\n').map_or("", |at| &first[..=at]);
    let last = last.find('\n').map_or("", |at| &last[at + 1..]);
    Ok(format!("{first}[... {} KB left out ...]\n{last}", (size - cap - head) / KB))
}

fn newest(folder: &Path, start: &str) -> Option<PathBuf> {
    let files = fs::read_dir(folder).ok()?.flatten().filter(|e| e.file_name().to_string_lossy().starts_with(start));
    files.max_by_key(|e| e.metadata().and_then(|m| m.modified()).ok()).map(|e| e.path())
}

impl Loader {
    fn summary(&self) -> String {
        let system = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
        let mut lines = vec![
            format!("FBX Mod Manager {}", env!("CARGO_PKG_VERSION")),
            format!("FastballX {}", self.fastballx_version()),
            format!("Windows: {}, build {}", registry(system, "ProductName"), registry(system, "CurrentBuild")),
            format!("Processor: {}", registry(r"HARDWARE\DESCRIPTION\System\CentralProcessor\0", "ProcessorNameString")),
        ];
        for n in 0..10 {
            let key = format!(r"{CLASS}\{n:04}");
            let card = registry(&key, "DriverDesc");
            if !card.is_empty() {
                lines.push(format!("Graphics: {card}, driver {}", registry(&key, "DriverVersion")));
            }
        }
        match self.game() {
            Ok(game) => lines.push(format!("Game folder: found, drive with {}", free(&game))),
            Err(e) => lines.push(format!("Game folder: {e}")),
        }
        lines.push(format!("Manager's drive: {}", free(&self.home)));
        lines.push(format!("Save backups: {}", self.save_backups().len()));
        lines.push(self.fixes_line());
        lines.push(self.picture_line());
        lines.push("\nMods".into());
        for name in self.mods().unwrap_or_default().into_iter().filter(|name| !crate::fixes::is_old(name) && !crate::picture::is_old(name)) {
            let mode = match self.mode(&name) {
                Ok(Mode::On) => "on".into(),
                Ok(Mode::Off) => "off".into(),
                Ok(Mode::Partly) => "partly on".into(),
                Ok(Mode::Foreign) => "changed by something else".into(),
                Err(e) => e,
            };
            match self.info(&name) {
                Ok(info) => lines.push(format!("  {} {}: {mode}{}", info.name, info.version, if self.was_added(&name) { ", added from a zip" } else { "" })),
                Err(e) => lines.push(format!("  {name}: {e}")),
            }
            for part in self.show_parts(&name).ok().flatten().map(|(_, parts)| parts).unwrap_or_default() {
                let part = serde_json::to_value(&part).unwrap_or_default();
                let why = part["problem"].as_str().map(|p| format!(", did not start: {p}")).unwrap_or_default();
                lines.push(format!("    {}: {}{why}", part["name"].as_str().unwrap_or("?"), if part["on"] == true { "on" } else { "off" }));
            }
        }
        lines.join("\n") + "\n"
    }

    /// What the zip will hold, the summary first.
    pub fn gather_report(&self) -> Vec<Item> {
        let fbx = &self.config.fastballx;
        let mut folders = vec![(self.home.display().to_string(), "[manager]"), (fbx.display().to_string(), "[fastballx]")];
        if let Ok(game) = self.game() {
            folders.push((game.display().to_string(), "[game]"));
        }
        let logs = self.program().join("logs");
        let mut players = crate::careers::players(&[self.saves_folder(), self.home.join("saves")]);
        // the whole files, not only the pieces that go into the report
        for log in fs::read_dir(&logs).into_iter().flatten().flatten() {
            if log.path().extension().is_some_and(|e| e.eq_ignore_ascii_case("log")) {
                players.extend(Cleaner::told(&String::from_utf8_lossy(&fs::read(log.path()).unwrap_or_default())));
            }
        }
        let cleaner = Cleaner::for_this_pc(&folders).and_players(&players);
        let sources = [
            ("manager.log", "What the manager did", Some(self.home.join(LOG)), 900 * KB, 0),
            ("game.log", "What the game did the last time it ran", Some(logs.join("anyps5.log")), 900 * KB, HEAD),
            ("game-errors.log", "Warnings and errors of that game", Some(logs.join("stderr.log")), 500 * KB, HEAD),
            ("mods.log", "What the mods inside the game wrote", Some(logs.join("pitching.log")), 900 * KB, HEAD),
            // a game that crashed and was started once more: its own words are in the files of the game before
            ("game-before.log", "What the game did the time before", Some(logs.join("anyps5.previous.log")), 500 * KB, HEAD),
            ("game-before-errors.log", "Warnings and errors of the time before", Some(logs.join("stderr.previous.log")), 300 * KB, HEAD),
            ("mods-before.log", "What the mods wrote the time before", Some(logs.join("pitching.previous.log")), 900 * KB, HEAD),
            ("mods-status.txt", "Which parts of the mods started", Some(logs.join("simulation.status")), 60 * KB, 0),
            ("start.log", "The last start of the game by FastballX", newest(&fbx.join("logs"), "play-"), 200 * KB, 0),
            ("install.log", "The last installation by FastballX", newest(&fbx.join("logs"), "install-"), 200 * KB, 0),
        ];
        let (mut items, mut missing) = (Vec::new(), String::new());
        for (name, about, path, cap, head) in sources {
            match path.map(|path| read(&path, cap, head)) {
                Some(Ok(text)) => items.push(Item { name: name.into(), about, text: cleaner.text(&text) }),
                Some(Err(e)) if e.kind() != std::io::ErrorKind::NotFound => missing += &format!("  {name}: could not be read ({e})\n"),
                _ => missing += &format!("  {name}: there is none\n"),
            }
        }
        let list: String = items.iter().map(|i| format!("  {}: {}\n", i.name, i.about)).collect();
        let mut text = format!("{}\nIn this report\n{list}", self.summary());
        if !missing.is_empty() {
            text += &format!("Not in it\n{missing}");
        }
        items.insert(0, Item { name: "summary.txt".into(), about: "The manager, the game, your mods and your PC in short", text: cleaner.text(&text) });
        items
    }

    /// Writes the zip into `reports`; its name says when, and nothing about the player.
    pub fn save_report(&self, items: &[Item]) -> Res<PathBuf> {
        let folder = self.home.join("reports");
        at(fs::create_dir_all(&folder), "make", &folder)?;
        let files: Vec<(&str, &[u8])> = items.iter().map(|i| (i.name.as_str(), i.text.as_bytes())).collect();
        let stamp = now().replace(['-', ':'], "").replace(' ', "-");
        let mut path = folder.join(format!("mod-manager-report-{stamp}.zip"));
        for n in 2.. {
            if !path.exists() { break }
            path = folder.join(format!("mod-manager-report-{stamp}-{n}.zip"));
        }
        at(fs::write(&path, zip::pack(&files)), "write", &path)?;
        Ok(path)
    }
}
