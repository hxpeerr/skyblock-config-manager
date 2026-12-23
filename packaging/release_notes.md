## 4.6.0

- Saving now shows a preview first: every file that will be written, how many settings change in it, and where its backup goes.
- The app remembers the search text, group and filter of the Shared and Unique pages, and the size of the window, so the next launch opens the way you left it.
- New shortcuts: `Ctrl+1` to `Ctrl+5` switch pages, `Ctrl+R` reloads the folder, and `Ctrl+Shift+F` jumps to the search box.
- "All on", "All off" and "Revert all" change every setting the current search and filter show, instead of one at a time.
- Right-click a setting to open its file in Explorer, to mark it as "not a conflict for me", or to revert it. Ignored settings are kept per config folder and have their own Show filter.
- An Undo history panel lists every change you made, and picking an entry goes back to the state just before it.
- Compare puts this config folder next to another one: conflicts on each side, mods only one of them has, and the area picks that differ.
- When a config file changes on disk after it was loaded, the status bar offers to reload it instead of failing at save time.
- "Open backup folder" in the Restore dialog, and a Backups button in the status bar after a save, open the folder that holds the `.bak_*` files.
- Export report writes a Markdown summary of the folder: mods, settings, conflicts, picks and feature overrides.
- `--apply --dry-run` says what would change and writes nothing.
- A first-run wizard explains the three steps and offers to pick the config folder.
