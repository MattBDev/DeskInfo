//! # The door to the windows
//!
//! The settings window (`--settings`) and the small "current values" window (`--info`) are
//! written in C#, in `settings/`. .NET's *Native AOT* compiles that code to machine code, as a
//! DLL with no .NET install needed: `DeskInfo.dll`, next to the DeskInfo.exe that runs it
//! (src/unpack.rs puts it there, from inside the published exe). This file is the only
//! place the two languages meet: one C function that the DLL exports, `deskinfo_ui_main`.
//!
//! **The DLL costs nothing until a window opens.** DeskInfo.exe doesn't import it (Windows would
//! then load it at every start); [`run`] loads it by hand with `LoadLibraryExW`, the way a Java
//! program loads a plugin class only when it needs it. So the watcher (`--watch`) and the redraw
//! processes never map it, never start the .NET runtime and never load WinUI, and the tray's
//! "Settings…" item starts a separate `DeskInfo.exe --settings` so the watcher never hosts a
//! window either. (Linking the C# code into the exe itself was measured: about 0.7 MB more
//! private memory in *every* DeskInfo process, for .NET's writable data. See docs/NOTES.md.)
//!
//! The DLL sits next to the exe that loads it: in a folder install, or in the folder `unpack.rs`
//! unpacks it to from the single-file DeskInfo.exe. The Windows App Runtime it needs is either
//! next to it too (an older, self-contained folder) or installed on the PC (`runtime.rs`). When
//! neither works (an engine-only `cargo build`, or no runtime installed), [`available`] says no
//! and the callers in `launch.rs` fall back to Notepad, a message box, or drawing.

use crate::win::to_hstring;
use std::path::{Path, PathBuf};
use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LOAD_WITH_ALTERED_SEARCH_PATH, LoadLibraryExW,
};
use windows::core::s;

/// Which window to open. The numbers are shared with `settings/Program.cs`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum Window {
    Settings = 0,
    Info = 1,
}

/// How a window ended. The numbers are what `deskinfo_ui_main` returns (`settings/Program.cs`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// The user closed it (0).
    Closed,
    /// Nobody touched it until the countdown ran out (3): draw now, like BgInfo.
    CountdownRanOut,
}

/// The C function `settings/Program.cs` exports (`[UnmanagedCallersOnly]`). It shows `window`
/// for the config file `config` (a NUL-terminated UTF-16 path), with BgInfo's countdown when
/// `countdown` (seconds) isn't 0, and returns when the window is closed: 0 when the user closed
/// it, 3 when the countdown ran out, anything else if it couldn't open (the DLL logs why).
type UiMain = unsafe extern "C" fn(window: i32, config: *const u16, countdown: i32) -> i32;

/// The folder of this process's own exe (not [`Paths::program`]: the window's files are next to
/// the exe that loads them).
fn own_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .unwrap_or_default()
}

/// The windows' DLL, next to this exe.
fn dll_path() -> PathBuf {
    own_dir().join("DeskInfo.dll")
}

/// Is `DeskInfo.dll` next to this exe?
pub fn window_files_here() -> bool {
    dll_path().is_file()
}

/// Can the windows open here? They need `DeskInfo.dll`, and the Windows App Runtime: next to it,
/// or installed on the PC.
pub fn available() -> bool {
    window_files_here()
        && (own_dir().join("Microsoft.WindowsAppRuntime.dll").is_file()
            || crate::runtime::use_installed().is_ok())
}

/// Loads `DeskInfo.dll`, shows `window` (with a countdown of `countdown` seconds, 0 for none) and
/// returns how it ended. `Err` means it couldn't open.
pub fn run(window: Window, config: &Path, countdown: u32) -> Result<Outcome, String> {
    use std::os::windows::ffi::OsStrExt;

    let dll = dll_path();
    // SAFETY: loading a DLL runs its startup code; DeskInfo.dll's (.NET's) only sets up tables.
    // LOAD_WITH_ALTERED_SEARCH_PATH makes Windows look for the DLLs *it* needs (WinUI's) in its
    // own folder first, whatever folder DeskInfo was started from.
    let module = unsafe {
        LoadLibraryExW(
            &to_hstring(&dll.to_string_lossy()),
            None,
            LOAD_WITH_ALTERED_SEARCH_PATH,
        )
    }
    .map_err(|e| format!("couldn't load {}: {e}", dll.display()))?;
    // SAFETY: looks up an exported function by its (NUL-terminated, ANSI) name.
    let entry = unsafe { GetProcAddress(module, s!("deskinfo_ui_main")) }
        .ok_or_else(|| format!("{} has no deskinfo_ui_main", dll.display()))?;
    // SAFETY: GetProcAddress returns an untyped function pointer; this one has the signature
    // above (Program.UiMain). The DLL stays loaded until the process exits, so it stays valid.
    let ui_main: UiMain = unsafe { std::mem::transmute(entry) };

    // Windows paths are UTF-16; C# reads this as a `char*` ending at the first 0.
    let wide: Vec<u16> = config.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: `wide` outlives the call, which only reads it. The C# side catches its own
    // exceptions, so nothing unwinds across the language boundary.
    let seconds = i32::try_from(countdown).unwrap_or(0);
    let code = unsafe { ui_main(window as i32, wide.as_ptr(), seconds) };
    match code {
        0 => Ok(Outcome::Closed),
        3 => Ok(Outcome::CountdownRanOut),
        _ => Err(format!("the {window:?} window couldn't open (code {code})")),
    }
}
