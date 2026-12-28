//! Fenêtre : cadence, raccourcis, menu et affichage.

use crate::audio::{Audio, Mix};
use crate::bezel;
use crate::config::{Config, Dirs, Scope};
use crate::game::Game;
use crate::input::Inputs;
use crate::launch::Launch;
use crate::menu::{Action, BrowseFor, Menu, TextFor, View};
use crate::touch::{Spot, Touch};
use crate::video::{self, Gpu, Renderer};
use crate::Args;
use emu_core::{Pointer, Settings, Value};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::event::{ElementState, MouseButton, TouchPhase, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::PhysicalKey;
use winit::window::{Fullscreen, Window, WindowId};

struct Screen {
    // La surface doit disparaître avant la fenêtre.
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    gpu: Gpu,
    renderer: Renderer,
    egui: egui_winit::State,
    egui_gpu: egui_wgpu::Renderer,
    no_vsync: wgpu::PresentMode,
    /// Depuis quand la surface refuse de donner une image.
    failing: Option<Instant>,
    window: Arc<Window>,
}

/// Quatre images environ, de quoi laisser le jeu voir la gâchette.
const SHORTEST_CLICK: Duration = Duration::from_millis(70);
/// Durée d'affichage d'un message.
const SHOWN: Duration = Duration::from_secs(5);

/// Transforme un plantage en erreur ordinaire. Les détails sont dans `plantage.txt`.
fn guard<T>(f: impl FnOnce() -> T) -> Result<T, String> {
    catch_unwind(AssertUnwindSafe(f)).map_err(|_| "Ce jeu a fait planter l'émulateur (détails dans plantage.txt)".into())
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
    /// Ce qu'attend une boîte d'Android encore ouverte.
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    picking: Option<BrowseFor>,
    writing: TextFor,
    audio: Option<Audio>,
    audio_retry: Instant,
    menu: Menu,
    menu_open: bool,
    paused: bool,
    focused: bool,
    message: Option<(String, Instant)>,
    clock: Instant,
    /// Temps d'émulation dû, en secondes.
    owed: f64,
    last_flush: Instant,
    /// Dernier réglage changé, pas encore enregistré.
    unsaved: Option<Instant>,
    screenshot: bool,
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
    let now = Instant::now();
    let mut app = App {
        settings: cfg.effective(),
        args, dirs, cfg, game: None, screen: None, blocked: HashSet::new(), inputs: Inputs::new(), touch: Touch::default(), picking: None, writing: TextFor::Profile, audio: None, audio_retry: now,
        menu: Menu::new(), menu_open: true, paused: false, focused: true, message: None, clock: now,
        owed: 0.0, last_flush: now, unsaved: None, screenshot: false, fast: false, step_one: false, pointer: None,
        clicked: false, aiming: None, shot: None, fps: (0, now, 0.0), launch: Launch::default(), quit: false, fatal: None,
    };
    let r = events.run_app(&mut app).map_err(|e| e.to_string());
    app.close_game();
    app.save_settings();
    r.and(app.fatal.map_or(Ok(()), Err))
}

impl App {
    fn say(&mut self, text: impl Into<String>) {
        self.message = Some((text.into(), Instant::now()));
    }
    /// Simple information, que l'utilisateur peut masquer.
    fn tell(&mut self, text: impl Into<String>) {
        if self.settings.bool("video.messages") {
            self.say(text);
        }
    }
    fn check(&mut self, r: Result<(), String>) {
        if let Err(e) = r {
            self.say(e);
        }
    }

    fn close_game(&mut self) {
        if let Some(mut g) = self.game.take() {
            let mut r = g.flush_save();
            if self.settings.bool("emu.auto_state") {
                r = r.and(g.save_state("auto"));
            }
            if let Err(e) = &r {
                crate::log(&e);
            }
            self.check(r);
        }
    }

    /// Un autre jeu, ouvert à la main : le profil en cours reste actif.
    fn open_file(&mut self, path: &Path) {
        let profile = self.cfg.profile().map(String::from);
        self.open_game(Launch { rom: Some(path.into()), profile, ..Default::default() });
    }

    fn open_game(&mut self, launch: Launch) {
        self.close_game();
        self.save_settings();
        let opened = guard(|| Game::open(&launch, &self.dirs, &mut self.cfg)).and_then(|r| r);
        match opened {
            Ok(mut g) => {
                self.settings = self.cfg.effective();
                let auto = self.settings.bool("emu.auto_state") && g.has_state("auto");
                if let Some(slot) = launch.state.as_deref().or(auto.then_some("auto")) {
                    g.slot = slot.parse().unwrap_or(0);
                    let r = g.load_state(slot);
                    self.check(r);
                }
                self.launch = launch;
                if let Some(s) = &self.screen {
                    s.window.set_title(&format!("{} — MultiRust", g.name));
                }
                self.game = Some(g);
                (self.menu_open, self.paused, self.owed) = (false, false, 0.0);
            }
            Err(e) => {
                self.menu_open = true;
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
            // Son contenu n'est plus sûr : il ne doit plus rien écrire.
            std::mem::forget(g);
            self.menu_open = true;
            self.say(format!("{e}. {}", if saved { "Sa sauvegarde est intacte." } else { "Sa sauvegarde n'a pas pu être mise à jour." }));
        }
    }

    /// Transmet au jeu et à la fenêtre les réglages qui ont changé.
    fn apply(&mut self) {
        let old = std::mem::replace(&mut self.settings, self.cfg.effective());
        let changed = |k: &str| old.0.get(k) != self.settings.0.get(k);
        if let Some(g) = &mut self.game {
            if g.system.info.settings.iter().any(|d| changed(d.key)) {
                g.core.configure(&self.settings);
            }
            g.restyle(&self.settings);
        }
        if changed("video.vsync") && let Some(s) = &mut self.screen {
            s.set_vsync(self.settings.bool("video.vsync"));
        }
    }

    #[cfg(target_os = "android")]
    fn browse(&mut self, _: &[&str], target: BrowseFor) {
        crate::android::ask("pick", if target == BrowseFor::Game { "rom" } else { "import" });
        self.picking = Some(target);
    }

    /// Ce que l'activité Java a transmis depuis la dernière image.
    #[cfg(target_os = "android")]
    fn receive(&mut self) {
        use crate::android::{self, Message};
        for m in android::take() {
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
                    self.apply();
                }
                Message::Error(e) => self.say(e),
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
                Message::Unplugged(pad) => self.inputs.unplug(pad),
                Message::Key { code, down } => {
                    if let Some(k) = android::key_code(code) {
                        self.inputs.key(k, down);
                    }
                }
                Message::Touch { id, phase, x, y } => {
                    let phase = match phase {
                        'd' => TouchPhase::Started,
                        'm' => TouchPhase::Moved,
                        'u' => TouchPhase::Ended,
                        _ => TouchPhase::Cancelled,
                    };
                    let t = winit::event::Touch {
                        // Un seul écran tactile nous parle : son identité ne sert pas.
                        device_id: winit::event::DeviceId::dummy(),
                        phase, location: (x, y).into(), force: None, id,
                    };
                    let used = self.menu_open && self.screen.as_mut()
                        .is_some_and(|s| s.egui.on_window_event(&s.window, &WindowEvent::Touch(t)).consumed);
                    self.touched(t, used);
                }
                Message::File(path) => match self.picking.take() {
                    Some(BrowseFor::Game) if !path.is_empty() => self.open_file(Path::new(&path)),
                    Some(BrowseFor::Setting(k)) if !path.is_empty() => self.set(self.menu.scope, k, Some(Value::Text(path))),
                    _ => {}
                },
                Message::Text(t) => match self.writing {
                    TextFor::Profile => self.menu.profile_name = t,
                    TextFor::Search => self.menu.search = t,
                },
            }
        }
    }

    /// Un doigt sur l'écran : commande affichée, sinon visée du pistolet.
    fn touched(&mut self, t: winit::event::Touch, used: bool) {
        let Some(sc) = &self.screen else { return };
        let size = egui::vec2(sc.config.width as f32, sc.config.height as f32);
        let at = (t.location.x, t.location.y);
        let buttons = self.game.as_ref().map_or(&[][..], |g| g.system.info.buttons);
        let mut spot = None;
        match t.phase {
            _ if self.menu_open || used => self.touch.clear(),
            TouchPhase::Started => spot = Some(self.touch.down(t.id, at, size, buttons, &self.settings)),
            TouchPhase::Moved => self.touch.moved(t.id, at, size, buttons, &self.settings),
            _ => self.touch.up(t.id),
        }
        match spot {
            Some(Some(Spot::Menu)) => {
                self.touch.clear();
                self.menu_open = true;
            }
            Some(None) => {
                self.pointer = Some(at);
                self.shot = Some((at, Instant::now() + SHORTEST_CLICK));
                self.aiming = Some(t.id);
            }
            _ => {}
        }
        if self.aiming == Some(t.id) {
            self.pointer = Some(at);
            self.clicked = matches!(t.phase, TouchPhase::Started | TouchPhase::Moved) && !used;
            if !self.clicked {
                self.aiming = None;
            }
        }
    }

    #[cfg(not(target_os = "android"))]
    fn browse(&mut self, ext: &[&str], target: BrowseFor) {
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
            (Some(p), BrowseFor::Setting(k)) => {
                self.set(self.menu.scope, k, Some(Value::Text(p.to_string_lossy().into())))
            }
            (None, _) => {}
        }
    }

    fn act(&mut self, a: Action) {
        match a {
            Action::Browse(ext, target) => self.browse(ext, target),
            Action::Resume => self.menu_open = self.game.is_none(),
            Action::Reset => {
                if let Some(g) = &mut self.game {
                    g.core.reset();
                    self.menu_open = false;
                }
            }
            Action::Slot(s) => {
                if let Some(g) = &mut self.game {
                    g.slot = s;
                    self.tell(format!("Emplacement {s}"));
                }
            }
            Action::Save | Action::Load => {
                let Some(g) = &mut self.game else { return };
                let slot = g.slot.to_string();
                let (r, text) = if matches!(a, Action::Save) {
                    (g.save_state(&slot), "État sauvegardé")
                } else {
                    (g.load_state(&slot), "État chargé")
                };
                match r {
                    Ok(()) => {
                        self.tell(format!("{text} ({slot})"));
                        self.menu_open = false;
                    }
                    Err(e) => self.say(e),
                }
            }
            Action::Set(scope, k, v) => self.set(scope, &k, v),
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
            Action::Quit => self.quit = true,
            Action::AskText(what, now) => {
                self.writing = what;
                #[cfg(target_os = "android")]
                crate::android::ask("text", &now);
                #[cfg(not(target_os = "android"))]
                let _ = now;
            }
        }
    }

    fn hotkeys(&mut self) {
        for p in self.inputs.take_pressed() {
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
            } else if is("hot.menu") || is("hot.menu_pad") {
                self.menu_open = !self.menu_open || self.game.is_none();
            } else if self.menu_open {
                self.navigate(&p);
            } else if is("hot.save") || is("hot.save_pad") {
                self.act(Action::Save);
            } else if is("hot.load") || is("hot.load_pad") {
                self.act(Action::Load);
            } else if is("hot.slot") {
                let s = self.game.as_ref().map_or(0, |g| (g.slot + 1) % 10);
                self.act(Action::Slot(s));
            } else if is("hot.pause") {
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
            } else if is("hot.screenshot") {
                self.screenshot = true;
            } else if is("hot.fullscreen") {
                self.toggle_fullscreen();
            }
        }
    }

    /// Croix et boutons de la manette dans le menu.
    fn navigate(&mut self, p: &str) {
        use egui::Key;
        let key = match p {
            "pad:DPadUp" | "pad:StickUp" => Key::ArrowUp,
            "pad:DPadDown" | "pad:StickDown" => Key::ArrowDown,
            "pad:DPadLeft" | "pad:StickLeft" => Key::ArrowLeft,
            "pad:DPadRight" | "pad:StickRight" => Key::ArrowRight,
            "pad:South" => Key::Enter,
            "pad:East" => {
                self.menu_open = self.game.is_none();
                return;
            }
            _ => return,
        };
        if let Some(s) = &mut self.screen {
            for pressed in [true, false] {
                s.egui.egui_input_mut().events.push(egui::Event::Key {
                    key, physical_key: None, pressed, repeat: false, modifiers: Default::default(),
                });
            }
        }
    }

    fn toggle_fullscreen(&mut self) {
        if let Some(s) = &self.screen {
            let next = s.window.fullscreen().is_none().then_some(Fullscreen::Borderless(None));
            s.window.set_fullscreen(next);
        }
    }

    /// Souris ramenée à l'image de la console.
    fn aim(&self) -> Option<Pointer> {
        let shot = self.shot.filter(|s| Instant::now() < s.1);
        let (x, y) = shot.map(|s| s.0).or(self.pointer)?;
        let (sc, g) = (self.screen.as_ref()?, self.game.as_ref()?);
        let aspect = video::aspect(&self.settings, &g.frame);
        let (r, _) = sc.renderer.layout(&g.frame, &self.settings, aspect, sc.config.width as f32, sc.config.height as f32);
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
        let size = self.screen.as_ref().map(|s| egui::vec2(s.config.width as f32, s.config.height as f32));
        let s = &self.settings;
        let Some(g) = self.game.as_mut().filter(|_| !stop || one) else {
            self.owed = 0.0;
            return false;
        };
        let held = |k: &str| self.inputs.held(s.text(k)) || self.inputs.held(s.text(&format!("{k}_pad")));
        let fast = if s.bool("emu.fast_toggle") { self.fast } else { held("hot.fast") };
        let back = held("hot.rewind") && s.bool("emu.rewind");
        let mut speed = s.int("emu.speed") as f64 / 100.0;
        if fast {
            speed *= s.int("emu.fast_speed") as f64;
        }
        let rate = g.core.audio_rate();
        let frame = 1.0 / g.system.info.fps;
        self.owed += dt * speed;
        if one {
            self.owed = frame;
        }
        let mix = Mix::new(s, fast);
        let mut fresh = false;
        let started = Instant::now();
        while self.owed >= frame {
            if back {
                self.owed -= frame;
                fresh |= g.step_back();
                continue;
            }
            let mut input = self.inputs.state(s, g.tick);
            input.pointer = pointer;
            if let Some(size) = size {
                self.touch.press(&mut input.pads[0], size, g.system.info.buttons, s);
            }
            let run = guard(|| {
                #[cfg(debug_assertions)]
                assert!(g.tick != 120 || std::env::var_os("PANNE_JEU").is_none(), "panne provoquée");
                g.run(&input, s, s.bool("emu.rewind"));
            });
            if let Err(e) = run {
                self.crashed(e);
                return false;
            }
            fresh = true;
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
        }
        if self.last_flush.elapsed() > Duration::from_secs(3) {
            self.last_flush = Instant::now();
            let r = g.flush_save();
            self.check(r);
        }
        fresh
    }

    fn tick(&mut self, events: &ActiveEventLoop) {
        #[cfg(target_os = "android")]
        self.receive();
        self.inputs.poll();
        if !self.focused {
            self.inputs.release_all();
            self.inputs.take_pressed();
        }
        self.hotkeys();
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
        let failing = self.screen.as_ref().and_then(|s| s.failing).is_some_and(|t| t.elapsed() > Duration::from_secs(1));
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
        let actions = match self.draw(fresh) {
            Ok(a) => a,
            Err(e) => {
                self.say(e);
                vec![]
            }
        };
        actions.into_iter().for_each(|a| self.act(a));
        if std::mem::take(&mut self.screenshot) && let Some(g) = &self.game {
            match g.screenshot() {
                Ok(p) => self.tell(format!("Capture : {}", p.display())),
                Err(e) => self.say(e),
            }
        }
        if self.quit {
            events.exit();
        }
    }

    /// La carte graphique a été perdue. Le pilote met parfois quelques secondes à revenir.
    fn rebuild_screen(&mut self, events: &ActiveEventLoop) {
        let Some(old) = self.screen.take() else { return };
        let full = old.window.fullscreen().is_some();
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
        let Screen { surface, renderer, egui_gpu, egui, gpu, window, .. } = old;
        let _ = guard(|| drop(surface));
        let _ = guard(|| drop((renderer, egui_gpu, egui, gpu)));
        drop(window);
        for _ in 0..10 {
            match Screen::new(events, &self.settings) {
                Ok(s) => {
                    s.window.set_fullscreen(full.then_some(Fullscreen::Borderless(None)));
                    if let Some(g) = &self.game {
                        s.window.set_title(&format!("{} — MultiRust", g.name));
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

    fn draw(&mut self, fresh: bool) -> Result<Vec<Action>, String> {
        let Some(sc) = &mut self.screen else { return Ok(vec![]) };
        let (w, h) = (sc.config.width, sc.config.height);
        let shader_dir = self.dirs.sub("shaders");
        let mut errors = vec![];
        let mut keep = |r: Result<(), String>| errors.extend(r.err());
        keep(sc.renderer.sync_shader(&sc.gpu, &self.settings, &shader_dir, &self.blocked, false));
        let mut aspect = 1.0;
        if let Some(g) = &self.game {
            aspect = video::aspect(&self.settings, &g.frame);
            let id = g.system.info.id;
            let src = bezel::choose(&self.settings, &self.dirs.sub("bezels"), id, &g.name);
            keep(sc.renderer.sync_bezel(&sc.gpu, src, id, w, h, aspect));
        }

        let mut actions = vec![];
        let input = sc.egui.take_egui_input(&sc.window);
        let ctx = sc.egui.egui_ctx().clone();
        let message = self.message.as_ref().filter(|m| m.1.elapsed() < SHOWN).map(|m| m.0.clone());
        let mut full = ctx.run_ui(input, |ui| {
            if self.menu_open {
                let g = self.game.as_ref();
                let slot = g.map_or(0, |g| g.slot);
                actions.extend(self.menu.show(ui, &View {
                    cfg: &self.cfg,
                    game: g.map(|g| (g.name.as_str(), g.system.info.name)),
                    core_defs: g.map_or(&[], |g| g.system.info.settings),
                    slot,
                    slot_used: g.is_some_and(|g| g.has_state(&slot.to_string())),
                    shader: sc.renderer.shader.as_ref(),
                    shader_loading: sc.renderer.loading(),
                    shader_dir: &shader_dir,
                    launch: &self.launch,
                }));
            }
            if let Some(g) = self.game.as_ref().filter(|_| !self.menu_open && self.touch.visible(&self.settings)) {
                let (size, buttons) = (egui::vec2(w as f32, h as f32), g.system.info.buttons);
                let mut pad = self.inputs.state(&self.settings, g.tick).pads[0];
                self.touch.press(&mut pad, size, buttons, &self.settings);
                self.touch.draw(ui.ctx(), size, buttons, &self.settings, &pad);
            }
            if self.settings.bool("video.fps") && !self.menu_open {
                egui::Area::new(egui::Id::unique("fps")).anchor(egui::Align2::RIGHT_TOP, [-12.0, 12.0]).show(ui.ctx(), |ui| {
                    let text = egui::RichText::new(format!("{:.0}", self.fps.2)).size(16.0).color(egui::Color32::YELLOW);
                    ui.add(egui::Label::new(text).extend());
                });
            }
            let text = message.clone().or_else(|| self.paused.then(|| "Pause".into()));
            if let Some(t) = text {
                egui::Area::new(egui::Id::unique("message")).anchor(egui::Align2::LEFT_BOTTOM, [16.0, -16.0]).show(ui.ctx(), |ui| {
                    egui::Frame::popup(ui.style()).show(ui, |ui| ui.label(egui::RichText::new(t).size(16.0)));
                });
            }
        });
        sc.egui.handle_platform_output(&sc.window, full.platform_output);
        sc.window.set_cursor_visible(self.menu_open || !self.settings.bool("input.hide_cursor"));

        // Les textures du menu doivent être envoyées même si l'image est abandonnée ensuite.
        for (id, deltas) in &full.textures_delta.set {
            for d in deltas {
                sc.egui_gpu.update_texture(&sc.gpu.device, &sc.gpu.queue, *id, d);
            }
        }
        use wgpu::CurrentSurfaceTexture as T;
        let output = match sc.surface.get_current_texture() {
            T::Success(t) | T::Suboptimal(t) => {
                sc.failing = None;
                Some(t)
            }
            T::Lost | T::Outdated | T::Validation => {
                sc.failing.get_or_insert_with(Instant::now);
                sc.surface.configure(&sc.gpu.device, &sc.config);
                None
            }
            // Fenêtre cachée : on évite de tourner à vide.
            _ => {
                std::thread::sleep(Duration::from_millis(5));
                None
            }
        };
        if let Some(output) = output {
            let view = output.texture.create_view(&Default::default());
            let mut enc = sc.gpu.device.create_command_encoder(&Default::default());
            let frame = self.game.as_ref().map(|g| &g.frame);
            keep(sc.renderer.draw(&sc.gpu, &mut enc, &view, (w, h), frame, aspect, &self.settings, fresh));
            let jobs = ctx.tessellate(full.shapes, full.pixels_per_point);
            let desc = egui_wgpu::ScreenDescriptor { size_in_pixels: [w, h], pixels_per_point: full.pixels_per_point };
            let mut cmds = sc.egui_gpu.update_buffers(&sc.gpu.device, &sc.gpu.queue, &mut enc, &jobs, &desc);
            {
                let pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("menu"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
                    })],
                    ..Default::default()
                });
                sc.egui_gpu.render(&mut pass.forget_lifetime(), &jobs, &desc);
            }
            cmds.push(enc.finish());
            sc.gpu.queue.submit(cmds);
            sc.window.pre_present_notify();
            sc.gpu.queue.present(output);
        }
        for id in &full.textures_delta.free {
            sc.egui_gpu.free_texture(id);
        }
        full.textures_delta.clear();
        if let Some(e) = errors.into_iter().next() {
            self.say(e);
        }
        Ok(actions)
    }
}

impl Screen {
    fn new(events: &ActiveEventLoop, s: &Settings) -> Result<Self, String> {
        let mut attr = Window::default_attributes()
            .with_title("MultiRust")
            .with_inner_size(winit::dpi::LogicalSize::new(1280.0, 720.0));
        if s.bool("video.fullscreen") {
            attr = attr.with_fullscreen(Some(Fullscreen::Borderless(None)));
        }
        let window = Arc::new(events.create_window(attr).map_err(|e| e.to_string())?);
        let instance = wgpu::Instance::default();
        let surface = instance.create_surface(window.clone()).map_err(|e| e.to_string())?;
        let (gpu, adapter) = Gpu::new(&instance, Some(&surface))?;
        let caps = surface.get_capabilities(&adapter);
        // Les shaders et le menu attendent une cible sans conversion sRGB.
        let format = caps.formats.iter().copied().find(|f| {
            matches!(f, wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Rgba8Unorm)
        }).or(caps.formats.first().copied()).ok_or("affichage non pris en charge")?;
        let no_vsync = [wgpu::PresentMode::Mailbox, wgpu::PresentMode::Immediate]
            .into_iter().find(|m| caps.present_modes.contains(m)).unwrap_or(wgpu::PresentMode::Fifo);
        let size = window.inner_size();
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width: size.width.max(1),
            height: size.height.max(1),
            present_mode: wgpu::PresentMode::Fifo,
            desired_maximum_frame_latency: 1,
            alpha_mode: caps.alpha_modes[0],
            color_space: wgpu::SurfaceColorSpace::Auto,
            view_formats: vec![],
        };
        surface.configure(&gpu.device, &config);
        let egui = egui_winit::State::new(
            egui::Context::default(), egui::ViewportId::ROOT, &window, Some(window.scale_factor() as f32), None,
            Some(gpu.device.limits().max_texture_dimension_2d as usize),
        );
        let egui_gpu = egui_wgpu::Renderer::new(&gpu.device, format, Default::default());
        let mut sc = Self { renderer: Renderer::new(&gpu, format), surface, config, gpu, egui, egui_gpu, no_vsync, failing: None, window };
        sc.set_vsync(s.bool("video.vsync"));
        Ok(sc)
    }

    fn set_vsync(&mut self, on: bool) {
        self.config.present_mode = if on { wgpu::PresentMode::Fifo } else { self.no_vsync };
        self.surface.configure(&self.gpu.device, &self.config);
    }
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
                    s.window.set_title(&format!("{} — MultiRust", g.name));
                }
                self.screen = Some(s);
            }
            Err(e) => {
                self.fatal = Some(e);
                events.exit();
            }
        }
        self.clock = Instant::now();
        events.set_control_flow(ControlFlow::Poll);
    }

    /// Android retire la fenêtre quand on passe à une autre application, et peut
    /// ensuite arrêter le programme sans prévenir : tout doit être enregistré ici.
    fn suspended(&mut self, events: &ActiveEventLoop) {
        if let Some(g) = &mut self.game {
            let mut r = g.flush_save();
            if self.settings.bool("emu.auto_state") {
                r = r.and(g.save_state("auto"));
            }
            self.check(r);
        }
        self.save_settings();
        self.inputs.release_all();
        self.touch.clear();
        (self.screen, self.audio) = (None, None);
        events.set_control_flow(ControlFlow::Wait);
    }

    fn window_event(&mut self, events: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        let Some(sc) = &mut self.screen else { return };
        let used = self.menu_open && sc.egui.on_window_event(&sc.window, &event).consumed;
        match event {
            WindowEvent::CloseRequested => events.exit(),
            WindowEvent::Resized(s) if s.width > 0 && s.height > 0 => {
                (sc.config.width, sc.config.height) = (s.width, s.height);
                sc.surface.configure(&sc.gpu.device, &sc.config);
            }
            WindowEvent::Focused(f) => self.focused = f,
            WindowEvent::DroppedFile(p) => self.open_file(&p),
            WindowEvent::CursorMoved { position, .. } => self.pointer = Some((position.x, position.y)),
            WindowEvent::CursorLeft { .. } => self.pointer = None,
            WindowEvent::MouseInput { state, button: MouseButton::Left, .. } => {
                self.clicked = state == ElementState::Pressed && !used;
                if self.clicked {
                    self.shot = self.pointer.map(|p| (p, Instant::now() + SHORTEST_CLICK));
                }
            }
            WindowEvent::Touch(t) => self.touched(t, used),
            WindowEvent::KeyboardInput { event, .. } => {
                let down = event.state == ElementState::Pressed;
                if let PhysicalKey::Code(c) = event.physical_key
                    && !event.repeat
                    && (!down || !used || self.menu.capture.is_some() || c == winit::keyboard::KeyCode::Escape)
                {
                    self.inputs.key(c, down);
                }
            }
            WindowEvent::RedrawRequested => self.tick(events),
            _ => {}
        }
    }

    fn about_to_wait(&mut self, _: &ActiveEventLoop) {
        if let Some(s) = &self.screen {
            s.window.request_redraw();
        }
    }
}
