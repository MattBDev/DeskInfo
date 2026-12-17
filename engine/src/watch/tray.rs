//! # The tray icon
//!
//! The small icon in the notification area (next to the clock). Hovering shows the computer
//! name and IP address; clicking opens a menu.
//!
//! Windows' tray API takes one C struct, `NOTIFYICONDATAW`, for everything: add, change, remove.
//! Clicks come back to our hidden window as a message we choose ([`WM_TRAY`]).

use super::{reason, spawn_self, with};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, POINT};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NIM_SETVERSION,
    NOTIFYICON_VERSION_4, NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, GetCursorPos, IDI_INFORMATION, LoadIconW,
    MF_SEPARATOR, MF_STRING, SetForegroundWindow, TPM_BOTTOMALIGN, TPM_RIGHTBUTTON, TrackPopupMenu,
    WM_APP, WM_CONTEXTMENU, WM_LBUTTONDBLCLK, WM_LBUTTONUP, WM_RBUTTONUP,
};
use windows_core::{PCWSTR, w};

/// The message the tray icon sends to our window. `WM_APP` and up are free for programs to use.
pub const WM_TRAY: u32 = WM_APP + 1;
/// Our icon's number. A program can have several tray icons; we have one.
const ICON_ID: u32 = 1;
/// The icon built into DeskInfo.exe (resource number 1).
const APP_ICON_RESOURCE: usize = 1;
/// The tooltip holds at most 128 UTF-16 characters, including the terminating zero.
const MAX_TIP_LENGTH: usize = 127;

// Menu item ids.
const ID_INFO: usize = 1;
const ID_REFRESH: usize = 2;
const ID_SETTINGS: usize = 3;
const ID_RESTORE_EXIT: usize = 4;
const ID_EXIT: usize = 5;

pub fn add(hwnd: HWND) {
    let mut data = icon_data(hwnd);
    // SAFETY: Windows copies what it needs out of `data` during each call.
    unsafe {
        let _ = Shell_NotifyIconW(NIM_ADD, &data);
        // Version 4 is the modern behaviour (tooltips and clicks as current Windows expects).
        data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
        let _ = Shell_NotifyIconW(NIM_SETVERSION, &data);
    }
}

/// Refreshes the tooltip (after the IP address changed).
pub fn update(hwnd: HWND) {
    // SAFETY: as in `add`.
    unsafe {
        let _ = Shell_NotifyIconW(NIM_MODIFY, &icon_data(hwnd));
    }
}

pub fn remove(hwnd: HWND) {
    let data = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: ICON_ID,
        ..Default::default()
    };
    // SAFETY: as in `add`.
    unsafe {
        let _ = Shell_NotifyIconW(NIM_DELETE, &data);
    }
}

/// The struct describing our icon: which window gets its clicks, the picture, the tooltip.
fn icon_data(hwnd: HWND) -> NOTIFYICONDATAW {
    // `cbSize` tells Windows which version of the struct this is (see `docs/guide/03-...`).
    let mut data = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: ICON_ID,
        ..Default::default()
    };
    // Which of the fields below are filled in.
    data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP;
    data.uCallbackMessage = WM_TRAY;
    // SAFETY: loads an icon. A resource *number* is passed where a name pointer is expected
    // (C's MAKEINTRESOURCE trick): small values like 1 can't be real addresses, so Windows
    // knows it's a number.
    unsafe {
        let instance: HINSTANCE = GetModuleHandleW(None).map(|m| m.into()).unwrap_or_default();
        let app_icon = PCWSTR(std::ptr::without_provenance(APP_ICON_RESOURCE));
        data.hIcon = LoadIconW(Some(instance), app_icon)
            .or_else(|_| LoadIconW(None, IDI_INFORMATION)) // the standard "i" icon
            .unwrap_or_default();
    }
    // `szTip` is a fixed-size UTF-16 array inside the struct, already full of zeros. We copy our
    // text into the start of it; the zero after it marks the end (a C string).
    let tip: Vec<u16> = tip_text().encode_utf16().take(MAX_TIP_LENGTH).collect();
    data.szTip[..tip.len()].copy_from_slice(&tip);
    data
}

/// "DeskInfo – PC-NAME" and, on a second line, the first IPv4 address.
fn tip_text() -> String {
    use crate::template::Source;
    let mut info = crate::sysinfo::SysInfo::new(true);
    let name = info.get("ComputerName").unwrap_or_default();
    // `{IPv4}` gives lines like "192.168.1.20 (Wi-Fi)"; keep just the first address.
    let addresses = info.get("IPv4").unwrap_or_default();
    let first_line = addresses.lines().next().unwrap_or("");
    let ip = first_line.split(" (").next().unwrap_or("");
    if ip.is_empty() {
        format!("DeskInfo – {name}")
    } else {
        format!("DeskInfo – {name}\n{ip}")
    }
}

/// A mouse event on the icon. The low 16 bits of `lparam` say which.
pub fn on_message(hwnd: HWND, lparam: LPARAM) {
    let event = (lparam.0 & 0xFFFF) as u32;
    if event == WM_LBUTTONDBLCLK {
        on_menu_command(hwnd, ID_INFO);
    } else if event == WM_RBUTTONUP || event == WM_LBUTTONUP || event == WM_CONTEXTMENU {
        show_menu(hwnd);
    }
}

fn show_menu(hwnd: HWND) {
    // SAFETY: builds a menu, shows it until the user picks or dismisses, then frees it. The
    // chosen item arrives as a WM_COMMAND message.
    unsafe {
        let Ok(menu) = CreatePopupMenu() else { return };
        let _ = AppendMenuW(menu, MF_STRING, ID_INFO, w!("Show info"));
        let _ = AppendMenuW(menu, MF_STRING, ID_REFRESH, w!("Refresh now"));
        let _ = AppendMenuW(menu, MF_STRING, ID_SETTINGS, w!("Settings…"));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = AppendMenuW(menu, MF_STRING, ID_EXIT, w!("Stop watching"));
        let _ = AppendMenuW(
            menu,
            MF_STRING,
            ID_RESTORE_EXIT,
            w!("Restore wallpaper and stop"),
        );
        let mut cursor = POINT::default();
        let _ = GetCursorPos(&mut cursor);
        // Without this, the menu wouldn't close when the user clicks somewhere else.
        let _ = SetForegroundWindow(hwnd);
        let _ = TrackPopupMenu(
            menu,
            TPM_RIGHTBUTTON | TPM_BOTTOMALIGN,
            cursor.x,
            cursor.y,
            None,
            hwnd,
            None,
        );
        let _ = DestroyMenu(menu);
    }
}

/// A menu item was chosen.
pub fn on_menu_command(hwnd: HWND, id: usize) {
    match id {
        // Info, settings and restore run in their own process, so the watcher never loads the
        // drawing, WMI, .NET or WinUI code, and has nothing left over when they close.
        ID_INFO => {
            let _ = spawn_self(&["--info"]);
        }
        ID_REFRESH => super::raise(hwnd, reason::MANUAL),
        ID_SETTINGS => {
            let _ = spawn_self(&["--settings"]);
        }
        ID_EXIT => {
            with(|w| w.quit = true);
        }
        ID_RESTORE_EXIT => {
            let _ = spawn_self(&["--restore"]);
            with(|w| w.quit = true);
        }
        _ => {}
    }
}
