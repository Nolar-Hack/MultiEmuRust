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

## Micrologiciels des puces Super Nintendo

`crates/sys-snes/src/firmware/` contient les programmes des puces d'extension, repris
d'ares. Ils restent la propriété de leurs fabricants : à vérifier avant toute diffusion.

## Polices

- Nunito et Outfit : SIL Open Font License 1.1
- Phosphor (icônes) : MIT

Les textes complets sont dans `crates/app/assets/`.

## Documentation

L'emplacement des données lues par le compagnon vient de projets de désassemblage
(pret, zladx, oracles-disasm).

## Codes de triche

`crates/app/assets/codes/` contient les codes de [libretro-database](https://github.com/libretro/libretro-database)
(dossier `cht`, contributeurs du projet libretro), sous licence Creative Commons Attribution - Partage dans les
mêmes conditions 4.0 (CC BY-SA 4.0). Modifications : regroupés par console, et sans ceux que MultiEmuRust ne sait pas lire.
Ces fichiers gardent cette licence.

## Bibliothèques Rust

Les dépendances et leurs licences sont listées par `cargo tree -f "{p} {l}"`.
À noter : [librashader](https://github.com/SnowflakePowered/librashader), qui
exécute les shaders, est sous MPL-2.0 ou GPL-3.0 au choix.
Une copie modifiée se trouve dans `vendor/`.

## Pilote Turnip

`dist/turnip/libvulkan_freedreno.so` n'est pas dans ce dépôt. C'est [TurnipZ 0.5.0](https://github.com/AlexSanz0902/turnip-sd865-z),
une version de Turnip ([Mesa](https://www.mesa3d.org)) pour les puces Adreno, sous licence MIT, copyright 2026 Charlie Sánz et les auteurs
de Mesa. Quand il est là, avec sa `LICENSE`, `android/build.sh` le met dans l'application.

## Shaders libretro

Le dossier `shaders/` n'est pas dans ce dépôt. Il vient de
[slang-shaders](https://github.com/libretro/slang-shaders), où chaque shader a
sa propre licence (souvent GPL). À vérifier avant de les redistribuer.
