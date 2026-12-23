# Skyblock Config Manager

[![Release](https://img.shields.io/github/v/release/hxpeerr/skyblock-config-manager?label=release)](https://github.com/hxpeerr/skyblock-config-manager/releases/latest) [![Supported mods](https://img.shields.io/badge/supported%20mods-37-2f62e8)](#supported-mods) [![Minecraft versions](https://img.shields.io/badge/Minecraft-1.21.5%20--%2026.4.1-2f62e8)](#supported-mods)

A desktop app for turning off duplicate features in Hypixel Skyblock mods.

Many of these mods have the same features, so you can end up with two dungeon maps or two solvers for the same puzzle. The app lists every feature that is switched on in more than one mod and switches it off everywhere except in the mod you pick.

![The Priorities page. The areas are on the left with their conflict counts. For each Dungeons feature, a list chooses the mod it stays on in.](docs/priorities.png)

- Runs on Windows, macOS and Linux.
- Backs up every file before changing it, and shows you what it is about to write first.
- Never sends your settings or config files anywhere.

## Download

Get the file for your system from the [latest release](https://github.com/hxpeerr/skyblock-config-manager/releases/latest):

- **Windows:** `SkyblockConfigManager.exe`, or the `.zip` if your browser blocks `.exe` files. If "Windows protected your PC" pops up, click **More info**, then **Run anyway**.
- **macOS:** `SkyblockConfigManager-macOS.zip`. Unzip it and open the app. If macOS blocks it, open **System Settings → Privacy & Security** and click **Open Anyway**.
- **Linux:** `SkyblockConfigManager-Linux.zip`. Unzip it and run `./SkyblockConfigManager`.

## Quick start

1. Close Minecraft. Mods save their settings when the game closes, which would undo your changes.
2. Open the app. It finds your Minecraft `config` folder by itself. If it picks the wrong one, click **Browse...** or the arrow next to the folder box on the **Overview** page.
3. On the **Priorities** page, choose a mod in **Keep on in** for each area (Dungeons, Mining, Fishing and so on).
4. Click **Resolve conflicts**, then **Save changes**.

The first time you open the app, a short wizard explains these three steps and offers to pick the folder for you.

## How picks work

- **Keep on in** is the pick for a whole area. Every feature of the area stays on in that mod and is switched off in your other mods.
- The **Use** column changes one feature:
  - **Area choice (Odin)** follows the area's pick. If that mod doesn't have the feature, the row names the mod it stays on in instead.
  - A mod's name keeps the feature on in that mod.
  - **Off in every mod** switches it off everywhere.
  - **Leave as is** makes the app ignore the feature.
- **Resolve conflicts** sets every setting to match your picks, and **Apply area** does it for the open area only. Your files change only when you click **Save changes**.
- Picks are kept for each config folder. A folder you open for the first time starts with the picks you used last. **Export...** and **Import...** copy picks to another folder or computer.

The **Shared** and **Unique** pages list single settings, which you can search and edit.

## Working with settings

The **Shared** and **Unique** pages share the same tools.

- **Search and filter.** The search box matches setting names and mod names. The second box narrows the list to one area (Shared) or one mod (Unique), and the third picks **All settings**, **Conflicts**, **Unsaved changes**, **New since last time** or **Ignored**. The app remembers all three for each page, and remembers the window size, so the next launch opens the way you left it.
- **Bulk edit.** **All on**, **All off** and **Revert all** act on every row the current search and filter show, not just the selected one. Nothing is written until you save, and the whole batch is one step in the undo history.
- **Ignore a setting.** Right-click a row and choose **Ignore this setting** to stop it counting as a conflict. Ignored settings are kept per config folder, and the **Ignored** filter lists them so you can put one back.
- **Open the file.** Right-click a row and choose **Show in Explorer** to open the config file that holds it.
- **Undo history.** The list button next to Undo opens every change you made in this session. Pick an entry to go back to the state just before it.
- **Compare folders.** **Compare** puts this config folder next to another one: conflicts on each side, mods only one of them has, and the area picks that differ. Nothing is written.
- **Report.** **Report** writes a Markdown summary of the folder: mods, settings, conflicts, picks and feature overrides.

### Keyboard shortcuts

Use **Cmd** instead of **Ctrl** on macOS.

| Keys | What it does |
|:--|:--|
| `Ctrl+1` … `Ctrl+5` | Switch page |
| `Ctrl+S` | Save changes |
| `Ctrl+Z` | Undo |
| `Ctrl+Y` or `Ctrl+Shift+Z` | Redo |
| `Ctrl+F` | Jump to the search box |
| `Ctrl+Shift+F` | Jump to the search box from anywhere |
| `Ctrl+R` | Reload the folder |
| `↑` `↓` | Move between settings |
| `Space` | Switch the selected setting on or off |
| `Enter` | Edit the selected setting |

## After mod updates

Mods switch new features on when they update, so duplicates come back over time. Either resolve and save again after updating, or turn on **Apply my picks whenever the game starts** on the **Overview** page. The app then sets every conflicting setting to your pick each time the game starts, and **Activity** shows what it changed.

- **Prism Launcher, PolyMC and MultiMC:** the switch adds a pre-launch command to the instance.
- **Any other launcher:** the app shows one Java argument to paste into your launcher once.

Turn the switch off before you move or delete the app, or the launcher keeps looking for it in the old place. If you already moved it, open it from its new place and click **Use this copy**.

## Safety

- **Save preview.** **Save changes** lists every file it will write, how many settings change in each one, and where its backup goes, before anything is touched.
- **Backups.** Before changing a config file, the app saves a copy next to it, named like `skyblocker.json.bak_20261218_093000`. The five newest copies of each file are kept. **Open backup folder** in the Restore dialog, and the **Backups** button in the status bar after a save, open the folder that holds them.
- **Restore.** **Restore...** on the **Overview** page puts your config files back as they were before an earlier save.
- **Changed on disk.** If a config file changes after it was loaded, the status bar offers to reload it instead of failing at save time.
- The app asks before saving while Minecraft is running, and it won't overwrite a file that changed on disk after it was loaded. Click **Reload** and make the change again.

The app never sends your settings or config files anywhere. It goes online only to:

- fetch the newest [mod list](features.jsonc) and [setting descriptions](descriptions.json) from this project, at most once every 6 hours (turn it off with **Keep the mod list up to date** on the **App updates** page);
- look for a newer version of the app, when you open the **App updates** page;
- look up newer mod builds on Modrinth and CFWidget, when you click **Check for mod updates**. This sends a fingerprint (SHA-1) of each mod's jar file and your Minecraft version.

## Command line

The app also runs without a window, which is what the launcher switch uses:

```sh
SkyblockConfigManager --version                    # print the version
SkyblockConfigManager --apply [folder]             # set every conflict to your pick and save
SkyblockConfigManager --apply-at-launch [folder]   # the same, but allowed while the game runs
SkyblockConfigManager --apply --dry-run [folder]   # say what would change, write nothing
```

`folder` is your Minecraft `config` folder. Leave it out to use the last folder you opened. `--dry-run` prints the files and the number of settings it would change, and leaves every file and backup alone.

## Supported mods

Works with **37 Fabric mods** for Minecraft **1.21.5 to 26.4.1**:

| Focus | Mods |
|:--|:--|
| **All-round** | [Aaron's Mod](https://modrinth.com/mod/aaron-mod) · [Athen](https://modrinth.com/mod/athen) · [CaribouStonks](https://modrinth.com/mod/cariboustonks) · [Devonian](https://modrinth.com/mod/devonian) · [Firmament](https://modrinth.com/mod/firmament) · [Legacy Skyblock](https://modrinth.com/mod/legacyskyblock) · [NoammAddons](https://modrinth.com/mod/noammaddons) · [Noba](https://modrinth.com/mod/noba) · [NoFrills](https://modrinth.com/mod/nofrills) · [SkyblockAddons](https://modrinth.com/mod/skyblockaddons-unofficial) · [SkyBlock Enhancements](https://modrinth.com/mod/skyblock-enhancements) · [Skyblocker](https://modrinth.com/mod/skyblocker-liap) · [SkyHanni](https://modrinth.com/mod/skyhanni) · [SkyOcean](https://modrinth.com/mod/skyocean) · [Skysoft](https://modrinth.com/mod/skysoft) |
| **Dungeons&nbsp;&amp;&nbsp;Kuudra** | [IQ Addons](https://modrinth.com/mod/iq-addons) · [Odin](https://modrinth.com/mod/odin) · [Secret Routes](https://modrinth.com/mod/secret-routes-mod) · [Stella](https://modrinth.com/mod/stella) |
| **Mining&nbsp;&amp;&nbsp;waypoints** | [Scatha-Pro](https://modrinth.com/mod/scatha-pro) · [SkyblockCollectionTracker](https://modrinth.com/mod/sct) · [Waypointer](https://modrinth.com/mod/waypointer) |
| **Fishing** | [Feesh](https://modrinth.com/mod/feesh) · [FishyAddons](https://modrinth.com/mod/fishyaddons) · [Riccio Fishing Utils](https://modrinth.com/mod/rfu) |
| **Events** | [Skyblock Overhaul](https://modrinth.com/mod/skyblock-overhaul) |
| **Bazaar** | [Bazaar Utils](https://modrinth.com/mod/bazaar-utils) · [BtrBz](https://modrinth.com/mod/btrbz) |
| **Interface&nbsp;&amp;&nbsp;looks** | [Apec](https://modrinth.com/mod/apec) · [Catharsis](https://modrinth.com/mod/catharsis) · [Custom Scoreboard](https://modrinth.com/mod/skyblock-custom-scoreboard) · [Enhanced Chat](https://modrinth.com/mod/enhanced-chat) · [Modern Warp Menu](https://modrinth.com/mod/modern-warp-menu) · [Skyblock Enhanced Storage](https://modrinth.com/mod/skyblock-enhanced-storage) · [SkyCubed](https://modrinth.com/mod/skycubed) |
| **Profile viewer** | [SkyBlock Profile Viewer](https://modrinth.com/mod/skyblock-profile-viewer) |
| **Discord** | [SkyBlock RPC](https://modrinth.com/mod/skyblock-rpc) |

Other Skyblock mods found in your `config` folder show up on the **Unique** page. To have one compared, click **Request** next to it on the **Overview** page, or [open an issue](https://github.com/hxpeerr/skyblock-config-manager/issues/new).

## Removing the app

1. Turn off **Apply my picks whenever the game starts**. If you pasted the Java argument into a launcher, take it out there too.
2. Delete the app and the files next to it whose names start with `skyblock_config_manager`. If the app couldn't write to its own folder, they are in your home folder instead and start with `.skyblock_config_manager`.
3. If you like, delete the `.bak_` backup copies in your `config` folders.

## Troubleshooting

- **Conflicts came back.** A mod update switched new features on. See [After mod updates](#after-mod-updates).
- **My changes were undone.** The game was running when you saved. Close Minecraft, click **Reload**, and resolve again.
- **A mod is missing from the Priorities page.** Only [supported mods](#supported-mods) that share a feature with another of your mods appear there. A mod marked "not compared" on the **Overview** page has no jar in the `mods` folder, or is turned off there.
- **A conflict I don't care about keeps showing up.** Right-click it and choose **Ignore this setting**. It stays out of the counts for that folder until you put it back from the **Ignored** filter.
- **The setting names look wrong.** The Minecraft version at the bottom of the sidebar should match your instance.
- **The game doesn't start after I moved or deleted the app.** Open the app from its new place and click **Use this copy**, or remove the pre-launch command or the Java argument in your launcher.

Still stuck? [Open an issue](https://github.com/hxpeerr/skyblock-config-manager/issues/new) and include the lines from **Activity** on the **Overview** page.

## Disclaimer

Skyblock Config Manager is an independent project and is not affiliated with, approved by, or endorsed by Hypixel, Mojang, Microsoft, or any of the supported mod authors. "Minecraft" is a trademark of Mojang Synergies AB.
