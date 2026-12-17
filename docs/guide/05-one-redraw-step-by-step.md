# 5. One redraw, step by step

You plug your laptop into a dock with two monitors. Here's everything that happens, with the
function that does each step. Open the files alongside and follow along.

```mermaid
flowchart TD
    A[Dock plugged in] --> B["WM_DISPLAYCHANGE<br/>watch/window.rs window_proc"]
    B --> C["raise(DISPLAY)<br/>watch/mod.rs"]
    C --> D{"2 s of quiet?"}
    D -- "another message" --> C
    D -- yes --> E["on_timer → start_redraw<br/>runs DeskInfo.exe --redraw 1"]
    E --> F["main.rs → cli::parse → commands::run"]
    F --> G["watch::redraw → commands::render_and_export"]
    G --> H["engine::apply"]
    H --> H1["1. choose_monitors"]
    H1 --> H2["2. remember_originals"]
    H2 --> H3["3. build_info: fill in {Tokens}"]
    H3 --> H4["4. per monitor: choose_backdrop,<br/>Gfx::render, save_png"]
    H4 --> H5["5. set_wallpapers"]
    H5 --> H6["6. clean_up_old_images, state.save"]
```

## In the watcher

**1. Windows sends a message.** The monitor layout changed, so Windows sends `WM_DISPLAYCHANGE`
to every top-level window, including the watcher's hidden one.
[`watch/window.rs`](../../engine/src/watch/window.rs) `window_proc` matches it and calls
`raise(hwnd, reason::DISPLAY)`.

**2. Debounce.** Docking produces a burst of messages over a second or two. `raise`
([`watch/mod.rs`](../../engine/src/watch/mod.rs)) records the reason as a bit in `pending` and
(re)starts a 2-second timer. Each new message restarts the timer, so it only fires once things
have been quiet for 2 seconds.

**3. Start a redraw process.** The timer fires: `window.rs` `on_timer` takes the pending reasons
and calls `start_redraw`, which runs `DeskInfo.exe --redraw 1 --config <file>`. If a redraw is
still running from last time, it waits and tries again after the next quiet period instead.

## In the redraw process

**4. Parse and dispatch.** [`main.rs`](../../engine/src/main.rs) calls
[`cli::parse`](../../engine/src/cli.rs), which returns `Command::Redraw(1)`. `main` starts COM and
calls [`commands::run`](../../engine/src/commands.rs), which loads `config.json` (`load_config`)
and calls `watch::redraw`.

**5. Skip our own echo.** Setting a wallpaper makes Windows announce "the wallpaper changed",
which would trigger another redraw, and so on forever. So `redraw` ignores a wallpaper-only
change unless a monitor now shows a picture we didn't put there. Our reason is "display", so it
continues to `commands::render_and_export` → `engine::apply`.

**6. Which monitors?** [`engine.rs`](../../engine/src/engine.rs) `choose_monitors` asks
`IDesktopWallpaper` for every connected monitor: its id, size, work area and DPI (`read_monitor`).

**7. Remember the user's own wallpaper.** `remember_originals` looks at what each monitor shows.
If it's one of our PNGs, nothing to do. If it's something new (the user picked a new
wallpaper), it records it in `state.json` and makes a private copy (`capture`,
`make_private_copy`), so we can draw on it now and put it back later.

**8. Collect the information once.** `render::build_info` ([`render/mod.rs`](../../engine/src/render/mod.rs))
goes through the config's lines. For each one, [`template::expand`](../../engine/src/template.rs)
replaces every `{Token}` by asking [`SysInfo`](../../engine/src/sysinfo/mod.rs) for its value. `SysInfo`
asks `system.rs`, `network.rs`, `wmi.rs` or `files.rs`, and remembers each answer so `{IPv4}`
used twice is only looked up once. Empty lines are dropped.

A `{picture:logo.png}` field isn't looked up: `expand` wraps its text between two
**private-use characters**, `U+E000` and `U+E001`. Unicode leaves those for programs to use
internally, so they never come from system information, and the drawing code can find the
picture again (`template.rs` `segments`). Outputs that are only text, like the inventory file and
`--info`, remove pictures first (`InfoBlock::without_pictures`). A relative picture path is
looked up in the profile's folder, which `load_config` stores in `Config.base_dir`.

**9. Draw each monitor.** For each monitor:

- `choose_backdrop` decides what goes behind the text: the user's wallpaper, a colour, or a
  chosen picture.
- `target_for` describes the monitor in its own pixels: size, DPI, work area.
- [`Gfx::render`](../../engine/src/render/mod.rs) makes a bitmap exactly the monitor's size,
  fills the background colour, draws the picture (`render/images.rs` `draw_image`, which only
  scales the part that's visible), then the panel (`render/panel.rs` `draw_panel`).
- The panel is drawn in three passes: **lay out** each row as measured text, **measure** the
  total size and place the panel in the chosen corner (`layout::place_panel`), then **draw**.
- A row with pictures is laid out by `rich_text` ([`render/pictures.rs`](../../engine/src/render/pictures.rs)).
  Each picture becomes the character `U+FFFC` in the text, and DirectWrite is told "this
  character is an object": our `PictureObject` (see
  [chapter 4](04-windows-concepts.md#the-other-direction-windows-calling-our-object)). DirectWrite
  then moves the following text along and makes the line taller, as a word processor does. The
  picture itself is loaded and shrunk once per run and kept in `Gfx`, so the second monitor
  reuses it. Because a picture can make a value taller than its label, `line_up` in
  `render/panel.rs` moves one of them down so both sit on the same **baseline**, the line the
  letters stand on.
- `save_png` writes `monitor0_2560x1440_<time>.png`. The name is new every time because Windows
  caches wallpapers by file name.

**10. Show them.** `set_wallpapers` sets the position to "Fill" and gives each monitor its own
image. Because each image is exactly the monitor's size, Fill shows it pixel for pixel.

**11. Tidy up.** `clean_up_old_images` deletes the previous PNGs, `clean_up_old_copies` deletes
wallpaper copies nobody uses, `state.save` writes `state.json` (to a temporary file first, then
renames it, so a crash can't leave half a file), and a line goes into the log:

```
2026-12-03 14:05:09  Redraw: display
2026-12-03 14:05:10  Rendered 2 monitor(s): #0 2560x1440 @144dpi, #1 1920x1080 @96dpi
```

**12. Exit.** The redraw process ends, and all the graphics libraries leave memory with it. The
watcher is still asleep in `event_loop`, waiting for the next change.

## Try it

Run a redraw by hand and watch the log:

```bash
DeskInfo.exe --redraw 1
type %LOCALAPPDATA%\DeskInfo\deskinfo.log
```

Or draw without touching the desktop:

```bash
DeskInfo.exe --preview shots --size 1920x1080
```

Next: [The settings window](06-settings-app.md).
