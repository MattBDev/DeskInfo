// The build script. Cargo compiles and runs this before building DeskInfo itself, so it can
// add things the Rust code can't express (like `pom.xml` plugins in Maven, or `setup.py` steps).
//
// 1. It embeds the Windows *application manifest*: a small XML file inside the exe that tells
//    Windows how to treat it. Ours says: we handle DPI per monitor (so Windows gives us real pixel
//    sizes instead of blurry scaling), long paths are fine, and text is UTF-8.
//
//    The published build embeds settings/app.manifest, whose path the C# build passes in
//    DESKINFO_MANIFEST (settings/DeskInfoSettings.csproj); a plain `cargo build` embeds the same
//    settings, written out below.
// 2. It turns on delay-loading for the big graphics and COM libraries (explained below).
// 3. It packs the settings window's own files (DeskInfo.dll and its XAML resources) into the exe,
//    compressed, when DESKINFO_UI_DIR names the folder they were published to. That makes
//    DeskInfo.exe one file, like Bginfo.exe; src/unpack.rs unpacks them when a window opens. The
//    Windows App Runtime they need isn't packed: it's installed on the PC (src/runtime.rs), and
//    the minimum version is read from settings/DeskInfoSettings.csproj here.
// 4. It gives the exe its icon (settings/Assets/AppIcon.ico, drawn from art/*.svg), which
//    Explorer, the taskbar and the tray (src/watch/tray.rs) show.
fn main() {
    pack_window_files();
    runtime_version();
    let msvc = std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc");
    if msvc {
        icon_resource();
    }
    println!("cargo:rerun-if-env-changed=DESKINFO_MANIFEST");
    let full_manifest = std::env::var_os("DESKINFO_MANIFEST").filter(|p| !p.is_empty());
    if let (Some(path), true) = (&full_manifest, msvc) {
        let path = std::path::Path::new(path);
        assert!(
            path.is_file(),
            "DESKINFO_MANIFEST: no file at {}",
            path.display()
        );
        println!("cargo:rerun-if-changed={}", path.display());
        // The linker reads the file and embeds it, adding only the standard "run as the user
        // who started it" (UAC) entry.
        println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
        println!(
            "cargo:rustc-link-arg-bins=/MANIFESTINPUT:{}",
            path.display()
        );
    } else if std::env::var_os("CARGO_CFG_WINDOWS").is_some() {
        use embed_manifest::manifest::{ActiveCodePage, DpiAwareness, Setting};
        use embed_manifest::{embed_manifest, new_manifest};
        embed_manifest(
            new_manifest("DeskInfo")
                .dpi_awareness(DpiAwareness::PerMonitorV2Only)
                .long_path_aware(Setting::Enabled)
                .active_code_page(ActiveCodePage::Utf8),
        )
        .expect("unable to embed manifest");
    }
    // Delay-load everything the resident watcher never touches. Windows loads every DLL in the import
    // table at process start, so without this the idle `--watch` process would map Direct2D,
    // DirectWrite, COM and the shell just because the drawing code lives in the same exe. Drawing
    // happens in short-lived child processes (see src/watch/mod.rs), where these load on first use.
    // (DeskInfo.dll, the settings window, isn't imported at all: src/ui.rs loads it by hand.)
    // MSVC only: /DELAYLOAD and delayimp.lib are flags of the MSVC linker (link.exe).
    if msvc {
        for dll in [
            "d2d1.dll",
            "dwrite.dll",
            "ole32.dll",
            "oleaut32.dll",
            "combase.dll",
            "shell32.dll",
            "netapi32.dll",
            "version.dll",
            "api-ms-win-shcore-scaling-l1-1-1.dll",
        ] {
            println!("cargo:rustc-link-arg-bins=/DELAYLOAD:{dll}");
        }
        println!("cargo:rustc-link-arg-bins=delayimp.lib");
    }
    println!("cargo:rerun-if-changed=build.rs");
}

/// The window's files that go into the exe, relative to DESKINFO_UI_DIR. Not the .pdb (debug
/// symbols), and not the Windows App SDK helpers a publish copies but DeskInfo never loads
/// (WebView2, background tasks, the bootstrapper: src/runtime.rs does its job).
fn is_window_file(relative: &str) -> bool {
    let lower = relative.to_ascii_lowercase();
    matches!(lower.as_str(), "deskinfo.dll" | "deskinfo.pri")
        || lower.ends_with(".xbf")
        || lower.starts_with("assets\\")
}

/// Writes `$OUT_DIR/window_files.rs`: the packed files (`WINDOW_FILES`, empty without
/// DESKINFO_UI_DIR) and an id that changes when any of them does (`WINDOW_FILES_ID`).
///
/// The format is simple on purpose, so src/unpack.rs reads it in a few lines: for each file, its
/// name (u16 length + UTF-8), its size (u32), the deflated size (u32), then the deflated bytes.
/// All numbers are little-endian.
fn pack_window_files() {
    println!("cargo:rerun-if-env-changed=DESKINFO_UI_DIR");
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let mut packed = Vec::new();
    // FNV-1a over every file's name and bytes: a cheap fingerprint, not a security check.
    let mut id: u64 = 0xcbf2_9ce4_8422_2325;
    let mut fnv = |bytes: &[u8]| {
        for b in bytes {
            id = (id ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3);
        }
    };
    if let Some(dir) = std::env::var_os("DESKINFO_UI_DIR").filter(|d| !d.is_empty()) {
        let dir = std::path::PathBuf::from(dir);
        let mut files = Vec::new();
        collect(&dir, &dir, &mut files);
        files.retain(|(relative, _)| is_window_file(relative));
        files.sort();
        assert!(
            files
                .iter()
                .any(|(r, _)| r.eq_ignore_ascii_case("DeskInfo.dll")),
            "DESKINFO_UI_DIR: no DeskInfo.dll in {}",
            dir.display()
        );
        for (relative, path) in &files {
            println!("cargo:rerun-if-changed={}", path.display());
            let data = std::fs::read(path).unwrap();
            let deflated = miniz_oxide::deflate::compress_to_vec(&data, 9);
            fnv(relative.as_bytes());
            fnv(&data);
            packed.extend_from_slice(&(relative.len() as u16).to_le_bytes());
            packed.extend_from_slice(relative.as_bytes());
            packed.extend_from_slice(&(data.len() as u32).to_le_bytes());
            packed.extend_from_slice(&(deflated.len() as u32).to_le_bytes());
            packed.extend_from_slice(&deflated);
        }
    }
    std::fs::write(out.join("window_files.bin"), &packed).unwrap();
    std::fs::write(
        out.join("window_files.rs"),
        format!(
            "/// The settings window's files, packed by build.rs (empty if it had none).\n\
             pub static WINDOW_FILES: &[u8] = include_bytes!(concat!(env!(\"OUT_DIR\"), \"/window_files.bin\"));\n\
             /// Changes whenever any packed file does.\n\
             pub const WINDOW_FILES_ID: &str = \"{id:016x}\";\n"
        ),
    )
    .unwrap();
}

/// Every file under `dir`, as (path relative to `root` with `\` separators, full path).
fn collect(
    root: &std::path::Path,
    dir: &std::path::Path,
    out: &mut Vec<(String, std::path::PathBuf)>,
) {
    for entry in std::fs::read_dir(dir).unwrap().flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect(root, &path, out);
        } else {
            let relative = path
                .strip_prefix(root)
                .unwrap()
                .to_string_lossy()
                .replace('/', "\\");
            out.push((relative, path));
        }
    }
}

/// The Windows App Runtime version the window is built against (the
/// `Microsoft.WindowsAppSDK.Runtime` package in the C# project), as `DESKINFO_RUNTIME_VERSION`.
/// It's the lowest installed version the window can use.
fn runtime_version() {
    let csproj = std::path::Path::new("../settings/DeskInfoSettings.csproj");
    println!("cargo:rerun-if-changed={}", csproj.display());
    let text = std::fs::read_to_string(csproj).unwrap_or_default();
    let version = text
        .split("Include=\"Microsoft.WindowsAppSDK.Runtime\"")
        .nth(1)
        .and_then(|rest| rest.split("Version=\"").nth(1))
        .and_then(|rest| rest.split('"').next())
        .unwrap_or("2.0.0");
    println!("cargo:rustc-env=DESKINFO_RUNTIME_VERSION={version}");
}

/// Writes the app icon as a compiled resource file (`.res`) and hands it to the linker, which
/// puts it in the exe as icon group 1: the first icon group is the one Explorer shows, and
/// src/watch/tray.rs loads number 1 for the tray.
///
/// A `.rc` script compiled by `rc.exe` would do the same, but the `.res` format is simple enough
/// to write here, so the build needs no Windows SDK tool. An `.ico` file is a directory of images
/// followed by the images; in a resource, each image becomes an `RT_ICON` resource of its own and
/// the directory an `RT_GROUP_ICON` that points at them by number.
fn icon_resource() {
    use std::path::PathBuf;
    const RT_ICON: u16 = 3;
    const RT_GROUP_ICON: u16 = 14;
    const GROUP_ID: u16 = 1;

    let manifest_dir = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").unwrap());
    let ico_path = manifest_dir.join("../settings/Assets/AppIcon.ico");
    println!("cargo:rerun-if-changed={}", ico_path.display());
    let ico = std::fs::read(&ico_path).unwrap_or_else(|e| panic!("{}: {e}", ico_path.display()));
    let u16_at = |at: usize| u16::from_le_bytes([ico[at], ico[at + 1]]);
    let u32_at = |at: usize| u32::from_le_bytes(ico[at..at + 4].try_into().unwrap());
    assert!(
        u16_at(0) == 0 && u16_at(2) == 1,
        "{} isn't an .ico file",
        ico_path.display()
    );
    let count = u16_at(4) as usize;

    // One resource entry: a header naming its type and number, then the data, each padded to 4.
    fn entry(res: &mut Vec<u8>, kind: u16, id: u16, flags: u16, data: &[u8]) {
        res.extend((data.len() as u32).to_le_bytes()); // DataSize
        res.extend(32u32.to_le_bytes()); // HeaderSize
        res.extend(
            [0xFFFF, kind, 0xFFFF, id]
                .iter()
                .flat_map(|w: &u16| w.to_le_bytes()),
        ); // TYPE, NAME
        res.extend(0u32.to_le_bytes()); // DataVersion
        res.extend(flags.to_le_bytes()); // MemoryFlags
        res.extend(0x0409u16.to_le_bytes()); // LanguageId: English (US), as rc.exe uses by default
        res.extend(0u32.to_le_bytes()); // Version
        res.extend(0u32.to_le_bytes()); // Characteristics
        res.extend(data);
        res.resize(res.len().next_multiple_of(4), 0);
    }

    let mut res = Vec::new();
    entry(&mut res, 0, 0, 0, &[]); // every .res file starts with this empty entry
    let mut group = Vec::new();
    group.extend([0u16, 1, count as u16].iter().flat_map(|w| w.to_le_bytes()));
    for i in 0..count {
        let dir = 6 + 16 * i;
        let (size, offset) = (u32_at(dir + 8) as usize, u32_at(dir + 12) as usize);
        let image_id = i as u16 + 1;
        entry(
            &mut res,
            RT_ICON,
            image_id,
            0x1010,
            &ico[offset..offset + size],
        );
        // The group's entry is the .ico's, with the image's resource number in place of its offset.
        group.extend(&ico[dir..dir + 12]);
        group.extend(image_id.to_le_bytes());
    }
    entry(&mut res, RT_GROUP_ICON, GROUP_ID, 0x1030, &group);

    let out = PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("icon.res");
    std::fs::write(&out, res).expect("writing icon.res");
    println!("cargo:rustc-link-arg-bins={}", out.display());
}
