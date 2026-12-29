//! Bibliothèque de shaders : dossiers, favoris et choix conseillés.

use super::icon;
use std::path::{Path, PathBuf};

/// Un shader conseillé : fichier, nom, description.
pub type Pick = (&'static str, &'static str, &'static str);

/// Shaders d'un même genre d'écran.
pub struct Family {
    pub group: &'static str,
    pub name: &'static str,
    pub icon: &'static str,
    /// Consoles dont c'était l'écran.
    pub systems: &'static [&'static str],
    pub list: &'static [Pick],
}

const GRID: Pick = ("handheld/lcd1x.slangp", "Grille discrète", "Trame légère, image lumineuse");

/// Grandes familles : nom, description, icône.
pub const GROUPS: &[(&str, &str, &str)] = &[
    ("Console de salon", "Télévisions, moniteurs, bornes d'arcade", icon::SCREEN),
    ("Console portable", "Game Boy, Color, Advance, Game Gear", icon::TABLET),
    ("Sans imitation", "Pixels nets ou contours lissés", icon::BRUSH),
];

pub const FAMILIES: &[Family] = &[
    Family { group: "Console de salon", name: "Télévision", icon: icon::SCREEN, systems: &["nes", "fds", "snes", "md", "sms"], list: &[
        ("crt/crt-guest-advanced-fast.slangp", "Télévision cathodique", "Lignes, masque et halo réglables"),
        ("crt/crt-easymode.slangp", "Cathodique net", "Léger, convient partout"),
        ("crt/crt-geom.slangp", "Tube bombé", "Verre arrondi, coins courbes"),
        ("crt/zfast-crt.slangp", "Cathodique rapide", "Pour les petites puces"),
        ("bezel/koko-aio/Presets-4.1/tv-slotmask-bloom-bezel.slangp", "Télévision et reflets", "Tout l'écran : le cadre reflète le jeu"),
    ] },
    Family { group: "Console de salon", name: "Câble et usure", icon: icon::BOLT, systems: &[], list: &[
        ("ntsc/ntsc-256px-composite.slangp", "Câble composite", "Couleurs qui bavent, comme à l'époque"),
        ("ntsc/ntsc-256px-svideo.slangp", "Câble S-Vidéo", "À peine adouci"),
        ("ntsc/ntsc-md-rainbows.slangp", "Arcs-en-ciel Mega Drive", "Les trames deviennent des couleurs"),
        ("vhs/vhs.slangp", "Cassette vidéo", "Bande usée"),
        ("crt/newpixie-crt.slangp", "Vieux poste fatigué", "Image qui tremble et bave"),
    ] },
    Family { group: "Console de salon", name: "Moniteur et arcade", icon: icon::PAD, systems: &[], list: &[
        ("crt/crt-lottes-fast.slangp", "Borne d'arcade", "Masque marqué, écran courbe"),
        ("crt/crt-hyllian.slangp", "Moniteur professionnel", "Lignes fines façon Trinitron"),
        ("crt/crt-royale.slangp", "CRT Royale", "Le plus détaillé, demande une bonne carte"),
        ("bezel/koko-aio/Presets-4.1/monitor-Commodore_1084S.slangp", "Moniteur Commodore", "Tout l'écran : le vrai moniteur 1084S"),
    ] },
    Family { group: "Console portable", name: "Game Boy", icon: icon::TABLET, systems: &["gb"], list: &[
        GRID,
        ("handheld/sameboy-lcd.slangp", "LCD lumineux", "Sous-pixels bien visibles"),
        ("handheld/simpletex_lcd.slangp", "Écran mat", "Grille et grain de l'ancien écran"),
        ("handheld/gameboy.slangp", "Game Boy d'origine", "Teintes vertes, très sombre"),
        ("handheld/gameboy-pocket.slangp", "Game Boy Pocket", "Teintes grises, très sombre"),
        ("handheld/gameboy-light.slangp", "Game Boy Light", "Rétroéclairage bleu-vert"),
        ("bezel/koko-aio/Presets_Handhelds-ng/GameboyPocket-Overlay.slangp", "Game Boy Pocket entière", "Tout l'écran : coque, vitre et écran"),
    ] },
    Family { group: "Console portable", name: "Game Boy Color", icon: icon::TABLET, systems: &["gbc"], list: &[
        GRID,
        ("handheld/lcd3x.slangp", "LCD à bandes", "Bandes rouges, vertes et bleues"),
        ("handheld/authentic_gbc_fast.slangp", "Écran de Game Boy Color", "Sous-pixels fidèles"),
        ("handheld/gameboy-color-dot-matrix.slangp", "Matrice de points", "Points et légère ombre"),
        ("bezel/koko-aio/Presets_Handhelds-ng/GameboyColor-Overlay.slangp", "Game Boy Color entière", "Tout l'écran : coque, vitre et écran"),
    ] },
    Family { group: "Console portable", name: "Game Boy Advance", icon: icon::TABLET, systems: &["gba"], list: &[
        GRID,
        ("handheld/ags001.slangp", "Advance SP", "Écran éclairé du modèle pliant"),
        ("handheld/gameboy-advance-dot-matrix.slangp", "Points d'Advance", "Points et légère ombre"),
        ("handheld/agb001.slangp", "Advance d'origine", "Très sombre, comme le premier modèle"),
    ] },
    Family { group: "Console portable", name: "Game Gear", icon: icon::TABLET, systems: &["gg"], list: &[
        ("handheld/lcd3x.slangp", "LCD à bandes", "Bandes rouges, vertes et bleues"),
        ("bezel/koko-aio/Presets_Handhelds-ng/GameGear-Overlay.slangp", "Game Gear entière", "Tout l'écran : coque, vitre et écran"),
    ] },
    Family { group: "Console portable", name: "Toutes", icon: icon::LIST, systems: &[], list: &[
        ("handheld/lcd-grid-v2.slangp", "Écran à cristaux liquides", "Grille fine de portable"),
        GRID,
        ("handheld/zfast-lcd.slangp", "LCD rapide", "Pour les petites puces"),
        ("handheld/retro-v3.slangp", "Points rétro", "Pixels en relief"),
    ] },
    Family { group: "Sans imitation", name: "Pixels nets", icon: icon::STATES, systems: &[], list: &[
        ("pixel-art-scaling/sharp-bilinear.slangp", "Net sans défaut", "Pixels nets à toute taille"),
    ] },
    Family { group: "Sans imitation", name: "Contours lissés", icon: icon::BRUSH, systems: &[], list: &[
        ("edge-smoothing/xbrz/xbrz-freescale.slangp", "xBRZ", "Contours lissés et doux"),
        ("edge-smoothing/scalefx/scalefx-9x.slangp", "ScaleFX", "Dessin animé"),
    ] },
];

/// Shader d'une console tant que rien n'est choisi : le premier de sa famille.
pub fn usual(system: &str) -> Option<&'static str> {
    Some(FAMILIES[family_of(system)?].list.first()?.0)
}

/// La famille qui imite l'écran de cette console.
pub fn family_of(system: &str) -> Option<usize> {
    FAMILIES.iter().position(|f| f.systems.contains(&system))
}

/// Tout le réglage de l'image d'un coup : nom pour `--style`, nom affiché, description, clés et valeurs.
/// Une valeur `true` ou `false` est un interrupteur.
pub type Style = (&'static str, &'static str, &'static str, &'static [(&'static str, &'static str)]);
pub const STYLES: &[Style] = &[
    ("net", "Net et propre", "Pixels nets, bordure de la console", &[("shader.enabled", "false"), ("video.scale", "fit"), ("video.aspect", "console"), ("video.filter", "sharp"), ("bezel.mode", "auto"), ("bezel.style", "console")]),
    ("grand", "Grand écran", "Image la plus grande, sans bordure, ambiance sur les côtés", &[("shader.enabled", "false"), ("video.scale", "fit"), ("video.aspect", "console"), ("video.filter", "sharp"), ("bezel.mode", "none"), ("video.surround", "blur")]),
    ("pixels", "Pixels parfaits", "Chaque pixel a exactement la même taille", &[("shader.enabled", "false"), ("video.scale", "integer"), ("video.aspect", "pixel"), ("video.filter", "nearest"), ("bezel.mode", "none")]),
    ("tele", "Télévision du salon", "Tube cathodique dans un meuble en bois", &[("shader.preset", "crt/crt-guest-advanced-fast.slangp"), ("shader.enabled", "true"), ("shader.area", "auto"), ("video.scale", "fit"), ("video.aspect", "console"), ("bezel.mode", "builtin"), ("bezel.style", "wood")]),
    ("antenne", "Vieille télé par l'antenne", "Couleurs qui bavent et lignes, comme à l'époque", &[("shader.preset", "ntsc/ntsc-256px-composite.slangp"), ("shader.enabled", "true"), ("shader.area", "auto"), ("video.scale", "fit"), ("video.aspect", "console"), ("bezel.mode", "builtin"), ("bezel.style", "dark")]),
    ("arcade", "Borne d'arcade", "Écran courbe et masque marqué, cadre noir", &[("shader.preset", "crt/crt-lottes-fast.slangp"), ("shader.enabled", "true"), ("shader.area", "auto"), ("video.scale", "fit"), ("video.aspect", "console"), ("bezel.mode", "builtin"), ("bezel.style", "dark")]),
    ("poche", "Console de poche", "Grille d'écran à cristaux liquides, coque de la console", &[("shader.preset", "handheld/lcd-grid-v2.slangp"), ("shader.enabled", "true"), ("shader.area", "auto"), ("video.scale", "integer"), ("video.aspect", "console"), ("bezel.mode", "builtin"), ("bezel.style", "console")]),
    ("dessin", "Dessin animé", "Contours redessinés, sans pixels visibles", &[("shader.preset", "edge-smoothing/xbrz/xbrz-freescale.slangp"), ("shader.enabled", "true"), ("shader.area", "auto"), ("video.scale", "fit"), ("video.aspect", "console"), ("bezel.mode", "none"), ("video.surround", "blur")]),
];

pub fn style_value(v: &str) -> emu_core::Value {
    v.parse().map_or_else(|_| emu_core::Value::Text(v.into()), emu_core::Value::Bool)
}

/// Le style en cours, s'il n'a pas été retouché.
pub fn style_now(s: &emu_core::Settings) -> Option<&'static Style> {
    STYLES.iter().find(|x| x.3.iter().all(|(k, v)| {
        // Sans fichier choisi, le shader est éteint de fait.
        (*k, *v) == ("shader.enabled", "false") && s.text("shader.preset").is_empty() || s.0.get(*k) == Some(&style_value(v))
    }))
}

#[derive(Default)]
pub struct Presets {
    pub all: Vec<String>,
    from: Option<PathBuf>,
    /// Lecture du dossier en cours, à part : des milliers de fichiers.
    reading: Option<std::sync::mpsc::Receiver<Vec<String>>>,
}

/// Fichiers de la collection RetroArch qui ne s'ouvrent pas : pièces manquantes ou code refusé
/// par le traducteur. Vérifié avec `--check-shaders` sur toute la collection.
const BROKEN: &[&str] = &[
    "bezel/koko-aio/Presets_HiresGames_Fast/Presets_Handhelds-ng/PSP-Overlay-Night-Big.slangp",
    "bezel/koko-aio/Presets_HiresGames_Fast/Presets_Handhelds-ng/PSP-Overlay-Night-Big- Y_flip.slangp",
    "bezel/koko-aio/Presets_HiresGames_Fast/Presets_Handhelds-ng/PSP-Overlay-Night-Small.slangp",
    "bezel/koko-aio/Presets_HiresGames_Fast/Presets_Handhelds-ng/PSP-Overlay-Night-Small-Y_flip.slangp",
    "bezel/koko-aio/Presets_HiresGames_Fast/Presets_Handhelds-ng/PSP.slangp",
    "bezel/Mega_Bezel/shaders/hyllian/crt-super-xbr/crt-super-xbr.slangp",
    "bezel/uborder/preset_tools/append-uborder-koko-ambi.slangp",
    "crt/crt-Cyclon.slangp",
    "crt/lottesRVM.slangp",
    "edge-smoothing/nedi/presets/bilateral-variant3.slangp",
    "edge-smoothing/nedi/presets/bilateral-variant4.slangp",
    "edge-smoothing/nedi/presets/bilateral-variant5.slangp",
    "edge-smoothing/nedi/presets/bilateral-variant6.slangp",
    "edge-smoothing/nedi/presets/bilateral-variant7.slangp",
    "edge-smoothing/nedi/presets/bilateral-variant.slangp",
    "edge-smoothing/vectorscale/vectorscale-exact-energy-single-aa.slangp",
    "edge-smoothing/vectorscale/vectorscale-exact-energy.slangp",
    "edge-smoothing/vectorscale/vectorscale-single-aa.slangp",
    "edge-smoothing/vectorscale/vectorscale.slangp",
    "misc/ega.slangp",
    "nes_raw_palette/patchy-mesen-raw-palette.slangp",
    "ntsc/patchy-blastem.slangp",
    "ntsc/patchy-genplusgx.slangp",
    "ntsc/patchy-snes.slangp",
    "presets/crt-beam-simulator/crt-beam-simulator-nnedi3-nns16-4x-luma-fsr-crtroyale.slangp",
    "test/feedback-noncausal.slangp",
];

fn list(root: &Path, dir: &Path, depth: u32, out: &mut Vec<String>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if e.file_type().is_ok_and(|t| t.is_dir()) {
            if depth < 8 {
                list(root, &p, depth + 1, out);
            }
        } else if p.extension().is_some_and(|x| x == "slangp") && let Ok(r) = p.strip_prefix(root) {
            let r = r.to_string_lossy().replace('\\', "/");
            if !BROKEN.contains(&r.as_str()) {
                out.push(r);
            }
        }
    }
}

impl Presets {
    pub fn sync(&mut self, dir: &Path) {
        if self.from.as_deref() != Some(dir) {
            // Premier lancement sous Android : les shaders se déplient encore.
            if cfg!(target_os = "android") && !dir.join(".version").exists() {
                return;
            }
            let (tx, rx) = std::sync::mpsc::channel();
            let from = dir.to_path_buf();
            std::thread::spawn(move || {
                let mut all = vec![];
                list(&from, &from, 0, &mut all);
                all.sort_by_key(|p| p.to_lowercase());
                let _ = tx.send(all);
            });
            (self.from, self.reading) = (Some(dir.into()), Some(rx));
        }
        if let Some(all) = self.reading.as_ref().and_then(|r| r.try_recv().ok()) {
            (self.all, self.reading) = (all, None);
        }
    }
    pub fn refresh(&mut self) {
        self.from = None;
    }

    /// Contenu direct d'un dossier (`""` ou `crt/`) : sous-dossiers avec leur nombre, puis fichiers.
    pub fn inside(&self, dir: &str) -> (Vec<(String, usize)>, Vec<&str>) {
        let mut dirs: Vec<(String, usize)> = vec![];
        let mut files = vec![];
        for p in self.all.iter().filter_map(|p| p.strip_prefix(dir)) {
            match p.split_once('/') {
                None => files.push(p),
                Some((d, _)) => match dirs.iter_mut().find(|x| x.0 == d) {
                    Some(x) => x.1 += 1,
                    None => dirs.push((d.into(), 1)),
                },
            }
        }
        (dirs, files)
    }

    pub fn search(&self, text: &str) -> Vec<&str> {
        let words: Vec<String> = text.to_lowercase().split_whitespace().map(String::from).collect();
        self.all.iter().filter(|p| {
            let p = p.to_lowercase();
            !words.is_empty() && words.iter().all(|w| p.contains(w))
        }).map(String::as_str).collect()
    }

    /// Shaders de cette famille réellement présents.
    pub fn picks(&self, f: usize) -> impl Iterator<Item = &'static Pick> + '_ {
        FAMILIES[f].list.iter().filter(|p| self.all.iter().any(|a| a == p.0))
    }
}

/// Nom lisible : sans dossier ni extension.
pub fn name(path: &str) -> &str {
    if let Some(p) = FAMILIES.iter().flat_map(|f| f.list).find(|p| p.0 == path) {
        return p.1;
    }
    path.rsplit('/').next().unwrap_or(path).trim_end_matches(".slangp")
}
