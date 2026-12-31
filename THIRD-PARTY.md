# Third-party code and components

## ares

The emulation cores (`crates/cpu-*`, `crates/sys-*`, `crates/snd-*`) are partly adapted to Rust from [ares](https://ares-emu.net). Its licence notice:

```
ares

Copyright (c) 2004-2025 ares team, Near et al

Permission to use, copy, modify, and/or distribute this software for any
purpose with or without fee is hereby granted, provided that the above
copyright notice and this permission notice appear in all copies.

THE SOFTWARE IS PROVIDED "AS IS" AND THE AUTHOR DISCLAIMS ALL WARRANTIES
WITH REGARD TO THIS SOFTWARE INCLUDING ALL IMPLIED WARRANTIES OF
MERCHANTABILITY AND FITNESS. IN NO EVENT SHALL THE AUTHOR BE LIABLE FOR
ANY SPECIAL, DIRECT, INDIRECT, OR CONSEQUENTIAL DAMAGES OR ANY DAMAGES
WHATSOEVER RESULTING FROM LOSS OF USE, DATA OR PROFITS, WHETHER IN AN
ACTION OF CONTRACT, NEGLIGENCE OR OTHER TORTIOUS ACTION, ARISING OUT OF
OR IN CONNECTION WITH THE USE OR PERFORMANCE OF THIS SOFTWARE.

```

## parallel-rdp

The Nintendo 64 picture chip (`crates/sys-n64/src/rdp.rs`, `pixel.rs`) follows the behaviour of ares and of
[parallel-rdp](https://github.com/Themaister/parallel-rdp). Its licence notice:

```
Copyright (c) 2020 Themaister

Permission is hereby granted, free of charge, to any person obtaining
a copy of this software and associated documentation files (the
"Software"), to deal in the Software without restriction, including
without limitation the rights to use, copy, modify, merge, publish,
distribute, sublicense, and/or sell copies of the Software, and to
permit persons to whom the Software is furnished to do so, subject to
the following conditions:

The above copyright notice and this permission notice shall be
included in all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND,
EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF
MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT.
IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY
CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT,
TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE
SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.
```

## Super Nintendo chip programs

They belong to their makers and are not in this repository: `crates/sys-snes/src/firmware/README.md` lists the ones to provide.

## Fonts

- Nunito and Outfit: SIL Open Font License 1.1
- Phosphor (icons): MIT

The full texts are in `crates/app/assets/`.

## Documentation

Where the companion finds its data comes from disassembly projects (pret, zladx, oracles-disasm).

## Cheat codes

`crates/app/assets/codes/` contains the codes of [libretro-database](https://github.com/libretro/libretro-database)
(`cht` folder, contributors of the libretro project), under the Creative Commons Attribution-ShareAlike 4.0 licence (CC BY-SA 4.0).
Changes: grouped by console, without those MultiEmuRust cannot read. These files keep that licence.

## Achievements

`vendor/rcheevos` is the official [RetroAchievements](https://github.com/RetroAchievements/rcheevos) library, under the MIT licence,
copyright 2018 RetroAchievements.org. The text is in that folder.

## Rust libraries

`cargo tree -f "{p} {l}"` lists the dependencies and their licences.
Of note: [librashader](https://github.com/SnowflakePowered/librashader), which runs the shaders, is under MPL-2.0 or GPL-3.0, at your choice.
A modified copy is in `vendor/`.

## Turnip driver

`dist/turnip/libvulkan_freedreno.so` is not in this repository. It is [TurnipZ 0.5.0](https://github.com/AlexSanz0902/turnip-sd865-z),
a build of Turnip ([Mesa](https://www.mesa3d.org)) for Adreno chips, under the MIT licence, copyright 2026 Charlie Sánz and the Mesa authors.
When it is there, with its `LICENSE`, `android/build.sh` puts it in the app.

## libretro shaders

The `shaders/` folder is not in this repository. It comes from [slang-shaders](https://github.com/libretro/slang-shaders), where each shader has
its own licence (often GPL). Check them before redistributing.
