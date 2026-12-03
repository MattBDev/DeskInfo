// The build script. Cargo compiles and runs this before building DeskInfo itself, so it can
// add things the Rust code can't express (like `pom.xml` plugins in Maven, or `setup.py` steps).
//
// 1. It embeds the Windows *application manifest*: a small XML file inside the exe that tells
//    Windows how to treat it. Ours says: we handle DPI per monitor (so Windows gives us real pixel
//    sizes instead of blurry scaling), long paths are fine, and text is UTF-8.
// 2. It turns on delay-loading for the big graphics and COM libraries (explained below).
fn main() {
    if std::env::var_os("CARGO_CFG_WINDOWS").is_some() {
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
    // MSVC only: the MinGW linker used for local checks has no /DELAYLOAD.
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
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
