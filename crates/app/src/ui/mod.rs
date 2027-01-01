//! Ce qui est commun aux deux écrans : polices, couleurs, icônes, et le
//! passage d'egui à la carte graphique.

mod chart;
mod stage;
pub mod dash;
pub mod detail;
pub mod menu;
pub mod plan;
pub mod postcard;
pub mod presets;
pub mod start;
pub mod words;

use crate::video::Gpu;
use egui::{Align2, Color32, CornerRadius, Event, FontFamily, FontId, Pos2, Rect, Ui, Vec2, pos2, vec2};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc::{Receiver, Sender, channel}};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq)]
pub enum TextFor { Game, Profile, Search, Setting, Cheat, Code, /// Jeu à régler à part.
    Pick,
    /// Compte RetroAchievements : l'identifiant, puis le mot de passe.
    Login, Secret }

#[derive(Clone, Copy, PartialEq)]
pub enum BrowseFor { Game, /// Modification à appliquer au jeu en cours.
    Patch, /// Autre disque du jeu en cours.
    Disc, Setting(&'static str) }

/// « Disque 1 sur 3 », pour un jeu qui en a plusieurs.
pub fn disc(g: &crate::game::Game) -> Option<String> {
    let n = g.disc?;
    Some(if g.discs.len() > 1 { format!("Disque {n} sur {}", g.discs.len()) } else { format!("Disque {n}") })
}

/// Ce que l'interface demande à l'application.
pub enum Action {
    Browse(&'static [&'static str], BrowseFor),
    Resume,
    Menu,
    Reset,
    /// Met le disque suivant dans la console.
    Disc,
    Save(u32),
    Load(u32),
    Erase(u32),
    Slot(u32),
    LoadBackup(usize),
    /// Fabrique une image à partager.
    Postcard,
    /// La vidéo des dernières secondes.
    Clip,
    /// Coche ou décoche un boss battu.
    Beaten(u16),
    /// Vide le journal d'aventure.
    NewStory,
    /// Garde un moment ici, à la demande.
    Keep,
    /// Revient à un moment gardé tout seul.
    Moment(u64),
    /// Pose un repère sur la carte ; `false` : l'enlève.
    Pin(crate::pins::Pin, bool),
    Keys(Vec<crate::keys::Key>),
    /// Boutons tenus depuis le compagnon, puis ceux en rafale. Envoyé à chaque image.
    Press(u32, u32),
    /// Lieu à montrer sur la carte ; `None` : celui du joueur.
    Look(Option<u64>),
    /// Lance un jeu de la bibliothèque, avec des options comme celles d'un frontend.
    Play(String, Vec<(&'static str, String)>),
    /// Favori ou non.
    Love((usize, usize)),
    /// Choisit un dossier de jeux.
    AddRoot,
    DropRoot(usize),
    /// Déplace une console : de cette place à cette autre.
    Shift(usize, usize),
    /// Range les réglages ou l'accueil autrement.
    Mine(crate::mine::Do),
    /// Rend aux consoles leur ordre de départ.
    Unsort,
    Rescan,
    /// Marque un jeu comme fini, ou l'inverse : sa console et son nom.
    Done(String, String),
    /// Relire les équipes ; échanger deux Pokémon (jeu, rang) ; revenir sur le dernier échange.
    Teams,
    Trade((usize, usize), (usize, usize)),
    Untrade,
    /// Cherche une nouvelle version, ou propose celle qui est parue.
    Update,
    /// Télécharge les jaquettes, ou arrête.
    Covers,
    /// Saute à cette lettre dans la liste.
    Letter(char),
    /// Sans jeu : régler une console, ou un de ses dossiers, ou de nouveau tous les jeux.
    Aim(Option<&'static str>, Option<String>),
    /// Remet des niveaux de réglages comme à l'origine, puis les retrouve.
    Wipe(Vec<std::path::PathBuf>),
    Unwipe,
    /// Donne à ce niveau les réglages de ces fichiers.
    Adopt(crate::config::Scope, Vec<std::path::PathBuf>),
    /// Console d'un dossier dont le nom ne suffit pas.
    Tell(String, &'static str),
    /// Sauvegarde là où le joueur l'a choisi dans ses réglages.
    Quick,
    /// Fin des réglages d'un jeu qui ne tourne pas.
    Untarget,
    /// Rouvre un des derniers jeux ; `false` : l'oublie.
    Recent(usize, bool),
    /// Le même, sans reprendre la partie quittée.
    Fresh(usize),
    /// Ferme le jeu et revient à l'accueil.
    Home,
    UndoLoad,
    UndoSave,
    Set(crate::config::Scope, String, Option<emu_core::Value>),
    /// Change un réglage au niveau qui compte en ce moment.
    Tune(&'static str, emu_core::Value),
    Profile(Option<String>),
    SaveProfile(String),
    EraseProfile(String),
    Pause,
    Fast,
    /// Tant que le bouton reste tenu.
    Rewind,
    Capture,
    Cheat(crate::cheats::Do),
    /// Compte RetroAchievements : identifiant et mot de passe.
    SignIn(String, String),
    SignOut,
    Order(companion::Order),
    /// Oublie la carte assemblée jusqu'ici.
    ForgetMap,
    Favorite(String),
    Copy(String),
    /// Écrit les fichiers de consoles pour Cocoon.
    Frontends,
    Quit,
    /// Android : saisie dans une boîte du système, avec son clavier.
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    AskText(TextFor, String),
    /// Revient de quelques secondes d'un coup.
    Back(u32),
}

pub mod icon {
    pub const INFINITE: &str = "\u{e634}";
    pub const HOME: &str = "\u{e2c2}";
    pub const PAD: &str = "\u{e26e}";
    pub const STATES: &str = "\u{e466}";
    pub const SCREEN: &str = "\u{e32e}";
    pub const BRUSH: &str = "\u{e6f0}";
    pub const FRAME: &str = "\u{e626}";
    pub const SOUND: &str = "\u{e44a}";
    pub const CHIP: &str = "\u{e610}";
    pub const KEYS: &str = "\u{e2d8}";
    pub const TABLET: &str = "\u{e1e6}";
    pub const GEAR: &str = "\u{e270}";
    pub const USER: &str = "\u{e4c4}";
    pub const PLAY: &str = "\u{e3d0}";
    pub const PAUSE: &str = "\u{e39e}";
    pub const FAST: &str = "\u{e6a6}";
    pub const BACK: &str = "\u{e6a8}";
    pub const CAMERA: &str = "\u{e10e}";
    pub const RESET: &str = "\u{e038}";
    pub const FOLDER: &str = "\u{e256}";
    pub const QUIT: &str = "\u{e42a}";
    pub const SAVE: &str = "\u{e248}";
    pub const LOAD: &str = "\u{e20c}";
    pub const TRASH: &str = "\u{e4a6}";
    pub const STAR: &str = "\u{e46a}";
    pub const SEARCH: &str = "\u{e30c}";
    pub const SLIDERS: &str = "\u{e432}";
    pub const RIGHT: &str = "\u{e13a}";
    pub const LEFT: &str = "\u{e138}";
    pub const CHECK: &str = "\u{e182}";
    pub const CROSS: &str = "\u{e4f6}";
    pub const MAP: &str = "\u{e31a}";
    pub const GLOBE: &str = "\u{e288}";
    pub const DISC: &str = "\u{e564}";
    pub const LEAF: &str = "\u{e2da}";
    pub const SHIELD: &str = "\u{e40a}";
    pub const FLASK: &str = "\u{e79e}";
    pub const PC: &str = "\u{e560}";
    pub const TEAM: &str = "\u{e68e}";
    pub const SWORD: &str = "\u{e5ba}";
    pub const BAG: &str = "\u{e922}";
    pub const BOLT: &str = "\u{e2de}";
    pub const INFO: &str = "\u{e2ce}";
    pub const HEART: &str = "\u{e2a8}";
    pub const MONEY: &str = "\u{e78e}";
    pub const CLOCK: &str = "\u{e19a}";
    pub const BADGE: &str = "\u{e320}";
    pub const BOOK: &str = "\u{e0e6}";
    pub const KEY: &str = "\u{e2d6}";
    pub const PLACE: &str = "\u{e316}";
    pub const FOCUS: &str = "\u{e1d6}";
    pub const PLUS: &str = "\u{e3d4}";
    pub const MINUS: &str = "\u{e32a}";
    pub const WAND: &str = "\u{e6b6}";
    pub const SUN: &str = "\u{e472}";
    pub const MUTE: &str = "\u{e45a}";
    pub const WARNING: &str = "\u{e4e0}";
    pub const LIST: &str = "\u{e2f0}";
    pub const RUN: &str = "\u{e730}";
    pub const LIFE: &str = "\u{e436}";
    pub const BOMB: &str = "\u{ee0a}";
    pub const AMMO: &str = "\u{e3fc}";
    pub const COIN: &str = "\u{e60e}";
    pub const RING: &str = "\u{e3ee}";
    pub const ENERGY: &str = "\u{e2ac}";
    pub const COPY: &str = "\u{e1ca}";
}

/// Couleurs de l'interface.
#[derive(Clone, Copy)]
pub struct Look {
    pub accent: Color32,
    pub panel: Color32,
    pub card: Color32,
    pub raised: Color32,
    pub text: Color32,
    pub dim: Color32,
}
pub const GOOD: Color32 = Color32::from_rgb(0x57, 0xD0, 0x8A);
pub const WARN: Color32 = Color32::from_rgb(0xF2, 0xB8, 0x4B);
pub const BAD: Color32 = Color32::from_rgb(0xF0, 0x5D, 0x5E);

pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_premultiplied(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()), f(a.a(), b.a()))
}

/// La couleur de chaque console.
fn own(system: &str) -> [u8; 3] {
    match system {
        "gb" => [0xA6, 0xCE, 0x4E],
        "gbc" => [0xA8, 0x7C, 0xFF],
        "sms" => [0xFF, 0x64, 0x5E],
        "gg" => [0x35, 0xC9, 0xB8],
        "md" => [0x4C, 0x9B, 0xFF],
        "fds" => [0xFF, 0xB8, 0x4D],
        "snes" => [0x9B, 0x86, 0xF5],
        "gba" => [0x7C, 0x7B, 0xFF],
        "nes" => [0xF2, 0x5C, 0x5C],
        "psx" => [0x5B, 0xB4, 0xF0],
        "n64" => [0xE8, 0x86, 0x3E],
        "psp" => [0x3E, 0xC1, 0xE0],
        _ => [0x7E, 0x8C, 0xFF],
    }
}
pub fn tint(system: &str) -> Color32 {
    let [r, g, b] = own(system);
    Color32::from_rgb(r, g, b)
}

/// Les thèmes : nom gardé, fond, carte, carte choisie, et sa propre couleur de boutons.
type Theme = (&'static str, u32, u32, u32, Option<u32>);
pub const THEMES: [Theme; 12] = [
    ("dark", 0x101219, 0x1A1D27, 0x282C3A, None),
    ("black", 0x000000, 0x121214, 0x222226, None),
    ("light", 0xF3F4F8, 0xFFFFFF, 0xE2E5EE, None),
    ("night", 0x0A122B, 0x121F45, 0x1F3266, Some(0x62A8FF)),
    ("rpg", 0x060A2E, 0x101C68, 0x2236A0, Some(0xF2D06B)),
    ("paper", 0xE9DDC2, 0xF7EFDC, 0xD9C8A2, Some(0x96531A)),
    ("sunset", 0x22111A, 0x361A27, 0x52293A, Some(0xFF8A5C)),
    ("sakura", 0xFBEEF3, 0xFFFFFF, 0xF2D3DE, Some(0xC93A72)),
    ("gameboy", 0x111C10, 0x1C2C1A, 0x2D4429, Some(0xA9CC2E)),
    ("snes", 0xD9D6DF, 0xF0EEF4, 0xC3BDD0, Some(0x57499E)),
    ("nes", 0x191818, 0x272525, 0x3C3838, Some(0xF0564C)),
    ("psx", 0x15181E, 0x212630, 0x343C4A, Some(0x5DB4D8)),
];

impl Look {
    pub fn new(s: &emu_core::Settings, system: Option<&str>) -> Self {
        let accent = match s.text("ui.color") {
            "auto" => own(system.unwrap_or("")),
            "blue" => [0x4C, 0x9B, 0xFF],
            "violet" => [0xA8, 0x7C, 0xFF],
            "pink" => [0xFF, 0x6F, 0xB5],
            "red" => [0xFF, 0x64, 0x5E],
            "orange" => [0xFF, 0x9F, 0x45],
            "yellow" => [0xF5, 0xCB, 0x4B],
            "green" => [0x5F, 0xD0, 0x7A],
            _ => [0x35, 0xC9, 0xB8],
        };
        let hex = |c: u32| Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8);
        let t = THEMES.iter().find(|t| t.0 == s.text("ui.theme")).unwrap_or(&THEMES[0]);
        let own = (s.text("ui.color") == "auto").then_some(t.4).flatten();
        let mut accent = own.map_or(Color32::from_rgb(accent[0], accent[1], accent[2]), hex);
        let (mut panel, mut card, mut raised) = (hex(t.1), hex(t.2), hex(t.3));
        if t.0 == "dark" {
            // Le fond prend une pointe de la couleur choisie.
            (panel, card, raised) = (mix(panel, accent, 0.025), mix(card, accent, 0.04), mix(raised, accent, 0.07));
        }
        let light = panel.r() > 128;
        if light && own.is_none() { accent = mix(accent, hex(0x202038), 0.25) }
        // Le texte prend un peu de la teinte du thème.
        let (text, dim) = if light { (mix(hex(0x1D202B), raised, 0.04), mix(hex(0x4A5064), raised, 0.12)) } else { (hex(0xEEF0F7), if own.is_some() { hex(0xB4BACB) } else { hex(0x9CA3B8) }) };
        Self { accent, panel, card, raised, text, dim }
    }

    pub fn light(&self) -> bool { self.panel.r() > 128 }

    /// Texte lisible posé sur cette couleur.
    pub fn over(&self, c: Color32) -> Color32 {
        let l = c.r() as f32 * 0.3 + c.g() as f32 * 0.59 + c.b() as f32 * 0.11;
        if l > 140.0 { Color32::from_rgb(0x14, 0x16, 0x1E) } else { Color32::WHITE }
    }
}

pub fn title(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("title".into()))
}
pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}
pub fn body(size: f32) -> FontId {
    FontId::proportional(size)
}
pub fn icons(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("icon".into()))
}

fn fonts() -> egui::FontDefinitions {
    use egui::epaint::text::VariationCoords;
    let mut f = egui::FontDefinitions::default();
    let mut add = |name: &str, bytes: &'static [u8], weight: Option<f32>| {
        let mut d = egui::FontData::from_static(bytes);
        if let Some(w) = weight {
            d.tweak.coords = VariationCoords::new([(b"wght", w)]);
        }
        f.font_data.insert(name.into(), Arc::new(d));
    };
    let nunito = include_bytes!("../../assets/Nunito.ttf");
    add("nunito", nunito, Some(560.0));
    add("nunito-bold", nunito, Some(800.0));
    add("outfit", include_bytes!("../../assets/Outfit.ttf"), Some(650.0));
    add("phosphor", include_bytes!("../../assets/Phosphor-Fill.ttf"), None);
    // Les polices d'origine prennent le relais pour les signes rares.
    let rest = f.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    for (family, first) in [
        (FontFamily::Proportional, "nunito"), (FontFamily::Name("bold".into()), "nunito-bold"),
        (FontFamily::Name("title".into()), "outfit"), (FontFamily::Name("icon".into()), "phosphor"),
    ] {
        f.families.insert(family, std::iter::once(first.to_string()).chain(rest.iter().cloned()).collect());
    }
    f
}

/// Texte coupé d'un « … » s'il dépasse `width`. Rend sa largeur.
#[allow(clippy::too_many_arguments)]
pub fn label(p: &egui::Painter, at: Pos2, align: Align2, text: &str, font: FontId, color: Color32, width: f32) -> f32 {
    let mut job = egui::text::LayoutJob::simple_singleline(crate::lang::tr(text).into_owned(), font, color);
    job.wrap = egui::text::TextWrapping { max_width: width.max(1.0), max_rows: 1, break_anywhere: true, overflow_character: Some('…') };
    let g = p.layout_job(job);
    let r = align.anchor_size(at, g.size());
    let w = g.size().x;
    p.galley(r.min, g, color);
    w
}

/// Ce que les réglages doivent savoir de la console et du jeu en cours.
pub fn aim(system: Option<&'static emu_core::SystemInfo>, status: Option<&companion::Status>) -> plan::Aim {
    // Sans jeu lancé, on se fie aux consoles où de tels jeux existent.
    let creatures = status.map_or(system.is_some_and(|s| matches!(s.id, "gb" | "gbc" | "gba")), |s| !s.dex.is_empty() || !s.team.is_empty() || s.battle.is_some());
    plan::Aim { system, creatures }
}

/// Comme `label`, mais réduit un peu les lettres avant de couper.
pub fn fit(p: &egui::Painter, at: Pos2, align: Align2, text: &str, font: FontId, color: Color32, width: f32) -> f32 {
    let w = p.layout_no_wrap(crate::lang::tr(text).into_owned(), font.clone(), color).size().x;
    let size = font.size * (width / w.max(1.0)).clamp(0.74, 1.0);
    label(p, at, align, text, FontId { size, ..font }, color, width)
}

/// Une touche dans sa pastille, puis ce qu'elle fait. Rend l'endroit où poser la suivante.
pub fn hint(p: &egui::Painter, at: Pos2, look: &Look, key: &str, text: &str) -> Pos2 {
    // Les flèches n'existent que dans la police d'icônes.
    let g = if key == "◀ ▶" { p.layout_no_wrap(format!("{} {}", icon::LEFT, icon::RIGHT), icons(10.0), look.panel) } else { p.layout_no_wrap(key.into(), bold(11.0), look.panel) };
    let b = Rect::from_min_size(pos2(at.x, at.y - 9.0), vec2((g.size().x + 10.0).max(18.0), 18.0));
    p.rect_filled(b, 9.0, look.dim);
    p.galley(b.center() - g.size() / 2.0, g, look.panel);
    let x = b.right() + 5.0;
    pos2(x + label(p, pos2(x, at.y), Align2::LEFT_CENTER, text, body(12.0), look.dim, 200.0) + 12.0, at.y)
}

/// L'heure et la batterie, calées à droite de `at` : en plein écran, Android cache les siennes.
/// Rend la largeur prise, ou zéro sur un appareil sans batterie.
pub fn vitals(p: &egui::Painter, at: Pos2, look: &Look, battery: Option<(u8, bool)>) -> f32 {
    let Some((level, plugged)) = battery else { return 0.0 };
    let ink = if plugged { GOOD } else if level <= 15 { BAD } else { look.dim };
    let b = Rect::from_center_size(at - vec2(16.0, 0.0), vec2(26.0, 13.0));
    p.rect_stroke(b, 4.0, egui::Stroke::new(1.5, ink), egui::StrokeKind::Inside);
    p.rect_filled(Rect::from_center_size(pos2(b.right() + 2.0, at.y), vec2(2.0, 5.0)), 1.0, ink);
    let room = b.shrink(3.0);
    p.rect_filled(Rect::from_min_size(room.min, vec2(room.width() * level.min(100) as f32 / 100.0, room.height())), 1.5, ink);
    let mut x = b.left() - 6.0;
    x -= label(p, pos2(x, at.y), Align2::RIGHT_CENTER, &format!("{level} %"), bold(13.0), look.dim, 60.0) + 14.0;
    x -= label(p, pos2(x, at.y), Align2::RIGHT_CENTER, &crate::clock::now(), bold(15.0), look.text, 60.0);
    at.x - x
}

/// Barre remplie de 0 à 1.
pub fn bar(p: &egui::Painter, r: Rect, v: f32, back: Color32, fill: Color32) {
    let round = r.height() / 2.0;
    p.rect_filled(r, round, back);
    if v > 0.0 {
        let w = (r.width() * v.clamp(0.0, 1.0)).max(r.height());
        p.rect_filled(Rect::from_min_size(r.min, vec2(w, r.height())), round, fill);
    }
}

/// Bouton dessiné : fond, icône, texte. Rend vrai au clic.
pub struct Tile<'a> { pub icon: &'a str, pub text: &'a str, pub on: bool, pub enabled: bool, /// Agit tant qu'on appuie.
    pub hold: bool }

pub fn tile(ui: &mut Ui, r: Rect, look: &Look, t: Tile) -> egui::Response {
    tile_as(ui, r, look, t, false)
}
/// `stack` : l'icône toujours au-dessus du nom.
pub fn tile_as(ui: &mut Ui, r: Rect, look: &Look, t: Tile, stack: bool) -> egui::Response {
    // `stack` en fait partie : « Accueil » est à la fois un lieu, dans la barre, et un onglet des réglages.
    let resp = ui.interact(r, ui.scope_id().with((t.icon, t.text, stack)), match (t.enabled, t.hold) {
        (false, _) => egui::Sense::hover(),
        // Capter le glissement empêcherait de faire défiler la liste sous le bouton.
        (_, false) => egui::Sense::click(),
        _ => egui::Sense::click_and_drag(),
    });
    let down = resp.is_pointer_button_down_on() && t.enabled;
    let hot = ui.ctx().animate_bool_with_time(resp.id.with("bas"), down, 0.08);
    let base = if t.on { look.accent } else { look.card };
    let fill = mix(base, if t.on { Color32::WHITE } else { look.raised }, hot * if t.on { 0.2 } else { 1.0 });
    let ink = if t.on { look.over(look.accent) } else if t.enabled { look.text } else { mix(look.dim, look.card, 0.55) };
    let r = r.shrink(hot * 1.5);
    let p = ui.painter();
    p.rect_filled(r, 14.0, fill);
    let big = (r.height() * 0.36).min(30.0);
    let tint = if t.on || !t.enabled { ink } else { look.accent };
    if t.text.is_empty() {
        p.text(r.center(), Align2::CENTER_CENTER, t.icon, icons(big), tint);
    } else if !stack && r.width() > r.height() * 1.9 {
        p.text(pos2(r.left() + 14.0, r.center().y), Align2::LEFT_CENTER, t.icon, icons(big), tint);
        label(p, pos2(r.left() + 20.0 + big, r.center().y), Align2::LEFT_CENTER, t.text, bold(14.0), ink, r.width() - big - 24.0);
    } else {
        p.text(r.center() - vec2(0.0, 10.0), Align2::CENTER_CENTER, t.icon, icons(big), tint);
        fit(p, pos2(r.center().x, r.bottom() - 11.0), Align2::CENTER_BOTTOM, t.text, bold(12.5), ink, r.width() - if r.width() < 70.0 { 2.0 } else { 10.0 });
    }
    resp
}

/// Où le doigt règle un curseur. Un geste surtout vertical fait défiler la page à la place.
pub fn slid(ui: &Ui, resp: &egui::Response) -> Option<Pos2> {
    let at = resp.interact_pointer_pos()?;
    let id = resp.id.with("défile");
    if resp.drag_started() {
        let d = at - ui.input(|i| i.pointer.press_origin()).unwrap_or(at);
        ui.data_mut(|m| m.insert_temp(id, d.y.abs() > d.x.abs()));
    }
    if resp.dragged() && ui.data(|m| m.get_temp(id)).unwrap_or(false) {
        ui.scroll_with_delta(vec2(0.0, resp.drag_delta().y));
        return None;
    }
    (resp.dragged() || resp.clicked()).then_some(at)
}

/// Un écran dessiné par egui. Les entrées lui sont données en pixels.
pub struct Canvas {
    pub ctx: egui::Context,
    renderer: egui_wgpu::Renderer,
    events: Vec<Event>,
    modifiers: egui::Modifiers,
    pointer: Pos2,
    /// Doigt qui tient lieu de souris.
    finger: Option<u64>,
    start: Instant,
    scale: f32,
    /// Quand egui veut être redessiné ; d'ici là rien ne bouge.
    due: Instant,
}

pub struct Drawn {
    jobs: Vec<egui::ClippedPrimitive>,
    size: egui_wgpu::ScreenDescriptor,
    free: Vec<egui::TextureId>,
}

impl Canvas {
    pub fn new(gpu: &Gpu, format: wgpu::TextureFormat) -> Self {
        let ctx = egui::Context::default();
        ctx.set_fonts(fonts());
        ctx.all_styles_mut(|s| {
            s.interaction.selectable_labels = false;
            s.spacing.item_spacing = vec2(8.0, 6.0);
            s.spacing.scroll = egui::style::ScrollStyle::floating();
        });
        // Un appui long doit répondre sans faire attendre.
        ctx.options_mut(|o| o.input_options.max_click_duration = 0.5);
        Self {
            ctx, renderer: egui_wgpu::Renderer::new(&gpu.device, format, Default::default()), events: vec![],
            modifiers: Default::default(), pointer: Pos2::ZERO, finger: None, start: Instant::now(), scale: 1.0, due: Instant::now(),
        }
    }

    /// Rien ne bouge ici : ni doigt posé, ni animation, ni entrée à traiter.
    pub fn resting(&self) -> bool {
        self.finger.is_none() && self.events.is_empty() && Instant::now() < self.due
    }

    fn at(&self, x: f64, y: f64) -> Pos2 {
        pos2(x as f32 / self.scale, y as f32 / self.scale)
    }
    pub fn moved(&mut self, x: f64, y: f64) {
        self.pointer = self.at(x, y);
        self.events.push(Event::PointerMoved(self.pointer));
    }
    pub fn gone(&mut self) {
        self.events.push(Event::PointerGone);
    }
    pub fn button(&mut self, button: egui::PointerButton, pressed: bool) {
        self.events.push(Event::PointerButton { pos: self.pointer, button, pressed, modifiers: self.modifiers });
    }
    pub fn wheel(&mut self, d: Vec2, lines: bool) {
        let unit = if lines { egui::MouseWheelUnit::Line } else { egui::MouseWheelUnit::Point };
        let delta = if lines { d } else { d / self.scale };
        self.events.push(Event::MouseWheel {
            unit, delta, phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Unknown, modifiers: self.modifiers,
        });
    }
    /// Les gestes à deux doigts viennent des touchers ; le premier doigt sert aussi de souris.
    pub fn touch(&mut self, id: u64, phase: egui::TouchPhase, x: f64, y: f64) {
        use egui::TouchPhase as T;
        let pos = self.at(x, y);
        self.events.push(Event::Touch { device_id: egui::TouchDeviceId(0), id: egui::TouchId(id), phase, pos, force: None });
        if self.finger.is_some_and(|f| f != id) {
            return;
        }
        self.pointer = pos;
        match phase {
            T::Start => {
                self.finger = Some(id);
                self.events.push(Event::PointerMoved(pos));
                self.button(egui::PointerButton::Primary, true);
            }
            T::Move => self.events.push(Event::PointerMoved(pos)),
            T::End | T::Cancel => {
                self.finger = None;
                if phase == T::End {
                    self.button(egui::PointerButton::Primary, false);
                }
                self.events.push(Event::PointerGone);
            }
        }
    }
    /// Frappe pour un champ de texte.
    pub fn typed(&mut self, key: Option<egui::Key>, text: Option<&str>) {
        if let Some(key) = key {
            for pressed in [true, false] {
                self.events.push(Event::Key { key, physical_key: None, pressed, repeat: false, modifiers: self.modifiers });
            }
        }
        if let Some(t) = text.filter(|t| !t.chars().any(char::is_control)) {
            self.events.push(Event::Text(t.into()));
        }
    }

    /// `scale` : pixels par point.
    pub fn run(&mut self, gpu: &Gpu, size: (u32, u32), scale: f32, ui: impl FnMut(&mut Ui)) -> Drawn {
        self.scale = scale;
        let mut views = egui::ViewportIdMap::default();
        views.insert(egui::ViewportId::ROOT, egui::ViewportInfo { native_pixels_per_point: Some(scale), ..Default::default() });
        let input = egui::RawInput {
            viewports: views,
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(size.0 as f32, size.1 as f32) / scale)),
            max_texture_side: Some(gpu.device.limits().max_texture_dimension_2d as usize),
            time: Some(self.start.elapsed().as_secs_f64()),
            events: std::mem::take(&mut self.events),
            ..Default::default()
        };
        let mut full = self.ctx.run_ui(input, ui);
        let wait = full.viewport_output.get(&egui::ViewportId::ROOT).map_or(Duration::ZERO, |v| v.repaint_delay);
        self.due = Instant::now() + wait.min(Duration::from_secs(60));
        for (id, deltas) in &full.textures_delta.set {
            for d in deltas {
                self.renderer.update_texture(&gpu.device, &gpu.queue, *id, d);
            }
        }
        let free = full.textures_delta.free.iter().copied().collect();
        full.textures_delta.clear();
        let k = full.pixels_per_point;
        Drawn {
            jobs: self.ctx.tessellate(full.shapes, k),
            size: egui_wgpu::ScreenDescriptor { size_in_pixels: [size.0, size.1], pixels_per_point: k },
            free,
        }
    }

    pub fn paint(&mut self, gpu: &Gpu, enc: &mut wgpu::CommandEncoder, view: &wgpu::TextureView, d: &Drawn, clear: Option<Color32>) -> Vec<wgpu::CommandBuffer> {
        let cmds = self.renderer.update_buffers(&gpu.device, &gpu.queue, enc, &d.jobs, &d.size);
        let load = match clear {
            // Rien à poser sur le jeu : relire tout l'écran pour ne rien y changer coûte cher à une puce de portable.
            None if d.jobs.is_empty() => return cmds,
            None => wgpu::LoadOp::Load,
            Some(c) => {
                let f = |v: u8| v as f64 / 255.0;
                wgpu::LoadOp::Clear(wgpu::Color { r: f(c.r()), g: f(c.g()), b: f(c.b()), a: 1.0 })
            }
        };
        let pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("interface"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view, depth_slice: None, resolve_target: None, ops: wgpu::Operations { load, store: wgpu::StoreOp::Store },
            })],
            ..Default::default()
        });
        self.renderer.render(&mut pass.forget_lifetime(), &d.jobs, &d.size);
        cmds
    }

    /// À appeler une fois l'image envoyée, ou abandonnée.
    pub fn finish(&mut self, d: Drawn) {
        d.free.iter().for_each(|id| self.renderer.free_texture(id));
    }
}

/// Images envoyées à la carte graphique, refaites quand leur version change.
#[derive(Default)]
pub struct Images {
    ready: HashMap<String, Texture>,
    /// Compte les images dessinées, pour savoir lesquelles ne servent plus.
    turn: u64,
    reader: Option<Reader>,
}
struct Texture { version: u64, used: u64, handle: egui::TextureHandle }

/// Lit les jaquettes en fond : les ouvrir au moment de dessiner ferait des à-coups.
struct Reader { ask: Sender<(String, PathBuf, bool)>, got: Receiver<(String, egui::ColorImage)>, waiting: HashSet<String> }

/// Lectures demandées à la fois. Au-delà, une liste qui défile vite en laisserait trop derrière elle.
const READS: usize = 12;

impl Reader {
    fn new() -> Self {
        let ((ask, todo), (done, got)) = (channel::<(String, PathBuf, bool)>(), channel());
        let todo = Arc::new(std::sync::Mutex::new(todo));
        for _ in 0..2 {
            let (todo, done) = (todo.clone(), done.clone());
            std::thread::spawn(move || loop {
                // Le verrou est rendu avant de lire le fichier.
                let next = todo.lock().unwrap_or_else(|e| e.into_inner()).recv();
                let Ok((name, file, haze)) = next else { return };
                if done.send((name, read(&file, haze))).is_err() { return }
            });
        }
        Self { ask, got, waiting: HashSet::new() }
    }
}

/// Une image illisible devient un point transparent : elle n'est pas redemandée sans fin.
fn read(file: &Path, haze: bool) -> egui::ColorImage {
    let Ok(i) = image::open(file).map(|i| i.to_rgba8()) else { return egui::ColorImage::from_rgba_unmultiplied([1, 1], &[0; 4]) };
    let (w, h, px) = (i.width() as usize, i.height() as usize, i.into_raw());
    let (w, h, px) = if haze { tiny((w, h), |k| [px[k * 4], px[k * 4 + 1], px[k * 4 + 2]], (12, 8)) } else { (w, h, px) };
    egui::ColorImage::from_rgba_unmultiplied([w, h], &px)
}

impl Images {
    fn find(&mut self, name: &str, version: u64) -> Option<egui::TextureHandle> {
        let t = self.ready.get_mut(name).filter(|t| t.version == version)?;
        t.used = self.turn;
        Some(t.handle.clone())
    }
    fn put(&mut self, ctx: &egui::Context, name: &str, version: u64, img: egui::ColorImage, opt: egui::TextureOptions) -> egui::TextureHandle {
        let handle = ctx.load_texture(name, img, opt);
        self.ready.insert(name.into(), Texture { version, used: self.turn, handle: handle.clone() });
        handle
    }
    pub fn get(&mut self, ctx: &egui::Context, name: &str, version: u64, sharp: bool, make: impl FnOnce() -> (usize, usize, Vec<u8>)) -> egui::TextureHandle {
        if let Some(t) = self.find(name, version) {
            return t;
        }
        let (w, h, rgba) = make();
        let img = egui::ColorImage::from_rgba_unmultiplied([w.max(1), h.max(1)], if w * h == 0 { &[0; 4] } else { &rgba });
        self.put(ctx, name, version, img, if sharp { egui::TextureOptions::NEAREST } else { egui::TextureOptions::LINEAR })
    }
    pub fn has(&self, name: &str, version: u64) -> bool {
        self.ready.get(name).is_some_and(|t| t.version == version)
    }
    pub fn picture(&mut self, ctx: &egui::Context, name: &str, p: &Arc<companion::Picture>) -> egui::TextureHandle {
        self.get(ctx, name, Arc::as_ptr(p) as u64, true, || (p.width, p.height, p.rgba.clone()))
    }

    /// À appeler avant de dessiner : prend ce qui a été lu en fond.
    pub fn collect(&mut self, ctx: &egui::Context) {
        self.turn += 1;
        let Some(r) = &mut self.reader else { return };
        let got: Vec<_> = r.got.try_iter().collect();
        got.iter().for_each(|g| { r.waiting.remove(&g.0); });
        for (name, img) in got {
            let _ = self.put(ctx, &name, 0, img, egui::TextureOptions::LINEAR);
        }
    }
    /// Des images sont encore en train d'être lues.
    pub fn waiting(&self) -> bool {
        self.reader.as_ref().is_some_and(|r| !r.waiting.is_empty())
    }
    fn later(&mut self, name: String, file: &Path, haze: bool) -> Option<egui::TextureHandle> {
        if let Some(t) = self.find(&name, 0) {
            return Some(t);
        }
        let r = self.reader.get_or_insert_with(Reader::new);
        if r.waiting.len() < READS && !r.waiting.contains(&name) && r.ask.send((name.clone(), file.into(), haze)).is_ok() {
            r.waiting.insert(name);
        }
        None
    }
    /// Une jaquette, désignée par « console/jeu ». Rien tant qu'elle n'est pas lue.
    pub fn art(&mut self, id: &str, file: &Path) -> Option<egui::TextureHandle> {
        self.later(format!("jaquette {id}"), file, false)
    }
    /// La même réduite à quelques taches, pour le fond.
    pub fn haze(&mut self, id: &str, file: &Path) -> Option<egui::TextureHandle> {
        self.later(format!("flou {id}"), file, true)
    }
    /// Garde au plus `max` images de cette sorte : les dernières qui ont servi, et toujours celles à l'écran.
    pub fn trim(&mut self, kind: &str, max: usize) {
        let mut all: Vec<u64> = self.ready.iter().filter(|k| k.0.starts_with(kind)).map(|k| k.1.used).collect();
        if all.len() > max {
            all.sort_unstable_by(|a, b| b.cmp(a));
            let oldest = all[max].min(self.turn.saturating_sub(2));
            self.ready.retain(|k, t| !k.starts_with(kind) || t.used > oldest);
        }
    }
    pub fn clear(&mut self) {
        self.ready.clear();
    }
}

/// Dessine une image entière dans `r`.
pub fn picture(p: &egui::Painter, t: &egui::TextureHandle, r: Rect) {
    p.image(t.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
}

/// La même, coins arrondis.
pub fn picture_rounded(p: &egui::Painter, t: &egui::TextureHandle, r: Rect, uv: Rect, round: u8) {
    p.add(egui::epaint::RectShape::filled(r, CornerRadius::same(round), Color32::WHITE).with_texture(t.id(), uv));
}

/// Fond commun à l'accueil et aux réglages : une image très floue donne sa
/// couleur à tout l'écran. `hole` laisse voir le jeu, coins arrondis.
pub fn backdrop(p: &egui::Painter, all: Rect, hole: Option<Rect>, look: &Look, blur: Option<&egui::TextureHandle>) {
    let lay = |t: egui::TextureId, tint: Color32| match hole {
        Some(h) => around(p, all, h, t, tint),
        None => { p.image(t, all, if t == egui::TextureId::default() { Rect::from_min_max(egui::epaint::WHITE_UV, egui::epaint::WHITE_UV) } else { Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)) }, tint); }
    };
    tone(p.ctx(), look);
    lay(Default::default(), mix(look.panel, Color32::BLACK, if look.light() { 0.05 } else { 0.25 }));
    if let Some(t) = blur {
        lay(t.id(), Color32::WHITE);
        // Sur un thème clair, il faut plus de voile pour lire les textes gris.
        lay(Default::default(), look.panel.gamma_multiply(if look.light() { 0.86 } else { 0.62 }));
    }
}

/// Retient si le thème est clair, pour ce qui se dessine sans le connaître.
pub fn tone(ctx: &egui::Context, look: &Look) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::new("thème clair"), look.light()));
}
/// Force des ombres : sur un fond clair, du noir ferait sale.
pub fn shade(ctx: &egui::Context) -> f32 {
    if ctx.data(|d| d.get_temp(egui::Id::new("thème clair"))).unwrap_or(false) { 0.16 } else { 1.0 }
}

/// Arrondi des grandes images.
pub const ROUND: f32 = 20.0;

/// Remplit `all` sauf `h`, dont les coins sont arrondis.
fn around(p: &egui::Painter, all: Rect, h: Rect, t: egui::TextureId, tint: Color32) {
    let mut m = egui::Mesh::with_texture(t);
    let plain = t == egui::TextureId::default();
    let mut put = |q: Pos2| {
        let uv = if plain { egui::epaint::WHITE_UV } else { ((q - all.min) / all.size()).to_pos2() };
        m.vertices.push(egui::epaint::Vertex { pos: q, uv, color: tint });
        m.vertices.len() as u32 - 1
    };
    let mut faces = vec![];
    for r in [
        Rect::from_min_max(all.min, pos2(all.right(), h.top())), Rect::from_min_max(pos2(all.left(), h.bottom()), all.max),
        Rect::from_min_max(pos2(all.left(), h.top()), h.left_bottom()), Rect::from_min_max(h.right_top(), pos2(all.right(), h.bottom())),
    ] {
        if r.is_positive() {
            let c = [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom()].map(&mut put);
            faces.extend([c[0], c[1], c[2], c[0], c[2], c[3]]);
        }
    }
    let round = ROUND.min(h.width() / 2.0).min(h.height() / 2.0);
    for (corner, sx, sy) in [(h.left_top(), 1.0, 1.0), (h.right_top(), -1.0, 1.0), (h.right_bottom(), -1.0, -1.0), (h.left_bottom(), 1.0, -1.0)] {
        let tip = put(corner);
        let arc: Vec<u32> = (0..=10).map(|i| {
            let a = i as f32 / 10.0 * std::f32::consts::FRAC_PI_2;
            put(corner + vec2(sx * round * (1.0 - a.cos()), sy * round * (1.0 - a.sin())))
        }).collect();
        arc.windows(2).for_each(|w| faces.extend([tip, w[0], w[1]]));
    }
    m.indices = faces;
    p.add(m);
}

/// Moyenne d'une image sur quelques points : agrandie, elle devient un flou.
pub fn tiny((iw, ih): (usize, usize), at: impl Fn(usize) -> [u8; 3], (w, h): (usize, usize)) -> (usize, usize, Vec<u8>) {
    let mut out = vec![];
    for y in 0..h {
        for x in 0..w {
            let (mut sum, mut n) = ([0u32; 3], 0);
            for j in (y * ih / h..((y + 1) * ih / h)).step_by(2) {
                for i in (x * iw / w..((x + 1) * iw / w)).step_by(2) {
                    let c = at(j * iw + i);
                    (0..3).for_each(|k| sum[k] += c[k] as u32);
                    n += 1;
                }
            }
            // Une image claire ne doit pas éblouir ni effacer le texte.
            let m = sum.map(|s| s / n.max(1));
            let light = (m[0] * 3 + m[1] * 6 + m[2]) / 10;
            out.extend(m.map(|c| (if light > 80 { c * 80 / light } else { c }).min(255) as u8));
            out.push(255);
        }
    }
    (w, h, out)
}

/// Fond flou d'une image gardée.
pub fn blurred(images: &mut Images, ctx: &egui::Context, img: &Arc<companion::Picture>) -> egui::TextureHandle {
    images.get(ctx, "fond", Arc::as_ptr(img) as u64, false, || tiny((img.width, img.height), |i| [img.rgba[i * 4], img.rgba[i * 4 + 1], img.rgba[i * 4 + 2]], (12, 8)))
}

/// Une durée en clair : « 3 h 05 », « 12 min ».
pub fn span(seconds: u64) -> String {
    let m = seconds / 60;
    if m < 60 { format!("{m} min") } else { format!("{} h {:02}", m / 60, m % 60) }
}

/// Il y a combien de temps, en mots.
pub fn ago(seconds: u64) -> String {
    match seconds {
        0..60 => "à l'instant".into(),
        60..3600 => format!("il y a {} min", seconds / 60),
        3600..86400 => format!("il y a {} h", seconds / 3600),
        86400..172800 => "hier".into(),
        _ => format!("il y a {} jours", seconds / 86400),
    }
}

#[test]
fn every_theme_has_its_colors() {
    let d = crate::options::OPTIONS.iter().find(|d| d.key == "ui.theme").unwrap();
    let emu_core::Kind::Choice(names) = d.kind else { panic!() };
    assert_eq!(names.iter().map(|n| n.0).collect::<Vec<_>>(), THEMES.map(|t| t.0));
    let light = |c: Color32| c.r() as f32 * 0.3 + c.g() as f32 * 0.59 + c.b() as f32 * 0.11;
    let mut s = emu_core::Settings::with_defaults(crate::options::OPTIONS);
    for t in THEMES {
        s.0.insert("ui.theme".into(), emu_core::Value::Text(t.0.into()));
        let l = Look::new(&s, None);
        // Le texte se lit partout, même sur la ligne choisie.
        for (ink, least) in [(l.text, 110.0), (l.dim, 45.0)] {
            for back in [l.panel, l.card, l.raised] { assert!((light(ink) - light(back)).abs() > least, "{} {ink:?} {back:?}", t.0) }
        }
    }
}
