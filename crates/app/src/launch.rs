//! Options de lancement. Un frontend les passe en ligne de commande ; sous
//! Android, les mêmes noms arriveront comme « extras » : `Launch::set` sert aux deux.

use std::path::PathBuf;

#[derive(Default, Clone)]
pub struct Launch {
    pub rom: Option<PathBuf>,
    pub system: Option<String>,
    pub profile: Option<String>,
    /// Emplacement d'état à charger dès le lancement : 0 à 9, ou `auto`.
    pub state: Option<String>,
    /// Réglages `clé=valeur`, valables pour cette partie seulement.
    pub set: Vec<String>,
    /// Codes de triche pour cette partie seulement.
    pub cheats: Vec<String>,
    /// Fichier IPS, UPS ou BPS à appliquer au jeu.
    pub patch: Option<PathBuf>,
    /// Onglet du compagnon à montrer d'abord.
    pub tab: Option<String>,
    /// Ouvre le menu dès le lancement.
    pub menu: bool,
    /// Moment gardé où reprendre.
    pub moment: Option<u64>,
    /// Ouvre les réglages de ce jeu au lieu de le lancer : `game`, `folder` ou `system`.
    pub configure: Option<String>,
    /// Options écartées : le jeu se lance quand même, le joueur est prévenu.
    pub ignored: Vec<String>,
}

/// Mots simples pour les réglages qu'on donne le plus souvent : mot, réglage, valeurs, effet.
pub const WORDS: &[(&str, &str, &str, &str)] = &[
    ("shader", "shader.preset", "fichier .slangp, ou none", "shader de l'image"),
    ("bezel", "bezel.mode", "auto, none, console, wood, dark, light, ou un fichier", "bordure autour du jeu"),
    ("scale", "video.scale", "fit, integer, fill, stretch", "taille de l'image"),
    ("aspect", "video.aspect", "console, pixel, 4:3, 16:9", "proportions"),
    ("companion", "second.where", "auto, side, window, off", "où montrer le compagnon"),
    ("swap", "second.mode", "true, false", "le jeu en bas, le compagnon en haut"),
    ("resume", "emu.auto_state", "true, false", "reprendre là où l'on s'était arrêté"),
    ("rewind", "emu.rewind", "true, false", "rembobinage"),
    ("moments", "emu.moments", "true, false", "points de retour automatiques"),
    ("speed", "emu.speed", "10 à 400", "vitesse, en %"),
    ("runahead", "emu.run_ahead", "0 à 4", "images calculées d'avance"),
    ("volume", "audio.volume", "0 à 200", "volume, en %"),
    ("mute", "audio.mute", "true, false", "sans le son"),
    ("fps", "video.fps", "true, false", "images par seconde à l'écran"),
    ("fullscreen", "video.fullscreen", "true, false", "plein écran"),
    ("touch", "touch.controls", "auto, on, off", "commandes à l'écran"),
    ("bios", "emu.bios_dir", "folder", "dossier des bios"),
    ("saves", "dir.saves", "folder", "dossier des sauvegardes"),
    ("states", "dir.states", "folder", "dossier des états"),
];

/// Onglets du compagnon, dans leur ordre.
pub const TABS: &[&str] = &["game", "map", "team", "battle", "bag", "dex", "actions", "image", "moments", "cheevos"];

/// Oui ou non, comme les frontends l'écrivent.
fn truth(v: &str) -> Option<bool> {
    match v.trim().to_lowercase().as_str() {
        "true" | "1" | "on" | "yes" | "oui" | "enabled" => Some(true),
        "false" | "0" | "off" | "no" | "non" | "none" | "disabled" => Some(false),
        _ => None,
    }
}

/// Nom d'une console tel que les autres programmes l'écrivent.
pub fn system_id(name: &str) -> String {
    let n: String = name.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect();
    match n.as_str() {
        "genesis" | "megadrive" | "segamegadrive" | "segagenesis" | "smd" => "md",
        "mastersystem" | "segamastersystem" | "markiii" => "sms",
        "gamegear" | "segagamegear" => "gg",
        "famicom" | "fc" | "nintendo" | "nintendoentertainmentsystem" => "nes",
        "famicomdisksystem" | "famicomdisk" => "fds",
        "superfamicom" | "sfc" | "superfamicon" | "supernintendo" | "supernes" | "supernintendoentertainmentsystem" => "snes",
        "gameboy" | "nintendogameboy" | "dmg" => "gb",
        "gameboycolor" | "nintendogameboycolor" | "cgb" => "gbc",
        "playstation" | "playstation1" | "sonyplaystation" | "ps1" | "psone" | "ps" => "psx",
        "playstationportable" | "sonyplaystationportable" | "sonypsp" => "psp",
        "nintendo64" | "nintendon64" | "ultra64" => "n64",
        "gameboyadvance" | "nintendogameboyadvance" | "agb" => "gba",
        _ => &n,
    }.into()
}

impl Launch {
    /// Vrai si l'option est connue. `Err` si sa valeur ne convient pas.
    pub fn set(&mut self, name: &str, value: &str) -> Result<bool, String> {
        match name {
            "rom" => self.rom = Some(value.into()),
            "system" => self.system = Some(system_id(value)).filter(|v| !v.is_empty() && v != "auto"),
            "profile" => self.profile = Some(value.into()).filter(|v: &String| !v.is_empty()),
            "state" => {
                if !matches!(value, "auto" | "last" | "none") && !(value.len() == 1 && value.as_bytes()[0].is_ascii_digit()) {
                    return Err(format!("état attendu : 0 à 9, auto, last ou none, reçu {value}"));
                }
                self.state = Some(value.into());
            }
            // Plusieurs réglages d'un coup, pour les frontends limités à un seul champ.
            "set" => self.set.extend(value.split(';').map(str::trim).filter(|t| !t.is_empty()).map(String::from)),
            "cheat" => self.cheats.extend(value.split(';').map(str::trim).filter(|t| !t.is_empty()).map(String::from)),
            "style" => {
                let v = value.trim().to_lowercase();
                let Some(s) = crate::ui::presets::STYLES.iter().find(|s| s.0 == v || s.1.to_lowercase() == v) else {
                    return Err(format!("style inconnu : {value}. Styles : {}", crate::ui::presets::STYLES.iter().map(|s| s.0).collect::<Vec<_>>().join(", ")));
                };
                // Placés d'abord : un réglage donné à part l'emporte, où qu'il soit.
                self.set.splice(..0, s.3.iter().map(|(k, x)| format!("{k}={x}")));
            }
            "patch" => self.patch = Some(value.into()).filter(|_| !value.is_empty()),
            "tab" => {
                let v = value.trim().to_lowercase();
                if !TABS.contains(&v.as_str()) {
                    return Err(format!("onglet inconnu : {value}. Onglets : {}", TABS.join(", ")));
                }
                self.tab = Some(v);
            }
            "moment" => self.moment = value.parse().ok(),
            "configure" => {
                if !matches!(value, "game" | "folder" | "system") {
                    return Err(format!("configure attend game, folder ou system, reçu {value}"));
                }
                self.configure = Some(value.into());
            }
            "menu" => self.menu = truth(value).unwrap_or(false),
            "shader" => match truth(value) {
                Some(on) => self.set.push(format!("shader.enabled={on}")),
                None => self.set.extend(["shader.enabled=true".into(), format!("shader.preset={value}")]),
            },
            "bezel" => match (value, truth(value)) {
                ("auto", _) | (_, Some(true)) => self.set.push("bezel.mode=auto".into()),
                (_, Some(false)) => self.set.push("bezel.mode=none".into()),
                ("console" | "wood" | "dark" | "light", _) => self.set.extend(["bezel.mode=builtin".into(), format!("bezel.style={value}")]),
                _ => self.set.extend(["bezel.mode=file".into(), format!("bezel.file={value}")]),
            },
            "swap" => self.set.push(format!("second.mode={}", if truth(value).unwrap_or(false) { "swap" } else { "companion" })),
            "companion" => self.set.push(format!("second.where={}", match truth(value) { Some(true) => "auto", Some(false) => "off", None => value })),
            "touch" => self.set.push(format!("touch.controls={}", match truth(value) { Some(true) => "on", Some(false) => "off", None => value })),
            n if WORDS.iter().any(|w| w.0 == n) => {
                let (_, key, values, _) = WORDS.iter().find(|w| w.0 == n).unwrap();
                let v = truth(value).filter(|_| values.starts_with("true")).map_or(value.to_string(), |b| b.to_string());
                self.set.push(format!("{key}={v}"));
            }
            n if n.contains('.') => self.set.push(format!("{n}={value}")),
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// Une option refusée ne doit pas empêcher de jouer.
    pub fn accept(&mut self, name: &str, value: &str) {
        if let Err(e) = self.set(name, value) {
            self.ignored.push(e);
        }
    }

    /// Les options, sans le jeu : nom et valeur.
    fn options(&self) -> Vec<(&str, String)> {
        let mut out: Vec<(&str, String)> = [("system", &self.system), ("profile", &self.profile), ("state", &self.state), ("tab", &self.tab)]
            .into_iter().filter_map(|(n, v)| Some((n, v.clone()?))).collect();
        out.extend(self.set.iter().filter_map(|s| s.split_once('=')).map(|(k, v)| (k, v.to_string())));
        out.extend(self.cheats.iter().map(|c| ("cheat", c.clone())));
        out.extend(self.patch.iter().map(|p| ("patch", p.to_string_lossy().into_owned())));
        out
    }

    /// Les mêmes options pour un frontend Android, une par ligne. Beaucoup
    /// coupent les arguments aux espaces : ils sont écrits `%20`.
    pub fn extras(&self) -> String {
        let mut codes = vec![];
        let mut lines: Vec<String> = self.options().into_iter().filter(|(n, v)| {
            // Un même extra ne peut être donné qu'une fois.
            if *n == "cheat" { codes.push(v.clone()) }
            *n != "cheat"
        }).map(|(n, v)| format!("-e {n} {}", v.replace(' ', "%20"))).collect();
        // Un réglage donné deux fois : seul le dernier compte.
        let name = |l: &String| l.split(' ').nth(1).unwrap_or("").to_string();
        let names: Vec<String> = lines.iter().map(name).collect();
        let mut i = 0;
        lines.retain(|_| { i += 1; !names[i..].contains(&names[i - 1]) });
        if !codes.is_empty() {
            lines.push(format!("-e cheat {}", codes.join(";").replace(' ', "%20")));
        }
        lines.join("\n")
    }

    /// La commande qui relancerait le même jeu ainsi.
    pub fn command(&self) -> String {
        let quote = |t: &str| if t.contains([' ', ';', '(', '&']) { format!("\"{t}\"") } else { t.to_string() };
        let mut out = "multiemurust".to_string();
        let mut add = |t: String| out += &format!(" {t}");
        for (n, v) in [("system", &self.system), ("profile", &self.profile), ("state", &self.state)] {
            if let Some(v) = v {
                add(format!("--{n} {}", quote(v)));
            }
        }
        for s in &self.set {
            add(format!("--{}", quote(s)));
        }
        for c in &self.cheats {
            add(format!("--cheat {}", quote(c)));
        }
        if let Some(p) = &self.patch {
            add(format!("--patch {}", quote(&p.to_string_lossy())));
        }
        if let Some(r) = &self.rom {
            add(quote(&r.to_string_lossy()));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_way_to_pass_a_setting_agrees() {
        let mut l = Launch::default();
        for (n, v) in [("gb.palette", "grey"), ("set", "audio.volume=50; video.scale=integer ;"), ("fullscreen", "true"), ("state", "3")] {
            assert!(l.set(n, v).unwrap());
        }
        assert_eq!(l.set, ["gb.palette=grey", "audio.volume=50", "video.scale=integer", "video.fullscreen=true"]);
        assert!(l.set("style", "tele").unwrap() && l.set("style", "rien").is_err());
        assert_eq!(l.set.last().unwrap(), "video.fullscreen=true");
        l.set.truncate(0);
        l.set("set", "gb.palette=grey;audio.volume=50;video.scale=integer;video.fullscreen=true").unwrap();
        assert!(!l.set("inconnu", "1").unwrap() && l.set("state", "12").is_err());
        assert_eq!(l.extras(), "-e state 3\n-e gb.palette grey\n-e audio.volume 50\n-e video.scale integer\n-e video.fullscreen true");
        l.rom = Some("C:/Mes jeux/a.gb".into());
        assert_eq!(l.command(), "multiemurust --state 3 --gb.palette=grey --audio.volume=50 --video.scale=integer --video.fullscreen=true \"C:/Mes jeux/a.gb\"");
    }

    #[test]
    fn plain_words_reach_the_right_settings() {
        let mut l = Launch::default();
        for (n, v) in [("shader", "crt/a.slangp"), ("shader", "off"), ("bezel", "wood"), ("bezel", "0"), ("swap", "1"), ("companion", "no"), ("volume", "1"), ("mute", "oui")] {
            assert!(l.set(n, v).unwrap());
        }
        assert_eq!(l.set, ["shader.enabled=true", "shader.preset=crt/a.slangp", "shader.enabled=false", "bezel.mode=builtin", "bezel.style=wood", "bezel.mode=none",
            "second.mode=swap", "second.where=off", "audio.volume=1", "audio.mute=true"]);
        // Chaque mot doit mener à un réglage qui existe.
        for (w, key, ..) in WORDS {
            assert!(crate::options::OPTIONS.iter().any(|d| d.key == *key), "{w}");
        }
        l.accept("state", "42");
        l.accept("system", "Sega Mega Drive");
        assert!(l.ignored.len() == 1 && l.system.as_deref() == Some("md"));
        l = Launch { cheats: vec!["A B".into(), "C".into()], tab: Some("map".into()), ..Default::default() };
        assert_eq!(l.extras(), "-e tab map\n-e cheat A%20B;C");
    }
}
