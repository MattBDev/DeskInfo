fn main() {
    // Bundle the Windows App Runtime next to the exe (self-contained folder, nothing to install).
    // Only for MSVC builds on a Windows host: the setup crate can't embed its manifest with the
    // MinGW linker, which is only used for quick compile checks from Linux (see docs/NOTES.md).
    #[cfg(windows)]
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        windows_reactor_setup::as_self_contained();
    }
}
