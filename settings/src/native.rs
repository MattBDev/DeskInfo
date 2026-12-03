//! The few Win32 calls windows-reactor doesn't wrap: file dialogs, clipboard, Run key.

use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::Com::*;
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
use windows::Win32::System::Ole::CF_UNICODETEXT;
use windows::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_VALUE_TYPE, RRF_RT_REG_SZ, RegGetValueW,
};
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::*;
use windows::core::{HSTRING, Interface, PCWSTR};

/// Shows a standard Open or Save dialog. Call from a background thread (it initialises its own STA).
pub fn pick_file(
    save: bool,
    title: &str,
    filters: &[(&str, &str)],
    default_ext: &str,
    initial: &str,
) -> Option<String> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
        let dlg: IFileDialog = if save {
            CoCreateInstance::<_, IFileSaveDialog>(&FileSaveDialog, None, CLSCTX_INPROC_SERVER)
                .ok()?
                .cast()
                .ok()?
        } else {
            CoCreateInstance::<_, IFileOpenDialog>(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)
                .ok()?
                .cast()
                .ok()?
        };
        let strings: Vec<(HSTRING, HSTRING)> = filters
            .iter()
            .map(|(n, p)| (HSTRING::from(*n), HSTRING::from(*p)))
            .collect();
        let specs: Vec<COMDLG_FILTERSPEC> = strings
            .iter()
            .map(|(n, p)| COMDLG_FILTERSPEC {
                pszName: PCWSTR(n.as_ptr()),
                pszSpec: PCWSTR(p.as_ptr()),
            })
            .collect();
        let _ = dlg.SetTitle(&HSTRING::from(title));
        if !specs.is_empty() {
            let _ = dlg.SetFileTypes(&specs);
        }
        if !default_ext.is_empty() {
            let _ = dlg.SetDefaultExtension(&HSTRING::from(default_ext));
        }
        if !initial.is_empty() {
            let p = std::path::Path::new(initial);
            if let Some(dir) = p.parent().filter(|d| d.is_dir())
                && let Ok(item) = SHCreateItemFromParsingName::<_, _, IShellItem>(
                    &HSTRING::from(dir.as_os_str()),
                    None,
                )
            {
                let _ = dlg.SetFolder(&item);
            }
            if save && let Some(name) = p.file_name() {
                let _ = dlg.SetFileName(&HSTRING::from(name));
            }
        }
        dlg.Show(None).ok()?;
        let item = dlg.GetResult().ok()?;
        let p = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as *const _));
        s
    }
}

pub fn copy_text(text: &str) -> bool {
    let w: Vec<u16> = text.encode_utf16().chain(Some(0)).collect();
    unsafe {
        if OpenClipboard(None).is_err() {
            return false;
        }
        let _ = EmptyClipboard();
        let mut ok = false;
        if let Ok(mem) = GlobalAlloc(GMEM_MOVEABLE, w.len() * 2) {
            let p = GlobalLock(mem) as *mut u16;
            if !p.is_null() {
                std::ptr::copy_nonoverlapping(w.as_ptr(), p, w.len());
                let _ = GlobalUnlock(mem);
                ok = SetClipboardData(CF_UNICODETEXT.0 as u32, Some(HANDLE(mem.0))).is_ok();
            }
        }
        let _ = CloseClipboard();
        ok
    }
}

/// The command line DeskInfo registered to run at logon, if any.
pub fn run_key() -> Option<String> {
    let sub = HSTRING::from(r"Software\Microsoft\Windows\CurrentVersion\Run");
    let name = HSTRING::from("DeskInfo");
    unsafe {
        let mut size = 0u32;
        let mut ty = REG_VALUE_TYPE::default();
        RegGetValueW(
            HKEY_CURRENT_USER,
            &sub,
            &name,
            RRF_RT_REG_SZ,
            Some(&mut ty),
            None,
            Some(&mut size),
        )
        .ok()
        .ok()?;
        let mut buf = vec![0u16; size as usize / 2 + 1];
        RegGetValueW(
            HKEY_CURRENT_USER,
            &sub,
            &name,
            RRF_RT_REG_SZ,
            Some(&mut ty),
            Some(buf.as_mut_ptr() as *mut _),
            Some(&mut size),
        )
        .ok()
        .ok()?;
        let n = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
        Some(String::from_utf16_lossy(&buf[..n]))
    }
}
