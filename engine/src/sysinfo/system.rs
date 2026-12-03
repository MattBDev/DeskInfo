//! # Computer, Windows, CPU, memory and disks
//!
//! Most of these values come from the registry (Windows' settings database; see
//! `docs/guide/04-windows-concepts.md`) or from environment variables. A few need a Windows
//! function that fills in a C struct or a text buffer we hand it; the comments at those places
//! explain how that works.

use crate::win::{self, reg, string_from_utf16, to_hstring};
use windows::Win32::NetworkManagement::NetManagement::{
    NETSETUP_JOIN_STATUS, NetApiBufferFree, NetGetJoinInformation, NetSetupDomainName,
    NetSetupWorkgroupName,
};
use windows::Win32::Storage::FileSystem::{
    GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW,
};
use windows::Win32::System::SystemInformation::{
    COMPUTER_NAME_FORMAT, ComputerNameDnsDomain, GetComputerNameExW, GetTickCount64,
    GlobalMemoryStatusEx, MEMORYSTATUSEX,
};
use windows::Win32::System::WindowsProgramming::{
    DRIVE_CDROM, DRIVE_FIXED, DRIVE_RAMDISK, DRIVE_REMOTE, DRIVE_REMOVABLE,
};
use windows_core::{PCWSTR, PWSTR};

/// Where Windows keeps its own version information in the registry.
const CURRENT_VERSION: &str = r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\";
/// Where the firmware (BIOS/UEFI) details are.
const BIOS: &str = r"HKLM\HARDWARE\DESCRIPTION\System\BIOS\";
/// Windows 11 starts at build 22000.
const FIRST_WINDOWS_11_BUILD: u32 = 22000;
/// `GetTickCount64` counts milliseconds; FILETIME counts 100-nanosecond steps.
const FILETIME_STEPS_PER_MILLISECOND: u64 = 10_000;

/// The value of a built-in token from this file, or `None` if `name` isn't one of ours.
/// `name` is already in lower case.
pub fn value(name: &str) -> Option<String> {
    let value = match name {
        "computername" => env("COMPUTERNAME"),
        "username" => env("USERNAME"),
        "domain" => env("USERDOMAIN"),
        "machinedomain" => machine_domain(),
        "dnsdomain" => computer_name(ComputerNameDnsDomain),
        "logonserver" => env("LOGONSERVER").trim_start_matches('\\').to_string(),
        "os" => windows_edition(),
        "osversion" => windows_version(),
        "osbuild" => os_build(),
        "servicepack" => reg(&format!("{CURRENT_VERSION}CSDVersion")),
        "systemtype" => system_type(),
        "architecture" => architecture(),
        "boottime" => boot_time(),
        "uptime" => uptime(),
        "cpu" => {
            let name =
                reg(r"HKLM\HARDWARE\DESCRIPTION\System\CentralProcessor\0\ProcessorNameString");
            // The name often has runs of spaces in it; squeeze them to one.
            let tidy = name.split_whitespace().collect::<Vec<_>>().join(" ");
            format!("{tidy} ({} logical)", logical_cpus())
        }
        "cores" => format!("{} logical", logical_cpus()),
        "memory" => format!("{} GB", gb(memory_status().ullTotalPhys, 0)),
        "freememory" => {
            let m = memory_status();
            format!(
                "{} GB free of {} GB",
                gb(m.ullAvailPhys, 1),
                gb(m.ullTotalPhys, 0)
            )
        }
        "disks" => volumes(true),
        "volumes" => volumes(false),
        "manufacturer" => reg(&format!("{BIOS}SystemManufacturer")),
        "model" => reg(&format!("{BIOS}SystemProductName")),
        "bios" => join_non_empty(
            &[
                reg(&format!("{BIOS}BIOSVersion")),
                reg(&format!("{BIOS}BIOSReleaseDate")),
            ],
            " ",
        ),
        "ieversion" => {
            let version = reg(r"HKLM\SOFTWARE\Microsoft\Internet Explorer\svcVersion");
            if version.is_empty() {
                reg(r"HKLM\SOFTWARE\Microsoft\Internet Explorer\Version")
            } else {
                version
            }
        }
        "timezone" => {
            reg(r"HKLM\SYSTEM\CurrentControlSet\Control\TimeZoneInformation\TimeZoneKeyName")
        }
        "timestamp" => win::format_local(&win::now_local()),
        _ => return None,
    };
    Some(value)
}

/// An environment variable, or "" if it isn't set.
fn env(name: &str) -> String {
    std::env::var(name).unwrap_or_default()
}

/// Joins the parts that aren't empty, with `separator` between them.
fn join_non_empty(parts: &[String], separator: &str) -> String {
    parts
        .iter()
        .filter(|s| !s.is_empty())
        .cloned()
        .collect::<Vec<_>>()
        .join(separator)
}

/// "Windows 11 Pro", for example.
fn windows_edition() -> String {
    let name = reg(&format!("{CURRENT_VERSION}ProductName"));
    let build: u32 = reg(&format!("{CURRENT_VERSION}CurrentBuildNumber"))
        .parse()
        .unwrap_or(0);
    // The registry still says "Windows 10" on Windows 11, so we fix it using the build number.
    if build >= FIRST_WINDOWS_11_BUILD {
        name.replace("Windows 10", "Windows 11")
    } else {
        name
    }
}

/// "24H2 (build 26100.2605)", for example.
fn windows_version() -> String {
    let mut release = reg(&format!("{CURRENT_VERSION}DisplayVersion"));
    if release.is_empty() {
        release = reg(&format!("{CURRENT_VERSION}ReleaseId")); // older Windows 10
    }
    let build = os_build();
    if release.is_empty() {
        format!("(build {build})")
    } else {
        format!("{release} (build {build})")
    }
}

/// "26100.2605": the build number plus the update number.
fn os_build() -> String {
    let build = reg(&format!("{CURRENT_VERSION}CurrentBuildNumber"));
    let update = reg(&format!("{CURRENT_VERSION}UBR"));
    if update.is_empty() {
        build
    } else {
        format!("{build}.{update}")
    }
}

fn system_type() -> String {
    match reg(r"HKLM\SYSTEM\CurrentControlSet\Control\ProductOptions\ProductType").as_str() {
        "WinNT" => "Workstation".into(),
        "ServerNT" => "Server".into(),
        "LanmanNT" => "Domain Controller".into(),
        other => other.to_string(),
    }
}

fn architecture() -> String {
    // A 32-bit program on 64-bit Windows sees "x86" in PROCESSOR_ARCHITECTURE; the real answer
    // is then in PROCESSOR_ARCHITEW6432.
    let mut arch = env("PROCESSOR_ARCHITEW6432");
    if arch.is_empty() {
        arch = env("PROCESSOR_ARCHITECTURE");
    }
    match arch.to_ascii_uppercase().as_str() {
        "AMD64" => "64-bit (x64)".into(),
        "ARM64" => "64-bit (ARM64)".into(),
        "X86" => "32-bit (x86)".into(),
        other => other.to_string(),
    }
}

/// When the computer started: now minus the time since boot.
fn boot_time() -> String {
    // SAFETY: returns a number; no pointers involved.
    let since_boot = unsafe { GetTickCount64() } * FILETIME_STEPS_PER_MILLISECOND;
    let boot = win::now_filetime_u64().saturating_sub(since_boot);
    win::filetime_to_local(win::u64_to_filetime(boot))
        .map(|time| win::format_local(&time))
        .unwrap_or_default()
}

/// "3d 4h 12m", "4h 12m" or "12m".
fn uptime() -> String {
    // SAFETY: returns a number; no pointers involved.
    let minutes = unsafe { GetTickCount64() } / 60_000;
    let (days, hours, mins) = (minutes / (24 * 60), (minutes / 60) % 24, minutes % 60);
    if days > 0 {
        format!("{days}d {hours}h {mins}m")
    } else if hours > 0 {
        format!("{hours}h {mins}m")
    } else {
        format!("{mins}m")
    }
}

fn logical_cpus() -> u32 {
    std::thread::available_parallelism()
        .map(|n| n.get() as u32)
        .unwrap_or(1)
}

/// Total and free memory.
fn memory_status() -> MEMORYSTATUSEX {
    // A C struct Windows fills in. Its first field must hold the struct's own size, so Windows
    // knows which version of the struct we were compiled with. The rest start at 0.
    let mut status = MEMORYSTATUSEX {
        dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    // SAFETY: we pass the address of `status` (an "out parameter") and Windows writes into it.
    unsafe {
        let _ = GlobalMemoryStatusEx(&mut status);
    }
    status
}

/// Bytes as gigabytes (1024³ bytes), with `decimals` digits after the point.
fn gb(bytes: u64, decimals: usize) -> String {
    format!("{:.*}", decimals, bytes as f64 / 1024f64.powi(3))
}

/// One of the computer's names, for example its DNS domain.
fn computer_name(kind: COMPUTER_NAME_FORMAT) -> String {
    // The usual two-step for Windows functions that return text:
    // 1. Call with no buffer. It fails but tells us, in `length`, how many characters it needs.
    // 2. Make a buffer that big (UTF-16, so `u16` items) and call again to fill it.
    // SAFETY: the buffer is one character longer than Windows asked for, and lives until we've
    // copied the text out of it.
    unsafe {
        let mut length = 0u32;
        let _ = GetComputerNameExW(kind, None, &mut length);
        if length == 0 {
            return String::new();
        }
        let mut buffer = vec![0u16; length as usize + 1];
        if GetComputerNameExW(kind, Some(PWSTR(buffer.as_mut_ptr())), &mut length).is_err() {
            return String::new();
        }
        string_from_utf16(&buffer)
    }
}

/// The Active Directory domain the PC belongs to, or "NAME (workgroup)".
fn machine_domain() -> String {
    // SAFETY: Windows allocates the name and gives us a pointer to it (`name`). We copy it into a
    // Rust `String`, then must hand it back with `NetApiBufferFree`, because Rust didn't
    // allocate it and can't free it. (In Java the garbage collector would do this for us.)
    unsafe {
        let mut name = PWSTR::null();
        let mut status = NETSETUP_JOIN_STATUS::default();
        if NetGetJoinInformation(PCWSTR::null(), &mut name, &mut status) != 0 {
            return String::new();
        }
        let text = name.to_string().unwrap_or_default();
        NetApiBufferFree(Some(name.0 as *const _));
        #[allow(non_upper_case_globals)]
        match status {
            NetSetupDomainName => text,
            NetSetupWorkgroupName => format!("{text} (workgroup)"),
            _ => String::new(),
        }
    }
}

/// One line per drive, like `C: 120 GB free of 476 GB (NTFS)`.
/// With `fixed_only`, only internal disks; otherwise USB, network and optical drives too.
fn volumes(fixed_only: bool) -> String {
    let mut lines = Vec::new();
    // A 32-bit number where bit 0 means "drive A: exists", bit 1 "B:", and so on.
    // SAFETY: returns a number; no pointers involved.
    let drive_bits = unsafe { GetLogicalDrives() };
    for i in 0..26u32 {
        if drive_bits & (1 << i) == 0 {
            continue;
        }
        let letter = (b'A' + i as u8) as char;
        let root = format!("{letter}:\\");
        let root_w = to_hstring(&root);
        // SAFETY: `root_w` lives until the call returns.
        let drive_type = unsafe { GetDriveTypeW(&root_w) };
        let kind = match drive_type {
            DRIVE_FIXED => "",
            DRIVE_REMOVABLE => "removable",
            DRIVE_REMOTE => "network",
            DRIVE_CDROM => "optical",
            DRIVE_RAMDISK => "RAM disk",
            _ => continue,
        };
        if fixed_only && drive_type != DRIVE_FIXED {
            continue;
        }

        let (mut free, mut total) = (0u64, 0u64);
        let mut file_system = [0u16; 32]; // room for a name like "NTFS" or "exFAT"
        // SAFETY: we pass the addresses of `free`, `total` and `file_system` for Windows to fill
        // in; all three live until the calls return, and the array's length goes with it.
        unsafe {
            if GetDiskFreeSpaceExW(&root_w, Some(&mut free), Some(&mut total), None).is_err() {
                if !fixed_only {
                    lines.push(format!("{letter}: ({kind}, not ready)"));
                }
                continue;
            }
            let _ = GetVolumeInformationW(&root_w, None, None, None, None, Some(&mut file_system));
        }
        let details = join_non_empty(&[kind.to_string(), string_from_utf16(&file_system)], ", ");
        lines.push(format!(
            "{letter}: {} GB free of {} GB ({details})",
            gb(free, 0),
            gb(total, 0)
        ));
    }
    lines.join("\n")
}
