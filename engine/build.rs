// Embeds the Windows application manifest: per-monitor-v2 DPI awareness (we need real pixel sizes for
// every monitor), common controls v6 (themed tray menu), long paths, and Windows 10/11 compatibility.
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
    println!("cargo:rerun-if-changed=build.rs");
}
