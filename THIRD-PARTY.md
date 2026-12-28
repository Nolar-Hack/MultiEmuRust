# Code et composants tiers

## ares

Les cœurs d'émulation (`crates/cpu-*`, `crates/sys-*`, `crates/snd-*`) sont en partie adaptés
en Rust à partir d'[ares](https://ares-emu.net). Son avis de licence :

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

## Bibliothèques Rust

Les dépendances et leurs licences sont listées par `cargo tree -f "{p} {l}"`.
À noter : [librashader](https://github.com/SnowflakePowered/librashader), qui
exécute les shaders, est sous MPL-2.0 ou GPL-3.0 au choix.

## Shaders libretro

Le dossier `shaders/` n'est pas dans ce dépôt. Il vient de
[slang-shaders](https://github.com/libretro/slang-shaders), où chaque shader a
sa propre licence (souvent GPL). À vérifier avant de les redistribuer.
