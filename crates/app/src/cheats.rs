//! Codes de triche d'un jeu : les siens, gardés au format `.cht` de RetroArch,
//! et ceux de la base livrée avec l'application.

use crate::config::write_atomic;
use companion::{Hint, key};
use emu_core::cheat::{Patch, parse};
use std::io::Read;
use std::path::PathBuf;

#[derive(Clone, PartialEq, Debug)]
pub struct Cheat {
    pub name: String,
    pub code: String,
    pub on: bool,
}

/// Ce que l'interface demande.
pub enum Do {
    Switch(usize),
    Remove(usize),
    /// `nom = code`, ou un code seul.
    Write(String),
    /// Active ou coupe un code de la base : liste, puis ligne.
    Known(usize, usize),
    AllOff,
}

/// Codes connus d'une version du jeu.
pub struct Known {
    /// « USA, Europe — Game Genie ».
    pub title: String,
    pub list: Vec<(String, String)>,
    /// De la même édition que le jeu : ses adresses sont justes.
    pub ours: bool,
}

/// Code connu proposé en un geste : liste et ligne, ce qu'il rend illimité.
pub struct Boost { pub at: (usize, usize), pub name: &'static str, pub icon: companion::Icon }

pub struct Cheats {
    pub boosts: Vec<Boost>,
    system: &'static str,
    path: PathBuf,
    pub list: Vec<Cheat>,
    /// Donnés au lancement : actifs pour cette partie seulement.
    pub extra: Vec<String>,
    pub known: Vec<Known>,
}

fn quoted(l: &str) -> &str {
    l.trim().trim_matches('"')
}

fn read(text: &str) -> Vec<Cheat> {
    let mut out: Vec<Cheat> = vec![];
    for (k, v) in text.lines().filter_map(|l| l.split_once('=')) {
        let k = k.trim();
        if k.ends_with("_desc") {
            out.push(Cheat { name: quoted(v).into(), code: String::new(), on: false });
        } else if let Some(c) = out.last_mut() {
            if k.ends_with("_code") { c.code = quoted(v).into() } else if k.ends_with("_enable") { c.on = quoted(v) == "true" }
        }
    }
    out.retain(|c| !c.code.is_empty());
    out
}

fn write(list: &[Cheat]) -> String {
    let mut out = format!("cheats = {}\n", list.len());
    for (i, c) in list.iter().enumerate() {
        out += &format!("\ncheat{i}_desc = \"{}\"\ncheat{i}_code = \"{}\"\ncheat{i}_enable = {}\n", c.name.replace(['"', '\n'], " "), c.code, c.on);
    }
    out
}

fn base(system: &str) -> &'static [&'static [u8]] {
    macro_rules! codes { ($($f:literal),*) => { &[$(include_bytes!(concat!("../assets/codes/", $f, ".txt.gz"))),*] } }
    match system {
        "gb" => codes!("gb", "gbc"),
        "gbc" => codes!("gbc", "gb"),
        "gba" => codes!("gba"),
        "nes" => codes!("nes"),
        "fds" => codes!("fds"),
        "sms" => codes!("sms"),
        "gg" => codes!("gg"),
        "md" => codes!("md"),
        "snes" => codes!("snes"),
        "psx" => codes!("psx"),
        "n64" => codes!("n64"),
        _ => &[],
    }
}

fn known(system: &str, name: &str) -> Vec<Known> {
    let want = companion::names(system, name);
    let mut out: Vec<Known> = vec![];
    if want[0].is_empty() {
        return out;
    }
    for file in base(system) {
        let mut text = String::new();
        if flate2::read::GzDecoder::new(*file).read_to_string(&mut text).is_err() {
            continue;
        }
        let mut keep = false;
        for l in text.lines() {
            if let Some(game) = companion::heading(l) {
                keep = want.contains(&key(game));
                if keep {
                    let what: Vec<_> = game.split(['(', '[']).skip(1).map(|p| p.trim_end_matches([')', ']', ' '])).collect();
                    out.push(Known { title: if what.is_empty() { game.into() } else { what.join(" — ") }, list: vec![], ours: companion::same_land(system, game, name) });
                }
            } else if keep && let (Some(k), Some((n, c))) = (out.last_mut(), l.split_once('\t')) {
                k.list.push((n.into(), c.into()));
            }
        }
    }
    // Celles de la bonne édition, puis les plus fournies.
    if out.iter().any(|k| k.ours) { out.retain(|k| k.ours) }
    out.sort_by_key(|k| std::cmp::Reverse(k.list.len()));
    out
}

/// Ce que le compagnon devrait montrer d'un jeu qu'on n'a pas encore ouvert.
pub fn foresee(system: &'static str, name: &str, guess: bool) -> Vec<(&'static str, companion::Icon)> {
    let hints = if guess { Cheats { boosts: vec![], system, path: PathBuf::new(), list: vec![], extra: vec![], known: known(system, name) }.hints() } else { vec![] };
    companion::foresee(system, name, &hints)
}

impl Cheats {
    pub fn load(path: PathBuf, system: &'static str, extra: Vec<String>, name: &str) -> Self {
        let list = std::fs::read(&path).map(|d| read(&String::from_utf8_lossy(&d))).unwrap_or_default();
        Self { boosts: vec![], system, path, list, extra, known: known(system, name) }
    }

    /// De quoi apprendre au compagnon où sont les vies, l'énergie, l'argent.
    pub fn hints(&self) -> Vec<Hint> {
        self.known.iter().filter(|k| k.ours).flat_map(|k| &k.list).filter_map(|(n, c)| Some(Hint { name: n.clone(), patches: parse(self.system, c).ok()? })).collect()
    }

    /// Retouches à donner à la console. Un code illisible est ignoré.
    pub fn patches(&self) -> Vec<Patch> {
        let own = self.list.iter().filter(|c| c.on).map(|c| &c.code);
        own.chain(&self.extra).filter_map(|c| parse(self.system, c).ok()).flatten().collect()
    }

    pub fn active(&self) -> usize {
        self.list.iter().filter(|c| c.on).count() + self.extra.len()
    }

    /// Retient les codes utiles qui correspondent vraiment à ce jeu.
    pub fn find_boosts(&mut self, core: &dyn emu_core::Core, title: &str) {
        let (mut at, mut hints) = (vec![], vec![]);
        for (i, k) in self.known.iter().enumerate().filter(|k| k.1.ours) {
            for (j, (n, c)) in k.list.iter().enumerate() {
                if let Ok(patches) = parse(self.system, c) {
                    at.push((i, j));
                    hints.push(Hint { name: n.clone(), patches });
                }
            }
        }
        self.boosts = companion::boosts(core, title, &hints).into_iter().map(|(n, name, icon)| Boost { at: at[n], name, icon }).collect();
    }
    pub fn boosted(&self, b: &Boost) -> bool {
        self.known.get(b.at.0).and_then(|k| k.list.get(b.at.1)).is_some_and(|(n, c)| self.uses(n, c))
    }

    /// Vrai si ce code de la base est actif.
    pub fn uses(&self, name: &str, code: &str) -> bool {
        self.list.iter().any(|c| c.on && c.code == code && c.name == name)
    }

    pub fn act(&mut self, d: Do) -> Result<(), String> {
        match d {
            Do::Switch(i) => if let Some(c) = self.list.get_mut(i) { c.on = !c.on },
            Do::Remove(i) => if i < self.list.len() { self.list.remove(i); },
            Do::AllOff => {
                self.list.iter_mut().for_each(|c| c.on = false);
                self.extra.clear();
            }
            Do::Known(i, j) => {
                let Some((name, code)) = self.known.get(i).and_then(|k| k.list.get(j)).cloned() else { return Ok(()) };
                match self.list.iter_mut().find(|c| c.code == code && c.name == name) {
                    Some(c) => c.on = !c.on,
                    None => self.list.push(Cheat { name, code, on: true }),
                }
            }
            Do::Write(t) => {
                // Le nom peut manquer, et `=` peut aussi servir dans le code lui-même.
                let (name, code) = if parse(self.system, &t).is_ok() { ("", t.trim()) } else { t.rsplit_once('=').map_or(("", t.trim()), |(n, c)| (n.trim(), c.trim())) };
                parse(self.system, code)?;
                self.list.push(Cheat { name: if name.is_empty() { code } else { name }.into(), code: code.into(), on: true });
            }
        }
        self.save()
    }

    fn save(&self) -> Result<(), String> {
        write_atomic(&self.path, write(&self.list).as_bytes()).map_err(|e| format!("{} : {e}", self.path.display()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_its_codes_and_knows_the_game() {
        let dir = std::env::temp_dir().join(format!("multiemurust-codes-{}", std::process::id()));
        let path = dir.join("nes").join("a.cht");
        let open = || Cheats::load(path.clone(), "nes", vec![], "Super Mario Bros.");
        let mut c = open();
        assert!(c.known.iter().any(|k| k.list.iter().any(|x| x.1.contains("SXIOPO"))), "{}", c.known.len());
        c.act(Do::Write("Vies = SXIOPO".into())).unwrap();
        c.act(Do::Write("0075:09".into())).unwrap();
        c.act(Do::Switch(1)).unwrap();
        assert!(c.act(Do::Write("n'importe quoi".into())).is_err());
        let c = open();
        assert_eq!((c.list.len(), c.active(), c.patches().len(), c.list[0].name.as_str()), (2, 1, 1, "Vies"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn titles_agree() {
        assert_eq!(key("Legend of Zelda, The - A Link to the Past (USA)"), key("The Legend of Zelda - A Link to the Past"));
        assert_ne!(key("Mega Man 2"), key("Mega Man 3"));
    }
}
