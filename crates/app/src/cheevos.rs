//! Succès de RetroAchievements dans l'application : le compte, le jeu en cours et les images.
//! Rien ne part sur le réseau tant que le joueur ne s'est pas connecté.

use cheevos::{Award, Client, Event, Net, Refused};
use emu_core::Core;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Attente avant de retenter une connexion manquée.
const AGAIN: Duration = Duration::from_secs(40);

#[derive(Clone, Debug, PartialEq, Default)]
pub enum State {
    /// Pas de compte ; la raison du dernier refus s'il y en a une.
    #[default]
    Out,
    Refused(String),
    Loading,
    Ready,
    /// Le site ne connaît pas ce fichier, ou n'a pas encore de succès pour ce jeu.
    Unknown,
    Empty,
    Failed(String),
}

struct Playing { path: PathBuf, patch: Option<PathBuf>, system: &'static str }

pub struct Cheevos {
    /// Nom de connexion et jeton. Le mot de passe, lui, n'est jamais gardé.
    file: PathBuf,
    account: Option<(String, String)>,
    net: Net,
    host: Option<String>,
    client: Option<Client>,
    playing: Option<Playing>,
    /// Empreinte du jeu, calculée à part ; vrai pour un disque changé en cours de partie.
    print: Option<(Receiver<Option<String>>, bool)>,
    again: Option<Instant>,
    leaps: u32,
    tick: u32,
    pub state: State,
    pub player: String,
    pub title: String,
    pub cover: String,
    pub awards: Vec<Award>,
    art: Art,
}

/// Images du site, gardées dans un dossier et demandées une à une.
struct Art { dir: PathBuf, asked: Mutex<HashSet<String>>, ask: Sender<String> }

impl Art {
    fn new(dir: PathBuf, net: Net) -> Self {
        let (ask, todo) = channel::<String>();
        let to = dir.clone();
        std::thread::spawn(move || while let Ok(url) = todo.recv() {
            let Some(file) = place(&to, &url) else { continue };
            // Seulement ce qui est vraiment une image.
            if let Ok((200, d)) = net(&url, None) && image::load_from_memory(&d).is_ok() {
                let _ = crate::config::write_atomic(&file, &d);
            }
        });
        Self { dir, asked: Mutex::default(), ask }
    }
    fn file(&self, url: &str) -> Option<PathBuf> {
        let file = place(&self.dir, url)?;
        if !self.asked.lock().unwrap_or_else(|e| e.into_inner()).insert(url.into()) || file.is_file() {
            return file.is_file().then_some(file);
        }
        let _ = self.ask.send(url.into());
        None
    }
}
/// Où garder l'image de cette adresse. Le nom vient du site : rien d'autre que des lettres et des chiffres.
fn place(dir: &Path, url: &str) -> Option<PathBuf> {
    let name: String = url.rsplit('/').next()?.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-')).take(60).collect();
    (!name.is_empty()).then(|| dir.join(name + ".png"))
}

impl Cheevos {
    pub fn load(root: &Path, host: Option<String>) -> Self {
        let file = root.join("retroachievements.txt");
        let account = std::fs::read_to_string(&file).ok().and_then(|t| t.split_once('\n').map(|(u, k)| (u.trim().to_string(), k.trim().to_string()))).filter(|a| !a.0.is_empty() && !a.1.is_empty());
        let plain = host.is_some();
        let net: Net = Arc::new(move |url, post| talk(url, post, plain));
        Self {
            file, account, art: Art::new(root.join("succes"), net.clone()), net, host, client: None, playing: None, print: None, again: None, leaps: 0, tick: 0,
            state: State::Out, player: String::new(), title: String::new(), cover: String::new(), awards: vec![],
        }
    }

    /// Un jeu s'ouvre.
    pub fn open(&mut self, path: &Path, patch: Option<PathBuf>, system: &'static str) {
        self.close();
        self.playing = Some(Playing { path: path.into(), patch, system });
        if self.account.is_some() { self.begin() }
    }
    pub fn close(&mut self) {
        (self.playing, self.print, self.again) = (None, None, None);
        self.empty();
        if let Some(c) = &self.client { c.unload() }
        self.state = State::Out;
    }
    fn empty(&mut self) {
        self.awards.clear();
        self.title.clear();
        self.cover.clear();
    }
    /// Connexion s'il le faut, puis recherche du jeu.
    fn begin(&mut self) {
        (self.again, self.state) = (None, State::Loading);
        let c = self.client.get_or_insert_with(|| Client::new(self.net.clone(), self.host.as_deref()));
        if c.user().is_none() && let Some((user, token)) = &self.account { c.resume(user, token) }
        self.identify(false);
    }
    fn identify(&mut self, change: bool) {
        let Some(p) = &self.playing else { return };
        let (path, patch, system) = (p.path.clone(), p.patch.clone(), p.system);
        let (send, got) = channel();
        // Lire le jeu entier prend un instant.
        std::thread::spawn(move || {
            let hash = std::panic::catch_unwind(|| crate::game::fingerprint(&path, patch.as_deref(), system)).ok().flatten();
            let _ = send.send(hash);
        });
        self.print = Some((got, change));
    }
    pub fn disc(&mut self, path: &Path) {
        if let Some(p) = &mut self.playing { p.path = path.into() }
        if self.state == State::Ready { self.identify(true) }
    }

    pub fn sign_in(&mut self, user: &str, password: &str) {
        self.state = State::Loading;
        self.client.get_or_insert_with(|| Client::new(self.net.clone(), self.host.as_deref())).sign_in(user.trim(), password);
    }
    pub fn sign_out(&mut self) {
        if let Some(c) = &self.client { c.sign_out() }
        self.forget();
        self.state = State::Out;
    }
    fn forget(&mut self) {
        (self.account, self.client, self.print, self.again) = (None, None, None, None);
        self.empty();
        if let Err(e) = std::fs::remove_file(&self.file) && e.kind() != std::io::ErrorKind::NotFound { crate::log(&format!("compte RetroAchievements : {e}")) }
    }

    /// Après chaque image du jeu. `leaps` change quand la partie a sauté ailleurs.
    pub fn frame(&mut self, core: &dyn Core, leaps: u32) {
        let Some(c) = self.client.as_ref().filter(|_| self.state == State::Ready) else { return };
        if std::mem::replace(&mut self.leaps, leaps) != leaps { c.reset() }
        c.frame(core);
        self.tick += 1;
        // L'avancée affichée se relit de temps en temps.
        if self.tick % 90 == 0 { self.awards = c.awards() }
    }

    /// À chaque tour de l'application. Rend ce qu'il faut dire au joueur ; faux pour un ennui.
    pub fn poll(&mut self, core: Option<&dyn Core>, resting: bool) -> Vec<(String, bool)> {
        let mut say = vec![];
        if self.again.is_some_and(|t| Instant::now() > t) && self.playing.is_some() { self.begin() }
        if let Some((got, change)) = &self.print && let Ok(hash) = got.try_recv() {
            let change = *change;
            self.print = None;
            match (hash, &self.client) {
                (Some(h), Some(c)) if change => c.change(&h),
                (Some(h), Some(c)) => c.load(&h),
                _ if change => {}
                _ => self.state = State::Unknown,
            }
        }
        let Some(c) = &self.client else { return say };
        if resting { c.idle() }
        for e in c.poll(core) {
            match e {
                Event::Signed(Ok(())) => {
                    let Some((name, login, token, _)) = self.client.as_ref().and_then(Client::user) else { continue };
                    let new = self.account.is_none();
                    self.player = name;
                    if self.account.as_ref() != Some(&(login.clone(), token.clone())) {
                        if let Err(e) = crate::config::write_atomic(&self.file, format!("{login}\n{token}\n").as_bytes()) { crate::log(&format!("compte RetroAchievements : {e}")) }
                        self.account = Some((login, token));
                    }
                    if new {
                        say.push((format!("Connecté à RetroAchievements : {}", self.player), true));
                        if self.playing.is_some() { self.begin() } else { self.state = State::Out }
                    }
                }
                Event::Signed(Err((true, e))) => {
                    // Mot de passe faux, ou compte à reconnecter.
                    self.forget();
                    self.state = State::Refused(plain(&e));
                    return say;
                }
                Event::Signed(Err((false, e))) if self.account.is_none() => self.state = State::Refused(plain(&e)),
                Event::Signed(Err((false, e))) | Event::Loaded(Err(Refused::Other(e))) => {
                    self.state = State::Failed(plain(&e));
                    self.again = Some(Instant::now() + AGAIN);
                }
                Event::Loaded(Err(Refused::Unknown)) => self.state = State::Unknown,
                Event::Loaded(Ok(())) => {
                    let Some(c) = &self.client else { continue };
                    (self.title, self.cover) = c.game().unwrap_or_default();
                    self.awards = c.awards();
                    self.state = if self.awards.is_empty() { State::Empty } else { State::Ready };
                    if self.state == State::Ready { say.push((format!("Succès : {} sur {}", self.won(), self.awards.len()), true)) }
                }
                Event::Won { title, points, .. } => {
                    say.push((format!("Succès obtenu : {title} ({points} points)"), true));
                    self.awards = self.client.as_ref().map(Client::awards).unwrap_or_default();
                }
                Event::Mastered => say.push(("Tous les succès de ce jeu sont à vous !".into(), true)),
                Event::Lost => say.push(("Succès gardé : il partira au retour du réseau. Laissez le jeu ouvert.".into(), false)),
                Event::Back => say.push(("Réseau revenu : vos succès sont envoyés".into(), true)),
                Event::Trouble(e) => say.push((format!("RetroAchievements : {}", plain(&e)), false)),
            }
        }
        say
    }
    /// Laisse aux succès qui viennent de tomber le temps de partir.
    pub fn finish(&mut self) {
        let end = Instant::now() + Duration::from_secs(2);
        while let Some(c) = self.client.as_ref().filter(|c| c.busy() && Instant::now() < end) {
            c.poll(None);
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    pub fn signed(&self) -> bool { self.account.is_some() }
    pub fn won(&self) -> usize { self.awards.iter().filter(|a| a.won).count() }
    /// Image du site, dès qu'elle est là.
    pub fn picture(&self, url: &str) -> Option<PathBuf> { self.art.file(url) }
}

/// Les réponses courantes du site, en français.
fn plain(e: &str) -> String {
    let low = e.to_lowercase();
    if low.contains("invalid user") || low.contains("password") { return "Identifiant ou mot de passe refusé.".into() }
    if low.contains("expired") || low.contains("token") { return "Il faut vous reconnecter.".into() }
    if e.is_empty() { "le site ne répond pas".into() } else { e.into() }
}

/// Le site veut savoir quelle application lui parle.
fn agent() -> String {
    let on = if cfg!(target_os = "android") { "Android" } else if cfg!(windows) { "Windows" } else { "Linux" };
    format!("MultiEmuRust/{} ({on}) rcheevos/12.5.0", env!("CARGO_PKG_VERSION"))
}

#[cfg(target_os = "android")]
fn talk(url: &str, post: Option<&str>, _: bool) -> Result<(u16, Vec<u8>), String> {
    crate::android::talk(url, post.unwrap_or(""), &agent())
}
/// `plain` : un serveur d'essai, sur cette machine, sans chiffrement.
#[cfg(not(target_os = "android"))]
fn talk(url: &str, post: Option<&str>, plain: bool) -> Result<(u16, Vec<u8>), String> {
    use std::io::Write;
    use std::process::{Command, Stdio};
    let mut c = Command::new("curl");
    c.args(["-sS", "--max-time", "30", "--proto", if plain { "=http,https" } else { "=https" }, "-A", &agent(), "-w", "\n%{http_code}"]);
    // Le mot de passe passe par l'entrée, jamais par la ligne de commande, visible des autres programmes.
    if post.is_some() { c.args(["--data-binary", "@-"]); }
    c.arg(url).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut c, 0x0800_0000);
    let mut p = c.spawn().map_err(|e| format!("curl : {e}"))?;
    if let (Some(mut i), Some(t)) = (p.stdin.take(), post) { i.write_all(t.as_bytes()).map_err(|e| format!("curl : {e}"))? }
    let o = p.wait_with_output().map_err(|e| format!("curl : {e}"))?;
    if !o.status.success() { return Err("pas de réponse du site. Vérifiez votre connexion à Internet.".into()) }
    let cut = o.stdout.iter().rposition(|b| *b == b'\n').ok_or("réponse vide")?;
    let code = std::str::from_utf8(&o.stdout[cut + 1..]).ok().and_then(|t| t.trim().parse().ok()).ok_or("réponse illisible")?;
    Ok((code, o.stdout[..cut].to_vec()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_stay_in_their_folder() {
        let p = |u| place(Path::new("d"), u);
        assert_eq!(p("https://x/Badge/00123_lock.png"), Some(Path::new("d").join("00123_lockpng.png")));
        assert_eq!(p("https://x/..\\..\\ailleurs"), Some(Path::new("d").join("ailleurs.png")));
        assert_eq!(p("https://x/"), None);
    }
}
