# MultiEmuRust

Émulateur multi-consoles en Rust, à base commune : mêmes réglages, sauvegardes,
shaders et bordures pour toutes les consoles.

| Console | État |
|---|---|
| Game Boy, Game Boy Color | jouable ; manquent les cartouches MBC6, Camera et TAMA5 |
| Game Boy Advance | jouable ; demande `gba_bios.bin` |
| NES, Famicom | jouable |
| Famicom Disk System | jouable ; demande `disksys.rom` |
| Super Nintendo, Super Famicom | jouable, puces d'extension comprises ; manquent ST018, l'horloge de cartouche et MSU-1 |
| Master System, Game Gear | jouable, avec son FM, pistolet et molette |
| Mega Drive | jouable, jusqu'à 4 joueurs (Team Player et 4 Way Play branchées selon le jeu) ; puce SVP de Virtua Racing comprise ; manquent la J-Cart et la cartouche de Pier Solar |
| PlayStation | jouable, image 1 à 4 fois plus fine ; demande un bios (`scph5501.bin` par exemple) ; jeux en `.chd` ou `.cue`, changement de disque en jeu |
| PSP | première version : jeux en `.iso` ou `.cso`, aucun bios demandé ; films et musiques compris ; les jeux au programme protégé sont refusés |
| Nintendo 64 | jouable, image 1 à 4 fois plus fine, sans bios ; quelques jeux très lourds ralentissent sur une console de poche |

Ni jeu ni bios ne sont fournis. Les bios se placent dans `bios/`, ou s'ouvrent comme un jeu. Pour la Super Nintendo, les programmes
des puces d'origine sont à poser avant de compiler : voir [`crates/sys-snes/src/firmware`](crates/sys-snes/src/firmware/LISEZMOI.md).

## Menus

Tout se fait à la manette comme au doigt. Dans les listes de jeux, un appui long (ou X) ouvre les options d'un jeu,
et L2 / R2 sautent d'une lettre à l'autre. Dans les menus, l'écran ne se redessine que si quelque chose change,
et Android peut le mettre en veille : la batterie dure plus longtemps.

Dans les réglages, on choisit d'abord **pour qui**, à gauche : tous les jeux (les réglages communs), une console, ou un
seul jeu. Puis **quoi**, dans les onglets : Favoris, Image, Son, Boutons, Partie, Compagnon, Console. Ce qu'on ne
touche pas suit les réglages communs ; ce qui est à part porte une flèche, à toucher pour suivre de nouveau. Une console peut
reprendre d'un coup les réglages d'une autre. L1 / R1 changent d'onglet, L2 / R2 changent « pour qui ».
Y, ou un appui long, met un réglage dans « Favoris » ; « Aide et application » répond aux questions simples, et change l'ordre des onglets et celui des
blocs de l'accueil, ou en cache. Ces choix sont dans `a-ma-facon.txt`.

## Bordures

Autour du jeu, MultiEmuRust dessine la console d'origine en gros plan : coque, boutons, nom et voyant, avec un cadre qui
reflète l'image. Chaque console a la sienne. Ces dessins sont faits par le programme, sans image ni logo d'origine.
La couleur de la coque se choisit, et les jeux japonais de NES et de Super Nintendo ont leur Famicom et leur Super Famicom.
« Manette dessinée » enlève la croix et les boutons de ce dessin.
Une bordure en image, ou venue de RetroArch, reste possible.

Les boutons tactiles, eux, ne s'affichent que sur un appareil sans vrais boutons ni manette branchée.

## PlayStation, Nintendo 64 et PSP

Sur PlayStation, Nintendo 64 et PSP, la page « Image » des réglages et le compagnon pendant le jeu proposent la **résolution de l'image** : d'origine, 2, 3 ou
4 fois plus fine, ou « Automatique », qui prend la plus belle image sans ralentir le jeu. On y trouve aussi :

- PlayStation et Nintendo 64 : enlever les bandes noires autour de l'image ;
- PlayStation : formes stables, sols et murs droits, dégradés lisses, surfaces adoucies, image élargie ;
- Nintendo 64 : surfaces d'origine, plus douces ou en carrés nets, puissance de la console, mémoire en plus,
  accessoire au dos de la manette, rôle de la croix, force du stick.

## Second écran

Sur une console à deux écrans, le compagnon occupe celui du bas : carte qui se dessine
en jouant, actions rapides, réglages d'image. Pour des centaines de jeux il lit aussi les vies,
l'énergie, l'argent ou les munitions ; Zelda, Metroid et d'autres grands classiques ont leur propre
fiche. Sur PlayStation, Final Fantasy VII, VIII et IX, Breath of Fire IV,
Legend of Legaia et Xenogears (versions américaines) montrent l'équipe et, sauf le dernier, l'équipement et le sac. Sur Nintendo 64, les deux Zelda ont leur
fiche : cœurs, rubis, objets, masques, mélodies, médaillons. Les Pokémon de Game Boy, Game Boy Color et
Game Boy Advance ont en plus leur carte complète, l'équipe, le sac et les commandes de combat.
Les valeurs affichées ont été comparées à l'image dans les jeux de la collection de test ; il peut en rester de fausses.
La carte garde les lieux visités et accepte des repères (trésor, porte fermée, danger…).

- **Jeu** : petite carte centrée sur le héros, relevés, objets et touches à composer soi-même
  (un ou plusieurs boutons, gardés enfoncés ou en rafale), pour tous les jeux.
- **Inventaire** : objets, objets clés, capsules et leur attaque, badges, équipement, réserves ; toucher un objet Pokémon donne sa description, un bouton montre ce qui reste à trouver.
- **Page Jeu** : carte, derniers moments, valeurs qui s'allument quand elles changent, bouton ∞ sur celles qu'un code connu peut rendre illimitées, couleurs et son du jeu en fond.
- **Suggestions** : la bonne action au bon moment, d'un doigt : revenir juste avant une vie perdue, garder la partie quand l'énergie est basse, record tout proche.
- **Ma partie** : noté tout seul dans tous les jeux : temps, lieux vus, et selon le jeu vies perdues et meilleur score.
- **Moments** : dans tous les jeux, points de retour en images gardés tout seuls (nouveau lieu, toutes les deux minutes, avant une vie perdue) ; un doigt y ramène.
- **Style de carte** : lumineux, parchemin ou simple ; les endroits découverts s'allument.
- **Carte de région** (Pokémon) : Kanto, Johto, Hoenn et les îles Sevii d'un doigt, sans ouvrir de menu ; toucher un lieu donne son nom.
- **Pokémon** : Pokédex complet (capturés, vus, manquants, où les trouver, évolutions), espèces
  sauvages du lieu, attaques, changement de Pokémon et objets au doigt. Toucher la carte y fait marcher.
  Versions américaines et françaises, de Rouge et Bleu à Émeraude.
  Rubis et Saphir : les boutons Objet et Changer ouvrent le menu du jeu sans y choisir.
- **Super Metroid, Zelda (Super Nintendo) et Link's Awakening** : armes et objets se prennent en main d'un doigt.

Le compagnon n'écrit jamais dans le jeu : il appuie sur la manette, et la rend dès qu'on y touche.

Sur PC, il s'affiche à côté du jeu ou dans une seconde fenêtre.

## Lancer

    multiemurust jeu.gb
    multiemurust --system gbc --fullscreen --shader.preset=crt/crt-royale.slangp jeu.zip
    multiemurust --profile Salon --state auto jeu.sms

Tout réglage du menu est aussi une option de lancement, sous la forme
`--clé=valeur`. `--list-settings sms` les donne tous, avec les valeurs possibles.
Échap (ou le bouton central de la manette) ouvre le menu. On peut aussi déposer
un jeu sur la fenêtre.

Les touches sont repérées par leur position sur un clavier QWERTY : sur un
clavier AZERTY, « KeyZ » est la touche W.

Sans jeu, l'accueil montre les derniers avec leur dernière image : reprendre, ou repartir
du début (la partie quittée est alors gardée dans les moments). Le second écran montre
les moments du jeu choisi ; en toucher un relance le jeu à cet instant.

## Depuis un frontend

Un **profil** est un ensemble complet de réglages, enregistré depuis la page
« Profils » du menu, qui montre aussi la commande de lancement du jeu en cours.
Du moins au plus prioritaire : tous les jeux, console (et son dossier de jeux), jeu, profil, options de lancement.

| Option | Effet |
|---|---|
| `--profile NOM` | applique un profil |
| `--state N` | `0` à `9`, `auto` (partie quittée), `last` (le point le plus récent), `none` (depuis le début) |
| `--shader FICHIER` ou `none` | shader |
| `--bezel` | `auto`, `none`, `console`, `wood`, `dark`, `light`, ou un fichier |
| `--companion` | `auto`, `side`, `window`, `off` |
| `--swap true` | le jeu en bas, le compagnon en haut |
| `--tab` | onglet du compagnon : `game`, `map`, `team`, `battle`, `bag`, `dex`, `actions`, `image`, `moments` |
| `--menu true` | ouvre le menu d'abord |
| `--resume`, `--rewind`, `--moments`, `--mute`, `--fps`, `--fullscreen` | `true` ou `false` |
| `--volume`, `--speed`, `--scale`, `--aspect`, `--touch`, `--runahead`, `--bios`, `--saves`, `--states` | voir `--list-options` |
| `--clé=valeur` | change un réglage pour cette partie |
| `--cheat "CODE;CODE"` | codes de triche pour cette partie |
| `--style NOM` | image toute prête : `net`, `grand`, `pixels`, `tele`, `antenne`, `arcade`, `poche`, `dessin` |
| `--patch FICHIER` | applique une traduction ou une modification IPS, UPS ou BPS |
| `--set "clé=valeur;clé=valeur"` | plusieurs réglages en un seul champ |

### Sur Android

`dist/multiemurust.apk` s'installe comme toute application. Un frontend ouvre
`org.multirust.app/.MainActivity`, avec le jeu en adresse de l'intent ou dans
l'extra `rom`. Les options ci-dessus deviennent des extras, sans les tirets :
`profile`, `state`, `set`, ou directement `gb.palette`.

Une option mal écrite ou un profil effacé n'empêche jamais le jeu de se lancer : un message
le signale. Une espace dans une valeur s'écrit `%20`. La console peut porter le nom que lui
donne le frontend (`genesis`, `megadrive`, `sfc`, `gamegear`…).

La page « Cocoon » de l'accueil crée ces fichiers dans Téléchargements/MultiEmuRust, avec une
entrée de plus par profil enregistré, et copie les options de la partie en cours.
Le dossier `frontends/` contient les mêmes, sans profil : un par console, au format de Daijishō
(`multiemurust --make-frontends DOSSIER` les refait).
Dans Cocoon : Settings → Library & data → Platforms → Custom players, puis Select
pour importer. Chaque fichier ajoute « MultiEmuRust » et ses variantes : « télévision » ou
« console de poche », « pixels parfaits », « depuis le début », « écrans échangés » ; on choisit ensuite l'une d'elles dans « Default player » de la console.

Pour une autre variante, ajouter une ligne `-e clé valeur` aux arguments de
lancement d'une entrée, par exemple `-e profile Salon` ou `-e style arcade`.

Commande équivalente, pour essayer sans frontend :

    adb shell am start -n org.multirust.app/.MainActivity --es rom /chemin/jeu.gb --es gb.palette pocket

Le bouton « retour » ouvre le menu. Les commandes à l'écran suivent
`touch.controls` (`auto`, `on`, `off`), `touch.size` et `touch.opacity`.

## Dossiers

Avec un fichier `portable.txt` à côté de l'exécutable, tout reste dans ce dossier ;
sinon les données vont dans le dossier de l'utilisateur (celui de l'ancien nom, « MultiRust », s'il existe déjà). Sur Android :
`Android/data/org.multirust.app/files`, que la désinstallation efface.

- `config.toml` : réglages pour tous les jeux ; ceux d'une console (`systems/`), d'un dossier de jeux (`folders/`) ou d'un jeu (`games/`) les remplacent
- `profiles/` : profils enregistrés
- `saves/`, `states/` : sauvegardes des jeux et états, dont `auto` (reprise au lancement) et `secours`, refait toutes les cinq minutes ; `secours-2` et `secours-3` viennent des parties précédentes
- `derniers-jeux.txt` : jeux proposés au démarrage
- `cheats/`, `maps/`, `temps/` : codes de triche, cartes dessinées et temps de jeu
- `shaders/` : contenu de [slang-shaders](https://github.com/libretro/slang-shaders)
- `plantage.txt` : détails du dernier plantage, à joindre si on signale un problème
- `bezels/<console>.png` ou `bezels/<console>/<jeu>.png` : bordure à zone transparente

## Compiler

    cargo build --release --target x86_64-pc-windows-gnu -p multiemurust   # depuis Linux, avec MinGW
    cargo test --workspace --exclude multiemurust --exclude multiemurust-android
    cargo run --release -p sys-gb --example suite -- DOSSIER_DE_TESTS dmg
    cargo run --release -p cpu-z80 --example zex -- zexall.cim
    cargo run --release -p gallery -- DOSSIER_DE_JEUX planche.png        # essaie tous les jeux d'un dossier
    EPREUVE=1 cargo run --release -p gallery -- DOSSIER_DE_JEUX planche.png   # les malmène : touches et états au hasard
    android/build.sh      # APK ; demande JAVA_HOME et ANDROID_HOME, avec le NDK

`android/usage.profdata` dit au compilateur quelles parties du code servent le plus en jeu
(un tiers plus rapide sur NES). Pour le refaire : construire `vitesse` et `foule` avec
`RUSTFLAGS=-Cprofile-generate=DOSSIER`, les lancer sur quelques jeux de chaque console,
puis `llvm-profdata merge --sparse -o android/usage.profdata DOSSIER/*.profraw`.

Outils de contrôle du compagnon, dans `crates/gallery/src/bin` : `preuve` (une valeur est-elle
affichée ?), `annonce` (ce que l'accueil promet d'un jeu est-il vrai ?), `foule` (la carte montre-t-elle le bon joueur ?) et `chercheur`, qui trouve seul
la vie, les vies et le temps d'un jeu, puis les prouve. `pistes` rejoue une partie avec et sans
chaque code de triche pour voir ce qu'il protège, et `jumeaux` rapproche les jeux presque
identiques. `trouvailles.txt` vient de ces trois-là. `empreinte` vérifie qu'un cœur modifié donne
toujours la même image, le même son et la même mémoire.
`noms.txt` dit sous quel autre titre chercher un jeu : « Shadow Warriors » en Europe, « Ninja Gaiden » dans les codes.

## Organisation

- `crates/emu-core` : ce que partagent les consoles (trait `Core`, réglages, états, son)
- `crates/cpu-*`, `crates/sys-*` : processeurs et consoles, sans accès au système ni aux fichiers
- `crates/companion` : contenu du second écran
- `crates/systems` : liste des consoles
- `crates/app` : fenêtre, menu, vidéo, son, manettes
- `crates/android`, `android/` : enveloppe Android

Une console déclare ses réglages ; le menu, la ligne de commande et la
configuration en découlent.

Voir [THIRD-PARTY.md](THIRD-PARTY.md) pour l'origine du code.
