//! Prévient quand une version plus récente est parue sur GitHub. Rien n'est envoyé : on lit un petit fichier.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};
use std::time::{SystemTime, UNIX_EPOCH};

const HERE: &str = "https://github.com/Nolar-Hack/MultiEmuRust/releases/download/latest/";
#[cfg(not(target_os = "android"))]
const PAGE: &str = "https://github.com/Nolar-Hack/MultiEmuRust/releases";
/// « Plus tard » laisse tranquille trois jours, sauf si une autre version paraît.
const REST: u64 = 3 * 24 * 3600;

/// Numéro de cette version (`android/version.sh`). Une construction personnelle n'en a pas, et ne cherche rien.
fn build() -> Option<u32> { option_env!("MER_BUILD")?.parse().ok() }
pub fn known() -> bool { build().is_some() }

#[derive(Clone, Debug, PartialEq)]
pub struct New { pub build: u32, pub size: u64, pub title: String }

#[derive(Clone, Debug, PartialEq, Default)]
pub enum State { #[default] Idle, Looking, UpToDate, Found(New) }

pub struct Updates {
    /// Dernière version remise à plus tard, et quand.
    file: PathBuf,
    got: Option<Receiver<Result<New, String>>>,
    looked: bool,
    /// Le joueur l'a demandé : il attend une réponse, même « rien de neuf ».
    asked: bool,
    /// Une version à proposer dès que l'accueil est là.
    due: bool,
    pub state: State,
}

/// Première ligne : numéro et taille de l'APK. Deuxième : ce qui change.
fn parse(text: &str) -> Option<New> {
    let mut lines = text.lines();
    let (build, size) = lines.next()?.trim().split_once(' ')?;
    let title = lines.next().unwrap_or("").chars().filter(|c| !c.is_control()).take(140).collect::<String>().trim().to_string();
    Some(New { build: build.parse().ok()?, size: size.parse().ok().filter(|s| (1 << 20..1 << 29).contains(s))?, title })
}
fn now() -> u64 { SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs()) }
/// Vrai si cette version vient d'être remise à plus tard. `kept` : « numéro date ».
fn resting(kept: &str, build: u32, now: u64) -> bool {
    kept.trim().split_once(' ').and_then(|(b, t)| Some((b.parse::<u32>().ok()?, t.parse::<u64>().ok()?))).is_some_and(|(b, t)| b == build && now.saturating_sub(t) < REST)
}

impl Updates {
    pub fn load(root: &Path) -> Self {
        Self { file: root.join("mise-a-jour.txt"), got: None, looked: false, asked: false, due: false, state: State::Idle }
    }
    /// Au démarrage, une seule fois.
    pub fn first(&mut self) { if !std::mem::replace(&mut self.looked, true) { self.look(false) } }
    /// `asked` : à la demande du joueur.
    pub fn look(&mut self, asked: bool) {
        if !known() || self.got.is_some() { return }
        (self.looked, self.asked, self.state) = (true, asked, State::Looking);
        let (send, got) = channel();
        std::thread::spawn(move || {
            let r = crate::covers::fetch(&format!("{HERE}version.txt"))
                .and_then(|d| parse(&String::from_utf8_lossy(&d)).ok_or_else(|| "réponse illisible".into()));
            let _ = send.send(r);
        });
        self.got = Some(got);
    }
    /// Ce qu'il faut dire au joueur, s'il a demandé ; faux pour un ennui.
    pub fn poll(&mut self) -> Option<(String, bool)> {
        let r = self.got.as_ref()?.try_recv().ok()?;
        self.got = None;
        match r {
            Ok(n) if Some(n.build) > build() => {
                self.due = self.asked || !resting(&std::fs::read_to_string(&self.file).unwrap_or_default(), n.build, now());
                self.state = State::Found(n);
                None
            }
            Ok(_) => {
                self.state = State::UpToDate;
                self.asked.then(|| ("Vous avez la dernière version".into(), true))
            }
            // Sans réseau, le démarrage n'a pas à s'en plaindre.
            Err(e) => {
                self.state = State::Idle;
                self.asked.then(|| (format!("Mise à jour : {e}"), false))
            }
        }
    }
    /// À n'appeler que depuis l'accueil : la version à proposer, une seule fois.
    pub fn due(&mut self) -> Option<New> {
        match &self.state { State::Found(n) if std::mem::take(&mut self.due) => Some(n.clone()), _ => None }
    }
    /// Le joueur choisit la ligne du menu.
    pub fn press(&mut self) {
        if matches!(self.state, State::Found(_)) { (self.due, self.asked) = (true, true) } else { self.look(true) }
    }
    pub fn later(&self) {
        if let State::Found(n) = &self.state && let Err(e) = crate::config::write_atomic(&self.file, format!("{} {}\n", n.build, now()).as_bytes()) {
            crate::log(&format!("mise à jour : {e}"));
        }
    }
    /// Propose la version. Android l'installe lui-même ; ailleurs, la page à ouvrir. Rend ce qu'il faut dire.
    #[cfg(target_os = "android")]
    pub fn propose(&self, n: &New) -> Option<String> {
        use crate::lang::tr;
        let what = if n.title.is_empty() { String::new() } else { format!("{}\n\n", n.title) };
        let text = format!("{what}{}", tr("Vos parties, vos jeux et vos réglages sont gardés. L'application se fermera à la fin : il suffira de la rouvrir."));
        let words = ["Mettre à jour", "Plus tard", "Téléchargement…", "Annuler"].map(tr);
        let head = [format!("{HERE}multiemurust.apk"), n.size.to_string(), tr("Nouvelle version de MultiEmuRust").into_owned(), text];
        crate::android::ask("update", &head.into_iter().chain(words.map(|w| w.into_owned())).collect::<Vec<_>>().join("\u{1f}"));
        None
    }
    #[cfg(not(target_os = "android"))]
    pub fn propose(&self, _: &New) -> Option<String> {
        if !self.asked { return Some("Nouvelle version de MultiEmuRust : menu, onglet Outils".into()) }
        let open = if cfg!(windows) { "explorer" } else { "xdg-open" };
        match std::process::Command::new(open).arg(PAGE).spawn() { Ok(_) => None, Err(e) => Some(format!("Mise à jour : {e}")) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_the_site_says() {
        let n = parse("261231221 36123456\nBestiary for 3 more games\n").unwrap();
        assert_eq!(n, New { build: 261231221, size: 36123456, title: "Bestiary for 3 more games".into() });
        assert_eq!(parse("261231221 36123456").unwrap().title, "");
        // Une page d'erreur ou une taille absurde ne proposent rien.
        for t in ["", "<html>", "Not Found", "261231221", "261231221 12", "x 36123456"] { assert_eq!(parse(t), None, "{t}") }
        assert_eq!(parse("1 2000000\na\u{1f}b").unwrap().title, "ab");
    }
    #[test]
    fn later_means_three_days() {
        assert!(resting("7 1000", 7, 1000 + REST - 1));
        assert!(!resting("7 1000", 7, 1000 + REST));
        assert!(!resting("7 1000", 8, 1001) && !resting("", 7, 5));
    }
}
