//! Small Win32 helpers shared by the Windows-only modules.

use std::path::{Path, PathBuf};
use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
use windows::Win32::Globalization::{
    DATE_SHORTDATE, GetDateFormatEx, GetTimeFormatEx, TIME_NOSECONDS,
};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::Environment::ExpandEnvironmentStringsW;
use windows::Win32::System::Registry::*;
use windows::Win32::System::SystemInformation::{GetLocalTime, GetSystemTimeAsFileTime};
use windows::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};
use windows_core::{HSTRING, PCWSTR, PWSTR};

pub fn to_hstring(s: &str) -> HSTRING {
    HSTRING::from(s)
}

/// Takes ownership of a CoTaskMem-allocated string.
pub fn take_com_string(p: PWSTR) -> String {
    if p.is_null() {
        return String::new();
    }
    let s = unsafe { p.to_string().unwrap_or_default() };
    unsafe { CoTaskMemFree(Some(p.0 as *const _)) };
    s
}

pub fn string_from_utf16(buf: &[u16]) -> String {
    let n = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..n])
}

pub fn expand_env(s: &str) -> String {
    if !s.contains('%') {
        return s.to_string();
    }
    let src = to_hstring(s);
    unsafe {
        let n = ExpandEnvironmentStringsW(&src, None);
        if n == 0 {
            return s.to_string();
        }
        let mut buf = vec![0u16; n as usize];
        ExpandEnvironmentStringsW(&src, Some(&mut buf));
        string_from_utf16(&buf)
    }
}

// ---------------------------------------------------------------- registry

/// Reads `HKLM\Sub\Key\ValueName` (or HKCU). REG_SZ/EXPAND_SZ/MULTI_SZ/DWORD/QWORD are converted to text.
pub fn reg(full: &str) -> String {
    let (hive, rest) = match full.split_once('\\') {
        Some(x) => x,
        None => return String::new(),
    };
    let root = match hive.to_ascii_uppercase().as_str() {
        "HKLM" | "HKEY_LOCAL_MACHINE" => HKEY_LOCAL_MACHINE,
        "HKCU" | "HKEY_CURRENT_USER" => HKEY_CURRENT_USER,
        "HKU" | "HKEY_USERS" => HKEY_USERS,
        "HKCR" | "HKEY_CLASSES_ROOT" => HKEY_CLASSES_ROOT,
        _ => return String::new(),
    };
    let (sub, name) = rest.rsplit_once('\\').unwrap_or(("", rest));
    reg_value(root, sub, name)
}

pub fn reg_value(root: HKEY, sub: &str, name: &str) -> String {
    let (hs, hn) = (to_hstring(sub), to_hstring(name));
    let flags = RRF_RT_ANY | RRF_SUBKEY_WOW6464KEY;
    unsafe {
        let mut ty = REG_VALUE_TYPE::default();
        let mut size = 0u32;
        if RegGetValueW(root, &hs, &hn, flags, Some(&mut ty), None, Some(&mut size)).is_err()
            || size == 0
        {
            return String::new();
        }
        let mut buf = vec![0u8; size as usize + 2];
        if RegGetValueW(
            root,
            &hs,
            &hn,
            flags,
            Some(&mut ty),
            Some(buf.as_mut_ptr() as *mut _),
            Some(&mut size),
        )
        .is_err()
        {
            return String::new();
        }
        buf.truncate(size as usize);
        match ty {
            REG_SZ | REG_EXPAND_SZ => {
                let w: Vec<u16> = buf
                    .chunks_exact(2)
                    .map(|c| u16::from_le_bytes([c[0], c[1]]))
                    .collect();
                string_from_utf16(&w).trim().to_string()
            }
            REG_MULTI_SZ => {
                let w: Vec<u16> = buf
                    .chunks_exact(2)
                    .map(|c| u16::from_le_bytes([c[0], c[1]]))
                    .collect();
                String::from_utf16_lossy(&w)
                    .split('\0')
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
                    .join("\n")
            }
            REG_DWORD if buf.len() >= 4 => {
                u32::from_le_bytes([buf[0], buf[1], buf[2], buf[3]]).to_string()
            }
            REG_QWORD if buf.len() >= 8 => {
                u64::from_le_bytes(buf[..8].try_into().unwrap()).to_string()
            }
            _ => String::new(),
        }
    }
}

// ---------------------------------------------------------------- time

pub fn now_local() -> SYSTEMTIME {
    unsafe { GetLocalTime() }
}

/// Short date + short time in the user's regional format.
pub fn format_local(st: &SYSTEMTIME) -> String {
    unsafe {
        let mut d = [0u16; 128];
        let mut t = [0u16; 128];
        GetDateFormatEx(
            PCWSTR::null(),
            DATE_SHORTDATE,
            Some(st),
            PCWSTR::null(),
            Some(&mut d),
            PCWSTR::null(),
        );
        GetTimeFormatEx(
            PCWSTR::null(),
            TIME_NOSECONDS,
            Some(st),
            PCWSTR::null(),
            Some(&mut t),
        );
        format!("{} {}", string_from_utf16(&d), string_from_utf16(&t))
    }
}

/// Sortable, culture-neutral timestamp for exports and logs.
pub fn iso(st: &SYSTEMTIME) -> String {
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
        st.wYear, st.wMonth, st.wDay, st.wHour, st.wMinute, st.wSecond
    )
}

pub fn filetime_to_local(ft: FILETIME) -> Option<SYSTEMTIME> {
    unsafe {
        let mut utc = SYSTEMTIME::default();
        let mut local = SYSTEMTIME::default();
        FileTimeToSystemTime(&ft, &mut utc).ok()?;
        SystemTimeToTzSpecificLocalTime(None, &utc, &mut local).ok()?;
        Some(local)
    }
}

pub fn now_filetime_u64() -> u64 {
    let ft = unsafe { GetSystemTimeAsFileTime() };
    ((ft.dwHighDateTime as u64) << 32) | ft.dwLowDateTime as u64
}

pub fn u64_to_filetime(v: u64) -> FILETIME {
    FILETIME {
        dwLowDateTime: v as u32,
        dwHighDateTime: (v >> 32) as u32,
    }
}

// ---------------------------------------------------------------- paths & logging

fn env_dir(var: &str) -> PathBuf {
    std::env::var_os(var)
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
}

pub struct Paths;
impl Paths {
    pub fn app_data() -> PathBuf {
        env_dir("APPDATA").join("DeskInfo")
    }
    pub fn local() -> PathBuf {
        env_dir("LOCALAPPDATA").join("DeskInfo")
    }
    pub fn rendered() -> PathBuf {
        Self::local().join("rendered")
    }
    pub fn originals() -> PathBuf {
        Self::local().join("originals")
    }
    pub fn state() -> PathBuf {
        Self::local().join("state.json")
    }
    pub fn log() -> PathBuf {
        Self::local().join("deskinfo.log")
    }
    pub fn themes_cache() -> PathBuf {
        env_dir("APPDATA")
            .join("Microsoft")
            .join("Windows")
            .join("Themes")
    }
    pub fn exe_dir() -> PathBuf {
        std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(Path::to_path_buf))
            .unwrap_or_default()
    }
    /// config.json next to the exe (portable mode) wins over %APPDATA%\DeskInfo\config.json.
    pub fn default_config() -> PathBuf {
        let portable = Self::exe_dir().join("config.json");
        if portable.exists() {
            portable
        } else {
            Self::app_data().join("config.json")
        }
    }
    pub fn settings_app() -> PathBuf {
        Self::exe_dir()
            .join("Settings")
            .join("DeskInfoSettings.exe")
    }
}

/// Case-insensitive "is `path` inside `dir`" for Windows paths.
pub fn is_under(path: &str, dir: &Path) -> bool {
    if path.is_empty() {
        return false;
    }
    let p = path.replace('/', "\\").to_lowercase();
    let mut d = dir.to_string_lossy().replace('/', "\\").to_lowercase();
    if !d.ends_with('\\') {
        d.push('\\');
    }
    p.starts_with(&d)
}

pub fn log(msg: &str) {
    use std::io::Write;
    let path = Paths::log();
    let _ = std::fs::create_dir_all(path.parent().unwrap());
    if std::fs::metadata(&path)
        .map(|m| m.len() > 512 * 1024)
        .unwrap_or(false)
    {
        let old = path.with_extension("log.old");
        let _ = std::fs::remove_file(&old);
        let _ = std::fs::rename(&path, &old);
    }
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
    {
        let _ = writeln!(f, "{}  {}", iso(&now_local()), msg);
    }
}

/// FNV-1a, used to name backup copies of wallpapers.
pub fn hash(s: &str) -> String {
    let mut x: u64 = 0xcbf29ce484222325;
    for b in s.to_lowercase().bytes() {
        x ^= b as u64;
        x = x.wrapping_mul(0x100000001b3);
    }
    format!("{x:016x}")
}
