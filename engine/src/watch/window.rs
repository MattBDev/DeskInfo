//! # The watcher's hidden window
//!
//! Windows tells programs about screen, wallpaper, session and power changes by sending
//! *messages* to their windows. So the watcher makes a window that is never shown, just to
//! receive them. (It must be a normal top-level window: "message-only" windows don't get these
//! broadcasts.)
//!
//! Every message goes to [`window_proc`], the "window procedure": one function with a big
//! `match` on the message number. Windows calls it for us (from `DispatchMessageW` in the event
//! loop), which makes it a *callback*, like a Java event listener.

use super::{reason, tray, with};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::RemoteDesktop::{
    NOTIFY_FOR_THIS_SESSION, WTSRegisterSessionNotification,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, KillTimer, PBT_APMRESUMEAUTOMATIC, RegisterClassW,
    RegisterWindowMessageW, SPI_SETDESKWALLPAPER, SPI_SETWORKAREA, SetTimer, WINDOW_EX_STYLE,
    WM_COMMAND, WM_DISPLAYCHANGE, WM_POWERBROADCAST, WM_SETTINGCHANGE, WM_TIMER,
    WM_WTSSESSION_CHANGE, WNDCLASSW, WS_OVERLAPPED, WTS_CONSOLE_CONNECT, WTS_REMOTE_CONNECT,
    WTS_SESSION_UNLOCK,
};
use windows_core::w;

/// Timer ids: each timer on a window has a number, and `WM_TIMER` tells us which one fired.
pub const TIMER_DEBOUNCE: usize = 1;
const TIMER_REFRESH: usize = 2;

/// Creates the hidden window and signs it up for session (lock/unlock) messages.
pub fn create() -> Option<HWND> {
    // SAFETY: registers a window class and creates a window; the class name is a constant
    // string (`w!` makes a UTF-16 string at compile time).
    unsafe {
        let instance: HINSTANCE = GetModuleHandleW(None).map(|m| m.into()).unwrap_or_default();
        let class_name = w!("DeskInfoWatch");
        // A "window class" is a template for windows: mainly, which procedure handles messages.
        let class = WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            lpszClassName: class_name,
            ..Default::default()
        };
        RegisterClassW(&class);
        super::trace("class");
        let hwnd = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            class_name,
            w!("DeskInfo"),
            WS_OVERLAPPED,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(instance),
            None,
        )
        .ok()?;
        let _ = WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION);
        super::trace("window+wts");
        Some(hwnd)
    }
}

/// The message number Explorer broadcasts when the taskbar is (re)created.
pub fn taskbar_created_message() -> u32 {
    // SAFETY: a plain call with a constant string.
    unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) }
}

/// Starts (or stops, for 0) the "redraw every N minutes" timer.
pub fn set_refresh_timer(hwnd: HWND, minutes: u32) {
    // SAFETY: plain calls on our own window.
    unsafe {
        let _ = KillTimer(Some(hwnd), TIMER_REFRESH);
        if minutes > 0 {
            SetTimer(
                Some(hwnd),
                TIMER_REFRESH,
                minutes.saturating_mul(60_000),
                None,
            );
        }
    }
}

/// The window procedure: Windows calls this for every message sent to our window.
///
/// `extern "system"` makes it use the calling convention Windows expects of callbacks.
/// `wparam` and `lparam` are two numbers whose meaning depends on the message.
unsafe extern "system" fn window_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        // The monitors changed: one was added or removed, or a resolution or DPI changed.
        WM_DISPLAYCHANGE => super::raise(hwnd, reason::DISPLAY),
        WM_SETTINGCHANGE => {
            let setting = wparam.0 as u32;
            if setting == SPI_SETDESKWALLPAPER.0 {
                // While our own redraw runs, the change is ours: nothing to do.
                if !super::busy() {
                    super::raise(hwnd, reason::WALLPAPER);
                }
            } else if setting == SPI_SETWORKAREA.0 {
                super::raise(hwnd, reason::DISPLAY); // the taskbar moved or changed size
            }
        }
        WM_WTSSESSION_CHANGE => {
            let event = wparam.0 as u32;
            if event == WTS_CONSOLE_CONNECT
                || event == WTS_REMOTE_CONNECT
                || event == WTS_SESSION_UNLOCK
            {
                super::raise(hwnd, reason::SESSION);
            }
        }
        WM_POWERBROADCAST => {
            if wparam.0 as u32 == PBT_APMRESUMEAUTOMATIC {
                super::raise(hwnd, reason::SESSION); // woke up from sleep
            }
        }
        WM_TIMER => on_timer(hwnd, wparam.0),
        tray::WM_TRAY => tray::on_message(hwnd, lparam),
        WM_COMMAND => tray::on_menu_command(hwnd, wparam.0 & 0xFFFF), // low 16 bits: the item id
        _ => {
            // Explorer restarted, so the tray icon is gone: add it again.
            if message != 0
                && Some(message) == with(|w| w.taskbar_created)
                && with(|w| w.tray_enabled).unwrap_or(false)
            {
                tray::add(hwnd);
            }
            // Let Windows handle every message we don't.
            // SAFETY: passes the message on unchanged.
            return unsafe { DefWindowProcW(hwnd, message, wparam, lparam) };
        }
    }
    LRESULT(0)
}

fn on_timer(hwnd: HWND, timer: usize) {
    if timer == TIMER_DEBOUNCE {
        // Quiet for long enough: stop the timer and redraw for everything collected so far.
        // SAFETY: a plain call on our own window.
        let _ = unsafe { KillTimer(Some(hwnd), TIMER_DEBOUNCE) };
        let why = with(|w| std::mem::take(&mut w.pending)).unwrap_or(0);
        super::start_redraw(hwnd, why);
        if why & reason::CONFIG != 0 {
            apply_config_change(hwnd); // the tray or timer settings may have changed
        }
        if why & reason::NETWORK != 0 && with(|w| w.tray_enabled).unwrap_or(false) {
            tray::update(hwnd); // the tooltip shows the IP address
        }
    } else if timer == TIMER_REFRESH {
        super::raise(hwnd, reason::TIMER);
    }
}

/// Applies the parts of a changed config that the watcher itself uses: the tray icon and the
/// refresh timer.
fn apply_config_change(hwnd: HWND) {
    let cfg = crate::commands::load_config(&super::config_path());
    let was_enabled =
        with(|w| std::mem::replace(&mut w.tray_enabled, cfg.tray_icon)).unwrap_or(false);
    match (was_enabled, cfg.tray_icon) {
        (false, true) => tray::add(hwnd),
        (true, false) => tray::remove(hwnd),
        _ => {}
    }
    set_refresh_timer(hwnd, cfg.refresh_minutes);
}
