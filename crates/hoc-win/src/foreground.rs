//! Foreground process lookup used by auto-profiles.
//!
//! Returns the executable file name of whatever owns the foreground window
//! (e.g. `Cyberpunk2077.exe`), case-insensitively matched against the
//! `[[auto_profiles]]` entries in `hoc.toml`.
//!
//! Direct `extern "system"` declarations — no `windows` crate dependency.

#![allow(non_camel_case_types)]
#![allow(non_snake_case)]

use std::ffi::c_void;

pub type BOOL = i32;
pub type HWND = *mut c_void;
pub type HANDLE = *mut c_void;
pub type DWORD = u32;

const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;

#[link(name = "user32")]
extern "system" {
    fn GetForegroundWindow() -> HWND;
    fn GetWindowThreadProcessId(hWnd: HWND, lpdwProcessId: *mut u32) -> DWORD;
}

#[link(name = "kernel32")]
extern "system" {
    fn OpenProcess(dwDesiredAccess: u32, bInheritHandle: BOOL, dwProcessId: DWORD) -> HANDLE;
    fn CloseHandle(hObject: HANDLE) -> BOOL;
    fn QueryFullProcessImageNameW(
        hProcess: HANDLE,
        dwFlags: u32,
        lpExeName: *mut u16,
        lpdwSize: *mut u32,
    ) -> BOOL;
}

/// File name (with extension) of the foreground process, lowercase.
///
/// `None` when there is no foreground window or the process cannot be
/// opened (e.g. elevated processes when Hoc runs unelevated).
pub fn foreground_process_name() -> Option<String> {
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.is_null() {
            return None;
        }
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid == 0 {
            return None;
        }
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return None;
        }
        // MAX_PATH is not enough for paths with \\?\ prefixes; use a large
        // buffer as QueryFullProcessImageNameW takes a capacity in/out.
        let mut buf = [0u16; 1024];
        let mut size = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(process, 0, buf.as_mut_ptr(), &mut size);
        CloseHandle(process);
        if ok == 0 || size == 0 {
            return None;
        }
        let full = String::from_utf16_lossy(&buf[..size as usize]);
        let name = full.rsplit(['\\', '/']).next().unwrap_or(&full);
        if name.is_empty() {
            None
        } else {
            Some(name.to_lowercase())
        }
    }
}
