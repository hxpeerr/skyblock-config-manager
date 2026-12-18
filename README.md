# Skyblock Config Manager

[![Release](https://img.shields.io/github/v/release/hxpeerr/skyblock-config-manager?label=release)](https://github.com/hxpeerr/skyblock-config-manager/releases/latest) [![Supported mods](https://img.shields.io/badge/supported%20mods-37-2f62e8)](#supported-mods) [![Minecraft versions](https://img.shields.io/badge/Minecraft-1.21.5%20--%2026.4.1-2f62e8)](#supported-mods)

A desktop app for players who run several Hypixel Skyblock mods at once.

Many of these mods have the same features. Run two of them and you can get two dungeon maps drawn over each other, two solvers for the same puzzle, or one chat message hidden twice. The app reads your mods' config files, lists every feature that is switched on in more than one mod, and switches it off everywhere except in the mod you pick.

![The Priorities page. The areas are on the left with their conflict counts. For each Dungeons feature, a list chooses the mod it stays on in.](docs/priorities.png)

- Runs on Windows, macOS and Linux.
- Adds nothing to the game. There is no extra mod and no launcher plugin. The app only edits the config files your mods already have.
- Saves a backup of every file before it changes it.
- Keeps your settings on your computer. [What the app downloads](#what-the-app-downloads) lists every time it goes online.

**[Download](#download)** · [Quick start](#quick-start) · [How picks work](#how-picks-work) · [After mod updates](#keeping-it-fixed-after-mod-updates) · [Safety](#safety) · [Supported mods](#supported-mods) · [Troubleshooting](#troubleshooting) · [Request a mod](https://github.com/hxpeerr/skyblock-config-manager/issues/new)

## Download

Get the file for your system from the [latest release](https://github.com/hxpeerr/skyblock-config-manager/releases/latest):

- **Windows:** `SkyblockConfigManager.exe`, or `SkyblockConfigManager.zip` if your browser blocks `.exe` files. If "Windows protected your PC" pops up, click **More info**, then **Run anyway**.
- **macOS:** `SkyblockConfigManager-macOS.zip`, for Apple silicon and Intel Macs. Unzip it and open `SkyblockConfigManager.app`. If macOS blocks it, open **System Settings → Privacy & Security** and click **Open Anyway**.
- **Linux:** `SkyblockConfigManager-Linux.zip`. Unzip it and run `./SkyblockConfigManager`.

There is nothing to install. Put the app in a folder of its own, because it saves its settings [next to itself](#where-the-app-keeps-its-files). Later versions are installed from the **App updates** page inside the app.

## Quick start

1. Close Minecraft. Mods save their settings when the game closes, which would undo your changes.
2. Open the app. It looks for your Minecraft `config` folder by itself. If it finds none, or the wrong one, click **Browse…** on the **Overview** page, or click the arrow next to the folder box to choose a recent folder or one of your launcher's instances.
3. Open the **Priorities** page. For each area on the left (Dungeons, Mining, Fishing and so on), choose a mod in **Keep on in**. That mod keeps the area's features.
4. Click **Resolve conflicts**. Nothing is written yet. The count of unsaved changes is shown at the bottom of the window.
5. Click **Save changes** (`Ctrl+S`, or `Cmd+S` on a Mac).

Start the game. Each shared feature is now switched on in one mod only.

## How picks work

A **conflict** is a feature that is switched on in more than one of your mods. A **pick** is the mod you choose to keep it on in. The app sorts features into areas, such as Dungeons, Slayers and Chat, so you don't have to pick feature by feature.

On the **Priorities** page:

- **Keep on in**, at the top of an area, is the pick for the whole area. Every feature of the area stays on in that mod and is switched off in your other mods.
- The **Use** column changes one feature:
  - **Area choice (Odin)** follows the area's pick. If that mod doesn't have the feature, the row names the mod the feature stays on in instead, for example **Area choice (Skyblocker)**.
  - A mod's name keeps this one feature on in that mod.
  - **Off in every mod** switches the feature off everywhere.
  - **Leave as is** makes the app ignore the feature. All your mods keep the setting they have.
- **Turns off** lists the mods the feature is switched off in, and **Conflicts** counts the settings that don't match your picks yet.
- **Resolve conflicts** sets every setting to match your picks. **Apply area** does the same for the open area only. Neither writes to your files until you click **Save changes**.

The app remembers a pick as soon as you make it. Your mods' files change only when you save.

Picks are kept for each config folder, so two instances can keep the same feature on in different mods. A folder you open for the first time starts with the picks you used last. To copy picks to another folder or another computer, use **Export…** and **Import…** at the bottom of the area list.

The other pages show single settings:

- **Shared** lists every setting that belongs to a feature more than one of your mods has. Search it, filter it by area, or show only conflicts, unsaved changes or settings that are new since last time. Point at a setting to read what it does, in the mod's own words.
- **Unique** lists the settings only one mod has. Other SkyBlock mods found in your config folder appear here too. The app doesn't compare those with your other mods.
- **Undo** and **Redo** at the top step through your changes.

The box at the bottom of the sidebar shows the Minecraft version the app uses for setting names and mod update checks. The app reads it from your instance, and you can change it there.

## Keeping it fixed after mod updates

Mods switch new features on when they update, so duplicates come back over time. There are two ways to deal with that:

- After updating your mods, open the app, click **Resolve conflicts**, then **Save changes**.
- Or turn on **Apply my picks whenever the game starts** on the **Overview** page. With it on, the app runs for a moment without a window each time the game starts and sets every conflicting setting to your pick again. The next time you open the app, **Activity** lists what was changed and for which instance.

The switch is optional. Saving in the app already fixes your config files. How it is set up depends on your launcher:

- **Prism Launcher, PolyMC and MultiMC:** the switch adds a pre-launch command to the instance. There is nothing else to do.
- **Any other launcher** (CurseForge, the Minecraft Launcher, Modrinth App, ATLauncher and others): the app shows one Java argument. Paste it into your launcher's Java arguments once. The app says where that is in each launcher.

Turn the switch off before you move or delete the app. The launcher keeps looking for the app in the place it was in. In Prism Launcher, PolyMC and MultiMC the instance then won't start, and with the Java argument the game starts without your picks. If you moved the app already, open it from its new place and click **Use this copy** on the **Overview** page.

## Safety

- **Backups.** Before the app changes a config file, it saves a copy next to it, named like `skyblocker.json.bak_20261218_093000`. The five newest copies of each file are kept.
- **Restore.** **Restore…** on the **Overview** page puts your config files back as they were just before an earlier save. The files you have at that moment are backed up first.
- **The game is running.** Saving while Minecraft runs from that folder asks you first, because mods save their own settings when the game closes.
- **Files changed by something else.** If a config file changed on disk after the app loaded it, the app doesn't overwrite it. Reload the folder and make the change again.
- **Read-only files** are left alone, and the app says which file it couldn't save.
- **Comments.** Some config files contain comments, which can't be kept when saving. The app asks before it saves such a file.
- **Debug settings** are locked. They're shown in gray and can't be changed by accident.

### What the app downloads

The app never sends your settings or config files anywhere. It goes online only for this:

| When | Where | What |
|:--|:--|:--|
| When the app starts, at most once every 6 hours, and when you click **Check for mod updates** | GitHub (this project) | The newest [mod list](features.jsonc) and [setting descriptions](descriptions.json), so new mods and renamed settings work without a new release. Turn it off with **Keep the mod list up to date** on the **App updates** page. |
| When you open the **App updates** page or click **Check for app updates** | GitHub (this project) | Looks for a newer version of the app. It is downloaded only when you click **Update to …**. |
| When you click **Check for mod updates** | Modrinth and CFWidget (for CurseForge) | Sends a fingerprint (SHA-1) of the jar file of each mod the app found, and your Minecraft version, to look up newer Fabric builds. The app doesn't download or install mods. |

## Supported mods

Works with **37 Fabric mods** for Minecraft **1.21.5 to 26.4.1**:

| Focus | Mods |
|:--|:--|
| **All-round** | [Aaron’s Mod](https://modrinth.com/mod/aaron-mod) · [Athen](https://modrinth.com/mod/athen) · [CaribouStonks](https://modrinth.com/mod/cariboustonks) · [Devonian](https://modrinth.com/mod/devonian) · [Firmament](https://modrinth.com/mod/firmament) · [Legacy Skyblock](https://modrinth.com/mod/legacyskyblock) · [NoammAddons](https://modrinth.com/mod/noammaddons) · [Noba](https://modrinth.com/mod/noba) · [NoFrills](https://modrinth.com/mod/nofrills) · [SkyblockAddons](https://modrinth.com/mod/skyblockaddons-unofficial) · [SkyBlock Enhancements](https://modrinth.com/mod/skyblock-enhancements) · [Skyblocker](https://modrinth.com/mod/skyblocker-liap) · [SkyHanni](https://modrinth.com/mod/skyhanni) · [SkyOcean](https://modrinth.com/mod/skyocean) · [Skysoft](https://modrinth.com/mod/skysoft) |
| **Dungeons&nbsp;&amp;&nbsp;Kuudra** | [IQ Addons](https://modrinth.com/mod/iq-addons) · [Odin](https://modrinth.com/mod/odin) · [Secret Routes](https://modrinth.com/mod/secret-routes-mod) · [Stella](https://modrinth.com/mod/stella) |
| **Mining&nbsp;&amp;&nbsp;waypoints** | [Scatha-Pro](https://modrinth.com/mod/scatha-pro) · [SkyblockCollectionTracker](https://modrinth.com/mod/sct) · [Waypointer](https://modrinth.com/mod/waypointer) |
| **Fishing** | [Feesh](https://modrinth.com/mod/feesh) · [FishyAddons](https://modrinth.com/mod/fishyaddons) · [Riccio Fishing Utils](https://modrinth.com/mod/rfu) |
| **Events** | [Skyblock Overhaul](https://modrinth.com/mod/skyblock-overhaul) |
| **Bazaar** | [Bazaar Utils](https://modrinth.com/mod/bazaar-utils) · [BtrBz](https://modrinth.com/mod/btrbz) |
| **Interface&nbsp;&amp;&nbsp;looks** | [Apec](https://modrinth.com/mod/apec) · [Catharsis](https://modrinth.com/mod/catharsis) · [Custom Scoreboard](https://modrinth.com/mod/skyblock-custom-scoreboard) · [Enhanced Chat](https://modrinth.com/mod/enhanced-chat) · [Modern Warp Menu](https://modrinth.com/mod/modern-warp-menu) · [Skyblock Enhanced Storage](https://modrinth.com/mod/skyblock-enhanced-storage) · [SkyCubed](https://modrinth.com/mod/skycubed) |
| **Profile viewer** | [SkyBlock Profile Viewer](https://modrinth.com/mod/skyblock-profile-viewer) |
| **Discord** | [SkyBlock RPC](https://modrinth.com/mod/skyblock-rpc) |

Mods in this list are compared with each other, feature by feature. Other Hypixel SkyBlock mods found in your `config` folder show up on the **Unique** page, where you can search and edit their settings. Want another mod compared? Click **Request** next to it on the **Overview** page, or [open an issue](https://github.com/hxpeerr/skyblock-config-manager/issues/new).

An instance on a Minecraft version that isn't covered yet uses the closest version that is. A mod whose jar is missing from the `mods` folder, or turned off there, isn't compared, and **Resolve conflicts** leaves its settings alone.

## Where the app keeps its files

The app saves its own files next to its program file. On a Mac, that is inside `SkyblockConfigManager.app`. Their names start with `skyblock_config_manager`: the settings (with your picks), a log of what was applied when the game started, a list of the settings the app has seen, and copies of the mod list and setting descriptions.

If the app can't write to its own folder, it uses your home folder instead, and the names start with `.skyblock_config_manager`. The file that the Java argument points at, `.skyblock_config_manager.agent.jar`, is always in your home folder.

To remove the app:

1. Turn off **Apply my picks whenever the game starts**. If you pasted the Java argument into a launcher, take it out there too.
2. Delete the app and the files named above.
3. If you like, delete the `.bak_` backup copies in your `config` folders.

Your mods' config files stay as you last saved them.

## Troubleshooting

- **Conflicts came back.** A mod update switched new features on. Click **Resolve conflicts** and **Save changes** again, or turn on [the switch](#keeping-it-fixed-after-mod-updates) that does it each time the game starts.
- **My changes were undone.** The game was probably running when you saved. Close Minecraft, click **Reload**, and resolve again.
- **"It was changed on disk after loading".** Something changed the file after the app read it, usually the game. Close Minecraft, click **Reload** on the **Overview** page, and make the change again.
- **A mod is missing from the Priorities page.** Only [supported mods](#supported-mods) are compared, and only when two or more of your mods share a feature. A mod marked "not compared" on the **Overview** page has no jar in the `mods` folder, or is turned off there.
- **The app opened the wrong folder.** Click the arrow next to the folder box on the **Overview** page and choose the right instance, or click **Browse…** and choose its `config` folder.
- **The setting names look wrong.** Check the Minecraft version at the bottom of the sidebar. It should match the instance.
- **The game doesn't start after I moved or deleted the app.** The launcher still tries to run the app from its old place. Open the app from its new place and click **Use this copy**, or remove the pre-launch command or the Java argument in your launcher.
- **Something went wrong after saving.** Click **Restore…** on the **Overview** page and choose the save to go back to.

Still stuck? [Open an issue](https://github.com/hxpeerr/skyblock-config-manager/issues/new) and include the lines from **Activity** on the **Overview** page.

## For contributors

- **Request a mod or report a wrong setting:** [open an issue](https://github.com/hxpeerr/skyblock-config-manager/issues/new).
- **The mod list** is [features.jsonc](features.jsonc). It names each mod's config files and maps the settings that do the same thing in different mods to one feature. [descriptions.json](descriptions.json) holds the hover texts. A `features.jsonc` placed next to the app is used instead of the built-in list, which is handy for trying a change.
- **The mod check** in [tools/modcheck](tools/modcheck) reads every supported mod's source once a day and opens an issue when settings were added, renamed or removed. Run it yourself with `python tools/modcheck/check.py`.
- **The app** is in [rust](rust) and needs Rust 1.95 or newer. From that folder, `cargo build --release` builds it, `cargo test --no-default-features` runs the tests, and `cargo clippy --all-targets -- -D warnings` must pass. On Linux, install `libx11-dev`, `libxkbcommon-dev` and `libwayland-dev` first.
- **The Java argument** runs [agent/scm/Agent.java](agent/scm/Agent.java). Its compiled class is committed in `rust/assets/agent`, and the release workflow checks that the two match.
- **Without a window:** `SkyblockConfigManager --apply "<config folder>"` sets every conflicting setting to your pick and prints what it changed. `--version` prints the version.

## Disclaimer

This tool only reads and edits config files that are already on your computer.

Skyblock Config Manager is an independent project and is not affiliated with, approved by, or endorsed by Hypixel, Mojang, Microsoft, or any of the supported mod authors. "Minecraft" is a trademark of Mojang Synergies AB.
