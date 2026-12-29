//! Downloads from the manager's own page on GitHub, with what Windows brings along. Nothing about the player is sent.

use std::ptr::{null, null_mut};

use windows_sys::Win32::Networking::WinHttp::*;

use crate::Res;

struct Handle(*mut core::ffi::c_void);
impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: a handle that Windows gave, closed once
        if !self.0.is_null() { unsafe { WinHttpCloseHandle(self.0) }; }
    }
}

fn wide(text: &str) -> Vec<u16> { text.encode_utf16().chain([0]).collect() }

/// The bytes behind https://`host``path`, at most `most`. `told` hears how many there are so far.
pub(crate) fn get(host: &str, path: &str, most: u64, told: &mut dyn FnMut(u64)) -> Res<Vec<u8>> {
    #[cfg(feature = "trial")]
    if let Ok(folder) = std::env::var("FBX_NET") {
        let name = path.split('?').next().unwrap_or(path).rsplit('/').next().unwrap_or_default();
        let bytes = std::fs::read(std::path::Path::new(&folder).join(name)).map_err(|_| "GitHub could not be reached.".to_string())?;
        for n in 1..=8 { told(bytes.len() as u64 * n / 8); std::thread::sleep(std::time::Duration::from_millis(150)); }
        return Ok(bytes);
    }
    let gone = || "GitHub could not be reached. Is the internet connection on?".to_string();
    let (agent, server, verb, object) = (wide("FBX-Mod-Manager"), wide(host), wide("GET"), wide(path));
    // SAFETY: every text ends with a zero and lives until the function returns, every handle is checked before it is used and closed
    // by its guard, and each buffer is as long as Windows is told.
    unsafe {
        let session = Handle(WinHttpOpen(agent.as_ptr(), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, null(), null(), 0));
        if session.0.is_null() { return Err(gone()) }
        WinHttpSetTimeouts(session.0, 8000, 8000, 15000, 30000);
        let connection = Handle(WinHttpConnect(session.0, server.as_ptr(), 443, 0));
        if connection.0.is_null() { return Err(gone()) }
        let request = Handle(WinHttpOpenRequest(connection.0, verb.as_ptr(), object.as_ptr(), null(), null(), null(), WINHTTP_FLAG_SECURE));
        if request.0.is_null() || WinHttpSendRequest(request.0, null(), 0, null(), 0, 0, 0) == 0 || WinHttpReceiveResponse(request.0, null_mut()) == 0 { return Err(gone()) }
        let (mut status, mut size) = (0u32, 4u32);
        let what = WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER;
        if WinHttpQueryHeaders(request.0, what, null(), (&raw mut status).cast(), &raw mut size, null_mut()) == 0 || status != 200 { return Err(format!("GitHub answered with {status}. Try it again later.")) }
        let (mut out, mut part) = (Vec::new(), vec![0u8; 1 << 16]);
        loop {
            let mut got = 0u32;
            if WinHttpReadData(request.0, part.as_mut_ptr().cast(), part.len() as u32, &raw mut got) == 0 { return Err("The download broke off. Try it again.".into()) }
            if got == 0 { return Ok(out) }
            out.extend_from_slice(&part[..got as usize]);
            if out.len() as u64 > most { return Err("The download is larger than it should be.".into()) }
            told(out.len() as u64);
        }
    }
}
