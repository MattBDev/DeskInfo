//! # Small Windows helpers
//!
//! Helpers the other Windows-only files share: converting strings, reading the registry,
//! formatting times, finding DeskInfo's folders, and writing the log.
//!
//! ## Why strings need converting
//! Rust's `String` is UTF-8 and knows its own length. Windows functions want UTF-16 ("wide"
//! characters, `u16`) ending with a 0, like a C string. So text going to Windows is converted
//! with [`to_hstring`], and text coming back with [`string_from_utf16`] or [`take_com_string`].
//! `docs/guide/03-pointers-strings-structs.md` explains this with pictures.

use std::path::{Path, PathBuf};
use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
use windows::Win32::Globalization::{
    DATE_SHORTDATE, GetDateFormatEx, GetTimeFormatEx, TIME_NOSECONDS,
};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::Environment::ExpandEnvironmentStringsW;
use windows::Win32::System::Registry::{
    HKEY, HKEY_CLASSES_ROOT, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, HKEY_USERS, REG_DWORD,
    REG_EXPAND_SZ, REG_MULTI_SZ, REG_QWORD, REG_SZ, REG_VALUE_TYPE, RRF_RT_ANY,
    RRF_SUBKEY_WOW6464KEY, RegGetValueW,
};
use windows::Win32::System::SystemInformation::{GetLocalTime, GetSystemTimeAsFileTime};
use windows::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};
use windows_core::{HSTRING, PCWSTR, PWSTR};

/// The log file is renamed to `deskinfo.log.old` when it grows past this (512 KB).
const MAX_LOG_BYTES: u64 = 512 * 1024;

// ------------------------------------------------------------------------------------------------
// Strings
// ------------------------------------------------------------------------------------------------

/// Rust text → a UTF-16, zero-terminated string Windows functions accept.
///
/// `HSTRING` owns its memory and frees it when it goes out of scope, so there's nothing to clean
/// up. Pass it as `&to_hstring(text)`; it lives until the end of that statement.
pub fn to_hstring(text: &str) -> HSTRING {
    HSTRING::from(text)
}

/// A string Windows allocated for us (with `CoTaskMemAlloc`) → a Rust `String`.
///
/// Some Windows functions return a pointer to text they allocated and make *us* responsible for
/// freeing it. This copies the text into Rust memory, then frees Windows' copy, so callers can't
/// forget. (In Java the garbage collector would do this; in C you'd call `free`.)
pub fn take_com_string(pointer: PWSTR) -> String {
    if pointer.is_null() {
        return String::new();
    }
    // SAFETY: `pointer` is a zero-terminated UTF-16 string from Windows. We read it once, then
    // free it once, and never use the pointer again.
    unsafe {
        let text = pointer.to_string().unwrap_or_default();
        CoTaskMemFree(Some(pointer.0 as *const _));
        text
    }
}

/// A UTF-16 buffer that Windows filled in → a Rust `String`. Stops at the first 0, which is
/// where the C string ends; the rest of the buffer is unused space.
pub fn string_from_utf16(buffer: &[u16]) -> String {
    let end = buffer.iter().position(|c| *c == 0).unwrap_or(buffer.len());
    String::from_utf16_lossy(&buffer[..end])
}

/// Replaces `%NAME%` with the environment variable's value, like `%APPDATA%\x.json` →
/// `C:\Users\you\AppData\Roaming\x.json`.
pub fn expand_env(text: &str) -> String {
    if !text.contains('%') {
        return text.to_string();
    }
    let source = to_hstring(text);
    // SAFETY: the usual two-step: the first call (no buffer) returns the length needed; the
    // second fills a buffer of exactly that length.
    unsafe {
        let length = ExpandEnvironmentStringsW(&source, None);
        if length == 0 {
            return text.to_string();
        }
        let mut buffer = vec![0u16; length as usize];
        ExpandEnvironmentStringsW(&source, Some(&mut buffer));
        string_from_utf16(&buffer)
    }
}

// ------------------------------------------------------------------------------------------------
// Registry
// ------------------------------------------------------------------------------------------------

/// Reads a registry value given as one path, like
/// `HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\ProductName`: the root key, the key's
/// path, then the value's name. Returns "" if it doesn't exist.
pub fn reg(full_path: &str) -> String {
    let Some((root_name, rest)) = full_path.split_once('\\') else {
        return String::new();
    };
    let root = match root_name.to_ascii_uppercase().as_str() {
        "HKLM" | "HKEY_LOCAL_MACHINE" => HKEY_LOCAL_MACHINE,
        "HKCU" | "HKEY_CURRENT_USER" => HKEY_CURRENT_USER,
        "HKU" | "HKEY_USERS" => HKEY_USERS,
        "HKCR" | "HKEY_CLASSES_ROOT" => HKEY_CLASSES_ROOT,
        _ => return String::new(),
    };
    let (key, value_name) = rest.rsplit_once('\\').unwrap_or(("", rest));
    reg_value(root, key, value_name)
}

/// Reads one registry value as text. Text values come back as they are (several strings are
/// joined with new lines); numbers are written in decimal.
pub fn reg_value(root: HKEY, key: &str, value_name: &str) -> String {
    let (key_w, name_w) = (to_hstring(key), to_hstring(value_name));
    // RRF_RT_ANY: any type of value. WOW6464KEY: read the 64-bit registry view even if we were
    // ever built as a 32-bit program.
    let flags = RRF_RT_ANY | RRF_SUBKEY_WOW6464KEY;
    let mut value_type = REG_VALUE_TYPE::default();
    let mut size = 0u32;
    // SAFETY: the first call only asks for the type and size. The second fills a byte buffer at
    // least that big (plus 2 bytes of room for a terminating zero) and updates `size` to what
    // it actually wrote.
    let bytes = unsafe {
        if RegGetValueW(
            root,
            &key_w,
            &name_w,
            flags,
            Some(&mut value_type),
            None,
            Some(&mut size),
        )
        .is_err()
            || size == 0
        {
            return String::new();
        }
        let mut buffer = vec![0u8; size as usize + 2];
        if RegGetValueW(
            root,
            &key_w,
            &name_w,
            flags,
            Some(&mut value_type),
            Some(buffer.as_mut_ptr() as *mut _),
            Some(&mut size),
        )
        .is_err()
        {
            return String::new();
        }
        buffer.truncate(size as usize);
        buffer
    };

    // The registry stores everything as bytes; the type says how to read them. Windows numbers
    // are "little endian": the lowest byte comes first.
    match value_type {
        REG_SZ | REG_EXPAND_SZ => string_from_utf16(&bytes_to_utf16(&bytes))
            .trim()
            .to_string(),
        // Several strings, each ending with a 0, and an extra 0 at the very end.
        REG_MULTI_SZ => String::from_utf16_lossy(&bytes_to_utf16(&bytes))
            .split('\0')
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("\n"),
        REG_DWORD if bytes.len() >= 4 => {
            u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]).to_string()
        }
        REG_QWORD if bytes.len() >= 8 => {
            u64::from_le_bytes(bytes[..8].try_into().unwrap()).to_string()
        }
        _ => String::new(),
    }
}

/// Pairs of bytes → UTF-16 code units (low byte first).
fn bytes_to_utf16(bytes: &[u8]) -> Vec<u16> {
    bytes
        .chunks_exact(2)
        .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
        .collect()
}

// ------------------------------------------------------------------------------------------------
// Time
//
// Windows has two time structs:
// - SYSTEMTIME: separate fields for year, month, day, hour... (easy to read)
// - FILETIME:   one 64-bit count of 100-nanosecond steps since 1 January 1601, in UTC, stored
//               as two 32-bit halves (easy to do arithmetic on)
// ------------------------------------------------------------------------------------------------

/// The current local date and time.
pub fn now_local() -> SYSTEMTIME {
    // SAFETY: returns a struct by value; no pointers.
    unsafe { GetLocalTime() }
}

/// Short date and time in the user's regional format, like `03/12/2026 14:05`.
pub fn format_local(time: &SYSTEMTIME) -> String {
    let mut date = [0u16; 128];
    let mut clock = [0u16; 128];
    // SAFETY: Windows writes into the two fixed-size arrays and never past their length (the
    // slices carry the length with them).
    unsafe {
        GetDateFormatEx(
            PCWSTR::null(),
            DATE_SHORTDATE,
            Some(time),
            PCWSTR::null(),
            Some(&mut date),
            PCWSTR::null(),
        );
        GetTimeFormatEx(
            PCWSTR::null(),
            TIME_NOSECONDS,
            Some(time),
            PCWSTR::null(),
            Some(&mut clock),
        );
    }
    format!("{} {}", string_from_utf16(&date), string_from_utf16(&clock))
}

/// A timestamp that sorts correctly and reads the same everywhere: `2026-12-03 14:05:09`.
/// Used in the log and the inventory export.
pub fn iso(time: &SYSTEMTIME) -> String {
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
        time.wYear, time.wMonth, time.wDay, time.wHour, time.wMinute, time.wSecond
    )
}

/// A UTC FILETIME → the local date and time.
pub fn filetime_to_local(filetime: FILETIME) -> Option<SYSTEMTIME> {
    let mut utc = SYSTEMTIME::default();
    let mut local = SYSTEMTIME::default();
    // SAFETY: both calls read one struct and fill in another (out parameters).
    unsafe {
        FileTimeToSystemTime(&filetime, &mut utc).ok()?;
        SystemTimeToTzSpecificLocalTime(None, &utc, &mut local).ok()?;
    }
    Some(local)
}

/// The current time as one FILETIME number.
pub fn now_filetime_u64() -> u64 {
    // SAFETY: returns a struct by value; no pointers.
    let filetime = unsafe { GetSystemTimeAsFileTime() };
    // Join the two 32-bit halves: shift the high half up 32 bits, then OR in the low half.
    ((filetime.dwHighDateTime as u64) << 32) | filetime.dwLowDateTime as u64
}

/// One FILETIME number → the two-halves struct.
pub fn u64_to_filetime(value: u64) -> FILETIME {
    FILETIME {
        dwLowDateTime: value as u32,
        dwHighDateTime: (value >> 32) as u32,
    }
}

// ------------------------------------------------------------------------------------------------
// Folders and files
// ------------------------------------------------------------------------------------------------

/// The folder in an environment variable, or the temp folder if it isn't set.
fn env_dir(variable: &str) -> PathBuf {
    std::env::var_os(variable)
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
}

/// Where DeskInfo keeps its files. A struct with no fields, used only to group these functions
/// (like a Java class with only `static` methods).
pub struct Paths;

impl Paths {
    /// `%APPDATA%\DeskInfo`: settings that follow the user to other PCs (roaming).
    pub fn app_data() -> PathBuf {
        env_dir("APPDATA").join("DeskInfo")
    }
    /// `%LOCALAPPDATA%\DeskInfo`: files for this PC only (images, state, log).
    pub fn local() -> PathBuf {
        env_dir("LOCALAPPDATA").join("DeskInfo")
    }
    /// The finished wallpaper PNGs.
    pub fn rendered() -> PathBuf {
        Self::local().join("rendered")
    }
    /// Our private copies of the user's own wallpapers.
    pub fn originals() -> PathBuf {
        Self::local().join("originals")
    }
    /// What we remember between runs (see `engine.rs`).
    pub fn state() -> PathBuf {
        Self::local().join("state.json")
    }
    pub fn log() -> PathBuf {
        Self::local().join("deskinfo.log")
    }
    /// Where Windows keeps its own copy of the current wallpaper.
    pub fn themes_cache() -> PathBuf {
        env_dir("APPDATA")
            .join("Microsoft")
            .join("Windows")
            .join("Themes")
    }
    /// The DeskInfo.exe the user runs. That's this process's exe, except in the copy that shows
    /// the settings window from the packed files (`unpack.rs`), which is told the original's path
    /// in `DESKINFO_EXE`: "start at logon" must point at the original, not at the copy.
    pub fn program() -> PathBuf {
        std::env::var_os("DESKINFO_EXE")
            .map(PathBuf::from)
            .filter(|p| p.is_file())
            .or_else(|| std::env::current_exe().ok())
            .unwrap_or_default()
    }
    /// The folder of [`Paths::program`], where a portable `config.json` would be.
    pub fn exe_dir() -> PathBuf {
        Self::program()
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_default()
    }
    /// The config file to use when none is given: `config.json` next to the exe if there is one
    /// ("portable mode", handy on a USB stick), otherwise `%APPDATA%\DeskInfo\config.json`.
    pub fn default_config() -> PathBuf {
        let portable = Self::exe_dir().join("config.json");
        if portable.exists() {
            portable
        } else {
            Self::app_data().join("config.json")
        }
    }
}

/// Is `path` inside the folder `dir`? Ignores letter case and `/` vs `\`, as Windows does.
pub fn is_under(path: &str, dir: &Path) -> bool {
    if path.is_empty() {
        return false;
    }
    let path = path.replace('/', "\\").to_lowercase();
    let mut dir = dir.to_string_lossy().replace('/', "\\").to_lowercase();
    if !dir.ends_with('\\') {
        dir.push('\\'); // so `C:\foo` doesn't match `C:\foobar\x`
    }
    path.starts_with(&dir)
}

/// Adds a line to `%LOCALAPPDATA%\DeskInfo\deskinfo.log`. Keeps one old log when it gets big.
pub fn log(message: &str) {
    use std::io::Write;
    let path = Paths::log();
    let _ = std::fs::create_dir_all(path.parent().unwrap());
    if std::fs::metadata(&path)
        .map(|m| m.len() > MAX_LOG_BYTES)
        .unwrap_or(false)
    {
        let old = path.with_extension("log.old");
        let _ = std::fs::remove_file(&old);
        let _ = std::fs::rename(&path, &old);
    }
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
    {
        let _ = writeln!(file, "{}  {}", iso(&now_local()), message);
    }
}

/// A short fingerprint of some text (the FNV-1a hash), used to name wallpaper copies so the same
/// picture always gets the same name. Not for security, only for telling files apart.
pub fn hash(text: &str) -> String {
    const FNV_OFFSET: u64 = 0xcbf29ce484222325;
    const FNV_PRIME: u64 = 0x100000001b3;
    let mut hash = FNV_OFFSET;
    for byte in text.to_lowercase().bytes() {
        hash ^= byte as u64;
        // `wrapping_mul`: let it overflow and wrap around (Rust stops with an error on overflow
        // in debug builds unless you say this is intended).
        hash = hash.wrapping_mul(FNV_PRIME);
    }
    format!("{hash:016x}")
}
