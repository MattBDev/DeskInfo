# 8. Exercises

Changes to try, roughly from easiest to hardest. Each one has hints; try it before reading them.
Run `cargo test` and `cargo clippy` after each change (see [chapter 7](07-tests-and-ci.md)).

## 1. Change the debounce time

The watcher waits 2 seconds of quiet before redrawing. Make it 1 second.

<details><summary>Hints</summary>

- Search for `DEBOUNCE_MS` in [`engine/src/watch/mod.rs`](../../engine/src/watch/mod.rs).
- That's the only place: everything else uses the constant's name. This is why magic numbers get
  names.

</details>

## 2. Add a colour name

`parse_color` understands "red", "white" and a few others. Add "orange" (`#FFA500`), with a test.

<details><summary>Hints</summary>

- [`engine/src/config.rs`](../../engine/src/config.rs) `parse_color`: add a `match` arm. Colours
  are (alpha, red, green, blue).
- Add an `assert_eq!` to the `colors` test at the bottom of the file, run `cargo test`, and watch
  it fail first if you write the test before the code.

</details>

## 3. Add a command-line flag

Add `--where`, which prints the path of the config file DeskInfo would use.

<details><summary>Hints</summary>

1. [`cli.rs`](../../engine/src/cli.rs): add `Where` to the `Command` enum and an
   `else if a.has("--where")` in `parse`. Add a test.
2. Build. The compiler now points at the `match` in
   [`commands.rs`](../../engine/src/commands.rs) `run`. That's `match` making sure you handle every
   case.
3. Handle it next to `Command::Edit`: `print(&config_path.to_string_lossy())`.
4. Add a line to `HELP` and to [`docs/commands.md`](../commands.md).

</details>

## 4. Add a `{Battery}` field

Show the battery level, like "87 % (charging)", or nothing on a desktop PC.

<details><summary>Hints</summary>

- Add `("Battery", "Battery level")` to `TOKENS` in
  [`sysinfo/mod.rs`](../../engine/src/sysinfo/mod.rs), so it shows up in `--tokens` and the
  settings window.
- Add a `"battery" => battery()` arm to `value` in
  [`sysinfo/system.rs`](../../engine/src/sysinfo/system.rs).
- Windows' `GetSystemPowerStatus` fills in a `SYSTEM_POWER_STATUS` struct (an out parameter,
  see [chapter 3](03-pointers-strings-structs.md#out-parameters-heres-a-struct-fill-it-in)).
  `BatteryLifePercent` is 0-100, or 255 for "unknown". `BatteryFlag` 128 means "no battery".
- The function lives in `windows::Win32::System::Power`, so add `"Win32_System_Power"` to the
  `windows` features in `engine/Cargo.toml`.
- Return `String::new()` when there's no battery: `expand` then hides the line automatically.
- Should the watcher redraw when the battery changes? (Probably not every percent. Why?)

</details>

## 5. Add a new panel position

Add a "Bottom, full width" position where the panel stretches across the bottom of the screen.

<details><summary>Hints</summary>

- Positions are parsed in `config.rs` `parse_position` and placed in
  [`layout.rs`](../../engine/src/layout.rs) `place_panel`. Both have tests.
- You'll need a way to say "full width": a new `HAlign` variant like `Stretch`? Adding a variant
  makes the compiler list every `match` that must handle it.
- The settings window's grid of positions is in `Layout` in
  [`settings/Views/SettingsPages.cs`](../../settings/Views/SettingsPages.cs).

</details>

## 6. Show when the last redraw happened in the tray tooltip

<details><summary>Hints</summary>

- The tooltip text is built in [`watch/tray.rs`](../../engine/src/watch/tray.rs) `tip_text`.
- The watcher knows when it *started* a redraw (`start_redraw`). Store the time in the `Watch`
  state struct, and call `tray::update` after starting a redraw.
- The tooltip has room for 127 characters. What happens if the text is longer?

</details>

## 7. Let `transparent` take a colour

Today `{picture:logo.png|transparent}` makes the colour of the top-left pixel see-through. Let
people name the colour instead: `{picture:logo.png|transparent=#FFFFFF}`.

<details><summary>Hints</summary>

- The options are read in [`template.rs`](../../engine/src/template.rs) `PictureRef::parse` and
  written back by `to_arg`. `transparent` is a `bool` now; an `Option<...>` or a small enum
  ("off", "top-left pixel", "this colour") can hold the new choice. Update the `pictures` and
  `changing_pictures` tests first, and let them fail.
- `config.rs` `parse_color` already reads `#RRGGBB`.
- The pixels are changed in [`render/images.rs`](../../engine/src/render/images.rs)
  `clear_background`. Pixels there are blue, green, red, alpha, and **premultiplied** (see
  [chapter 4](04-windows-concepts.md#pictures-and-transparency)). For a solid colour that makes
  no difference.
- The settings window's switch is in `PictureSizeCommand` in
  [`ContentView.cs`](../../settings/Views/ContentView.cs); the token is read and written by
  `PictureRef` in [`Text/Markup.cs`](../../settings/Text/Markup.cs).

</details>

## 8. Add `height=` to `{picture:...}`

Let a picture be sized by its height: `{picture:logo.png|height=48}`.

<details><summary>Hints</summary>

- Start in `PictureRef` ([`template.rs`](../../engine/src/template.rs)), as in exercise 7.
- The drawn size is worked out in [`render/pictures.rs`](../../engine/src/render/pictures.rs)
  `Gfx::picture`, which gives `load_picture` a width. Given a height, the width is
  `height × own width ÷ own height`.
- What should happen if someone gives both `width` and `height`? Decide, then write a test
  that says so.

</details>

## 9. Check that the window code matches the exe

The published `DeskInfo.exe` carries its own `DeskInfo.dll`, so those two always match. But
when a `DeskInfo.dll` sits next to the exe (how the unpacked copy runs, and how you may run a
build while working on it), someone could copy a new exe over an old DLL. Make `DeskInfo.exe`
refuse to call into a `DeskInfo.dll` from another version, and fall back to Notepad instead.

<details><summary>Hints</summary>

- Read [chapter 9](09-one-program.md) first: everything happens in
  [`engine/src/ui.rs`](../../engine/src/ui.rs) and [`settings/Program.cs`](../../settings/Program.cs).
- Export a second function from C#: `[UnmanagedCallersOnly(EntryPoint = "deskinfo_ui_version")]`
  returning a number both sides agree on (an `int` crosses the boundary without any conversion).
- In `ui::run`, look it up with `GetProcAddress` like `deskinfo_ui_main`. A DLL too old to have
  it returns `None`: that's a mismatch too.
- Where does the number live so the two sides can't drift apart? (A constant in each language,
  and a test or a CI step that compares them, is one answer.)

</details>

## 10. Think about it

- Why does `State::save` write to a temporary file and rename it, instead of writing
  `state.json` directly?
- `EventSources` keeps its `OVERLAPPED` in a `Box`. What would go wrong if it were a plain field
  and the struct were moved after `NotifyAddrChange` was called?
- The watcher redraws in a child process. List what gets simpler and what gets harder because of
  that choice.
- Why are file names like `monitor0_2560x1440_20261203140509123.png` new every time?
- The settings window's code is a DLL that `DeskInfo.exe` loads by hand, not one it imports.
  What would change if `DeskInfo.exe` imported `deskinfo_ui_main` like it imports `user32.dll`
  functions? (Think about the watcher, and about someone who copies only the exe.)
