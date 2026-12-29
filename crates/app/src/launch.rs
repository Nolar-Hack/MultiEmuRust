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
}

impl Launch {
    /// Vrai si l'option est connue. `Err` si sa valeur ne convient pas.
    pub fn set(&mut self, name: &str, value: &str) -> Result<bool, String> {
        match name {
            "rom" => self.rom = Some(value.into()),
            "system" => self.system = Some(value.into()),
            "profile" => self.profile = Some(value.into()).filter(|v: &String| !v.is_empty()),
            "state" => {
                if value != "auto" && !(value.len() == 1 && value.as_bytes()[0].is_ascii_digit()) {
                    return Err(format!("état attendu : 0 à 9 ou auto, reçu {value}"));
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
            "fullscreen" => self.set.push(format!("video.fullscreen={value}")),
            n if n.contains('.') => self.set.push(format!("{n}={value}")),
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// La commande qui relancerait le même jeu ainsi.
    pub fn command(&self) -> String {
        let quote = |t: &str| if t.contains([' ', ';', '(', '&']) { format!("\"{t}\"") } else { t.to_string() };
        let mut out = "multirust".to_string();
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
        l.rom = Some("C:/Mes jeux/a.gb".into());
        assert_eq!(l.command(), "multirust --state 3 --gb.palette=grey --audio.volume=50 --video.scale=integer --video.fullscreen=true \"C:/Mes jeux/a.gb\"");
    }
}
