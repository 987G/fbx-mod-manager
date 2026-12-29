//! Windows' own window for choosing a folder.

use std::path::PathBuf;

use windows_sys::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoTaskMemFree, CoUninitialize};
use windows_sys::Win32::UI::Shell::{BIF_NEWDIALOGSTYLE, BIF_RETURNONLYFSDIRS, BROWSEINFOW, SHBrowseForFolderW, SHGetPathFromIDListW};
use windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow;

/// Asks for a folder. None: the player closed the window.
pub fn folder(title: &str) -> Option<PathBuf> {
    let title: Vec<u16> = title.encode_utf16().chain([0]).collect();
    let mut path = [0u16; 1024];
    // SAFETY: a struct of plain numbers and pointers, for which all zeros is valid; the texts live until the calls return.
    // The list Windows gives back is freed as it asks for.
    let found = unsafe {
        let started = CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED as u32) >= 0;
        let mut info: BROWSEINFOW = std::mem::zeroed();
        info.hwndOwner = GetForegroundWindow(); // the manager's page, where the button was just pressed
        info.lpszTitle = title.as_ptr();
        info.ulFlags = BIF_NEWDIALOGSTYLE | BIF_RETURNONLYFSDIRS;
        let list = SHBrowseForFolderW(&raw const info);
        let found = !list.is_null() && SHGetPathFromIDListW(list, path.as_mut_ptr()) != 0;
        CoTaskMemFree(list.cast());
        if started {
            CoUninitialize();
        }
        found
    };
    let end = path.iter().position(|c| *c == 0).unwrap_or(0);
    (found && end > 0).then(|| PathBuf::from(String::from_utf16_lossy(&path[..end])))
}
