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

**First decision (v2):** the settings app was built with Rust `windows-reactor`, to drop .NET.

**Changed 2026-12-10: the settings app is C# WinUI 3, published with Native AOT.** The Content
page needed a real rich-text editor (BgInfo's is a WYSIWYG RichEdit: fonts, sizes, bold, colour
and pictures inside a line). `windows-reactor` has no `RichEditBox`, and building one from
TextBoxes was the source of most of the old app's layout bugs. WinUI's `RichEditBox` is the
Windows RichEdit control, so C# it is. The engine stays in Rust; the two share no code, only the
`config.json` format and the CLI (`--preview`, `--tokens --json`, `--fonts`, `--import-bgi`,
`--info-json`).

- **No .NET on the PC.** Native AOT compiles the windows to native code (`DeskInfo.dll`, about
  10 MB, x64), and `WindowsAppSDKSelfContained` copies the Windows App Runtime next to it. Since
  2026-12-16 it's no longer a separate app; see "One program" below.
- **Only the runtime parts it uses.** The `Microsoft.WindowsAppSDK` metapackage also brings AI
  (onnxruntime, DirectML), ML, Widgets and Search. Referencing `.WinUI`, `.DWrite` and `.Runtime`
  instead cut the shipped folder from 84 MB to 69 MB.
- **Cost, measured** (2026-12-16, x64, `DeskInfo.exe --settings`, 200 % scaling, a 2517 × 1589 px
  window, a profile with 15 lines and a preview): window shown about 1 s after start (0.4 s when
  its files are cached, up to 19 s on the very first start after a fresh publish, presumably
  Defender scanning the new files; `ci/settings-smoke.ps1` waits up to 45 s), 1.3 s of CPU, then
  about 150–170 MB private memory and a 185–205 MB working set. For comparison, a bare WinUI 3
  Native AOT window with one `RichEditBox` is 74 MB and the `--info` window 79 MB. Window size
  hardly matters: maximising it or shrinking it to 1200 px wide moved private memory by about 1 MB.
  The window only costs this while it's open; the part that stays running is the Rust watcher
  (about 1.4 MB).
- **Why it was 230 MB before (fixed 2026-12-16).** The Content editor reacted to each of the
  ~500 `TextChanged` events that writing a profile into a `RichEditBox` raises. Each one re-read the
  whole document into the config, twice (for the window title's unsaved-changes mark), and lined up
  the values again: about 760 MB of short-lived .NET objects, 190 garbage collections and 16–20 s of
  CPU in the first 8 s, and the first preview waited for all of it. Only 22 MB were still in use
  afterwards, but the GC kept the rest committed, so the window sat at 200–260 MB with the
  unsaved-changes mark on although nothing had changed. Now `TextChanged` only schedules one
  low-priority read (`ContentView.EditorChanged`/`HandleEdits`), and only a change to the config
  counts as an edit. An earlier note here blamed WinUI's surfaces growing with the pixel count;
  that was wrong.
- **TitleBar resets the window title when it loads.** WinUI's `TitleBar` puts its own `Title` on
  the window when it loads, which is usually after the profile has been opened. `MainWindow`
  therefore sets the title again on `AppTitleBar.Loaded`. The old event flood had hidden this by
  setting the title hundreds of times.
- **Publishing needs one extra step.** An unpackaged `dotnet publish` leaves out the app's own
  `DeskInfo.pri` and `*.xbf` (compiled XAML), and the window then fails with "XAML
  parsing failed". A target in the `.csproj` copies them after publishing.
- **CsWinRT gotcha.** Giving a `List<string>` to `ItemsSource` (the font box, the field search)
  failed with `E_INVALIDARG` (0x80070057). Filling `Items` directly works.
- **RichEditBox gotchas**, all handled in `Editor/`: it substitutes fonts ("Segoe UI" shows as
  "Segoe UI Variable"), drops colour alpha, and only lays out a changed `DefaultTabStop` for new
  text. `DisplayMap` maps substitutions back; tab stops are set per paragraph.

## One program (2026-12-16)

DeskInfo is one program, like BgInfo: `DeskInfo.exe --settings` and `--info` open the windows,
and there is no `Settings\DeskInfoSettings.exe` any more. The constraint was that this must not
cost anything while no window is open. Three layouts were considered:

| Layout | Watcher cost | Result |
|---|---|---|
| Move the window code into the Rust exe (done once, when the window was Rust `windows-reactor`) | none: WinUI loads on the first control | not possible since the window is C# |
| Link the C# code *into* DeskInfo.exe: Native AOT with `CustomNativeMain`, the Rust engine as a static library providing `wmain` | **+0.7 MB private** in every DeskInfo process | built and measured, rejected |
| **DeskInfo.exe (Rust) loads `DeskInfo.dll` (C#, Native AOT `NativeLib=Shared`) only for a window** | **none** | chosen |

Why the middle one costs memory although .NET never starts: the .NET code brings about 800 KB
of writable data (`.data`/`.bss`: interface dispatch cells, statics, WinUI/CsWinRT tables).
Windows charges commit for an image's writable sections when it maps the exe, touched or not,
so private bytes rose by about 700 KB in the watcher and in every redraw (the working set, the
threads and the loaded DLLs stayed the same). That would have failed the CI check of 384 KB over
an empty windowed program. A DLL that's never loaded costs nothing.

How the chosen layout works (details in [the guide](guide/09-one-program.md)):

- `settings/` builds as a Native AOT *shared library* that exports one C function,
  `deskinfo_ui_main(window, config, countdown)`. `CustomNativeMain` keeps the project an app (App.xaml, the
  runtime's manifest) while the entry point lives in the exe. The .NET runtime starts on the
  first call.
- `engine/src/ui.rs` loads it with `LoadLibraryExW` and `GetProcAddress`. DeskInfo.exe doesn't
  import it, so nothing about it is mapped until a window opens. The tray's **Settings…** starts a
  separate `DeskInfo.exe --settings`, so the watcher never hosts a window either.
- (Until the next section: superseded.) WinUI's classes were found through the **exe's**
  manifest (registration-free WinRT reads the process's manifest, not a DLL's), so the C# build's
  generated manifest (`settings/app.manifest` plus the runtime's 126 KB class list) was embedded
  in DeskInfo.exe. Measured: the bigger manifest made no difference to private memory, threads or
  modules. With the installed runtime, the package graph does this instead.
- `DeskInfo.pri` is found because Windows looks for `<exe name>.pri` next to the exe.
- Without the window code (an engine-only `cargo build`) or the runtime, `--settings` opens the
  config file in Notepad and `--info` shows a message box.
- The window runs a second `DeskInfo.exe` for previews, fonts and installing, as before, so the
  drawing libraries never load into the window's process.

Measured on the same PC, `--info` with the fallback message box (pure Rust in both): published
DeskInfo.exe 2,744 and 2,816 KB private, engine-only exe 2,824 and 2,740 KB; 7 threads and the
same 51 modules in both. The linked-in variant measured 3,516 KB with 48 modules.

**Building:** the AOT link finds Visual Studio with `vcvarsall.bat`, which on VS 18 calls
`vswhere.exe` from `PATH`. If it isn't there, the linker path comes back with "'vswhere.exe' is
not recognized" in front of it and the link fails. GitHub's runners have it on `PATH`; locally add
`%ProgramFiles(x86)%\Microsoft Visual Studio\Installer` or use a Developer PowerShell. Git Bash
can't pass `ProgramFiles(x86)` at all, so publish from PowerShell or cmd.

## One file, using the installed Windows App Runtime (2026-12-17)

The self-contained build was a 70 MB folder (37.5 MB zipped): DeskInfo.exe, DeskInfo.dll and the
Windows App Runtime's DLLs. BgInfo is one 2–5 MB exe you drop next to a `.bgi`. Now DeskInfo is
too: **one DeskInfo.exe, 4.5 MB** (x64).

- **The runtime comes from the PC.** The C# project is framework-dependent
  (`WindowsAppSDKSelfContained=false`). The Windows App Runtime is an MSIX *framework package*
  (`Microsoft.WindowsAppRuntime.2_8wekyb3d8bbwe` from 2.x on: one family per major version), and
  Windows keeps it installed and updated for Store apps. This PC had 2.4.0 to 2.7.2 installed,
  never put there on purpose.
- **Dynamic dependencies, not the bootstrapper.** `engine/src/runtime.rs` calls Windows 11's
  `TryCreatePackageDependency` + `AddPackageDependency` (kernelbase.dll, looked up with
  `GetProcAddress` so the exe still starts on Windows 10) with the minimum version the C# project
  builds against (`build.rs` reads `Microsoft.WindowsAppSDK.Runtime` from the `.csproj`),
  lifetime = the process. That adds the package to the process's package graph, so `LoadLibrary`
  and WinRT activation find WinUI in `WindowsApps` with no manifest class list. Microsoft's
  bootstrapper (`Microsoft.WindowsAppRuntime.Bootstrap.dll`, 394 KB, also works on Windows 10
  via the DDLM package) would have been a second file; the Release build turns its
  auto-initializer off (`WindowsAppSdkBootstrapInitialize=false`). Debug keeps it, for
  `winapp run`.
- **The window's own files are packed in the exe.** `dotnet publish` hands `DeskInfo.dll`
  (10.3 MB), `DeskInfo.pri` (43 KB; 2.4 MB when self-contained, because it held the runtime's
  resources) and the `.xbf` files to `cargo build` (`DESKINFO_UI_DIR`). `build.rs` deflates them
  (miniz_oxide, level 9) into `window_files.bin`, and `unpack.rs` includes it with
  `include_bytes!`. Then the publish deletes them, and the WebView2/BGTask/Bootstrap DLLs the
  publish adds but DeskInfo doesn't use, so the publish folder holds only DeskInfo.exe.
- **Unpacked only for a window.** `--settings`, `--info`/`/popup` and the BgInfo countdown write
  the files and a copy of the exe to `%LOCALAPPDATA%\DeskInfo\ui\<FNV-1a id of the payload>\`
  (about 15 MB; skipped when already there, older ids removed), then run the copy with the same
  arguments plus `--config <absolute path>` and `DESKINFO_EXE=<the real exe>`, and return its exit
  code. A copy is needed because WinUI finds `DeskInfo.pri` and the `.xbf` files next to the
  *exe*. `Paths::program()` reads `DESKINFO_EXE`, so the Run key, the watcher started from the
  window and portable mode all use the real exe, not the copy.
- **No runtime, no window, nothing else lost.** On Windows 10 or without the runtime,
  `ui::available()` is false: no args draws straight away, `--settings` opens Notepad, and the log
  says what's missing and links https://aka.ms/windowsappsdk.

Measured (x64, this PC, copy of the real profile, the exe alone in an empty folder):

| | |
|---|---|
| `/timer:0` | draws, exit 0, unpacks nothing |
| `--settings`, first time | window in 0.9 s (unpack included), 69 MB private; `Microsoft.ui.xaml.dll` from `WindowsApps\Microsoft.WindowsAppRuntime.2_2.7.2.0_x64__8wekyb3d8bbwe` |
| `/popup`, second time | window in 0.4 s |
| `/timer:4`, untouched | window in 0.4 s, closes, draws, exit 0 |
| watcher | 1532 KB private, no DeskInfo.dll or WinUI loaded (folder build: 1524 KB) |

The payload sits in `.rdata`, which Windows maps from the file and pages in only when read, so it
adds no private bytes, unlike the writable `.data` that ruled out linking C# into the exe (see
above). CI installs the runtime (`windowsappruntimeinstall-x64.exe --quiet`) before the window
smoke test, since a fresh runner has none, and uploads `DeskInfo-win-<arch>.exe` to releases.

## The app icon (2026-12-17)

A Fluent-style icon replaces BgInfo-era clip art: a monitor lit from the top, a Windows-blue
screen with a soft bloom, and DeskInfo's frosted panel of info in the top-right corner, where the
default profile puts it. Like Microsoft's own icons, the small sizes are drawn separately on
their own pixel grid rather than scaled down: `art/icon-16.svg` (16, 20 px), `art/icon-32.svg`
(24 to 40 px) and `art/icon-256.svg` (48 px and up).

- `art/make-icon.ps1` has headless Edge draw them on one transparent sheet, cuts out each size
  and writes `settings/Assets/AppIcon.ico` (PNG images inside, 60 KB). Edge is on every Windows
  PC, so it needs no image tools. Run it after changing an SVG and commit the `.ico`.
- `engine/build.rs` writes that `.ico` as a `.res` file (one `RT_ICON` per image and an
  `RT_GROUP_ICON` number 1) and passes it to the linker, so DeskInfo.exe has an icon in Explorer
  and the tray's `LoadIconW(1)` finds it. Before this, the exe had none: Explorer showed the
  generic program icon and the tray Windows' "i".
- The window loads the same file for its title bar and taskbar button. It wasn't being published,
  so it never reached the window; it's packed with the window's files now. Unpacking it found a
  bug: `unpack.rs` didn't create subfolders (`Assets\`), so the window fell back to Notepad.

## Starting like BgInfo (2026-12-17)

`DeskInfo.exe` starts the way `Bginfo.exe` does, so double-clicks, shortcuts and BgInfo logon
scripts behave the same (switch-by-switch table in [commands.md](commands.md#bginfos-command-line)).
Decisions:

- **No command means BgInfo's dialog, not "draw".** Until 2.0, `DeskInfo.exe` on its own drew
  and exited. It now opens the settings window with a 10-second countdown, and `/timer:0` is the
  way to draw with no window, as it is for BgInfo. Everything that drew by running the exe bare
  now passes `/timer:0`: the window's **Save and apply**, `--install`'s Run entry
  (`/timer:0 /silent`) and the CI smoke test.
- **Old Run entries.** An entry written by an older `--install` has no switches, so at logon it
  would now show the countdown window. When the countdown window opens and the Run entry has no
  command, `/timer:0 /silent` is added to it (`install::upgrade_run_entry`). So an old install
  shows the window at most once, and even then draws by itself after 10 s.
- **The window doesn't draw; the exe does.** When the countdown runs out, `MainWindow` closes and
  `deskinfo_ui_main` returns 3; `commands.rs` then reloads the profile and draws. The window
  stays "only the windows", and a Debug build (`winapp run`) can't draw on the developer's
  desktop by itself: its countdown just closes.
- **What stops the countdown:** any pointer press or key press in the window, caught with
  `handledEventsToo` so clicks on buttons and typing in the editor count. BgInfo stops on "any
  button or menu item". Focus changes and moving the window don't stop it. Counting starts
  when the window is shown, not when the process starts (a cold start can take seconds).
- **Unsupported switches fail loudly.** `/taskbar` (a tray icon without drawing), `/all`
  (every logged-on user's wallpaper) and `/rtf` have no DeskInfo equivalent. Ignoring them would
  open the countdown window or draw instead, so DeskInfo exits with 2 and says why.
- **Error boxes.** Only the BgInfo-style starts (the countdown and `/timer:0`) show an error in a
  message box, and only when there's no console to print to and no `/silent` or `/log`. The
  watcher's redraw processes never do: they'd pop up boxes nobody asked for.
- **Profile named on its own.** The first word that isn't a switch and isn't a switch's value is
  the profile, as in `Bginfo.exe file.bgi`. `--config` wins if both are given. Network paths work,
  including Remote Desktop's `\\tsclient\C\...` and `//server/share/...` (two slashes are a path,
  one is a switch).

Checked on the published build with a copy of the real profile: `/timer:0` draws in 0.6 s with
no window; no switches shows "Drawing on the desktop in 10 seconds"; `/timer:4` untouched closes
after about 4.5 s and draws; a key press stops it and closing then draws nothing; `/popup` opens
the info window; `/taskbar` exits 2; and the logon line
`CALL "DeskInfo.exe" "…\00-default.bgi" /timer:0 /nolicprompt` draws in 0.5 s with no window. A
user's `.bgi` read over `\\tsclient` converted with no notes. A click stopping the countdown
uses the same code path as the key press, but wasn't driven in the test.

## CI checkout

This repository uses SHA-256 object IDs (`git rev-parse --show-object-format` prints `sha256`).
`actions/checkout` only handles SHA-1 repositories and fails with "couldn't find remote ref", so the
workflow does the checkout itself with `git init --object-format=sha256` + `git fetch <sha>`.

## Future MSIX package (self-signed)

The zip is a self-contained folder today. An MSIX can be added later without code changes:
`DeskInfo.exe` already keeps all state in `%APPDATA%`/`%LOCALAPPDATA%` (no writes next to the exe),
and the settings window uses its bundled Windows App Runtime, so it also runs from a package.
Steps when it's wanted: `winapp manifest` for an `appxmanifest.xml` (one Application, `DeskInfo.exe`,
plus an execution alias), `winapp cert generate` for a self-signed certificate, then
`winapp package` + `winapp sign`, and install the .cer in Trusted People on target PCs. In a package,
"run at logon" should use a `windows.startupTask` extension instead of the HKCU Run key.

### Running the settings window for development

Use `winapp run` (WinApp CLI 0.8+) or `dotnet run` in `settings`, or start
`settings\bin\...\Debug\...\DeskInfo.exe` (a JIT build with only the windows; it uses
`engine\target` for the engine, so run `cargo build` in `engine` first). It runs unpackaged
(`WindowsPackageType` is `None`), the same way it ships. `winapp run` reads that from the project,
so it builds and launches the exe without registering a package; it needs no `winapp.yaml` or
manifest. It builds with `Platform=x64`, so its output is under `bin\x64\Debug`, not `bin\Debug`.
Arguments go after `--`, e.g. `winapp run . -- --config C:\temp\test.json` (checked 2026-12-16).

How the window decides which exe is the engine: `Program.HostedByEngine`, set when DeskInfo.exe
calls `deskinfo_ui_main`. An earlier version (2026-12-16, never committed) used
`RuntimeFeature.IsDynamicCodeSupported` to mean "this is the shipped app". That was wrong: a
project with `PublishAot` reports false in Debug builds too. The Debug window then ran *itself* for
`--fonts` and `--preview`, each child opened another window, and with `DESKINFO_SELFTEST=1` each one
saved its test edits into the default profile. The Debug build now also refuses any argument
other than `--settings`, `--info` and `--config <file>`, so a wrong engine path can't start
windows again.

(The earlier Rust `windows-reactor` window couldn't be started with `winapp run`: for a folder or
exe, `winapp run` registers a package identity, and that self-contained build crashed under an
identity with `0xC0000602`. Project mode on the `.csproj` honours `WindowsPackageType=None`.)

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
