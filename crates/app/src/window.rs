//! Fenêtre : cadence, raccourcis, menu et affichage.

use crate::audio::{Audio, Mix};
use crate::bezel;
use crate::config::{Config, Dirs, Scope};
use crate::game::Game;
use crate::input::Inputs;
use crate::launch::Launch;
use crate::ui::{self, Action, BrowseFor, Canvas, Images, Look, TextFor, dash::{self, Dash}, menu::{self, Key, Menu}};
use crate::touch::{Spot, Touch};
use crate::video::{self, Gpu, Place, Renderer};
use crate::Args;
use emu_core::{Pointer, Settings, Value};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, TouchPhase, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::PhysicalKey;
use winit::window::{Fullscreen, Window, WindowId};

/// Une fenêtre ou un écran, et l'interface dessinée dessus.
struct Pane {
    // La surface doit disparaître avant sa fenêtre.
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    canvas: Canvas,
    /// Depuis quand la surface refuse de donner une image.
    failing: Option<Instant>,
    /// La surface est réglée. Dessiner sans cela arrêterait le programme.
    ready: bool,
    window: Option<Arc<Window>>,
}

struct Second {
    pane: Pane,
    /// Sert quand le jeu s'affiche ici.
    renderer: Renderer,
    /// Prochain dessin : le compagnon n'a pas besoin de 60 images par seconde.
    next: Instant,
    /// Surface d'Android d'où il vient.
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    version: u64,
    /// Gardée tant que la surface sert ; après elle dans l'ordre de destruction.
    #[cfg(target_os = "android")]
    _native: Option<Arc<crate::android::Native>>,
}

struct Screen {
    second: Option<Second>,
    main: Pane,
    renderer: Renderer,
    gpu: Gpu,
    adapter: wgpu::Adapter,
    instance: wgpu::Instance,
}

impl Screen {
    fn window(&self) -> &Arc<Window> {
        self.main.window.as_ref().expect("la fenêtre principale existe toujours")
    }
}

/// Ce qu'un écran montre.
#[derive(Clone, Copy, PartialEq)]
struct Role {
    /// Écran principal : menu, messages, commandes tactiles.
    main: bool,
    game: bool,
    dash: Option<DashAt>,
    /// Écran du bas pendant le menu : le détail de la ligne choisie.
    detail: bool,
    /// Écran du haut, quand l'autre complète le menu.
    helped: bool,
}
#[derive(Clone, Copy, PartialEq)]
enum DashAt { Whole, Side }

/// Le jeu désigné sur l'accueil. Ses fichiers sont lus en fond, une fois le choix
/// posé : sur une carte mémoire, les ouvrir à chaque pas ferait des à-coups.
type Tells = Vec<(&'static str, companion::Icon)>;
struct Picked {
    source: String,
    recent: Option<crate::recents::Recent>,
    past: Vec<crate::moments::Moment>,
    since: Instant,
    /// Ce que le compagnon en montrera.
    tells: Tells,
    job: Option<std::sync::mpsc::Receiver<(Option<crate::recents::Recent>, Vec<crate::moments::Moment>, Tells)>>,
    known: bool,
}

/// Temps passé sur un jeu avant de lire ses fichiers.
const SETTLED: Duration = Duration::from_millis(90);
/// Après un geste, l'interface se dessine en continu pendant ce temps.
const AWAKE: Duration = Duration::from_millis(350);
/// Au repos, elle se redessine quand même de temps en temps : l'heure tourne, une recherche avance.
const RESTING: Duration = Duration::from_millis(500);

/// Direction tenue dans le menu : elle se répète.
struct Repeat { name: String, next: Instant, count: u32 }

/// Quatre images environ, de quoi laisser le jeu voir la gâchette.
const SHORTEST_CLICK: Duration = Duration::from_millis(70);
/// Durée d'affichage d'un message.
const SHOWN: Duration = Duration::from_secs(5);

/// Transforme un plantage en erreur ordinaire. Les détails sont dans `crash.txt`.
fn guard<T>(f: impl FnOnce() -> T) -> Result<T, String> {
    catch_unwind(AssertUnwindSafe(f)).map_err(|_| "Ce jeu a fait planter l'émulateur (détails dans crash.txt)".into())
}

pub struct App {
    args: Args,
    dirs: Dirs,
    cfg: Config,
    settings: Settings,
    game: Option<Game>,
    screen: Option<Screen>,
    /// Shaders qui ont bloqué la carte graphique, écartés jusqu'à la fermeture.
    blocked: HashSet<PathBuf>,
    inputs: Inputs,
    touch: Touch,
    /// Boutons tenus depuis le compagnon, en rafale, et quand il l'a dit.
    pressed: (u32, u32, Instant),
    /// Ce qu'attend une boîte d'Android encore ouverte.
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    picking: Option<BrowseFor>,
    writing: TextFor,
    audio: Option<Audio>,
    audio_retry: Instant,
    menu: Menu,
    menu_open: bool,
    /// Ouverture du tiroir, de 0 à 1.
    slide: f32,
    /// Taille de l'écran du haut, en pixels.
    whole: (u32, u32),
    repeat: Option<Repeat>,
    dash: Dash,
    favorites: Vec<String>,
    /// Derniers jeux ouverts, le plus récent d'abord.
    recents: Vec<std::path::PathBuf>,
    /// Les mêmes, avec leur image, pour l'accueil. `None` : à relire.
    shown: Option<Vec<crate::recents::Recent>>,
    /// Dernier jeu de chaque étagère, relu en même temps.
    lasts: Vec<Option<(usize, crate::recents::Recent)>>,
    /// Les nouveaux jeux ont été cherchés ; et combien il y en avait, tant que la réponse n'est pas là.
    looked: bool,
    before: Option<usize>,
    /// Moments du jeu mis en avant sur l'accueil.
    library: crate::library::Library,
    covers: crate::covers::Covers,
    updates: crate::update::Updates,
    stats: crate::stats::Stats,
    trades: crate::trade::Trades,
    cheevos: crate::cheevos::Cheevos,
    mine: crate::mine::Mine,
    /// Jeu qu'on règle sans le lancer : son titre et sa console.
    target: Option<(String, &'static emu_core::System)>,
    /// Jeu montré en bas.
    picked: Option<Picked>,
    /// Jusqu'à quand dessiner en continu, et dernier dessin.
    awake: Instant,
    drawn: Instant,
    /// Charge de l'appareil, et s'il est branché.
    battery: Option<(u8, bool)>,
    by_touch: bool,
    /// L'écran d'Android a l'ordre de rester allumé.
    #[cfg(target_os = "android")]
    lit: bool,
    /// Profil de vitesse demandé à la console.
    #[cfg(target_os = "android")]
    power: &'static str,
    /// Images de chaque écran.
    images: [Images; 2],
    /// Le bouton Rembobiner du compagnon est tenu.
    rewinding: bool,
    last_map: Instant,
    /// Image à laquelle la dernière sauvegarde de secours a été faite.
    backup_at: u32,
    /// Doigts posés sur l'interface plutôt que sur le jeu.
    fingers: HashSet<u64>,
    paused: bool,
    focused: bool,
    message: Option<(String, Instant, bool)>,
    clock: Instant,
    /// Temps d'émulation dû, en secondes.
    owed: f64,
    /// Part du temps d'une image que prend le calcul du jeu, lissée ; et si l'on affiche sans attendre l'écran.
    strain: f32,
    /// Temps passé à afficher depuis la dernière image du jeu ; et ce que l'application ajoute à chaque image, lissé, en secondes.
    drawing: Duration,
    beside: f32,
    hurry: (bool, Instant),
    last_flush: Instant,
    /// Dernier réglage changé, pas encore enregistré.
    unsaved: Option<Instant>,
    screenshot: bool,
    postcard: bool,
    /// Vidéo en préparation.
    clip: Option<std::sync::mpsc::Receiver<Result<PathBuf, String>>>,
    /// Avance rapide restée active, en mode bascule.
    fast: bool,
    step_one: bool,
    pointer: Option<(f64, f64)>,
    clicked: bool,
    /// Doigt qui vise.
    aiming: Option<u64>,
    /// Dernier appui, et jusqu'à quand il compte : plus court qu'une image, il serait perdu.
    shot: Option<((f64, f64), Instant)>,
    /// Images émulées depuis `fps_since`, et dernier résultat affiché.
    fps: (u32, Instant, f64),
    /// Le jeu en cours, tel qu'il a été lancé.
    launch: Launch,
    /// Ouverture refusée, à reprendre si le bios qui manquait arrive.
    failed: Option<Launch>,
    quit: bool,
    fatal: Option<String>,
}

pub fn run(
    args: Args, dirs: Dirs, cfg: Config,
    #[cfg(target_os = "android")] app: winit::platform::android::activity::AndroidApp,
) -> Result<(), String> {
    let mut builder = EventLoop::builder();
    #[cfg(target_os = "android")]
    winit::platform::android::EventLoopBuilderExtAndroid::with_android_app(&mut builder, app);
    let events = builder.build().map_err(|e| e.to_string())?;
    events.set_control_flow(ControlFlow::Poll);
    let mut app = App::new(args, dirs, cfg);
    let r = events.run_app(&mut app).map_err(|e| e.to_string());
    app.close_game();
    app.save_settings();
    r.and(app.fatal.map_or(Ok(()), Err))
}

impl App {
    pub fn new(args: Args, dirs: Dirs, cfg: Config) -> Self {
        let now = Instant::now();
        let favorites = std::fs::read_to_string(dirs.sub("shaders-favoris.txt")).unwrap_or_default().lines().map(String::from).collect();
        let library = crate::library::Library::load(&dirs.root);
        let recents = std::fs::read_to_string(dirs.sub("derniers-jeux.txt")).unwrap_or_default().lines().map(std::path::PathBuf::from).filter(|p| library.source(p).is_some()).collect();
        let mut menu = Menu::new();
        crate::lang::choose(cfg.effective().text("ui.lang"));
        if cfg.effective().text("home.start") == "games" && !library.shelves.is_empty() { menu.home().games_tab(&library) }
        Self {
            lasts: vec![], looked: false, before: None, library, covers: crate::covers::Covers::load(&dirs.root), updates: crate::update::Updates::load(&dirs.root), stats: crate::stats::Stats::load(dirs.sub("temps")), trades: crate::trade::Trades::new(dirs.sub("avant-echange")),
            // Un faux site, pour les essais seulement.
            cheevos: crate::cheevos::Cheevos::load(&dirs.root, args.rehearse.as_ref().and_then(|_| std::env::var("SUCCES_ESSAI").ok())), mine: crate::mine::Mine::load(dirs.root.join("a-ma-facon.txt")), target: None, picked: None, awake: now + AWAKE, drawn: now, battery: None, by_touch: false,
            #[cfg(target_os = "android")]
            lit: false,
            #[cfg(target_os = "android")]
            power: "",
            recents, shown: None, settings: cfg.effective(), args, dirs, cfg, game: None, screen: None, blocked: HashSet::new(), inputs: Inputs::new(),
            touch: Touch::default(), pressed: (0, 0, now), picking: None, writing: TextFor::Profile, audio: None, audio_retry: now, menu,
            menu_open: true, slide: 0.0, whole: (16, 9), repeat: None, dash: Dash::default(), favorites, images: Default::default(),
            rewinding: false, last_map: now, backup_at: 0, fingers: HashSet::new(), paused: false, focused: true, message: None, clock: now,
            owed: 0.0, strain: 0.0, drawing: Duration::ZERO, beside: 0.0, hurry: (false, now), last_flush: now, unsaved: None, screenshot: false, postcard: false, clip: None, fast: false, step_one: false, pointer: None,
            clicked: false, aiming: None, shot: None, fps: (0, now, 0.0), launch: Launch::default(), failed: None, quit: false, fatal: None,
        }
    }

    /// Quelque chose vient de changer : on redessine.
    fn stir(&mut self) {
        self.awake = Instant::now() + AWAKE;
    }

    /// Un jeu à la limite de l'appareil ne doit pas perdre de temps à attendre l'écran.
    /// Vrai s'il n'y a rien de neuf à montrer pour l'instant.
    fn eager(&mut self, fresh: bool) -> bool {
        let playing = self.game.is_some() && !self.menu_open && !self.paused;
        let want = playing && self.settings.bool("video.vsync") && self.strain > if self.hurry.0 { 0.5 } else { 0.75 };
        // Ce réglage prend un instant : pas plus d'une fois toutes les quelques secondes, sauf pour revenir au menu.
        if want != self.hurry.0 && (!playing || self.hurry.1.elapsed() > Duration::from_secs(4)) && let Some(s) = &mut self.screen {
            self.hurry = (want, Instant::now());
            if want { s.main.set_eager(&s.gpu, &s.adapter) } else { s.main.set_vsync(&s.gpu, &s.adapter, self.settings.bool("video.vsync")) }
        }
        let wait = self.hurry.0 && playing && !fresh && self.message.is_none();
        if wait { std::thread::sleep(Duration::from_millis(1)) }
        wait
    }

    /// Dans les menus, rien ne bouge la plupart du temps. Redessiner la même image
    /// soixante fois par seconde viderait la batterie pour rien.
    fn still(&self) -> bool {
        let Some(sc) = &self.screen else { return false };
        let at_rest = |p: &Pane, r: &Renderer| p.failing.is_none() && p.canvas.resting() && !r.loading();
        (self.game.is_none() || self.menu_open || self.paused && !self.step_one)
            && Instant::now() > self.awake && self.drawn.elapsed() < RESTING
            && self.slide == if self.menu_open { 1.0 } else { 0.0 }
            && self.repeat.is_none() && !self.screenshot && !self.postcard && self.clip.is_none() && !self.trades.busy()
            && self.message.as_ref().is_none_or(|m| m.1.elapsed() > SHOWN)
            && self.picked.as_ref().is_none_or(|p| p.known)
            && !self.images.iter().any(Images::waiting)
            && at_rest(&sc.main, &sc.renderer) && sc.second.as_ref().is_none_or(|s| at_rest(&s.pane, &s.renderer))
    }

    /// Une erreur : toujours montrée.
    fn say(&mut self, text: impl Into<String>) {
        self.message = Some((text.into(), Instant::now(), true));
    }
    /// Simple information, que l'utilisateur peut masquer.
    fn tell(&mut self, text: impl Into<String>) {
        if self.settings.bool("video.messages") {
            self.message = Some((text.into(), Instant::now(), false));
        }
    }
    fn check(&mut self, r: Result<(), String>) {
        if let Err(e) = r {
            self.say(e);
        }
    }

    fn show_menu(&mut self, on: bool) {
        let on = on || self.game.is_none();
        if on && !self.menu_open {
            self.menu.opened();
            self.stats.refresh();
        }
        self.menu_open = on;
    }

    fn make_clip(&mut self) {
        if self.clip.is_some() { return }
        self.clip = self.game.as_ref().and_then(|g| g.clip());
        match self.clip {
            Some(_) => { self.show_menu(false); self.tell("Clip en préparation…") }
            None => self.say("Allumez d'abord « Garder les 30 dernières secondes », dans l'onglet Aides de jeu."),
        }
    }

    fn read_teams(&mut self) {
        let s = self.cfg.effective();
        let saves = match s.text("dir.saves") { "" => self.dirs.sub("saves"), p => p.into() };
        self.trades.read(&self.library, &saves);
    }

    fn close_game(&mut self) {
        self.cheevos.close();
        if let Some(mut g) = self.game.take() {
            g.keep_time();
            self.stats.save();
            if self.settings.bool("map.keep") {
                g.keep_map(true);
            }
            let mut r = g.flush_save();
            if self.settings.bool("emu.auto_state") {
                r = r.and(g.save_state("auto"));
            }
            if let Err(e) = &r {
                crate::log(&e);
            }
            self.check(r);
            self.shown = None;
            self.stats.refresh();
        }
    }

    fn keep_recents(&mut self) {
        self.shown = None;
        let text: String = self.recents.iter().map(|p| format!("{}\n", p.display())).collect();
        if let Err(e) = crate::config::write_atomic(&self.dirs.sub("derniers-jeux.txt"), text.as_bytes()) {
            crate::log(&format!("derniers jeux : {e}"));
        }
    }

    /// Un autre jeu, ouvert à la main : le profil en cours reste actif.
    fn open_file(&mut self, path: &Path) {
        if let Some(system) = crate::game::install_firmware(path, &self.dirs.sub("bios")) {
            match self.failed.take() {
                Some(l) => self.open_game(l),
                None => self.tell(format!("Bios installé : {system}")),
            }
            return;
        }
        let profile = self.cfg.profile().map(String::from);
        self.open_game(Launch { rom: Some(path.into()), profile, ..Default::default() });
    }

    /// Relance le jeu en cours avec ce fichier IPS, UPS ou BPS.
    fn open_patched(&mut self, patch: std::path::PathBuf) {
        self.open_game(Launch { patch: Some(patch), state: None, ..self.launch.clone() });
    }

    /// Lance un jeu de la bibliothèque. Sous Android, Java ouvre d'abord le fichier.
    fn play(&mut self, source: String, options: Vec<(&'static str, String)>) {
        let source = if source.starts_with("content:") { source } else { self.library.source(Path::new(&source)).unwrap_or(source) };
        let source = self.library.disc_left(source, &self.dirs.sub("temps"));
        let profile = self.cfg.profile().map(String::from);
        #[cfg(target_os = "android")]
        if source.starts_with("content:") {
            let mut m = source;
            for (k, v) in options.into_iter().map(|(k, v)| (k, v)).chain(profile.map(|p| ("profile", p))) {
                m += &format!("\u{1f}{k}\u{1f}{v}");
            }
            return crate::android::ask("open", &m);
        }
        let mut l = Launch { rom: Some(source.into()), profile, ..Default::default() };
        options.iter().for_each(|(k, v)| l.accept(k, v));
        self.open_game(l);
    }

    /// Les disques d'un jeu : ceux de la bibliothèque, sinon ceux rangés à côté de lui.
    fn discs_of(&self, path: &Path, name: &str) -> Vec<(u32, String)> {
        if let Some((_, g)) = self.library.from(path, name).filter(|g| g.1.discs.len() > 1) {
            return g.discs.clone();
        }
        let mut out: Vec<_> = path.parent().and_then(|d| std::fs::read_dir(d).ok()).into_iter().flatten().flatten().map(|e| e.path())
            .filter(|p| p.extension() == path.extension() && crate::game::title_of(p) == name)
            .filter_map(|p| Some((crate::game::split_disc(&p.file_stem()?.to_string_lossy()).1?, p.to_string_lossy().into_owned()))).collect();
        out.sort();
        out
    }

    /// Met le disque suivant ; s'il est inconnu, demande où il est.
    fn change_disc(&mut self) {
        let Some(g) = &self.game else { return };
        let Some((_, source)) = g.next_disc().cloned() else { return self.browse(&["chd", "cue"], BrowseFor::Disc) };
        #[cfg(target_os = "android")]
        if source.starts_with("content:") {
            return crate::android::ask("disc", &source);
        }
        let source = crate::game::origin(Path::new(&source)).unwrap_or(source);
        self.insert(source.into());
    }
    fn insert(&mut self, path: PathBuf) {
        let Some(g) = &mut self.game else { return };
        match g.insert(&path) {
            Ok(()) => {
                self.cheevos.disc(&path);
                let t = g.disc.map_or("Disque changé".into(), |n| format!("Disque {n} dans la console"));
                self.launch.rom = Some(path);
                self.show_menu(false);
                self.tell(t);
            }
            Err(e) => self.say(e),
        }
    }

    /// Règle un jeu, son dossier ou sa console, sans le lancer.
    fn configure(&mut self, launch: &Launch) -> Result<(), String> {
        let path = launch.rom.as_deref().ok_or("aucun jeu à régler")?;
        let (system, name) = crate::game::identify(path, launch.system.as_deref())?;
        self.close_game();
        self.save_settings();
        let folder = crate::config::folder_of(path);
        let level = launch.configure.as_deref().unwrap_or("game");
        self.cfg.forced.clear();
        self.cfg.open_game(system.info.id, if level == "game" { &name } else { "" }, folder.as_deref().filter(|_| level != "system"), system.info.settings)?;
        self.lone(system.info.id);
        let scope = match level { "system" => Scope::System, "folder" if self.cfg.has_scope(Scope::Folder) => Scope::Folder, "folder" => return Err("Dossier de ce jeu inconnu".into()), _ => Scope::Game };
        let title = match scope { Scope::Game => name, Scope::Folder => format!("Dossier {}", self.cfg.folder()), _ => system.info.name.into() };
        self.target = Some((title, system));
        self.apply();
        self.menu.aim(scope);
        self.show_menu(true);
        Ok(())
    }

    /// Dit si cette console n'a qu'un dossier de jeux.
    fn lone(&mut self, system: &str) {
        self.cfg.one = self.library.shelves.iter().filter(|s| s.system == system).count() < 2;
    }

    /// Prend ce que la bibliothèque et les jaquettes ont trouvé en fond.
    fn follow_library(&mut self) {
        // Une seule fois, et jamais pendant une partie.
        if !self.looked && self.game.is_none() && self.args.rehearse.is_none() {
            self.looked = true;
            if self.settings.bool("home.scan") && !self.library.shelves.is_empty() {
                self.before = Some(self.library.count());
                self.library.scan();
            }
        }
        if let Some(r) = self.library.poll() {
            self.told(r);
            self.stir();
        }
        let resting = self.menu_open || self.paused;
        for (text, good) in self.cheevos.poll(self.game.as_ref().map(|g| g.core.as_ref()), resting) {
            if good { self.tell(text) } else { self.say(text) }
            self.stir();
        }
        // Seulement à l'accueil : l'installation ferme l'application.
        if self.game.is_none() && self.args.rehearse.is_none() {
            if self.settings.bool("home.update") { self.updates.first() }
            if let Some(n) = self.updates.due() && let Some(t) = self.updates.propose(&n) { self.tell(t) }
        }
        self.trades.poll();
        if let Some(r) = self.clip.as_ref().and_then(|c| c.try_recv().ok()) {
            self.clip = None;
            match r {
                #[cfg(target_os = "android")]
                Ok(p) => crate::android::ask("share", &p.to_string_lossy()),
                #[cfg(not(target_os = "android"))]
                Ok(p) => self.tell(format!("Clip : {}", p.display())),
                Err(e) => self.say(e),
            }
        }
        if let Some((text, good)) = self.updates.poll() {
            if good { self.tell(text) } else { self.say(text) }
            self.stir();
        }
        match self.covers.poll() {
            Some(Ok(t)) => self.tell(t),
            Some(Err(e)) => self.say(e),
            None => {}
        }
    }
    fn told(&mut self, r: Result<usize, String>) {
        // Cherchés sans qu'on le demande : seule une nouveauté mérite un message.
        if let Some(n) = self.before {
            if !self.library.busy() { self.before = None }
            let now = self.library.count();
            if now == n { return }
            (self.picked, self.shown) = (None, None);
            if now > n {
                self.before = self.before.map(|_| now);
                self.tell(match now - n { 1 => "1 nouveau jeu".into(), k => format!("{k} nouveaux jeux") });
            }
            return;
        }
        (self.picked, self.shown) = (None, None);
        match r {
            Ok(0) => self.say("Aucun jeu reconnu dans ce dossier"),
            Ok(n) => self.tell(format!("{n} jeu{} dans la bibliothèque", if n > 1 { "x" } else { "" })),
            Err(e) => self.say(e),
        }
    }

    fn open_game(&mut self, launch: Launch) {
        if launch.configure.is_some() {
            let r = self.configure(&launch);
            return self.check(r);
        }
        self.close_game();
        self.save_settings();
        (self.target, self.picked) = (None, None);
        let opened = guard(|| Game::open(&launch, &self.dirs, &mut self.cfg)).and_then(|r| r);
        match opened {
            Ok(mut g) => {
                self.lone(g.system.info.id);
                if g.disc.is_some() && let Some(p) = &launch.rom {
                    g.discs = self.discs_of(p, &g.name);
                }
                self.settings = self.cfg.effective();
                crate::lang::choose(self.settings.text("ui.lang"));
                let left = if self.settings.bool("emu.auto_state") { g.resume_from() } else { None };
                let auto = launch.state.is_none() && left.is_some();
                if launch.state.as_deref() == Some("none") && let Some(s) = left {
                    g.keep_left(s);
                }
                if let Some(slot) = launch.state.as_deref().or(left).filter(|s| *s != "none") {
                    g.slot = slot.parse().unwrap_or(0);
                    let r = if slot == "last" { g.load_last() } else { g.load_state(slot) };
                    g.resumed = r.is_ok();
                    if auto && r.is_ok() {
                        self.tell(if left == Some("auto") { "Partie reprise où vous l'aviez laissée" } else { "Partie reprise à la dernière copie de secours" });
                    }
                    self.check(r);
                }
                match (&g.patched, g.cheats.active()) {
                    (Some(p), _) => self.tell(format!("Modification appliquée : {p}")),
                    (_, 0) => {}
                    (_, n) => self.tell(format!("Codes de triche actifs : {n}")),
                }
                if let Some(e) = g.ignored.first() {
                    g.ignored.iter().for_each(|e| crate::log(e));
                    self.say(format!("Option de lancement écartée : {e}"));
                }
                if let Some(p) = launch.rom.as_ref().and_then(|p| std::path::absolute(p).ok()) {
                    let title = crate::game::title_of(&p);
                    self.recents.retain(|r| *r != p && (crate::game::title_of(r) != title || r.is_file() && g.disc.is_none()));
                    self.recents.insert(0, p);
                    self.recents.truncate(crate::recents::MANY);
                    self.keep_recents();
                }
                if let Some(id) = launch.moment {
                    let r = g.load_moment(id);
                    self.check(r);
                }
                let menu = launch.menu;
                self.dash.reset();
                let first = self.settings.text("second.first").to_string();
                if let Some(t) = launch.tab.as_ref().or(Some(&first)) {
                    self.dash.open(t);
                }
                self.launch = launch;
                self.images.iter_mut().for_each(Images::clear);
                self.fast = false;
                self.backup_at = 0;
                if let Some(s) = &self.screen {
                    s.window().set_title(&format!("{} — MultiEmuRust", g.name));
                }
                if let Some(p) = &self.launch.rom { self.cheevos.open(p, self.launch.patch.clone(), g.system.info.id) }
                self.game = Some(g);
                (self.menu_open, self.paused, self.owed) = (false, false, 0.0);
                if menu {
                    self.show_menu(true);
                }
            }
            Err(e) => {
                self.failed = Some(launch);
                self.show_menu(true);
                self.say(e);
            }
        }
    }

    fn set(&mut self, scope: Scope, key: &str, v: Option<Value>) {
        self.unsaved = Some(Instant::now());
        // Un choix fait dans le menu l'emporte sur la ligne de commande.
        self.cfg.release(key);
        let r = self.cfg.set(scope, key, v);
        self.check(r);
        self.apply();
    }

    fn save_settings(&mut self) {
        self.unsaved = None;
        if let Err(e) = self.cfg.flush() {
            crate::log(&e);
            self.say(e);
        }
    }

    /// Le jeu a fait planter l'émulateur : on sauve sa mémoire et on revient au menu.
    fn crashed(&mut self, e: String) {
        if let Some(mut g) = self.game.take() {
            let saved = guard(|| g.flush_save()).and_then(|r| r).is_ok();
            self.cheevos.close();
            // Son contenu n'est plus sûr : il ne doit plus rien écrire.
            std::mem::forget(g);
            self.show_menu(true);
            self.say(format!("{e}. {}", if saved { "Sa sauvegarde est intacte." } else { "Sa sauvegarde n'a pas pu être mise à jour." }));
        }
    }

    /// Transmet au jeu et à la fenêtre les réglages qui ont changé.
    fn apply(&mut self) {
        let old = std::mem::replace(&mut self.settings, self.cfg.effective());
        crate::lang::choose(self.settings.text("ui.lang"));
        let changed = |k: &str| old.0.get(k) != self.settings.0.get(k);
        if let Some(g) = &mut self.game {
            if g.system.info.settings.iter().any(|d| changed(d.key)) {
                g.core.configure(&self.settings);
            }
            g.restyle(&self.settings);
        }
        if changed("video.vsync") && let Some(s) = &mut self.screen {
            s.main.set_vsync(&s.gpu, &s.adapter, self.settings.bool("video.vsync"));
            self.hurry = (false, Instant::now());
        }
    }

    #[cfg(target_os = "android")]
    fn add_root(&mut self) {
        crate::android::ask("tree", "");
    }
    #[cfg(not(target_os = "android"))]
    fn add_root(&mut self) {
        if BLIND.load(std::sync::atomic::Ordering::Relaxed) { return }
        if let Some(d) = rfd::FileDialog::new().pick_folder() {
            self.library.add(d.to_string_lossy().into());
        }
        self.clock = Instant::now();
    }

    #[cfg(target_os = "android")]
    fn browse(&mut self, _: &[&str], target: BrowseFor) {
        crate::android::ask("pick", if matches!(target, BrowseFor::Game | BrowseFor::Disc) { "rom" } else { "import" });
        self.picking = Some(target);
    }

    /// Ce que l'activité Java a transmis depuis la dernière image.
    #[cfg(target_os = "android")]
    fn receive(&mut self) {
        use crate::android::{self, Message};
        for m in android::take() {
            // Un stick au repos tremble un peu : cela ne réveille pas l'écran.
            let idle = matches!(&m, Message::Axes { v, .. } if v.iter().all(|a| a.abs() < 0.3)) || matches!(m, Message::Battery(..) | Message::Pads(_));
            if !idle {
                self.stir();
                match m {
                    Message::Touch { .. } => self.by_touch = true,
                    Message::Button { .. } | Message::Axes { .. } | Message::Key { .. } => self.by_touch = false,
                    _ => {}
                }
            }
            match m {
                Message::Launch(l) if l.rom.is_some() => self.open_game(l),
                Message::Launch(l) => {
                    // Lancé depuis l'accueil, au besoin avec un profil.
                    if l.profile.is_some() {
                        let r = self.cfg.use_profile(l.profile.as_deref());
                        self.check(r);
                    }
                    let r = l.set.iter().try_for_each(|t| self.cfg.force(t));
                    self.check(r);
                    self.check(l.ignored.first().map_or(Ok(()), |e| Err(e.clone())));
                    self.apply();
                }
                Message::Error(e) => self.say(e),
                Message::Note(t) => self.tell(t),
                Message::Later => self.updates.later(),
                Message::Button { pad, code, down } => {
                    self.touch.last = false;
                    if let Some(n) = android::pad_name(code) {
                        self.inputs.button(pad, n, down);
                    }
                }
                Message::Axes { pad, v } => {
                    self.touch.last &= v.iter().all(|a| a.abs() < 0.5);
                    self.inputs.axes(pad, v);
                }
                Message::Battery(level, plugged) => self.battery = Some((level, plugged)),
                Message::Pads(here) => {
                    self.touch.padded = !here.is_empty();
                    self.inputs.present(&here);
                }
                Message::Unplugged(pad) => self.inputs.unplug(pad),
                Message::Key { code, down } => {
                    if let Some(k) = android::key_code(code) {
                        self.inputs.key(k, down);
                    }
                }
                Message::Touch { screen, id, phase, x, y } => {
                    let phase = match phase {
                        'd' => TouchPhase::Started,
                        'm' => TouchPhase::Moved,
                        'u' => TouchPhase::Ended,
                        _ => TouchPhase::Cancelled,
                    };
                    self.touched(screen, id, phase, x, y);
                }
                Message::File(path) => match self.picking.take() {
                    Some(BrowseFor::Game) if !path.is_empty() => self.open_file(Path::new(&path)),
                    Some(BrowseFor::Patch) if !path.is_empty() => self.open_patched(path.into()),
                    Some(BrowseFor::Disc) if !path.is_empty() => self.insert(path.into()),
                    Some(BrowseFor::Setting(k)) if !path.is_empty() => self.set(self.menu.scope, k, Some(Value::Text(path))),
                    _ => {}
                },
                Message::Disc(path) => self.insert(path.into()),
                Message::Tree(root) => self.library.add(root),
                Message::Library(root, found) => {
                    self.library.waiting = self.library.waiting.saturating_sub(1);
                    let r = self.library.take(root, found);
                    self.told(r);
                }
                Message::Text(t) => {
                    let a = self.menu.answered(self.writing, t);
                    a.into_iter().for_each(|a| self.act(a));
                }
            }
        }
    }

    /// Un doigt sur un écran : interface, commande affichée, sinon visée du pistolet.
    fn touched(&mut self, screen: usize, id: u64, phase: TouchPhase, x: f64, y: f64) {
        let Some(sc) = &mut self.screen else { return };
        let ephase = match phase {
            TouchPhase::Started => egui::TouchPhase::Start,
            TouchPhase::Moved => egui::TouchPhase::Move,
            TouchPhase::Ended => egui::TouchPhase::End,
            TouchPhase::Cancelled => egui::TouchPhase::Cancel,
        };
        if screen == 1 {
            if let Some(s) = &mut sc.second {
                s.pane.canvas.touch(id, ephase, x, y);
                s.next = Instant::now();
            }
            return;
        }
        let whole = (sc.main.config.width, sc.main.config.height);
        let role = roles(&self.settings, sc.second.is_some(), self.game.is_some()).0;
        let play = playfield(&self.settings, role, whole);
        // Un doigt posé sur l'interface lui appartient jusqu'à ce qu'il se lève.
        if phase == TouchPhase::Started && (self.menu_open || !role.game || x as f32 > play.0) {
            self.fingers.insert(id);
        }
        if self.fingers.contains(&id) {
            sc.main.canvas.touch(id, ephase, x, y);
            if matches!(phase, TouchPhase::Ended | TouchPhase::Cancelled) {
                self.fingers.remove(&id);
            }
            return self.touch.clear();
        }
        let size = egui::vec2(play.0, play.1);
        let at = (x, y);
        let buttons = self.game.as_ref().map_or(&[][..], |g| g.system.info.buttons);
        let mut spot = None;
        match phase {
            TouchPhase::Started => spot = Some(self.touch.down(id, at, size, buttons, &self.settings)),
            TouchPhase::Moved => self.touch.moved(id, at, size, buttons, &self.settings),
            _ => self.touch.up(id),
        }
        match spot {
            Some(Some(Spot::Menu)) => {
                self.touch.clear();
                self.show_menu(true);
            }
            Some(None) => {
                self.pointer = Some(at);
                self.shot = Some((at, Instant::now() + SHORTEST_CLICK));
                self.aiming = Some(id);
            }
            _ => {}
        }
        if self.aiming == Some(id) {
            self.pointer = Some(at);
            self.clicked = matches!(phase, TouchPhase::Started | TouchPhase::Moved);
            if !self.clicked {
                self.aiming = None;
            }
        }
    }

    #[cfg(not(target_os = "android"))]
    fn browse(&mut self, ext: &[&str], target: BrowseFor) {
        if BLIND.load(std::sync::atomic::Ordering::Relaxed) { return }
        let mut d = rfd::FileDialog::new();
        let picked = if ext == ["/"] {
            d.pick_folder()
        } else {
            if target == BrowseFor::Game {
                let mut all: Vec<_> = crate::game::systems().flat_map(|s| s.info.extensions).copied().collect();
                all.push("zip");
                d = d.add_filter("Jeux", &all);
            } else {
                d = d.add_filter("Fichiers", ext);
            }
            d.pick_file()
        };
        self.clock = Instant::now();
        match (picked, target) {
            (Some(p), BrowseFor::Game) => self.open_file(&p),
            (Some(p), BrowseFor::Patch) => self.open_patched(p),
            (Some(p), BrowseFor::Disc) => self.insert(p),
            (Some(p), BrowseFor::Setting(k)) => {
                self.set(self.menu.scope, k, Some(Value::Text(p.to_string_lossy().into())))
            }
            (None, _) => {}
        }
    }

    fn act(&mut self, a: Action) {
        match a {
            Action::Browse(ext, target) => self.browse(ext, target),
            Action::Resume => self.show_menu(false),
            Action::Menu => self.show_menu(!self.menu_open),
            Action::Reset => {
                if let Some(g) = &mut self.game {
                    g.core.reset();
                    g.leaps += 1;
                    self.show_menu(false);
                }
            }
            Action::Disc => self.change_disc(),
            Action::Slot(s) => {
                if let Some(g) = &mut self.game {
                    g.slot = s;
                    self.tell(format!("Emplacement {}", s + 1));
                }
            }
            Action::Save(slot) | Action::Load(slot) => {
                let Some(g) = &mut self.game else { return };
                g.slot = slot;
                let saving = matches!(a, Action::Save(_));
                let r = if saving { g.save_state(&slot.to_string()) } else { g.load_state(&slot.to_string()) };
                match r {
                    Ok(()) => {
                        self.tell(format!("{} (emplacement {})", if saving { "Partie sauvegardée" } else { "Partie retrouvée" }, slot + 1));
                        if self.settings.bool("emu.save_resume") { self.show_menu(false) }
                    }
                    Err(e) => self.say(e),
                }
            }
            Action::Pin(p, add) => {
                if let Some(g) = &mut self.game {
                    let r = if add { g.pins.add(p) } else { g.pins.remove(p) };
                    self.check(r);
                }
            }
            Action::Keys(list) => {
                if let Some(g) = &mut self.game {
                    let r = g.keys.set(list);
                    self.check(r);
                }
            }
            Action::Press(hold, turbo) => self.pressed = (hold, turbo, Instant::now()),
            Action::Look(place) => {
                if let Some(g) = &mut self.game {
                    g.guide.look(place);
                }
            }
            Action::Home => {
                self.close_game();
                self.menu.home().top();
                let r = self.cfg.leave();
                self.check(r);
                self.apply();
                self.images.iter_mut().for_each(Images::clear);
                self.fast = false;
                if let Some(s) = &self.screen {
                    s.window().set_title("MultiEmuRust");
                }
                self.show_menu(true);
                self.menu.opened();
            }
            Action::Fresh(i) => if let Some(p) = self.recents.get(i).cloned() {
                self.play(p.to_string_lossy().into(), vec![("state", "none".into())]);
                // « Depuis le début » ne vaut que pour cette fois.
                self.launch.state = None;
            },
            Action::Play(source, options) => {
                // Un moment ou un départ à neuf ne vaut que pour cette fois.
                self.play(source, options);
                (self.launch.state, self.launch.moment) = (None, None);
            }
            Action::Love(at) => {
                let r = self.library.love(at);
                self.check(r);
            }
            Action::AddRoot => self.add_root(),
            Action::DropRoot(i) => {
                let r = self.library.remove(i);
                (self.picked, self.shown) = (None, None);
                self.check(r);
            }
            Action::Shift(from, to) => {
                let r = self.library.shift(from, to);
                if from.max(to) < self.lasts.len() {
                    let x = self.lasts.remove(from);
                    self.lasts.insert(to, x);
                }
                self.menu.home().shifted(from, to);
                self.check(r);
            }
            Action::Mine(d) => {
                let r = self.mine.apply(d);
                self.check(r);
            }
            Action::Unsort => {
                let r = self.library.unsort();
                (self.picked, self.shown) = (None, None);
                self.menu.home().forget();
                self.check(r);
            }
            Action::Rescan => self.library.scan(),
            Action::Update => self.updates.press(),
            Action::Done(system, name) => match self.stats.flip(crate::clock::today(), &system, &name) {
                Ok(on) => self.tell(format!("{} : {}", if on { "Jeu fini" } else { "Pas encore fini" }, ui::start::clean(&name))),
                Err(e) => self.say(e),
            },
            Action::Teams => self.read_teams(),
            Action::Trade(a, b) => {
                let r = if self.game.is_some() { Err(String::new()) } else { self.trades.swap(a, b) };
                match r { Ok(t) => { self.message = Some((t, Instant::now(), false)); self.read_teams() } Err(e) => self.say(e) }
            }
            Action::Untrade => {
                match self.trades.undo() { Ok(()) => self.tell("Échange annulé : les deux parties sont comme avant."), Err(e) => self.say(e) }
                self.read_teams();
            }
            Action::Covers => match self.covers.progress() {
                Some(_) => self.covers.stop(),
                None => self.covers.start(self.covers.missing(&self.library)),
            },
            Action::Letter(c) => self.menu.home().jump(&self.library, c),
            Action::Aim(id, dir) => {
                (self.shown, self.picked) = (None, None);
                let system = id.and_then(|id| crate::game::systems().find(|s| s.info.id == id));
                let dir = dir.map(|d| crate::config::real(d.into()));
                let r = match system {
                    Some(s) => self.cfg.open_game(s.info.id, "", dir.as_deref(), s.info.settings),
                    None => self.cfg.leave(),
                };
                if let Some(s) = system { self.lone(s.info.id) }
                let scope = if dir.is_some() { Scope::Folder } else { Scope::System };
                self.target = system.map(|s| (s.info.name.to_string(), s));
                self.check(r);
                self.apply();
                if id.is_some() && self.menu.page == ui::menu::Page::Game { self.menu.aim(scope) }
            }
            Action::Wipe(paths) => {
                let r = self.cfg.wipe(&paths);
                if r.is_ok() { self.tell("Remis à zéro. « Annuler » reste possible tant que MultiEmuRust est ouvert.") }
                self.check(r);
                (self.shown, self.picked) = (None, None);
                self.apply();
            }
            Action::Adopt(scope, from) => {
                let r = self.cfg.adopt(scope, &from);
                self.unsaved = Some(Instant::now());
                if r.is_ok() { self.tell("Réglages copiés") }
                self.check(r);
                self.apply();
            }
            Action::Unwipe => {
                let r = self.cfg.restore();
                if r.is_ok() { self.tell("Vos réglages sont revenus") }
                self.check(r);
                (self.shown, self.picked) = (None, None);
                self.apply();
            }
            Action::Tell(dir, system) => {
                let r = self.library.tell(dir, system);
                (self.shown, self.picked) = (None, None);
                self.check(r);
            }
            Action::Quick => {
                let Some(g) = &self.game else { return };
                let slot = if self.settings.bool("emu.slot_auto") { free_slot(&g.slots) } else { g.slot };
                self.act(Action::Save(slot));
            }
            Action::Untarget => if self.target.take().is_some() {
                (self.shown, self.picked) = (None, None);
                let r = self.cfg.leave();
                self.check(r);
                self.apply();
            },
            Action::Frontends => {
                let dir = self.dirs.sub("frontends");
                match crate::frontend::write(&dir, &self.cfg.profiles()) {
                    #[cfg(target_os = "android")]
                    Ok(_) => crate::android::ask("export", &dir.to_string_lossy()),
                    #[cfg(not(target_os = "android"))]
                    Ok(n) => self.tell(format!("{n} fichiers créés dans {}", dir.display())),
                    Err(e) => self.say(e),
                }
            }
            Action::Recent(i, open) => {
                if i >= self.recents.len() {
                    return;
                }
                if open {
                    let p = self.recents[i].clone();
                    self.play(p.to_string_lossy().into(), vec![]);
                } else {
                    self.recents.remove(i);
                    self.keep_recents();
                }
            }
            Action::Keep => if let Some(g) = &mut self.game {
                g.keep_now();
                self.tell("Moment gardé");
            },
            Action::LoadBackup(_) | Action::Moment(_) | Action::UndoLoad | Action::UndoSave => {
                let Some(g) = &mut self.game else { return };
                let (r, text) = match a {
                    Action::LoadBackup(i) => (g.load_state(crate::game::BACKUPS[i]), "Sauvegarde de secours chargée"),
                    Action::Moment(id) => (g.load_moment(id), "Retour à ce moment"),
                    Action::UndoLoad => (g.undo_load(), "Retour avant le chargement"),
                    _ => (g.undo_save(), "Ancienne sauvegarde remise en place"),
                };
                match r {
                    Ok(()) => {
                        self.tell(text);
                        self.show_menu(false);
                    }
                    Err(e) => self.say(e),
                }
            }
            Action::Erase(slot) => {
                let r = self.game.as_mut().map_or(Ok(()), |g| g.erase_state(slot));
                self.check(r);
            }
            Action::Pause => self.paused = !self.paused,
            Action::Fast => {
                self.fast = !self.fast;
                self.show_menu(false);
            }
            Action::Rewind => self.rewinding = true,
            Action::Back(seconds) => if let Some(g) = &mut self.game {
                let far = g.jump_back(seconds, &self.settings);
                self.tell(if far { format!("Retour de {seconds} secondes") } else { "Retour au plus loin gardé en mémoire".into() });
            },
            Action::Capture => {
                self.screenshot = true;
                self.show_menu(false);
            }
            Action::Cheat(d) => {
                if let Some(g) = &mut self.game {
                    let r = g.cheat(d);
                    self.check(r);
                }
            }
            Action::Order(o) => {
                if let Some(g) = &mut self.game {
                    g.guide.order(o);
                }
            }
            Action::Postcard => self.postcard = true,
            Action::Clip => self.make_clip(),
            Action::Beaten(n) => if let Some(g) = &mut self.game { g.journal.beaten(n) },
            Action::NewStory => if let Some(g) = &mut self.game { g.journal.story.restart() },
            Action::ForgetMap => {
                if let Some(g) = &mut self.game {
                    g.forget_map();
                    self.dash.reset();
                    self.tell("Carte oubliée");
                }
            }
            Action::Favorite(path) => {
                if self.favorites.contains(&path) {
                    self.favorites.retain(|f| *f != path);
                } else {
                    self.favorites.push(path);
                }
                let r = crate::config::write_atomic(&self.dirs.sub("shaders-favoris.txt"), self.favorites.join("\n").as_bytes()).map_err(|e| e.to_string());
                self.check(r);
            }
            Action::Copy(text) => {
                #[cfg(target_os = "android")]
                let r: Result<(), String> = { crate::android::ask("copy", &text); Ok(()) };
                #[cfg(not(target_os = "android"))]
                let r = arboard::Clipboard::new().and_then(|mut c| c.set_text(text)).map_err(|e| e.to_string());
                match r {
                    Ok(()) => self.tell("Commande copiée"),
                    Err(e) => self.say(e),
                }
            }
            Action::EraseProfile(name) => {
                let r = self.cfg.erase_profile(&name);
                self.check(r);
                self.launch.profile = self.cfg.profile().map(String::from);
                self.apply();
            }
            Action::Set(scope, k, v) => self.set(scope, &k, v),
            Action::Tune(k, v) => {
                // Au niveau le plus précis qui le règle déjà : ailleurs, le changement ne se verrait pas.
                let usual = if k.starts_with("audio.") || !self.cfg.has_scope(Scope::System) { Scope::Global } else { self.cfg.console() };
                let scope = [Scope::Game, Scope::Folder, Scope::System].into_iter().find(|s| self.cfg.is_set(*s, k)).unwrap_or(usual);
                self.set(scope, k, Some(v));
            }
            Action::Profile(name) => {
                let r = self.cfg.use_profile(name.as_deref());
                self.check(r);
                self.launch.profile = self.cfg.profile().map(String::from);
                self.apply();
            }
            Action::SaveProfile(name) => match self.cfg.save_profile(name.trim()) {
                Ok(()) => {
                    self.launch.profile = self.cfg.profile().map(String::from);
                    self.launch.set.clear();
                    self.cfg.forced.clear();
                    self.apply();
                    self.say(format!("Profil enregistré : {}", name.trim()));
                }
                Err(e) => self.say(e),
            },
            Action::SignIn(user, password) => {
                self.cheevos.sign_in(&user, &password);
                if self.game.is_some() { self.show_menu(false) }
            }
            Action::SignOut => self.cheevos.sign_out(),
            Action::Quit => self.quit = true,
            Action::AskText(what, now) => {
                self.writing = what;
                #[cfg(target_os = "android")]
                {
                    let (title, example) = menu::asked(what);
                    let (title, example) = (crate::lang::tr(title), crate::lang::tr(example));
                    crate::android::ask("text", &format!("{title}\u{1f}{example}\u{1f}{now}\u{1f}{}", match what { TextFor::Secret => "secret", TextFor::Login => "login", _ => "" }));
                }
                #[cfg(not(target_os = "android"))]
                {
                    let _ = now;
                    self.show_menu(true);
                    self.menu.write(what);
                }
            }
        }
    }

    fn hotkeys(&mut self) {
        for p in self.inputs.take_pressed() {
            self.stir();
            if let Some(key) = self.menu.capture {
                let pad = key.starts_with("pad.") || key.ends_with("_pad");
                if p == "key:Escape" {
                    // Échap ne peut être attribué qu'au menu lui-même ; ailleurs il efface.
                    let v = if key == "hot.menu" { p } else { String::new() };
                    self.set(self.menu.scope, key, Some(Value::Text(v)));
                } else if p.starts_with("pad:") == pad {
                    // Tenir une touche puis appuyer sur une autre enregistre les deux.
                    let combo = self.inputs.combination(&p);
                    self.set(self.menu.scope, key, Some(Value::Text(combo)));
                    self.menu.last_capture = Some(key);
                } else {
                    continue;
                }
                self.menu.capture = None;
                continue;
            }
            // Suite d'une combinaison dont le premier bouton vient d'être attribué.
            if let Some(key) = self.menu.last_capture.take() {
                let combo = self.inputs.combination(&p);
                if combo.split('+').any(|n| n == self.settings.text(key).split('+').next().unwrap_or("")) && combo.contains('+') {
                    self.set(self.menu.scope, key, Some(Value::Text(combo)));
                    self.menu.last_capture = Some(key);
                    continue;
                }
            }
            let is = |k: &str| {
                let t = self.settings.text(k);
                !t.is_empty() && self.inputs.completes(&p, t)
            };
            if is("hot.quit") || is("hot.quit_pad") {
                self.quit = true;
            } else if self.menu_open && p == "key:Escape" {
                self.menu.press(Key::Back);
            } else if is("hot.menu") || is("hot.menu_pad") {
                self.show_menu(!self.menu_open);
            } else if self.menu_open {
                self.navigate(&p);
            } else if is("hot.save") || is("hot.save_pad") {
                self.act(Action::Quick);
            } else if is("hot.load") || is("hot.load_pad") {
                self.act(Action::Load(self.game.as_ref().map_or(0, |g| g.slot)));
            } else if is("hot.slot") || is("hot.slot_pad") {
                let s = self.game.as_ref().map_or(0, |g| (g.slot + 1) % 10);
                self.act(Action::Slot(s));
            } else if is("hot.pause") || is("hot.pause_pad") {
                self.paused = !self.paused;
            } else if is("hot.frame") {
                (self.paused, self.step_one) = (true, self.paused);
            } else if is("hot.reset") {
                self.act(Action::Reset);
            } else if is("hot.mute") {
                // Pour cette partie seulement : le réglage enregistré ne bouge pas.
                let on = !self.settings.bool("audio.mute");
                self.cfg.forced.insert("audio.mute".into(), Value::Bool(on));
                self.apply();
                self.tell(if on { "Son coupé" } else { "Son rétabli" });
            } else if self.settings.bool("emu.fast_toggle") && (is("hot.fast") || is("hot.fast_pad")) {
                self.fast = !self.fast;
            } else if is("hot.screenshot") || is("hot.screenshot_pad") {
                self.screenshot = true;
            } else if is("hot.clip") || is("hot.clip_pad") {
                self.make_clip();
            } else if is("hot.shader") || is("hot.shader_pad") {
                let on = !self.settings.bool("shader.enabled");
                self.cfg.forced.insert("shader.enabled".into(), Value::Bool(on));
                self.apply();
                self.tell(if on { "Effet d'écran montré" } else { "Effet d'écran caché" });
            } else if is("hot.swap") || is("hot.swap_pad") {
                let to = if self.settings.text("second.mode") == "swap" { "companion" } else { "swap" };
                self.set(Scope::Global, "second.mode", Some(Value::Text(to.into())));
            } else if is("hot.companion") {
                let to = if self.settings.text("second.where") == "side" { "auto" } else { "side" };
                self.set(Scope::Global, "second.where", Some(Value::Text(to.into())));
            } else if is("hot.fullscreen") {
                self.toggle_fullscreen();
            }
        }
    }

    /// Commandes du menu, manette ou clavier.
    fn navigate(&mut self, p: &str) {
        let Some(k) = menu_key(p) else { return };
        // Pendant la saisie, le clavier écrit.
        if self.menu.typing() && p.starts_with("key:") && k != Key::Ok {
            return;
        }
        self.menu.boost = 1;
        self.menu.press(k);
        if matches!(k, Key::Up | Key::Down | Key::Left | Key::Right) {
            self.repeat = Some(Repeat { name: p.into(), next: Instant::now() + Duration::from_millis(320), count: 0 });
        }
    }

    fn repeat_keys(&mut self) {
        let Some(r) = &mut self.repeat else { return };
        if !self.menu_open || !self.inputs.held(&r.name) {
            self.repeat = None;
        } else if r.next <= Instant::now() {
            r.count += 1;
            r.next = Instant::now() + Duration::from_millis(if r.count > 14 { 35 } else { 65 });
            self.menu.boost = match r.count { 0..12 => 1, 12..30 => 3, _ => 8 };
            if let Some(k) = menu_key(&r.name) {
                self.menu.press(k);
            }
        }
    }

    fn toggle_fullscreen(&mut self) {
        if let Some(s) = &self.screen {
            let next = s.window().fullscreen().is_none().then_some(Fullscreen::Borderless(None));
            s.window().set_fullscreen(next);
        }
    }

    /// Souris ramenée à l'image de la console.
    fn aim(&self) -> Option<Pointer> {
        let shot = self.shot.filter(|s| Instant::now() < s.1);
        let (x, y) = shot.map(|s| s.0).or(self.pointer)?;
        let (sc, g) = (self.screen.as_ref()?, self.game.as_ref()?);
        let aspect = video::aspect(&self.settings, &g.frame);
        let role = roles(&self.settings, sc.second.is_some(), true).0;
        if !role.game {
            return None;
        }
        let (w, h) = playfield(&self.settings, role, (sc.main.config.width, sc.main.config.height));
        let (r, _) = sc.renderer.layout(&g.frame, &self.settings, aspect, w, h);
        let (x, y) = ((x as f32 - r.x) / r.w, (y as f32 - r.y) / r.h);
        let inside = (0.0..1.0).contains(&x) && (0.0..1.0).contains(&y);
        inside.then(|| g.picture.pointer(Pointer { x, y, down: self.clicked || shot.is_some() }, &g.raw))
    }

    /// Avance l'émulation selon le temps écoulé. Vrai si une image est nouvelle.
    fn advance(&mut self) -> bool {
        // Au-delà, la machine a été suspendue : on ne rattrape pas.
        let dt = self.clock.elapsed().as_secs_f64().min(0.1);
        self.clock = Instant::now();
        let stop = self.menu_open || self.paused || (!self.focused && self.settings.bool("emu.pause_unfocused"));
        let one = std::mem::take(&mut self.step_one) && !self.menu_open;
        let pointer = self.aim();
        let size = self.screen.as_ref().map(|s| {
            let p = playfield(&self.settings, roles(&self.settings, s.second.is_some(), true).0, (s.main.config.width, s.main.config.height));
            egui::vec2(p.0, p.1)
        });
        let s = &self.settings;
        let Some(g) = self.game.as_mut().filter(|_| !stop || one) else {
            self.owed = 0.0;
            return false;
        };
        let held = |k: &str| self.inputs.held(s.text(k)) || self.inputs.held(s.text(&format!("{k}_pad")));
        let fast = self.fast || !s.bool("emu.fast_toggle") && held("hot.fast");
        let back = (held("hot.rewind") || self.rewinding) && s.bool("emu.rewind");
        let mut speed = s.int("emu.speed") as f64 / 100.0;
        if fast {
            speed *= s.int("emu.fast_speed") as f64;
        }
        let rate = g.core.audio_rate();
        let frame = 1.0 / g.core.fps();
        self.owed += dt * speed;
        if one {
            self.owed = frame;
        }
        let mix = Mix::new(s, fast);
        let mut fresh = false;
        let started = Instant::now();
        // Débordée, l'application montre au moins une image sur deux : un jeu un peu lent vaut mieux qu'un jeu saccadé.
        let (mut played, most) = (0, if self.strain > 0.7 && speed <= 1.0 { 2 } else { u32::MAX });
        while self.owed >= frame {
            if back {
                self.owed -= frame;
                fresh |= g.step_back();
                continue;
            }
            let mut input = self.inputs.state(s, g.tick, g.core.sticks());
            input.pointer = pointer;
            if let Some(size) = size {
                self.touch.press(&mut input.pads[0], size, g.system.info.buttons, s);
            }
            // Le compagnon le redit à chaque image : son silence relâche tout.
            if self.pressed.2.elapsed() < Duration::from_millis(250) {
                let turbo = if g.tick / 3 % 2 == 0 { self.pressed.1 } else { 0 };
                input.pads[0].0 |= self.pressed.0 | turbo;
            }
            let begun = Instant::now();
            let run = guard(|| {
                #[cfg(debug_assertions)]
                assert!(g.tick != 120 || std::env::var_os("PANNE_JEU").is_none(), "panne provoquée");
                g.run(&input, s, s.bool("emu.rewind"));
            });
            if let Err(e) = run {
                self.crashed(e);
                return false;
            }
            self.cheevos.frame(g.core.as_ref(), g.leaps);
            fresh = true;
            let (whole, drawing) = (begun.elapsed(), std::mem::take(&mut self.drawing));
            self.strain += (((whole + drawing).as_secs_f64() / frame).min(3.0) as f32 - self.strain) * 0.04;
            self.beside += ((whole.saturating_sub(g.spent) + drawing).as_secs_f32().min(0.05) - self.beside) * 0.04;
            emu_core::pace::BESIDE.store((self.beside * 1e6) as u32, std::sync::atomic::Ordering::Relaxed);
            played += 1;
            let [motor, hit] = std::mem::take(&mut g.shake);
            if hit {
                self.inputs.rumble(180, s.int("input.rumble_force") as f32 / 100.0);
            } else if motor && s.bool("input.rumble") {
                self.inputs.rumble(90, s.int("input.rumble_force") as f32 / 100.0);
            }
            self.fps.0 += 1;
            // La durée réelle vient du son produit : une image peut être plus longue.
            self.owed -= g.frame.audio.len() as f64 / rate;
            if let Some(a) = &mut self.audio {
                a.push(&g.frame.audio, rate, &mix, speed);
            }
            // Machine trop lente pour la vitesse demandée : on affiche quand même.
            if started.elapsed() > Duration::from_millis(50) {
                self.owed = 0.0;
            }
            if played >= most {
                self.owed = self.owed.min(frame);
                break;
            }
        }
        // Compté en temps de jeu : une pause n'écrase pas le dernier secours.
        let every = s.int("emu.backup") as u32 * 60 * g.system.info.fps.round() as u32;
        if fresh && every > 0 && g.tick - self.backup_at >= every {
            self.backup_at = g.tick;
            g.keep_backup();
        }
        g.moments.rules = crate::moments::Rules { place: s.bool("emu.moments_place"), life: s.bool("emu.moments_life"), every: s.int("emu.moments_every") as u32, keep: s.int("emu.moments_keep") as usize };
        if fresh && s.bool("emu.moments") {
            g.remember();
        }
        let mut record = None;
        if fresh {
            g.played += dt;
            self.stats.add(crate::clock::today(), g.system.info.id, &g.name, dt);
            record = g.note();
        }
        if self.last_flush.elapsed() > Duration::from_secs(3) {
            self.last_flush = Instant::now();
            let r = g.flush_save();
            if self.last_map.elapsed() > Duration::from_secs(60) {
                self.last_map = Instant::now();
                g.keep_time();
                self.stats.save();
                if self.settings.bool("map.keep") {
                    g.keep_map(false);
                }
            }
            self.check(r);
        }
        if let Some(n) = record {
            self.tell(format!("Nouveau record : {n} !"));
        }
        fresh
    }

    fn tick(&mut self, events: &ActiveEventLoop) {
        #[cfg(target_os = "android")]
        self.receive();
        self.follow_library();
        self.inputs.poll();
        if !self.focused {
            self.inputs.release_all();
            self.inputs.take_pressed();
        }
        self.hotkeys();
        self.repeat_keys();
        self.sync_second(events);
        let since = self.fps.1.elapsed().as_secs_f64();
        if since >= 1.0 {
            self.fps = (0, Instant::now(), self.fps.0 as f64 / since);
        }
        if self.audio.as_ref().is_none_or(|a| a.lost()) && self.audio_retry <= Instant::now() {
            self.audio = Audio::open().ok();
            self.audio_retry = Instant::now() + Duration::from_secs(2);
        }
        if self.unsaved.is_some_and(|t| t.elapsed() > Duration::from_millis(700)) {
            self.save_settings();
        }
        if self.message.as_ref().is_none_or(|m| m.1.elapsed() > SHOWN) && !self.cfg.warnings.is_empty() {
            let w = self.cfg.warnings.remove(0);
            self.say(w);
        }
        let trouble = self.screen.as_ref().map(|s| s.gpu.trouble()).unwrap_or_default();
        let failing = self.screen.as_ref().and_then(|s| s.main.failing).is_some_and(|t| t.elapsed() > Duration::from_secs(1));
        if trouble.lost || failing {
            self.rebuild_screen(events);
        } else if let Some(e) = trouble.error {
            self.say(e);
        }
        // Pannes provoquées, pour vérifier que l'application s'en remet.
        #[cfg(debug_assertions)]
        if self.game.as_ref().is_some_and(|g| g.tick == 120) && std::env::var_os("PANNE_GPU").is_some() {
            // SAFETY : aucun autre fil ne lit les variables d'environnement à cet instant.
            unsafe { std::env::remove_var("PANNE_GPU") };
            self.screen.iter().for_each(|s| s.gpu.device.destroy());
        }
        let fresh = self.advance();
        if fresh || self.menu_open || self.paused || self.game.is_none() {
            self.inputs.seen();
        }
        self.rewinding = false;
        if self.eager(fresh) { return }
        // Une longue scène sans rien toucher ne doit pas s'éteindre ; un menu oublié, si.
        #[cfg(target_os = "android")]
        if self.lit != (self.game.is_some() && !self.menu_open) {
            self.lit = !self.lit;
            crate::android::ask("lit", if self.lit { "1" } else { "0" });
        }
        #[cfg(target_os = "android")]
        {
            let want = crate::options::power(self.settings.text("emu.power"), self.game.as_ref().map(|g| g.system.info.id));
            if self.power != want && crate::options::PROFILES.load(std::sync::atomic::Ordering::Relaxed) {
                self.power = want;
                crate::android::ask("profile", want);
            }
        }
        if self.still() {
            // Assez court pour qu'un bouton réponde aussi vite qu'avant.
            std::thread::sleep(Duration::from_millis(6));
            if self.quit { self.cheevos.finish(); events.exit() }
            return;
        }
        self.drawn = Instant::now();
        let actions = match self.draw(fresh) {
            Ok(a) => a,
            Err(e) => {
                self.say(e);
                vec![]
            }
        };
        if !actions.is_empty() { self.stir() }
        actions.into_iter().for_each(|a| self.act(a));
        if std::mem::take(&mut self.screenshot) && let Some(g) = &self.game {
            match g.screenshot() {
                // Dans la galerie, où les autres applications la voient ; elle répond elle-même.
                #[cfg(target_os = "android")]
                Ok(p) => crate::android::ask("gallery", &p.to_string_lossy()),
                #[cfg(not(target_os = "android"))]
                Ok(p) => self.tell(format!("Capture : {}", p.display())),
                Err(e) => self.say(e),
            }
        }
        if std::mem::take(&mut self.postcard) && let Some(sc) = self.screen.take() {
            let r = self.make_postcard(&sc.gpu);
            self.screen = Some(sc);
            match r {
                #[cfg(target_os = "android")]
                Ok(p) => crate::android::ask("share", &p.to_string_lossy()),
                #[cfg(not(target_os = "android"))]
                Ok(p) => self.tell(format!("Carte souvenir : {}", p.display())),
                Err(e) => self.say(e),
            }
        }
        if self.quit {
            self.cheevos.finish();
            events.exit();
        }
    }

    /// La carte graphique a été perdue. Le pilote met parfois quelques secondes à revenir.
    fn rebuild_screen(&mut self, events: &ActiveEventLoop) {
        let Some(old) = self.screen.take() else { return };
        let full = old.window().fullscreen().is_some();
        let text = match old.renderer.suspect() {
            Some(p) => {
                let name = p.file_stem().unwrap_or_default().to_string_lossy().into_owned();
                crate::log(&format!("shader écarté : {name}"));
                self.blocked.insert(p);
                format!("Le shader « {name} » bloque cette puce graphique : il est désactivé.")
            }
            None => "La carte graphique a redémarré, l'affichage a été recréé.".into(),
        };
        // Après une telle perte, wgpu peut paniquer en libérant l'image en cours.
        let Screen { second, main, renderer, gpu, adapter, instance } = old;
        let Pane { surface, canvas, window, .. } = main;
        self.images.iter_mut().for_each(Images::clear);
        let _ = guard(|| drop(second));
        #[cfg(target_os = "android")]
        crate::android::second_released();
        let _ = guard(|| drop(surface));
        let _ = guard(|| drop((renderer, canvas, gpu, adapter, instance)));
        drop(window);
        for _ in 0..10 {
            match Screen::new(events, &self.settings) {
                Ok(s) => {
                    s.window().set_fullscreen(full.then_some(Fullscreen::Borderless(None)));
                    if let Some(g) = &self.game {
                        s.window().set_title(&format!("{} — MultiEmuRust", g.name));
                    }
                    self.screen = Some(s);
                    (self.clock, self.fatal) = (Instant::now(), None);
                    self.say(text);
                    return;
                }
                Err(e) => self.fatal = Some(e),
            }
            std::thread::sleep(Duration::from_millis(500));
        }
        events.exit();
    }

    /// Suit la présence du second écran, ou la fenêtre qui en tient lieu.
    fn sync_second(&mut self, events: &ActiveEventLoop) {
        let place = self.settings.text("second.where");
        #[cfg(target_os = "android")]
        {
            let _ = events;
            crate::android::want_second(place == "auto" || place == "window");
            let now = crate::android::second();
            let Some(sc) = &mut self.screen else { return };
            if sc.second.as_ref().map(|s| s.version) != now.as_ref().map(|n| n.version) {
                self.images[1].clear();
                self.awake = Instant::now() + AWAKE;
                sc.second = None;
                crate::android::second_released();
                if let Some(n) = now {
                    // SAFETY : Java attend `second_released` avant de détruire cette surface.
                    let r = unsafe { sc.instance.create_surface_unsafe(n.target()) }.map_err(|e| e.to_string())
                        .and_then(|s| Second::new(sc, s, None, n.size, n.version));
                    match r {
                        Ok(mut s) => {
                            s._native = Some(n.native);
                            sc.second = Some(s);
                        }
                        Err(e) => self.say(format!("Second écran : {e}")),
                    }
                }
            } else if let (Some(s), Some(n)) = (&mut sc.second, now) && (s.pane.config.width, s.pane.config.height) != n.size {
                s.pane.resize(&sc.gpu, n.size);
                self.awake = Instant::now() + AWAKE;
            }
        }
        #[cfg(not(target_os = "android"))]
        {
            let Some(sc) = &mut self.screen else { return };
            if place != "window" {
                if sc.second.take().is_some() {
                    self.images[1].clear();
                }
            } else if sc.second.is_none() {
                let attr = Window::default_attributes().with_title(crate::lang::tr("MultiEmuRust — compagnon")).with_inner_size(winit::dpi::LogicalSize::new(540.0, 720.0));
                let r = events.create_window(attr).map_err(|e| e.to_string()).and_then(|w| {
                    let w = Arc::new(w);
                    let s = sc.instance.create_surface(w.clone()).map_err(|e| e.to_string())?;
                    let size = w.inner_size();
                    Second::new(sc, s, Some(w), (size.width, size.height), 0)
                });
                match r {
                    Ok(s) => sc.second = Some(s),
                    Err(e) => {
                        self.say(format!("Fenêtre du compagnon : {e}"));
                        self.set(Scope::Global, "second.where", Some(Value::Text("side".into())));
                    }
                }
            }
        }
    }

    fn draw(&mut self, fresh: bool) -> Result<Vec<Action>, String> {
        let Some(mut sc) = self.screen.take() else { return Ok(vec![]) };
        let r = self.draw_screens(&mut sc, fresh);
        self.screen = Some(sc);
        r
    }

    fn make_postcard(&self, gpu: &Gpu) -> Result<PathBuf, String> {
        let g = self.game.as_ref().ok_or("aucun jeu ouvert")?;
        let look = Look::new(&self.settings, Some(g.system.info.id));
        let (w, h, px) = ui::postcard::make(gpu, look, g, video::aspect(&self.settings, &g.frame))?;
        g.photo(" - carte", w, h, &px)
    }

    fn draw_screens(&mut self, sc: &mut Screen, fresh: bool) -> Result<Vec<Action>, String> {
        let goal = if self.menu_open { 1.0 } else { 0.0 };
        self.slide = if self.settings.bool("ui.motion") {
            // Environ 120 ms, quelle que soit la cadence.
            let step = 1.0 / 8.0;
            self.slide + (goal - self.slide).clamp(-step, step)
        } else {
            goal
        };
        sc.window().set_cursor_visible(self.menu_open || !self.settings.bool("input.hide_cursor"));
        let (main, other) = share(roles(&self.settings, sc.second.is_some(), self.game.is_some()), &self.menu, self.menu_open, self.game.is_some());
        let mut errors = vec![];
        let Screen { gpu, renderer, main: pane, second, .. } = sc;
        let mut actions = self.draw_pane(gpu, renderer, pane, main, fresh, &mut errors);
        if let (Some(s), Some(role)) = (second, other) {
            let now = Instant::now();
            // Ce qui bouge (carte, jauge, doigt) suit la cadence du jeu ; le reste se contente de la moitié.
            if role.game || now >= s.next || !s.pane.canvas.resting() {
                s.next = now + Duration::from_millis(30);
                actions.extend(self.draw_pane(gpu, &mut s.renderer, &mut s.pane, role, fresh, &mut errors));
            }
        }
        if let Some(e) = errors.into_iter().next() {
            self.say(e);
        }
        Ok(actions)
    }

    fn draw_pane(&mut self, gpu: &Gpu, renderer: &mut Renderer, pane: &mut Pane, role: Role, fresh: bool, errors: &mut Vec<String>) -> Vec<Action> {
        let size = (pane.config.width, pane.config.height);
        let Some(output) = pane.acquire(gpu) else {
            self.stir();
            return vec![];
        };
        let begun = Instant::now();
        let view = output.texture.create_view(&Default::default());
        let mut enc = gpu.device.create_command_encoder(&Default::default());
        let (actions, drawn, mut cmds) = self.compose(gpu, renderer, &mut pane.canvas, &mut enc, &view, size, role, fresh, errors);
        cmds.push(enc.finish());
        gpu.queue.submit(cmds);
        if let Some(w) = &pane.window {
            w.pre_present_notify();
        }
        gpu.queue.present(output);
        pane.canvas.finish(drawn);
        self.drawing += begun.elapsed();
        actions
    }

    /// Dessine un écran complet : le jeu, puis l'interface.
    #[allow(clippy::too_many_arguments)]
    fn compose(
        &mut self, gpu: &Gpu, renderer: &mut Renderer, canvas: &mut Canvas, enc: &mut wgpu::CommandEncoder, view: &wgpu::TextureView,
        size: (u32, u32), role: Role, fresh: bool, errors: &mut Vec<String>,
    ) -> (Vec<Action>, ui::Drawn, Vec<wgpu::CommandBuffer>) {
        let mut keep = |r: Result<(), String>| errors.extend(r.err());
        if self.game.is_none() && role.main && self.shown.is_none() {
            self.lasts = self.library.lasts(&self.dirs.sub("temps")).into_iter().zip(&self.library.shelves).map(|(i, s)| {
                let g = &s.games[i?];
                Some((i?, crate::recents::known(&g.source, &g.name, s.system, Path::new(&s.dir), &self.dirs, &self.settings)))
            }).collect();
            self.shown = Some(self.recents.iter().map(|p| {
                let r = crate::recents::look(p, &self.dirs, &self.settings);
                // Pas encore de partie : la bibliothèque connaît peut-être sa console.
                match self.library.from(p, &r.name).filter(|_| r.system.is_none() || !p.is_file()) {
                    Some((s, _)) => {
                        let dir = crate::config::folder_of(p).unwrap_or_else(|| s.dir.clone().into());
                        crate::recents::known(&p.to_string_lossy(), &r.name, r.system.map_or(s.system, |s| s.0), &dir, &self.dirs, &self.settings)
                    }
                    None => r,
                }
            }).collect());
        }
        let (w, h) = (size.0 as f32, size.1 as f32);
        if role.main {
            self.whole = size;
        }
        let s = &self.settings;
        let game = self.game.as_ref();
        let target = self.target.as_ref().filter(|_| game.is_none());
        let look = Look::new(s, game.map(|g| g.system.info.id).or(target.map(|t| t.1.info.id)));
        let play = playfield(s, role, size);
        let scale = if role.main { (w.min(h) / 600.0).max(0.75) * s.int("ui.scale") as f32 / 100.0 } else { w.min(h) / 480.0 * s.int("second.scale") as f32 / 100.0 };
        let slide = if role.main { 1.0 - (1.0 - self.slide).powi(3) } else { 0.0 };
        let shader_dir = self.dirs.sub("shaders");

        // Le jeu se range à droite du menu.
        // En bas, on montre l'écran du haut entier, avec sa forme.
        let play = if role.detail { (self.whole.0 as f32, self.whole.1 as f32) } else { play };
        let mut place = Place::whole(play.0, play.1);
        let below = (role.detail && role.game).then(|| ui::detail::hole(egui::vec2(w, h) / scale, play.0 / play.1, self.menu.lower()));
        let hero = Menu::hero(egui::vec2(w, h) / scale, play.0 / play.1).filter(|_| game.is_some() && slide > 0.0 && role.game && role.main && !role.helped && self.menu.shows_game() && s.bool("ui.preview"));
        if let Some(r) = hero {
            let to = |a: f32, b: f32| a + (b * scale - a) * slide;
            place.view = bezel::Rect { x: to(0.0, r.left()), y: to(0.0, r.top()), w: to(play.0, r.width()), h: to(play.1, r.height()) };
        }
        if let Some(r) = below {
            place.view = bezel::Rect { x: r.left() * scale, y: r.top() * scale, w: r.width() * scale, h: r.height() * scale };
        }
        let hole = hero.or(below).map(|_| egui::Rect::from_min_size(egui::pos2(place.view.x, place.view.y) / scale, egui::vec2(place.view.w, place.view.h) / scale));
        let mut aspect = 1.0;
        // Le menu lit les réglages du shader, même quand le jeu est dessiné en bas.
        if role.game || role.helped && game.is_some() {
            keep(renderer.sync_shader(gpu, s, &shader_dir, &self.blocked, false));
        }
        if role.game {
            if let Some(g) = game {
                aspect = video::aspect(s, &g.frame);
                // La vue élargie remplit l'écran : pas de bordure, même pendant les combats.
                let src = if g.large { bezel::Source::None } else { bezel::choose(s, &self.dirs.sub("bezels"), g.system.info.id, &g.name) };
                keep(renderer.sync_bezel(gpu, src, play.0 as u32, play.1 as u32, aspect));
            }
        }

        let mut actions = vec![];
        let paused = self.paused && !self.menu_open;
        let mut dash = std::mem::take(&mut self.dash);
        let mut menu = std::mem::replace(&mut self.menu, Menu::new());
        let mut images = std::mem::take(&mut self.images[if role.main { 0 } else { 1 }]);
        menu.presets.sync(&shader_dir);
        let muted = s.bool("audio.mute");
        // Le jeu mis en avant en haut, décrit en bas.
        let seen = self.shown.as_deref().unwrap_or(&[]);
        images.collect(&canvas.ctx);
        let choice = menu.home().choice(&self.library, seen).filter(|_| game.is_none());
        let recent = |c: &ui::start::Choice| c.rank.and_then(|i| seen.get(i));
        match &choice {
            Some(c) => {
                if self.picked.as_ref().is_none_or(|p| p.source != c.source) {
                    let recent = c.rank.is_none().then(|| crate::recents::bare(c.source, c.name, c.system));
                    self.picked = Some(Picked { source: c.source.into(), recent, past: vec![], tells: vec![], since: Instant::now(), job: None, known: false });
                }
                let p = self.picked.as_mut().expect("posé juste au-dessus");
                if !p.known && p.job.is_none() && p.since.elapsed() > SETTLED {
                    let (tx, rx) = std::sync::mpsc::channel();
                    let (dirs, set, name, system, dir) = (self.dirs.clone(), s.clone(), c.name.to_string(), c.system, PathBuf::from(c.dir));
                    let (source, moments) = (p.source.clone(), recent(c).map(|r| r.dir.clone()));
                    std::thread::spawn(move || {
                        let recent = moments.is_none().then(|| crate::recents::known(&source, &name, system, &dir, &dirs, &set));
                        let place = moments.or(recent.as_ref().map(|r| r.dir.clone())).unwrap_or_default();
                        let tells = crate::cheats::foresee(system, &name, set.bool("map.guess"));
                        let _ = tx.send((recent, crate::moments::Moments::load(place).list, tells));
                    });
                    p.job = Some(rx);
                }
                match p.job.as_ref().map(|j| j.try_recv()) {
                    Some(Ok((r, past, tells))) => (p.recent, p.past, p.tells, p.job, p.known) = (r, past, tells, None, true),
                    // La lecture a échoué net : on garde ce qu'on a plutôt que d'attendre sans fin.
                    Some(Err(std::sync::mpsc::TryRecvError::Disconnected)) => (p.job, p.known) = (None, true),
                    _ => {}
                }
            }
            None => self.picked = None,
        }
        let picked = self.picked.as_ref();
        let next = choice.as_ref().and_then(|c| recent(c).or(picked.and_then(|p| p.recent.as_ref())));
        let known = choice.as_ref().is_none_or(|c| c.rank.is_some()) || picked.is_some_and(|p| p.known);
        let letters = if role.dash.is_some() && game.is_none() { menu.home().letters(&self.library) } else { (vec![], '#') };
        let (art, shelf) = (choice.as_ref().and_then(|c| self.covers.file(c.system, c.name)), choice.as_ref().map_or("", |c| c.shelf));
        let past = picked.map_or(&[][..], |p| &p.past);
        let drawn = canvas.run(gpu, size, scale, |ui| {
            let all = ui.ctx().content_rect();
            if let Some(g) = game.filter(|_| role.main && role.game && !self.menu_open && self.touch.visible(s)) {
                let (size, buttons) = (egui::vec2(play.0, play.1), g.system.info.buttons);
                let mut pad = self.inputs.state(s, g.tick, g.core.sticks()).pads[0];
                self.touch.press(&mut pad, size, buttons, s);
                self.touch.draw(ui.ctx(), size, buttons, s, &pad);
            }
            if let Some(at) = role.dash {
                let area = match at {
                    DashAt::Whole => all,
                    DashAt::Side => egui::Rect::from_min_max(egui::pos2(play.0 / scale, 0.0), all.max),
                };
                actions.extend(dash.show(ui, area, &dash::View {
                    cheevos: &self.cheevos, look, now: s, core: game.map(|g| g.core.as_ref()), buttons: game.map_or(&[], |g| g.system.info.buttons), keys: game.map_or(&[], |g| &g.keys.list), disc: game.and_then(crate::ui::disc), system: game.map_or("", |g| g.system.info.id), guide: game.map(|g| g.guide.as_ref()), pins: game.map_or(&[], |g| &g.pins.list), game: game.map(|g| g.name.as_str()), status: game.map(|g| g.guide.status()),
                    slots: game.map_or(&[], |g| &g.slots), slot: game.map_or(0, |g| g.slot), backups: game.map(|g| &g.backups), behind: game.map_or(0.0, |g| g.behind(s)), fast: self.fast, paused: self.paused, muted,
                    next, known, tells: picked.filter(|p| p.known).map_or(&[], |p| &p.tells), first: choice.as_ref().is_some_and(|c| c.rank == Some(0)), console: menu.home().console(&self.library, &self.lasts).filter(|_| game.is_none()), cover: art.clone(), shelf, letters: letters.clone(), moments: game.map_or(past, |g| &g.moments.list), frame: game.map(|g| (&g.frame, g.tick, g.core.audio_rate())), away: game.and_then(|g| g.away), session: game.map_or(0, |g| (g.tick as f64 / g.system.info.fps) as u64),
                    played: game.map_or(0, |g| g.played as u64), cheats: game.map(|g| &g.cheats), journal: game.map(|g| &g.journal), resumed: game.is_some_and(|g| g.resumed), undo: game.is_some_and(|g| g.can_undo().0), favorites: &self.favorites, presets: &menu.presets,
                }, &mut images));
                let dark = 1.0 - s.int("second.light") as f32 / 100.0;
                if at == DashAt::Whole && !role.main && dark > 0.0 {
                    ui.painter().rect_filled(area, 0.0, egui::Color32::from_black_alpha((dark * 235.0) as u8));
                }
            }
            let g = game.map(|g| (g.name.as_str(), g.system.info.name, g.system.info.id)).or(target.map(|t| (t.0.as_str(), t.1.info.name, t.1.info.id)));
            let view = menu::View {
                cfg: &self.cfg, now: s, look, game: g, core_defs: game.map(|g| g.system).or(target.map(|t| t.1)).map_or(&[], |s| s.info.settings), aim: ui::aim(game.map(|g| g.system).or(target.map(|t| t.1)).map(|s| s.info), game.map(|g| g.guide.status())),
                library: &self.library, covers: &self.covers, updates: &self.updates.state, stats: &self.stats, trades: &self.trades, mine: &self.mine, lasts: &self.lasts, live: game.is_some(), disc: game.and_then(crate::ui::disc),
                slots: game.map_or(&[], |g| &g.slots), slot: game.map_or(0, |g| g.slot), shader: renderer.shader.as_ref(),
                shader_loading: renderer.loading(), shader_dir: &shader_dir, favorites: &self.favorites, cheats: game.map(|g| &g.cheats), played: game.map(|g| g.played as u64), recents: self.shown.as_deref().unwrap_or(&[]), undo: game.map_or((false, None), |g| g.can_undo()), backups: game.map(|g| &g.backups), launch: &self.launch, fast: self.fast,
                frame: game.map(|g| (&g.frame, g.tick)), hole, battery: self.battery, by_touch: self.by_touch, helped: role.helped, sheet: role.detail && role.dash.is_some(),
            };
            if role.detail {
                actions.extend(ui::detail::show(ui, &mut menu, &view, &mut images));
            }
            if !role.main {
                return;
            }
            if game.is_none() {
                ui.painter().rect_filled(all, 0.0, ui::mix(look.panel, egui::Color32::BLACK, 0.25));
            }
            if s.bool("video.fps") && !self.menu_open {
                ui.painter().text(egui::pos2(play.0 / scale - 14.0, 12.0), egui::Align2::RIGHT_TOP, format!("{:.0}", self.fps.2), ui::bold(17.0), look.accent);
            }
            if paused {
                let c = egui::pos2(play.0, play.1) / scale;
                let c = egui::pos2(c.x / 2.0, c.y / 2.0);
                ui.painter().circle_filled(c, 44.0, look.panel.gamma_multiply(0.8));
                ui.painter().text(c, egui::Align2::CENTER_CENTER, ui::icon::PAUSE, ui::icons(44.0), look.accent);
            }
            if slide > 0.001 {
                actions.extend(menu.show(ui, &view, &mut images, slide));
            }
            if let Some((text, since, error)) = &self.message {
                let (t, end) = (since.elapsed().as_secs_f32(), SHOWN.as_secs_f32());
                if t < end {
                    let alpha = (t / 0.15).min((end - t) / 0.3).clamp(0.0, 1.0);
                    menu::toast(ui.painter(), all, &look, text, alpha, *error, self.menu_open);
                }
            }
        });
        (self.dash, self.menu) = (dash, menu);
        self.images[if role.main { 0 } else { 1 }] = images;

        let frame = self.game.as_ref().map(|g| &g.frame).filter(|_| role.game);
        let clear = if frame.is_some() {
            keep(renderer.draw(gpu, enc, view, size, place, frame, aspect, &self.settings, fresh));
            None
        } else {
            Some(look.panel)
        };
        let cmds = canvas.paint(gpu, enc, view, &drawn, clear);
        (actions, drawn, cmds)
    }
}

/// Qui montre quoi : écran principal, second écran.
fn roles(s: &Settings, second: bool, game: bool) -> (Role, Option<Role>) {
    let swap = s.text("second.mode") == "swap" && game;
    if second {
        let dash = |main| Role { main, game: false, dash: Some(DashAt::Whole), detail: false, helped: false };
        let play = |main| Role { main, game: true, dash: None, detail: false, helped: false };
        return if swap { (dash(true), Some(play(false))) } else { (play(true), Some(dash(false))) };
    }
    let side = s.text("second.where") == "side" && game;
    (Role { main: true, game: true, dash: side.then_some(DashAt::Side), detail: false, helped: false }, None)
}

/// Dans le menu, l'écran du bas complète ce qui est choisi en haut.
fn share((main, other): (Role, Option<Role>), menu: &Menu, open: bool, game: bool) -> (Role, Option<Role>) {
    use ui::menu::Below;
    match other {
        Some(o) if open && o.dash.is_some() => {
            let main = Role { helped: true, ..main };
            match menu.below(game) {
                Below::Companion => (main, Some(o)),
                // Un seul écran dessine le jeu.
                Below::Game => (Role { game: false, ..main }, Some(Role { game: true, dash: None, detail: true, ..o })),
                Below::Sheet => (main, Some(Role { detail: true, ..o })),
                Below::Detail => (main, Some(Role { dash: None, detail: true, ..o })),
            }
        }
        o => (main, o),
    }
}

/// Place laissée au jeu, en pixels.
fn playfield(s: &Settings, role: Role, (w, h): (u32, u32)) -> (f32, f32) {
    let side = if role.dash == Some(DashAt::Side) { s.int("second.width") as f32 / 100.0 } else { 0.0 };
    ((w as f32 * (1.0 - side)).round(), h as f32)
}

/// Une place libre, sinon la plus ancienne.
fn free_slot(slots: &[Option<crate::game::Slot>]) -> u32 {
    let old = slots.iter().enumerate().max_by_key(|(_, s)| s.as_ref().map_or(u64::MAX, |s| s.age()));
    slots.iter().position(|s| s.is_none()).or(old.map(|o| o.0)).unwrap_or(0) as u32
}

fn menu_key(p: &str) -> Option<Key> {
    Some(match p {
        "pad:DPadUp" | "pad:StickUp" | "key:ArrowUp" => Key::Up,
        "pad:DPadDown" | "pad:StickDown" | "key:ArrowDown" => Key::Down,
        "pad:DPadLeft" | "pad:StickLeft" | "key:ArrowLeft" => Key::Left,
        "pad:DPadRight" | "pad:StickRight" | "key:ArrowRight" => Key::Right,
        "pad:South" | "key:Enter" | "key:NumpadEnter" => Key::Ok,
        "pad:East" | "key:Backspace" => Key::Back,
        "pad:LeftTrigger" | "key:PageUp" => Key::Prev,
        "pad:RightTrigger" | "key:PageDown" => Key::Next,
        "pad:West" | "key:Delete" => Key::Reset,
        "pad:North" | "key:Insert" => Key::Alt,
        "pad:LeftTrigger2" | "key:Home" => Key::Fore,
        "pad:RightTrigger2" | "key:End" => Key::Aft,
        _ => return None,
    })
}

impl Pane {
    fn new(gpu: &Gpu, adapter: &wgpu::Adapter, surface: wgpu::Surface<'static>, window: Option<Arc<Window>>, size: (u32, u32), vsync: bool) -> Result<Self, String> {
        let caps = surface.get_capabilities(adapter);
        // Les shaders et le menu attendent une cible sans conversion sRGB.
        let format = caps.formats.iter().copied().find(|f| {
            matches!(f, wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Rgba8Unorm)
        }).or(caps.formats.first().copied()).ok_or("affichage non pris en charge")?;
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width: size.0.max(1),
            height: size.1.max(1),
            present_mode: wgpu::PresentMode::Fifo,
            desired_maximum_frame_latency: 1,
            alpha_mode: caps.alpha_modes[0],
            color_space: wgpu::SurfaceColorSpace::Auto,
            view_formats: vec![],
        };
        let mut p = Self { canvas: Canvas::new(gpu, format), surface, config, failing: None, window, ready: false };
        p.set_vsync(gpu, adapter, vsync);
        Ok(p)
    }

    /// Affiche sans jamais attendre l'écran, mais toujours par images entières. Rien si l'appareil ne sait pas faire.
    fn set_eager(&mut self, gpu: &Gpu, adapter: &wgpu::Adapter) {
        if !self.surface.get_capabilities(adapter).present_modes.contains(&wgpu::PresentMode::Mailbox) { return }
        (self.config.present_mode, self.config.desired_maximum_frame_latency) = (wgpu::PresentMode::Mailbox, 2);
        self.ready = gpu.configure(&self.surface, &self.config);
    }

    fn set_vsync(&mut self, gpu: &Gpu, adapter: &wgpu::Adapter, on: bool) {
        self.config.desired_maximum_frame_latency = 1;
        let modes = self.surface.get_capabilities(adapter).present_modes;
        let free = [wgpu::PresentMode::Mailbox, wgpu::PresentMode::Immediate].into_iter().find(|m| modes.contains(m));
        self.config.present_mode = free.filter(|_| !on).unwrap_or(wgpu::PresentMode::Fifo);
        self.ready = gpu.configure(&self.surface, &self.config);
    }

    fn resize(&mut self, gpu: &Gpu, size: (u32, u32)) {
        (self.config.width, self.config.height) = size;
        self.ready = gpu.configure(&self.surface, &self.config);
    }

    fn acquire(&mut self, gpu: &Gpu) -> Option<wgpu::SurfaceTexture> {
        use wgpu::CurrentSurfaceTexture as T;
        if !self.ready {
            self.failing.get_or_insert_with(Instant::now);
            self.ready = gpu.configure(&self.surface, &self.config);
            if !self.ready {
                return None;
            }
        }
        match self.surface.get_current_texture() {
            T::Success(t) | T::Suboptimal(t) => {
                self.failing = None;
                Some(t)
            }
            T::Lost | T::Outdated | T::Validation => {
                self.failing.get_or_insert_with(Instant::now);
                self.ready = gpu.configure(&self.surface, &self.config);
                None
            }
            // Fenêtre cachée : on évite de tourner à vide.
            _ => {
                std::thread::sleep(Duration::from_millis(5));
                None
            }
        }
    }
}

impl Second {
    fn new(sc: &Screen, surface: wgpu::Surface<'static>, window: Option<Arc<Window>>, size: (u32, u32), version: u64) -> Result<Self, String> {
        // Sans attente de synchronisation : les deux écrans se ralentiraient l'un l'autre.
        let pane = Pane::new(&sc.gpu, &sc.adapter, surface, window, size, false)?;
        Ok(Self {
            renderer: Renderer::new(&sc.gpu, pane.config.format), pane, next: Instant::now(), version,
            #[cfg(target_os = "android")]
            _native: None,
        })
    }
}

impl Screen {
    fn new(events: &ActiveEventLoop, s: &Settings) -> Result<Self, String> {
        let mut attr = Window::default_attributes()
            .with_title("MultiEmuRust")
            .with_inner_size(winit::dpi::LogicalSize::new(1280.0, 720.0));
        if s.bool("video.fullscreen") {
            attr = attr.with_fullscreen(Some(Fullscreen::Borderless(None)));
        }
        let window = Arc::new(events.create_window(attr).map_err(|e| e.to_string())?);
        let instance = wgpu::Instance::default();
        let surface = instance.create_surface(window.clone()).map_err(|e| e.to_string())?;
        let (gpu, adapter) = Gpu::new(&instance, Some(&surface))?;
        let size = window.inner_size();
        let main = Pane::new(&gpu, &adapter, surface, Some(window), (size.width, size.height), s.bool("video.vsync"))?;
        Ok(Self { renderer: Renderer::new(&gpu, main.config.format), second: None, main, gpu, adapter, instance })
    }
}

/// Tapes au hasard : aucune fenêtre du système ne doit s'ouvrir.
static BLIND: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Essai de l'interface sans fenêtre, pour en vérifier les images.
struct Rehearsal { app: App, screens: Vec<(video::Offscreen, Canvas)> }

impl Rehearsal {
    fn draw(&mut self, which: usize, fresh: bool) -> Result<(), String> {
        let (app, (off, canvas)) = (&mut self.app, &mut self.screens[which]);
        let second = matches!(app.settings.text("second.where"), "auto" | "window");
        let (main, other) = share(roles(&app.settings, second, app.game.is_some()), &app.menu, app.menu_open, app.game.is_some());
        let role = if which == 0 { main } else { other.ok_or("pas de second écran")? };
        app.slide = if app.menu_open { 1.0 } else { 0.0 };
        let mut enc = off.gpu.device.create_command_encoder(&Default::default());
        let view = off.target.create_view(&Default::default());
        let size = (off.target.width(), off.target.height());
        let mut errors = vec![];
        let (acts, drawn, mut cmds) = app.compose(&off.gpu, &mut off.renderer, canvas, &mut enc, &view, size, role, fresh, &mut errors);
        cmds.push(enc.finish());
        off.gpu.queue.submit(cmds);
        canvas.finish(drawn);
        let blind = BLIND.load(std::sync::atomic::Ordering::Relaxed);
        acts.into_iter().filter(|a| !blind || !matches!(a, Action::Covers | Action::Quit)).for_each(|a| app.act(a));
        errors.into_iter().next().map_or(Ok(()), Err)
    }

    fn step(&mut self, step: &str) -> Result<(), String> {
        let (k, v) = step.split_once('=').unwrap_or((step, ""));
        let number = v.parse::<u32>().unwrap_or(1);
        let key = match k {
            "up" => Some(Key::Up), "down" => Some(Key::Down), "left" => Some(Key::Left), "right" => Some(Key::Right),
            "ok" => Some(Key::Ok), "back" => Some(Key::Back), "prev" => Some(Key::Prev), "next" => Some(Key::Next),
            "reset" => Some(Key::Reset), "alt" => Some(Key::Alt), "fore" => Some(Key::Fore), "aft" => Some(Key::Aft), _ => None,
        };
        if let Some(key) = key {
            for _ in 0..number {
                self.app.menu.press(key);
                self.draw(0, false)?;
            }
            return Ok(());
        }
        match k {
            "run" => for _ in 0..number {
                let s = &self.app.settings;
                if let Some(g) = &mut self.app.game {
                    g.run(&Default::default(), s, s.bool("emu.rewind"));
                    if s.bool("emu.moments") { g.remember() }
                    g.note();
                    self.app.cheevos.frame(g.core.as_ref(), g.leaps);
                }
            },
            // `a*5` : cinq appuis sur A, espacés.
            "press" => {
                let (b, n) = v.split_once('*').unwrap_or((v, "1"));
                let button = emu_core::Button::ALL.into_iter().find(|x| format!("{x:?}").eq_ignore_ascii_case(b)).ok_or("bouton inconnu")?;
                for i in 0..n.parse::<u32>().unwrap_or(1) * 40 {
                    let s = &self.app.settings;
                    let Some(g) = &mut self.app.game else { break };
                    let mut input = emu_core::Input::default();
                    input.pads[0].set(button, i % 40 < 8);
                    g.run(&input, s, false);
                    if s.bool("emu.moments") { g.remember() }
                    g.note();
                }
            }
            // État brut d'un cœur, hors des emplacements.
            "state" => if let Some(g) = &mut self.app.game {
                g.core.load_state(&std::fs::read(v).map_err(|e| e.to_string())?)?;
            },
            // Le même, gardé pour l'essai suivant.
            "keep" => if let Some(g) = &mut self.app.game {
                std::fs::write(v, g.core.save_state()).map_err(|e| e.to_string())?;
            },
            // `right*90` : maintenu pendant 90 images ; `b+right*90` : les deux.
            "hold" => {
                let (b, n) = v.split_once('*').unwrap_or((v, "1"));
                let mut input = emu_core::Input::default();
                for b in b.split('+') {
                    input.pads[0].set(emu_core::Button::ALL.into_iter().find(|x| format!("{x:?}").eq_ignore_ascii_case(b)).ok_or("bouton inconnu")?, true);
                }
                for _ in 0..n.parse::<u32>().unwrap_or(1) {
                    let s = &self.app.settings;
                    let Some(g) = &mut self.app.game else { break };
                    g.run(&input, s, false);
                    if s.bool("emu.moments") { g.remember() }
                    g.note();
                }
            }
            // Mémoires du jeu, pour y chercher un nombre lu à l'écran.
            "ram" => if let Some(g) = &self.app.game {
                use emu_core::Region::*;
                for (r, end) in [(Ram, "ram"), (High, "high"), (SaveRam, "save")] {
                    std::fs::write(format!("{v}.{end}"), g.core.memory(r)).map_err(|e| e.to_string())?;
                }
            },
            "menu" => self.app.show_menu(!self.app.menu_open),
            "home" => self.app.act(Action::Home),
            // Relit les dossiers et attend la fin.
            "clip" => {
                self.app.make_clip();
                while self.app.clip.is_some() { std::thread::sleep(Duration::from_millis(20)); self.app.follow_library() }
            }
            "scan" => {
                self.app.library.scan();
                while self.app.library.busy() {
                    std::thread::sleep(Duration::from_millis(20));
                    self.app.follow_library();
                }
            }
            "covers" => {
                self.app.act(Action::Covers);
                while self.app.covers.progress().is_some() {
                    std::thread::sleep(Duration::from_millis(50));
                    self.app.follow_library();
                }
            }
            "wait" => for _ in 0..number.div_ceil(20) {
                std::thread::sleep(Duration::from_millis(20));
                self.app.follow_library();
            },
            // Compte d'un site d'essai : signin=nom:mot
            "signin" => { let (u, p) = v.split_once(':').unwrap_or((v, "")); self.app.act(Action::SignIn(u.into(), p.into())); }
            "say" => self.app.tell(v),
            "save" => self.app.save_settings(),
            "cheat" => self.app.act(Action::Cheat(crate::cheats::Do::Write(v.into()))),
            "code" => { self.app.menu.answered(TextFor::Code, v.into()); }
            // Tapes et boutons au hasard : mash=graine/nombre
            "mash" => {
                let (seed, count) = v.split_once('/').and_then(|(a, b)| Some((a.parse::<u64>().ok()?, b.parse::<u32>().ok()?))).ok_or("mash=graine/nombre")?;
                BLIND.store(true, std::sync::atomic::Ordering::Relaxed);
                let mut x = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
                let mut dice = |n: u64| { x ^= x << 13; x ^= x >> 7; x ^= x << 17; (x >> 20) % n };
                for i in 0..count {
                    let s = match dice(10) {
                        0..=2 => ["up", "down", "left", "right", "ok", "back", "prev", "next", "reset", "alt", "fore", "aft"][dice(12) as usize].to_string(),
                        3..=6 => format!("tap={}x{}", dice(1920), dice(1080)),
                        7 if self.app.game.is_some() => "run=3".into(),
                        8 if dice(6) == 0 => if self.app.game.is_some() { "home" } else { "menu" }.into(),
                        _ => format!("tap2={}x{}", dice(1024), dice(768)),
                    };
                    println!("{i} {s}");
                    match self.step(&s) {
                        Err(e) if e != "pas de second écran" => println!("  {e}"),
                        _ => {}
                    }
                }
            }
            "tap" | "tap2" => {
                let at = v.split_once('x').and_then(|(x, y)| Some((x.parse().ok()?, y.parse().ok()?))).ok_or("tap=XxY")?;
                let which = (k == "tap2") as usize;
                // Un premier dessin pour que l'interface sache où sont les boutons.
                for p in [None, Some(egui::TouchPhase::Start), Some(egui::TouchPhase::End)] {
                    if let Some(p) = p {
                        self.screens[which].1.touch(1, p, at.0, at.1);
                    }
                    self.draw(which, false)?;
                }
            }
            // Glisse du doigt : drag=XxY>XxY
            "drag" | "drag2" => {
                let at = |v: &str| v.split_once('x').and_then(|(x, y)| Some((x.parse::<f64>().ok()?, y.parse::<f64>().ok()?)));
                let (a, b) = v.split_once('>').and_then(|(a, b)| Some((at(a)?, at(b)?))).ok_or("drag=XxY>XxY")?;
                let which = (k == "drag2") as usize;
                self.draw(which, false)?;
                for n in 0..=11 {
                    let t = n.min(10) as f64 / 10.0;
                    let phase = match n { 0 => egui::TouchPhase::Start, 11 => egui::TouchPhase::End, _ => egui::TouchPhase::Move };
                    self.screens[which].1.touch(1, phase, a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
                    self.draw(which, false)?;
                }
            }
            // Appui long, puis glisse : grab=XxY>XxY
            "grab" => {
                let at = |v: &str| v.split_once('x').and_then(|(x, y)| Some((x.parse::<f64>().ok()?, y.parse::<f64>().ok()?)));
                let (a, b) = v.split_once('>').and_then(|(a, b)| Some((at(a)?, at(b)?))).ok_or("grab=XxY>XxY")?;
                self.draw(0, false)?;
                self.screens[0].1.touch(1, egui::TouchPhase::Start, a.0, a.1);
                for _ in 0..12 {
                    self.draw(0, false)?;
                    std::thread::sleep(Duration::from_millis(100));
                }
                for n in 0..=40 {
                    let t = n.min(40) as f64 / 40.0;
                    if a != b { self.screens[0].1.touch(1, egui::TouchPhase::Move, a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t); }
                    self.draw(0, false)?;
                }
                self.screens[0].1.touch(1, egui::TouchPhase::End, b.0, b.1);
                self.draw(0, false)?;
            }
            // La carte souvenir, copiée à cet endroit.
            "card" => {
                let p = self.app.make_postcard(&self.screens[0].0.gpu)?;
                std::fs::copy(p, v).map_err(|e| e.to_string())?;
            }
            "shot" | "shot2" => {
                let which = (k == "shot2") as usize;
                // Le temps que les animations et les shaders se posent.
                let start = Instant::now();
                self.draw(which, true)?;
                while self.screens[which].0.renderer.loading() && start.elapsed() < Duration::from_secs(60) {
                    std::thread::sleep(Duration::from_millis(30));
                    self.draw(which, true)?;
                }
                for _ in 0..20 {
                    self.draw(which, true)?;
                    std::thread::sleep(Duration::from_millis(16));
                }
                self.screens[which].0.save(Path::new(v))?;
            }
            _ => return Err(format!("étape inconnue : {step}")),
        }
        Ok(())
    }
}

/// `steps` : étapes séparées par des virgules.
pub fn rehearse(mut args: Args, dirs: Dirs, cfg: Config, steps: &str, low: (u32, u32)) -> Result<(), String> {
    let (launch, size) = (std::mem::take(&mut args.launch), args.size);
    let screens = [size, low].into_iter().map(|(w, h)| {
        let o = video::Offscreen::new(w, h)?;
        let c = Canvas::new(&o.gpu, wgpu::TextureFormat::Rgba8Unorm);
        Ok((o, c))
    }).collect::<Result<_, String>>()?;
    let mut r = Rehearsal { app: App::new(args, dirs, cfg), screens };
    if launch.rom.is_some() {
        r.app.open_game(launch);
    }
    let done = steps.split(',').map(str::trim).filter(|s| !s.is_empty()).try_for_each(|s| r.step(s).map_err(|e| format!("{s} : {e}")));
    if let Some((e, _, true)) = &r.app.message {
        eprintln!("message : {e}");
    }
    done
}

impl ApplicationHandler for App {
    fn resumed(&mut self, events: &ActiveEventLoop) {
        if self.screen.is_some() {
            return;
        }
        // Le jeu d'abord : ses réglages décident du plein écran.
        let launch = std::mem::take(&mut self.args.launch);
        if launch.rom.is_some() {
            self.open_game(launch);
        }
        match Screen::new(events, &self.settings) {
            Ok(s) => {
                if let Some(g) = &self.game {
                    s.window().set_title(&format!("{} — MultiEmuRust", g.name));
                }
                self.screen = Some(s);
            }
            Err(e) => {
                self.fatal = Some(e);
                events.exit();
            }
        }
        self.clock = Instant::now();
        self.stir();
        events.set_control_flow(ControlFlow::Poll);
    }

    /// Android retire la fenêtre quand on passe à une autre application, et peut
    /// ensuite arrêter le programme sans prévenir : tout doit être enregistré ici.
    fn suspended(&mut self, events: &ActiveEventLoop) {
        if let Some(g) = &mut self.game {
            g.keep_time();
            self.stats.save();
            let mut r = g.flush_save();
            if self.settings.bool("emu.auto_state") {
                r = r.and(g.save_state("auto"));
            }
            if self.settings.bool("map.keep") {
                g.keep_map(true);
            }
            self.check(r);
        }
        self.save_settings();
        self.inputs.release_all();
        self.fingers.clear();
        self.images.iter_mut().for_each(Images::clear);
        self.touch.clear();
        (self.screen, self.audio) = (None, None);
        #[cfg(target_os = "android")]
        crate::android::second_released();
        events.set_control_flow(ControlFlow::Wait);
    }

    fn window_event(&mut self, events: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        if !matches!(event, WindowEvent::RedrawRequested) { self.stir() }
        let Some(sc) = &mut self.screen else { return };
        let main = sc.window().id() == id;
        let whole = (sc.main.config.width, sc.main.config.height);
        let role = roles(&self.settings, sc.second.is_some(), self.game.is_some()).0;
        let play = playfield(&self.settings, role, whole);
        // Le compagnon à côté du jeu reçoit la souris même quand le menu est fermé.
        let ui = !main || self.menu_open || !role.game || self.pointer.is_some_and(|p| p.0 as f32 > play.0);
        let pane = match &mut sc.second {
            Some(s) if !main => {
                s.next = Instant::now();
                &mut s.pane
            }
            _ => &mut sc.main,
        };
        match event {
            WindowEvent::CloseRequested if main => events.exit(),
            WindowEvent::CloseRequested => self.set(Scope::Global, "second.where", Some(Value::Text("auto".into()))),
            WindowEvent::Resized(s) if s.width > 0 && s.height > 0 => pane.resize(&sc.gpu, (s.width, s.height)),
            WindowEvent::Focused(f) => {
                // Passer d'une de nos fenêtres à l'autre n'est pas quitter le jeu.
                let before = self.focused;
                self.focused = f || sc.second.as_ref().is_some_and(|s| s.pane.window.as_ref().is_some_and(|w| w.has_focus())) || sc.window().has_focus();
                // Dans la liste des applications récentes, Android peut arrêter le
                // programme sans passer par `suspended` : la partie est déjà rangée.
                if before && !self.focused && let Some(g) = &mut self.game {
                    g.keep_time();
                    self.stats.save();
                    let mut r = g.flush_save();
                    if self.settings.bool("emu.auto_state") {
                        r = r.and(g.save_state("auto"));
                    }
                    if let Err(e) = r {
                        crate::log(&e);
                    }
                }
            }
            WindowEvent::DroppedFile(p) => self.open_file(&p),
            WindowEvent::CursorMoved { position, .. } => {
                pane.canvas.moved(position.x, position.y);
                if main {
                    self.pointer = Some((position.x, position.y));
                }
            }
            WindowEvent::CursorLeft { .. } => {
                pane.canvas.gone();
                if main {
                    self.pointer = None;
                }
            }
            WindowEvent::MouseWheel { delta, .. } if ui => match delta {
                MouseScrollDelta::LineDelta(x, y) => pane.canvas.wheel(egui::vec2(x, y), true),
                MouseScrollDelta::PixelDelta(p) => pane.canvas.wheel(egui::vec2(p.x as f32, p.y as f32), false),
            },
            WindowEvent::MouseInput { state, button: MouseButton::Left, .. } => {
                let down = state == ElementState::Pressed;
                if ui || !down {
                    pane.canvas.button(egui::PointerButton::Primary, down);
                }
                self.clicked = down && !ui;
                if self.clicked {
                    self.shot = self.pointer.map(|p| (p, Instant::now() + SHORTEST_CLICK));
                }
            }
            WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Right, .. } if main => {
                if self.menu_open { self.menu.press(Key::Back) } else { self.show_menu(true) }
            }
            WindowEvent::Touch(t) => self.touched(!main as usize, t.id, t.phase, t.location.x, t.location.y),
            WindowEvent::KeyboardInput { event, .. } => {
                let down = event.state == ElementState::Pressed;
                if down && self.menu_open && self.menu.typing() {
                    sc.main.canvas.typed(edit_key(&event.logical_key), event.text.as_deref());
                }
                if let PhysicalKey::Code(c) = event.physical_key && !event.repeat {
                    self.inputs.key(c, down);
                }
            }
            WindowEvent::RedrawRequested if main => self.tick(events),
            _ => {}
        }
    }

    fn about_to_wait(&mut self, _events: &ActiveEventLoop) {
        #[cfg(target_os = "android")]
        if crate::android::gone() { return _events.exit() }
        if let Some(s) = &self.screen {
            s.window().request_redraw();
        }
    }
}

/// Touches qui déplacent ou effacent dans un champ de texte.
fn edit_key(k: &winit::keyboard::Key) -> Option<egui::Key> {
    use winit::keyboard::{Key, NamedKey as N};
    let Key::Named(n) = k else { return None };
    Some(match n {
        N::Backspace => egui::Key::Backspace,
        N::Delete => egui::Key::Delete,
        N::ArrowLeft => egui::Key::ArrowLeft,
        N::ArrowRight => egui::Key::ArrowRight,
        N::Home => egui::Key::Home,
        N::End => egui::Key::End,
        _ => return None,
    })
}
