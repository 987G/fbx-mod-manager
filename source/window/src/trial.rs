//! Only with the feature "trial": presses the window's own buttons at their real places and takes pictures of it, to try
//! every page. The published program has none of it.
#[cfg(not(feature = "trial"))]
mod on { use eframe::egui; pub fn seen(_: &egui::Ui, _: &str, _: egui::Rect) {} pub fn input(_: &egui::Context, _: &mut egui::RawInput, _: bool) {} pub fn aside(o: eframe::NativeOptions) -> eframe::NativeOptions { o } pub fn dropped() -> Vec<std::path::PathBuf> { vec![] } pub fn folder(f: &str) -> String { f.into() } }

#[cfg(feature = "trial")]
mod on {
    use eframe::egui::{self, Event, Key, Modifiers, PointerButton, RawInput, Rect, ViewportCommand};
    use std::collections::{BTreeMap, VecDeque};
    use std::sync::{Arc, Mutex, atomic::{AtomicBool, Ordering::Relaxed}};
    use std::time::{Duration, Instant};

    struct Run { steps: VecDeque<String>, until: Instant, late: Instant, seen: BTreeMap<String, Rect>, last: BTreeMap<String, Rect>, up: Option<egui::Pos2>, close: bool, shot: Arc<AtomicBool> }
    /// For a picture that shows no folder of a real PC.
    pub fn folder(f: &str) -> String { std::env::var("FBX_SHOWN").unwrap_or(f.into()) }
    static AWAY: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);
static DROPPED: Mutex<Vec<std::path::PathBuf>> = Mutex::new(vec![]);
    pub fn dropped() -> Vec<std::path::PathBuf> { std::mem::take(&mut DROPPED.lock().unwrap()) }
    static RUN: Mutex<Option<Run>> = Mutex::new(None);

    /// Beside the screen and without the focus, so that a trial disturbs nobody.
    pub fn aside(mut o: eframe::NativeOptions) -> eframe::NativeOptions { println!("first size {:?}", o.viewport.inner_size); o.centered = false; o.viewport = o.viewport.with_position([-6000.0, 100.0]).with_active(false).with_taskbar(false); o }

    pub fn seen(ui: &egui::Ui, key: &str, rect: Rect) {
        if let Some(run) = RUN.lock().unwrap().as_mut() { run.seen.insert(key.into(), rect.intersect(ui.clip_rect())); }
    }

    /// Steps from the file FBX_TRIAL, one a line: click KEY | see KEY | gone KEY | type TEXT | key NAME | wheel KEY N | wait MS | size W H | shot FILE | keys | end
    pub fn input(ctx: &egui::Context, raw: &mut RawInput, idle: bool) {
        let mut all = RUN.lock().unwrap();
        let run = all.get_or_insert_with(|| Run { steps: std::env::var("FBX_TRIAL").ok().and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default().lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect(),
            until: Instant::now() + Duration::from_millis(900), late: Instant::now(), seen: BTreeMap::new(), last: BTreeMap::new(), up: None, close: false, shot: Arc::default() });
        ctx.request_repaint_after(Duration::from_millis(30));
        // the real mouse does not disturb a trial
        raw.events.retain(|e| !matches!(e, Event::PointerMoved(_) | Event::PointerButton { .. } | Event::PointerGone | Event::MouseWheel { .. }));
        raw.focused = AWAY.lock().unwrap().is_none_or(|until| std::time::Instant::now() >= until);
        if let Some(at) = run.up.take() { raw.events.push(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE }); if run.close { let ctx = ctx.clone(); std::thread::spawn(move || { std::thread::sleep(Duration::from_millis(60)); ctx.send_viewport_cmd(ViewportCommand::Close); ctx.request_repaint(); }); } return }
        if run.shot.load(Relaxed) || Instant::now() < run.until || !idle && !run.steps.front().is_some_and(|s| s.starts_with("!")) { run.seen.clear(); return }
        let last = std::mem::take(&mut run.seen);
        run.last = last;
        let Some(step) = run.steps.front().map(|s| s.trim_start_matches('!').to_string()) else { return }; // "!": also while something runs
        let (what, rest) = step.split_once(' ').unwrap_or((&step, ""));
        let place = |run: &Run, key: &str| run.last.get(key).filter(|r| r.is_positive()).map(|r| r.center());
        let mut wait = 160;
        match what {
            "click" | "see" | "wheel" => {
                let (key, turn) = if what == "wheel" { rest.rsplit_once(' ').unwrap_or((rest, "-300")) } else { (rest, "") };
                let Some(at) = place(run, key) else {
                    if run.late.elapsed() > Duration::from_secs(3) { println!("MISSING {step}"); run.steps.pop_front(); run.late = Instant::now(); }
                    return;
                };
                if what == "click" {
                    raw.events.push(Event::PointerMoved(at));
                    raw.events.push(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
                    run.up = Some(at);
                } else if what == "wheel" {
                    raw.events.push(Event::PointerMoved(at));
                    raw.events.push(Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: egui::vec2(0.0, turn.parse().unwrap_or(-300.0)), phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Wheel, modifiers: Modifiers::NONE });
                    wait = 500;
                }
                println!("ok {step}");
            }
            "gone" => println!("{} {step}", if place(run, rest).is_none() { "ok" } else { "STILL THERE" }),
            "type" => { raw.events.push(Event::Text(rest.into())); println!("ok {step}"); }
            "clickend" => if let Some(at) = place(run, rest) { // pressed, and the window closed right after it
                raw.events.push(Event::PointerMoved(at));
                raw.events.push(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
                run.up = Some(at); run.close = true; println!("ok {step}");
            },
            "over" => { if let Some(at) = place(run, rest) { raw.events.push(Event::PointerMoved(at)); } println!("ok {step}"); wait = 400; }
            "zoom" => { ctx.set_zoom_factor(rest.parse().unwrap_or(1.0)); wait = 400; }
            "drop" => { *DROPPED.lock().unwrap() = rest.split(" + ").map(Into::into).collect(); println!("ok {step}"); wait = 500; }
            "all" => for pressed in [true, false] { raw.events.push(Event::Key { key: Key::A, physical_key: None, pressed, repeat: false, modifiers: Modifiers::COMMAND | Modifiers::CTRL }); },
            "key" => if let Some(key) = Key::from_name(rest) {
                for pressed in [true, false] { raw.events.push(Event::Key { key, physical_key: None, pressed, repeat: false, modifiers: Modifiers::NONE }); }
                println!("ok {step}");
            } else { println!("NO SUCH KEY {rest}") },
            // another window in front for a while, then back in this one
            "away" => { *AWAY.lock().unwrap() = Some(std::time::Instant::now() + std::time::Duration::from_millis(rest.parse().unwrap_or(1500))); println!("ok {step}"); wait = rest.parse::<u64>().unwrap_or(1500) as _; }
            "wait" => wait = rest.parse().unwrap_or(300),
            "size" => if let Some((w, h)) = rest.split_once(' ') { ctx.send_viewport_cmd(ViewportCommand::InnerSize(egui::vec2(w.parse().unwrap_or(1400.), h.parse().unwrap_or(860.)))); wait = 500; },
            "shot" => {
                let (path, wait) = (rest.to_string(), run.shot.clone());
                wait.store(true, Relaxed);
                ctx.send_viewport_cmd(ViewportCommand::Screenshot(egui::ScreenshotCallback::new(move |image| {
                    let bytes: Vec<u8> = image.pixels().iter().flat_map(|c| [c.r(), c.g(), c.b()]).collect();
                    println!("{} shot {path}", if image::save_buffer(&path, &bytes, image.resolution()[0] as u32, image.resolution()[1] as u32, image::ExtendedColorType::Rgb8).is_ok() { "ok" } else { "NOT SAVED" });
                    wait.store(false, Relaxed);
                })));
            }
            "keys" => println!("KEYS {}", run.last.iter().filter(|(_, r)| r.is_positive()).map(|(k, _)| k.as_str()).collect::<Vec<_>>().join(" | ")),
            "end" => ctx.send_viewport_cmd(ViewportCommand::Close),
            _ => println!("NO SUCH STEP {step}"),
        }
        run.steps.pop_front();
        run.late = Instant::now();
        run.until = Instant::now() + Duration::from_millis(wait);
    }
}
pub use on::{aside, dropped, folder, input, seen};
