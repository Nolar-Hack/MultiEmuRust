//! Bibliothèque de shaders : dossiers, favoris et choix conseillés.

use std::path::{Path, PathBuf};

/// Valeurs sûres, rapides et qui se ressemblent peu : (fichier, nom, description).
pub const PICKS: &[(&str, &str, &str)] = &[
    ("crt/crt-guest-advanced-fast.slangp", "Télévision cathodique", "Lignes, masque et halo réglables"),
    ("crt/crt-easymode.slangp", "Cathodique net", "Léger, convient partout"),
    ("crt/crt-lottes-fast.slangp", "Borne d'arcade", "Masque marqué, écran courbe"),
    ("crt/crt-hyllian.slangp", "Moniteur professionnel", "Lignes fines façon Trinitron"),
    ("crt/crt-royale.slangp", "CRT Royale", "Le plus détaillé, demande une bonne carte"),
    ("crt/zfast-crt.slangp", "Cathodique rapide", "Pour les petites puces"),
    ("ntsc/ntsc-256px-composite.slangp", "Câble composite", "Couleurs qui bavent, comme à l'époque"),
    ("vhs/vhs.slangp", "Cassette vidéo", "Bande usée"),
    ("handheld/gameboy.slangp", "Game Boy d'origine", "Grille et teintes vertes"),
    ("handheld/gameboy-pocket.slangp", "Game Boy Pocket", "Grille et teintes grises"),
    ("handheld/lcd-grid-v2.slangp", "Écran à cristaux liquides", "Grille fine de portable"),
    ("handheld/sameboy-lcd.slangp", "LCD lumineux", "Sous-pixels bien visibles"),
    ("handheld/zfast-lcd.slangp", "LCD rapide", "Pour les petites puces"),
    ("handheld/retro-v3.slangp", "Points rétro", "Pixels en relief"),
    ("edge-smoothing/scalefx/scalefx-9x.slangp", "Contours lissés", "Dessin animé, ScaleFX"),
    ("edge-smoothing/xbrz/xbrz-freescale.slangp", "xBRZ", "Contours lissés, plus doux"),
    ("pixel-art-scaling/sharp-bilinear.slangp", "Net sans défaut", "Pixels nets à toute taille"),
    ("bezel/koko-aio/Presets_Handhelds-ng/GameboyPocket-Overlay.slangp", "Game Boy Pocket entière", "Tout l'écran : coque, vitre et écran"),
    ("bezel/koko-aio/Presets_Handhelds-ng/GameboyColor-Overlay.slangp", "Game Boy Color entière", "Tout l'écran : coque, vitre et écran"),
    ("bezel/koko-aio/Presets_Handhelds-ng/GameGear-Overlay.slangp", "Game Gear entière", "Tout l'écran : coque, vitre et écran"),
    ("bezel/koko-aio/Presets-4.1/tv-slotmask-bloom-bezel.slangp", "Télévision et reflets", "Tout l'écran : tube, halo et cadre qui reflète le jeu"),
    ("bezel/koko-aio/Presets-4.1/monitor-Commodore_1084S.slangp", "Moniteur Commodore", "Tout l'écran : le vrai moniteur 1084S"),
];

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

fn list(root: &Path, dir: &Path, depth: u32, out: &mut Vec<String>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if e.file_type().is_ok_and(|t| t.is_dir()) {
            if depth < 8 {
                list(root, &p, depth + 1, out);
            }
        } else if p.extension().is_some_and(|x| x == "slangp") && let Ok(r) = p.strip_prefix(root) {
            out.push(r.to_string_lossy().replace('\\', "/"));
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

    pub fn picks(&self) -> impl Iterator<Item = &'static (&'static str, &'static str, &'static str)> + '_ {
        PICKS.iter().filter(|p| self.all.iter().any(|a| a == p.0))
    }
}

/// Nom lisible : sans dossier ni extension.
pub fn name(path: &str) -> &str {
    if let Some(p) = PICKS.iter().find(|p| p.0 == path) {
        return p.1;
    }
    path.rsplit('/').next().unwrap_or(path).trim_end_matches(".slangp")
}
