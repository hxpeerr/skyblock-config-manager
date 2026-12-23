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

## 4.5.11

- A config file that is a link pointing outside the config folder is now left alone. Before, a folder from an untrusted source could make the app write over a file somewhere else on your computer.
- An app update is only installed when GitHub lists a checksum for the download and it matches. Before, a missing checksum was accepted.
- A mod's Modrinth slug from the mod list is checked before it goes into a request.
- A `%` or `^` in the app's path is refused when the launch switch is turned on, instead of being escaped in the launcher's pre-launch command, where the shell would change it. The same goes for a quote, a dollar sign, a backtick, and on Windows an exclamation mark.
- A `features.jsonc` next to the app is only used when `SCM_PORTABLE_FEATURES` is set, so a file planted in a shared install folder can't change which settings get written. When one is there but not opted in, the activity log says so once.
- The build now runs `cargo audit` and `cargo deny`, fuzzes the config parser, and signs every release file with cosign.

## 4.5.10

- Every save now takes its own backup. Before, only the first save in a session did, so a second change could not be undone with Restore.
- A config file that changed on disk is now caught by its contents, not just its size and timestamp, and the check runs again right before the file is replaced. A mod rewriting its config with the same length in the same second is no longer overwritten.
- An app update is only installed if it matches the SHA-256 checksum GitHub lists for the download.
- A mod update check that finishes after you opened another config folder is now discarded instead of showing that folder's mods with the other folder's results.
- A mod that has no on/off setting for a feature no longer appears as a choice for it, so "Off in every mod" can actually turn the feature off.
- A setting whose name contains a dot is matched to the right property instead of the first one with the same name.
- Reading a mod's `fabric.mod.json` is capped at 4 MB.
- The `-javaagent` argument is quoted when the path contains a quote.

## 4.5.9

- No changes to the app or the mod list.

## 4.5.8

- No changes to the app or the mod list.

## 4.5.7

- No changes to the app or the mod list.

## 4.5.6

- No changes to the app or the mod list.

## 4.5.5

- No changes to the app or the mod list.

## 4.5.4

- Each config folder now keeps its own picks. Before, every folder shared one set, so opening another instance, or changing a pick in it, changed which mod stayed on in the first one and what was applied when that game started. Folders you already use keep the picks they had. A folder you open for the first time starts with the picks you used last, and Activity says so. To copy picks from one folder to another, use Export… and Import… on the Priorities page.
- Older versions of the app can still read the settings file. If you change picks in one of them, this version uses those picks for the folder you had open there.
- Pressing Enter no longer changes a setting that the search or the Show filter has hidden, and pressing Enter while typing in the search box no longer edits the selected setting.
- Saving, or restoring a backup, when a config file is read-only now says the file is read-only instead of "Access is denied", and no longer leaves a backup copy behind on every try.
- **Check for mod updates** no longer fails for every mod when one jar can't be read, for example after you update a mod while the app is open. That mod shows "couldn't read the jar", and the others are checked.
- On the Priorities page, a feature that the area's mod doesn't have now shows the mod it really stays on in, for example "Area choice (Skyblocker)". Point at it to see why.
- An instance on a Minecraft version the mod list doesn't cover yet, like 1.21.9, now uses the closest version it covers for setting names and mod update checks. Before, it kept whichever version was selected, even one from another instance. Activity names the version used.
- Mod versions marked alpha, beta or rc are now compared in that order, so the Mods table no longer says "up to date" when a release candidate is newer than the beta you have.
- When your picks were applied for another instance as its game started, Activity now names that instance, for example "When the game started in Dungeons (18 Dec, 02:21)".
- Import… now uses feature picks saved under an area that has since been renamed right away, instead of only after a restart.
- Starting the app with no config folder no longer adds "Picked up the picks you made in another window" to Activity when no other window was open.
- On first run, the app no longer opens a folder as your config folder only because it holds a file named config.json.
- Two mods the app doesn't know can no longer both load the same config file. Before, saving that file failed.
- The hover text of **Apply my picks whenever the game starts** now says the switch is optional and when it helps.

## 4.5.3

- No changes to the app or the mod list.

## 4.5.2

- Conflicts you resolved no longer come back after a mod list update. In areas you never picked a mod for, the mod that keeps each feature on came from the mod list, so an update could move it to another mod. Now the mod shown for each area is saved as your pick when a folder loads, and a newer mod list doesn't change it. You can still change it on the Priorities page.
- If **Apply my picks whenever the game starts** was turned on from another copy of the app, like an older download in another folder, that copy applied its own picks each time the game started, so conflicts you resolved here came back. The Overview page now says when this happens, and **Use this copy** makes the switch run the copy you're using.
- When your picks are applied as the game starts, Activity now shows what was changed, for example "When the game started (17 Dec, 09:58): set 3 settings to the recommended value in 2 files".
- With two windows of the app open, picks and New markers saved in one window are no longer overwritten by the other.
- Export… on the Priorities page now also saves the mod kept on for features the area's mod doesn't have, so Import… on another computer shows the same picks.
- Mods whose jar is missing from the mods folder, or turned off there, are no longer compared with your other mods, and Resolve conflicts leaves their settings alone. The Overview page marks them "not compared", and their settings are on the Unique tab.
- Odin and SBO jars from before those mods changed their mod ids are recognized as Odin and SBO.
- The Minecraft version is now also read from the game's log, so instances from any launcher get the right setting names and mod update checks.
- Saving a config file that is a link to a file somewhere else now saves into that file instead of replacing the link. A read-only config file is left alone, and the app says it's read-only.
- Whole-number settings that hold small numbers now only take values from -2147483648 to 2147483647, the range Java mods can read.
- If the config folder you used last isn't there anymore, the app now says so instead of quietly opening another folder.
- An app update that isn't a Windows app for your computer is refused before it runs, instead of leaving a Windows error message on screen.
- Dragging the Activity panel up no longer covers the Mods table.

## 4.5.1

- Setting descriptions are back for SkyOcean, and CustomScoreboard settings now have descriptions too.

## 4.5.0

- **Apply my picks whenever the game starts** now works with any launcher, not just Prism Launcher. Turn it on, and the app shows one Java argument with a Copy button and where to paste it in CurseForge, the Minecraft Launcher, Modrinth App, ATLauncher and others. From then on, each time the game starts, your picks are applied before any mod loads.
- In Prism Launcher, PolyMC and MultiMC the switch still sets everything up by itself.
- If you move or delete the app, or turn the switch off, the game still starts normally and just stops applying your picks. The switch keeps a small helper file in your home folder: take the Java argument out of your launcher before you delete that file.

## 4.4.1

- Restore… can now put back a config file that got broken and no longer loads, as long as the app saved it before.
- If Restore… can't put back every file, it now says how many it already put back, and the app reloads the folder so it shows what's really in the files. Restored files are written the same safe way as Save.
- Space no longer switches a setting that the search or the Show filter has hidden.
- Turning off the Prism Launcher switch now also stops the instance from overriding the launcher's own commands, even if the app's settings file was deleted or moved after the switch was turned on.
- The Prism Launcher switch now names the instance's config folder in the command it adds, so the picks always go to the instance being started. If the switch is already on, turn it off and on again to update it.
- Reloading a folder no longer repeats the message about settings that weren't there last time.

## 4.4.0

- Hover over a setting on the Shared or Unique page to see what it does, in the mod's own words, along with its key and file. For a shared setting it also shows the other mods that have it and which one keeps it on. 7,108 settings across 24 mods have a description, and the descriptions update along with the mod list.
- Undo and Redo, next to Resolve conflicts, also on Ctrl+Z and Ctrl+Y. A whole Resolve conflicts counts as one step.
- The Shared and Unique pages can show only conflicts, only unsaved changes, or only settings that are new since you last opened the folder. Revert puts the selected setting back to the value it had when it was loaded.
- Settings that weren't in your files the last time you opened the folder are marked New and listed in Activity.
- Leave as is: on the Priorities page, a shared feature can stay the way it is in every mod, and Resolve conflicts doesn't touch it.
- Keyboard control on the Shared and Unique pages: Ctrl+F jumps to the search box, the arrow keys move between settings, and Space switches the selected setting on or off.
- Restore… on the Overview page puts your config files back the way they were before an earlier save, using the backups the app makes each time you save.
- The arrow next to the config folder lists your recent folders and the instances with supported mods in Prism Launcher, PolyMC, CurseForge, the Modrinth App, GDLauncher, ATLauncher and the official launcher, most recently played first.
- Export… and Import… on the Priorities page save your picks to a file and load them back, for example on another computer.
- Request, next to a mod the app found on its own, opens a GitHub issue that asks for the mod to be supported, with its details filled in. Nothing is sent until you submit it.
- For Prism Launcher, PolyMC and MultiMC instances, a switch on the Overview page makes the launcher apply your picks every time it starts the instance, without opening the app. Close the launcher before you flip it, and turn it off before you move or delete the app. You can also run SkyblockConfigManager --apply yourself, optionally followed by a config folder.
- The app now spells its name Skyblock Config Manager everywhere.
- The sidebar no longer repeats the logo that the title bar already shows.
- Folders load about ten times faster (from about 200 ms to 20 ms for 9,181 settings), the app keeps about half as much in memory, and the Windows download is about 0.7 MB smaller.
- If the app's own settings file was saved by an editor that adds a byte order mark, the app now reads it instead of forgetting your folder and picks.

## 4.3.4

- No changes to the app or the mod list.

## 4.3.3

- New supported mods: Enhanced Chat, FishyAddons, IQ Addons, SkyBlock RPC, SkyblockCollectionTracker, Skysoft and Waypointer. Their settings that match other mods' are part of the shared features, so each feature stays on in only the mod you pick.
- 64 new shared features, among them Hide healer fairy, Hide healer orbs, Blessing display, Prince message, Bat message, Terminal titles, Leap counter, Vitality bar, Chat tabs, Longer chat history, Pickaxe ability cooldown, Precision mining highlight, Wishing compass solver, Kuudra splits, Kuudra chest value, Mute endermen and Century cake timer.
- Mimic message now switches only Odin's Send Mimic Message setting. Before, it switched Odin's whole Mimic feature, which also highlights trapped chests.
- More mods take part in existing features: NoammAddons in Hide Soulweaver skulls, Mimic message, Secret waypoints and the Hide health, armor and food bar features, Odin in Hide Soulweaver skulls, SkyBlockAddons in Hide health bar and Apec in Hide experience bar.

## 4.3.2

- No changes to the app or the mod list.

## 4.3.1

- NoammAddons' Hide XP bar is now part of the shared Hide experience bar feature, with Odin and Devonian.

## 4.3.0

- Light mode. Flip the Dark mode switch at the bottom of the sidebar to change the look, and the app remembers your pick. Until you flip it, the app follows your computer's light or dark setting.
- New colors: blue replaces green for buttons, switches and highlights, in both light and dark mode.
- New app icon.

## 4.2.1

- SBO's latest update moved most of its settings into new sections. Everything the app already handled for SBO keeps working, and SBO's new Party Commands switch is now part of the Party chat commands feature.
- New shared features for Diana: Diana guess line, for SBO, SkyHanni and NoFrills, and Spade title on chain end and Spade title on arrow fail, for SBO and SkyHanni.

## 4.2.0

- New look. The pages are now in a sidebar, and red numbers next to Priorities and Unique show how many conflicts are left. The Minecraft version picker is at the bottom of the sidebar.
- The green button is always the next step: choose your config folder, then Resolve conflicts, then Save changes. Buttons that can't do anything yet are grayed out.
- The settings tables say what to fix in plain words, like "Should be Off", "Unsaved" or "Locked", instead of separate Recommended and Status columns. On/off settings have a switch you can click.
- The Keep the mod list up to date switch moved to App updates, next to the mod list version.
- Confirmation buttons say what they do, like Discard changes or Save anyway, instead of Yes and No.

## 4.1.20

- No changes to the app or the mod list.

## 4.1.19

- New supported mod: Apec. Its HP and mana bars are part of the Health / mana bars feature, and its drill fuel bar is part of the Drill fuel bar feature.
- SkyHanni moved its custom scoreboard into the separate Custom Scoreboard mod, so the Custom scoreboard feature now only uses SkyHanni on older SkyHanni versions.
- Minecraft 26.4 is now in the list of game versions.
- Scatha-Pro and Riccio Fishing Utils are now also checked for updates on CurseForge.

## 4.1.18

- No changes to the app or the mod list.

## 4.1.17

- Saving while Minecraft is running from the chosen folder now asks first. Mods write their settings again when the game closes, which can undo what you saved, so close the game before saving.
- The app reads the instance's Minecraft version from Prism Launcher, MultiMC or CurseForge files and uses it for setting names and mod update checks. If the mod list doesn't cover that version yet, the log says so.
- Saving keeps only the newest 5 backups of each config file. Older .bak_ copies the app made of that file are deleted when it's saved again.
- Picks you made for the old Etherwarp section now go to Visuals instead of Misc.
- The section list in Priorities scrolls when it doesn't fit the window.
