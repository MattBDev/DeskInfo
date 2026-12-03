//! Reference point for the watcher's memory: the smallest useful windowed process. It creates a
//! hidden top-level window and waits for messages, with nothing else loaded. CI measures it next to
//! `DeskInfo.exe --watch` so the watcher's cost can be read as "floor + overhead".
#![windows_subsystem = "windows"]

#[cfg(windows)]
use windows::Win32::{Foundation::*, UI::WindowsAndMessaging::*};

#[cfg(windows)]
unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(h, m, w, l) }
}

#[cfg(windows)]
fn main() {
    use windows_core::w;
    unsafe {
        let wc = WNDCLASSW {
            lpfnWndProc: Some(proc),
            lpszClassName: w!("Floor"),
            ..Default::default()
        };
        RegisterClassW(&wc);
        let _ = CreateWindowExW(
            Default::default(),
            w!("Floor"),
            w!("Floor"),
            WS_OVERLAPPED,
            0,
            0,
            0,
            0,
            None,
            None,
            None,
            None,
        );
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            DispatchMessageW(&msg);
        }
    }
}

#[cfg(not(windows))]
fn main() {}
