# PZ Mod Manager

English | [Español](README.es.md)

A mod manager for Project Zomboid (Build 42) on Windows and Linux. Each profile has its own mod list, load order, and folder for saves and options, and when you play, the app launches the game with that profile. It also installs and updates ZombieBuddy so you can use Java mods.

The interface is available in English and Spanish.

![Sorting the load order: each move says why](screenshots/sort.gif)

## Download

Get the installer from [Releases](https://github.com/Ledezma28-1/pz-mod-launcher/releases/latest). The app also has a [Steam Workshop page](https://steamcommunity.com/sharedfiles/filedetails/?id=3851172125); subscribing to it adds nothing to the game.

Each installer is built by [GitHub Actions](.github/workflows/release.yml) from the tagged source in this repository, not on someone's PC. The release notes list its SHA-256, and GitHub signs a record of where it was built, which you can check with the [GitHub CLI](https://cli.github.com):

```bash
gh attestation verify PZ.Mod.Manager_<version>_x64-setup.exe --repo Ledezma28-1/pz-mod-launcher
```

**Linux:** the same release has an AppImage and a `.deb` for 64-bit Linux. Make the AppImage executable and run it, or install the `.deb` with `sudo apt install ./PZ.Mod.Manager_<version>_amd64.deb`. The app uses `curl` or `wget` for the network, and `zenity` or `kdialog` to choose files; desktops usually have them. The AppImage updates itself from the app; the `.deb` tells you about the new version and you install it the same way. Some things have not been tested on real Linux yet, and the app lists them in Settings › Version. Reports of what works or fails are welcome.

## In action

| | |
|---|---|
| ![Disabling a mod that won't load clears its conflict](screenshots/conflicts.gif) | ![Adding installed mods to a profile from the Library](screenshots/library.gif) |
| Fix a conflict from the list. | Add installed mods to a profile. |
| ![Game console errors grouped by mod](screenshots/console.gif) | |
| Read the game's errors, grouped by mod. | |

## Screenshots

| | |
|---|---|
| ![Home: profiles and this week's featured Workshop mods](screenshots/home.png) | ![Conflicts grouped by topic, with the fix for the selected one](screenshots/conflicts.png) |
| Home: your profiles and this week's featured mods | Conflicts, grouped by topic |
| ![Game console errors grouped by mod](screenshots/console.png) | ![Library of installed mods, ready to add to a profile](screenshots/library.png) |
| Game console errors, grouped by mod | Library: every installed mod, ready to add to a profile |
| ![Maps of a profile, with the cells where two of them overlap](screenshots/maps.png) | ![Saves and the copies kept of each one](screenshots/saves.png) |
| Maps of the profile and where they overlap | Saves, with the copies kept of each one |

The GIFs and screenshots use sample data.

## Features

- Isolated profiles: each one uses its own folder through `-cachedir`, so a profile's saves, options and mod list never mix with another profile's or with the game's own. When you add mods to a profile, it can add them to the profile's existing saves too.
- Load order built from the same rules the game reads (`require`, `loadModAfter`, `loadModBefore`), with automatic and manual ordering. The list can be split into named sections (fold, drag, sort one section at a time); the game still gets a plain list.
- Conflict detection: missing requirements, mods for another game version or for Build 41, incompatible mods, duplicate IDs, requirement cycles, files one mod overrides in another, Lua functions that mods overwrite in each other, and Java patches on the same methods.
- A map of each profile: the game map with every map mod on top, the cells where two map mods fill the same squares, and a preview of installed map mods before you enable them.
- ZombieBuddy: install, update and uninstall it, with a backup of whatever changes in the game folder.
- The Workshop inside the app: search mods and collections, subscribe, and add them to a profile. A mod can also bring its requirements.
- A live view of the game console, a summary of why a session failed, and a search that splits the mod list in halves to find the mod that breaks it.
- An editor for server and sandbox options, and the `Mods=`, `WorkshopItems=` and `Map=` lines ready to paste into an `.ini`.
- Sharing a profile as a `.pzprofile` file and importing it on another PC.
- A profile from a server's `.ini`: its mods, load order and maps, and the option to subscribe to the Workshop items you are missing.
- Copies of your single-player saves: when the game closes, the app copies the save you played with its mod list. Restoring a copy creates a new save and never overwrites one.
- A performance meter: choose one in a profile's settings (Lua, or Java with ZombieBuddy) and the Performance tab shows how many milliseconds each mod's Lua takes while you play, a chart of the slow frames and what caused them, and a comparison between two sessions.
- Updates: the app downloads a new version and installs it when you close it, or asks first, or only tells you (Settings › Version). After an update it shows what changed in every version you skipped.

## What it touches on your PC

The app has to do some things that an antivirus or a code review may flag. This is everything it does outside its own folders:

- Game folder: it only changes it when you install, update or uninstall ZombieBuddy from the app. Before that it saves a copy of each file with its SHA-256 so it can be restored. Installing copies `ZombieBuddy.jar` and `zbNative.dll` into it. The app does not edit `ProjectZomboid64.json` or `ProjectZomboid64.bat`: it passes `-agentlib:zbNative` on the command line of each profile that uses Java mods. When you uninstall, it also removes `-agentlib:zbNative` from those two files if ZombieBuddy's own installer put it there.
- Steam: for the Workshop it loads the `steam_api64.dll` that ships with the game and identifies itself as Project Zomboid (App ID 108600). While the Workshop screen is open, and also when you enter Home and its featured items are refreshed, Steam shows you as playing Project Zomboid. The session is closed before the game is launched.
- Steam data: it reads, without changing them, `loginusers.vdf`, `localconfig.vdf` and the avatar cache to show your name, picture and hours played. It also reads the Windows registry to find where Steam is installed.
- Its own files: profiles go in `%USERPROFILE%\PZModManager\perfiles`, and settings, caches and logs in `%APPDATA%\PZModManager`.
- On Linux: profiles go in `~/PZModManager/perfiles`, and settings and logs in `~/.config/PZModManager`. ZombieBuddy is only `ZombieBuddy.jar`, loaded with `-javaagent` instead of `-agentlib:zbNative`, and the Workshop uses the game's `natives/libsteam_api.so`. Steam is found in `~/.steam`, `~/.local/share/Steam` or its Flatpak folder, not in the registry.
- Saves: when the game closes, it reads the single-player save you played, also in the game's own `Zomboid/Saves` folder, and keeps the last five copies in `PZModManager/copias-partidas`, inside your user folder. Restoring a copy always makes a new save, and in the game's own folder it asks first. You can turn the copies off in Settings. In the saves of a profile it also changes the mod list (`mods.txt`): when you ask it to add mods to them, and when you turn the performance meter on or off.
- Local mods: uninstalling a mod that is not from the Workshop sends its folder to the Recycle Bin.
- Sharing a profile: the `.pzprofile` file is saved in your Downloads folder.
- Server passwords: when you edit a server's options, its passwords are written only to that server's `.ini`, where the game needs them. Importing a server's `.ini` reads its mods, Workshop items, maps and name, and nothing else is stored.
- Performance meter: only in a profile where you turn it on. It puts a small Lua mod, or with ZombieBuddy a Java mod that ZombieBuddy asks you to approve, in that profile's own folder and first in its mod list, and saves Java's flight recording there. Nothing goes in the game folder, and turning it off takes it out.
- Network: it talks to Steam (through the running Steam client) and loads Workshop page images from wherever they are hosted. A minute after it opens and once a day it asks this repository's releases on GitHub for a new version; it also reads them right after an update, to show what changed. Depending on Settings › Version it downloads the new installer, checks its signature against a key built into the app and installs it when you close the app; it never installs while the game is running. You can turn the check off. There is no telemetry and no server of its own.

The installer is not signed with a Windows certificate, so SmartScreen will warn that the publisher is unknown.

## Requirements

- Windows 11 (not tested on other versions), or 64-bit Linux with Steam (tested on Ubuntu under WSL; the app lists what is still untested in Settings › Version).
- Project Zomboid Build 42 installed through Steam.

## Building

You need stable [Rust](https://rustup.rs) and the Visual Studio C++ build tools. The installer also needs Node.js, for the tool that packs it, and a JDK 25 to build the Java performance meter: run `sh meter/build.sh` once before.

```bash
cd native
cargo run --release
```

`cargo run --release --features demo -- --demo` opens it with sample data, without the game. To try the Java meter without the installer, copy `meter/out/*.jar` to `native/target/release/meter/`.

To build the installer, from the repository's folder:

```bash
npm ci
sh native/tools/pack.sh
```

The installer ends up in `native/target/release/bundle/nsis/`. The Tauri command line only packs it: the app does not use Tauri or a WebView.

On Linux you also need `libfontconfig1-dev libfreetype-dev libxkbcommon-dev libxkbcommon-x11-dev` (names on Ubuntu) and, in `~/.cache/tauri`, the two AppImage tools that the [release workflow](.github/workflows/release.yml) downloads. The packages end up in `native/target/release/bundle/appimage/` and `native/target/release/bundle/deb/`.

`native/vendor` holds two modified crates of Slint 1.19.1; the changes are in `native/slint.patch`. The texts of the interface are in `native/texts`.

## Credits

ZombieBuddy is made by [zed-0xff](https://github.com/zed-0xff/ZombieBuddy). This project is not affiliated with The Indie Stone or with the author of ZombieBuddy.

If you find the app useful, you can [buy me a coffee](https://buymeacoffee.com/ledezzma).

## License

MIT, see [LICENSE](LICENSE), except:

- `native/vendor`: Slint's code, under its own licenses (in the `LICENSES` folder of each crate).
- `native/ui/icons`: icons from [Lucide](https://lucide.dev), under the ISC license ([text](native/ui/icons/LICENSE)).

<a href="https://slint.dev"><img src="https://raw.githubusercontent.com/slint-ui/slint/master/logo/MadeWithSlint-logo-whitebg.png" alt="Made with Slint" width="120"></a>
