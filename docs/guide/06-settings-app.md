# 6. The settings app

`DeskInfoSettings.exe` is a WinUI 3 window (the same controls as Windows 11's Settings app). It's
written in Rust with **windows-reactor**, a library that works like React.

## State → view → message → update

If you've built a Swing or JavaFX form, you probably wrote code like:

```java
marginField.addChangeListener(e -> {
    config.margin = marginField.getValue();
    previewLabel.setText(...);       // remember to update everything that depends on it
});
```

Every listener changes the data **and** pokes the right controls. Miss one, and the screen shows
stale values. Reactor works differently:

```mermaid
flowchart LR
    S["State<br/>struct Settings"] -- "view() builds" --> V["Controls on screen"]
    V -- "user clicks or types:<br/>sends a Msg" --> U["update(Msg)<br/>changes the state"]
    U --> S
```

1. **State.** Everything the window shows lives in one struct, `Settings`, in
   [`settings/src/app/mod.rs`](../../settings/src/app/mod.rs).
2. **View.** `view` (also in `app/mod.rs`, plus the page files) builds the *whole* window from the
   state, every time. It only reads; it never changes anything.
3. **Message.** When the user does something, the control sends a value of the `Msg` enum, like
   `Msg::Save` or `Msg::Select(Some(3))`.
4. **Update.** `handle` in [`app/update.rs`](../../settings/src/app/update.rs) is one `match` with
   an arm per message. It changes the state. Reactor then calls `view` again and updates only the
   controls that actually changed (React calls this "reconciliation").

You never write "set this label's text". You change the state and the screen follows, so they
can't disagree.

## Editing a setting

There are about forty settings, so instead of forty message types there's one, `Msg::Edit`,
which carries the change itself as a closure:

```rust
toggle("Text shadow", cfg.text_shadow, |c, v| c.text_shadow = v, ctx)
```

`toggle` ([`app/widgets.rs`](../../settings/src/app/widgets.rs)) makes a switch showing the current
value. When it's flipped, it sends `edit(move |c| set(c, v))`, a message saying "run this on the
config". `update` runs it and queues a new preview.

## The live preview

The preview pane shows the primary monitor as it would look with your **unsaved** settings:

```mermaid
sequenceDiagram
    participant U as You
    participant A as Settings app
    participant E as DeskInfo.exe
    U->>A: change the font size
    A->>A: Msg::Edit → generation = 7, start 350 ms timer
    U->>A: change it again
    A->>A: Msg::Edit → generation = 8, restart timer
    A->>A: Msg::RenderPreview(8)
    A->>E: write preview.json, run --preview --monitor primary --out preview.png
    E-->>A: exit code 0
    A->>A: Msg::PreviewReady(8, png bytes) → show it
```

- Each edit increases `generation` and (re)starts a 350 ms timer. While you keep typing, only the
  last request runs. It's the same debounce idea as the watcher.
- [`settings/src/cli.rs`](../../settings/src/cli.rs) `preview` writes the config to a temporary
  file and runs `DeskInfo.exe --preview ...`, so the preview is drawn by exactly the same code as
  the real wallpaper.
- That work happens in `spawn_background`, on another thread, like a Java `SwingWorker`, so the
  window never freezes. Its result comes back as a message.
- If an older preview arrives after a newer one was requested, its generation number doesn't
  match and it's thrown away.

## Where things are

| File | What |
|---|---|
| [`app/mod.rs`](../../settings/src/app/mod.rs) | `Settings` (the state), `Msg`, helpers, and the window frame (`view`) |
| [`app/update.rs`](../../settings/src/app/update.rs) | what each message does; saving, file dialogs, running DeskInfo.exe |
| [`app/widgets.rs`](../../settings/src/app/widgets.rs) | `number`, `toggle`, `text_box`, `combo`, `color_field`, `font_box` |
| [`app/pages/`](../../settings/src/app/pages/) | one file per page; `line_editor.rs` edits one line |
| [`cli.rs`](../../settings/src/cli.rs) | runs DeskInfo.exe and reads its output |
| [`native.rs`](../../settings/src/native.rs) | file dialogs, clipboard, reading the Run key |
| [`info.rs`](../../settings/src/info.rs) | the small `--info` window: the same pattern in 160 lines, a good first read |

The settings app includes the engine's [`config.rs`](../../engine/src/config.rs) directly (with
`#[path = ...]` in `main.rs`), so both programs always agree on the format of `config.json`.

Next: [Tests and CI](07-tests-and-ci.md).
