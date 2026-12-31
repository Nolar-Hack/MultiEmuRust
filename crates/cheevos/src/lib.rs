//! Succès de RetroAchievements : la bibliothèque officielle (`vendor/rcheevos`) suit la mémoire du jeu
//! et parle au site ; ici, ce qui la relie à nos consoles et au réseau.

use emu_core::{Core, Region};
use std::cell::{Cell, RefCell};
use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};

type Raw = *mut c_void;

#[repr(C)]
struct Hooks {
    read: unsafe extern "C" fn(*const c_void, u32, *mut u8, u32) -> u32,
    call: unsafe extern "C" fn(*const c_void, *const c_char, *const c_char, *mut c_void, *mut c_void),
    done: unsafe extern "C" fn(*const c_void, c_int, c_int, *const c_char),
    event: unsafe extern "C" fn(*const c_void, u32, u32, u32, *const c_char, *const c_char),
}
#[repr(C)]
struct RawAward {
    id: u32, points: u32, kind: u32, bucket: u32, unlocked: u32,
    percent: f32, rarity: f32,
    time: i64,
    title: *const c_char, text: *const c_char, progress: *const c_char, badge: *const c_char, locked: *const c_char,
}

unsafe extern "C" {
    fn mer_new(h: *const Hooks, me: *const c_void) -> Raw;
    fn mer_password(c: Raw, user: *const c_char, pass: *const c_char);
    fn mer_token(c: Raw, user: *const c_char, token: *const c_char);
    fn mer_load(c: Raw, hash: *const c_char);
    fn mer_media(c: Raw, hash: *const c_char);
    fn mer_answer(then: *mut c_void, data: *mut c_void, status: c_int, body: *const u8, n: usize);
    fn mer_user(c: Raw, name: *mut *const c_char, login: *mut *const c_char, token: *mut *const c_char, score: *mut u32) -> c_int;
    fn mer_game(c: Raw, title: *mut *const c_char, badge: *mut *const c_char) -> c_int;
    fn mer_awards(c: Raw, each: unsafe extern "C" fn(*mut c_void, *const RawAward), to: *mut c_void);
    fn mer_hash_rom(out: *mut c_char, console: u32, rom: *const u8, n: usize) -> c_int;
    fn mer_hash_disc(out: *mut c_char, console: u32, read: unsafe extern "C" fn(*mut c_void, u32, *mut u8, usize) -> usize, me: *mut c_void) -> c_int;
    fn rc_client_destroy(c: Raw);
    fn rc_client_logout(c: Raw);
    fn rc_client_unload_game(c: Raw);
    fn rc_client_do_frame(c: Raw);
    fn rc_client_idle(c: Raw);
    fn rc_client_reset(c: Raw);
    fn rc_client_set_host(c: Raw, host: *const c_char);
}

/// Copie un texte venu de la bibliothèque.
fn text(p: *const c_char) -> String {
    // SAFETY : la bibliothèque rend des textes terminés par un zéro, valables pendant l'appel, ou rien.
    if p.is_null() { String::new() } else { unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned() }
}
fn c(t: &str) -> CString {
    CString::new(t.replace('\0', "")).unwrap_or_default()
}

/// Une demande au site : l'adresse, et ce qu'on y dépose s'il y a lieu. Rend le code du serveur et sa réponse.
pub type Net = Arc<dyn Fn(&str, Option<&str>) -> Result<(u16, Vec<u8>), String> + Send + Sync>;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind { Normal, /// On peut le rater pour de bon.
    Missable, Story, Ending }

#[derive(Clone, Debug)]
pub struct Award {
    pub id: u32,
    pub title: String,
    pub text: String,
    pub points: u32,
    pub kind: Kind,
    pub won: bool,
    /// Bientôt obtenu, ou tenté en ce moment.
    pub close: bool,
    /// Avancée de 0 à 1, et comme le jeu la dit : « 12/50 ».
    pub done: f32,
    pub progress: String,
    /// Part des joueurs qui l'ont, sur cent.
    pub rarity: f32,
    /// Seconde où il a été obtenu.
    pub time: i64,
    /// Adresse de son image, en couleurs ou grisée.
    pub badge: String,
    pub locked: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// Réponse à la connexion, au chargement du jeu ou au changement de disque.
    /// En cas d'échec, vrai si le compte lui-même est refusé.
    Signed(Result<(), (bool, String)>),
    Loaded(Result<(), Refused>),
    Won { id: u32, title: String, points: u32 },
    /// Tous les succès du jeu.
    Mastered,
    /// Un succès n'a pas pu partir, ou est enfin parti.
    Lost, Back,
    Trouble(String),
}
#[derive(Clone, Debug, PartialEq)]
pub enum Refused { /// Le site ne connaît pas ce fichier.
    Unknown, Other(String) }

struct Reply { then: usize, data: usize, status: i32, body: Vec<u8> }

struct Inner {
    net: Net,
    /// Console en train de tourner, le temps d'un appel.
    core: Cell<Option<*const dyn Core>>,
    send: Sender<Reply>,
    got: Receiver<Reply>,
    waiting: Cell<usize>,
    events: RefCell<Vec<Event>>,
}

unsafe extern "C" fn on_read(me: *const c_void, a: u32, out: *mut u8, n: u32) -> u32 {
    // SAFETY : `me` est la boîte tenue par `Client`, `out` a la place de `n` octets, et `core` n'est posé que pendant l'appel.
    unsafe {
        let Some(core) = (*me.cast::<Inner>()).core.get() else { return 0 };
        read(&*core, a, std::slice::from_raw_parts_mut(out, n as usize)) as u32
    }
}
unsafe extern "C" fn on_call(me: *const c_void, url: *const c_char, post: *const c_char, then: *mut c_void, data: *mut c_void) {
    // SAFETY : comme ci-dessus. `then` et `data` ne sont que rendus à la bibliothèque, sur ce même fil.
    let me = unsafe { &*me.cast::<Inner>() };
    let (url, post) = (text(url), Some(text(post)).filter(|p| !p.is_empty()));
    let (net, send, then, data) = (me.net.clone(), me.send.clone(), then as usize, data as usize);
    me.waiting.set(me.waiting.get() + 1);
    std::thread::spawn(move || {
        // -2 : la bibliothèque réessaiera d'elle-même ce qui compte.
        let (status, body) = net(&url, post.as_deref()).map_or_else(|e| (-2, e.into_bytes()), |(s, b)| (s as i32, b));
        let _ = send.send(Reply { then, data, status, body });
    });
}
unsafe extern "C" fn on_done(me: *const c_void, what: c_int, result: c_int, error: *const c_char) {
    /// RC_NO_GAME_LOADED : fichier inconnu du site. RC_ABORTED : une demande plus récente l'a remplacée.
    const UNKNOWN: c_int = -29;
    const ABORTED: c_int = -31;
    // SAFETY : comme ci-dessus.
    let me = unsafe { &*me.cast::<Inner>() };
    let e = text(error);
    let ev = match (what, result) {
        (_, ABORTED) | (3, _) => return,
        (1, 0) => Event::Signed(Ok(())),
        // Mot de passe faux, accès refusé, jeton périmé.
        (1, r) => Event::Signed(Err(((-35..=-33).contains(&r), e))),
        (_, 0) => Event::Loaded(Ok(())),
        (_, UNKNOWN) => Event::Loaded(Err(Refused::Unknown)),
        _ => Event::Loaded(Err(Refused::Other(e))),
    };
    me.events.borrow_mut().push(ev);
}
unsafe extern "C" fn on_event(me: *const c_void, kind: u32, id: u32, points: u32, title: *const c_char, about: *const c_char) {
    // SAFETY : comme ci-dessus.
    let me = unsafe { &*me.cast::<Inner>() };
    me.events.borrow_mut().push(match kind {
        // Un avertissement du site n'est pas un succès.
        1 if id > WARNINGS => return,
        1 => Event::Won { id, title: text(title), points },
        15 => Event::Mastered,
        16 => Event::Trouble(text(about)),
        17 => Event::Lost,
        18 => Event::Back,
        _ => return,
    });
}
/// Au-dessus, le site glisse ses propres messages parmi les succès.
const WARNINGS: u32 = 101_000_000;

pub struct Client { raw: Raw, me: Box<Inner> }

impl Client {
    /// `host` : un autre serveur que le vrai, pour les essais.
    pub fn new(net: Net, host: Option<&str>) -> Self {
        let (send, got) = channel();
        let me = Box::new(Inner { net, core: Cell::new(None), send, got, waiting: Cell::new(0), events: RefCell::default() });
        let hooks = Hooks { read: on_read, call: on_call, done: on_done, event: on_event };
        // SAFETY : `me` est dans une boîte, à une adresse qui ne change pas, et vit autant que `raw`.
        let raw = unsafe { mer_new(&hooks, (&raw const *me).cast()) };
        assert!(!raw.is_null(), "mémoire épuisée");
        if let Some(h) = host { unsafe { rc_client_set_host(raw, c(h).as_ptr()) } }
        Self { raw, me }
    }
    pub fn sign_in(&self, user: &str, password: &str) {
        // SAFETY, ici et plus bas : `raw` est valable tant que `self` vit ; les textes sont recopiés pendant l'appel.
        unsafe { mer_password(self.raw, c(user).as_ptr(), c(password).as_ptr()) }
    }
    pub fn resume(&self, user: &str, token: &str) { unsafe { mer_token(self.raw, c(user).as_ptr(), c(token).as_ptr()) } }
    pub fn sign_out(&self) { unsafe { rc_client_logout(self.raw) } }
    pub fn load(&self, hash: &str) { unsafe { mer_load(self.raw, c(hash).as_ptr()) } }
    pub fn unload(&self) { unsafe { rc_client_unload_game(self.raw) } }
    /// Un autre disque du même jeu.
    pub fn change(&self, hash: &str) { unsafe { mer_media(self.raw, c(hash).as_ptr()) } }
    /// La partie vient de sauter ailleurs : les compteurs en cours repartent de zéro.
    pub fn reset(&self) { unsafe { rc_client_reset(self.raw) } }
    /// Demandes encore sans réponse.
    pub fn busy(&self) -> bool { self.me.waiting.get() > 0 }

    /// À chaque image du jeu.
    pub fn frame(&self, core: &dyn Core) { self.with(core, || unsafe { rc_client_do_frame(self.raw) }) }
    /// Pendant une pause.
    pub fn idle(&self) { unsafe { rc_client_idle(self.raw) } }
    /// Rend ses réponses au site, puis ce qui s'est passé.
    pub fn poll(&self, core: Option<&dyn Core>) -> Vec<Event> {
        let all = || while let Ok(r) = self.me.got.try_recv() {
            self.me.waiting.set(self.me.waiting.get() - 1);
            unsafe { mer_answer(r.then as _, r.data as _, r.status, r.body.as_ptr(), r.body.len()) }
        };
        match core { Some(c) => self.with(c, all), None => all() }
        std::mem::take(&mut *self.me.events.borrow_mut())
    }
    fn with(&self, core: &dyn Core, f: impl FnOnce()) {
        // SAFETY : la durée est seulement oubliée le temps de `f` ; `core` est retiré juste après.
        self.me.core.set(Some(unsafe { std::mem::transmute::<*const (dyn Core + '_), *const (dyn Core + 'static)>(core) }));
        f();
        self.me.core.set(None);
    }

    /// Nom affiché, nom de connexion, jeton et points du joueur.
    pub fn user(&self) -> Option<(String, String, String, u32)> {
        let (mut n, mut l, mut t, mut s) = (std::ptr::null(), std::ptr::null(), std::ptr::null(), 0);
        (unsafe { mer_user(self.raw, &mut n, &mut l, &mut t, &mut s) } != 0).then(|| (text(n), text(l), text(t), s))
    }
    /// Titre du jeu et adresse de son image.
    pub fn game(&self) -> Option<(String, String)> {
        let (mut t, mut b) = (std::ptr::null(), std::ptr::null());
        (unsafe { mer_game(self.raw, &mut t, &mut b) } != 0).then(|| (text(t), text(b)))
    }
    /// Les succès du jeu, les plus proches d'abord.
    pub fn awards(&self) -> Vec<Award> {
        unsafe extern "C" fn each(to: *mut c_void, a: *const RawAward) {
            // SAFETY : `to` est la liste ci-dessous, `a` vaut le temps de l'appel.
            let (to, a) = unsafe { (&mut *to.cast::<Vec<Award>>(), &*a) };
            if a.id > WARNINGS { return }
            to.push(Award {
                id: a.id, title: text(a.title), text: text(a.text), points: a.points, won: a.unlocked & 1 != 0, close: matches!(a.bucket, 6 | 7),
                kind: match a.kind { 1 => Kind::Missable, 2 => Kind::Story, 3 => Kind::Ending, _ => Kind::Normal },
                done: (a.percent / 100.0).clamp(0.0, 1.0), progress: text(a.progress), rarity: a.rarity, time: a.time, badge: text(a.badge), locked: text(a.locked),
            });
        }
        let mut out: Vec<Award> = vec![];
        unsafe { mer_awards(self.raw, each, (&raw mut out).cast()) }
        out
    }
}
impl Drop for Client {
    fn drop(&mut self) {
        // SAFETY : dernière utilisation. Les réponses en route arrivent dans un canal fermé.
        unsafe { rc_client_destroy(self.raw) }
    }
}

/// Numéro d'une console chez RetroAchievements.
pub fn console(system: &str) -> Option<u32> {
    Some(match system { "md" => 1, "n64" => 2, "snes" => 3, "gb" => 4, "gba" => 5, "gbc" => 6, "nes" => 7, "sms" => 11, "psx" => 12, "gg" => 15, "psp" => 41, "fds" => 81, _ => return None })
}

/// Mémoire de la console, rangée comme RetroAchievements l'attend. Rend le nombre d'octets lus.
pub fn read(core: &dyn Core, a: u32, out: &mut [u8]) -> usize {
    let system = core.info().id;
    let color = matches!(system, "gb" | "gbc") && core.memory(Region::Rom).get(0x143).is_some_and(|b| b & 0x80 != 0);
    for (i, o) in out.iter_mut().enumerate() {
        match byte(core, system, color, a as usize + i) { Some(v) => *o = v, None => return i }
    }
    out.len()
}

fn byte(core: &dyn Core, system: &str, color: bool, a: usize) -> Option<u8> {
    use Region::*;
    let at = |r, a: usize| core.memory(r).get(a).copied();
    // Une adresse prévue mais vide ici vaut zéro : la refuser retirerait le succès.
    let soft = |r, a| Some(at(r, a).unwrap_or(0));
    match system {
        "gb" | "gbc" => match a {
            0..0x8000 => soft(Rom, a),
            0x8000..0xA000 => soft(Vram, a - 0x8000),
            0xA000..0xC000 => soft(SaveRam, a - 0xA000),
            0xC000..0xE000 => soft(Ram, a - 0xC000),
            0xE000..0xFE00 => soft(Ram, a - 0xE000),
            0xFF80..0xFFFF => soft(High, a - 0xFF80),
            ..0x1_0000 => Some(0),
            0x1_0000..0x1_6000 => soft(Ram, if color { a - 0x1_0000 + 0x2000 } else { usize::MAX }),
            0x1_6000..0x3_4000 => soft(SaveRam, a - 0x1_6000 + 0x2000),
            _ => None,
        },
        "gba" => match a {
            0..0x8000 => at(High, a),
            0x8000..0x4_8000 => at(Ram, a - 0x8000),
            0x4_8000..0x5_8000 => soft(SaveRam, a - 0x4_8000),
            _ => None,
        },
        "nes" | "fds" => match a {
            0..0x2000 => at(Ram, a & 0x7FF),
            0x6000..0x8000 => soft(SaveRam, a - 0x6000),
            // Sur disquette, le jeu entier est en mémoire vive.
            0x8000..0xE000 if system == "fds" => soft(SaveRam, a - 0x6000),
            ..0x1_0000 => Some(0),
            _ => None,
        },
        "snes" => match a {
            0..0x2_0000 => at(Ram, a),
            0x2_0000..0xA_0000 => soft(SaveRam, a - 0x2_0000),
            _ => None,
        },
        // Mots de seize bits lus par une machine qui les range à l'envers, comme tous les émulateurs du site.
        "md" => match a {
            0..0x1_0000 => at(Ram, a ^ 1),
            0x1_0000..0x2_0000 => soft(SaveRam, a - 0x1_0000),
            _ => None,
        },
        "sms" | "gg" => match a {
            0..0x2000 => at(Ram, a),
            0x2000..0xA000 => soft(SaveRam, a - 0x2000),
            _ => None,
        },
        "psx" => match a { 0..0x20_0000 => at(Ram, a), 0x20_0000..0x20_0400 => at(High, a - 0x20_0000), _ => None },
        // Déjà rangée par mots à l'envers dans notre cœur.
        "n64" => match a { 0..0x80_0000 => soft(Ram, a), _ => None },
        "psp" => at(Ram, a),
        _ => None,
    }
}

fn hashed(ok: c_int, out: [c_char; 33]) -> Option<String> {
    (ok != 0).then(|| text(out.as_ptr())).filter(|h| h.len() == 32)
}
/// Empreinte d'une cartouche, qui dit au site de quel jeu il s'agit. `rom` : le fichier tel quel.
pub fn hash_rom(system: &str, rom: &[u8]) -> Option<String> {
    let (console, mut out) = (console(system)?, [0; 33]);
    // SAFETY : `out` a les 33 octets attendus et `rom` vit pendant l'appel.
    hashed(unsafe { mer_hash_rom(out.as_mut_ptr(), console, rom.as_ptr(), rom.len()) }, out)
}
/// Celle d'un disque. `sector` remplit un secteur de 2048 octets, faux s'il n'existe pas.
pub fn hash_disc(system: &str, sector: &mut dyn FnMut(u32, &mut [u8; 2048]) -> bool) -> Option<String> {
    type Read<'a> = &'a mut dyn FnMut(u32, &mut [u8; 2048]) -> bool;
    unsafe extern "C" fn read(me: *mut c_void, n: u32, out: *mut u8, size: usize) -> usize {
        // SAFETY : `me` est la fonction ci-dessous, et `out` a la place de `size` octets.
        let me = unsafe { &mut *me.cast::<Read>() };
        let (mut s, size) = ([0; 2048], size.min(2048));
        if !me(n, &mut s) { return 0 }
        unsafe { std::ptr::copy_nonoverlapping(s.as_ptr(), out, size) }
        size
    }
    static ONE: Mutex<()> = Mutex::new(());
    let (console, mut out, mut sector) = (console(system)?, [0; 33], sector as Read);
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY : tout vit pendant l'appel, et le verrou garde la bibliothèque pour lui seul.
    hashed(unsafe { mer_hash_disc(out.as_mut_ptr(), console, read, (&raw mut sector).cast()) }, out)
}
/// Celle d'un disque ouvert par notre lecteur.
pub fn hash_cd(system: &str, mut d: disc::Disc) -> Option<String> {
    let mut raw = [0; disc::SECTOR];
    hash_disc(system, &mut |n, out| {
        if !d.read(n as i32, &mut raw) { return false }
        let at = if raw[15] == 1 { 16 } else { 24 };
        out.copy_from_slice(&raw[at..at + 2048]);
        true
    })
}

#[cfg(test)]
mod tests;
