//! # The watcher (`--watch`)
//!
//! The watcher stays running in the background and redraws the wallpaper whenever something
//! changes: a monitor is plugged in or out (docking), the resolution or scaling changes, the user
//! picks a new wallpaper, the PC is unlocked or wakes from sleep, the IP address changes, the
//! config file is saved, or an optional timer fires.
//!
//! It never checks "has anything changed?" in a loop (that's called polling and wastes power).
//! Instead it sleeps until Windows wakes it, in one call: `MsgWaitForMultipleObjects`, which
//! waits for *either* a window message *or* one of several "events" (Windows' signal flags).
//! See [`event_loop`]. It works much like the JavaScript event loop or Swing's event thread:
//! one thread waits for things to happen and handles them one at a time.
//!
//! **Debouncing.** Docking a laptop sends a burst of messages over a second or two. Each one
//! calls [`raise`], which records the reason and restarts a 2-second timer. Only when things have
//! been quiet for 2 seconds does the timer fire and one redraw happen.
//!
//! **Staying small.** The watcher never draws itself. Each redraw runs
//! `DeskInfo.exe --redraw <reasons>` as a separate, short-lived process ([`start_redraw`]). So
//! the graphics, COM and WMI libraries are only loaded for the second a redraw takes, and the
//! watcher itself uses well under 2 MB. (`build.rs` delay-loads those libraries so they aren't
//! even mapped until first use.)
//!
//! The files: `mod.rs` (startup, event loop, redraws), `window.rs` (the hidden window and its
//! messages), `tray.rs` (the notification-area icon and its menu).

mod tray;
mod window;

use crate::win::{Paths, log, to_hstring};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use windows::Win32::Foundation::{
    CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HWND, INVALID_HANDLE_VALUE,
    WAIT_OBJECT_0,
};
use windows::Win32::NetworkManagement::IpHelper::{CancelIPChangeNotify, NotifyAddrChange};
use windows::Win32::Storage::FileSystem::{
    FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE, FILE_NOTIFY_CHANGE_SIZE,
    FindCloseChangeNotification, FindFirstChangeNotificationW, FindNextChangeNotification,
};
use windows::Win32::System::IO::OVERLAPPED;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{
    CreateEventW, CreateMutexW, EVENT_MODIFY_STATE, GetCurrentProcess, INFINITE, OpenEventW,
    ResetEvent, SetEvent, SetProcessWorkingSetSize,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, MSG, MsgWaitForMultipleObjects, PM_REMOVE, PeekMessageW, QS_ALLINPUT,
    SetTimer, TranslateMessage,
};
use windows_core::{PCWSTR, w};

/// The name of the event `--stop` sets to tell a running watcher to quit. "Local\" means "only
/// in this user's sign-in session".
pub const QUIT_EVENT: &str = r"Local\DeskInfo.Quit";
/// Held while a watcher runs, so a second one can tell and exit.
const SINGLE_INSTANCE_MUTEX: &str = r"Local\DeskInfo.Watch";
/// How long things must be quiet before a redraw (the debounce time).
const DEBOUNCE_MS: u32 = 2000;

/// Why a redraw was asked for. Several can be combined into one `u32` with `|` ("bit flags"):
/// each reason is one bit, so `DISPLAY | NETWORK` is 3. The watcher passes the number to the
/// redraw process, which logs the names. (Java's `EnumSet` does the same thing behind the scenes.)
mod reason {
    pub const DISPLAY: u32 = 1;
    pub const NETWORK: u32 = 2;
    pub const SESSION: u32 = 4;
    pub const WALLPAPER: u32 = 8;
    pub const TIMER: u32 = 16;
    pub const CONFIG: u32 = 32;
    pub const MANUAL: u32 = 64;

    pub const NAMES: [(u32, &str); 7] = [
        (DISPLAY, "display"),
        (NETWORK, "network"),
        (SESSION, "session"),
        (WALLPAPER, "wallpaper"),
        (TIMER, "timer"),
        (CONFIG, "config"),
        (MANUAL, "manual"),
    ];
}

/// The watcher's state.
struct Watch {
    config_path: PathBuf,
    /// The redraw process, while one is running.
    child: Option<std::process::Child>,
    /// Reasons collected since the last redraw (bit flags, see [`reason`]).
    pending: u32,
    /// Is the tray icon turned on in the config?
    tray_enabled: bool,
    /// The message number Explorer broadcasts after it restarts (so we can re-add the icon).
    taskbar_created: u32,
    /// Set by the tray menu to end the event loop.
    quit: bool,
}

// Windows calls our window procedure (`window::window_proc`) as a plain function, so it can't
// receive `self`. The state therefore lives in a "thread-local" variable: one per thread, and
// the watcher has only one thread. `RefCell` lets us change it through a shared reference, and
// checks at run time that no two pieces of code change it at once.
thread_local! {
    static STATE: RefCell<Option<Watch>> = const { RefCell::new(None) };
}

/// Runs `f` with the watcher state, if the watcher has started. Returns what `f` returns.
/// Example: `with(|w| w.pending)` reads the pending reasons.
fn with<R>(f: impl FnOnce(&mut Watch) -> R) -> Option<R> {
    STATE.with(|state| state.borrow_mut().as_mut().map(f))
}

/// `--stop`: tells a running watcher to quit, by setting its quit event.
pub fn signal_quit() {
    // SAFETY: opens, sets and closes a named event; nothing happens if no watcher is running.
    unsafe {
        if let Ok(event) = OpenEventW(EVENT_MODIFY_STATE, false, &to_hstring(QUIT_EVENT)) {
            let _ = SetEvent(event);
            let _ = CloseHandle(event);
        }
    }
}

/// When the `DESKINFO_TRACE` environment variable is set, logs how much memory the process uses
/// and whether COM is loaded at this step. Used by the CI memory check.
pub fn trace(step: &str) {
    if std::env::var_os("DESKINFO_TRACE").is_none() {
        return;
    }
    use windows::Win32::System::ProcessStatus::{
        K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX,
    };
    // SAFETY: Windows fills in `counters`; we pass its size so it knows we want the larger
    // "_EX" version of the struct, and cast the pointer to the type the function is declared with.
    unsafe {
        let mut counters = PROCESS_MEMORY_COUNTERS_EX {
            cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
            ..Default::default()
        };
        let _ = K32GetProcessMemoryInfo(
            GetCurrentProcess(),
            &mut counters as *mut _ as *mut PROCESS_MEMORY_COUNTERS,
            counters.cb,
        );
        let com_loaded = GetModuleHandleW(w!("combase.dll")).is_ok();
        log(&format!(
            "trace {step}: private {} KB, combase {}",
            counters.PrivateUsage / 1024,
            if com_loaded { "loaded" } else { "-" }
        ));
    }
}

/// Runs the watcher until it's told to stop. Returns the exit code.
pub fn run(config_path: PathBuf) -> i32 {
    trace("start");
    // SAFETY: Windows calls that create and close handles we own.
    unsafe {
        // Only one watcher at a time: if the mutex already existed, another one is running.
        let Ok(mutex) = CreateMutexW(None, true, &to_hstring(SINGLE_INSTANCE_MUTEX)) else {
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

        // No keyboard input ever reaches our window. Turning input methods off keeps Windows'
        // text-input framework (and COM with it) from loading into the watcher.
        let _ = windows::Win32::UI::Input::Ime::ImmDisableIME(u32::MAX);

        let Some(hwnd) = window::create() else {
            return 1;
        };
        let cfg = crate::commands::load_config(&config_path);
        STATE.with(|state| {
            *state.borrow_mut() = Some(Watch {
                config_path: config_path.clone(),
                child: None,
                pending: 0,
                tray_enabled: cfg.tray_icon,
                taskbar_created: window::taskbar_created_message(),
                quit: false,
            })
        });
        if cfg.tray_icon {
            tray::add(hwnd);
        }
        window::set_refresh_timer(hwnd, cfg.refresh_minutes);

        let mut sources = EventSources::start(&config_path);
        log("Watcher started.");
        start_redraw(hwnd, reason::MANUAL);
        trace("spawned");

        event_loop(hwnd, quit, &mut sources);

        tray::remove(hwnd);
        sources.stop();
        let _ = windows::Win32::UI::WindowsAndMessaging::DestroyWindow(hwnd);
        let _ = CloseHandle(quit);
        let _ = CloseHandle(mutex);
        log("Watcher stopped.");
        0
    }
}

/// The things besides window messages that can wake the watcher.
struct EventSources {
    /// Signalled when an IP address changes.
    address_event: HANDLE,
    /// The request record `NotifyAddrChange` keeps a pointer to while it waits. It's in a `Box`
    /// (on the heap) so its address never changes: if it moved while Windows still pointed to
    /// it, Windows would write into the wrong memory.
    address_request: Box<OVERLAPPED>,
    /// Signalled when something in the config file's folder changes, if we could watch it.
    folder_change: Option<HANDLE>,
    config_path: PathBuf,
    /// The config file's last-modified time, to tell a real save from other changes in the folder.
    config_modified: Option<SystemTime>,
}

impl EventSources {
    fn start(config_path: &Path) -> EventSources {
        // SAFETY: creates an event and starts the address-change request; both are cleaned up
        // in `stop`.
        let (address_event, address_request) = unsafe {
            let event = CreateEventW(None, false, false, PCWSTR::null()).unwrap_or_default();
            let request = Box::new(OVERLAPPED {
                hEvent: event,
                ..Default::default()
            });
            let mut ignored = HANDLE::default();
            NotifyAddrChange(&mut ignored, &*request);
            (event, request)
        };
        trace("addrchange");

        // Windows can't watch one file, only a folder. So we watch the folder and then compare
        // the file's modified time.
        let folder = config_path
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_default();
        let _ = std::fs::create_dir_all(&folder);
        // SAFETY: the folder name lives until the call returns.
        let folder_change = unsafe {
            FindFirstChangeNotificationW(
                &to_hstring(&folder.to_string_lossy()),
                false,
                FILE_NOTIFY_CHANGE_LAST_WRITE
                    | FILE_NOTIFY_CHANGE_FILE_NAME
                    | FILE_NOTIFY_CHANGE_SIZE,
            )
        }
        .ok()
        .filter(|handle| *handle != INVALID_HANDLE_VALUE);
        trace("dirwatch");

        EventSources {
            address_event,
            address_request,
            folder_change,
            config_path: config_path.to_path_buf(),
            config_modified: modified_time(config_path),
        }
    }

    /// Asks Windows to tell us about the next IP address change too.
    fn rearm_address_change(&self) {
        let mut ignored = HANDLE::default();
        // SAFETY: `address_request` stays in place (it's boxed) until `stop` cancels it.
        unsafe { NotifyAddrChange(&mut ignored, &*self.address_request) };
    }

    /// Something in the config folder changed. Returns true if the config file itself did.
    fn config_changed(&mut self) -> bool {
        if let Some(handle) = self.folder_change {
            // SAFETY: re-arms the folder watch on a handle we own.
            let _ = unsafe { FindNextChangeNotification(handle) };
        }
        let now = modified_time(&self.config_path);
        if now == self.config_modified {
            return false;
        }
        self.config_modified = now;
        true
    }

    fn stop(self) {
        // SAFETY: cancels the pending request and closes handles we own.
        unsafe {
            let _ = CancelIPChangeNotify(&*self.address_request);
            if let Some(handle) = self.folder_change {
                let _ = FindCloseChangeNotification(handle);
            }
            let _ = CloseHandle(self.address_event);
        }
    }
}

fn modified_time(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

/// Sleeps until something happens, handles it, and repeats until told to quit.
fn event_loop(hwnd: HWND, quit: HANDLE, sources: &mut EventSources) {
    // The things to wait for. `MsgWaitForMultipleObjects` returns the position of the one that
    // fired; one past the end means "a window message arrived".
    const QUIT: u32 = 0;
    const ADDRESS: u32 = 1;
    const FOLDER: u32 = 2;
    let mut handles = vec![quit, sources.address_event];
    if let Some(folder) = sources.folder_change {
        handles.push(folder);
    }

    loop {
        // SAFETY: all handles stay open until the loop ends.
        let fired =
            unsafe { MsgWaitForMultipleObjects(Some(&handles), false, INFINITE, QS_ALLINPUT) };
        let index = fired.0.wrapping_sub(WAIT_OBJECT_0.0);
        match index {
            QUIT => break,
            ADDRESS => {
                raise(hwnd, reason::NETWORK);
                sources.rearm_address_change();
            }
            FOLDER if handles.len() > 2 => {
                if sources.config_changed() {
                    raise(hwnd, reason::CONFIG);
                }
            }
            _ => {
                // Window messages: hand each one to the window procedure (`window_proc`).
                let mut message = MSG::default();
                // SAFETY: the standard Windows message loop; `message` is filled in each time.
                unsafe {
                    while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                        let _ = TranslateMessage(&message);
                        DispatchMessageW(&message);
                    }
                }
                if with(|w| w.quit).unwrap_or(false) {
                    break;
                }
            }
        }
    }
}

/// Records a reason to redraw, and (re)starts the debounce timer.
fn raise(hwnd: HWND, why: u32) {
    with(|w| w.pending |= why);
    // Setting a timer with the same id again restarts it from zero: that's the debounce.
    // SAFETY: a plain call on our own window.
    unsafe { SetTimer(Some(hwnd), window::TIMER_DEBOUNCE, DEBOUNCE_MS, None) };
}

/// Is a redraw process still running? If it has finished, forgets it.
fn busy() -> bool {
    with(|w| match w.child.as_mut().map(|child| child.try_wait()) {
        Some(Ok(None)) => true, // still running
        _ => {
            w.child = None;
            false
        }
    })
    .unwrap_or(false)
}

/// Starts `DeskInfo.exe <args> --config <file>` as a new process.
fn spawn_self(args: &[&str]) -> Option<std::process::Child> {
    let config_path = with(|w| w.config_path.clone())?;
    let exe = std::env::current_exe().ok()?;
    match std::process::Command::new(exe)
        .args(args)
        .arg("--config")
        .arg(&config_path)
        .spawn()
    {
        Ok(child) => Some(child),
        Err(e) => {
            log(&format!("Couldn't start a redraw: {e}"));
            None
        }
    }
}

/// Starts a redraw process now, or, if one is still running, tries again after the debounce.
fn start_redraw(hwnd: HWND, why: u32) {
    if busy() {
        raise(hwnd, why);
        return;
    }
    let child = spawn_self(&["--redraw", &why.to_string()]);
    with(|w| w.child = child);
    give_back_memory();
}

/// Tells Windows it may take back the watcher's memory pages until they're needed again.
/// The watcher will sleep until the next event, so it won't miss them.
fn give_back_memory() {
    // SAFETY: (-1, -1) is the documented way to ask for this.
    unsafe {
        let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
    }
}

/// `--redraw <reasons>`: runs in the short-lived process the watcher starts.
pub fn redraw(cfg: &crate::config::Config, why: u32) {
    // Setting the wallpaper ourselves also announces "the wallpaper changed". Only act on that
    // announcement if a monitor now shows something we didn't put there, or we'd redraw forever.
    if why == reason::WALLPAPER && !crate::engine::has_foreign_wallpaper() {
        return;
    }
    let names: Vec<&str> = reason::NAMES
        .iter()
        .filter(|(bit, _)| why & bit != 0)
        .map(|(_, name)| *name)
        .collect();
    log(&format!("Redraw: {}", names.join(", ")));
    if let Err(e) = crate::commands::render_and_export(cfg, false) {
        log(&format!("Render failed: {e}"));
    }
}

/// The config file's path, or the default one.
fn config_path() -> PathBuf {
    with(|w| w.config_path.clone()).unwrap_or_else(Paths::default_config)
}
