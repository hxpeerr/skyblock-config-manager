# About

Desktop app that turns off duplicate features across your Hypixel Skyblock mods.

Runs on Windows, Linux, and macOS, including Apple silicon.

[**Latest release**](https://github.com/hxpeerr/skyblock-config-manager/releases/latest) — everything stays on your computer, and your original config files are backed up first.

Includes the [desktop app](rust) for managing shared and unique mod settings, a [feature list](features.jsonc) that maps duplicate settings across mods, and [check scripts](tools/modcheck) that watch for added or renamed settings. No in-game mods or extra launcher plugins needed.

[**Download**](#download), [How to use](#how-to-use), [Supported mods](#supported-mods), [Request a mod](https://github.com/hxpeerr/skyblock-config-manager/issues/new)

## Status

[![Release](https://img.shields.io/github/v/release/hxpeerr/skyblock-config-manager?label=release)](https://github.com/hxpeerr/skyblock-config-manager/releases/latest) [![Supported mods](https://img.shields.io/badge/supported%20mods-37-2f62e8)](#supported-mods) [![Minecraft versions](https://img.shields.io/badge/Minecraft-1.21.5%20--%2026.4-2f62e8)](#supported-mods)

<sub>* Supported mods: mods whose shared features are compared directly (listed in [features.jsonc](features.jsonc)). Other Hypixel SkyBlock mods found in your `config` folder still show up in the **Unique** tab so you can search and edit their settings, even though they aren’t compared with other mods.</sub>

Before changing any file, the app saves a backup of the original. Debug settings are locked so they can’t be changed by accident, and if a file has comments that won’t be kept, the app warns you before saving.

The app checks Modrinth and CurseForge for newer Fabric builds of the mods in your `mods` folder, downloads updates to the [feature list](features.jsonc) and [setting descriptions](descriptions.json) on its own so newly added mods and renamed settings work without a new release, and updates itself from the **App updates** tab.

## Download

Get the files for your system from the [latest release](https://github.com/hxpeerr/skyblock-config-manager/releases/latest):

- **Windows:** `SkyblockConfigManager.exe`, or `SkyblockConfigManager.zip` if your browser blocks `.exe` files. If “Windows protected your PC” pops up, click **More info**, then **Run anyway**.
- **macOS:** `SkyblockConfigManager-macOS.zip`. Unzip it and open `SkyblockConfigManager.app`. If macOS blocks it, open **System Settings → Privacy & Security** and click **Open Anyway**.
- **Linux:** `SkyblockConfigManager-Linux.zip`. Unzip it and run `./SkyblockConfigManager`.

## How to use

1. Close Minecraft so running mods don’t overwrite your changes.
2. Open the app. It finds your Minecraft `config` folder on its own; otherwise, click `Browse…` to pick it.
3. On the **Priorities** tab, pick the mod you want to keep for each area. You can also change any single feature to use a different mod, turn it **Off in every mod**, or **Leave as is**.
4. Click **Resolve conflicts**, then **Save changes** (`Ctrl+S` / `Cmd+S`).

You can also search, filter, and edit any setting in the **Shared** and **Unique** tabs, or pick your Minecraft version at the bottom of the sidebar so setting names and mod update checks match your game. The **Dark mode** switch below it changes the app's look.

Hover over a setting to see what it does, in the mod's own words. **Undo** and **Redo** step through your edits, **Restore…** on the **Overview** tab puts back the files from an earlier save, and **Export…** and **Import…** on the **Priorities** tab move your picks to another computer.

Turn on **Apply my picks whenever the game starts** on the **Overview** tab, and your picks are applied before every launch without opening the app. In Prism Launcher, PolyMC and MultiMC the switch sets this up for the instance by itself. With any other launcher (CurseForge, the Minecraft Launcher, Modrinth App, ATLauncher and others), the app shows one Java argument to paste into the launcher's Java arguments once.

## Supported mods

Works with **37 Fabric mods** for Minecraft **1.21.5 to 26.4**:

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

Want another mod supported? [Open an issue](https://github.com/hxpeerr/skyblock-config-manager/issues/new).

## Disclaimer

This tool only reads and edits local config files already on your computer.

Skyblock Config Manager is an independent project and is not affiliated with, approved by, or endorsed by Hypixel, Mojang, Microsoft, or any of the supported mod authors. “Minecraft” is a trademark of Mojang Synergies AB.
