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
  settings app.
- Add a `"battery" => battery()` arm to `value` in
  [`sysinfo/system.rs`](../../engine/src/sysinfo/system.rs).
- Windows' `GetSystemPowerStatus` fills in a `SYSTEM_POWER_STATUS` struct (an out parameter,
  see [chapter 3](03-pointers-strings-structs.md#out-parameters-here-s-a-struct-fill-it-in)).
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
- The settings app's list of positions is `POSITIONS` in
  [`settings/src/app/mod.rs`](../../settings/src/app/mod.rs).

</details>

## 6. Show when the last redraw happened in the tray tooltip

<details><summary>Hints</summary>

- The tooltip text is built in [`watch/tray.rs`](../../engine/src/watch/tray.rs) `tip_text`.
- The watcher knows when it *started* a redraw (`start_redraw`). Store the time in the `Watch`
  state struct, and call `tray::update` after starting a redraw.
- The tooltip has room for 127 characters. What happens if the text is longer?

</details>

## 7. Think about it

- Why does `State::save` write to a temporary file and rename it, instead of writing
  `state.json` directly?
- `EventSources` keeps its `OVERLAPPED` in a `Box`. What would go wrong if it were a plain field
  and the struct were moved after `NotifyAddrChange` was called?
- The watcher redraws in a child process. List what gets simpler and what gets harder because of
  that choice.
- Why are file names like `monitor0_2560x1440_20261203140509123.png` new every time?
