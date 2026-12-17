//! # DeskInfo: system information on your wallpaper
//!
//! This is where the program starts. `main` does four things:
//!
//! 1. Reads the command line into a [`cli::Command`] (`cli.rs`).
//! 2. Tells Windows we draw sharply on high-DPI screens.
//! 3. Starts COM, Windows' component system, unless the command doesn't need it.
//! 4. Runs the command (`commands.rs`) and exits with its result code.
//!
//! DeskInfo is one program, like BgInfo: this exe also opens the settings and info windows
//! (`--settings`, `--info`). Those are C#, compiled to `DeskInfo.dll`, which only loads when a
//! window opens (see `ui.rs`), so drawing and watching cost no more than before. The released
//! exe is one file: the DLL is packed inside it (`unpack.rs`) and the WinUI runtime it needs is
//! the one installed on the PC (`runtime.rs`).
//!
//! The list of `mod` lines below is the list of files that make up the program. Files marked
//! `#[cfg(windows)]` only exist in Windows builds; the others are plain Rust, so their unit tests
//! also run on Linux and macOS. Start reading at `docs/guide/README.md`.

// Build a "GUI" program, so no console window flashes up at logon. (`commands::print` explains
// how command-line output still reaches the terminal.)
#![cfg_attr(windows, windows_subsystem = "windows")]

mod bgi;
mod cli;
mod config;
mod export;
mod layout;
mod picture;
mod template;

#[cfg(windows)]
mod commands;
#[cfg(windows)]
mod engine;
#[cfg(windows)]
mod install;
#[cfg(windows)]
mod launch;
#[cfg(windows)]
mod render;
#[cfg(windows)]
mod runtime;
#[cfg(windows)]
mod sysinfo;
#[cfg(windows)]
mod ui;
#[cfg(windows)]
mod unpack;
#[cfg(windows)]
mod watch;
#[cfg(windows)]
mod win;

#[cfg(not(windows))]
fn main() {
    eprintln!(
        "DeskInfo runs on Windows only. (On other platforms only the unit tests are useful: cargo test)"
    );
}

#[cfg(windows)]
fn main() {
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
    use windows::Win32::UI::HiDpi::{
        DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
    };

    watch::trace("main");
    let args: Vec<String> = std::env::args().skip(1).collect(); // skip the program's own name
    let invocation = cli::parse(&args);

    // SAFETY: both are one-time, process-wide setup calls with no pointers involved.
    unsafe {
        // Without this, Windows would scale our images up on high-DPI screens and blur the text.
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        // COM in "single-threaded apartment" mode, which is also what the WinUI windows need.
        if invocation.command.needs_com() {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }
    }

    std::process::exit(commands::run(invocation));
}
