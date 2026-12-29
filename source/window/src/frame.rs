//! The window without Windows' own bar: the page runs up to the edge, with three buttons of ours in the corner. Which
//! places at the top are "bar" is told to Windows, so moving, snapping, double click and the menu are still its own.
use std::sync::{Mutex, PoisonError};

use eframe::egui::{self, Color32, Id, Rect, Sense, Shape, Stroke, StrokeKind, Ui, ViewportCommand, pos2, vec2};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::DwmExtendFrameIntoClientArea;
use windows_sys::Win32::UI::Controls::MARGINS;
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetWindowRect, HTBOTTOM, HTBOTTOMLEFT, HTBOTTOMRIGHT, HTCAPTION, HTCLIENT, HTLEFT, HTRIGHT, HTTOP, HTTOPLEFT, HTTOPRIGHT, IsZoomed, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SetWindowPos, WM_NCCALCSIZE, WM_NCHITTEST,
};

use crate::look::*;
use crate::trial;

/// How high the three buttons are, and how wide each is.
pub const HIGH: f32 = 30.0;
const WIDE: f32 = 46.0;

/// The bar's height and what lies in it that can be pressed, in real pixels from the window's corner.
struct Bar { high: i32, holes: Vec<[i32; 4]> }
static BAR: Mutex<Bar> = Mutex::new(Bar { high: 0, holes: vec![] });

/// Which part of the window a place is, for Windows. `edge`: how thick the border for resizing is; 0 for a maximized window.
fn part((x, y): (i32, i32), (w, h): (i32, i32), edge: i32, bar: &Bar) -> u32 {
    let hole = bar.holes.iter().any(|r| x >= r[0] && x < r[2] && y >= r[1] && y < r[3]);
    // over a button only a thin line at the very top resizes
    let up = y < if hole { edge / 3 } else { edge };
    match (x < edge, x >= w - edge, up, y >= h - edge) {
        (true, _, true, _) => HTTOPLEFT, (_, true, true, _) => HTTOPRIGHT, (true, _, _, true) => HTBOTTOMLEFT, (_, true, _, true) => HTBOTTOMRIGHT,
        (_, _, true, _) => HTTOP, (_, _, _, true) => HTBOTTOM,
        _ if hole => HTCLIENT,
        (true, ..) => HTLEFT, (_, true, ..) => HTRIGHT,
        _ if y < bar.high => HTCAPTION,
        _ => HTCLIENT,
    }
}

unsafe extern "system" fn hear(window: HWND, message: u32, w: WPARAM, l: LPARAM, _: usize, _: usize) -> LRESULT {
    // the page covers the whole window; else Windows keeps one black line of pixels at the top. Maximized, the window
    // library itself fits the page to the free part of the screen.
    if message == WM_NCCALCSIZE && w != 0 && unsafe { IsZoomed(window) } == 0 { return 0 }
    if message == WM_NCHITTEST {
        let mut r = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        // SAFETY: plain questions about the window Windows itself just named
        let (known, zoomed, dpi) = unsafe { (GetWindowRect(window, &mut r) != 0, IsZoomed(window) != 0, GetDpiForWindow(window)) };
        if known {
            let (x, y) = (i32::from(l as i16), i32::from((l >> 16) as i16));
            let edge = if zoomed { 0 } else { (6 * dpi as i32 / 96).max(4) };
            // a maximized window reaches a little beyond the screen; the page begins at the screen's edge
            let (left, top) = if zoomed { inside(window).unwrap_or((r.left, r.top)) } else { (r.left, r.top) };
            return part((x - left, y - top), (r.right - left, r.bottom - top), edge, &BAR.lock().unwrap_or_else(PoisonError::into_inner)) as LRESULT;
        }
    }
    // SAFETY: hands the message on, as Windows asks for
    unsafe { DefSubclassProc(window, message, w, l) }
}
/// Where the page begins on the screen.
fn inside(window: HWND) -> Option<(i32, i32)> {
    let mut p = windows_sys::Win32::Foundation::POINT { x: 0, y: 0 };
    // SAFETY: one struct of two numbers, filled by Windows
    (unsafe { windows_sys::Win32::Graphics::Gdi::ClientToScreen(window, &mut p) } != 0).then_some((p.x, p.y))
}

/// From now on this window answers where its bar is.
pub fn take(cc: &eframe::CreationContext) {
    if let Ok(RawWindowHandle::Win32(h)) = cc.window_handle().map(|h| h.as_raw()) {
        // SAFETY: the window is alive and belongs to this thread; hear() has the form Windows asks for
        unsafe {
            let window = h.hwnd.get() as HWND;
            SetWindowSubclass(window, Some(hear), 1, 0);
            // keeps the shadow around a window that has no frame of Windows' own to be seen
            DwmExtendFrameIntoClientArea(window, &MARGINS { cxLeftWidth: 0, cxRightWidth: 0, cyTopHeight: 1, cyBottomHeight: 0 });
            SetWindowPos(window, std::ptr::null_mut(), 0, 0, 0, 0, SWP_FRAMECHANGED | SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER);
        }
    }
}

/// Tells Windows where the bar is now. `holes`: what can be pressed in it.
pub fn tell(ctx: &egui::Context, high: f32, holes: &[Rect]) {
    let k = ctx.pixels_per_point();
    let px = |v: f32| (v * k).round() as i32;
    *BAR.lock().unwrap_or_else(PoisonError::into_inner) = Bar { high: px(high), holes: holes.iter().map(|r| [px(r.left()), px(r.top()), px(r.right()), px(r.bottom())]).collect() };
}

/// Draws the three buttons into the upper right corner; gives back where they are.
pub fn buttons(ui: &mut Ui, runs: &Runs) -> Rect {
    let full = ui.ctx().content_rect();
    let (big, awake) = ui.input(|i| (i.viewport().maximized.unwrap_or(false), i.focused));
    let all = Rect::from_min_size(pos2(full.right() - 3.0 * WIDE, full.top()), vec2(3.0 * WIDE, HIGH));
    // a quiet corner in the colour of the round buttons, or the thin lines would be lost in the bright dots
    let round = egui::CornerRadius { sw: 14, ..egui::CornerRadius::ZERO };
    ui.painter().rect_filled(all, round, Color32::from_rgba_unmultiplied(8, 18, 32, 235));
    for (n, key) in ["win:min", "win:max", "win:close"].into_iter().enumerate() {
        let rect = Rect::from_min_size(all.min + vec2(n as f32 * WIDE, 0.0), vec2(WIDE, HIGH));
        let r = ui.interact(rect, Id::unique(key), Sense::CLICK);
        let hot = r.hovered();
        if hot { if n == 2 { ui.painter().rect_filled(rect, 0.0, Color32::from_rgb(0xe2, 0x55, 0x4a)); } else { runs.focus(ui.painter(), rect.shrink2(vec2(if n == 0 { 5.0 } else { 3.0 }, 4.0)), 11.0); } }
        let line = Stroke::new(1.5, if hot && n < 2 { INK } else if hot { TEXT } else { white(if awake { 0.85 } else { 0.45 }) });
        // on whole pixels, so that the thin lines stay sharp
        let k = ui.ctx().pixels_per_point();
        let c = rect.center();
        let c = pos2((c.x * k).round() / k, (c.y * k).round() / k);
        let p = ui.painter();
        match n {
            0 => { p.hline(c.x - 5.5..=c.x + 5.5, c.y, line); }
            1 if big => {
                p.rect_stroke(Rect::from_min_max(c + vec2(-5.5, -2.5), c + vec2(2.5, 5.5)), 0.0, line, StrokeKind::Middle);
                p.add(Shape::line(vec![c + vec2(-2.5, -2.5), c + vec2(-2.5, -5.5), c + vec2(5.5, -5.5), c + vec2(5.5, 2.5), c + vec2(2.5, 2.5)], line));
            }
            1 => { p.rect_stroke(Rect::from_center_size(c, vec2(10.5, 10.5)), 0.0, line, StrokeKind::Middle); }
            _ => for s in [-1.0, 1.0] { p.line_segment([c + vec2(-5.0, -5.0 * s), c + vec2(5.0, 5.0 * s)], line); },
        }
        trial::seen(ui, key, rect);
        if r.clicked() {
            ui.ctx().send_viewport_cmd(match n { 0 => ViewportCommand::Minimized(true), 1 => ViewportCommand::Maximized(!big), _ => ViewportCommand::Close });
        }
    }
    // a thin line around the window, so that it stands out from a dark desktop
    if !big { ui.painter().rect_stroke(full, 0.0, Stroke::new(1.0, Color32::from_rgba_unmultiplied(47, 215, 198, if awake { 110 } else { 60 })), StrokeKind::Inside); }
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn places() {
        let bar = Bar { high: 100, holes: vec![[900, 0, 1000, 30], [400, 40, 500, 80]] };
        let at = |x, y| part((x, y), (1000, 600), 6, &bar);
        assert_eq!((at(2, 2), at(997, 1), at(2, 597), at(997, 597)), (HTTOPLEFT, HTTOPRIGHT, HTBOTTOMLEFT, HTBOTTOMRIGHT));
        assert_eq!((at(300, 2), at(300, 597), at(2, 300), at(997, 300)), (HTTOP, HTBOTTOM, HTLEFT, HTRIGHT));
        assert_eq!((at(300, 50), at(450, 60), at(950, 15), at(998, 15), at(300, 101)), (HTCAPTION, HTCLIENT, HTCLIENT, HTCLIENT, HTCLIENT));
        assert_eq!((at(950, 1), at(950, 3)), (HTTOP, HTCLIENT));
        let big = |x, y| part((x, y), (1000, 600), 0, &bar);
        assert_eq!((big(0, 0), big(999, 0), big(0, 599)), (HTCAPTION, HTCLIENT, HTCLIENT));
    }
}
