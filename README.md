# NVForever

This is Reilley64's personal fork of [NVForever](https://github.com/LootJunkieAzza/NVForever),
an open-source engine for *Fallout: New Vegas*. I use it to play on Linux with a controller.
You need your own copy of the game. This repository contains no game data.

## What's different in this fork

[Build this fork from source](#building-from-source) to use these changes. The
[official releases](https://github.com/LootJunkieAzza/NVForever/releases) come from
the upstream project.

- Install B42 Optics separately and turn on **B42-Style Scopes** under **Tweaks**.
  The engine reads the mod's files without running its scripts. Only the lens zooms.
  **B42 Clear Scope** keeps the lens visible as you move.
- Steam Input gyro and the right stick work together without switching the button
  prompts to keyboard and mouse.
- The lockpicking menu uses the original stick layout. You can use the left stick to
  select limbs in V.A.T.S. and on the Pip-Boy's CND page. In quantity menus, the
  bumpers change the count by ten and X confirms the full stack.
- On Linux, the renderer can use FSR 4 through [fsr4up-vk](https://github.com/auz466/fsr4up-vk).
- The level-up screen shows permanent skill values without bonuses from gear or chems.
  You can turn on the *Fallout 3* repair cap or turn off depth of field.
- Silent Running affects sneak detection. Radio volume and filtered voices follow the
  original Windows game.

### Character menus

The fork implements the menu features from [Wombat's UI Improvements](https://www.nexusmods.com/newvegas/mods/96240)
without requiring the mod. Attribute and skill descriptions show the stats they change.
The level-up list shows how much each skill gained, including the multiplier for tagged skills.

In **Stats > Perks**, press X on a controller or P on a keyboard to switch between
your perks and the perk browser. You can preview perks without spending a point.
Tilt the right stick up or down to scroll a perk description. In the browser or
level-up picker, click the right stick, right-click a perk or press T to tag it
with an asterisk. Repeat to remove the tag.

A bar beside a perk in the picker means it just became available. Perks whose level
you just reached but whose stats you lack appear brighter than other locked perks.
A requirement such as `Repair 40/45` shows your value first. For perks that select
specific weapons, the description lists matching names from your load order.

## Clean-room policy

The upstream project follows [clean-room rules](CONTRIBUTING.md#clean-room-rules).
This fork does not. Some patches use findings from decompiled game code to match
the original game's lockpicking and sneak detection. Keep those patches and findings
out of upstream issues and pull requests.

Neither project has any affiliation with Bethesda Softworks, ZeniMax Media, Microsoft
or Obsidian Entertainment. [LEGAL.md](LEGAL.md) describes the upstream project.

## Getting started with the upstream release

1. Install *Fallout: New Vegas*. The expansions are optional.
2. Download an [official upstream release](https://github.com/LootJunkieAzza/NVForever/releases)
   and unpack it **outside** the game folder.
3. Run `nvforever.exe` on Windows or `./nvforever.sh` on Linux. Select your game folder
   when the launcher asks.

Windows SmartScreen may warn about an unknown publisher on the first launch of an
unsigned build. Use `Get-FileHash` in PowerShell to compare the archive's checksum
with `SHA256SUMS.txt` on the same release page before you run it.

NVForever keeps your settings, saves and logs outside the game folder. On Windows it
uses `Documents\My Games\NVForever`. On Linux it uses `~/.local/share/nvforever`.
To change the location, open the launcher's Game folder page and select **Change…**
under **Home folder**. You can copy your settings, load order, saves and mods or start
with an empty folder. The launcher leaves the old folder alone.

See [DLSS setup](docs/dlss.md) for NVIDIA RTX cards on Windows and
[launcher themes](docs/launcher-themes.md) for colours and built-in themes.

## Mods

### Mod Organizer 2

Open the menu beside **Run**, choose **Edit…** and add `nvforever.exe` to the list of
executables. Start it through Mod Organizer 2. NVForever uses the game folder, enabled
plugins and load order from that instance. It skips the launcher's own mods folder.
The `--mo2` option reads the instance without changing it.
See [Mod Organizer 2 setup](docs/mod-organizer-2.md).

### Manual installation

Put the mod in the game's `Data` folder. In `plugins.txt` in your NVForever home folder,
add a `*` before the plugin name to enable it. The lines set the load order. NVForever
keeps its own plugin list and still reads archives and loose files in `Data`.

### Launcher

The launcher's Mods page manages the `mods` directory in your NVForever home folder.
Set `NVFOREVER_HOME` to use a different home folder.

1. Drop a folder or an archive onto the Mods page. If the installer needs you to choose
   options, it opens a separate window.
2. For an archive, **Quick Install** opens. Choose **OK** to install it as is, or
   **Manual** to select the folder that becomes `<data>`. The launcher copies nothing
   until you choose **OK**. You can stop the installation with **Stop**. The rest of
   the Mods page and **Play** are unavailable until it finishes.
3. Drag mod folders into order. The bottom checked folder wins a file conflict.
   **Conflicts** marks the winning copy in green and the other copies in red.
   Right-click a row to add a separator. Double-click a separator to rename it.
4. Enable the plugins you want and drag them into load order. **Apply** saves both
   lists without copying or linking files into `Data`. If a mod folder and `Data`
   contain the same file, NVForever uses the copy in the mod folder.

The **Downloads** tab lists the archives and standalone files the launcher keeps in
`downloads`. The **Saves** tab is on the right of the Mods page. To turn loose files
in the Overwrite folder into a mod, right-click a row and choose **Make mod below**.

### Profiles

A profile stores the mod folder order and the plugin order. Give it a single folder
name, not a path.

- **Save** updates the open profile. **Add profile** or Enter saves the current lists
  under a new name. The launcher asks before replacing an existing profile.
- **Save backup** keeps a dated copy of the lists. If you lower the backup limit, the
  launcher asks before it deletes the oldest backups.
- **Load backup** restores the lists into a profile. **Load** applies a profile without
  copying mods or changing the game's `Data` folder.

The launcher saves profiles in its `profiles` folder. You can drop an older instance's
profiles folder onto the path line to load a profile without writing to that folder.

A profile folder contains these files:

- `modlist.txt` lists one mod per line in Mod Organizer 2 format. `+` enables a mod,
  `-` disables it and `-Name_separator` marks a separator. The winning mod appears
  first in the file and last on the page.
- `locks.txt` lists one locked mod per line. Mod Organizer 2 has no lock mark.
- `plugins.txt` lists enabled plugins with a `*` before each name.
- `loadorder.txt` lists all plugins in load order.
- `note.txt` stores the profile note.
- `archives.txt` lists one archive name per line.

### Script extenders

NVForever implements script functions from xNVSE, JIP LN, JohnnyGuitar and several
other script extenders. It never loads their `.dll` files. A mod that needs a native
engine patch or a function NVForever lacks may not work.

## Building from source

Install [Rust](https://rustup.rs) and Python 3.11 or later.

On Apple Silicon, use a native Rust toolchain and Xcode Command Line Tools. The command
below builds the macOS executable; it uses Metal and reads the same `Data` directory as
the Windows version. You don't need to run `FalloutNV.exe`. Settings, saves and logs on
macOS go in `~/Library/Application Support/NVForever`.

```bash
cd engine
cargo run --release --bin nvforever -- --data "<path to Fallout New Vegas>/Data"
```

Build the launcher separately. Run this command in the repository root:

```bash
cargo build --release --locked -p nvf-launcher
```

The launcher is in `target/release`. Its name is `nvforever-launcher.exe` on Windows
and `nvforever-launcher` on Linux and macOS.

Android builds are experimental. See the [Android build instructions](docs/android.md).
The [development guide](docs/development.md) covers tests, options and tools.

## Bug reports

If you find a bug in this fork, first try to reproduce it in an unmodified
upstream release. Only report it [upstream](https://github.com/LootJunkieAzza/NVForever/issues/new/choose)
if it happens there too. NVForever writes crash reports to `logs` in its home folder.
Never attach game files.

## Upstream project

The NVForever team tracks its work in the [project status](docs/status.md) and
[open issues](https://github.com/LootJunkieAzza/NVForever/issues). Read the
[contribution rules](CONTRIBUTING.md) before sending a pull request upstream.

You can join the [upstream Discord](https://discord.gg/ECAY3KHFq) for questions and
playtesting or [support LootJunkieAzza on Ko-fi](https://ko-fi.com/lootjunkieazza).
NVForever is free. Donations do not buy access to the game or extra functionality.

## Licence

NVForever uses the [GNU General Public License](LICENSE), version 3 or later.
See the [upstream licence notes](LEGAL.md#licence).
