# MultiEmuRust

One emulator, written in Rust, for a dozen classic consoles. Same menus, same saves, same screen effects and
bezels everywhere, and a **companion** on the second screen that shows the map, your inventory and your team while you play.

Made for dual-screen Android handhelds, and it also runs on any Android device and on Windows.

![Home screen](docs/images/home.png)

### Zelda: the whole island on the second screen

| The game | The map, drawn room by room as you explore |
|---|---|
| ![Zelda](docs/images/zelda.png) | ![Map of the whole island](docs/images/zelda-companion.png) |

| Your equipment, and its next upgrade | Everything left to find |
|---|---|
| ![Equipment](docs/images/zelda-equipment.png) | ![Chests left to find](docs/images/zelda-to-find.png) |

### Pokémon: map, team, bag and Pokédex

| Town map | Region | Team |
|---|---|---|
| ![Town map](docs/images/gold-map.png) | ![Region map](docs/images/gold-region.png) | ![Team](docs/images/gold-team.png) |

| Inventory | Pokédex | Battle help |
|---|---|---|
| ![Inventory](docs/images/gold-inventory.png) | ![Pokédex](docs/images/gold-pokedex.png) | ![Battle help: weaknesses, moves, catch rate](docs/images/pokemon-companion.png) |

### RPGs: party, levels and equipment

| Final Fantasy III | Its party |
|---|---|
| ![Final Fantasy III](docs/images/ff3.png) | ![Party with levels and equipment](docs/images/ff3-team.png) |

| Final Fantasy IX: party and equipment | Its inventory, sorted by kind |
|---|---|
| ![Party of Final Fantasy IX](docs/images/ff9-team.png) | ![Inventory of Final Fantasy IX](docs/images/ff9-inventory.png) |

### Your adventure, remembered

Levels gained, items found, new companions, new places: the companion writes them down while you play. Come back weeks later and it
tells you what happened last time.

| Back in the game | The adventure log |
|---|---|
| ![Last time: place, level, items](docs/images/last-time.png) | ![Adventure log](docs/images/adventure-log.png) |

And one touch makes a souvenir card to share with your friends:

![Souvenir card with the game, the team and the time played](docs/images/souvenir-card.png)

### Home consoles on an old TV

The scanlines and the glow of a CRT screen, in a wooden bezel.

**Super Nintendo**

<img src="docs/images/tv-donkey-kong.jpg" width="32%" alt="Donkey Kong Country on a CRT screen">
<img src="docs/images/tv-super-metroid.jpg" width="32%" alt="Super Metroid on a CRT screen">
<img src="docs/images/tv-super-metroid-2.jpg" width="32%" alt="Super Metroid, landing on a CRT screen">
<img src="docs/images/tv-yoshi.jpg" width="32%" alt="Yoshi's Island on a CRT screen">
<img src="docs/images/tv-chrono-trigger.jpg" width="32%" alt="Chrono Trigger on a CRT screen">

**Mega Drive / Genesis**

<img src="docs/images/tv-sonic-2.jpg" width="32%" alt="Sonic 2 on a CRT screen">
<img src="docs/images/tv-streets-of-rage-2.jpg" width="32%" alt="Streets of Rage 2 on a CRT screen">
<img src="docs/images/tv-phantasy-star-4.jpg" width="32%" alt="Phantasy Star IV on a CRT screen">

**NES and Master System**

<img src="docs/images/tv-kirby.jpg" width="32%" alt="Kirby's Adventure on a CRT screen">
<img src="docs/images/tv-zelda-nes.jpg" width="32%" alt="The Legend of Zelda on a CRT screen">
<img src="docs/images/tv-alex-kidd.jpg" width="32%" alt="Alex Kidd on a CRT screen">
<img src="docs/images/tv-phantasy-star.jpg" width="32%" alt="Phantasy Star on a CRT screen">

**PlayStation**

<img src="docs/images/tv-spyro.jpg" width="32%" alt="Spyro the Dragon on a CRT screen">
<img src="docs/images/tv-klonoa.jpg" width="32%" alt="Klonoa on a CRT screen">
<img src="docs/images/tv-crash.jpg" width="32%" alt="Crash Bandicoot: Warped on a CRT screen">
<img src="docs/images/tv-castlevania.jpg" width="32%" alt="Symphony of the Night on a CRT screen">
<img src="docs/images/tv-ff7.jpg" width="32%" alt="Final Fantasy VII on a CRT screen">

**Nintendo 64**

<img src="docs/images/tv-mario-64.jpg" width="32%" alt="Super Mario 64 on a CRT screen">
<img src="docs/images/tv-mario-kart-64.jpg" width="32%" alt="Mario Kart 64 on a CRT screen">
<img src="docs/images/tv-banjo.jpg" width="32%" alt="Banjo-Kazooie on a CRT screen">
<img src="docs/images/tv-ocarina.jpg" width="32%" alt="Ocarina of Time on a CRT screen">
<img src="docs/images/tv-f-zero-x.jpg" width="32%" alt="F-Zero X on a CRT screen">

### 3D consoles, sharp

| Nintendo 64 | PlayStation |
|---|---|
| ![Ocarina of Time](docs/images/n64.png) | ![Spyro the Dragon](docs/images/psx.png) |

### Menus

| My games | Themes |
|---|---|
| ![Console tiles and game list](docs/images/games.png) | ![Themes](docs/images/themes.png) |

| Actions while playing | Picture settings while playing |
|---|---|
| ![Actions](docs/images/actions.png) | ![Picture settings](docs/images/picture.png) |

<sub>Zelda, Pokémon Gold and Final Fantasy IX are shown with saves prepared for these screenshots.</sub>

## Consoles

| Console | Status |
|---|---|
| Game Boy, Game Boy Color | playable; MBC6, Camera and TAMA5 cartridges missing |
| Game Boy Advance | playable; needs `gba_bios.bin` |
| NES, Famicom | playable |
| Famicom Disk System | playable; needs `disksys.rom` |
| Super Nintendo, Super Famicom | playable, with its extra chips; needs `ipl.rom` (64 bytes), and a few games need [their chip program](crates/sys-snes/src/firmware/README.md); ST018, cartridge clock and MSU-1 missing |
| Master System, Game Gear | playable, with FM sound, light gun and paddle |
| Mega Drive / Genesis | playable, up to 4 players; J-Cart and Pier Solar missing |
| PlayStation | playable, up to 4× sharper; needs a BIOS (`scph5501.bin` for example); `.chd` and `.cue` games, disc change while playing |
| Nintendo 64 | playable, up to 4× sharper, no BIOS; a few very heavy games slow down on a handheld |
| PSP | first version: `.iso` and `.cso` games, no BIOS; games with an encrypted program are refused |

No game and no BIOS is provided. Put your BIOS files in the `bios/` folder, or open them like a game.

## The companion

![Companion](docs/images/companion.png)

On a dual-screen device it lives on the bottom screen. On a PC it sits beside the game or in a second window.

- **Map** that draws itself while you play, in any 2D game. Enemies, items and people are marked when the game is known.
- **Game**: lives, energy, money, ammo… for hundreds of games.
- **Inventory**: weapons, items, what each one does, their next upgrade, and what is left to find. In some games, tap to equip.
- **Team and battle**: party, equipment and bag in many RPGs. In Pokémon: full Pokédex, wild Pokémon of the area, tips and battle commands by touch.
- **Moments**: return points with a picture, kept automatically. One tap takes you back.
- **Achievements**: your [RetroAchievements](https://retroachievements.org), game by game (casual mode, free account).
- **Actions**: rewind, fast-forward, cheat codes, screenshots, disc change, buttons of your own.

It reads both the American and the French or European versions of the games: the two were compared on more than a hundred titles
for Game Boy, Game Boy Color, Game Boy Advance, Super Nintendo and Nintendo 64. On PlayStation, the RPG sheets only know the American discs.

The companion never writes into the game: it presses the buttons, and lets go as soon as you touch them.

## Features

- Save states, rewind, automatic resume, automatic backups.
- Settings for all games, for one console, for one folder or for a single game.
- 12 themes; English or French (Settings › Theme › Language).
- Ready-made screen styles, RetroArch shaders (`.slangp`), drawn bezels or your own (PNG or RetroArch `.cfg`).
- Cheat codes: Game Genie, Action Replay, GameShark, with a built-in list.
- IPS, UPS and BPS translations and patches, applied without touching your file.
- Box art from libretro (only game titles are sent). The app also reads a small file on GitHub to know whether a newer build is out (this can be turned off). Nothing else goes on the network unless you sign in to RetroAchievements.
- Works with the Cocoon and Daijishō frontends.

## Get it

Download `multiemurust.apk` (Android) or `multiemurust.exe` (Windows) from the [Releases](../../releases) page. "Latest build" is remade
at every change.

The app tells you when a newer build is out. On Android it can download and install it for you, once you accept; on Windows it opens this page.
You can check at any time in the menu, Tools tab, or turn the reminder off in the home screen settings.

These downloads do not contain the shader collection or the Turnip driver. If Android refuses an update of a very old build, uninstall it first.
Uninstalling erases the saves kept in the app's folder.

## Playing

The Back button (or Esc) opens the menu. In game lists, a long press (or X) opens a game's options, and L2 / R2 jump from letter to letter.

In the settings, choose first **for what**, on the left: all games, one console or a single game. Then **what**, in the tabs. Anything you do not
touch follows the shared settings.

Multi-disc games are grouped into one: name the files `Game (Disc 1).chd`, `Game (Disc 2).chd`. When the game asks, open
the menu or the Actions tab and choose "Change disc".

## Command line

    multiemurust game.gb
    multiemurust --system gbc --fullscreen --shader.preset=crt/crt-royale.slangp game.zip
    multiemurust --profile Living --state auto game.sms

Every setting is also an option, as `--key=value`. `--list-settings sms` lists them. `--help` shows the rest.

| Option | Effect |
|---|---|
| `--profile NAME` | use a saved profile |
| `--state N` | `0` to `9`, `auto` (where you left off), `last` (most recent point), `none` (from the start) |
| `--shader FILE` or `none` | shader |
| `--bezel` | `auto`, `none`, `console`, `wood`, `dark`, `light`, or a file |
| `--companion` | `auto`, `side`, `window`, `off` |
| `--swap true` | game at the bottom, companion at the top |
| `--tab` | `game`, `map`, `team`, `battle`, `bag`, `dex`, `actions`, `image`, `moments`, `cheevos` |
| `--menu true` | open the menu first |
| `--style NAME` | ready-made picture: `net`, `grand`, `pixels`, `tele`, `antenne`, `arcade`, `poche`, `dessin` |
| `--cheat "CODE;CODE"` | cheat codes for this session |
| `--patch FILE` | apply an IPS, UPS or BPS patch |
| `--set "key=value;key=value"` | several settings in one field |

### From an Android frontend

Start `org.multirust.app/.MainActivity` with the game as the intent's address or in the `rom` extra. The options above become extras,
without the dashes: `profile`, `state`, `set`, or directly `gb.palette`. A misspelt option never stops the game from starting.

    adb shell am start -n org.multirust.app/.MainActivity --es rom /path/game.gb --es gb.palette pocket

The menu's Cocoon page creates the ready-made files, one per console; the `frontends/` folder contains the same. In Cocoon: Settings › Library & data ›
Platforms › Custom players, then Select to import.

## Folders

With a `portable.txt` file next to the program, everything stays in that folder; otherwise data goes to the user's folder. On Android:
`Android/data/org.multirust.app/files`, which uninstalling erases.

- `config.toml`: settings for all games; `systems/`, `folders/` and `games/` override them
- `saves/`, `states/`: game saves and save states
- `profiles/`, `cheats/`, `maps/`, `temps/`: profiles, cheat codes, drawn maps, play time
- `shaders/`: contents of [slang-shaders](https://github.com/libretro/slang-shaders)
- `bezels/<console>.png` or `bezels/<console>/<game>.png`: bezel with a transparent hole
- `crash.txt`: details of the last crash, to attach to a bug report

## Building

    cargo build --release --target x86_64-pc-windows-gnu -p multiemurust   # from Linux, with MinGW
    cargo test --workspace --exclude multiemurust --exclude multiemurust-android
    android/build.sh      # APK; needs JAVA_HOME and ANDROID_HOME, with the NDK

`crates/gallery` holds the test benches: it plays every game of a folder, checks that a core still gives the same picture, sound and memory,
and that what the companion shows is true.

| Folder | Contents |
|---|---|
| `crates/emu-core` | what the consoles share |
| `crates/cpu-*`, `crates/sys-*`, `crates/snd-*` | processors, consoles and sound chips, with no access to the system |
| `crates/companion` | the second screen's knowledge of the games |
| `crates/cheevos` | RetroAchievements |
| `crates/app` | window, menus, video, sound, controllers |
| `crates/android`, `android/` | Android shell |

The code and its comments are written in French. The interface is translated when it is drawn, from
[`crates/app/assets/en.txt`](crates/app/assets/en.txt): one line per text, easy to correct.

## How the emulators were made

No ready-made emulator is hidden inside: every console is Rust code in this repository, and all of them share the same menus, saves and screens.

| Console | Where its emulator comes from |
|---|---|
| Game Boy, Color, Advance, NES, Super Nintendo, Master System, Game Gear, Mega Drive | rewritten in Rust from [ares](https://ares-emu.net), an open-source C++ emulator known for its accuracy |
| PlayStation | from ares and the public documentation of the console |
| Nintendo 64 | from ares, [parallel-rdp](https://github.com/Themaister/parallel-rdp) for the picture chip, and the public documentation |
| PSP | written from the public documentation. Sony's system is redone from scratch, so no system file is needed |

What was added on top:

- **Speed.** On Android, PlayStation, Nintendo 64 and PSP games are translated on the fly into the device's own instructions (ARM 64-bit), with the
  timing kept.
- **Sharper 3D.** These three consoles can draw with the graphics chip, up to 4× the original size.
- **The companion.** It reads the game's memory while you play. Where to look comes from disassembly projects, cheat code lists and automatic
  play-throughs that compare the memory with the screen. Games it does not know still get a map and what it can find by itself.
- **Checks.** A test bench plays whole folders of games by itself and compares picture, sound and memory from one version to the next.

**Written with an AI.** The code was written with Claude (Anthropic), directed and tested on a real handheld by the author of the project.

## Credits

Emulation is largely adapted from [ares](https://ares-emu.net). Achievements use [rcheevos](https://github.com/RetroAchievements/rcheevos), shaders use
[librashader](https://github.com/SnowflakePowered/librashader), cheat codes come from [libretro-database](https://github.com/libretro/libretro-database).
Full list and licences: [THIRD-PARTY.md](THIRD-PARTY.md).

## Licence

MultiEmuRust is under the [MIT licence](LICENSE): use it, change it, share it, and keep the notice. Parts taken from other projects keep their own licence.

Game names and pictures belong to their owners. This project is not affiliated with any console maker.
