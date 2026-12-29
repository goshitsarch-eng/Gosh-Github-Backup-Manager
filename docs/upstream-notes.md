# Notes for GoshUI-GPUI

What was noticed in GoshUI-GPUI 1.0.1 and GPUI 0.3.0 while this application
moved to them. Nothing was changed there. This application works with each
point as it is.

| Where | What happens | What this application does |
| --- | --- | --- |
| `Preferences` between 640 and about 800 points | The list beside the page takes so much room that long labels wrap after one or two words | Keeps the page below 640 points in that range, so that the list goes away |
| `Preferences`, "Reset this page" | The button is as wide as the page | Nothing |
| `Preferences`, "All settings" in small windows | The arrow is at the left edge and the text at the right | Nothing |
| `Preferences`, own elements | A button on its own is stretched to the full width | Puts it into a row |
| `Tile` with `selected(true)` | Draws a check mark at the top right, where this application has its checkbox | Draws the border itself |
| `DataGrid` with a filter | Says "No matching rows" and not the text that was given to `empty` | Nothing |
| `GridState` | Cannot scroll to the top without selecting a row | Nothing |
| `AppShell`, focus on the content after a key | The frame lies below the content, so a table hides its sides | Nothing |
| Notifications | Only inside the window | Asks the system itself when a backup ends |
| `src/own_controls.rs` | Includes `docs/own-controls.md` from outside of its package, so a build from `cargo vendor` stops because the file is missing | Fetches the repository of the library. With `cargo vendor`, the file has to be put to `../docs/` seen from the vendor folder |
| GPUI, `cx.notify()` while the window is drawn | Is ignored without a word, so a view that measures itself is not drawn again | `window.defer` |
| GPUI, waking a task from a plain thread | Ends the test scheduler | `cx.background_spawn` everywhere |
