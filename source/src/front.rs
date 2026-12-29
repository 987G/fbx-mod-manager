//! Gives the screen to the game once its window is there. The game is started in the background, so Windows leaves the
//! mod manager's window in front of it.

use std::thread::sleep;
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{HWND, LPARAM, RECT};
use windows_sys::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, EnumWindows, GetForegroundWindow, GetWindowRect, GetWindowThreadProcessId, IsWindowVisible,
    SW_MINIMIZE, SetForegroundWindow, ShowWindowAsync,
};

struct Search {
    pid: u32,
    found: Option<HWND>,
}

fn owner(window: HWND) -> (u32, u32) {
    let mut pid = 0;
    let thread = unsafe { GetWindowThreadProcessId(window, &mut pid) };
    (pid, thread)
}

unsafe extern "system" fn visit(window: HWND, search: LPARAM) -> i32 {
    let search = unsafe { &mut *(search as *mut Search) };
    let mut r = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    let shown = unsafe { IsWindowVisible(window) != 0 && GetWindowRect(window, &mut r) != 0 };
    if shown && owner(window).0 == search.pid && r.right - r.left >= 320 && r.bottom - r.top >= 180 {
        search.found = Some(window);
        return 0;
    }
    1
}

fn main_window(pid: u32) -> Option<HWND> {
    let mut search = Search { pid, found: None };
    unsafe { EnumWindows(Some(visit), &raw mut search as LPARAM) };
    search.found
}

/// Waits for the game's window and puts it in front, but only while the manager's own window is the one in front: whoever
/// went on to another program is left alone. Returns what happened, for the log.
pub fn give_way(game: u32, manager: u32) -> &'static str {
    let until = Instant::now() + Duration::from_secs(120);
    let mut tries = 0;
    while Instant::now() < until {
        sleep(Duration::from_millis(300));
        let front = unsafe { GetForegroundWindow() };
        let (pid, thread) = owner(front);
        let Some(window) = main_window(game) else { continue };
        if pid == game {
            return if tries == 0 { "the game was in front by itself" } else { "the game was brought to the front" };
        }
        if pid != manager {
            continue;
        }
        tries += 1;
        if tries > 4 {
            unsafe { ShowWindowAsync(front, SW_MINIMIZE) };
            return "the manager's window was minimized";
        }
        // Windows lets only the program in front pass that place on: act as part of it for a moment
        unsafe {
            let own = GetCurrentThreadId();
            let joined = AttachThreadInput(own, thread, 1) != 0;
            BringWindowToTop(window);
            SetForegroundWindow(window);
            if joined {
                AttachThreadInput(own, thread, 0);
            }
        }
    }
    "the game's window did not come, or another program was in front"
}
