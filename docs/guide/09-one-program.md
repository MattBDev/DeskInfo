# 9. One program: how the C# windows live inside DeskInfo.exe

BgInfo is one file, `Bginfo.exe`: run it and you get its settings dialog with a 10-second
countdown, run it with `/timer:0` and it just draws. DeskInfo works the same way, BgInfo's
switches included ([`docs/commands.md`](../commands.md#bginfos-command-line)). There's no
separate settings app:

```bat
DeskInfo.exe              :: the settings window; if untouched for 10 s, draw and exit
DeskInfo.exe /timer:0     :: draw once and exit, no window
DeskInfo.exe --watch      :: stay running, redraw when something changes
DeskInfo.exe --settings   :: open the settings window (no countdown)
DeskInfo.exe --info       :: open the small "current values" window (BgInfo's /popup)
```

But the drawing code is Rust ([chapters 2](02-rust-for-java-and-python.md) to
[5](05-one-redraw-step-by-step.md)) and the windows are C# ([chapter 6](06-settings-app.md)).
This chapter explains how two languages become one program, and why it's built so the windows
cost **nothing** while they're closed: the watcher runs all day on every PC that uses DeskInfo,
and the windows are open for a few minutes a month.

## What's in DeskInfo.exe

DeskInfo is one file, like `Bginfo.exe`, but four kinds of code are involved:

| Part | Language | What it is | Where it lives | When it's loaded |
|---|---|---|---|---|
| the engine | Rust | every command, the drawing, the watcher | `DeskInfo.exe` itself | always (it's the program) |
| `DeskInfo.dll` | C#, compiled by Native AOT | the settings and info windows | packed inside `DeskInfo.exe` | only while a window is open |
| `DeskInfo.pri`, `*.xbf` | | the windows' compiled XAML and resources | packed inside `DeskInfo.exe` | with the window |
| the Windows App Runtime | C++ | WinUI 3, about 110 MB | installed on the PC, shared with other apps | with the window |

A **DLL** is a file of compiled code that a program loads into its own process, a bit like a
`.jar` on Java's classpath ([chapter 4](04-windows-concepts.md)). The difference that matters
here is *when* it's loaded.

## Two ways to use a DLL

**Importing it.** The exe lists the DLL and the functions it uses in its **import table**, and
Windows loads every DLL in that table *before the program's first line runs*. This is how
DeskInfo.exe uses `user32.dll` or `kernel32.dll`. Easy, but you pay at every start, whether you
call the functions or not. (That's why [`engine/build.rs`](../../engine/build.rs) *delay-loads*
Direct2D, COM and friends: they're imported, but only loaded on the first call.)

**Loading it by hand.** The exe asks Windows for the DLL at the moment it needs it, then asks
for a function by name:

```rust
// engine/src/ui.rs, simplified
let module = LoadLibraryExW("…\\DeskInfo.dll", None, LOAD_WITH_ALTERED_SEARCH_PATH)?;
let entry = GetProcAddress(module, s!("deskinfo_ui_main"))?;     // a raw function pointer
let ui_main: UiMain = std::mem::transmute(entry);                 // "it has this signature"
let code = ui_main(window as i32, config_utf16.as_ptr(), countdown);
```

In Java terms it's the difference between `import com.example.Settings;` and
`Class.forName("com.example.Settings").getMethod("main", …)`. DeskInfo.exe doesn't import
`DeskInfo.dll` at all, so the watcher, the redraws and every other command never map it, never
start .NET and never load WinUI.

## How a window opens, step by step

```mermaid
sequenceDiagram
    participant T as Tray menu (watcher)
    participant X as DeskInfo.exe --settings
    participant D as DeskInfo.dll (C#)
    participant E as DeskInfo.exe --preview
    T->>X: start a new process (spawn_self)
    Note over T: the watcher never loads the window code
    X->>X: main → cli::parse → commands::run → launch::open_settings
    X->>X: unpack::delegate: the window's files packed in this exe?
    Note over X: yes: unpack them and a copy of DeskInfo.exe to %LOCALAPPDATA%\DeskInfo\ui,<br/>run that copy with the same command line, wait for it (it does the steps below)
    X->>X: ui::available()? (DeskInfo.dll next to the exe, Windows App Runtime installed)
    X->>X: runtime::use_installed: add the runtime's package to this process
    X->>D: LoadLibraryExW, GetProcAddress, call deskinfo_ui_main(0, config, 0)
    Note over D: the .NET runtime starts here, on the first call
    D->>D: Program.UiMain → Application.Start → App → MainWindow
    D->>E: run DeskInfo.exe for previews, fonts, installing
    E-->>D: PNG / text on stdout
    D-->>X: return 0 when the window closes
```

1. The tray's **Settings…** doesn't open the window inside the watcher: it starts a *new*
   `DeskInfo.exe --settings` ([`watch/tray.rs`](../../engine/src/watch/tray.rs)). When you close the
   window, that process exits and gives every byte back.
2. `main` parses the command line as usual ([chapter 1](01-big-picture.md)) and sets COM up in
   "single-threaded apartment" mode, which WinUI needs.
3. [`unpack.rs`](../../engine/src/unpack.rs) checks whether the window's files are packed in this
   exe and not yet next to it. If so it unpacks them, runs the copy, and returns the copy's exit
   code: the copy goes through these same steps, with the files next to it. (Why a copy: see
   [Packed inside the exe](#packed-inside-the-exe).)
4. [`launch.rs`](../../engine/src/launch.rs) asks [`ui.rs`](../../engine/src/ui.rs) whether the window
   can open: is `DeskInfo.dll` next to the exe, and is the Windows App Runtime installed? If not
   (a `cargo build` of the engine alone, or a PC without the runtime), it opens the config in
   Notepad instead, `--info` shows a plain message box, and no command draws straight away.
5. `ui::run` loads the DLL and calls `deskinfo_ui_main`. That function is C#, in
   [`settings/Program.cs`](../../settings/Program.cs):

   ```csharp
   [UnmanagedCallersOnly(EntryPoint = "deskinfo_ui_main")]
   private static unsafe int UiMain(int window, char* config, int countdown) { … }
   ```

   `[UnmanagedCallersOnly]` makes a C# method callable from C (or Rust) as a plain function, and
   `EntryPoint` is the name `GetProcAddress` finds. Native AOT starts the .NET runtime (the
   garbage collector and its threads) on the first such call, not when the DLL loads.
6. From there it's the normal WinUI startup that XAML would otherwise generate:
   `Application.Start`, then `App`, then `MainWindow` ([chapter 6](06-settings-app.md)).
7. For anything that draws or changes the system (the preview, the font list, **Save and
   apply**) the window runs *another* `DeskInfo.exe` and reads what it prints, as before. So the
   drawing libraries never load into the window's process either.

## Crossing from Rust to C#

The two languages share no types, so the boundary is kept as small and as C-like as possible:
one function, three arguments, one result.

| | Rust side (`ui.rs`) | C# side (`Program.cs`) |
|---|---|---|
| which window | `Window::Settings as i32` (0 or 1) | `int window` → `UiWindow` enum |
| the config file | `Vec<u16>` of UTF-16, ending in 0 | `char*` → `new string(config)` |
| BgInfo's countdown | `u32` seconds as `i32`, 0 = none | `int countdown` → `MainWindow` |
| the result | `i32`: 0 = closed by the user, 3 = the countdown ran out | `Program.CountdownRanOut` |

When the countdown runs out the window only closes and returns 3; the **Rust** side then draws
(`launch::settings_with_countdown`, then `commands::render_and_export`). So the drawing code
never loads into the window's code, and the countdown is just "the dialog said OK".

Three rules make this safe:

- **Same calling convention.** `extern "C"` in Rust and `[UnmanagedCallersOnly]` in C# both
  mean "the platform's C convention", so both sides agree where the arguments go.
- **Strings are pointers to UTF-16 ending in 0**, the Windows convention
  ([chapter 3](03-pointers-strings-structs.md), [text side trip](text-encoding.md)). Rust keeps
  the `Vec` alive until the call returns; C# copies it into a `string` straight away.
- **No exceptions cross the line.** A C# exception can't travel into Rust code (Rust wouldn't
  know how to unwind it). `UiMain` catches everything, logs it, and returns 1.

If you've seen Java's JNI, this is the same idea with less ceremony.

## Using the Windows App Runtime that's already installed

WinUI 3 isn't part of Windows itself. It comes in the **Windows App Runtime**, about 110 MB of
C++ DLLs. A program can carry its own copy (that's "self-contained", and how DeskInfo first
shipped: a 70 MB folder), or use the copy Windows keeps installed for Store apps.

That shared copy is an MSIX **framework package**, `Microsoft.WindowsAppRuntime.2`, in
`C:\Program Files\WindowsApps\`. Packaged apps get it by naming it in their package manifest. An
ordinary exe like DeskInfo has to ask at run time, with Windows 11's **dynamic dependencies**
([`runtime.rs`](../../engine/src/runtime.rs)):

```rust
// engine/src/runtime.rs, simplified
TryCreatePackageDependency(None, "Microsoft.WindowsAppRuntime.2_8wekyb3d8bbwe",
    min_version /* 2.7.2.0 */, X64, LifetimeKind::Process, …, &mut id)?;  // "I need this"
AddPackageDependency(&id, 0, 0, &mut context, &mut full_name)?;           // "add it to me now"
```

The second call adds the package to the process's **package graph**: from then on,
`LoadLibrary` and WinRT look in that package's folder too, as if its DLLs sat next to the exe.
Then `ui::run` loads `DeskInfo.dll` as before, and WinUI comes from `WindowsApps`.

- **Only when a window opens.** The watcher and the redraws never call this, so they never see the
  runtime. The dependency lasts until the process exits (`LifetimeKind::Process`): nothing is left
  registered.
- **Looked up by name, not imported.** The two functions are in `kernelbase.dll` on Windows 11
  only. Importing them would stop `DeskInfo.exe` from starting at all on Windows 10, so
  `runtime.rs` finds them with `GetProcAddress`, like `ui.rs` finds `deskinfo_ui_main`. On
  Windows 10 they're missing, and DeskInfo just has no window there.
- **Which version.** `build.rs` reads the runtime version the C# project builds against
  (`Microsoft.WindowsAppSDK.Runtime` in the `.csproj`), and that becomes the minimum. Any newer
  2.x is fine: one family per major version is Microsoft's promise that 2.8 still runs a 2.7 app.
- **Microsoft's own way** is a bootstrapper DLL (`Microsoft.WindowsAppRuntime.Bootstrap.dll`, 394
  KB) that does the same on Windows 10 too, through a helper package. The Debug build of the
  window uses it; the published exe skips it to stay one file.

Without the runtime there's no window, but everything else works: `ui::available()` says no, and
DeskInfo falls back as in step 4, logging what's missing and where to get it.

## Packed inside the exe

The window still needs its own files: `DeskInfo.dll` (10 MB), its compiled XAML (`*.xbf`) and
resource index (`DeskInfo.pri`). WinUI insists on finding the last two **next to the exe**, by
file name. So `DeskInfo.exe` carries them, compressed, and writes them out when needed:

```mermaid
flowchart LR
    A["dotnet publish"] --> B["DeskInfo.dll, DeskInfo.pri, *.xbf<br/>(Native AOT, NativeLib=Shared)"]
    B --> R["cargo build, with<br/>DESKINFO_UI_DIR=…"]
    R --> P["build.rs: deflate them into<br/>window_files.bin"]
    P --> X["DeskInfo.exe<br/>(include_bytes!: read-only data)"]
```

When a window is asked for, [`unpack.rs`](../../engine/src/unpack.rs) writes the files and a copy
of `DeskInfo.exe` to `%LOCALAPPDATA%\DeskInfo\ui\<build id>\` (once per build: later starts find
them there) and runs that copy with the same command line. The copy has the files next to it, so
it's step 4 onwards from there. It's told where the real exe is (`DESKINFO_EXE`) so that
**Draw the info when I sign in** writes *that* path into the Run key, not the copy's.

Two things make this cost nothing when no window opens:

- **Read-only data is shared with the file.** `include_bytes!` puts the 4 MB in the exe's
  read-only section. Windows maps that straight from the file and only reads the pages that are
  touched, so it adds no private memory. Measured: the watcher has 1532 KB private with the
  window packed in, 1524 KB without (the CI limit is 384 KB over an empty windowed program).
- **Nothing is unpacked for drawing.** `/timer:0`, `--watch` and every other command never call
  `unpack.rs`.

A plain `cargo build` (no `DESKINFO_UI_DIR`) packs nothing: that exe draws and watches fine, and
its `--settings` opens Notepad. The application manifest (DPI, long paths, UTF-8) is
`settings/app.manifest`, which `build.rs` embeds either way.

## Why not put the C# code inside the exe?

That was tried first. Native AOT can compile C# to a static library, and with
`CustomNativeMain` the Rust code can even own the entry point (`wmain`), so .NET starts only on
the first call into C#. It worked, and the watcher had the same threads and DLLs as before. But
its **private memory went up by about 700 KB**, in every DeskInfo process.

The reason is a detail of how Windows loads programs. An exe has read-only parts (the code) and
writable parts (global variables). The .NET code brings about 800 KB of writable data (tables
for interface calls, static fields, WinUI's interop tables). For the writable parts Windows
reserves room in the system's **commit charge** as soon as it maps the exe, in case the program
writes to every byte. Nothing was written, so no RAM was really used (the working set didn't
grow), but "private bytes" counts that promise, and DeskInfo's CI allows the watcher only 384 KB
over an empty windowed program. A DLL that's never loaded promises nothing.

The lesson is general: **measure the thing that runs all day**, and design so that what you don't
use isn't even loaded.

## Check it yourself

After `dotnet publish -c Release -r win-x64 -o ..\dist\DeskInfo` (from `settings/`, in
PowerShell):

```powershell
# Which DLLs does the exe import, and which are delay-loaded? DeskInfo.dll is in neither list.
dumpbin /dependents ..\dist\DeskInfo\DeskInfo.exe

# Open the window, then find the copy that shows it and see where WinUI came from.
..\dist\DeskInfo\DeskInfo.exe --settings
$w = Get-Process DeskInfo | Where-Object Path -like "$env:LOCALAPPDATA\DeskInfo\ui\*"
$w.Modules | Where-Object ModuleName -match 'DeskInfo|xaml' | Select-Object ModuleName, FileName

# Does the unpacked DLL export the entry point?
dumpbin /exports (Join-Path (Split-Path $w.Path) DeskInfo.dll)
```

(`dumpbin` comes with Visual Studio's C++ tools; run it from a Developer PowerShell.) CI runs
the same checks on every push: the watcher must not have `DeskInfo.dll` or any WinUI DLL loaded
([`ci/smoke.ps1`](../../ci/smoke.ps1)), and `--settings` must load it
([`ci/settings-smoke.ps1`](../../ci/settings-smoke.ps1)).

## Working on one half

- **Only the engine:** `cargo run -- --preview --out test.png` in `engine/`. Its `--settings`
  opens Notepad, which is fine.
- **Only the windows:** `winapp run` (or `dotnet run`) in `settings/`. A Debug build is a normal
  .NET program (not a DLL, its `Main` is in `Program.cs`) and runs the engine from
  `engine\target\debug` or `\release`, so `cargo build` the engine once first. It knows it isn't
  inside DeskInfo.exe because nothing called `deskinfo_ui_main` (`Program.HostedByEngine`), and it
  refuses engine commands such as `--preview`, so it can never start copies of itself. With
  `/timer:N` it shows the countdown, and when that runs out it only closes (exit code 3): a dev
  build never draws on your desktop by itself.
- **Both together:** `dotnet publish` as above, then run `dist\DeskInfo\DeskInfo.exe --settings`.
  Each build unpacks into its own `ui\<build id>` folder, and older ones are removed, so you never
  run a stale window.

Next: [Exercises](08-exercises.md), including one on this boundary.
