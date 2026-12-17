//! # Using the Windows App Runtime that's installed on the PC
//!
//! The settings window is WinUI 3, part of the *Windows App Runtime*. DeskInfo doesn't ship it
//! (it's about 110 MB): it uses the copy Windows keeps installed for Store and other apps, a
//! "framework package" called `Microsoft.WindowsAppRuntime.2` that covers every 2.x version.
//!
//! A program that isn't installed as a package can't use a framework package straight away: it
//! first asks Windows to add the package to its *package graph*, the list of packages whose files
//! and classes the process may load. That's two calls, [`use_installed`] below, made only in a
//! process that is about to open a window. After them, `LoadLibrary("Microsoft.ui.xaml.dll")`
//! and WinUI's classes resolve to the installed runtime.
//!
//! The calls (`TryCreatePackageDependency`, `AddPackageDependency`) are Windows 11's. They're
//! looked up by name when needed rather than imported, because an import Windows can't find
//! stops a program from starting at all: on Windows 10 DeskInfo would then not even draw. (The
//! Windows App SDK's own "bootstrapper" DLL does the same job on Windows 10 too, but it's one
//! more file to ship.) On Windows 10, or with no 2.x runtime installed, [`use_installed`] says
//! why and the callers fall back: drawing never needs the runtime.

use crate::win::log;
use std::ffi::c_void;
use std::sync::OnceLock;
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::core::{HRESULT, HSTRING, PCWSTR, PWSTR, s, w};

/// The runtime version the window was built against (read from the C# project by build.rs),
/// for example `2.7.2`. Any installed 2.x at least this new works.
const BUILT_WITH: &str = env!("DESKINFO_RUNTIME_VERSION");

/// Microsoft's publisher id, the part after `_` in every Windows App Runtime package family.
const PUBLISHER_ID: &str = "8wekyb3d8bbwe";

/// `kernelbase.dll`'s `TryCreatePackageDependency` (appmodel.h). `min_version` is a
/// PACKAGE_VERSION, which is one 64-bit number.
type TryCreatePackageDependency = unsafe extern "system" fn(
    user: *mut c_void,
    family: PCWSTR,
    min_version: u64,
    architectures: i32,
    lifetime_kind: i32,
    lifetime_artifact: PCWSTR,
    options: i32,
    dependency_id: *mut PWSTR,
) -> HRESULT;

/// `kernelbase.dll`'s `AddPackageDependency` (appmodel.h).
type AddPackageDependency = unsafe extern "system" fn(
    dependency_id: PCWSTR,
    rank: i32,
    options: i32,
    context: *mut *mut c_void,
    package_full_name: *mut PWSTR,
) -> HRESULT;

/// `PackageDependencyProcessorArchitectures` for this build.
#[cfg(target_arch = "aarch64")]
const ARCHITECTURE: i32 = 0x10; // Arm64
#[cfg(not(target_arch = "aarch64"))]
const ARCHITECTURE: i32 = 0x4; // X64

/// `PackageDependencyLifetimeKind_Process`: Windows forgets the dependency when we exit.
const LIFETIME_PROCESS: i32 = 0;

/// `major.minor.build[.revision]` as a PACKAGE_VERSION (16 bits each, major first).
fn package_version(text: &str) -> Option<u64> {
    let mut parts = text.split('.').map(|p| p.parse::<u16>().ok());
    let mut version = 0u64;
    for shift in [48, 32, 16, 0] {
        let part = match parts.next() {
            Some(p) => p?,
            None => 0,
        };
        version |= u64::from(part) << shift;
    }
    Some(version)
}

/// The package family for a runtime version: one family per major version from 2 on
/// (`Microsoft.WindowsAppRuntime.2_…`), one per minor version before that.
fn family(version: &str) -> String {
    let mut parts = version.split('.');
    let major = parts.next().unwrap_or("2");
    let minor = parts.next().unwrap_or("0");
    if major == "1" {
        format!("Microsoft.WindowsAppRuntime.1.{minor}_{PUBLISHER_ID}")
    } else {
        format!("Microsoft.WindowsAppRuntime.{major}_{PUBLISHER_ID}")
    }
}

/// Adds the installed Windows App Runtime to this process, once. Returns the full name of the
/// package it found, or why it can't (the runtime isn't installed, or Windows is too old).
pub fn use_installed() -> Result<String, String> {
    static RESULT: OnceLock<Result<String, String>> = OnceLock::new();
    RESULT
        .get_or_init(|| {
            let result = add_dependency();
            match &result {
                Ok(package) => log(&format!(
                    "Using the installed Windows App Runtime: {package}"
                )),
                Err(e) => log(&format!("The settings window can't open: {e}")),
            }
            result
        })
        .clone()
}

fn add_dependency() -> Result<String, String> {
    let family = family(BUILT_WITH);
    let min_version =
        package_version(BUILT_WITH).ok_or_else(|| format!("bad runtime version {BUILT_WITH}"))?;
    // SAFETY: kernelbase.dll is loaded in every process; GetProcAddress only looks up a name.
    let (try_create, add) = unsafe {
        let kernelbase = GetModuleHandleW(w!("kernelbase.dll")).map_err(|e| e.to_string())?;
        let try_create = GetProcAddress(kernelbase, s!("TryCreatePackageDependency"));
        let add = GetProcAddress(kernelbase, s!("AddPackageDependency"));
        match (try_create, add) {
            (Some(t), Some(a)) => (t, a),
            _ => {
                return Err(
                    "it needs Windows 11 (this Windows can't use an installed Windows App Runtime)"
                        .into(),
                );
            }
        }
    };
    // SAFETY: both pointers come from GetProcAddress for exactly these functions, whose
    // signatures are declared above as in appmodel.h.
    let (try_create, add) = unsafe {
        (
            std::mem::transmute::<unsafe extern "system" fn() -> isize, TryCreatePackageDependency>(
                try_create,
            ),
            std::mem::transmute::<unsafe extern "system" fn() -> isize, AddPackageDependency>(add),
        )
    };

    let family_w = HSTRING::from(family.as_str());
    let mut id = PWSTR::null();
    // SAFETY: every pointer is valid for the call; Windows allocates `id` (we keep it for the
    // process's life, so it's never freed).
    unsafe {
        try_create(
            std::ptr::null_mut(), // the current user
            PCWSTR(family_w.as_ptr()),
            min_version,
            ARCHITECTURE,
            LIFETIME_PROCESS,
            PCWSTR::null(),
            0, // CreatePackageDependencyOptions_None: check that a matching package is installed
            &mut id,
        )
    }
    .ok()
    .map_err(|e| {
        format!(
            "the Windows App Runtime {BUILT_WITH} or later isn't installed ({family}: {}). Install it \
             from https://aka.ms/windowsappsdk",
            e.message()
        )
    })?;

    let mut context = std::ptr::null_mut();
    let mut full_name = PWSTR::null();
    // SAFETY: `id` came from the call above; the outputs are valid pointers.
    unsafe { add(PCWSTR(id.0), 0, 0, &mut context, &mut full_name) }
        .ok()
        .map_err(|e| {
            format!(
                "couldn't use the Windows App Runtime ({family}): {}",
                e.message()
            )
        })?;
    // SAFETY: Windows returned a NUL-terminated string.
    Ok(unsafe { full_name.to_string() }.unwrap_or(family))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_and_families() {
        assert_eq!(package_version("2.7.2"), Some(0x0002_0007_0002_0000));
        assert_eq!(package_version("1.8.0.1"), Some(0x0001_0008_0000_0001));
        assert_eq!(package_version("2.x"), None);
        assert_eq!(
            family("2.7.2"),
            "Microsoft.WindowsAppRuntime.2_8wekyb3d8bbwe"
        );
        assert_eq!(
            family("1.8.3"),
            "Microsoft.WindowsAppRuntime.1.8_8wekyb3d8bbwe"
        );
    }
}
