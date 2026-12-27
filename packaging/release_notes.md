## 4.6.10

- A config file whose modified time is before 1970 no longer looks unchanged forever, so edits to it are picked up again.
- A backup that fails partway no longer deletes a file it did not create, and a read-only leftover is cleared before the retry.
- A folder listing that fails on one entry now keeps the entries it did read instead of dropping the whole folder.
- A `--apply` folder given as `~/…` now finds the picks you saved for it, and the same expansion applies to the saved folder, the recent list and the startup check.
- A feature that names a mod which is not in the mod list is now refused with a clear message instead of being silently ignored.
- Text shortened to a zero-width budget no longer panics, and a trailing comma in a JSONC file no longer joins two tokens together.
- The mod check now reports a setting that is mapped more than once, a `--mod` name that is not in the mod list, and a mod count that matches what was actually read.
- The mod check no longer treats a corrupt `descriptions.json`, `old_names.json`, `releases.json` or `mods.json` as empty: it says which file it left alone and keeps going.
- `--strict` now fails when a mod could not be read or a `--mod` name is unknown, and says which of the two happened.
