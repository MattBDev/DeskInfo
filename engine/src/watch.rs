//! `--watch`: stay resident with one thread and no polling. A hidden top-level window receives the
//! broadcasts we care about; the thread sleeps in MsgWaitForMultipleObjects between events.
//!
//! The watcher never draws. Each redraw runs `DeskInfo.exe --redraw <reasons>` as a child process, so
//! Direct2D, DirectWrite, WIC, COM and WMI are loaded only for the second or two a redraw takes and
//! are gone again when the child exits. Together with delay-loading (build.rs), that keeps the idle
//! watcher to kernel32/user32/iphlpapi and well under 1 MB of private memory.
//!
//! Redraw triggers: display change (dock/undock, resolution, DPI, rotation), wallpaper change by the
//! user, session unlock/reconnect, resume from sleep, IP address change, config file saved, and an
//! optional refresh timer. Bursts are debounced to one redraw 2 s after things go quiet.

use crate::win::{Paths, log, to_hstring};
use std::cell::RefCell;
use std::path::PathBuf;
use std::time::SystemTime;
use windows::Win32::Foundation::*;
use windows::Win32::NetworkManagement::IpHelper::{CancelIPChangeNotify, NotifyAddrChange};
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::IO::OVERLAPPED;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::RemoteDesktop::{
    NOTIFY_FOR_THIS_SESSION, WTSRegisterSessionNotification,
};
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows_core::{PCWSTR, w};

pub const QUIT_EVENT: &str = r"Local\DeskInfo.Quit";
const MUTEX: &str = r"Local\DeskInfo.Watch";

const TIMER_DEBOUNCE: usize = 1;
const TIMER_REFRESH: usize = 2;
const WM_TRAY: u32 = WM_APP + 1;

const R_DISPLAY: u32 = 1;
const R_NETWORK: u32 = 2;
const R_SESSION: u32 = 4;
const R_WALLPAPER: u32 = 8;
const R_TIMER: u32 = 16;
const R_CONFIG: u32 = 32;
const R_MANUAL: u32 = 64;

const ID_INFO: usize = 1;
const ID_REFRESH: usize = 2;
const ID_SETTINGS: usize = 3;
const ID_RESTORE_EXIT: usize = 4;
const ID_EXIT: usize = 5;

struct Watch {
    cfg_path: PathBuf,
    child: Option<std::process::Child>,
    pending: u32,
    tray: bool,
    taskbar_created: u32,
    quit: bool,
}

thread_local! {
    static STATE: RefCell<Option<Watch>> = const { RefCell::new(None) };
}

fn with<R>(f: impl FnOnce(&mut Watch) -> R) -> Option<R> {
    STATE.with(|s| s.borrow_mut().as_mut().map(f))
}

pub fn signal_quit() {
    unsafe {
        if let Ok(ev) = OpenEventW(EVENT_MODIFY_STATE, false, &to_hstring(QUIT_EVENT)) {
            let _ = SetEvent(ev);
            let _ = CloseHandle(ev);
        }
    }
}

/// With DESKINFO_TRACE set, logs private memory and whether COM is loaded at each startup step.
pub fn trace(step: &str) {
    if std::env::var_os("DESKINFO_TRACE").is_none() {
        return;
    }
    use windows::Win32::System::ProcessStatus::{
        K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX,
    };
    unsafe {
        let mut pmc = PROCESS_MEMORY_COUNTERS_EX {
            cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
            ..Default::default()
        };
        let _ = K32GetProcessMemoryInfo(
            GetCurrentProcess(),
            &mut pmc as *mut _ as *mut PROCESS_MEMORY_COUNTERS,
            pmc.cb,
        );
        let com = GetModuleHandleW(w!("combase.dll")).is_ok();
        log(&format!(
            "trace {step}: private {} KB, combase {}",
            pmc.PrivateUsage / 1024,
            if com { "loaded" } else { "-" }
        ));
    }
}

pub fn run(cfg_path: PathBuf) -> i32 {
    trace("start");
    unsafe {
        let Ok(mutex) = CreateMutexW(None, true, &to_hstring(MUTEX)) else {
            return 1;
        };
        if GetLastError() == ERROR_ALREADY_EXISTS {
            log("Watcher already running; exiting.");
            return 0;
        }
        let Ok(quit) = CreateEventW(None, true, false, &to_hstring(QUIT_EVENT)) else {
            return 1;
        };
        let _ = ResetEvent(quit);

        // No keyboard input ever reaches this window. Turning input methods off for the process
        // keeps the text-input framework (msctf, and COM with it) from attaching to the window.
        let _ = windows::Win32::UI::Input::Ime::ImmDisableIME(u32::MAX);

        let hinst: HINSTANCE = GetModuleHandleW(None).map(|m| m.into()).unwrap_or_default();
        let class = w!("DeskInfoWatch");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: hinst,
            lpszClassName: class,
            ..Default::default()
        };
        RegisterClassW(&wc);
        trace("class");
        // A real (hidden) top-level window: message-only windows don't get broadcast messages.
        let Ok(hwnd) = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            class,
            w!("DeskInfo"),
            WS_OVERLAPPED,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(hinst),
            None,
        ) else {
            return 1;
        };
        let _ = WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION);
        trace("window+wts");

        let cfg = crate::commands::load_config(&cfg_path);
        STATE.with(|s| {
            *s.borrow_mut() = Some(Watch {
                cfg_path: cfg_path.clone(),
                child: None,
                pending: 0,
                tray: cfg.tray_icon,
                taskbar_created: RegisterWindowMessageW(w!("TaskbarCreated")),
                quit: false,
            })
        });
        if cfg.tray_icon {
            tray_add(hwnd);
        }
        if cfg.refresh_minutes > 0 {
            SetTimer(
                Some(hwnd),
                TIMER_REFRESH,
                cfg.refresh_minutes.saturating_mul(60_000),
                None,
            );
        }

        // IP address changes, via an overlapped NotifyAddrChange on an event we can wait on.
        let addr_event = CreateEventW(None, false, false, PCWSTR::null()).unwrap_or_default();
        let ov = OVERLAPPED {
            hEvent: addr_event,
            ..Default::default()
        };
        let mut ignored = HANDLE::default();
        NotifyAddrChange(&mut ignored, &ov);
        trace("addrchange");

        // Config file saves: watch the folder, then compare the file's timestamp.
        let cfg_dir = cfg_path
            .parent()
            .map(|p| p.to_path_buf())
            .unwrap_or_default();
        let _ = std::fs::create_dir_all(&cfg_dir);
        let dir_change = FindFirstChangeNotificationW(
            &to_hstring(&cfg_dir.to_string_lossy()),
            false,
            FILE_NOTIFY_CHANGE_LAST_WRITE | FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_SIZE,
        )
        .unwrap_or(INVALID_HANDLE_VALUE);
        let mtime = |p: &PathBuf| std::fs::metadata(p).and_then(|m| m.modified()).ok();
        let mut cfg_stamp: Option<SystemTime> = mtime(&cfg_path);
        trace("dirwatch");

        log("Watcher started.");
        render(hwnd, R_MANUAL);
        trace("spawned");

        let mut handles = vec![quit, addr_event];
        if dir_change != INVALID_HANDLE_VALUE {
            handles.push(dir_change);
        }
        loop {
            let r = MsgWaitForMultipleObjects(Some(&handles), false, INFINITE, QS_ALLINPUT).0;
            match r {
                0 => break, // quit event
                1 => {
                    raise(hwnd, R_NETWORK);
                    NotifyAddrChange(&mut ignored, &ov);
                }
                2 if handles.len() > 2 => {
                    let _ = FindNextChangeNotification(dir_change);
                    let now = mtime(&cfg_path);
                    if now != cfg_stamp {
                        cfg_stamp = now;
                        raise(hwnd, R_CONFIG);
                    }
                }
                _ => {
                    let mut msg = MSG::default();
                    while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                        let _ = TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                    if with(|w| w.quit).unwrap_or(false) {
                        break;
                    }
                }
            }
        }

        tray_remove(hwnd);
        let _ = CancelIPChangeNotify(&ov);
        if dir_change != INVALID_HANDLE_VALUE {
            let _ = FindCloseChangeNotification(dir_change);
        }
        let _ = DestroyWindow(hwnd);
        let _ = CloseHandle(addr_event);
        let _ = CloseHandle(quit);
        let _ = CloseHandle(mutex);
        log("Watcher stopped.");
        0
    }
}

fn raise(hwnd: HWND, reason: u32) {
    with(|w| w.pending |= reason);
    // Re-arming the same timer id restarts it: that's the debounce.
    unsafe { SetTimer(Some(hwnd), TIMER_DEBOUNCE, 2000, None) };
}

/// Is a redraw child still running? Reaps it if it has finished.
fn busy() -> bool {
    with(|w| match w.child.as_mut().map(|c| c.try_wait()) {
        Some(Ok(None)) => true,
        _ => {
            w.child = None;
            false
        }
    })
    .unwrap_or(false)
}

fn spawn_self(args: &[&str]) -> Option<std::process::Child> {
    let cfg_path = with(|w| w.cfg_path.clone())?;
    let exe = std::env::current_exe().ok()?;
    match std::process::Command::new(exe)
        .args(args)
        .arg("--config")
        .arg(&cfg_path)
        .spawn()
    {
        Ok(c) => Some(c),
        Err(e) => {
            log(&format!("Couldn't start a redraw: {e}"));
            None
        }
    }
}

fn render(hwnd: HWND, reason: u32) {
    if busy() {
        // One redraw at a time: try again once the current one is done.
        raise(hwnd, reason);
        return;
    }
    let child = spawn_self(&["--redraw", &reason.to_string()]);
    with(|w| w.child = child);
    trim();
}

/// Hands idle pages back to Windows; the watcher won't touch them until the next event.
fn trim() {
    unsafe {
        let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
    }
}

/// Runs in the child process started by the watcher (`--redraw <reasons>`).
pub fn redraw(cfg: &crate::config::Config, reason: u32) {
    // Setting the wallpaper ourselves also broadcasts a wallpaper change. Only act on one if a monitor
    // now shows something we didn't put there – otherwise we'd redraw forever.
    if reason == R_WALLPAPER && !crate::engine::has_foreign_wallpaper() {
        return;
    }
    let names = [
        (R_DISPLAY, "display"),
        (R_NETWORK, "network"),
        (R_SESSION, "session"),
        (R_WALLPAPER, "wallpaper"),
        (R_TIMER, "timer"),
        (R_CONFIG, "config"),
        (R_MANUAL, "manual"),
    ];
    let why: Vec<&str> = names
        .iter()
        .filter(|(b, _)| reason & b != 0)
        .map(|(_, n)| *n)
        .collect();
    log(&format!("Redraw: {}", why.join(", ")));
    if let Err(e) = crate::commands::render_and_export(cfg, false) {
        log(&format!("Render failed: {e}"));
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_DISPLAYCHANGE => raise(hwnd, R_DISPLAY),
            WM_SETTINGCHANGE => {
                if wp.0 as u32 == SPI_SETDESKWALLPAPER.0 {
                    // While our own redraw runs, the change is ours: nothing to do.
                    if !busy() {
                        raise(hwnd, R_WALLPAPER);
                    }
                } else if wp.0 as u32 == SPI_SETWORKAREA.0 {
                    raise(hwnd, R_DISPLAY); // taskbar moved/resized
                }
            }
            WM_WTSSESSION_CHANGE => {
                // WTS_CONSOLE_CONNECT=1, WTS_REMOTE_CONNECT=3, WTS_SESSION_UNLOCK=8
                if matches!(wp.0, 1 | 3 | 8) {
                    raise(hwnd, R_SESSION);
                }
            }
            WM_POWERBROADCAST => {
                if wp.0 == 0x12 {
                    raise(hwnd, R_SESSION); // PBT_APMRESUMEAUTOMATIC
                }
            }
            WM_TIMER => {
                if wp.0 == TIMER_DEBOUNCE {
                    let _ = KillTimer(Some(hwnd), TIMER_DEBOUNCE);
                    let reason = with(|w| std::mem::take(&mut w.pending)).unwrap_or(0);
                    render(hwnd, reason);
                    // The config (tray / refresh interval) may have changed.
                    if reason & R_CONFIG != 0 {
                        apply_config_change(hwnd);
                    }
                    if reason & R_NETWORK != 0 && with(|w| w.tray).unwrap_or(false) {
                        tray_update(hwnd); // the tooltip shows the IP
                    }
                } else if wp.0 == TIMER_REFRESH {
                    raise(hwnd, R_TIMER);
                }
            }
            WM_TRAY => {
                let ev = (lp.0 & 0xFFFF) as u32;
                if ev == WM_LBUTTONDBLCLK {
                    menu_command(hwnd, ID_INFO);
                } else if ev == WM_RBUTTONUP || ev == WM_LBUTTONUP || ev == WM_CONTEXTMENU {
                    show_menu(hwnd);
                }
            }
            WM_COMMAND => menu_command(hwnd, wp.0 & 0xFFFF),
            _ => {
                if msg != 0
                    && Some(msg) == with(|w| w.taskbar_created)
                    && with(|w| w.tray).unwrap_or(false)
                {
                    tray_add(hwnd); // Explorer restarted
                }
                return DefWindowProcW(hwnd, msg, wp, lp);
            }
        }
        LRESULT(0)
    }
}

fn apply_config_change(hwnd: HWND) {
    let Some(path) = with(|w| w.cfg_path.clone()) else {
        return;
    };
    let cfg = crate::commands::load_config(&path);
    let was = with(|w| std::mem::replace(&mut w.tray, cfg.tray_icon)).unwrap_or(false);
    match (was, cfg.tray_icon) {
        (false, true) => tray_add(hwnd),
        (true, false) => tray_remove(hwnd),
        _ => {}
    }
    unsafe {
        let _ = KillTimer(Some(hwnd), TIMER_REFRESH);
        if cfg.refresh_minutes > 0 {
            SetTimer(
                Some(hwnd),
                TIMER_REFRESH,
                cfg.refresh_minutes.saturating_mul(60_000),
                None,
            );
        }
    }
}

// ---------------------------------------------------------------------- tray

fn tip_text() -> String {
    use crate::template::Source;
    let mut si = crate::sysinfo::SysInfo::new(true);
    let name = si.get("ComputerName").unwrap_or_default();
    let ip = si.get("IPv4").unwrap_or_default();
    let ip = ip
        .lines()
        .next()
        .unwrap_or("")
        .split(" (")
        .next()
        .unwrap_or("")
        .to_string();
    if ip.is_empty() {
        format!("DeskInfo – {name}")
    } else {
        format!("DeskInfo – {name}\n{ip}")
    }
}

fn tray_data(hwnd: HWND) -> NOTIFYICONDATAW {
    let mut d = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        ..Default::default()
    };
    d.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP;
    d.uCallbackMessage = WM_TRAY;
    unsafe {
        let hinst: HINSTANCE = GetModuleHandleW(None).map(|m| m.into()).unwrap_or_default();
        // Icon resource 1 if the exe has one, otherwise the standard "information" icon.
        d.hIcon = LoadIconW(
            Some(hinst),
            PCWSTR(std::ptr::without_provenance(1)), /* MAKEINTRESOURCE(1) */
        )
        .or_else(|_| LoadIconW(None, IDI_INFORMATION))
        .unwrap_or_default();
    }
    let tip: Vec<u16> = tip_text().encode_utf16().take(127).collect();
    d.szTip[..tip.len()].copy_from_slice(&tip);
    d
}

fn tray_add(hwnd: HWND) {
    unsafe {
        let mut d = tray_data(hwnd);
        let _ = Shell_NotifyIconW(NIM_ADD, &d);
        d.Anonymous.uVersion = NOTIFYICON_VERSION_4;
        let _ = Shell_NotifyIconW(NIM_SETVERSION, &d);
    }
}

fn tray_update(hwnd: HWND) {
    unsafe {
        let _ = Shell_NotifyIconW(NIM_MODIFY, &tray_data(hwnd));
    }
}

fn tray_remove(hwnd: HWND) {
    unsafe {
        let d = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: 1,
            ..Default::default()
        };
        let _ = Shell_NotifyIconW(NIM_DELETE, &d);
    }
}

fn show_menu(hwnd: HWND) {
    unsafe {
        let Ok(m) = CreatePopupMenu() else { return };
        let _ = AppendMenuW(m, MF_STRING, ID_INFO, w!("Show info"));
        let _ = AppendMenuW(m, MF_STRING, ID_REFRESH, w!("Refresh now"));
        let _ = AppendMenuW(m, MF_STRING, ID_SETTINGS, w!("Settings…"));
        let _ = AppendMenuW(m, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = AppendMenuW(m, MF_STRING, ID_EXIT, w!("Stop watching"));
        let _ = AppendMenuW(
            m,
            MF_STRING,
            ID_RESTORE_EXIT,
            w!("Restore wallpaper and stop"),
        );
        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        // Required so the menu closes when the user clicks elsewhere.
        let _ = SetForegroundWindow(hwnd);
        let _ = TrackPopupMenu(
            m,
            TPM_RIGHTBUTTON | TPM_BOTTOMALIGN,
            pt.x,
            pt.y,
            None,
            hwnd,
            None,
        );
        let _ = DestroyMenu(m);
    }
}

fn menu_command(hwnd: HWND, id: usize) {
    match id {
        // Both run in their own process so the watcher never loads the drawing/WMI code.
        ID_INFO => {
            let _ = spawn_self(&["--info"]);
        }
        ID_REFRESH => raise(hwnd, R_MANUAL),
        ID_SETTINGS => crate::launch::open_settings(
            &with(|w| w.cfg_path.clone()).unwrap_or_else(Paths::default_config),
        ),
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
