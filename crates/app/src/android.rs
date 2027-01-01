//! Lien avec l'activité Java, qui reçoit la manette, l'écran tactile et les
//! demandes des frontends. Deux canaux de texte, un par sens.

use crate::Args;
use crate::config::{Config, Dirs};
use crate::launch::Launch;
use jni::objects::{JObject, JValue};
use std::sync::{Arc, Condvar, Mutex};
use winit::platform::android::activity::AndroidApp;

const SEP: char = '\u{1f}';

pub enum Message {
    /// Extras d'un frontend, avec `rom` déjà ramené à un vrai fichier.
    Launch(Launch),
    /// Un frontend a demandé quelque chose d'impossible.
    Error(String),
    Note(String),
    /// La nouvelle version attendra.
    Later,
    Button { pad: usize, code: i32, down: bool },
    Key { code: i32, down: bool },
    /// Sticks, croix et gâchettes, dans l'ordre de `MainActivity.AXES`.
    Axes { pad: usize, v: [f32; 8] },
    Unplugged(usize),
    /// Vrai s'il y a une manette, intégrée ou branchée.
    Pads(Vec<usize>),
    /// Charge de 0 à 100, et si l'appareil est branché.
    Battery(u8, bool),
    /// `screen` : 0 pour l'écran principal, 1 pour le second.
    Touch { screen: usize, id: u64, phase: char, x: f64, y: f64 },
    /// Fichier choisi dans le sélecteur d'Android ; vide si l'on a renoncé.
    File(String),
    Text(String),
    /// Un autre disque du jeu en cours.
    Disc(String),
    /// Dossier de jeux choisi.
    Tree(String),
    /// Fichiers trouvés dans ce dossier.
    Library(String, Vec<crate::library::Found>),
}

/// La fenêtre Java. `ndk_context` ne donne que l'application, qui n'a pas nos méthodes.
static ACTIVITY: std::sync::atomic::AtomicPtr<std::ffi::c_void> = std::sync::atomic::AtomicPtr::new(std::ptr::null_mut());
static INBOX: Mutex<Vec<Message>> = Mutex::new(vec![]);

pub fn take() -> Vec<Message> {
    std::mem::take(&mut INBOX.lock().unwrap_or_else(|e| e.into_inner()))
}

pub fn receive(text: &str) {
    if text == "gone" { return GONE.store(true, std::sync::atomic::Ordering::SeqCst) }
    if let Some(m) = parse(text) {
        INBOX.lock().unwrap_or_else(|e| e.into_inner()).push(m);
    }
}

static GONE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Android supprime la fenêtre, et attend pour cela que la boucle s'arrête.
pub fn gone() -> bool { GONE.load(std::sync::atomic::Ordering::SeqCst) }

fn parse(text: &str) -> Option<Message> {
    let mut it = text.split(SEP);
    let mut next = || it.next();
    Some(match next()? {
        "launch" => {
            let mut l = Launch::default();
            while let (Some(k), Some(v)) = (next(), next()) {
                // Les extras inconnus sont ignorés : Android et les frontends en ajoutent.
                // Une espace s'écrit aussi `%20`, sauf dans le chemin du jeu, qui peut contenir un vrai « % ».
                if k == "rom" { l.accept(k, v) } else { l.accept(k, &v.replace("%20", " ")) }
            }
            Message::Launch(l)
        }
        "error" => Message::Error(next()?.into()),
        "note" => Message::Note(next()?.into()),
        "later" => Message::Later,
        "disc" => Message::Disc(next()?.into()),
        "button" => Message::Button { pad: next()?.parse().ok()?, code: next()?.parse().ok()?, down: next()? == "1" },
        "key" => Message::Key { code: next()?.parse().ok()?, down: next()? == "1" },
        "axes" => {
            let pad = next()?.parse().ok()?;
            let mut v = [0.0; 8];
            for a in &mut v {
                *a = next()?.parse().ok()?;
            }
            Message::Axes { pad, v }
        }
        "profiles" => {
            crate::options::PROFILES.store(next()? == "1", std::sync::atomic::Ordering::Relaxed);
            return None;
        }
        "battery" => Message::Battery(next()?.parse().ok()?, next()? == "1"),
        "pads" => Message::Pads(next()?.split(',').filter_map(|n| n.parse().ok()).collect()),
        "unplugged" => Message::Unplugged(next()?.parse().ok()?),
        t @ ("touch" | "touch2") => Message::Touch {
            screen: (t == "touch2") as usize,
            id: next()?.parse().ok()?,
            phase: next()?.chars().next()?,
            x: next()?.parse().ok()?,
            y: next()?.parse().ok()?,
        },
        "file" => Message::File(next()?.into()),
        "text" => Message::Text(next()?.into()),
        "tree" => Message::Tree(next()?.into()),
        "library" => {
            let (root, mut all) = (next()?.to_string(), vec![]);
            while let (Some(d), Some(f), Some(s)) = (next(), next(), next()) {
                all.push((d.into(), f.into(), s.into()));
            }
            Message::Library(root, all)
        }
        _ => return None,
    })
}

/// Demande quelque chose à l'activité : `pick`, `text`, `copy`, `export`, `second`, `buzz`, `update`, `fail` ou `quit`.
pub fn ask(command: &str, arg: &str) {
    let ctx = ndk_context::android_context();
    // SAFETY : pointeurs fournis par Android, valables tant que l'activité existe.
    let r = unsafe { jni::JavaVM::from_raw(ctx.vm().cast()) }.attach_current_thread(|env| -> jni::errors::Result<()> {
        // SAFETY : idem ; l'objet est emprunté, jamais libéré ici.
        let activity = unsafe { JObject::from_raw(env, ACTIVITY.load(std::sync::atomic::Ordering::Relaxed).cast()) };
        let (c, a) = (env.new_string(command)?, env.new_string(arg)?);
        env.call_method(&activity, jni::jni_str!("ask"), jni::jni_sig!("(Ljava/lang/String;Ljava/lang/String;)V"),
            &[JValue::Object(&c), JValue::Object(&a)])?;
        Ok(())
    });
    if let Err(e) = r {
        crate::log(&format!("appel Java {command} : {e}"));
    }
}

/// Demande un fichier à Java : son chemin, ou la raison de l'échec.
fn given(method: &'static jni::strings::JNIStr, arg: &str) -> Result<String, String> {
    let ctx = ndk_context::android_context();
    // SAFETY : comme dans `ask`.
    let r = unsafe { jni::JavaVM::from_raw(ctx.vm().cast()) }.attach_current_thread(|env| -> jni::errors::Result<String> {
        // SAFETY : idem ; l'objet est emprunté, jamais libéré ici.
        let activity = unsafe { JObject::from_raw(env, ACTIVITY.load(std::sync::atomic::Ordering::Relaxed).cast()) };
        let a = env.new_string(arg)?;
        let r = env.call_method(&activity, method, jni::jni_sig!("(Ljava/lang/String;)Ljava/lang/String;"), &[JValue::Object(&a)])?.l()?;
        let r = env.cast_local::<jni::objects::JString>(r)?;
        r.try_to_string(env)
    });
    // Le fichier reçu, ou « ! » et la raison.
    let r = r.map_err(|e| e.to_string())?;
    match r.strip_prefix('!') { Some(e) => Err(e.into()), None => Ok(r) }
}
/// Télécharge une adresse. Android n'offre le réseau chiffré qu'à Java.
pub fn fetch(url: &str) -> Result<Vec<u8>, String> {
    let r = given(jni::jni_str!("fetch"), url)?;
    let data = std::fs::read(&r).map_err(|e| e.to_string());
    let _ = std::fs::remove_file(&r);
    data
}
/// Copie un jeu de la bibliothèque le temps de le lire ; à effacer ensuite.
pub fn borrow(source: &str) -> Result<std::path::PathBuf, String> { given(jni::jni_str!("borrow"), source).map(Into::into) }

/// Parle à RetroAchievements : rend le code du serveur et sa réponse.
pub fn talk(url: &str, post: &str, agent: &str) -> Result<(u16, Vec<u8>), String> {
    let ctx = ndk_context::android_context();
    // SAFETY : comme dans `ask`.
    let r = unsafe { jni::JavaVM::from_raw(ctx.vm().cast()) }.attach_current_thread(|env| -> jni::errors::Result<String> {
        // SAFETY : idem ; l'objet est emprunté, jamais libéré ici.
        let activity = unsafe { JObject::from_raw(env, ACTIVITY.load(std::sync::atomic::Ordering::Relaxed).cast()) };
        let (u, p, a) = (env.new_string(url)?, env.new_string(post)?, env.new_string(agent)?);
        let r = env.call_method(&activity, jni::jni_str!("talk"), jni::jni_sig!("(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;"),
            &[JValue::Object(&u), JValue::Object(&p), JValue::Object(&a)])?.l()?;
        env.cast_local::<jni::objects::JString>(r)?.try_to_string(env)
    }).map_err(|e| e.to_string())?;
    if let Some(e) = r.strip_prefix('!') { return Err(e.into()) }
    let (code, file) = r.split_once(' ').ok_or("réponse illisible")?;
    let data = std::fs::read(file).map_err(|e| e.to_string());
    let _ = std::fs::remove_file(file);
    Ok((code.parse().map_err(|_| "réponse illisible")?, data?))
}

// --- Second écran ---

/// Surface native prêtée par Android, rendue quand plus rien ne s'en sert.
pub struct Native(std::ptr::NonNull<std::ffi::c_void>);
// SAFETY : ANativeWindow se partage entre fils, son compteur de références est atomique.
unsafe impl Send for Native {}
unsafe impl Sync for Native {}

#[link(name = "android")]
unsafe extern "C" {
    fn ANativeWindow_fromSurface(env: *mut std::ffi::c_void, surface: *mut std::ffi::c_void) -> *mut std::ffi::c_void;
    fn ANativeWindow_release(window: *mut std::ffi::c_void);
}

impl Drop for Native {
    fn drop(&mut self) {
        // SAFETY : la référence prise dans `surface_changed`, rendue une seule fois.
        unsafe { ANativeWindow_release(self.0.as_ptr()) }
    }
}

#[derive(Clone)]
pub struct SecondSurface { pub native: Arc<Native>, pub size: (u32, u32), pub version: u64 }

impl SecondSurface {
    pub fn target(&self) -> wgpu::SurfaceTargetUnsafe {
        use wgpu::rwh::{AndroidDisplayHandle, AndroidNdkWindowHandle};
        wgpu::SurfaceTargetUnsafe::RawHandle {
            raw_display_handle: Some(AndroidDisplayHandle::new().into()),
            raw_window_handle: AndroidNdkWindowHandle::new(self.native.0).into(),
        }
    }
}

static SECOND: Mutex<Option<SecondSurface>> = Mutex::new(None);
/// Vrai tant que Rust dessine sur la surface.
static BUSY: Mutex<bool> = Mutex::new(false);
static FREED: Condvar = Condvar::new();

fn locked<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Surface disponible, s'il y en a une. La prendre engage à appeler `second_released`.
pub fn second() -> Option<SecondSurface> {
    let mut busy = locked(&BUSY);
    let s = locked(&SECOND).clone();
    if s.is_some() {
        *busy = true;
    }
    s
}
pub fn second_released() {
    *locked(&BUSY) = false;
    FREED.notify_all();
}

/// Appelée par Java quand la surface apparaît ou change de taille.
///
/// # Safety
/// `env` et `surface` sont ceux de l'appel JNI en cours.
pub unsafe fn surface_changed(env: *mut std::ffi::c_void, surface: *mut std::ffi::c_void, size: (u32, u32)) {
    // SAFETY : garantie par l'appelant.
    let Some(w) = std::ptr::NonNull::new(unsafe { ANativeWindow_fromSurface(env, surface) }) else { return };
    static VERSION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let mut s = locked(&SECOND);
    match &mut *s {
        // Même surface : seule la taille change. La nouvelle référence est rendue aussitôt.
        Some(old) if old.native.0 == w => {
            old.size = size;
            drop(Native(w));
        }
        s => {
            let version = VERSION.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            *s = Some(SecondSurface { native: Arc::new(Native(w)), size, version });
        }
    }
}

/// Java va détruire la surface : on attend que Rust l'ait lâchée, mais pas indéfiniment.
pub fn surface_lost() {
    // Dans l'ordre de `second`, sinon les deux fils pourraient s'attendre.
    let busy = locked(&BUSY);
    *locked(&SECOND) = None;
    let _ = FREED.wait_timeout_while(busy, std::time::Duration::from_millis(600), |b| *b);
}

/// Demande à Java d'ouvrir ou de fermer l'affichage du bas. Sans effet si rien ne change.
pub fn want_second(on: bool) {
    static LAST: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(2);
    if LAST.swap(on as u8, std::sync::atomic::Ordering::Relaxed) != on as u8 {
        ask("second", if on { "1" } else { "0" });
    }
}

pub fn log(text: &str) {
    #[link(name = "log")]
    unsafe extern "C" {
        fn __android_log_write(level: i32, tag: *const std::ffi::c_char, text: *const std::ffi::c_char) -> i32;
    }
    const WARN: i32 = 5;
    if let Ok(t) = std::ffi::CString::new(text.replace('\0', "")) {
        // SAFETY : deux chaînes C valides pendant l'appel.
        unsafe { __android_log_write(WARN, c"multiemurust".as_ptr(), t.as_ptr()) };
    }
}

/// Nom du bouton, le même que sur PC. Codes de `android.view.KeyEvent`.
pub fn pad_name(code: i32) -> Option<&'static str> {
    Some(match code {
        19 => "DPadUp", 20 => "DPadDown", 21 => "DPadLeft", 22 => "DPadRight",
        96 => "South", 97 => "East", 98 => "C", 99 => "West", 100 => "North", 101 => "Z",
        102 => "LeftTrigger", 103 => "RightTrigger", 104 => "LeftTrigger2", 105 => "RightTrigger2",
        106 => "LeftThumb", 107 => "RightThumb", 108 => "Start", 109 => "Select", 110 => "Mode",
        _ => return None,
    })
}

pub fn key_code(code: i32) -> Option<winit::keyboard::KeyCode> {
    use winit::keyboard::KeyCode::*;
    const LETTERS: [winit::keyboard::KeyCode; 26] = [
        KeyA, KeyB, KeyC, KeyD, KeyE, KeyF, KeyG, KeyH, KeyI, KeyJ, KeyK, KeyL, KeyM,
        KeyN, KeyO, KeyP, KeyQ, KeyR, KeyS, KeyT, KeyU, KeyV, KeyW, KeyX, KeyY, KeyZ,
    ];
    const DIGITS: [winit::keyboard::KeyCode; 10] = [Digit0, Digit1, Digit2, Digit3, Digit4, Digit5, Digit6, Digit7, Digit8, Digit9];
    const F: [winit::keyboard::KeyCode; 12] = [F1, F2, F3, F4, F5, F6, F7, F8, F9, F10, F11, F12];
    Some(match code {
        // Le geste ou bouton « retour » ouvre le menu, comme Échap sur PC.
        4 | 111 => Escape,
        7..=16 => DIGITS[code as usize - 7],
        29..=54 => LETTERS[code as usize - 29],
        131..=142 => F[code as usize - 131],
        19 => ArrowUp, 20 => ArrowDown, 21 => ArrowLeft, 22 => ArrowRight,
        59 => ShiftLeft, 60 => ShiftRight, 61 => Tab, 62 => Space, 66 => Enter, 67 => Backspace,
        113 => ControlLeft, 114 => ControlRight,
        _ => return None,
    })
}

/// Déplie les shaders fournis avec l'application, une seule fois par version.
fn install_shaders(app: AndroidApp, root: std::path::PathBuf) {
    let run = move || -> Result<(), String> {
        let (dir, done) = (root.join("shaders"), root.join("shaders").join(".version"));
        let version = env!("CARGO_PKG_VERSION");
        if std::fs::read_to_string(&done).is_ok_and(|v| v == version) {
            return Ok(());
        }
        let Some(mut asset) = app.asset_manager().open(c"shaders.zip") else { return Ok(()) };
        let mut data = vec![];
        std::io::Read::read_to_end(&mut asset, &mut data).map_err(|e| e.to_string())?;
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(data)).map_err(|e| e.to_string())?;
        zip.extract(&dir).map_err(|e| e.to_string())?;
        std::fs::write(done, version).map_err(|e| e.to_string())
    };
    std::thread::spawn(move || {
        if let Err(e) = run() {
            log(&format!("shaders : {e}"));
        }
    });
}

pub fn main(app: AndroidApp) {
    // Seconde fenêtre dans le même processus : `RestartActivity` prend le relais.
    static USED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if USED.swap(true, std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    ACTIVITY.store(app.activity_as_ptr(), std::sync::atomic::Ordering::Relaxed);
    // Où `MainActivity.keepDriver` met le pilote Turnip de côté. SAFETY : aucun autre fil ne lit encore ces réglages.
    if let Some(d) = app.internal_data_path() { unsafe { std::env::set_var("MER_PILOTE", d.join("pilote")) } }
    let root = app.external_data_path().or(app.internal_data_path()).unwrap_or_default();
    crate::log_panics(root.clone());
    install_shaders(app.clone(), root.clone());
    let dirs = Dirs { root };
    // `ACTIVITY` appartient à l'application : elle doit vivre jusqu'au dernier message.
    let alive = app.clone();
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let cfg = Config::load(&dirs)?;
        crate::window::run(Args::default(), dirs, cfg, app)
    }));
    match r.unwrap_or_else(|_| Err("Erreur interne. Les détails sont dans crash.txt.".into())) {
        Ok(()) => ask("quit", ""),
        Err(e) => {
            log(&e);
            ask("fail", &e);
        }
    }
    drop(alive);
}

#[cfg(test)]
mod tests {}
