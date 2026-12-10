# Design notes

## Why MinGW is in the toolchain (and whether it's needed)

**Short answer: it isn't needed to build, ship or use DeskInfo.** Only the development sandbox uses it.

- Development of v2 happened in a Linux container, which can't run the MSVC linker.
  To prove the Windows-only code (Win32, COM, Direct2D, WIC) compiles and links before every push,
  the engine was cross-built there with `cargo build --target x86_64-pc-windows-gnu`. That target needs
  the MinGW-w64 linker (`gcc-mingw-w64`).
- Real builds use the **MSVC** targets (`x86_64-pc-windows-msvc`, `aarch64-pc-windows-msvc`) on the
  `windows-latest` GitHub Actions runner. Released binaries are MSVC builds. Nothing in the repo
  references MinGW: no `.cargo/config.toml`, no build-script dependency, no CI step.
- On a Windows PC with Rust installed you just run `cargo build --release` in `engine/`.
- Drop it whenever you like. The only cost is losing the quick "does it link on Windows?" check
  from Linux. `cargo check --target x86_64-pc-windows-msvc` still type-checks without a linker.

## Can we use WinUI "Reactor" now that the engine is Rust?

There are two different Reactors:

| | `Microsoft.UI.Reactor` (C#) | `windows-reactor` (Rust, in microsoft/windows-rs) |
|---|---|---|
| Language | C# / .NET only | Rust |
| Status | experimental | preview, public API may still change |
| Runtime | .NET + Windows App SDK | Windows App Runtime (2.6.x in crate 0.101), self-contained via `windows-reactor-setup` |
| Fits DeskInfo? | only if the settings app stays in C# | yes, settings app and engine in one language |

The C# Reactor can't be used from the Rust engine. It would only be an option for a C# settings app,
and being experimental, it doesn't add much over plain WinUI 3 XAML.

The **Rust `windows-reactor`** crate does fit, and it's the better match for "lean like BgInfo":

- **Pros:** no .NET runtime in the download. The settings app can link the engine's own `config`,
  `render` and `sysinfo` modules directly, so the live preview is the exact renderer and there's no
  JSON round-trip through `DeskInfo.exe`. One language and one toolchain. It has the controls the
  settings pages need (NavigationView, ColorPicker, NumberBox, ComboBox, ToggleSwitch, RadioButtons,
  ListView, Image, InfoBar, Expander, TitleBar) plus a tray (`notifyicon`) module.
- **Cons / risks:** it's a preview, so expect API churn between versions. It uses `windows` 0.101 while
  the engine uses 0.62, so the settings app has to live in its own crate (a Cargo workspace member)
  until the engine moves up. It needs Rust ≥ 1.95. It ships no file-picker wrapper, so the
  Open/Save-profile and choose-image dialogs call `IFileOpenDialog`/`IFileSaveDialog` (Win32 COM) directly.
- **Self-contained folder / future MSIX:** both still work. The App Runtime is bundled next to the exe
  (self-contained), and an MSIX can be added later and self-signed (see `winapp package` / `winapp cert`).

**Decision:** the settings app is built with Rust `windows-reactor` (crate `settings/`,
`DeskInfoSettings.exe`, shipped in the `Settings\` folder next to `DeskInfo.exe`). That drops the
.NET 11 dependency. If the preview crate turns out to be blocking, the fallback is the C# WinUI 3
app on .NET 11 (supported until 2028-11-14), which talks to the engine through `--preview`,
`--tokens --json` and `--info-json`. Those CLI commands stay in place for that reason.

## CI checkout

This repository uses SHA-256 object IDs (`git rev-parse --show-object-format` prints `sha256`).
`actions/checkout` only handles SHA-1 repositories and fails with "couldn't find remote ref", so the
workflow does the checkout itself with `git init --object-format=sha256` + `git fetch <sha>`.

## Future MSIX package (self-signed)

The zip is a self-contained folder today. An MSIX can be added later without code changes:
`DeskInfo.exe` already keeps all state in `%APPDATA%`/`%LOCALAPPDATA%` (no writes next to the exe),
and the settings app bootstraps its bundled Windows App Runtime, so it also runs from a package.
Steps when it's wanted: `winapp manifest` for an `appxmanifest.xml` (two Application entries, or an
execution alias for `DeskInfo.exe`), `winapp cert generate` for a self-signed certificate, then
`winapp package` + `winapp sign`, and install the .cer in Trusted People on target PCs. In a package,
"run at logon" should use a `windows.startupTask` extension instead of the HKCU Run key.

### Why the settings app is not launched with `winapp run`

We tried (winapp CLI 0.8.0, Windows App SDK 2.7.2) and decided to stay self-contained and unpackaged.
`winapp run` always registers a package identity and launches through it, and has no unpackaged
mode for a Rust exe (`-p WindowsPackageType=None` only exists for `.csproj`). It also needs a
`Package.appxmanifest`; `winapp init . --use-defaults` generates one in `settings/`.

- **Self-contained build under identity crashes.** `windows_reactor_setup::as_self_contained()`
  embeds a manifest that activates the bundled runtime. In a package the package manifest wins and
  declares no runtime, so the app dies at startup with `0xC0000602` (fail-fast inside
  `CoreMessagingXP`; run `winapp run ... --debug-output` to see it). The same exe starts fine
  unpackaged.
- **What does work (framework-dependent).** Add
  `<PackageDependency Name="Microsoft.WindowsAppRuntime.2" MinVersion="2.6.4.0" Publisher="CN=Microsoft Corporation, O=Microsoft Corporation, L=Redmond, S=Washington, C=US" />`
  under `<Dependencies>`, skip `as_self_contained()` in `build.rs` (for example behind an env var),
  build into a separate target dir so the bundled DLLs don't mix in, then
  `winapp run ./<target-dir>/debug`. The window opened and stayed responsive. The cost: an
  installed Windows App Runtime 2.x is required, a second build configuration, and a manifest and
  `Assets/` to maintain. Not worth it until we actually ship an MSIX.
- **Tooling notes.** `rustc` 1.95 or newer is required (`rust-version` in `settings/Cargo.toml`);
  `rustup update stable` fixed a 1.88 install. `winapp run` leaves the package registered; remove
  it with `Get-AppxPackage DeskInfo.Settings | Remove-AppxPackage`.

To run the settings app for development, use `cargo run` or `settings\target\debug\DeskInfoSettings.exe`.

## Watcher memory

`--watch` used to draw in-process, which left Direct2D, DirectWrite, WIC, COM and WMI loaded all
session: ~5.2 MB private, 26 MB working set, 9 threads. Now:

- Redraws run in a child process (`DeskInfo.exe --redraw <reasons>`), so those libraries load
  only for the second a redraw takes. One redraw runs at a time, and wallpaper-change broadcasts
  that arrive while our own child is running are ignored, because the child caused them.
- `build.rs` delay-loads d2d1, dwrite, ole32, oleaut32, combase, shell32, netapi32, version and
  shcore (MSVC only), so they aren't mapped at process start.
- The watcher skips `CoInitializeEx`, disables IMEs so the text-input framework doesn't attach to
  its window, and trims its working set after each redraw.

Result in CI: 1,448 KB private versus 1,224 KB for an empty windowed program (`examples/floor.rs`),
so about 220 KB is DeskInfo's own. Getting under 1 MB isn't possible for a process that owns a window
on current Windows: the empty program is already above it. `combase.dll` stays loaded even when
delay-loaded, because `sechost.dll` and `msvcp_win.dll` import it in every GUI process. Set
`DESKINFO_TRACE=1` to log private memory at each startup step.
