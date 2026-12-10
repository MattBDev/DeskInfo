# 4. Windows concepts

The Windows ideas DeskInfo relies on, each with where it shows up in the code.

## Processes and threads

A **process** is a running program with its own private memory. A **thread** is one line of
execution inside it. The watcher has a single thread; drawing happens in separate processes so
their memory disappears when they exit (see [chapter 1](01-big-picture.md#three-processes)).
Starting a process from Rust uses `std::process::Command`, like Java's `ProcessBuilder`.

## Windows and messages: the event loop

Windows tells programs about events by sending **messages** (numbers like `WM_DISPLAYCHANGE`) to
their **windows**. A program runs a **message loop**: wait for a message, hand it to the
window's **window procedure**, repeat. If you've used JavaScript, it's the event loop. In Swing,
it's the event dispatch thread calling your listeners.

```mermaid
sequenceDiagram
    participant Win as Windows
    participant Loop as event_loop (watch/mod.rs)
    participant Proc as window_proc (watch/window.rs)
    Win->>Loop: WM_DISPLAYCHANGE (a monitor was plugged in)
    Loop->>Proc: DispatchMessageW
    Proc->>Proc: raise(DISPLAY): remember why, restart 2 s timer
    Win->>Loop: WM_TIMER (2 s of quiet)
    Loop->>Proc: DispatchMessageW
    Proc->>Proc: start_redraw: run DeskInfo.exe --redraw 1
```

The watcher's window is never shown. It exists only to receive these broadcasts.

## Handles

Windows doesn't give programs pointers to its internal objects. It gives **handles**: opaque
numbers (`HANDLE`, `HWND` for a window, `HKEY` for a registry key) that mean "the thing you
opened". You pass the handle back to other functions, and close it when done
(`CloseHandle`). Think of a file descriptor, or a ticket number at a coat check.

## Events and waiting

An **event** is a handle that's either "signalled" or not, like a flag. A thread can sleep until
one of several events is signalled. The watcher waits on window messages **and** three events at
once (quit requested, IP address changed, config folder changed) with one call:
`MsgWaitForMultipleObjects` in `watch/mod.rs` `event_loop`. This is why it uses no CPU while
idle: it isn't checking anything, it's asleep until Windows wakes it.

## DLLs and delay-loading

A **DLL** (dynamic-link library) is a file of shared code, like a `.jar` that many programs use.
Windows normally loads every DLL a program uses as soon as the program starts. DeskInfo's
[`build.rs`](../../engine/build.rs) asks for **delay-loading** instead: graphics DLLs like
`d2d1.dll` are only loaded the first time a function in them is called. The watcher never calls
them, so they're never loaded there.

## COM: objects from Windows

**COM** (Component Object Model) is how Windows hands out objects. You ask for one with
`CoCreateInstance` and get back an **interface**, like a Java interface whose implementation
lives inside Windows. COM objects count their references; Rust's `windows` crate adds and
removes references automatically, so you don't have to.

DeskInfo uses COM for: the wallpaper (`IDesktopWallpaper`, in `engine.rs`), image files (WIC, in
`render/images.rs`), and WMI (in `sysinfo/wmi.rs`). A thread must call `CoInitializeEx` before using
COM; `main.rs` does that for every command except the watcher.

### The other direction: Windows calling our object

Usually we call Windows' objects. Sometimes Windows wants to call **ours**, like handing a Swing
button an `ActionListener`: you write a class that implements Java's interface, and Swing calls
your method when something happens.

DirectWrite does this for pictures inside text. It defines an interface,
`IDWriteInlineObject`, with methods like `GetMetrics` ("how big are you?") and `Draw` ("draw
yourself here"). [`render/pictures.rs`](../../engine/src/render/pictures.rs) implements it:

```rust
#[implement(IDWriteInlineObject)]     // "this struct is a COM object with that interface"
struct PictureObject { canvas: ID2D1RenderTarget, bitmap: ID2D1Bitmap, width: f32, height: f32, ... }

impl IDWriteInlineObject_Impl for PictureObject_Impl {
    fn GetMetrics(&self) -> Result<DWRITE_INLINE_OBJECT_METRICS> { /* our width and height */ }
    fn Draw(&self, ..., x: f32, y: f32, ...) -> Result<()> { /* draw the bitmap at (x, y) */ }
    ...
}
```

`#[implement(...)]` is a macro from the `windows` crate: it writes the COM bookkeeping
(reference counting, the table of method pointers Windows calls through) and wraps our struct
in a generated type, `PictureObject_Impl`. That's why the methods are implemented on
`PictureObject_Impl`, not on `PictureObject`. `PictureObject { ... }.into()` then gives an
`IDWriteInlineObject` we can hand to DirectWrite.

## The graphics libraries

| Library | Job | Where |
|---|---|---|
| **WIC** (Windows Imaging Component) | read and write JPEG, PNG, HEIC... | `render/images.rs` |
| **Direct2D** | draw rectangles, lines and pictures | `render/mod.rs`, `render/panel.rs` |
| **DirectWrite** | lay out and draw text | `render/text.rs` |
| DirectWrite + Direct2D | pictures inside a line of text | `render/pictures.rs` |

WIC can also **scale** a picture (a "bitmap scaler" with a high-quality filter). DeskInfo shrinks
a logo once, to exactly the pixels it will draw, instead of keeping the big original in memory
(`render/images.rs` `load_picture`).

## DPI and the work area

**DPI** (dots per inch) says how dense a screen's pixels are. At 100 % scaling Windows assumes
96 DPI; a 4K laptop at 150 % is 144 DPI. DeskInfo scales fonts and gaps by `dpi / 96` so the
panel is the same physical size on every monitor (`render/panel.rs` `Spacing`).

The **work area** is the screen minus the taskbar. The panel is placed inside it so the taskbar
never covers it (`layout.rs` `place_panel`).

## Pictures and transparency

A pixel in memory is usually 4 bytes: blue, green, red and **alpha**. Alpha is how solid the
pixel is: 255 is solid, 0 is invisible, 128 half see-through. PNG, WebP, GIF and TIFF files can
store alpha; JPEG and BMP can't.

Direct2D wants **premultiplied** alpha: each colour is already multiplied by the alpha. A
half-transparent white pixel is stored as (128, 128, 128, 128), not (255, 255, 255, 128). It
makes blending faster, and it means a fully see-through pixel is simply all zeros. That's why
`clear_background` in `render/images.rs` makes a pixel see-through with `pixel.fill(0)`.

Pictures are sized like everything else: a `width` in `{picture:...}` is in pixels at 100 %
scaling, multiplied by `dpi / 96` for each monitor.

## Monitor coordinates

All monitors share one coordinate space. The primary monitor's top-left corner is (0, 0); a
monitor to its left has negative x. Each monitor's `bounds` are in this shared space.
`engine.rs` `target_for` shifts everything so that each image starts at (0, 0).

## The registry

The **registry** is Windows' settings database: a tree of **keys** (like folders) holding named
**values** (like files). Paths look like `HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion`.
`HKLM` (local machine) holds settings for the whole PC; `HKCU` (current user) holds yours.
DeskInfo reads Windows' version and hardware details from it (`win.rs` `reg`), and "installing"
means adding one value under `HKCU\...\Run` (`install.rs`).

## WMI: SQL for hardware

**WMI** is a database Windows keeps about the computer, queried with a small SQL dialect:
`SELECT SerialNumber FROM Win32_BIOS`. DeskInfo uses it for the serial number and for the
`{wmi:...}` custom fields (`sysinfo/wmi.rs`).

## IDesktopWallpaper

The COM interface for wallpapers on Windows 8 and later. Unlike the old single-wallpaper API, it
can set a **different image per monitor**, which is what makes DeskInfo's approach possible.
DeskInfo uses it to list monitors, read each one's current wallpaper, set its own images, and
put the originals back (`engine.rs`).

Next: [One redraw, step by step](05-one-redraw-step-by-step.md).
