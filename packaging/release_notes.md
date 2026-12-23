## 4.6.3

- **Undo history:** picking an earlier entry now reverts every change made since then, not just the selected entry.
- **Compare folders:** compares against the other folder's own saved picks and Minecraft version instead of repeating the current folder's picks.
- **Command line (`--apply` / `--apply-at-launch` / `--dry-run`):** now respects each folder's ignored settings, reports comment removal only for files that actually saved, and prints a clear error when saving fails.
- **Priorities:** mods that don't have an on/off switch for a feature are no longer offered as picks, listed under "Turns off", or chosen by `follows`/`pin_picks`.
- **Keyboard shortcuts and modals:** shortcuts are paused while the Undo history dialog is open, and `Ctrl+Shift+F` jumps to the Shared search box from any page.
- **Window size, views, reloads, and reports:** window size saves once a drag ends and ignores maximized/minimized states; debounced view filters flush after a second even without more input and skip spurious writes on fresh profiles; reloading clears stale indicators and only reports success when loading succeeds; the Backups button clears when switching folders; empty report cells render as `—`.
- **Hardening:** self-updates strip setuid/setgid/sticky bits from extracted zip permissions, browser links require `https://`, Prism/PolyMC/MultiMC command matching checks the executable basename, and integer `-0` compares equal to `0`.
