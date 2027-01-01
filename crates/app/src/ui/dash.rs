//! Second écran : carte, équipe, combat, sac, actions et image. Tout se fait au doigt.

use crate::story::{Event, Story, What};
use crate::lang::Speak as _;
use super::menu::cover;
use super::{fit, Action, BAD, GOOD, Images, Look, Tile, WARN, ago, bar, body, bold, icon, icons, label, mix, picture, picture_rounded, presets, slid, tile, title};
use crate::keys::{self, Key, Mode};
use crate::{game::Slot, pins::Pin};
use super::chart::{Chart, Frame, Style};
use super::stage::Stage;
use std::collections::HashMap;
use crate::moments::Moment;
use companion::{Shelf, Thing, World, Icon, Map, MarkKind, Monster, Move, Order, Species, Status, Type};
use egui::{Align2, Color32, CornerRadius, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};
use emu_core::{Button, Settings, Value};

#[path = "find.rs"]
mod find;
use find::{Sheet as Page, TO_FIND};
#[path = "awards.rs"]
mod awards;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tab { Home, Map, Team, Battle, Bag, Dex, Actions, Picture, Moments, Awards }

/// Choix ouvert par-dessus le combat.
#[derive(Clone, Copy, PartialEq)]
enum Over { Team, Bag, Info }

/// Pokémon montrés dans le Pokédex.
const SORTS: [&str; 5] = ["Tous", "Capturés", "Vus", "Manquants", "Champions"];

/// Sous-menu de l'onglet Image.
#[derive(Clone, Copy, PartialEq)]
enum Pic { Home, Style, Shader, Library, Frame }

/// Sous-menu de l'onglet Actions.
#[derive(Clone, Copy, PartialEq)]
enum Act { Home, Time, Speed, Cheats, Known(usize) }

/// Repères à poser sur la carte. L'ordre est enregistré : n'ajouter qu'à la fin.
/// Un ennemi en rouge, un objet en vert.
fn dot(p: &egui::Painter, c: Pos2, kind: MarkKind, size: f32) {
    p.circle(c, size, if kind == MarkKind::Item { GOOD } else { BAD }, Stroke::new(2.0, Color32::from_black_alpha(200)));
}

pub const PINS: [(&str, &str, Color32); 6] = [
    (icon::STAR, "À voir", WARN),
    (icon::KEY, "Fermé", Color32::from_rgb(0x4C, 0x9B, 0xFF)),
    (icon::BAG, "Trésor", Color32::from_rgb(0xC7, 0x8A, 0x4B)),
    (icon::HEART, "Soin", Color32::from_rgb(0xFF, 0x7A, 0xA8)),
    (icon::SWORD, "Danger", BAD),
    (icon::CHECK, "Fait", GOOD),
];

/// Une semaine : avant, on s'en souvient encore.
const FORGOTTEN: u64 = 7 * 86400;

pub struct Dash {
    /// « Où j'en étais » a été lu ; le journal est ouvert.
    told: bool,
    tale: bool,
    pub tab: Tab,
    /// Onglet à retrouver après le combat.
    before: Option<Tab>,
    /// Centre de la vue, en pixels de carte ; absent tant qu'elle suit le joueur.
    center: Option<Pos2>,
    /// Pixels d'écran par pixel de carte ; absent : choix automatique.
    zoom: Option<f32>,
    /// Centre affiché, qui rejoint doucement celui voulu.
    shown: Option<(u64, Pos2)>,
    chosen: Option<usize>,
    pic: Pic,
    /// Famille de shaders ouverte ; `usize::MAX` : les favoris.
    family: Option<usize>,
    /// Repère en cours de pose.
    pin: Option<u8>,
    pinning: bool,
    /// Vignettes des lieux visités, quand leur liste est ouverte.
    places: Option<Vec<(u64, companion::Picture)>>,
    /// Compte les ouvertures de cette liste : les vignettes changent.
    opened: u64,
    /// La carte montre un autre lieu que celui du joueur.
    away: bool,
    over: Option<Over>,
    /// Point touché où le joueur se rend, et quand.
    goal: Option<(Pos2, f64)>,
    /// Liste ouverte dans le bestiaire.
    hunt: usize,
    sort: usize,
    /// Fiche ouverte dans le Pokédex.
    sheet: Option<(u16, Species)>,
    /// Dessins de Pokémon encore permis pour cette image : chacun prend un peu de temps.
    budget: u32,
    /// Bouton qui recevra l'objet choisi.
    hand: usize,
    editing: bool,
    /// Boutons gardés enfoncés, et touche en préparation.
    kept: u32,
    draft: Key,
    /// La carte montre toute la région, et le lieu qu'on y a touché.
    region: bool,
    spot: Option<usize>,
    /// Joueur affiché : il glisse d'une case à l'autre. Lieu, position, instant.
    glide: Option<(u64, Pos2, f64)>,
    /// Dernier instant où il a bougé.
    strode: f64,
    /// Dernier point suivi, sur le terrain, et ce qui reste à parcourir pour le rejoindre.
    last_aim: Pos2,
    drift: Vec2,
    chart: Chart,
    stage: Stage,
    seen: HashMap<&'static str, Seen>,
    /// Instant du dernier coup reçu.
    hurt: f64,
    /// Inventaire : rayon choisi, choses à trouver montrées, chose touchée.
    shelf: Option<&'static str>,
    missing: bool,
    thing: Option<(&'static str, usize)>,
    /// Depuis quand l'énergie est basse, et le moment déjà proposé et pris.
    low: Option<f64>,
    /// Bouton touché une première fois, pour demander confirmation.
    armed: (&'static str, f64),
    act: Act,
    /// Tri des codes de triche connus.
    sort_codes: usize,
    /// Dossier ouvert dans la bibliothèque de shaders.
    folder: String,
    used: u64,
    /// Trouvaille touchée sur la carte : lieu et rang. Liste de celles du lieu ouverte.
    found: Option<(u64, usize)>,
    hunting: bool,
    /// Lieu ouvert dans « À trouver », une fois que le joueur en a choisi un.
    zone: (bool, String),
    /// Page de la fiche d'équipe.
    page: Page,
    /// Pokédex : ceux du PC, et celui dont les statistiques sont ouvertes.
    stored: Vec<companion::Stored>,
    own: Option<usize>,
    /// Succès montrés : à faire, obtenus, à ne pas rater.
    awarded: usize,
}

/// Ce que dit la carte tant qu'elle est vide. En 3D, il n'y a pas de décor à plat à recopier.
fn unmapped(system: &str) -> &'static str {
    if solid(system) { "Ce jeu est en 3D : il n'a pas de carte à dessiner. Vos moments gardés, vos touches et vos astuces sont à côté." } else { "La carte se dessine toute seule pendant que vous jouez." }
}
fn solid(system: &str) -> bool { matches!(system, "psx" | "n64" | "psp") }
/// Un jeu en 3D dont on ne connaît pas de carte : sa place va à ce qui sert.
fn flat_less(v: &View) -> bool { (solid(v.system) || v.status.is_some_and(|s| s.flat)) && v.status.is_none_or(|s| s.map.is_none() && s.world.is_none()) }

pub struct View<'a> {
    pub look: Look,
    pub now: &'a Settings,
    pub game: Option<&'a str>,
    pub cheevos: &'a crate::cheevos::Cheevos,
    /// Code de la console, vide sans jeu.
    pub system: &'a str,
    pub guide: Option<&'a dyn companion::Guide>,
    pub core: Option<&'a dyn emu_core::Core>,
    pub buttons: &'a [Button],
    pub keys: &'a [Key],
    /// Quel disque est dans la console, si le jeu en a plusieurs.
    pub disc: Option<String>,
    pub pins: &'a [Pin],
    pub status: Option<&'a Status>,
    pub slots: &'a [Option<Slot>],
    pub slot: u32,
    pub backups: Option<&'a [Option<Slot>; 3]>,
    /// Secondes qu'on peut remonter.
    pub behind: f64,
    pub moments: &'a [Moment],
    pub fast: bool,
    pub paused: bool,
    /// Image et son du jeu, numéro de l'image, fréquence du son.
    pub frame: Option<(&'a emu_core::Frame, u32, f64)>,
    /// Secondes jouées depuis l'ouverture.
    pub session: u64,
    /// Secondes depuis la dernière fois, à l'ouverture.
    pub away: Option<u64>,
    pub muted: bool,
    /// Temps passé sur ce jeu, en secondes.
    pub played: u64,
    pub cheats: Option<&'a crate::cheats::Cheats>,
    pub journal: Option<&'a crate::journal::Journal>,
    /// La partie a repris là où elle en était.
    pub resumed: bool,
    /// Un chargement peut être annulé.
    pub undo: bool,
    pub favorites: &'a [String],
    pub presets: &'a presets::Presets,
    /// Sans jeu : le rang et le nom de celui mis en avant sur l'accueil.
    pub next: Option<&'a crate::recents::Recent>,
    /// Ses fichiers ont été lus : ce qu'on en dit est sûr.
    pub known: bool,
    /// Ce que le compagnon en montrera, d'après son nom.
    pub tells: &'a [(&'static str, Icon)],
    /// C'est celui montré en grand en haut : inutile de redire son nom.
    pub first: bool,
    /// Sans jeu : la console choisie sur l'accueil, et la dernière partie dessus.
    pub console: Option<(&'a crate::library::Shelf, Option<&'a crate::recents::Recent>)>,
    /// Sa jaquette, son étagère, puis les lettres de la liste et celle où l'on est.
    pub cover: Option<std::path::PathBuf>,
    pub shelf: &'a str,
    pub letters: (Vec<char>, char),
}

fn rgb(c: [u8; 3]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

/// Un combat est en cours, lu d'une façon ou d'une autre.
fn fighting(s: &Status) -> bool { s.battle.is_some() || s.foes.iter().any(|f| f.hp > 0) }

/// Hauteur d'une fiche d'ennemi : une ligne pour la vie, une pour ses points faibles, une pour ses objets, si on les connaît.
fn tall(all: &[companion::Beast]) -> f32 { if all.iter().any(|b| !b.weak.is_empty()) { 96.0 } else if detailed(all) { 74.0 } else { 52.0 } }
/// On sait ce que craignent les ennemis de ce jeu, ou ce qu'ils laissent.
fn detailed(all: &[companion::Beast]) -> bool { all.iter().any(|b| !b.weak.is_empty() || !b.drop.is_empty()) }

/// Une fiche d'ennemi : vie, points faibles, objets. `foe` : sa vie du moment.
fn beast(ui: &mut Ui, look: &Look, b: &companion::Beast, foe: Option<&companion::Foe>, state: &str, high: f32) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), high), Sense::click());
    let p = ui.painter();
    let gone = foe.is_some_and(|f| f.hp == 0) || state.starts_with("Battu") && b.boss.is_some();
    let first = state == "Prochain boss";
    p.rect_filled(r, 14.0, if first { mix(look.card, look.accent, 0.2) } else { look.card });
    if first { p.rect_stroke(r, 14.0, Stroke::new(1.5, look.accent), StrokeKind::Inside); }
    let (left, right, w) = (r.left() + 14.0, r.right() - 14.0, r.width() - 28.0);
    let hp = foe.map_or(grouped(&b.hp.to_string()), |f| format!("{} / {}", grouped(&f.hp.to_string()), grouped(&f.hp_max.to_string())));
    let side = label(p, pos2(right, r.top() + 17.0), Align2::RIGHT_CENTER, &format!("{hp} PV"), bold(17.0), if gone { look.dim } else { look.text }, w * 0.5);
    let n = label(p, pos2(left, r.top() + 17.0), Align2::LEFT_CENTER, &crate::lang::quote(&b.name), bold(17.0), if gone { look.dim } else { look.text }, w - side - 90.0);
    if b.level > 0 { label(p, pos2(left + n + 10.0, r.top() + 18.0), Align2::LEFT_CENTER, &format!("N. {}", b.level), bold(12.5), look.dim, 70.0); }
    let mut y = r.top() + 40.0;
    if let Some(f) = foe {
        let k = f.hp as f32 / f.hp_max.max(1) as f32;
        bar(p, Rect::from_min_size(pos2(left, r.top() + 29.0), vec2(w, 5.0)), k, mix(look.card, Color32::BLACK, 0.35), life(k));
        y += 5.0;
    }
    if high < 60.0 {
        label(p, pos2(right, r.bottom() - 13.0), Align2::RIGHT_CENTER, state, bold(12.5), if first { look.accent } else { GOOD }, 105.0);
        return resp;
    }
    let mut x = left;
    for (what, list, ink) in [("Faible contre", &b.weak, GOOD), ("Se soigne avec", &b.absorbs, BAD)] {
        if list.is_empty() { continue }
        x += label(p, pos2(x, y + 6.0), Align2::LEFT_CENTER, what, body(12.5), look.dim, 120.0) + 7.0;
        for e in list {
            let g = p.say_line(crate::lang::tr(e).into_owned(), bold(12.5), ink);
            let q = Rect::from_min_size(pos2(x, y - 3.0), g.size() + vec2(12.0, 3.0));
            if q.right() > right { break }
            p.rect_filled(q, 8.0, ink.gamma_multiply(0.18));
            p.galley(q.center() - g.size() / 2.0, g, ink);
            x = q.right() + 5.0;
        }
        x += 9.0;
    }
    // Sur une fiche plus courte, on ne sait rien des points faibles de ce jeu : ne pas dire qu'il n'y en a aucun.
    if x == left && high > 90.0 { label(p, pos2(left, y + 6.0), Align2::LEFT_CENTER, "Aucun point faible", body(12.5), look.dim, w); }
    let room = if state.is_empty() { w } else { w - 110.0 };
    let mut x = left;
    for (what, list) in [("À voler", &b.steal), ("Laisse", &b.drop)] {
        if list.is_empty() || left + room - x < 60.0 { continue }
        x += label(p, pos2(x, r.bottom() - 17.0), Align2::LEFT_CENTER, what, body(12.5), look.dim, 80.0) + 7.0;
        x += label(p, pos2(x, r.bottom() - 17.0), Align2::LEFT_CENTER, &crate::lang::quote(&list.join(", ")), bold(13.0), look.text, left + room - x) + 14.0;
    }
    label(p, pos2(right, r.bottom() - 17.0), Align2::RIGHT_CENTER, state, bold(12.5), if first { look.accent } else { GOOD }, 105.0);
    resp
}

/// Le combat en cours : une fiche par ennemi.
fn foes(ui: &mut Ui, r: Rect, v: &View) {
    let Some(s) = v.status else { return };
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r.shrink(10.0)).id_salt("ennemis"));
    child.spacing_mut().item_spacing.y = 7.0;
    scroll().id_salt("combat").show(&mut child, |ui| for f in &s.foes {
        if let Some(b) = s.beasts.iter().find(|b| b.number == f.number) {
            beast(ui, &v.look, b, Some(f), if f.hp == 0 { "Battu" } else if b.boss.is_some() { "Boss" } else { "" }, tall(&s.beasts));
        }
    });
}

fn life(v: f32) -> Color32 {
    if v > 0.5 { GOOD } else if v > 0.2 { WARN } else { BAD }
}

fn badge(p: &egui::Painter, at: Pos2, t: &Type, size: f32) -> f32 {
    let g = p.say_line(crate::lang::tr(if t.name == "Combat" { "type Combat" } else { t.name }).trim_start_matches("type ").to_uppercase(), bold(size), Color32::WHITE);
    let r = Rect::from_min_size(at, g.size() + vec2(size * 1.1, size * 0.45));
    p.rect_filled(r, r.height() / 2.0, rgb(t.color));
    p.galley(r.center() - g.size() / 2.0, g, Color32::WHITE);
    r.width()
}

/// Efficacité, en quarts, comme on l'écrit d'habitude.
fn times(q: u8) -> &'static str {
    match q { 0 => "×0", 1 => "×¼", 2 => "×½", 4 => "×1", 8 => "×2", 16 => "×4", _ => "" }
}

impl Default for Dash {
    fn default() -> Self {
        Self { hunt: 0, tab: Tab::Home, before: None, center: None, zoom: None, shown: None, chosen: None, pic: Pic::Home, family: None, pin: None, pinning: false, places: None, opened: 0, away: false, over: None, goal: None, sort: 1, sheet: None, budget: 0, hand: 0, editing: false, kept: 0, draft: Key { pad: 0, mode: Mode::Press }, region: false, spot: None, glide: None, strode: -9.0, last_aim: Pos2::ZERO, drift: Vec2::ZERO, chart: Chart::default(), stage: Stage::default(), seen: HashMap::new(), hurt: -9.0, shelf: None, missing: true, found: None, told: false, tale: false, hunting: false, zone: (false, String::new()), page: Page::Moves, stored: vec![], own: None, awarded: 0, thing: None, low: None, used: 0, armed: ("", -9.0), act: Act::Home, sort_codes: 0, folder: String::new() }
    }
}

impl Dash {
    /// Un autre jeu commence.
    pub fn reset(&mut self) {
        // Les vignettes gardées en mémoire vidéo portent ce numéro : il ne doit pas revenir en arrière.
        *self = Self { opened: self.opened, ..Self::default() };
    }

    /// Onglet demandé au lancement, par son nom dans `launch::TABS`. S'il
    /// n'existe pas pour ce jeu, le premier prend sa place.
    pub fn open(&mut self, name: &str) {
        self.tab = match name {
            "map" => Tab::Map, "team" => Tab::Team, "battle" => Tab::Battle, "bag" => Tab::Bag, "dex" => Tab::Dex,
            "actions" => Tab::Actions, "image" => Tab::Picture, "moments" => Tab::Moments, "cheevos" => Tab::Awards, _ => Tab::Home,
        };
    }

    fn tabs(v: &View) -> Vec<(Tab, &'static str, &'static str)> {
        let s = v.status;
        let mut t = vec![];
        // Sans jeu, cet écran suit l'accueil du haut : rien d'autre à choisir.
        if v.game.is_none() {
            return vec![(Tab::Home, icon::HOME, "Accueil")];
        }
        if v.game.is_some() {
            t.push((Tab::Home, icon::PAD, "Jeu"));
            if s.is_some_and(fighting) {
                t.push((Tab::Battle, icon::SWORD, "Combat"));
            }
            if !flat_less(v) { t.push((Tab::Map, icon::MAP, "Carte")) }
            if s.is_some_and(|s| !s.team.is_empty()) {
                t.push((Tab::Team, icon::TEAM, "Équipe"));
            }
            if s.is_some_and(|s| !s.stock.is_empty() || !s.zones.is_empty() || !s.picks.is_empty() || s.facts.iter().filter(|f| carried(f.icon) && !matches!(f.icon, Icon::Coin | Icon::Ring)).count() > 1) {
                t.push((Tab::Bag, icon::BAG, "Inventaire"));
            }
            if s.is_some_and(|s| !s.dex.is_empty()) {
                t.push((Tab::Dex, icon::BOOK, "Pokédex"));
            } else if s.is_some_and(|s| !s.beasts.is_empty()) {
                t.push((Tab::Dex, icon::BOOK, "Bestiaire"));
            }
        }
        if v.game.is_some() {
            t.push((Tab::Moments, icon::CLOCK, "Moments"));
            t.push((Tab::Awards, icon::BADGE, "Succès"));
        }
        t.push((Tab::Actions, icon::BOLT, "Actions"));
        t.push((Tab::Picture, icon::WAND, "Image"));
        // Ceux que le joueur ne veut pas.
        t.retain(|t| {
            let key = match t.0 { Tab::Home => return true, Tab::Battle => "tab.battle", Tab::Map => "tab.map", Tab::Team => "tab.team", Tab::Bag => "tab.bag", Tab::Dex => "tab.dex", Tab::Moments => "tab.moments", Tab::Awards => "tab.cheevos", Tab::Actions => "tab.actions", Tab::Picture => "tab.image" };
            v.now.bool(key)
        });
        t
    }

    pub fn show(&mut self, ui: &mut Ui, area: Rect, v: &View, images: &mut Images) -> Vec<Action> {
        let mut out = vec![];
        let look = v.look;
        super::tone(ui.ctx(), &look);
        ui.painter().rect_filled(area, 0.0, look.panel);
        if v.now.bool("second.ambient") && let Some((f, tick, rate)) = v.frame {
            self.stage.follow(f, tick, rate);
            self.stage.light(ui, area, &look, images);
        }
        if let Some(s) = v.status {
            self.notice(s, ui.input(|i| i.time));
        }
        self.budget = 3;
        let mut held = (self.kept, 0);
        let battle = v.status.is_some_and(fighting);
        if battle && self.before.is_none() {
            self.before = Some(self.tab);
            if v.now.bool("second.battle") {
                self.tab = Tab::Battle;
            }
        } else if !battle && let Some(t) = self.before.take() && self.tab == Tab::Battle {
            self.tab = t;
        }
        let tabs = Self::tabs(v);
        if !tabs.iter().any(|t| t.0 == self.tab) {
            self.tab = tabs[0].0;
        }

        let y = area.bottom() - if tabs.len() > 1 { 54.0 } else { 0.0 };
        let (foot, page) = (Rect::from_min_max(pos2(area.left(), y), area.max), Rect::from_min_max(area.min, pos2(area.right(), y)));
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(page).id_salt(("onglet", self.tab as u8)));
        child.set_clip_rect(page);
        match self.tab {
            Tab::Map => self.map(&mut child, page, v, images, &mut out),
            Tab::Team => self.team(&mut child, page, v, images),
            Tab::Home if v.game.is_none() => next(&mut child, page, v, images, &mut out),
            Tab::Home => self.home(&mut child, page, v, images, &mut held, &mut out),
            Tab::Battle if v.status.is_some_and(|s| s.battle.is_none()) => foes(&mut child, page, v),
            Tab::Battle => self.battle(&mut child, page, v, images, &mut held, &mut out),
            Tab::Bag => self.bag(&mut child, page, v, images, &mut out),
            Tab::Dex if v.status.is_some_and(|s| s.dex.is_empty()) => self.beasts(&mut child, page, v, &mut out),
            Tab::Dex => self.dex(&mut child, page, v, images),
            Tab::Moments => self.moments(&mut child, page, v, images, &mut out),
            Tab::Awards => self.awards(&mut child, page, v, images, &mut out),
            Tab::Actions => self.actions(&mut child, page, v, &mut out),
            Tab::Picture => self.look(&mut child, page, v, &mut out),
        }

        if held != (0, 0) {
            out.push(Action::Press(held.0, held.1));
        }

        if tabs.len() < 2 {
            return out;
        }
        let p = ui.painter().clone();
        p.rect_filled(foot, 0.0, mix(look.panel, look.card, 0.8));
        let n = tabs.len() as f32;
        let cell = |i: f32| Rect::from_min_size(pos2(foot.left() + foot.width() / n * i, foot.top()), vec2(foot.width() / n, foot.height()));
        let at = tabs.iter().position(|t| t.0 == self.tab).unwrap_or(0);
        let shown = ui.ctx().animate_value_with_time(egui::Id::unique("onglet"), at as f32, 0.14);
        let c = cell(shown);
        p.rect_filled(c.shrink2(vec2(4.0, 4.0)), 14.0, look.accent);
        for (i, (tab, ico, name)) in tabs.iter().enumerate() {
            let c = cell(i as f32);
            if ui.interact(c, egui::Id::unique(("onglet", *tab as u8)), Sense::click()).clicked() {
                // Toucher l'onglet ouvert ramène à son début.
                if self.tab == *tab {
                    (self.pic, self.act, self.sheet, self.editing) = (Pic::Home, Act::Home, None, false);
                    (self.found, self.hunting, self.shelf) = (None, false, None);
                }
                (self.tab, self.chosen, self.places) = (*tab, None, None);
            }
            let near = (1.0 - (shown - i as f32).abs()).clamp(0.0, 1.0);
            let ink = mix(look.dim, look.over(look.accent), near);
            p.text(c.center() - vec2(0.0, 9.0), Align2::CENTER_CENTER, ico, icons(22.0), ink);
            label(&p, c.center() + vec2(0.0, 15.0), Align2::CENTER_CENTER, name, bold(11.5), ink, c.width() - 4.0);
        }
        out
    }

    // --- Carte ---

    fn map(&mut self, ui: &mut Ui, r: Rect, v: &View, images: &mut Images, out: &mut Vec<Action>) {
        let look = v.look;
        let status = v.status;
        if self.places.is_some() {
            return self.visited(ui, r, v, images, out);
        }
        if self.region && let Some(w) = status.and_then(|s| s.world.as_ref()) {
            self.world(ui, r, v, w, images);
            let down = if r.width() < 620.0 { 46.0 } else { 0.0 };
            self.scope(ui, pos2(r.center().x, r.top() + 29.0 + down), &look);
            return;
        }
        let Some(m) = status.and_then(|s| s.map.as_ref()) else {
            let p = ui.painter();
            p.text(r.center() - vec2(0.0, 40.0), Align2::CENTER_CENTER, icon::MAP, icons(64.0), look.raised);
            let g = p.say(unmapped(v.system), body(16.0), look.dim, r.width() * 0.7);
            p.galley(pos2(r.center().x - g.size().x / 2.0, r.center().y + 10.0), g, look.dim);
            return;
        };
        if self.hunting {
            return self.hunt(ui, r, v, images, m);
        }
        let size = vec2(m.image.width as f32, m.image.height as f32);
        let resp = ui.interact(r, ui.scope_id().with("carte"), Sense::click_and_drag());

        let smooth = status.is_some_and(|s| s.smooth);
        let target = self.follow(ui, m, size, smooth);
        let shift = if smooth { Vec2::ZERO } else { target - Self::aim(m, size) };
        let auto = match v.now.text("map.zoom") {
            "fit" => (r.width() / size.x).min(r.height() / size.y),
            z => {
                // Une petite pièce s'agrandit pour occuper l'écran.
                let z = z.parse::<f32>().unwrap_or(2.0) / 1.5;
                let room = ((r.width() - 24.0) / size.x).min((r.height() - 110.0) / size.y);
                z.max(room.min(z * 2.0))
            }
        };
        let mut zoom = self.zoom.unwrap_or(auto);
        let center = self.center.unwrap_or(target);
        // La vue glisse vers le joueur au lieu de sauter, sauf quand le lieu change.
        let now = match self.shown {
            Some((_, at)) if (center - at).length() < 220.0 && self.center.is_none() => {
                let left = center - at;
                // Déjà sur le joueur : la vue avance avec lui, sans traîner.
                if left.length() < if smooth { 5.0 } else { 0.05 } { center } else {
                    ui.ctx().request_repaint();
                    // Selon le temps écoulé : la même vitesse quelle que soit la cadence.
                    at + left * (1.0 - (-9.0 * ui.input(|i| i.unstable_dt.min(0.1))).exp())
                }
            }
            _ => center,
        };
        let mut now = now;
        let (pinch, focus) = ui.input(|i| (i.zoom_delta() * (i.smooth_scroll_delta().y * 0.004).exp(), i.pointer.hover_pos()));
        if resp.contains_pointer() && (pinch - 1.0).abs() > 0.0005 {
            let next = (zoom * pinch).clamp(0.1, 12.0);
            if let Some(f) = focus {
                // Le point sous les doigts ne bouge pas.
                now += (f - r.center()) * (1.0 / zoom - 1.0 / next);
            }
            (self.zoom, self.center, zoom) = (Some(next), Some(now), next);
        }
        if resp.dragged() && ui.input(|i| i.multi_touch().is_none()) {
            now -= resp.drag_delta() / zoom;
            self.center = Some(now);
        }
        if resp.double_clicked() {
            (self.center, self.zoom) = (None, None);
        }
        // Une carte plus petite que l'écran reste entière et centrée.
        let hold = |c: f32, map: f32, view: f32| {
            let half = view / zoom / 2.0;
            if map <= half * 2.0 { map / 2.0 } else { c.clamp(half, map - half) }
        };
        now = pos2(hold(now.x, size.x, r.width()), hold(now.y, size.y, r.height()));
        self.shown = Some((m.version, now));
        if self.center.is_some() {
            self.center = Some(now);
        }

        let at = |x: f32, y: f32| r.center() + (pos2(x, y) - now) * zoom;
        let p = ui.painter_at(r);
        self.chart.show(ui, Frame { area: r, center: now, zoom }, m, target, Style::of(v.now.text("map.style")), &look, images, 0);
        if let Some([x, y, w, h]) = m.view {
            let q = Rect::from_two_pos(at(x + shift.x, y + shift.y), at(x + w + shift.x, y + h + shift.y));
            p.rect_stroke(q, 4.0, Stroke::new(4.0, Color32::from_black_alpha(110)), StrokeKind::Outside);
            p.rect_stroke(q, 4.0, Stroke::new(2.0, look.accent), StrokeKind::Outside);
        }
        let beat = (ui.input(|i| i.time) * 2.4).sin() as f32 * 0.5 + 0.5;
        for k in &m.marks {
            let c = if k.kind == MarkKind::Player { at(k.x + shift.x, k.y + shift.y) } else { at(k.x, k.y) };
            match k.kind {
                MarkKind::Person if v.now.bool("map.people") => {
                    p.circle(c, (5.0 * zoom.sqrt()).clamp(3.0, 9.0), WARN, Stroke::new(1.5, Color32::from_black_alpha(160)));
                }
                MarkKind::Enemy | MarkKind::Item if v.now.bool("map.people") => {
                    dot(&p, at(k.x + shift.x, k.y + shift.y), k.kind, (6.0 * zoom.sqrt()).clamp(4.0, 10.0));
                }
                MarkKind::Player => {
                    p.circle_filled(c, 11.0 + 7.0 * beat, look.accent.gamma_multiply(0.35 * (1.0 - beat)));
                    p.circle(c, 7.5, look.accent, Stroke::new(2.5, Color32::WHITE));
                }
                _ => {}
            }
        }

        let touched = resp.interact_pointer_pos().filter(|_| resp.clicked() && !self.pinning && !self.away);
        let hit = if self.away { None } else { self.spots(ui, &p, v, images, &m.spots, zoom, &at, false, touched) };
        // Le joueur passe devant.
        if let Some(k) = m.marks.iter().find(|k| k.kind == MarkKind::Player) {
            p.circle(at(k.x + shift.x, k.y + shift.y), 7.5, look.accent, Stroke::new(2.5, Color32::WHITE));
        }
        if touched.is_some() {
            self.found = hit.map(|i| (m.place, i));
        }

        // Repères du joueur.
        let world = |x: i32, y: i32| at((x as f32 - m.origin[0]) / m.step, (y as f32 - m.origin[1]) / m.step);
        let mut near: Option<(f32, Pin)> = None;
        let tap = resp.interact_pointer_pos().filter(|_| resp.clicked() && self.pinning);
        for k in v.pins.iter().filter(|k| k.place == m.place) {
            let c = world(k.x, k.y);
            let (ico, _, ink) = PINS[k.kind as usize % PINS.len()];
            p.circle(c, 13.0, look.panel, Stroke::new(2.0, ink));
            p.text(c, Align2::CENTER_CENTER, ico, icons(15.0), ink);
            if let Some(d) = tap.map(|t| (t - c).length()).filter(|d| *d < 24.0 && near.is_none_or(|n| *d < n.0)) {
                near = Some((d, *k));
            }
        }
        match (near, tap, self.pin) {
            (Some((_, k)), _, _) => out.push(Action::Pin(k, false)),
            (None, Some(t), Some(kind)) => {
                let w = now + (t - r.center()) / zoom;
                if w.x >= 0.0 && w.y >= 0.0 && w.x < size.x && w.y < size.y {
                    let [x, y] = [w.x * m.step + m.origin[0], w.y * m.step + m.origin[1]].map(|v| v.round() as i32);
                    out.push(Action::Pin(Pin { place: m.place, kind, x, y }, true));
                }
            }
            _ => {}
        }

        // Toucher la carte y envoie le joueur.
        let clock = ui.input(|i| i.time);
        if !self.pinning && hit.is_none() && resp.clicked() && status.is_some_and(|s| s.walks && s.battle.is_none()) && let Some(t) = resp.interact_pointer_pos() {
            let w = now + (t - r.center()) / zoom;
            self.goal = Some((w, clock));
            out.push(Action::Order(Order::Go(w.x as i32, w.y as i32)));
        }
        self.show_goal(&p, clock, &look, &at);

        // Titre et chiffres, posés sur la carte.
        let veil = look.panel.gamma_multiply(0.86);
        if !m.title.is_empty() {
            let g = p.say_line(nice(&m.title), title(17.0), look.text);
            let b = Rect::from_min_size(r.min + vec2(12.0, 12.0), g.size() + vec2(24.0, 12.0));
            p.rect_filled(b, 12.0, veil);
            p.galley(b.min + vec2(12.0, 6.0), g, look.text);
        }
        if v.now.bool("second.clock") {
            let g = p.say_line(crate::clock::now(), bold(15.0), look.text);
            let b = Rect::from_min_size(pos2(r.right() - g.size().x - 34.0, r.top() + 12.0), g.size() + vec2(22.0, 12.0));
            p.rect_filled(b, 12.0, veil);
            p.galley(b.min + vec2(11.0, 6.0), g, look.text);
        }
        if self.pinning {
            self.palette(ui, r, &look);
        } else if self.found.is_some() {
            self.found(ui, r, v, images, m, out);
        } else if v.now.bool("map.facts") {
            let mut x = r.left() + 12.0;
            for f in status.iter().flat_map(|s| &s.facts).take(4) {
                let g = p.say_line(f.value.clone(), bold(13.5), look.text);
                let b = Rect::from_min_size(pos2(x, r.bottom() - 42.0), vec2(g.size().x + 42.0, 30.0));
                if b.right() > r.right() - 64.0 {
                    break;
                }
                p.rect_filled(b, 15.0, veil);
                p.text(pos2(b.left() + 17.0, b.center().y), Align2::CENTER_CENTER, fact_icon(f.icon), icons(16.0), look.accent);
                p.galley(pos2(b.left() + 31.0, b.center().y - g.size().y / 2.0), g, look.text);
                if let Some(to) = status.and_then(|s| Self::leads(s, f)) && ui.interact(b, ui.scope_id().with(("mène", f.label)), Sense::click()).clicked() {
                    self.follow_fact(to);
                }
                x = b.right() + 7.0;
            }
        }
        // Zoom et retour au joueur.
        let moved = self.center.is_some() || self.zoom.is_some();
        let round = |i: f32, ico: &str| {
            let c = pos2(r.right() - 32.0, r.bottom() - 32.0 - i * 50.0);
            let q = Rect::from_center_size(c, vec2(46.0, 46.0));
            let resp = ui.interact(q, ui.scope_id().with(("vue", ico)), Sense::click());
            p.circle_filled(c, 21.0, veil);
            p.text(c, Align2::CENTER_CENTER, ico, icons(20.0), if resp.is_pointer_button_down_on() { look.accent } else { look.text });
            resp.clicked()
        };
        if round(0.0, icon::MINUS) {
            self.zoom = Some((zoom / 1.4).max(0.1));
        }
        if round(1.0, icon::PLUS) {
            self.zoom = Some((zoom * 1.4).min(12.0));
        }
        if moved && round(2.0, icon::FOCUS) {
            (self.center, self.zoom) = (None, None);
        }
        if status.is_some_and(|s| s.world.is_some()) {
            // Sur un écran étroit, sous le titre et l'heure.
            let down = if r.width() < 620.0 { 46.0 } else { 0.0 };
            self.scope(ui, pos2(r.center().x, r.top() + 29.0 + down), &look);
        }
        // Repères et lieux, de l'autre côté.
        let button = |i: f32, ico: &str, on: bool| {
            let c = pos2(r.left() + 32.0, r.top() + 78.0 + i * 50.0);
            let resp = ui.interact(Rect::from_center_size(c, vec2(48.0, 48.0)), ui.scope_id().with(("outil", ico)), Sense::click());
            p.circle_filled(c, 21.0, if on { look.accent } else { veil });
            p.text(c, Align2::CENTER_CENTER, ico, icons(20.0), if on { look.over(look.accent) } else { look.text });
            resp.clicked()
        };
        if button(0.0, icon::PLACE, self.pinning) {
            self.pinning = !self.pinning;
            self.pin = Some(self.pin.unwrap_or(0));
        }
        // Un numéro court est un lieu de la carte automatique, la seule à en garder plusieurs.
        if m.place < 1 << 32 && button(1.0, icon::LIST, false) {
            self.places = v.guide.map(|g| g.places());
            self.opened += 1;
        }
        let row = if m.place < 1 << 32 { 2.0 } else { 1.0 };
        if button(row, icon::WAND, false) {
            let next = match v.now.text("map.style") { "glow" => "paper", "paper" => "plain", _ => "glow" };
            out.push(Action::Set(crate::config::Scope::Global, "map.style".into(), Some(Value::Text(next.into()))));
        }
        let left = Self::waiting(v, m);
        if !self.away && (left > 0 || !m.spots.is_empty()) {
            if button(row + 1.0, icon::SEARCH, false) {
                self.hunting = true;
            }
            if left > 0 {
                let c = pos2(r.left() + 48.0, r.top() + 62.0 + (row + 1.0) * 50.0);
                p.circle_filled(c, 10.5, look.accent);
                p.write(c, Align2::CENTER_CENTER, left.min(99).to_string(), bold(12.0), look.over(look.accent));
            }
        }
        if self.away {
            let w = 230.0f32.min(r.width() - 140.0);
            let q = Rect::from_center_size(pos2(r.center().x, r.top() + 72.0), vec2(w, 42.0));
            if tile(ui, q, &look, Tile { icon: icon::FOCUS, text: "Revenir au joueur", on: true, enabled: true, hold: false }).clicked() {
                self.away = false;
                (self.center, self.zoom, self.shown) = (None, None, None);
                out.push(Action::Look(None));
            }
        }
    }

    fn show_goal(&self, p: &egui::Painter, clock: f64, look: &Look, at: &dyn Fn(f32, f32) -> Pos2) {
        if let Some((g, since)) = self.goal {
            let t = (clock - since) as f32;
            if t < 1.6 {
                let (c, k) = (at(g.x, g.y), t / 0.8 % 1.0);
                p.circle_stroke(c, 5.0 + 15.0 * k, Stroke::new(3.0, look.accent.gamma_multiply(1.0 - k)));
                p.circle_filled(c, 4.0, look.accent);
            }
        }
    }

    // --- Accueil du jeu ---

    /// Bouton de la mini-carte qui passe du lieu à la région.
    fn flip(&mut self, ui: &mut Ui, at: Pos2, look: &Look) {
        ui.painter().circle_filled(at, 18.0, look.panel.gamma_multiply(0.92));
        ui.painter().text(at, Align2::CENTER_CENTER, if self.region { icon::PLACE } else { icon::GLOBE }, icons(19.0), look.accent);
        if ui.interact(Rect::from_center_size(at, vec2(48.0, 48.0)), ui.scope_id().with("étendue"), Sense::click()).clicked() {
            (self.region, self.spot) = (!self.region, None);
        }
    }

    /// Petite carte centrée sur le joueur.
    fn mini(&mut self, ui: &mut Ui, r: Rect, v: &View, images: &mut Images, out: &mut Vec<Action>) {
        let look = v.look;
        ui.painter().rect_filled(r, 16.0, look.card);
        let world = v.status.and_then(|s| s.world.as_ref());
        let corner = pos2(r.right() - 26.0, r.top() + 26.0);
        if self.region && let Some(w) = world {
            self.world(ui, r, v, w, images);
            self.flip(ui, corner, &look);
            return;
        }
        let Some(m) = v.status.and_then(|s| s.map.as_ref()) else {
            let p = ui.painter();
            p.text(r.center() - vec2(0.0, 20.0), Align2::CENTER_CENTER, icon::MAP, icons(44.0), look.raised);
            let g = p.say(unmapped(v.system), body(14.0), look.dim, r.width() - 40.0);
            p.galley(pos2(r.center().x - g.size().x / 2.0, r.center().y + 12.0), g, look.dim);
            return;
        };
        let size = vec2(m.image.width as f32, m.image.height as f32);
        let zoom = (r.width() / size.x).max(r.height() / size.y).clamp(0.75, 1.5);
        let half = r.size() / zoom / 2.0;
        let mid = |c: f32, half: f32, all: f32| if half * 2.0 >= all { all / 2.0 } else { c.clamp(half, all - half) };
        let smooth = v.status.is_some_and(|s| s.smooth);
        let c = self.follow(ui, m, size, smooth);
        let shift = if smooth { Vec2::ZERO } else { c - Self::aim(m, size) };
        let c = pos2(mid(c.x, half.x, size.x), mid(c.y, half.y, size.y));
        let at = |x: f32, y: f32| r.center() + (pos2(x, y) - c) * zoom;
        self.chart.show(ui, Frame { area: r, center: c, zoom }, m, c, Style::of(v.now.text("map.style")), &look, images, 16);
        let p = ui.painter_at(r);
        if let Some([x, y, w, h]) = m.view {
            p.rect_stroke(Rect::from_two_pos(at(x + shift.x, y + shift.y), at(x + w + shift.x, y + h + shift.y)), 3.0, Stroke::new(2.0, look.accent), StrokeKind::Outside);
        }
        self.spots(ui, &p, v, images, &m.spots, zoom, &at, true, None);
        for k in &m.marks {
            if k.kind == MarkKind::Player {
                p.circle(at(k.x + shift.x, k.y + shift.y), 7.0, look.accent, Stroke::new(2.5, Color32::WHITE));
            } else if v.now.bool("map.people") && k.kind != MarkKind::Person {
                dot(&p, at(k.x + shift.x, k.y + shift.y), k.kind, 5.5);
            } else if v.now.bool("map.people") {
                p.circle(at(k.x, k.y), 4.5, WARN, Stroke::new(1.5, Color32::from_black_alpha(160)));
            }
        }
        for k in v.pins.iter().filter(|k| k.place == m.place) {
            let (ico, _, ink) = PINS[k.kind as usize % PINS.len()];
            let q = at((k.x as f32 - m.origin[0]) / m.step, (k.y as f32 - m.origin[1]) / m.step);
            p.circle(q, 11.0, look.panel, Stroke::new(2.0, ink));
            p.text(q, Align2::CENTER_CENTER, ico, icons(13.0), ink);
        }
        let clock = ui.input(|i| i.time);
        let resp = ui.interact(r, ui.scope_id().with("mini"), Sense::click());
        let walks = v.status.is_some_and(|s| s.walks && s.battle.is_none());
        if resp.clicked() && let Some(t) = resp.interact_pointer_pos() {
            if walks {
                let w = c + (t - r.center()) / zoom;
                self.goal = Some((w, clock));
                out.push(Action::Order(Order::Go(w.x as i32, w.y as i32)));
            } else {
                self.tab = Tab::Map;
            }
        }
        self.show_goal(&p, clock, &look, &at);
        let veil = look.panel.gamma_multiply(0.86);
        if !m.title.is_empty() {
            let g = p.say_line(nice(&m.title), bold(14.0), look.text);
            let b = Rect::from_min_size(r.min + vec2(8.0, 8.0), g.size() + vec2(18.0, 8.0));
            p.rect_filled(b, 10.0, veil);
            p.galley(b.min + vec2(9.0, 4.0), g, look.text);
        }
        if world.is_some() {
            self.flip(ui, corner, &look);
        }
        // Grande carte.
        let q = Rect::from_center_size(r.right_bottom() - vec2(26.0, 26.0), vec2(46.0, 46.0));
        p.circle_filled(q.center(), 18.0, veil);
        p.text(q.center(), Align2::CENTER_CENTER, icon::MAP, icons(18.0), look.accent);
        if ui.interact(q, ui.scope_id().with("grande carte"), Sense::click()).clicked() {
            self.tab = Tab::Map;
        }
        let left = Self::waiting(v, m);
        if left > 0 {
            let g = p.say_line(format!("{left} à trouver ici"), bold(13.0), look.over(look.accent));
            let b = Rect::from_min_size(pos2(r.left() + 8.0, r.bottom() - 40.0), g.size() + vec2(38.0, 16.0));
            p.rect_filled(b, 16.0, look.accent);
            p.text(pos2(b.left() + 17.0, b.center().y), Align2::CENTER_CENTER, icon::SEARCH, icons(15.0), look.over(look.accent));
            p.galley(pos2(b.left() + 29.0, b.center().y - g.size().y / 2.0), g, look.text);
            if ui.interact(b.expand(4.0), ui.scope_id().with("à trouver ici"), Sense::click()).clicked() {
                (self.tab, self.hunting) = (Tab::Map, true);
            }
        } else if walks {
            let g = p.say_line("Touchez pour marcher", body(12.0), look.text);
            let b = Rect::from_min_size(pos2(r.left() + 8.0, r.bottom() - 30.0), g.size() + vec2(16.0, 7.0));
            p.rect_filled(b, 10.0, veil);
            p.galley(b.min + vec2(8.0, 3.5), g, look.text);
        }
    }

    /// Page principale : la carte d'un côté, l'état de la partie de l'autre. Elle se réorganise selon ce que l'on sait du jeu.
    fn home(&mut self, ui: &mut Ui, r: Rect, v: &View, images: &mut Images, held: &mut (u32, u32), out: &mut Vec<Action>) {
        // Les cartes laissent passer un peu de la lueur du jeu.
        let look = Look { card: if v.now.bool("second.ambient") { v.look.card.gamma_multiply(0.78) } else { v.look.card }, ..v.look };
        let r = r.shrink(10.0);
        if self.editing {
            return self.edit_keys(ui, r, v, out);
        }
        let gap = 8.0;
        let wide = r.width() > r.height() * 1.1;
        let bare = v.status.is_none_or(|s| s.facts.is_empty() && s.picks.is_empty() && s.wild.is_empty());
        // Les touches n'apparaissent que si le joueur en a composé.
        let shown = if v.keys.is_empty() { 0 } else { v.keys.len().min(7) + 1 };
        let cols = if wide { 4 } else { shown.clamp(1, 5) };
        // Boutons, toujours au même endroit : sous le pouce.
        let (quick_h, key_h) = (54.0, 44.0);
        let lines = shown.div_ceil(cols);
        let hands = quick_h + if lines > 0 { gap + lines as f32 * (key_h + 7.0) - 7.0 } else { 0.0 };
        let (left, right) = if wide {
            let w = r.width() * 0.56;
            (Rect::from_min_size(r.min, vec2(w, r.height())), Rect::from_min_max(pos2(r.left() + w + 10.0, r.top()), r.max))
        } else {
            let h = r.height() * if bare { 0.52 } else { 0.47 };
            (Rect::from_min_size(r.min, vec2(r.width(), h)), Rect::from_min_max(pos2(r.left(), r.top() + h + gap), r.max))
        };
        let map = left;
        if flat_less(v) { self.recent(ui, map, v, &look, images, out) } else { self.mini(ui, map, v, images, out) }
        // Un coup reçu se voit aussi en bas.
        let clock = ui.input(|i| i.time);
        let hurt = 1.0 - ((clock - self.hurt) / 0.7).clamp(0.0, 1.0) as f32;
        if hurt > 0.0 {
            ui.painter().rect_stroke(map, 16.0, Stroke::new(2.0 + 6.0 * hurt, BAD.gamma_multiply(hurt)), StrokeKind::Inside);
        }

        // Titre, avec le son du jeu à côté du temps passé.
        let top = Rect::from_min_size(right.min, vec2(right.width(), 30.0));
        let music = v.now.bool("second.ambient");
        let side = if music { 72.0 } else { 62.0 };
        label(ui.painter(), top.left_center() + vec2(2.0, 0.0), Align2::LEFT_CENTER, &super::start::clean(v.game.unwrap_or("")), title(17.0), look.text, top.width() - side);
        if music {
            self.stage.sound(ui, Rect::from_min_max(pos2(top.right() - 64.0, top.top() + 5.0), pos2(top.right(), top.bottom() - 5.0)), &look);
        } else {
            label(ui.painter(), top.right_center() - vec2(2.0, 0.0), Align2::RIGHT_CENTER, &super::span(v.played), bold(13.0), look.dim, 60.0);
        }

        let y = right.bottom() - hands;
        self.quick(ui, Rect::from_min_size(pos2(right.left(), y), vec2(right.width(), quick_h)), v, &look, out);
        self.pads(ui, Rect::from_min_max(pos2(right.left(), y + quick_h + gap), right.max), v, &look, (cols, shown, key_h), held);

        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_max(pos2(right.left(), top.bottom() + 6.0), pos2(right.right(), y - gap))).id_salt("infos"));
        scroll().id_salt("infos").show(&mut child, |ui| {
            self.recap(ui, v, &look);
            self.tip(ui, v, &look, out);
            if let Some(s) = v.status {
                self.facts(ui, v, &look, s, out);
                self.picks(ui, &look, v, s, out);
                self.nearby(ui, v, s, images);
            }
            // Ailleurs, ces interrupteurs sont dans « Actions ».
            if bare {
                boosts(ui, v, &look, out);
            }
            tally(ui, v, &look);
        });
    }

    /// À la place de la carte : la résolution de l'image, et les derniers moments en grand.
    fn recent(&mut self, ui: &mut Ui, r: Rect, v: &View, look: &Look, images: &mut Images, out: &mut Vec<Action>) {
        ui.painter().rect_filled(r, 16.0, look.card);
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r.shrink(12.0)).id_salt("récents"));
        scroll().id_salt("récents").show(&mut child, |ui| {
            let look = &Look { card: look.raised, ..*look };
            let key = match v.system { "n64" => "n64.scale", "psp" => "psp.scale", _ => "ps1.scale" };
            if v.now.0.contains_key(key) {
                head(ui, look, "Résolution de l'image");
                const LEVELS: [(&str, &str); 5] = [("auto", "Auto"), ("1", "×1"), ("2", "×2"), ("3", "×3"), ("4", "×4")];
                let now = v.now.text(key);
                if let Some(i) = chips(ui, look, "finesse", &LEVELS.map(|l| (l.1, l.0 == now))) {
                    out.push(Action::Tune(key, Value::Text(LEVELS[i].0.into())));
                }
                note(ui, look, match now { "auto" => "La plus nette qui ne ralentit pas le jeu.", "1" => "Comme sur la vraie console.", _ => "Si le jeu ralentit, choisissez « Auto »." });
            }
            head(ui, look, "Revenir à un moment");
            if v.moments.is_empty() { note(ui, look, "Des points de retour se gardent ici tout seuls pendant que vous jouez. « Garder » en ajoute un tout de suite.") }
            let list: Vec<_> = v.moments.iter().rev().take(6).collect();
            for row in list.chunks(2) { moment_row(ui, v, images, out, row, 2) }
        });
    }

    /// Au retour dans un jeu laissé plus d'une semaine : où l'on en était.
    fn recap(&mut self, ui: &mut Ui, v: &View, look: &Look) {
        if self.told || v.session > 300 || !v.now.bool("second.recall") { return }
        let Some(away) = v.away.filter(|a| *a >= FORGOTTEN) else { return };
        let Some(story) = v.journal.map(|j| &j.story) else { return };
        let part = story.before().unwrap_or_default();
        let mut list: Vec<(&str, String, String)> = vec![];
        let place = part.iter().find(|e| e.what == What::Place);
        if !story.then.place.is_empty() { list.push((icon::PLACE, nice(&story.then.place), String::new())) }
        else if let Some(e) = place { list.push((icon::PLACE, event_name(e), String::new())) }
        if !story.then.team.is_empty() {
            let team: Vec<String> = story.then.team.iter().take(6).map(|(n, l)| if *l > 0 { format!("{} {l}", nice(n)) } else { nice(n) }).collect();
            list.push((icon::TEAM, crate::lang::quote(&team.join(" · ")), String::new()));
        }
        // Puis les dernières nouvelles, une de chaque sorte d'abord. Le niveau de l'équipe est déjà dit.
        let told = |e: &Event| e.what == What::Place || matches!(e.what, What::Level | What::Friend) && !story.then.team.is_empty();
        let mut news: Vec<&Event> = vec![];
        for twice in [false, true] {
            for e in part.iter().filter(|e| !told(e)) {
                if news.len() < 3 && !news.iter().any(|l| l.name == e.name || !twice && l.what == e.what) { news.push(e) }
            }
        }
        list.extend(news.into_iter().map(|e| (event_icon(e.what), event_name(e), event_text(e))));
        list.push((icon::CLOCK, format!("{} de jeu", super::span(v.played)), String::new()));
        let (q, _) = ui.allocate_exact_size(vec2(ui.available_width(), 42.0 + list.len() as f32 * 24.0 + 10.0), Sense::hover());
        let b = Rect::from_min_size(q.min, q.size() - vec2(0.0, 8.0));
        let open = ui.interact(b, ui.scope_id().with("où j'en étais"), Sense::click());
        let close = Rect::from_center_size(pos2(b.right() - 20.0, b.top() + 20.0), vec2(40.0, 40.0));
        let shut = ui.interact(close, ui.scope_id().with("fermer où j'en étais"), Sense::click());
        let p = ui.painter();
        p.rect_filled(b, 16.0, mix(look.card, look.accent, 0.20));
        p.text(pos2(b.left() + 20.0, b.top() + 20.0), Align2::CENTER_CENTER, icon::BOOK, icons(19.0), look.accent);
        p.text(close.center(), Align2::CENTER_CENTER, icon::CROSS, icons(16.0), look.dim);
        let w = label(p, pos2(b.left() + 36.0, b.top() + 20.0), Align2::LEFT_CENTER, "Où j'en étais", bold(14.5), look.text, b.width() - 80.0);
        label(p, pos2(b.left() + 44.0 + w, b.top() + 20.0), Align2::LEFT_CENTER, &ago(away), body(12.0), look.dim, (b.width() - w - 88.0).max(1.0));
        for (i, (sign, name, side)) in list.iter().enumerate() {
            let y = b.top() + 48.0 + i as f32 * 24.0;
            p.text(pos2(b.left() + 20.0, y), Align2::CENTER_CENTER, *sign, icons(16.0), look.dim);
            let s = if side.is_empty() { 0.0 } else { label(p, pos2(b.right() - 12.0, y), Align2::RIGHT_CENTER, side, body(12.5), look.accent, 90.0) + 8.0 };
            label(p, pos2(b.left() + 36.0, y), Align2::LEFT_CENTER, name, bold(13.5), look.text, b.width() - 48.0 - s);
        }
        if shut.clicked() { self.told = true } else if open.clicked() { (self.told, self.tale, self.tab) = (true, true, Tab::Moments) }
    }

    /// Toute l'aventure, la partie la plus récente en premier.
    fn story(&mut self, ui: &mut Ui, look: &Look, s: &Story, out: &mut Vec<Action>) {
        if s.events.is_empty() { return note(ui, look, "Niveaux gagnés, objets trouvés, lieux découverts : tout s'écrira ici pendant que vous jouez.") }
        let mut left = 200;
        for part in s.parts() {
            if left == 0 { break }
            head(ui, look, &ago(crate::story::since(part[0].at)));
            for e in part.into_iter().take(left) {
                left -= 1;
                let (q, _) = ui.allocate_exact_size(vec2(ui.available_width(), 46.0), Sense::hover());
                let b = Rect::from_min_size(q.min, q.size() - vec2(0.0, 5.0));
                if !ui.is_rect_visible(b) { continue }
                let p = ui.painter();
                p.rect_filled(b, 12.0, look.card);
                p.text(pos2(b.left() + 22.0, b.center().y), Align2::CENTER_CENTER, event_icon(e.what), icons(19.0), look.accent);
                let side = label(p, pos2(b.right() - 14.0, b.center().y), Align2::RIGHT_CENTER, &event_text(e), body(13.0), look.dim, b.width() * 0.45);
                label(p, pos2(b.left() + 44.0, b.center().y), Align2::LEFT_CENTER, &event_name(e), bold(14.5), look.text, b.width() - 68.0 - side);
            }
        }
        let clock = ui.input(|i| i.time);
        let sure = self.sure("journal", clock);
        if choice(ui, look, icon::TRASH, if sure { "Vider le journal ?" } else { "Vider le journal" }, "Pour recommencer le jeu du début", sure) && self.confirm("journal", clock) { out.push(Action::NewStory) }
    }

    /// Une seule suggestion à la fois, la plus utile maintenant, avec son bouton.
    fn tip(&mut self, ui: &mut Ui, v: &View, look: &Look, out: &mut Vec<Action>) {
        if !v.now.bool("second.tips") {
            return;
        }
        let clock = ui.input(|i| i.time);
        let last = v.moments.last();
        let fact = |i: Icon| v.status.and_then(|s| s.facts.iter().find(|f| f.icon == i));
        // Énergie : basse depuis un instant, mais pas vide, sinon c'est un écran titre.
        let part = fact(Icon::Energy).or(fact(Icon::Heart)).and_then(|f| gauge(&f.value).map(|(a, b)| (f, a / b)));
        self.low = part.filter(|p| p.1 > 0.0 && p.1 <= 0.25).map(|_| self.low.unwrap_or(clock));
        let score = v.status.and_then(|s| s.facts.iter().find(|f| f.label == "Score")).and_then(|f| f.value.parse::<u64>().ok());
        let best = v.journal.map_or(0, |j| j.best);

        // Icône, texte, précision, bouton et son effet, couleur.
        type Tip<'t> = (&'t str, String, String, Option<(&'t str, Action)>, Color32);
        let tip: Tip = if let Some(m) = last.filter(|m| m.label.starts_with("Avant") && m.age() < 30 && m.id != self.used) {
            (icon::HEART, "Vie perdue".into(), "Revenir juste avant ?".into(), Some(("Revenir", Action::Moment(m.id))), BAD)
        } else if let Some(m) = last.filter(|m| !v.resumed && v.session < 40 && m.id != self.used && m.age() > v.session + 5) {
            (icon::CLOCK, "Déjà commencé".into(), format!("{}, {}", nice(&m.label), ago(m.age())), Some(("Reprendre", Action::Moment(m.id))), look.accent)
        } else if let Some((f, _)) = part.filter(|_| self.low.is_some_and(|t| clock - t > 1.5)) {
            // Un moment tout frais suffit : inutile d'insister.
            if last.is_some_and(|m| m.age() < 45) { return }
            (icon::WARNING, format!("{} : attention", f.label), "Garder un point de retour ici ?".into(), Some(("Garder", Action::Keep)), WARN)
        } else if let Some(s) = score.filter(|s| best >= 100 && *s < best && *s * 10 >= best * 8) {
            (icon::STAR, "Record tout proche".into(), format!("Plus que {} points", spaced(best - s)), None, look.accent)
        } else {
            return;
        };
        let (q, _) = ui.allocate_exact_size(vec2(ui.available_width(), 62.0), Sense::hover());
        let b = Rect::from_min_size(q.min, vec2(q.width(), 56.0));
        let (ico, text, under, button, ink) = tip;
        let pulse = 0.5 + 0.5 * (clock * 3.0).sin() as f32;
        let p = ui.painter().clone();
        p.rect_filled(b, 16.0, mix(look.card, ink, 0.22));
        p.rect_stroke(b, 16.0, Stroke::new(1.5, ink.gamma_multiply(0.45 + 0.4 * pulse)), StrokeKind::Inside);
        p.text(pos2(b.left() + 24.0, b.center().y), Align2::CENTER_CENTER, ico, icons(23.0), ink);
        let room = if button.is_some() { 104.0 } else { 10.0 };
        fit(&p, pos2(b.left() + 44.0, b.center().y - 10.0), Align2::LEFT_CENTER, &text, bold(14.0), look.text, b.width() - 48.0 - room);
        fit(&p, pos2(b.left() + 44.0, b.center().y + 10.0), Align2::LEFT_CENTER, &under, body(12.5), look.dim, b.width() - 48.0 - room);
        if let Some((name, action)) = button {
            let r = Rect::from_min_max(pos2(b.right() - 100.0, b.top() + 9.0), pos2(b.right() - 9.0, b.bottom() - 9.0));
            let resp = ui.interact(r, ui.scope_id().with("suggestion"), Sense::click());
            p.rect_filled(r, 12.0, if resp.is_pointer_button_down_on() { mix(ink, Color32::WHITE, 0.25) } else { ink });
            fit(&p, r.center(), Align2::CENTER_CENTER, name, bold(13.5), look.over(ink), r.width() - 10.0);
            if resp.clicked() {
                if let Action::Moment(id) = action { self.used = id }
                out.push(action);
            }
        }
    }

    /// Ce qui sert dans n'importe quel jeu, même sans rien savoir de lui.
    fn quick(&mut self, ui: &mut Ui, r: Rect, v: &View, look: &Look, out: &mut Vec<Action>) {
        let on = v.game.is_some();
        let clock = ui.input(|i| i.time);
        let sure = self.sure("accueil", clock);
        let w = (r.width() + 7.0) / 4.0 - 7.0;
        for (i, (icon, text, lit, enabled, hold, a)) in [
            (icon::BACK, "Reculer", false, on && v.now.bool("emu.rewind"), true, Action::Rewind),
            (icon::FAST, "Vite", v.fast, on, false, Action::Fast),
            (icon::SAVE, "Garder", false, on, false, Action::Quick),
            (icon::HOME, if sure { "Sûr ?" } else { "Accueil" }, sure, on, false, Action::Home),
        ].into_iter().enumerate() {
            let b = Rect::from_min_size(r.min + vec2(i as f32 * (w + 7.0), 0.0), vec2(w, r.height()));
            let resp = tile(ui, b, look, Tile { icon, text, on: lit, enabled, hold });
            if if hold { resp.is_pointer_button_down_on() } else { resp.clicked() } {
                // Quitter la partie d'un doigt qui glisse serait rageant : deux appuis.
                if !matches!(a, Action::Home) || self.confirm("accueil", clock) {
                    out.push(a);
                }
            }
        }
    }

    /// Touches choisies par le joueur.
    fn pads(&mut self, ui: &mut Ui, r: Rect, v: &View, look: &Look, (cols, shown, h): (usize, usize, f32), held: &mut (u32, u32)) {
        let w = (r.width() + 7.0) / cols as f32 - 7.0;
        for i in 0..shown {
            let q = Rect::from_min_size(r.min + vec2((i % cols) as f32 * (w + 7.0), (i / cols) as f32 * (h + 7.0)), vec2(w, h));
            let Some(k) = v.keys.get(i).filter(|_| i + 1 < shown) else {
                if tile(ui, q, look, Tile { icon: icon::SLIDERS, text: "", on: false, enabled: true, hold: false }).clicked() {
                    self.editing = true;
                }
                continue;
            };
            let on = k.mode == Mode::Keep && self.kept & k.pad == k.pad;
            let resp = ui.interact(q, ui.scope_id().with(("touche", i)), Sense::click_and_drag());
            let down = resp.is_pointer_button_down_on();
            let p = ui.painter();
            p.rect_filled(q, 14.0, if down || on { look.accent } else { look.card });
            let ink = if down || on { look.over(look.accent) } else { look.text };
            let mark = match k.mode { Mode::Press => "", Mode::Keep => icon::FOCUS, Mode::Turbo => icon::FAST };
            let shift = if mark.is_empty() { 0.0 } else { 9.0 };
            label(p, q.center() + vec2(shift, 0.0), Align2::CENTER_CENTER, &keys::name(k.pad, v.system), bold(14.0), ink, w - 12.0 - shift * 2.0);
            p.text(pos2(q.left() + 13.0, q.center().y), Align2::CENTER_CENTER, mark, icons(13.0), if down || on { ink } else { look.accent });
            match k.mode {
                Mode::Press if down => held.0 |= k.pad,
                Mode::Turbo if down => held.1 |= k.pad,
                Mode::Keep if resp.clicked() => self.kept ^= if on { self.kept & k.pad } else { k.pad & !self.kept },
                _ => {}
            }
        }
    }

    /// Suit les valeurs : ce qui vient de changer s'allume, avec la différence.
    fn notice(&mut self, s: &Status, clock: f64) {
        for f in &s.facts {
            let old = self.seen.entry(f.label).or_insert_with(|| Seen { value: f.value.clone(), at: -9.0, delta: 0 });
            if old.value == f.value {
                continue;
            }
            let delta = match (amount(&old.value), amount(&f.value)) { (Some(a), Some(b)) => b - a, _ => 0 };
            // Le temps bouge sans cesse : l'allumer fatiguerait.
            if f.icon != Icon::Time {
                (old.at, old.delta) = (clock, delta);
                if delta < 0 && matches!(f.icon, Icon::Life | Icon::Heart | Icon::Energy) && f.label != "Magie" {
                    self.hurt = clock;
                }
            }
            old.value.clone_from(&f.value);
        }
    }

    /// Relevés du jeu : jauges pour ce qui a un maximum, puis petites cartes.
    fn facts(&mut self, ui: &mut Ui, v: &View, look: &Look, s: &Status, out: &mut Vec<Action>) {
        let clock = ui.input(|i| i.time);
        let glow = |d: &Self, f: &companion::Fact| {
            let Some(x) = d.seen.get(f.label) else { return (0.0, look.accent, 0) };
            let t = 1.0 - ((clock - x.at) / 1.3).clamp(0.0, 1.0) as f32;
            (t, match x.delta { d if d > 0 => GOOD, d if d < 0 => BAD, _ => look.accent }, x.delta)
        };
        // La différence s'envole en s'effaçant.
        let rise = |p: &egui::Painter, b: Rect, (t, ink, delta): (f32, Color32, i64)| if t > 0.0 && delta != 0 {
            p.write(pos2(b.right() - 10.0, b.top() + 14.0 - (1.0 - t) * 8.0), Align2::RIGHT_CENTER, format!("{delta:+}"), bold(15.0), ink.gamma_multiply(t.min(0.5) * 2.0));
        };
        // Ce qui a un maximum mérite toute la largeur et une jauge.
        for (f, now, max) in s.facts.iter().filter_map(|f| gauge(&f.value).map(|g| (f, g.0, g.1))) {
            let (q, _) = ui.allocate_exact_size(vec2(ui.available_width(), 58.0), Sense::hover());
            let lit = glow(self, f);
            // La jauge glisse vers sa nouvelle valeur.
            let part = ui.ctx().animate_value_with_time(ui.scope_id().with(("jauge", f.label)), now / max, 0.25);
            let mut b = Rect::from_min_size(q.min, vec2(q.width(), 55.0));
            ui.painter().rect_filled(b, 16.0, mix(look.card, lit.1, lit.0 * 0.4));
            self.lead(ui, b, look, s, f);
            if endless(ui, b, v, look, f.label, out) {
                b.max.x -= 42.0;
            }
            let p = ui.painter();
            let ink = if matches!(f.icon, Icon::Heart | Icon::Energy | Icon::Life) { life(now / max) } else { look.accent };
            p.text(pos2(b.left() + 24.0, b.center().y), Align2::CENTER_CENTER, fact_icon(f.icon), icons(24.0 + lit.0 * 5.0), ink);
            label(p, pos2(b.left() + 46.0, b.top() + 17.0), Align2::LEFT_CENTER, f.label, body(13.5), look.dim, b.width() * 0.5);
            label(p, pos2(b.right() - 16.0, b.top() + 17.0), Align2::RIGHT_CENTER, &f.value, bold(16.0), look.text, b.width() * 0.4);
            let line = Rect::from_min_max(pos2(b.left() + 46.0, b.bottom() - 21.0), pos2(b.right() - 16.0, b.bottom() - 12.0));
            if f.icon == Icon::Heart && max <= 20.0 {
                let step = (line.width() / max).min(24.0);
                for i in 0..max as usize {
                    let c = pos2(line.left() + step * (i as f32 + 0.5), line.center().y);
                    p.text(c, Align2::CENTER_CENTER, icon::HEART, icons(step * 0.9), look.raised);
                    let part = (now - i as f32).clamp(0.0, 1.0);
                    let clip = Rect::from_min_size(pos2(c.x - step / 2.0, c.y - step), vec2(step * part, step * 2.0));
                    p.with_clip_rect(clip.intersect(p.clip_rect())).text(c, Align2::CENTER_CENTER, icon::HEART, icons(step * 0.9), BAD);
                }
            } else {
                bar(p, line, part, look.raised, ink);
            }
        }
        let rest: Vec<_> = s.facts.iter().filter(|f| gauge(&f.value).is_none()).collect();
        let cols = if ui.available_width() > 460.0 { 3 } else { 2 };
        for pair in rest.chunks(cols) {
            // Une valeur seule prend toute la ligne.
            let w = (ui.available_width() + 8.0) / pair.len() as f32 - 8.0;
            let (q, _) = ui.allocate_exact_size(vec2(ui.available_width(), 66.0), Sense::hover());
            for (i, f) in pair.iter().enumerate() {
                let b = Rect::from_min_size(q.min + vec2(i as f32 * (w + 8.0), 0.0), vec2(w, 62.0));
                let lit = glow(self, f);
                ui.painter().rect_filled(b, 14.0, mix(look.card, lit.1, lit.0 * 0.45));
                self.lead(ui, b, look, s, f);
                let more = if endless(ui, b, v, look, f.label, out) { 31.0 } else { 0.0 };
                let p = ui.painter();
                let left = if more > 0.0 { 37.0 } else { 48.0 };
                p.text(pos2(b.left() + left * 0.52, b.center().y), Align2::CENTER_CENTER, fact_icon(f.icon), icons(25.0 + lit.0 * 6.0), mix(look.accent, lit.1, lit.0));
                fit(p, pos2(b.left() + left, b.center().y - 10.0), Align2::LEFT_CENTER, f.label, body(12.5), look.dim, w - left - 6.0 - more);
                fit(p, pos2(b.left() + left, b.center().y + 10.0), Align2::LEFT_CENTER, &grouped(&f.value), bold(17.0), look.text, w - left - 6.0 - more);
                rise(p, Rect::from_min_max(b.min, pos2(b.right() - more, b.bottom())), lit);
            }
        }
    }

    /// Tout ce que le joueur possède, rangé par rayon.
    fn bag(&mut self, ui: &mut Ui, r: Rect, v: &View, images: &mut Images, out: &mut Vec<Action>) {
        let look = v.look;
        let Some(s) = v.status else { return };
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r.shrink(10.0)).id_salt("sac"));
        let ui = &mut child;
        // Un rayon vide n'apparaît que si l'on demande ce qui manque.
        let full: Vec<&Shelf> = s.stock.iter().filter(|x| x.things.iter().any(|t| t.have)).collect();
        let hunt = !s.zones.is_empty();
        if full.len() > 1 || hunt {
            let mut names = vec![("Tout", self.shelf.is_none())];
            if hunt { names.push((TO_FIND, self.shelf == Some(TO_FIND))) }
            names.extend(full.iter().map(|x| (x.title, self.shelf == Some(x.title))));
            if let Some(i) = chips(ui, &look, "rayons", &names) {
                (self.shelf, self.thing) = (match i { 0 => None, 1 if hunt => Some(TO_FIND), i => Some(full[i - 1 - hunt as usize].title) }, None);
            }
        }
        if self.shelf.is_some_and(|n| !(hunt && n == TO_FIND) && !full.iter().any(|x| x.title == n)) {
            self.shelf = None;
        }
        if self.shelf == Some(TO_FIND) {
            scroll().id_salt("à trouver").show(ui, |ui| self.zones(ui, &look, s, images));
            return;
        }
        scroll().id_salt("sac").show(ui, |ui| {
            if self.shelf.is_none() {
                let purse: Vec<_> = s.facts.iter().filter(|f| carried(f.icon)).collect();
                let cols = if ui.available_width() > 460.0 { 4 } else { 2 };
                let w = (ui.available_width() + 7.0) / cols as f32 - 7.0;
                for row in purse.chunks(cols) {
                    let (q, _) = ui.allocate_exact_size(vec2(ui.available_width(), 58.0), Sense::hover());
                    for (i, f) in row.iter().enumerate() {
                        let b = Rect::from_min_size(q.min + vec2(i as f32 * (w + 7.0), 4.0), vec2(w, 50.0));
                        let p = ui.painter();
                        p.rect_filled(b, 14.0, mix(look.card, look.accent, 0.14));
                        p.text(pos2(b.left() + 22.0, b.center().y), Align2::CENTER_CENTER, fact_icon(f.icon), icons(22.0), look.accent);
                        label(p, pos2(b.left() + 42.0, b.center().y - 9.0), Align2::LEFT_CENTER, f.label, body(12.0), look.dim, w - 50.0);
                        label(p, pos2(b.left() + 42.0, b.center().y + 9.0), Align2::LEFT_CENTER, &grouped(&f.value), bold(15.0), look.text, w - 50.0);
                    }
                }
                self.picks(ui, &look, v, s, out);
            }
            let only = self.shelf;
            for x in s.stock.iter().filter(|x| only.is_none_or(|n| n == x.title)) {
                let have = x.things.iter().filter(|t| t.have).count();
                if x.things.is_empty() || have == 0 && !self.missing {
                    continue;
                }
                let closed = x.things.iter().any(|t| !t.have);
                head(ui, &look, &if closed || x.icon == Icon::Badge { format!("{}  ·  {have} / {}", x.title, x.things.len()) } else { x.title.into() });
                let list: Vec<(usize, &Thing)> = x.things.iter().enumerate().filter(|(_, t)| t.have || self.missing).collect();
                if list.is_empty() {
                    note(ui, &look, "Rien ici pour l'instant.");
                }
                let cols = if ui.available_width() > 460.0 { 3 } else { 2 };
                let w = (ui.available_width() + 7.0) / cols as f32 - 7.0;
                for row in list.chunks(cols) {
                    let (q, _) = ui.allocate_exact_size(vec2(ui.available_width(), 57.0), Sense::hover());
                    for (i, (n, t)) in row.iter().enumerate() {
                        let b = Rect::from_min_size(q.min + vec2(i as f32 * (w + 7.0), 0.0), vec2(w, 50.0));
                        if self.thing_card(ui, b, &look, x, *n, t, images) {
                            let this = Some((x.title, *n));
                            self.thing = if self.thing == this { None } else { this };
                        }
                    }
                    // La description s'ouvre sous la rangée touchée.
                    if let Some((_, t)) = row.iter().find(|(n, _)| self.thing == Some((x.title, *n))) {
                        let text = if t.about.trim().is_empty() { "Le jeu n'en dit pas plus.".to_string() } else { t.about.split_whitespace().collect::<Vec<_>>().join(" ") };
                        let text = if t.quoted && !t.about.trim().is_empty() { crate::lang::quote(&text) } else { text };
                        let g = ui.painter().say(text, body(14.5), look.text, ui.available_width() - 28.0);
                        let (q, _) = ui.allocate_exact_size(vec2(ui.available_width(), g.size().y + 26.0), Sense::hover());
                        let q = Rect::from_min_max(q.min, q.max - vec2(0.0, 6.0));
                        ui.painter().rect_filled(q, 13.0, mix(look.card, look.accent, 0.22));
                        ui.painter().galley(q.min + vec2(14.0, 10.0), g, look.text);
                    }
                }
            }
            if s.stock.is_empty() && s.picks.is_empty() {
                note(ui, &look, "MultiEmuRust ne connaît pas encore d'autres objets de ce jeu.");
            } else if s.stock.iter().any(|x| x.things.iter().any(|t| !t.have)) {
                ui.add_space(6.0);
                let (q, _) = ui.allocate_exact_size(vec2(ui.available_width(), 46.0), Sense::hover());
                let text = if self.missing { "Cacher ce qui manque" } else { "Voir ce qui reste à trouver" };
                if tile(ui, q, &look, Tile { icon: icon::SEARCH, text, on: self.missing, enabled: true, hold: false }).clicked() {
                    self.missing = !self.missing;
                }
            }
        });
    }

    /// Une chose de l'inventaire ; vrai si on la touche.
    fn thing_card(&mut self, ui: &mut Ui, b: Rect, look: &Look, x: &Shelf, n: usize, t: &Thing, images: &mut Images) -> bool {
        let resp = ui.interact(b, ui.scope_id().with(("chose", x.title, n)), Sense::click());
        let pic = t.picture.as_ref().map(|p| images.picture(ui.ctx(), &format!("objet {}", t.name), p));
        let open = self.thing == Some((x.title, n));
        let p = ui.painter();
        p.rect_filled(b, 14.0, if resp.is_pointer_button_down_on() { look.raised } else if t.have { look.card } else { look.card.gamma_multiply(0.45) });
        if open {
            p.rect_stroke(b, 14.0, Stroke::new(2.0, look.accent), StrokeKind::Inside);
        }
        let c = pos2(b.left() + 25.0, b.center().y);
        match pic {
            Some(pic) => picture(p, &pic, Rect::from_center_size(c, vec2(36.0, 36.0))),
            None if x.icon == Icon::Ball => ball(p, c, 10.0, look, true),
            // Les armes d'un jeu de rôle : la fusée des munitions n'irait pas à une épée.
            None => { p.text(c, Align2::CENTER_CENTER, if t.quoted && x.title == "Armes" { icon::SWORD } else { fact_icon(x.icon) }, icons(21.0), if t.have { look.accent } else { look.dim }); }
        }
        let count = if t.count > 1 { format!("×{}", t.count) } else { String::new() };
        let room = b.width() - 58.0 - if count.is_empty() { 0.0 } else { 38.0 };
        let ink = if t.have { look.text } else { look.dim };
        let name = if t.quoted { crate::lang::quote(&nice(&t.name)) } else { nice(&t.name) };
        if t.note.is_empty() {
            label(p, pos2(b.left() + 48.0, b.center().y), Align2::LEFT_CENTER, &name, bold(14.0), ink, room);
        } else {
            label(p, pos2(b.left() + 48.0, b.center().y - 9.0), Align2::LEFT_CENTER, &name, bold(14.0), ink, room);
            label(p, pos2(b.left() + 48.0, b.center().y + 9.0), Align2::LEFT_CENTER, &t.note, body(12.0), look.dim, room);
        }
        if !count.is_empty() {
            label(p, b.right_center() - vec2(12.0, 0.0), Align2::RIGHT_CENTER, &count, bold(14.0), look.accent, 40.0);
        }
        // Seul ce qu'on a et qui a une description s'ouvre.
        resp.clicked() && t.have && !t.about.trim().is_empty()
    }

    /// Armes et objets à prendre en main d'un doigt.
    fn picks(&mut self, ui: &mut Ui, look: &Look, v: &View, s: &Status, out: &mut Vec<Action>) {
        if s.picks.is_empty() || s.hands.is_empty() {
            return;
        }
        head(ui, look, "Prendre en main");
        if s.hands.len() > 1 {
            let names: Vec<String> = s.hands.iter().map(|b| format!("Sur {}", keys::label(*b, v.system))).collect();
            if let Some(i) = chips(ui, look, "main", &names.iter().enumerate().map(|(i, n)| (n.as_str(), i == self.hand)).collect::<Vec<_>>()) {
                self.hand = i;
            }
        }
        let hand = s.hands[self.hand.min(s.hands.len() - 1)];
        let w = (ui.available_width() - 7.0) / 2.0;
        for (row, pair) in s.picks.chunks(2).enumerate() {
            let (q, _) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::hover());
            for (i, k) in pair.iter().enumerate() {
                let n = row * 2 + i;
                let b = Rect::from_min_size(q.min + vec2(i as f32 * (w + 7.0), 0.0), vec2(w, 42.0));
                let resp = ui.interact(b, ui.scope_id().with(("prise", n)), Sense::click());
                let on = k.on.is_some();
                let p = ui.painter();
                p.rect_filled(b, 13.0, if on { mix(look.card, look.accent, 0.35) } else if resp.is_pointer_button_down_on() { look.raised } else { look.card });
                if on {
                    p.rect_stroke(b, 13.0, Stroke::new(2.0, look.accent), StrokeKind::Inside);
                }
                let tag = k.on.filter(|_| s.hands.len() > 1).map(|b| keys::label(b, v.system));
                label(p, b.left_center() + vec2(12.0, 0.0), Align2::LEFT_CENTER, &k.name, bold(13.5), look.text, w - if tag.is_some() { 40.0 } else { 20.0 });
                if let Some(t) = tag {
                    label(p, b.right_center() - vec2(12.0, 0.0), Align2::RIGHT_CENTER, t, bold(14.0), look.accent, 30.0);
                }
                if resp.clicked() && k.on != Some(hand) {
                    out.push(Action::Order(Order::Pick(n, hand)));
                }
            }
        }
    }

    /// Pokémon sauvages du lieu ; toucher ouvre leur fiche.
    fn nearby(&mut self, ui: &mut Ui, v: &View, s: &Status, images: &mut Images) {
        if s.wild.is_empty() {
            return;
        }
        let look = v.look;
        let mut how = "";
        for w in &s.wild {
            if w.how != how {
                how = w.how;
                head(ui, &look, how);
            }
            let Some(e) = s.dex.get(w.number as usize - 1) else { continue };
            let (q, _) = ui.allocate_exact_size(vec2(ui.available_width(), 46.0), Sense::hover());
            let resp = ui.interact(q, ui.scope_id().with(("sauvage", w.number, w.how)), Sense::click());
            ui.painter().rect_filled(q, 13.0, if resp.is_pointer_button_down_on() { look.raised } else { look.card });
            self.portrait(ui, Rect::from_min_size(q.min + vec2(5.0, 2.0), Vec2::splat(42.0)), v, images, w.number, false);
            let p = ui.painter();
            label(p, pos2(q.left() + 54.0, q.center().y - 9.0), Align2::LEFT_CENTER, &nice(&e.name), bold(14.0), look.text, q.width() - 120.0);
            let level = if w.low == w.high { format!("N. {}", w.low) } else { format!("N. {} à {}", w.low, w.high) };
            let under = if w.when.is_empty() { level } else { format!("{level}  ·  {}", w.when) };
            label(p, pos2(q.left() + 54.0, q.center().y + 10.0), Align2::LEFT_CENTER, &under, body(12.0), look.dim, q.width() - 120.0);
            label(p, q.right_center() - vec2(34.0, 0.0), Align2::RIGHT_CENTER, &format!("{} %", w.chance.min(100)), bold(13.0), look.dim, 46.0);
            ball(p, q.right_center() - vec2(17.0, 0.0), 8.5, &look, e.caught);
            if resp.clicked() {
                self.open_sheet(v, w.number);
                self.tab = Tab::Dex;
            }
        }
    }

    fn edit_keys(&mut self, ui: &mut Ui, r: Rect, v: &View, out: &mut Vec<Action>) {
        let look = v.look;
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r).id_salt("touches"));
        scroll().id_salt("touches").show(&mut child, |ui| {
            if back(ui, &look, "Mes touches") {
                (self.editing, self.tab) = (false, Tab::Actions);
            }
            if v.keys.len() < 7 {
                head(ui, &look, "Nouvelle touche : choisissez un ou plusieurs boutons");
                let list: Vec<(&str, bool)> = v.buttons.iter().map(|b| (keys::label(*b, v.system), self.draft.pad >> *b as u32 & 1 != 0)).collect();
                if let Some(i) = chips(ui, &look, "boutons", &list) {
                    self.draft.pad ^= 1 << v.buttons[i] as u32;
                }
                if let Some(i) = chips(ui, &look, "façon", &keys::MODES.map(|m| (m.1, m.0 == self.draft.mode))) {
                    self.draft.mode = keys::MODES[i].0;
                }
                let (q, _) = ui.allocate_exact_size(vec2(ui.available_width(), 50.0), Sense::hover());
                let ready = self.draft.pad != 0;
                let text = if ready { format!("Ajouter {}", keys::name(self.draft.pad, v.system)) } else { "Ajouter".into() };
                if tile(ui, q, &look, Tile { icon: icon::PLUS, text: &text, on: ready, enabled: ready, hold: false }).clicked() {
                    out.push(Action::Keys(v.keys.iter().copied().chain([self.draft]).collect()));
                    self.draft.pad = 0;
                }
            }
            if !v.keys.is_empty() {
                head(ui, &look, "Touches de ce jeu : toucher pour enlever");
            }
            for (i, k) in v.keys.iter().enumerate() {
                let mode = keys::MODES.iter().find(|m| m.0 == k.mode).map_or("", |m| m.1);
                if ui.push_id(i, |ui| choice(ui, &look, icon::TRASH, &keys::name(k.pad, v.system), mode, false)).inner {
                    self.kept = 0;
                    out.push(Action::Keys(v.keys.iter().enumerate().filter(|(j, _)| *j != i).map(|(_, k)| *k).collect()));
                }
            }
        });
    }

    // --- Pokédex ---

    fn open_sheet(&mut self, v: &View, number: u16) {
        self.sheet = v.guide.zip(v.core).and_then(|(g, c)| g.species(c, number)).map(|s| (number, s));
        self.stored = v.guide.zip(v.core).map_or(vec![], |(g, c)| g.stored(c, number));
        self.own = None;
    }

    /// Dessin d'une espèce. `dark` : en ombre, tant qu'elle n'a pas été vue.
    fn portrait(&mut self, ui: &Ui, r: Rect, v: &View, images: &mut Images, number: u16, dark: bool) {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let mut h = DefaultHasher::new();
        v.game.hash(&mut h);
        let (name, version) = (format!("pokédex {number}{}", if dark { " ombre" } else { "" }), h.finish());
        if !images.has(&name, version) {
            // Quelques-uns par image : défiler reste fluide.
            if self.budget == 0 {
                ui.ctx().request_repaint();
                return;
            }
            self.budget -= 1;
        }
        let t = images.get(ui.ctx(), &name, version, true, || {
            let p = v.guide.zip(v.core).and_then(|(g, c)| g.portrait(c, number)).unwrap_or(companion::Picture { width: 1, height: 1, rgba: vec![0; 4] });
            // Le blanc du tour vient de la cartouche : on le rend transparent.
            let (w, h, mut px) = (p.width, p.height, cut_out(p));
            if dark {
                px.chunks_exact_mut(4).for_each(|c| c[..3].fill(255));
            }
            (w, h, px)
        });
        let tint = if dark { mix(v.look.raised, v.look.dim, 0.18) } else { Color32::WHITE };
        ui.painter().image(t.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), tint);
    }

    /// Les ennemis du jeu : le prochain boss d'abord, puis la liste.
    fn beasts(&mut self, ui: &mut Ui, r: Rect, v: &View, out: &mut Vec<Action>) {
        let look = v.look;
        let (Some(s), Some(j)) = (v.status, v.journal) else { return };
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r.shrink(10.0)).id_salt("bestiaire"));
        let ui = &mut child;
        // Sans boss connus, ou sans combats lisibles, ces listes resteraient vides.
        let bosses = s.beasts.iter().any(|b| b.boss.is_some());
        let names: Vec<_> = [("Boss", 0, bosses), ("Déjà rencontrés", 1, s.live || !j.beasts.is_empty()), ("Tous", 2, true)].into_iter().filter(|n| n.2).collect();
        if !names.iter().any(|n| n.1 == self.hunt) { self.hunt = names[0].1 }
        if names.len() > 1 && let Some(i) = chips(ui, &look, "ennemis", &names.iter().map(|n| (n.0, n.1 == self.hunt)).collect::<Vec<_>>()) { self.hunt = names[i].1 }
        let next = j.next(&s.beasts).map(|b| b.number);
        let mut list: Vec<_> = s.beasts.iter().filter(|b| match self.hunt { 0 => b.boss.is_some(), 1 => j.beasts.contains_key(&b.number), _ => true }).collect();
        // Un même ennemi peut avoir plusieurs fiches, une par scène.
        let mut seen = std::collections::HashSet::new();
        list.retain(|b| b.boss.is_some() || j.beasts.contains_key(&b.number) || seen.insert((&b.name, b.hp)));
        if self.hunt == 0 {
            // Le prochain en tête, les battus à la fin.
            list.sort_by_key(|b| (Some(b.number) != next, j.beasts.get(&b.number).is_some_and(|n| *n > 0), b.boss));
        }
        if self.hunt == 0 { note(ui, &look, "Déjà battu avant ? Touchez-le pour le cocher.") }
        if list.is_empty() { return note(ui, &look, "Les ennemis de vos combats s'ajouteront ici.") }
        ui.spacing_mut().item_spacing.y = 7.0;
        scroll().id_salt(("ennemis", self.hunt)).show_rows(ui, tall(&s.beasts), list.len(), |ui, rows| for b in &list[rows] {
            let count = j.beasts.get(&b.number).copied().unwrap_or(0);
            let state = if self.hunt == 0 && Some(b.number) == next { "Prochain boss".into() } else if count > 0 { if b.boss.is_some() { "Battu".into() } else { format!("Battu {count} fois") } } else { String::new() };
            if beast(ui, &look, b, None, &state, tall(&s.beasts)).clicked() && b.boss.is_some() { out.push(Action::Beaten(b.number)) }
        });
    }

    /// Les champions et leur équipe : le prochain en tête, les battus à la fin.
    fn leaders(&mut self, ui: &mut Ui, v: &View, s: &Status, images: &mut Images) {
        let look = v.look;
        let next = s.leaders.iter().position(|l| l.beaten == Some(false));
        let mut list: Vec<_> = s.leaders.iter().enumerate().collect();
        list.sort_by_key(|(i, l)| (l.beaten == Some(true), *i));
        ui.spacing_mut().item_spacing.y = 7.0;
        scroll().id_salt("champions").show(ui, |ui| for (i, l) in list {
            const ROW: f32 = 46.0;
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0 + ROW * l.team.len() as f32 + 4.0), Sense::hover());
            if !ui.is_rect_visible(r) { continue }
            let (first, won) = (Some(i) == next, l.beaten == Some(true));
            let p = ui.painter();
            p.rect_filled(r, 14.0, if first { mix(look.card, look.accent, 0.2) } else { look.card });
            if first { p.rect_stroke(r, 14.0, Stroke::new(1.5, look.accent), StrokeKind::Inside); }
            label(p, pos2(r.left() + 14.0, r.top() + 20.0), Align2::LEFT_CENTER, &crate::lang::quote(&l.name), bold(17.0), if won { look.dim } else { look.text }, r.width() * 0.6);
            label(p, pos2(r.right() - 14.0, r.top() + 20.0), Align2::RIGHT_CENTER, if won { "Battu" } else if first { "Prochain champion" } else if l.beaten.is_none() { "Ligue" } else { "" }, bold(12.5), if won { GOOD } else if first { look.accent } else { look.dim }, 150.0);
            for (k, m) in l.team.iter().enumerate() {
                let q = Rect::from_min_size(pos2(r.left() + 8.0, r.top() + 36.0 + ROW * k as f32), vec2(r.width() - 16.0, ROW - 4.0));
                self.portrait(ui, Rect::from_min_size(q.min, Vec2::splat(ROW - 4.0)), v, images, m.number, false);
                let p = ui.painter();
                let hp = if m.hp > 0 { format!("N. {}  ·  {} PV", m.level, m.hp) } else { format!("N. {}", m.level) };
                label(p, pos2(q.left() + 52.0, q.center().y - 8.0), Align2::LEFT_CENTER, &crate::lang::quote(&m.name), bold(14.0), look.text, 150.0);
                label(p, pos2(q.left() + 52.0, q.center().y + 10.0), Align2::LEFT_CENTER, &hp, body(12.0), look.dim, 150.0);
                // Les types à envoyer contre lui, les plus forts d'abord.
                let mut x = q.left() + 210.0;
                for (t, k) in &m.weak {
                    if x > q.right() - 90.0 { break }
                    x += badge(p, pos2(x, q.center().y - 9.0), t, 11.0) + 3.0;
                    if *k == 16 { x += label(p, pos2(x, q.center().y), Align2::LEFT_CENTER, "×4", bold(11.0), GOOD, 24.0) + 5.0 }
                }
            }
        });
    }

    fn dex(&mut self, ui: &mut Ui, r: Rect, v: &View, images: &mut Images) {
        let look = v.look;
        let Some(s) = v.status else { return };
        let r = r.shrink(10.0);
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r).id_salt(("pokédex", self.sheet.as_ref().map(|s| s.0))));
        let ui = &mut child;
        if self.sheet.is_some() {
            return self.sheet(ui, v, s, images);
        }
        let (caught, seen) = (s.dex.iter().filter(|e| e.caught).count(), s.dex.iter().filter(|e| e.seen).count());
        let (q, _) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::hover());
        let p = ui.painter();
        ball(p, q.left_center() + vec2(14.0, -6.0), 10.0, &look, true);
        label(p, q.left_center() + vec2(32.0, -6.0), Align2::LEFT_CENTER, &format!("{caught} capturé{}", if caught > 1 { "s" } else { "" }), title(18.0), look.text, 200.0);
        label(p, q.right_center() - vec2(4.0, 6.0), Align2::RIGHT_CENTER, &format!("{seen} vu{} sur {}", if seen > 1 { "s" } else { "" }, s.dex.len()), bold(14.0), look.dim, 200.0);
        bar(p, Rect::from_min_max(pos2(q.left(), q.bottom() - 7.0), q.right_bottom()), caught as f32 / s.dex.len().max(1) as f32, look.raised, look.accent);
        ui.add_space(4.0);
        if let Some(i) = chips(ui, &look, "tri", &SORTS.iter().take(if s.leaders.is_empty() { 4 } else { 5 }).enumerate().map(|(i, n)| (*n, i == self.sort)).collect::<Vec<_>>()) {
            self.sort = i;
        }
        if self.sort == 4 { return self.leaders(ui, v, s, images) }
        let list: Vec<_> = s.dex.iter().filter(|e| match self.sort { 1 => e.caught, 2 => e.seen, 3 => !e.caught, _ => true }).collect();
        if list.is_empty() {
            return note(ui, &look, if self.sort == 3 { "Vous les avez tous !" } else { if self.sort == 1 { "Aucun capturé pour l'instant. Touchez « Tous » pour voir les autres." } else { "Aucun pour l'instant." } });
        }
        let cols = if ui.available_width() > 460.0 { 3 } else { 2 };
        let w = (ui.available_width() - 7.0 * (cols - 1) as f32) / cols as f32;
        ui.spacing_mut().item_spacing.y = 7.0;
        scroll().id_salt(("liste", self.sort)).show_rows(ui, 58.0, list.len().div_ceil(cols), |ui, rows| {
            for row in rows {
                let (q, _) = ui.allocate_exact_size(vec2(ui.available_width(), 58.0), Sense::hover());
                for (i, e) in list.iter().skip(row * cols).take(cols).enumerate() {
                    let b = Rect::from_min_size(q.min + vec2(i as f32 * (w + 7.0), 0.0), vec2(w, 58.0));
                    let resp = ui.interact(b, ui.scope_id().with(("espèce", e.number)), Sense::click());
                    ui.painter().rect_filled(b, 14.0, if resp.is_pointer_button_down_on() { look.raised } else if e.caught { mix(look.card, look.accent, 0.16) } else { look.card });
                    self.portrait(ui, Rect::from_min_size(b.min + vec2(4.0, 4.0), Vec2::splat(50.0)), v, images, e.number, !e.seen);
                    let p = ui.painter();
                    label(p, pos2(b.left() + 60.0, b.center().y - 9.0), Align2::LEFT_CENTER, &crate::lang::quote(&nice(&e.name)), bold(14.0), if e.seen { look.text } else { look.dim }, w - 66.0);
                    let state = if e.caught { "capturé" } else if e.seen { "vu" } else { "jamais vu" };
                    label(p, pos2(b.left() + 60.0, b.center().y + 10.0), Align2::LEFT_CENTER, &format!("{:03}  ·  {state}", e.number), body(12.0), look.dim, w - 86.0);
                    if e.caught {
                        ball(p, pos2(b.right() - 14.0, b.bottom() - 15.0), 7.5, &look, true);
                    }
                    if resp.clicked() {
                        self.open_sheet(v, e.number);
                    }
                }
            }
        });
    }

    fn sheet(&mut self, ui: &mut Ui, v: &View, s: &Status, images: &mut Images) {
        let look = v.look;
        let Some((n, x)) = self.sheet.take() else { return };
        let Some(e) = s.dex.get(n as usize - 1) else { return };
        let mut go = Some(n);
        scroll().id_salt(("fiche", n)).show(ui, |ui| {
            let (q, _) = ui.allocate_exact_size(vec2(ui.available_width(), 128.0), Sense::hover());
            let tint = x.types.first().map_or(look.accent, |t| rgb(t.color));
            ui.painter().rect_filled(q, 16.0, mix(look.card, tint, 0.2));
            self.portrait(ui, Rect::from_min_size(q.min + vec2(48.0, 8.0), Vec2::splat(112.0)), v, images, n, !e.seen);
            let p = ui.painter();
            let left = q.left() + 176.0;
            label(p, pos2(left, q.top() + 28.0), Align2::LEFT_CENTER, &crate::lang::quote(&nice(&e.name)), title(22.0), look.text, q.right() - left - 10.0);
            label(p, pos2(left, q.top() + 54.0), Align2::LEFT_CENTER, &format!("Numéro {n:03}"), body(14.0), look.dim, 140.0);
            let mut at = left;
            for t in &x.types {
                at += badge(p, pos2(at, q.top() + 70.0), t, 12.0) + 5.0;
            }
            ball(p, pos2(left + 8.0, q.top() + 110.0), 7.5, &look, e.caught);
            label(p, pos2(left + 22.0, q.top() + 110.0), Align2::LEFT_CENTER, if e.caught { "Capturé" } else if e.seen { "Vu, pas encore capturé" } else { "Jamais vu" }, bold(13.5), look.text, 220.0);
            // Retour à gauche, précédent et suivant à droite.
            for (ico, c, to) in [(icon::LEFT, pos2(q.left() + 24.0, q.top() + 24.0), None), (icon::LEFT, pos2(q.right() - 70.0, q.bottom() - 24.0), Some(n - 1)), (icon::RIGHT, pos2(q.right() - 24.0, q.bottom() - 24.0), Some(n + 1))] {
                if to.is_some_and(|t| t == 0 || t as usize > s.dex.len()) {
                    continue;
                }
                p.circle_filled(c, 18.0, look.panel.gamma_multiply(0.6));
                p.text(c, Align2::CENTER_CENTER, ico, icons(15.0), look.text);
                if ui.interact(Rect::from_center_size(c, vec2(46.0, 46.0)), ui.scope_id().with(("aller", to)), Sense::click()).clicked() {
                    go = to;
                }
            }
            let stored = std::mem::take(&mut self.stored);
            self.mine(ui, &look, s, &e.name, &stored);
            self.stored = stored;
            if !x.weak.is_empty() {
                head(ui, &look, "Craint");
                let (mut row, mut at) = (Rect::NOTHING, f32::MAX);
                for (t, k) in &x.weak {
                    if at + 100.0 > row.right() {
                        row = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::hover()).0;
                        at = row.left();
                    }
                    at += badge(ui.painter(), pos2(at, row.top() + 2.0), t, 12.0) + 4.0;
                    if *k > 8 {
                        at += label(ui.painter(), pos2(at, row.top() + 12.0), Align2::LEFT_CENTER, "×4", bold(13.0), WARN, 30.0) + 6.0;
                    }
                }
            }
            if x.from.is_some() || !x.evolves.is_empty() {
                head(ui, &look, "Évolution");
                for (to, how) in x.from.iter().map(|f| (*f, "forme précédente")).chain(x.evolves.iter().map(|e| (e.0, e.1.as_str()))) {
                    let Some(o) = s.dex.get(to as usize - 1) else { continue };
                    let (q, _) = ui.allocate_exact_size(vec2(ui.available_width(), 50.0), Sense::hover());
                    let resp = ui.interact(q, ui.scope_id().with(("évolution", to)), Sense::click());
                    ui.painter().rect_filled(q, 13.0, if resp.is_pointer_button_down_on() { look.raised } else { look.card });
                    self.portrait(ui, Rect::from_min_size(q.min + vec2(5.0, 3.0), Vec2::splat(44.0)), v, images, to, !o.seen);
                    label(ui.painter(), pos2(q.left() + 58.0, q.center().y - 9.0), Align2::LEFT_CENTER, &crate::lang::quote(&nice(&o.name)), bold(14.5), look.text, q.width() - 100.0);
                    label(ui.painter(), pos2(q.left() + 58.0, q.center().y + 10.0), Align2::LEFT_CENTER, how, body(12.5), look.dim, q.width() - 100.0);
                    ball(ui.painter(), q.right_center() - vec2(20.0, 0.0), 8.5, &look, o.caught);
                    if resp.clicked() {
                        go = Some(to);
                    }
                }
            }
            head(ui, &look, "Où le trouver");
            if x.places.is_empty() {
                note(ui, &look, "Pas dans la nature : évolution, échange, cadeau ou événement.");
            }
            for (place, w) in &x.places {
                let (q, _) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::hover());
                let p = ui.painter();
                p.rect_filled(q, 12.0, look.card);
                p.text(pos2(q.left() + 20.0, q.center().y), Align2::CENTER_CENTER, icon::PLACE, icons(17.0), look.accent);
                label(p, pos2(q.left() + 38.0, q.center().y - 9.0), Align2::LEFT_CENTER, &nice(place), bold(14.0), look.text, q.width() - 110.0);
                let when = if w.when.is_empty() { String::new() } else { format!("  ·  {}", w.when) };
                label(p, pos2(q.left() + 38.0, q.center().y + 10.0), Align2::LEFT_CENTER, &format!("{}{when}  ·  N. {} à {}", w.how, w.low, w.high), body(12.0), look.dim, q.width() - 100.0);
                label(p, q.right_center() - vec2(12.0, 0.0), Align2::RIGHT_CENTER, &format!("{} %", w.chance.min(100)), bold(15.0), look.text, 60.0);
            }
            head(ui, &look, "Statistiques de base de l'espèce");
            note(ui, &look, &format!("Les mêmes pour tous les {}. Les vraies valeurs d'un Pokémon dépendent en plus de son niveau, de ses IV, de ses EV et de sa nature : {}", nice(&e.name), if e.caught { "voyez « Les vôtres » en haut de cette fiche." } else { "elles s'afficheront ici une fois capturé." }));
            for (name, value) in &x.stats {
                let (q, _) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::hover());
                let p = ui.painter();
                label(p, q.left_center() + vec2(4.0, 0.0), Align2::LEFT_CENTER, name, body(13.0), look.dim, 80.0);
                label(p, pos2(q.left() + 116.0, q.center().y), Align2::RIGHT_CENTER, &value.to_string(), bold(13.5), look.text, 40.0);
                bar(p, Rect::from_min_max(pos2(q.left() + 126.0, q.center().y - 4.0), pos2(q.right() - 4.0, q.center().y + 4.0)), *value as f32 / 180.0, look.raised, tint);
            }
            if !x.lines.is_empty() {
                head(ui, &look, "À savoir");
                find::species_lines(ui, &look, &x.lines);
            }
            if !x.learns.is_empty() {
                head(ui, &look, "Attaques apprises");
                let w = (ui.available_width() - 7.0) / 2.0;
                for pair in x.learns.chunks(2) {
                    let (q, _) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::hover());
                    for (i, (l, name)) in pair.iter().enumerate() {
                        let b = Rect::from_min_size(q.min + vec2(i as f32 * (w + 7.0), 0.0), vec2(w, 32.0));
                        let p = ui.painter();
                        p.rect_filled(b, 11.0, look.card);
                        label(p, b.left_center() + vec2(12.0, 0.0), Align2::LEFT_CENTER, name, bold(13.5), look.text, w - 70.0);
                        label(p, b.right_center() - vec2(12.0, 0.0), Align2::RIGHT_CENTER, &format!("N. {l}"), body(12.5), look.dim, 50.0);
                    }
                }
            }
        });
        match go {
            Some(to) if to == n => self.sheet = Some((n, x)),
            Some(to) => self.open_sheet(v, to),
            None => {}
        }
    }

    /// Choix du repère à poser, en bas de la carte.
    fn palette(&mut self, ui: &mut Ui, r: Rect, look: &Look) {
        let q = Rect::from_min_max(pos2(r.left() + 8.0, r.bottom() - 62.0), pos2(r.right() - 64.0, r.bottom() - 8.0));
        ui.painter().rect_filled(q, 16.0, look.panel.gamma_multiply(0.94));
        // Le fond arrête le doigt : à côté d'un bouton, on ne pose rien.
        ui.interact(q, ui.scope_id().with("palette"), Sense::click());
        let w = q.width() / PINS.len() as f32;
        for (i, (ico, name, ink)) in PINS.iter().enumerate() {
            let c = Rect::from_min_size(pos2(q.left() + w * i as f32, q.top()), vec2(w, q.height()));
            if ui.interact(c, ui.scope_id().with(("repère", i)), Sense::click()).clicked() {
                self.pin = Some(i as u8);
            }
            let p = ui.painter();
            if self.pin == Some(i as u8) {
                p.rect_filled(c.shrink(3.0), 13.0, look.raised);
            }
            p.text(c.center() - vec2(0.0, 8.0), Align2::CENTER_CENTER, *ico, icons(20.0), *ink);
            label(p, c.center() + vec2(0.0, 14.0), Align2::CENTER_CENTER, name, bold(10.5), look.text, w - 4.0);
        }
        let g = ui.painter().say_line("Touchez la carte pour poser, un repère pour l'enlever", body(12.5), look.text);
        let b = Rect::from_center_size(pos2(r.center().x, q.top() - 18.0), g.size() + vec2(20.0, 8.0));
        ui.painter().rect_filled(b, 12.0, look.panel.gamma_multiply(0.86));
        ui.painter().galley(b.min + vec2(10.0, 4.0), g, look.text);
    }

    /// Lieux visités, en vignettes.
    fn visited(&mut self, ui: &mut Ui, r: Rect, v: &View, images: &mut Images, out: &mut Vec<Action>) {
        let look = v.look;
        let Some(list) = self.places.take() else { return };
        let (mut close, now) = (false, v.status.and_then(|s| s.map.as_ref()).map(|m| m.place));
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r.shrink(10.0)));
        scroll().show(&mut child, |ui| {
            close |= back(ui, &look, "Lieux visités");
            if list.is_empty() {
                note(ui, &look, "Les lieux que vous visitez apparaîtront ici.");
            }
            let cols = if ui.available_width() > 460.0 { 3 } else { 2 };
            let w = (ui.available_width() - 8.0 * (cols - 1) as f32) / cols as f32;
            for row in list.chunks(cols) {
                let (q, _) = ui.allocate_exact_size(vec2(ui.available_width(), w * 0.8), Sense::hover());
                for (i, (id, pic)) in row.iter().enumerate() {
                    let b = Rect::from_min_size(q.min + vec2(i as f32 * (w + 8.0), 0.0), vec2(w, w * 0.8 - 4.0));
                    let hit = ui.interact(b, ui.scope_id().with(("lieu", *id)), Sense::click()).clicked();
                    let t = images.get(ui.ctx(), &format!("lieu {id}"), self.opened, false, || (pic.width, pic.height, pic.rgba.clone()));
                    let p = ui.painter();
                    p.rect_filled(b, 14.0, look.card);
                    let room = Rect::from_min_max(b.min + vec2(6.0, 6.0), b.max - vec2(6.0, 28.0));
                    let s = t.resolution_vec2();
                    picture(p, &t, Rect::from_center_size(room.center(), s * (room.width() / s.x).min(room.height() / s.y)));
                    let pins = v.pins.iter().filter(|k| k.place == *id).count();
                    label(p, pos2(b.left() + 10.0, b.bottom() - 14.0), Align2::LEFT_CENTER, &format!("Lieu {id}"), bold(13.0), look.text, w * 0.6);
                    if pins > 0 {
                        label(p, pos2(b.right() - 10.0, b.bottom() - 14.0), Align2::RIGHT_CENTER, &match pins { 1 => "1 repère".into(), n => format!("{n} repères") }, body(12.0), look.dim, w * 0.4);
                    }
                    if now == Some(*id) {
                        p.rect_stroke(b, 14.0, Stroke::new(2.0, look.accent), StrokeKind::Inside);
                    }
                    if hit {
                        (self.center, self.zoom, self.shown, self.away, close) = (None, None, None, true, true);
                        out.push(Action::Look(Some(*id)));
                    }
                }
            }
        });
        if !close {
            self.places = Some(list);
        }
    }

    /// Ce que la vue suit : le joueur, ou à défaut la partie visible.
    fn aim(m: &Map, size: Vec2) -> Pos2 {
        if let Some(k) = m.marks.iter().find(|k| k.kind == MarkKind::Player) {
            return pos2(k.x, k.y);
        }
        m.view.map_or((size / 2.0).to_pos2(), |[x, y, w, h]| pos2(x + w / 2.0, y + h / 2.0))
    }
    /// La même chose, sans à-coups : le jeu ne donne que la case, une fois par pas.
    fn follow(&mut self, ui: &Ui, m: &Map, size: Vec2, smooth: bool) -> Pos2 {
        let (aim, clock) = (Self::aim(m, size), ui.input(|i| i.time));
        // Sur le terrain : l'image, elle, s'agrandit de tous les côtés.
        let real = (aim.to_vec2() * m.step + vec2(m.origin[0], m.origin[1])).to_pos2();
        let at = match self.glide {
            // Le jeu donne déjà la position exacte : rien à adoucir.
            _ if smooth => {
                // Si la vue change de cible, elle y glisse au lieu de sauter.
                if let Some((place, _, then)) = self.glide {
                    self.drift *= (-(clock - then).clamp(0.0, 0.1) as f32 * 8.0).exp();
                    let jump = real - self.last_aim;
                    if place != m.place || self.drift.length() < 0.5 {
                        self.drift = Vec2::ZERO;
                    }
                    if place == m.place && (20.0..400.0).contains(&jump.length()) {
                        self.drift -= jump / m.step;
                    }
                }
                self.last_aim = real;
                aim + self.drift
            }
            Some((place, from, then)) if place == m.place && (aim - from).length() < 72.0 => {
                let (way, dt) = (aim - from, (clock - then).clamp(0.0, 0.1) as f32);
                // Un pas dure seize images ; plus loin, on se rapproche plus vite.
                let walks = m.marks.iter().any(|k| k.kind == MarkKind::Player);
                // Un rien plus lent que le jeu, puis rattrapé : le point ne s'arrête pas entre deux pas.
                let speed = if walks { 58.0 + (way.length() - 16.0).max(0.0) * 7.0 } else { way.length() * 15.0 };
                let go = speed * dt;
                if way.length() <= go.max(0.05) { aim } else { from + way.normalized() * go }
            }
            _ => aim,
        };
        if self.glide.is_some_and(|g| g.1 != at) {
            self.strode = clock;
        }
        self.glide = Some((m.place, at, clock));
        // Entre deux points d'un même pas, l'écran garde la cadence du jeu.
        if at != aim || clock - self.strode < 0.15 {
            ui.ctx().request_repaint();
        }
        at
    }

    /// Choix entre le lieu et la région, centré sur ce point.
    fn scope(&mut self, ui: &mut Ui, at: Pos2, look: &Look) {
        let all = Rect::from_center_size(at, vec2(196.0, 38.0));
        ui.painter().rect_filled(all, 19.0, look.panel.gamma_multiply(0.92));
        for (i, (ico, name)) in [(icon::PLACE, "Lieu"), (icon::GLOBE, "Région")].into_iter().enumerate() {
            let q = Rect::from_min_size(all.min + vec2(i as f32 * 98.0, 0.0), vec2(98.0, 38.0));
            let on = self.region == (i == 1);
            if on {
                ui.painter().rect_filled(q.shrink(3.0), 16.0, look.accent);
            }
            let ink = if on { look.over(look.accent) } else { look.text };
            ui.painter().text(pos2(q.left() + 21.0, q.center().y), Align2::CENTER_CENTER, ico, icons(16.0), ink);
            ui.painter().write(pos2(q.left() + 34.0, q.center().y), Align2::LEFT_CENTER, name, bold(13.5), ink);
            if ui.interact(q, ui.scope_id().with(("étendue", i)), Sense::click()).clicked() {
                (self.region, self.spot) = (i == 1, None);
            }
        }
    }

    /// Toute la région, comme sur la Carte ou le Pokématos ; toucher un lieu donne son nom.
    fn world(&mut self, ui: &mut Ui, r: Rect, v: &View, w: &World, images: &mut Images) {
        let look = v.look;
        ui.painter().rect_filled(r, 16.0, look.card);
        let t = images.get(ui.ctx(), "région", w.key, true, || (w.image.width, w.image.height, w.image.rgba.clone()));
        let size = t.resolution_vec2();
        let zoom = (r.width() / size.x).min(r.height() / size.y);
        let whole = Rect::from_center_size(r.center(), size * zoom);
        picture_rounded(ui.painter(), &t, whole, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), 16);
        let at = |[x, y]: [f32; 2]| whole.min + vec2(x, y) * zoom;
        let resp = ui.interact(r, ui.scope_id().with("région"), Sense::click());
        if resp.clicked() && let Some(t) = resp.interact_pointer_pos() {
            let near = w.spots.iter().enumerate().map(|(i, s)| ((at(s.1) - t).length(), i)).min_by(|a, b| a.0.total_cmp(&b.0));
            self.spot = near.filter(|n| n.0 < 40.0).map(|n| n.1).filter(|i| self.spot != Some(*i));
        }
        let p = ui.painter_at(r);
        let beat = (ui.input(|i| i.time) * 2.4).sin() as f32 * 0.5 + 0.5;
        if let Some(c) = w.at.map(at) {
            p.circle_filled(c, 12.0 + 8.0 * beat, look.accent.gamma_multiply(0.5 * (1.0 - beat)));
            p.circle(c, 8.0, look.accent, Stroke::new(2.5, Color32::WHITE));
        }
        let chosen = self.spot.and_then(|i| w.spots.get(i));
        if let Some(s) = chosen {
            p.circle_stroke(at(s.1), 13.0, Stroke::new(5.0, Color32::from_black_alpha(150)));
            p.circle_stroke(at(s.1), 13.0, Stroke::new(2.5, Color32::WHITE));
        }
        let name = chosen.map_or(&w.here, |s| &s.0);
        if !name.is_empty() {
            let g = p.say_line(nice(name), bold(15.0), look.text);
            let b = Rect::from_min_size(pos2(r.left() + 10.0, r.bottom() - g.size().y - 22.0), g.size() + vec2(40.0, 12.0));
            p.rect_filled(b, 12.0, look.panel.gamma_multiply(0.92));
            p.text(pos2(b.left() + 16.0, b.center().y), Align2::CENTER_CENTER, icon::PLACE, icons(15.0), if chosen.is_some() { look.text } else { look.accent });
            p.galley(b.min + vec2(29.0, 6.0), g, look.text);
        }
    }

    // --- Équipe et combat ---

    fn team(&mut self, ui: &mut Ui, r: Rect, v: &View, images: &mut Images) {
        let look = v.look;
        let Some(s) = v.status else { return };
        let r = r.shrink(10.0);
        if let Some(m) = self.chosen.and_then(|i| s.team.get(i)) {
            let i = self.chosen.unwrap_or(0);
            let head = Rect::from_min_size(r.min, vec2(r.width(), 104.0));
            card(ui, Rect::from_min_max(head.min, head.max - vec2(52.0, 0.0)), &look, m, images, &format!("équipe {i}"), true);
            let x = Rect::from_center_size(head.right_center() - vec2(22.0, 0.0), vec2(44.0, 44.0));
            ui.painter().text(x.center(), Align2::CENTER_CENTER, icon::CROSS, icons(20.0), look.dim);
            if ui.interact(head, ui.scope_id().with("fermer"), Sense::click()).clicked() {
                self.chosen = None;
            }
            self.member(ui, Rect::from_min_max(pos2(r.left(), head.bottom() + 8.0), r.max), v, m);
            return;
        }
        if s.team.iter().any(|m| m.hero.is_some()) {
            return heroes(ui, r, &look, &s.team, images);
        }
        let two = r.width() > 380.0;
        let (cols, rows) = if r.width() > r.height() * 1.1 { (3, 2) } else if two { (2, 3) } else { (1, 6) };
        let (w, h) = ((r.width() - 8.0 * (cols - 1) as f32) / cols as f32, ((r.height() - 8.0 * (rows - 1) as f32) / rows as f32).min(if two { 230.0 } else { 90.0 }));
        for i in 0..6 {
            let b = Rect::from_min_size(r.min + vec2((i % cols) as f32 * (w + 8.0), (i / cols) as f32 * (h + 8.0)), vec2(w, h));
            match s.team.get(i) {
                Some(m) => {
                    card(ui, b, &look, m, images, &format!("équipe {i}"), !two);
                    if ui.interact(b, ui.scope_id().with(("équipe", i)), Sense::click()).clicked() {
                        self.chosen = Some(i);
                    }
                }
                None => { ui.painter().rect_stroke(b, 16.0, Stroke::new(1.5, look.card), StrokeKind::Inside); }
            }
        }
    }

    fn battle(&mut self, ui: &mut Ui, r: Rect, v: &View, images: &mut Images, held: &mut (u32, u32), out: &mut Vec<Action>) {
        let look = v.look;
        let Some(b) = v.status.and_then(|s| s.battle.as_ref()) else { return };
        let r = r.shrink(10.0);
        // Le jeu attend un remplaçant : la liste s'ouvre d'elle-même.
        if b.choose {
            self.over = Some(Over::Team);
        } else if !b.ready {
            self.over = None;
        }
        if let Some(over) = self.over {
            return self.over(ui, r, v, over, images, out);
        }
        let head = Rect::from_min_size(r.min, vec2(r.width(), (r.height() * 0.27).clamp(104.0, 170.0)));
        card(ui, head, &look, &b.enemy, images, "adversaire", true);
        if let Some(c) = b.catch.filter(|_| v.now.bool("second.hints")) {
            let q = Rect::from_min_size(head.right_bottom() - vec2(92.0, 36.0), vec2(82.0, 28.0));
            ui.painter().rect_filled(q, 14.0, look.panel.gamma_multiply(0.75));
            ball(ui.painter(), pos2(q.left() + 16.0, q.center().y), 7.5, &look, true);
            label(ui.painter(), pos2(q.left() + 30.0, q.center().y), Align2::LEFT_CENTER, &format!("{c} %"), bold(14.0), look.text, 50.0);
        }
        // Ce qui lui fait mal.
        let p = ui.painter().clone();
        let mut y = head.bottom() + 8.0;
        if v.now.bool("second.hints") && !b.enemy.weak.is_empty() {
            let mut x = r.left() + 2.0;
            x += label(&p, pos2(x, y + 11.0), Align2::LEFT_CENTER, "Craint", bold(13.0), look.dim, 80.0) + 8.0;
            for (t, q) in &b.enemy.weak {
                let guess = 26.0 + t.name.chars().count() as f32 * 8.5 + if *q > 8 { 20.0 } else { 0.0 };
                if x + guess > r.right() {
                    x = r.left() + 2.0;
                    y += 26.0;
                }
                x += badge(&p, pos2(x, y + 1.0), t, 11.5) + 4.0;
                if *q > 8 {
                    x += label(&p, pos2(x, y + 11.0), Align2::LEFT_CENTER, times(*q), bold(13.0), WARN, 30.0) + 6.0;
                }
            }
            y += 32.0;
        }
        // Le mien, en une ligne.
        let me = Rect::from_min_size(pos2(r.left(), y), vec2(r.width(), 48.0));
        p.rect_filled(me, 14.0, look.card);
        let k = b.mine.hp as f32 / b.mine.hp_max.max(1) as f32;
        label(&p, me.left_center() + vec2(14.0, 0.0), Align2::LEFT_CENTER, &format!("{}  N. {}", nice(&b.mine.name), b.mine.level), bold(15.0), look.text, me.width() * 0.45);
        bar(&p, Rect::from_min_max(pos2(me.left() + me.width() * 0.48, me.center().y - 4.0), pos2(me.right() - 82.0, me.center().y + 4.0)), k, look.raised, life(k));
        label(&p, me.right_center() - vec2(12.0, 0.0), Align2::RIGHT_CENTER, &format!("{} / {}", b.mine.hp, b.mine.hp_max), bold(13.5), look.text, 70.0);
        y = me.bottom() + 8.0;

        let bottom = r.bottom() - 56.0;
        let (w, h) = ((r.width() - 8.0) / 2.0, ((bottom - y - 8.0) / b.mine.moves.len().div_ceil(2).max(1) as f32).min(120.0));
        for (i, a) in b.mine.moves.iter().enumerate() {
            let q = Rect::from_min_size(pos2(r.left() + (i % 2) as f32 * (w + 8.0), y + (i / 2) as f32 * (h + 8.0)), vec2(w, h));
            attack(ui, q, &look, a, b.ready && a.pp > 0, v.now.bool("second.hints"));
            if b.ready && a.pp > 0 && ui.interact(q, ui.scope_id().with(("attaque", i)), Sense::click()).clicked() {
                out.push(Action::Order(Order::Attack(i)));
            }
        }
        let row = Rect::from_min_max(pos2(r.left(), r.bottom() - 48.0), r.max);
        let cell = |i: usize, n: usize| {
            let w = (row.width() + 8.0) / n as f32 - 8.0;
            Rect::from_min_size(row.min + vec2(i as f32 * (w + 8.0), 0.0), vec2(w, row.height()))
        };
        if !b.ready {
            // Pendant les textes, le combat se poursuit aussi du doigt.
            for (i, (ico, text, button)) in [(icon::RIGHT, "Continuer", Button::A), (icon::LEFT, "Retour", Button::B)].into_iter().enumerate() {
                if tile(ui, cell(i, 2), &look, Tile { icon: ico, text, on: i == 0, enabled: true, hold: true }).is_pointer_button_down_on() {
                    held.0 |= 1 << button as u32;
                }
            }
            return;
        }
        let n = if b.trainer { 3 } else { 4 };
        let t = |icon, text| Tile { icon, text, on: false, enabled: true, hold: false };
        if tile(ui, cell(0, n), &look, t(icon::TEAM, "Changer")).clicked() {
            if b.switches { self.over = Some(Over::Team) } else { out.push(Action::Order(Order::Switch(0))) }
        }
        if tile(ui, cell(1, n), &look, t(icon::BAG, "Objet")).clicked() {
            if b.items { self.over = Some(Over::Bag) } else { out.push(Action::Order(Order::Item(0))) }
        }
        if tile(ui, cell(2, n), &look, t(icon::INFO, "Infos")).clicked() {
            self.over = Some(Over::Info);
        }
        if !b.trainer && tile(ui, cell(3, n), &look, t(icon::RUN, "Fuir")).clicked() {
            out.push(Action::Order(Order::Run));
        }
    }

    /// Qui envoyer, ou quoi utiliser.
    fn over(&mut self, ui: &mut Ui, r: Rect, v: &View, over: Over, images: &mut Images, out: &mut Vec<Action>) {
        let look = v.look;
        let Some((s, b)) = v.status.and_then(|s| Some((s, s.battle.as_ref()?))) else { return };
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r).id_salt(("choix", over as u8)));
        let ui = &mut child;
        let name = match over { Over::Team if b.choose => "Qui envoyer ?", Over::Team => "Changer de Pokémon", Over::Bag => "Utiliser un objet", Over::Info => "Tout savoir" };
        if back(ui, &look, name) {
            self.over = None;
        }
        ui.add_space(4.0);
        if over == Over::Info {
            return self.briefing(ui, v, b);
        }
        let area = ui.available_rect_before_wrap();
        if over == Over::Team {
            let (w, h) = ((area.width() - 8.0) / 2.0, ((area.height() - 16.0) / 3.0).min(110.0));
            for (i, m) in s.team.iter().enumerate() {
                let q = Rect::from_min_size(area.min + vec2((i % 2) as f32 * (w + 8.0), (i / 2) as f32 * (h + 8.0)), vec2(w, h));
                card(ui, q, &look, m, images, &format!("équipe {i}"), true);
                let fights = !b.choose && m.name == b.mine.name && m.level == b.mine.level && m.hp == b.mine.hp;
                if fights || m.hp == 0 {
                    ui.painter().rect_filled(q, 16.0, look.panel.gamma_multiply(0.6));
                    if fights {
                        label(ui.painter(), q.right_bottom() - vec2(12.0, 14.0), Align2::RIGHT_CENTER, "au combat", bold(13.0), look.text, 100.0);
                    }
                } else if ui.interact(q, ui.scope_id().with(("envoyer", i)), Sense::click()).clicked() {
                    self.over = None;
                    out.push(Action::Order(Order::Switch(i)));
                }
            }
            return;
        }
        scroll().show(ui, |ui| {
            // Les capsules ne servent pas en combat.
            let list: Vec<_> = s.bag.iter().enumerate().filter(|(_, x)| !(x.0.starts_with("TM") || x.0.starts_with("HM"))).collect();
            if list.is_empty() {
                note(ui, &look, "Le sac est vide.");
            }
            for (i, (name, n)) in list {
                let (q, _) = ui.allocate_exact_size(vec2(ui.available_width(), 48.0), Sense::hover());
                let resp = ui.interact(q, ui.scope_id().with(("objet", i)), Sense::click());
                let p = ui.painter();
                p.rect_filled(q, 13.0, if resp.is_pointer_button_down_on() { look.raised } else { look.card });
                label(p, q.left_center() + vec2(16.0, 0.0), Align2::LEFT_CENTER, &crate::lang::quote(&nice(name)), bold(15.5), look.text, q.width() - 90.0);
                label(p, q.right_center() - vec2(16.0, 0.0), Align2::RIGHT_CENTER, &format!("×{n}"), bold(15.0), look.accent, 60.0);
                if resp.clicked() {
                    self.over = None;
                    out.push(Action::Order(Order::Item(i)));
                }
            }
        });
    }

    // --- Actions et image ---

    fn sure(&self, what: &str, clock: f64) -> bool {
        self.armed.0 == what && clock - self.armed.1 < 3.0
    }
    /// Vrai au second appui.
    fn confirm(&mut self, what: &'static str, clock: f64) -> bool {
        let yes = self.sure(what, clock);
        self.armed = if yes { ("", -9.0) } else { (what, clock) };
        yes
    }

    fn actions(&mut self, ui: &mut Ui, r: Rect, v: &View, out: &mut Vec<Action>) {
        let look = v.look;
        let r = r.shrink(10.0);
        let mut area = r;
        if self.act == Act::Home {
            // Les gestes de tous les instants, toujours visibles.
            let wide = r.width() > r.height() * 1.1;
            let (cols, box_) = if wide {
                (2, Rect::from_min_size(r.min, vec2(r.width() * 0.42, r.height())))
            } else {
                (3, Rect::from_min_size(r.min, vec2(r.width(), 148.0)))
            };
            let gap = 8.0;
            let rows = 6 / cols;
            let s = vec2((box_.width() + gap) / cols as f32 - gap, (box_.height() + gap) / rows as f32 - gap);
            for (i, (icon, text, on, enabled, hold, a)) in [
                (icon::BACK, "Reculer", false, v.now.bool("emu.rewind"), true, Action::Rewind),
                (icon::FAST, "Accélérer", v.fast, true, false, Action::Fast),
                (if v.paused { icon::PLAY } else { icon::PAUSE }, "Pause", v.paused, true, false, Action::Pause),
                (if v.muted { icon::MUTE } else { icon::SOUND }, "Son", v.muted, true, false, Action::Tune("audio.mute", Value::Bool(!v.muted))),
                (icon::CAMERA, "Capture", false, true, false, Action::Capture),
                (icon::GEAR, "Menu", false, true, false, Action::Menu),
            ].into_iter().enumerate() {
                let q = Rect::from_min_size(box_.min + vec2((i % cols) as f32 * (s.x + gap), (i / cols) as f32 * (s.y + gap)), s);
                let resp = tile(ui, q, &look, Tile { icon, text, on, enabled: enabled && v.game.is_some(), hold });
                if if hold { resp.is_pointer_button_down_on() } else { resp.clicked() } {
                    out.push(a);
                }
            }
            area = if wide { Rect::from_min_max(pos2(box_.right() + 12.0, r.top()), r.max) } else { Rect::from_min_max(pos2(r.left(), box_.bottom() + 12.0), r.max) };
        }
        let page = match self.act { Act::Home => 0, Act::Time => 1, Act::Speed => 2, Act::Cheats => 3, Act::Known(i) => 4 + i };
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(area).id_salt(("actions", page)));
        scroll().id_salt(("actions", page)).show(&mut child, |ui| match self.act {
            Act::Home => self.act_home(ui, v, out),
            Act::Time => self.act_time(ui, v, out),
            Act::Speed => self.act_speed(ui, v, out),
            Act::Cheats => self.act_cheats(ui, v, out),
            Act::Known(i) => self.act_known(ui, v, i, out),
        });
    }

    fn act_home(&mut self, ui: &mut Ui, v: &View, out: &mut Vec<Action>) {
        let look = v.look;
        let clock = ui.input(|i| i.time);
        let active = v.cheats.map_or(0, |c| c.active());
        let known: usize = v.cheats.map_or(0, |c| c.known.iter().map(|k| k.list.len()).sum());
        let cheats = match (active, known) { (0, 0) => String::new(), (0, n) => format!("{n} connus"), (1, _) => "1 actif".into(), (n, _) => format!("{n} actifs") };
        let back = if v.now.bool("emu.rewind") { reach(v.now).1.to_string() } else { "Coupé".into() };
        if v.now.bool("emu.clip") && entry(ui, &look, icon::PLAY, "Clip vidéo", "30 dernières secondes") { out.push(Action::Clip) }
        if entry(ui, &look, icon::STAR, "Carte souvenir", "À partager") { out.push(Action::Postcard) }
        if entry(ui, &look, icon::WAND, "Codes de triche", &cheats) { self.act = Act::Cheats }
        if entry(ui, &look, icon::BACK, "Retour en arrière", &back) { self.act = Act::Time }
        if entry(ui, &look, icon::FAST, "Vitesse", &format!("{} %", v.now.int("emu.speed"))) { self.act = Act::Speed }
        if entry(ui, &look, icon::SLIDERS, "Mes touches", &match v.keys.len() { 0 => "Aucune".into(), n => n.to_string() }) {
            (self.tab, self.editing) = (Tab::Home, true);
        }
        if let Some(d) = &v.disc && entry(ui, &look, icon::DISC, "Changer de disque", d) {
            out.push(Action::Disc);
        }
        for (key, ico, name, a) in [("redémarrer", icon::RESET, "Redémarrer le jeu", Action::Reset), ("accueil", icon::HOME, "Retour à l'accueil", Action::Home)] {
            let text = if self.sure(key, clock) { "Toucher encore pour confirmer" } else { name };
            if entry(ui, &look, ico, text, "") && self.confirm(key, clock) {
                out.push(a);
            }
        }
    }

    fn act_time(&mut self, ui: &mut Ui, v: &View, out: &mut Vec<Action>) {
        let look = v.look;
        if back(ui, &look, "Retour en arrière") { self.act = Act::Home }
        let on = v.now.bool("emu.rewind");
        if toggle(ui, &look, "remonter", icon::BACK, "Garder le passé en mémoire", on) {
            out.push(Action::Tune("emu.rewind", Value::Bool(!on)));
        }
        if !on {
            return note(ui, &look, "Activez-le pour pouvoir remonter le temps pendant le jeu.");
        }
        head(ui, &look, "Revenir d'un coup");
        // Seulement ce que la mémoire contient vraiment.
        const JUMPS: [(u32, &str); 7] = [(3, "3 s"), (5, "5 s"), (10, "10 s"), (20, "20 s"), (30, "30 s"), (60, "1 min"), (120, "2 min")];
        let there: Vec<_> = JUMPS.iter().filter(|j| j.0 as f64 <= v.behind).collect();
        if let Some(i) = chips(ui, &look, "sauts", &there.iter().map(|j| (j.1, false)).collect::<Vec<_>>()) {
            out.push(Action::Back(there[i].0));
        }
        let far = v.behind as u64;
        note(ui, &look, &if far < 60 { format!("En mémoire en ce moment : {far} s") } else { format!("En mémoire en ce moment : {} min {:02} s", far / 60, far % 60) });
        head(ui, &look, "Jusqu'où remonter");
        let now = reach(v.now).0;
        if let Some(i) = chips(ui, &look, "portée", &REACH.each_ref().map(|x| (x.1, x.0 == now))) {
            out.push(Action::Tune("emu.rewind_step", Value::Int(REACH[i].0)));
        }
        note(ui, &look, "Pour remonter loin, le retour avance par plus grands pas. Tenez le bouton « Reculer ».");
        head(ui, &look, "Mémoire utilisée");
        const ROOM: [(i64, &str); 4] = [(64, "64 Mo"), (128, "128 Mo"), (256, "256 Mo"), (512, "512 Mo")];
        if let Some(i) = chips(ui, &look, "mémoire", &ROOM.map(|x| (x.1, x.0 == v.now.int("emu.rewind_mb")))) {
            out.push(Action::Tune("emu.rewind_mb", Value::Int(ROOM[i].0)));
        }
    }

    fn act_speed(&mut self, ui: &mut Ui, v: &View, out: &mut Vec<Action>) {
        let look = v.look;
        if back(ui, &look, "Vitesse") { self.act = Act::Home }
        head(ui, &look, "Vitesse du jeu");
        const PACE: [(i64, &str); 6] = [(50, "Ralenti"), (75, "75 %"), (100, "Normale"), (125, "125 %"), (150, "150 %"), (200, "Double")];
        if let Some(i) = chips(ui, &look, "allure", &PACE.map(|x| (x.1, x.0 == v.now.int("emu.speed")))) {
            out.push(Action::Tune("emu.speed", Value::Int(PACE[i].0)));
        }
        head(ui, &look, "Bouton « Accélérer »");
        const FAST: [(i64, &str); 5] = [(2, "×2"), (3, "×3"), (4, "×4"), (8, "×8"), (16, "×16")];
        if let Some(i) = chips(ui, &look, "rapide", &FAST.map(|x| (x.1, x.0 == v.now.int("emu.fast_speed")))) {
            out.push(Action::Tune("emu.fast_speed", Value::Int(FAST[i].0)));
        }
        head(ui, &look, "Boutons plus réactifs");
        const AHEAD: [(i64, &str); 3] = [(0, "Normale"), (1, "Rapide"), (2, "Très rapide")];
        if let Some(i) = chips(ui, &look, "réactivité", &AHEAD.map(|x| (x.1, x.0 == v.now.int("emu.run_ahead")))) {
            out.push(Action::Tune("emu.run_ahead", Value::Int(AHEAD[i].0)));
        }
        note(ui, &look, "Demande plus de puissance. Si l'image saute, revenez à « Normal ».");
    }

    fn act_cheats(&mut self, ui: &mut Ui, v: &View, out: &mut Vec<Action>) {
        use crate::cheats::Do;
        let look = v.look;
        if back(ui, &look, "Codes de triche") { self.act = Act::Home }
        let Some(c) = v.cheats else { return };
        if !c.boosts.is_empty() {
            head(ui, &look, "Illimité");
            for b in &c.boosts {
                if toggle(ui, &look, b.name, fact_icon(b.icon), b.name, c.boosted(b)) {
                    out.push(Action::Cheat(Do::Known(b.at.0, b.at.1)));
                }
            }
        }
        if !c.list.is_empty() {
            head(ui, &look, "Mes codes");
            for (i, x) in c.list.iter().enumerate() {
                if ui.push_id(("mien", i), |ui| toggle(ui, &look, &x.name, icon::WAND, &x.name, x.on)).inner {
                    out.push(Action::Cheat(Do::Switch(i)));
                }
            }
            if c.active() > 0 && choice(ui, &look, icon::CROSS, "Tout couper", "", false) {
                out.push(Action::Cheat(Do::AllOff));
            }
        }
        head(ui, &look, "Codes connus pour ce jeu");
        for (i, k) in c.known.iter().enumerate() {
            if entry(ui, &look, icon::LIST, &k.title, &k.list.len().to_string()) {
                (self.act, self.sort_codes) = (Act::Known(i), 0);
            }
        }
        if c.known.is_empty() {
            note(ui, &look, "Aucun code connu pour ce jeu.");
        } else {
            note(ui, &look, "Prenez la version de votre jeu : un code prévu pour une autre région peut ne rien faire, ou bloquer la partie.");
        }
        if choice(ui, &look, icon::PLUS, "Écrire un code…", "Game Genie, Action Replay ou GameShark", false) {
            out.push(Action::AskText(super::TextFor::Cheat, String::new()));
        }
    }

    fn act_known(&mut self, ui: &mut Ui, v: &View, i: usize, out: &mut Vec<Action>) {
        let look = v.look;
        let Some((c, k)) = v.cheats.and_then(|c| Some((c, c.known.get(i)?))) else { return self.act = Act::Cheats };
        if back(ui, &look, &k.title) { self.act = Act::Cheats }
        // Les codes sont écrits en anglais : on les trie par sujet.
        const SORTS: [(&str, &[&str]); 8] = [
            ("Tous", &[]), ("Vies", &["live", "life", "lives"]), ("Énergie", &["energy", "health", "hp", "heart", "invinc", "invulner", "damage"]),
            ("Argent", &["money", "gold", "coin", "ring", "rupee", "cash", "gil"]), ("Armes", &["weapon", "ammo", "bomb", "missile", "sword", "gun", "shot", "beam"]),
            ("Objets", &["item", "key", "have", "ball", "potion"]), ("Temps", &["time", "timer"]), ("Niveaux", &["level", "stage", "world", "exp"]),
        ];
        let has = |s: usize, n: &str| { let n = n.to_lowercase(); SORTS[s].1.is_empty() || SORTS[s].1.iter().any(|w| n.contains(w)) };
        let sorts: Vec<usize> = (0..SORTS.len()).filter(|s| k.list.iter().any(|x| has(*s, &x.0))).collect();
        if sorts.len() > 2 && let Some(n) = chips(ui, &look, "sujets", &sorts.iter().map(|s| (SORTS[*s].0, *s == self.sort_codes)).collect::<Vec<_>>()) {
            self.sort_codes = sorts[n];
        }
        for (j, x) in k.list.iter().enumerate().filter(|(_, x)| has(self.sort_codes, &x.0)) {
            if ui.push_id(j, |ui| toggle(ui, &look, &x.0, icon::WAND, &x.0, c.uses(&x.0, &x.1))).inner {
                out.push(Action::Cheat(crate::cheats::Do::Known(i, j)));
            }
        }
    }

    // --- Parties gardées ---

    /// Les dix emplacements du joueur, puis ce qui se garde tout seul.
    fn moments(&mut self, ui: &mut Ui, r: Rect, v: &View, images: &mut Images, out: &mut Vec<Action>) {
        let look = v.look;
        let clock = ui.input(|i| i.time);
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r.shrink(10.0)).id_salt("moments"));
        scroll().id_salt("moments").show(&mut child, |ui| {
            // Le journal n'a de sens que si le compagnon lit ce jeu.
            let story = v.journal.map(|j| &j.story);
            if story.is_some_and(|s| !s.events.is_empty()) || v.status.is_some_and(|s| !s.team.is_empty() || !s.stock.is_empty()) {
                if let Some(i) = chips(ui, &look, "moments ou journal", &[("Sauvegardes", !self.tale), ("Journal d'aventure", self.tale)]) { self.tale = i == 1 }
                if let Some(s) = story.filter(|_| self.tale) { return self.story(ui, &look, s, out) }
            }
            head(ui, &look, "Mes sauvegardes");
            let w = (ui.available_width() + 8.0) / 5.0 - 8.0;
            let h = w * 0.72;
            for (row, part) in v.slots.chunks(5).enumerate() {
                let (q, _) = ui.allocate_exact_size(vec2(ui.available_width(), h + 8.0), Sense::hover());
                for (i, s) in part.iter().enumerate() {
                    let n = row * 5 + i;
                    let b = Rect::from_min_size(q.min + vec2(i as f32 * (w + 8.0), 0.0), vec2(w, h));
                    let resp = ui.interact(b, ui.scope_id().with(("emplacement", n)), Sense::click());
                    let p = ui.painter();
                    p.rect_filled(b, 13.0, look.card);
                    let on = n as u32 == v.slot;
                    if let Some(s) = s {
                        if let Some(pic) = &s.picture {
                            let t = images.get(ui.ctx(), &format!("état {n}"), s.stamp(), false, || (pic.width, pic.height, pic.rgba.clone()));
                            picture_rounded(p, &t, b, cover(t.resolution_vec2(), b.size()), 13);
                        }
                        let foot = Rect::from_min_max(pos2(b.left(), b.bottom() - 19.0), b.max);
                        p.rect_filled(foot, CornerRadius { sw: 13, se: 13, ..Default::default() }, look.panel.gamma_multiply(0.84));
                        label(p, foot.center(), Align2::CENTER_CENTER, &ago(s.age()), bold(11.0), look.text, w - 8.0);
                    } else {
                        p.text(b.center(), Align2::CENTER_CENTER, n + 1, bold(20.0), if on { look.text } else { look.dim });
                    }
                    if on {
                        p.rect_stroke(b, 13.0, Stroke::new(3.0, look.accent), StrokeKind::Inside);
                    }
                    if resp.clicked() && !on {
                        self.armed.1 = -9.0;
                        out.push(Action::Slot(n as u32));
                    }
                }
            }
            // Ce qu'on fait de l'emplacement choisi.
            let used = v.slots.get(v.slot as usize).is_some_and(|s| s.is_some());
            let (q, _) = ui.allocate_exact_size(vec2(ui.available_width(), 56.0), Sense::hover());
            let w = (q.width() + 8.0) / 3.0 - 8.0;
            for (i, (key, ico, text, ask, enabled, a)) in [
                ("garder", icon::SAVE, "Sauvegarder", if used { "Remplacer ?" } else { "" }, true, Action::Save(v.slot)),
                ("charger", icon::LOAD, "Charger", "", used, Action::Load(v.slot)),
                ("effacer", icon::TRASH, "Effacer", "Effacer ?", used, Action::Erase(v.slot)),
            ].into_iter().enumerate() {
                let sure = !ask.is_empty() && self.sure(key, clock);
                let b = Rect::from_min_size(q.min + vec2(i as f32 * (w + 8.0), 2.0), vec2(w, 46.0));
                if tile(ui, b, &look, Tile { icon: ico, text: if sure { ask } else { text }, on: sure || (i == 0 && !used) || (i == 1 && used), enabled, hold: false }).clicked()
                    && (ask.is_empty() || self.confirm(key, clock)) {
                    out.push(a);
                }
            }
            if v.undo && choice(ui, &look, icon::BACK, "Annuler le chargement", "Revient où vous étiez juste avant", false) {
                out.push(Action::UndoLoad);
            }
            let spare = v.backups.into_iter().flatten().zip(["Sauvegarde de secours", "Secours de la partie précédente", "Secours de la partie d'avant"]).enumerate();
            for (i, (b, name)) in spare.filter_map(|(i, (b, n))| Some((i, (b.as_ref()?, n)))) {
                if choice(ui, &look, icon::CLOCK, name, &ago(b.age()), false) {
                    out.push(Action::LoadBackup(i));
                }
            }
            head(ui, &look, "Gardés tout seuls");
            if !v.now.bool("emu.moments") {
                if choice(ui, &look, icon::CLOCK, "Activer les moments automatiques", "Un point de retour à chaque nouveau lieu", false) {
                    out.push(Action::Tune("emu.moments", Value::Bool(true)));
                }
                return;
            }
            note(ui, &look, if v.moments.is_empty() { "Des points de retour se gardent ici pendant que vous jouez, à chaque nouveau lieu et toutes les deux minutes." } else { "Touchez une image pour y revenir." });
            let cols = if ui.available_width() > 460.0 { 3 } else { 2 };
            for row in v.moments.iter().rev().collect::<Vec<_>>().chunks(cols) {
                moment_row(ui, v, images, out, row, cols);
            }
        });
    }

    fn look(&mut self, ui: &mut Ui, r: Rect, v: &View, out: &mut Vec<Action>) {
        let look = v.look;
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r.shrink(10.0)).id_salt(("image", self.pic as u8, self.family, &self.folder)));
        // Chaque sous-menu a son propre défilement.
        scroll().id_salt(("image", self.pic as u8, self.family, &self.folder)).show(&mut child, |ui| match self.pic {
            Pic::Home => self.look_home(ui, v, out),
            Pic::Style => {
                if back(ui, &look, "Style de l'image") {
                    self.pic = Pic::Home;
                }
                let style = presets::style_now(v.now).map(|s| s.1);
                for (_, name, under, keys) in presets::STYLES {
                    if choice(ui, &look, icon::WAND, name, under, style == Some(*name)) {
                        out.extend(keys.iter().map(|(k, x)| Action::Tune(k, presets::style_value(x))));
                    }
                }
            }
            Pic::Library => self.look_library(ui, v, out),
            Pic::Frame => {
                if back(ui, &look, "Bordure") {
                    self.pic = Pic::Home;
                }
                for key in ["bezel.mode", "bezel.style", "bezel.shell", "bezel.version"] {
                    let Some(d) = crate::options::OPTIONS.iter().find(|d| d.key == key) else { continue };
                    let emu_core::Kind::Choice(list) = d.kind else { continue };
                    if key != "bezel.mode" {
                        if !super::plan::useful(key, v.now) || !super::plan::fits(key, super::aim(crate::game::systems().find(|s| s.info.id == v.system).map(|s| s.info), None)) {
                            continue;
                        }
                        head(ui, &look, super::words::name(d));
                    }
                    if let Some(i) = chips(ui, &look, key, &list.iter().map(|c| (c.1, v.now.text(key) == c.0)).collect::<Vec<_>>()) {
                        out.push(Action::Tune(d.key, Value::Text(list[i].0.into())));
                    }
                }
            }
            Pic::Shader => self.look_shader(ui, v, out),
        });
    }

    fn look_home(&mut self, ui: &mut Ui, v: &View, out: &mut Vec<Action>) {
        let look = v.look;
        let slide = |ui: &mut Ui, ico: &str, key: &'static str, min: i64, max: i64, out: &mut Vec<Action>| {
            let (q, _) = ui.allocate_exact_size(vec2(ui.available_width(), 46.0), Sense::hover());
            let x = v.now.int(key);
            let p = ui.painter();
            p.rect_filled(q, 14.0, look.card);
            p.text(pos2(q.left() + 26.0, q.center().y), Align2::CENTER_CENTER, ico, icons(20.0), look.accent);
            let t = Rect::from_min_max(pos2(q.left() + 56.0, q.center().y - 3.0), pos2(q.right() - 62.0, q.center().y + 3.0));
            let resp = ui.interact(t.expand2(vec2(12.0, 20.0)), ui.scope_id().with(key), Sense::click_and_drag());
            let k = (x - min) as f32 / (max - min) as f32;
            bar(p, t, k, look.raised, look.accent);
            p.circle_filled(pos2(t.left() + t.width() * k.clamp(0.0, 1.0), t.center().y), 9.0, Color32::WHITE);
            label(p, q.right_center() - vec2(12.0, 0.0), Align2::RIGHT_CENTER, &format!("{x} %"), bold(13.5), look.text, 54.0);
            if let Some(at) = slid(ui, &resp) {
                let f = ((at.x - t.left()) / t.width()).clamp(0.0, 1.0);
                let to = min + (f * (max - min) as f32).round() as i64;
                if to != x {
                    out.push(Action::Tune(key, Value::Int(to)));
                }
            }
        };
        slide(ui, icon::SOUND, "audio.volume", 0, 200, out);
        slide(ui, icon::SUN, "video.brightness", 40, 200, out);
        ui.add_space(6.0);
        let shader = if v.now.bool("shader.enabled") && !v.now.text("shader.preset").is_empty() { presets::name(v.now.text("shader.preset")) } else { "Aucun" };
        let frame = crate::options::OPTIONS.iter().find(|d| d.key == "bezel.mode").and_then(|d| match d.kind {
            emu_core::Kind::Choice(l) => l.iter().find(|c| c.0 == v.now.text("bezel.mode")).map(|c| c.1),
            _ => None,
        });
        for (ico, name, now, to) in [
            (icon::WAND, "Style de l'image", presets::style_now(v.now).map_or("À ma façon", |s| s.1), Pic::Style),
            (icon::BRUSH, "Effet d'écran", shader, Pic::Shader),
            (icon::FRAME, "Bordure", frame.unwrap_or(""), Pic::Frame),
        ] {
            let (q, _) = ui.allocate_exact_size(vec2(ui.available_width(), 58.0), Sense::hover());
            let resp = ui.interact(q, ui.scope_id().with(name), Sense::click());
            let p = ui.painter();
            p.rect_filled(q, 15.0, if resp.is_pointer_button_down_on() { look.raised } else { look.card });
            p.text(pos2(q.left() + 28.0, q.center().y), Align2::CENTER_CENTER, ico, icons(22.0), look.accent);
            label(p, pos2(q.left() + 56.0, q.center().y), Align2::LEFT_CENTER, name, bold(16.0), look.text, q.width() * 0.5);
            label(p, pos2(q.right() - 36.0, q.center().y), Align2::RIGHT_CENTER, now, body(14.0), look.dim, q.width() * 0.42);
            p.text(pos2(q.right() - 20.0, q.center().y), Align2::CENTER_CENTER, icon::RIGHT, icons(15.0), look.dim);
            if resp.clicked() {
                self.pic = to;
            }
        }
        if v.status.is_some_and(|s| s.wide) && let Some((d, list)) = crate::game::systems().flat_map(|s| s.info.settings).find(|d| d.key == if v.system == "gba" { "gba.wide" } else { "gb.wide" }).and_then(|d| match d.kind { emu_core::Kind::Choice(l) => Some((d, l)), _ => None }) {
            head(ui, &look, super::words::name(d));
            if let Some(i) = chips(ui, &look, d.key, &list.iter().map(|c| (c.1, v.now.text(d.key) == c.0)).collect::<Vec<_>>()) {
                out.push(Action::Tune(d.key, Value::Text(list[i].0.into())));
            }
        }
        if let Some(s) = crate::game::systems().find(|s| s.info.id == v.system) {
            note(ui, &look, &format!("Vaut pour tous les jeux {}. Pour un seul jeu, ou pour plus de choix : Menu, puis Image.", s.info.name));
        }
    }

    fn look_shader(&mut self, ui: &mut Ui, v: &View, out: &mut Vec<Action>) {
        let look = v.look;
        const LOVED: usize = usize::MAX;
        if back(ui, &look, "Effet d'écran") {
            self.pic = Pic::Home;
        }
        // D'abord l'écran d'époque de cette console.
        let family = self.family.unwrap_or_else(|| presets::family_of(v.system).unwrap_or(0));
        let group = presets::FAMILIES.get(family).map(|f| f.group);
        let mut top: Vec<_> = presets::GROUPS.iter().map(|g| (g.0, group == Some(g.0))).collect();
        top.extend([("Favoris", family == LOVED), ("Tous", false)]);
        if let Some(i) = chips(ui, &look, "groupe", &top) {
            if i == top.len() - 1 {
                (self.pic, self.folder) = (Pic::Library, String::new());
                return;
            }
            let own = presets::family_of(v.system).filter(|f| presets::GROUPS.get(i).is_some_and(|g| g.0 == presets::FAMILIES[*f].group));
            self.family = Some(presets::GROUPS.get(i).map_or(LOVED, |g| own.or_else(|| presets::FAMILIES.iter().position(|f| f.group == g.0)).unwrap_or(0)));
        }
        if let Some(g) = group {
            let list: Vec<_> = presets::FAMILIES.iter().enumerate().filter(|(_, f)| f.group == g).collect();
            if list.len() > 1 && let Some(i) = chips(ui, &look, "famille", &list.iter().map(|(i, f)| (f.name, *i == family)).collect::<Vec<_>>()) {
                self.family = Some(list[i].0);
            }
        }
        ui.add_space(4.0);
        let now = if v.now.bool("shader.enabled") { v.now.text("shader.preset") } else { "" };
        if choice(ui, &look, icon::CROSS, "Aucun shader", "", now.is_empty()) {
            out.push(Action::Tune("shader.enabled", Value::Bool(false)));
        }
        let list: Vec<(&str, &str, &str)> = if family == LOVED {
            v.favorites.iter().map(|f| (f.as_str(), presets::name(f), "")).collect()
        } else {
            v.presets.picks(family).copied().collect()
        };
        if list.is_empty() {
            note(ui, &look, if family == LOVED { "Touchez l'étoile d'un shader pour le garder ici." } else { "Ces shaders ne sont pas installés." });
        }
        let mut shown: Vec<&str> = list.iter().map(|x| x.0).collect();
        let usual = presets::usual(v.system);
        for (path, name, under) in list {
            let best = format!("Conseillé pour cette console · {under}");
            shade(ui, v, path, name, if usual == Some(path) { &best } else { under }, out);
        }
        // Le reste de la même sorte d'écran, sans avoir à changer d'onglet.
        if let Some(g) = group {
            for (i, f) in presets::FAMILIES.iter().enumerate().filter(|(i, f)| f.group == g && *i != family) {
                // Un même shader peut convenir à plusieurs consoles : on ne le montre qu'une fois.
                let more: Vec<_> = v.presets.picks(i).copied().filter(|x| !shown.contains(&x.0)).collect();
                shown.extend(more.iter().map(|x| x.0));
                if !more.is_empty() {
                    head(ui, &look, f.name);
                }
                more.iter().for_each(|(path, name, under)| shade(ui, v, path, name, under, out));
            }
        }
    }

    /// Tous les shaders installés, rangés comme sur le disque.
    fn look_library(&mut self, ui: &mut Ui, v: &View, out: &mut Vec<Action>) {
        let look = v.look;
        let title = match self.folder.trim_end_matches('/') { "" => "Toute la bibliothèque".into(), f => f.replace('/', " › ").replace(['_', '-'], " ") };
        if back(ui, &look, &title) {
            match self.folder.trim_end_matches('/').rfind('/') {
                Some(i) => self.folder.truncate(i + 1),
                None if self.folder.is_empty() => self.pic = Pic::Shader,
                None => self.folder.clear(),
            }
            return;
        }
        let (dirs, files) = v.presets.inside(&self.folder);
        let mut to = None;
        for (d, n) in dirs {
            let name = d.replace(['_', '-'], " ");
            if entry(ui, &look, icon::FOLDER, &name, &n.to_string()) {
                to = Some(format!("{}{d}/", self.folder));
            }
        }
        for f in files {
            shade(ui, v, &format!("{}{f}", self.folder), f.trim_end_matches(".slangp"), "", out);
        }
        if let Some(d) = to {
            self.folder = d;
        }
    }
}

/// Un shader à choisir ; son étoile le garde en favori.
fn shade(ui: &mut Ui, v: &View, path: &str, name: &str, under: &str, out: &mut Vec<Action>) {
    let look = v.look;
    let (q, _) = ui.allocate_exact_size(vec2(ui.available_width(), if under.is_empty() { 46.0 } else { 54.0 }), Sense::hover());
    if !ui.is_rect_visible(q) {
        return;
    }
    let on = v.now.bool("shader.enabled") && v.now.text("shader.preset") == path;
    let resp = ui.interact(q, ui.scope_id().with(("shader", path)), Sense::click());
    let star = Rect::from_min_max(pos2(q.right() - 52.0, q.top()), q.max);
    let liked = ui.interact(star, ui.scope_id().with(("étoile", path)), Sense::click());
    let p = ui.painter();
    p.rect_filled(q, 14.0, if on { mix(look.card, look.accent, 0.30) } else if resp.is_pointer_button_down_on() { look.raised } else { look.card });
    if on {
        p.rect_stroke(q, 14.0, Stroke::new(2.0, look.accent), StrokeKind::Inside);
    }
    p.text(pos2(q.left() + 26.0, q.center().y), Align2::CENTER_CENTER, if on { icon::CHECK } else { icon::BRUSH }, icons(19.0), look.accent);
    let up = if under.is_empty() { 0.0 } else { 9.0 };
    label(p, pos2(q.left() + 50.0, q.center().y - up), Align2::LEFT_CENTER, name, bold(15.0), look.text, q.width() - 106.0);
    if !under.is_empty() {
        label(p, pos2(q.left() + 50.0, q.center().y + 11.0), Align2::LEFT_CENTER, under, body(12.5), look.dim, q.width() - 106.0);
    }
    p.text(star.center(), Align2::CENTER_CENTER, icon::STAR, icons(19.0), if v.favorites.iter().any(|f| f == path) { WARN } else { mix(look.card, look.dim, 0.45) });
    if liked.clicked() {
        out.push(Action::Favorite(path.into()));
    } else if resp.clicked() {
        out.push(Action::Tune("shader.enabled", Value::Bool(true)));
        out.push(Action::Tune("shader.preset", Value::Text(path.into())));
    }
}

/// Portée du retour en arrière : images entre deux points gardés.
const REACH: [(i64, &str); 4] = [(1, "Court et précis"), (3, "Normal"), (8, "Long"), (20, "Très long")];
fn reach(s: &Settings) -> &'static (i64, &'static str) {
    let n = s.int("emu.rewind_step");
    REACH.iter().min_by_key(|x| (x.0 - n).abs()).unwrap_or(&REACH[1])
}

/// Ligne qui ouvre un sous-menu.
fn entry(ui: &mut Ui, look: &Look, ico: &str, name: &str, now: &str) -> bool {
    let (q, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 50.0), Sense::click());
    if !ui.is_rect_visible(q) {
        return false;
    }
    let p = ui.painter();
    p.rect_filled(q, 14.0, if resp.is_pointer_button_down_on() { look.raised } else { look.card });
    p.text(pos2(q.left() + 26.0, q.center().y), Align2::CENTER_CENTER, ico, icons(20.0), look.accent);
    let g = p.say_line(now, body(13.5), look.dim);
    let side = g.size().x.min(q.width() * 0.4);
    label(p, pos2(q.left() + 52.0, q.center().y), Align2::LEFT_CENTER, name, bold(15.0), look.text, q.width() - 96.0 - side);
    label(p, pos2(q.right() - 34.0, q.center().y), Align2::RIGHT_CENTER, now, body(13.5), look.dim, q.width() * 0.4);
    p.text(pos2(q.right() - 19.0, q.center().y), Align2::CENTER_CENTER, icon::RIGHT, icons(14.0), look.dim);
    resp.clicked()
}

/// Ligne avec un interrupteur.
fn toggle(ui: &mut Ui, look: &Look, id: &str, ico: &str, name: &str, on: bool) -> bool {
    let (q, _) = ui.allocate_exact_size(vec2(ui.available_width(), 46.0), Sense::hover());
    if !ui.is_rect_visible(q) {
        return false;
    }
    let resp = ui.interact(q, ui.scope_id().with(("interrupteur", id)), Sense::click());
    let slide = ui.ctx().animate_bool_with_time(resp.id, on, 0.12);
    let p = ui.painter();
    p.rect_filled(q, 14.0, mix(look.card, look.accent, 0.25 * slide));
    p.text(pos2(q.left() + 26.0, q.center().y), Align2::CENTER_CENTER, ico, icons(18.0), look.accent);
    label(p, pos2(q.left() + 52.0, q.center().y), Align2::LEFT_CENTER, name, bold(14.5), look.text, q.width() - 116.0);
    let s = Rect::from_center_size(pos2(q.right() - 32.0, q.center().y), vec2(38.0, 21.0));
    p.rect_filled(s, 10.5, mix(look.raised, look.accent, slide));
    p.circle_filled(pos2(s.left() + 10.5 + 17.0 * slide, s.center().y), 8.0, Color32::WHITE);
    resp.clicked()
}

pub fn head(ui: &mut Ui, look: &Look, text: &str) {
    let (q, _) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::hover());
    label(ui.painter(), q.left_bottom() + vec2(4.0, -4.0), Align2::LEFT_BOTTOM, text, title(16.0), look.text, q.width());
}
fn note(ui: &mut Ui, look: &Look, text: &str) {
    let g = ui.painter().say(text, body(14.0), look.dim, ui.available_width() - 12.0);
    let (q, _) = ui.allocate_exact_size(vec2(ui.available_width(), g.size().y + 16.0), Sense::hover());
    ui.painter().galley(q.min + vec2(6.0, 8.0), g, look.dim);
}

/// Titre d'un sous-menu ; toucher la ligne revient en arrière.
fn back(ui: &mut Ui, look: &Look, text: &str) -> bool {
    let (q, _) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::hover());
    let resp = ui.interact(q, ui.scope_id().with("retour"), Sense::click());
    let p = ui.painter();
    p.circle_filled(pos2(q.left() + 20.0, q.center().y), 18.0, if resp.is_pointer_button_down_on() { look.raised } else { look.card });
    p.text(pos2(q.left() + 19.0, q.center().y), Align2::CENTER_CENTER, icon::LEFT, icons(16.0), look.accent);
    label(p, pos2(q.left() + 48.0, q.center().y), Align2::LEFT_CENTER, text, title(18.0), look.text, q.width() - 60.0);
    resp.clicked()
}

/// Ligne à choisir, avec une description.
fn choice(ui: &mut Ui, look: &Look, ico: &str, name: &str, under: &str, on: bool) -> bool {
    let (q, _) = ui.allocate_exact_size(vec2(ui.available_width(), if under.is_empty() { 46.0 } else { 54.0 }), Sense::hover());
    let resp = ui.interact(q, ui.scope_id().with(("choix", name)), Sense::click());
    let p = ui.painter();
    let fill = if on { mix(look.card, look.accent, 0.30) } else if resp.is_pointer_button_down_on() { look.raised } else { look.card };
    p.rect_filled(q, 14.0, fill);
    if on {
        p.rect_stroke(q, 14.0, Stroke::new(2.0, look.accent), StrokeKind::Inside);
        p.text(pos2(q.right() - 24.0, q.center().y), Align2::CENTER_CENTER, icon::CHECK, icons(18.0), look.accent);
    }
    p.text(pos2(q.left() + 26.0, q.center().y), Align2::CENTER_CENTER, ico, icons(19.0), look.accent);
    let up = if under.is_empty() { 0.0 } else { 9.0 };
    label(p, pos2(q.left() + 50.0, q.center().y - up), Align2::LEFT_CENTER, name, bold(15.0), look.text, q.width() - 96.0);
    if !under.is_empty() {
        label(p, pos2(q.left() + 50.0, q.center().y + 11.0), Align2::LEFT_CENTER, under, body(12.5), look.dim, q.width() - 96.0);
    }
    resp.clicked()
}

/// Pastilles sur une ou plusieurs lignes ; rend celle qu'on touche.
pub fn chips(ui: &mut Ui, look: &Look, id: &str, list: &[(&str, bool)]) -> Option<usize> {
    let (left, width) = (ui.cursor().left(), ui.available_width());
    let mut hit = None;
    let (mut x, mut row) = (0.0, None::<Rect>);
    for (i, (name, on)) in list.iter().enumerate() {
        let g = ui.painter().say_line(name.to_string(), bold(14.0), Color32::WHITE);
        let w = g.size().x + 26.0;
        if row.is_none() || x + w > width {
            row = Some(ui.allocate_exact_size(vec2(width, 40.0), Sense::hover()).0);
            x = 0.0;
        }
        let b = Rect::from_min_size(pos2(left + x, row.map_or(0.0, |r| r.top())), vec2(w, 38.0));
        x += w + 7.0;
        let resp = ui.interact(b, ui.scope_id().with((id, i)), Sense::click());
        let fill = if *on { look.accent } else if resp.is_pointer_button_down_on() { look.raised } else { look.card };
        ui.painter().rect_filled(b, 19.0, fill);
        ui.painter().galley_with_override_text_color(b.center() - g.size() / 2.0, g, if *on { look.over(look.accent) } else { look.text });
        if resp.clicked() {
            hit = Some(i);
        }
    }
    hit
}

/// Valeur et maximum d'un relevé : « 3.5 / 7 » ou « 80 % ».
fn gauge(t: &str) -> Option<(f32, f32)> {
    let (a, b) = match t.strip_suffix('%') {
        Some(a) => (a, "100"),
        None => t.split_once('/')?,
    };
    let (a, b) = (a.trim().parse().ok()?, b.trim().parse().ok()?);
    (b > 0.0).then_some((a, b))
}

/// Liste qui défile au doigt, ombrée du côté où elle continue.
pub struct Scroll(egui::ScrollArea);

pub fn scroll() -> Scroll {
    Scroll(egui::ScrollArea::vertical().auto_shrink([false; 2])
        .scroll_source(egui::scroll_area::ScrollSource { drag: egui::scroll_area::DragScroll::Always, ..Default::default() }))
}

impl Scroll {
    pub fn id_salt(self, id: impl egui::AsIdSalt) -> Self {
        Self(self.0.id_salt(id))
    }
    pub fn source(self, s: egui::scroll_area::ScrollSource) -> Self {
        Self(self.0.scroll_source(s))
    }
    pub fn show<R>(self, ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> egui::scroll_area::ScrollAreaOutput<R> {
        let out = self.0.show(ui, add);
        more(ui, &out);
        out
    }
    pub fn show_rows<R>(self, ui: &mut Ui, high: f32, n: usize, add: impl FnOnce(&mut Ui, std::ops::Range<usize>) -> R) -> egui::scroll_area::ScrollAreaOutput<R> {
        let out = self.0.show_rows(ui, high, n, add);
        more(ui, &out);
        out
    }
}

/// Ombre en haut ou en bas d'une liste tant qu'il en reste de ce côté.
fn more<R>(ui: &Ui, out: &egui::scroll_area::ScrollAreaOutput<R>) {
    const SIZE: f32 = 34.0;
    let r = out.inner_rect;
    let above = out.state.offset().y;
    let below = out.content_size.y - r.height() - above;
    let (mut mesh, dark) = (egui::Mesh::default(), 125.0 * super::shade(ui.ctx()));
    for (left, edge, way) in [(above, r.top(), 1.0), (below, r.bottom(), -1.0)] {
        // Elle vient peu à peu : rien ne saute quand on arrive au bout.
        let k = (left / SIZE).clamp(0.0, 1.0);
        if k <= 0.02 || r.height() < SIZE * 3.0 {
            continue;
        }
        let n = mesh.vertices.len() as u32;
        // Fondue aussi au-delà du bord, sinon elle se verrait comme une barre.
        for (y, a) in [(edge - 12.0 * way, 0.0), (edge, dark * k), (edge + SIZE * way, 0.0)] {
            for x in [r.left(), r.right()] { mesh.colored_vertex(pos2(x, y), Color32::from_black_alpha(a as u8)); }
        }
        for n in [n, n + 2] {
            mesh.add_triangle(n, n + 1, n + 2);
            mesh.add_triangle(n + 1, n + 2, n + 3);
        }
    }
    if !mesh.is_empty() { ui.painter().with_clip_rect(ui.clip_rect().expand(12.0)).add(mesh); }
}

pub fn fact_icon(i: Icon) -> &'static str {
    match i {
        Icon::Heart => icon::HEART, Icon::Money => icon::MONEY, Icon::Time => icon::CLOCK, Icon::Badge => icon::BADGE,
        Icon::Book => icon::BOOK, Icon::Key => icon::KEY, Icon::Star => icon::STAR, Icon::Place => icon::PLACE,
        Icon::Life => icon::LIFE, Icon::Energy => icon::ENERGY, Icon::Ammo => icon::AMMO, Icon::Bomb => icon::BOMB, Icon::Coin => icon::COIN, Icon::Ring => icon::RING,
        Icon::Bag => icon::BAG, Icon::Ball => icon::RING, Icon::Disc => icon::DISC, Icon::Leaf => icon::LEAF, Icon::Shield => icon::SHIELD, Icon::Flask => icon::FLASK, Icon::Pc => icon::PC, Icon::Sword => icon::SWORD,
    }
}
/// Ce qui se dépense ou se ramasse, par opposition à la vie ou au lieu.
fn carried(i: Icon) -> bool {
    matches!(i, Icon::Money | Icon::Ammo | Icon::Bomb | Icon::Key | Icon::Coin | Icon::Ring | Icon::Bag | Icon::Flask | Icon::Shield | Icon::Leaf | Icon::Sword)
}

/// Les vieux jeux écrivent tout en capitales : « PALLET TOWN » devient « Pallet Town ».
fn nice(t: &str) -> String {
    // Le « é » de « POKé » n'a pas de majuscule dans les premiers jeux.
    if t.chars().any(|c| c.is_lowercase() && c != 'é') {
        return t.into();
    }
    let mut first = true;
    t.chars().map(|c| {
        let c = if first { c } else { c.to_lowercase().next().unwrap_or(c) };
        first = matches!(c, ' ' | '-' | '.');
        c
    }).collect()
}

/// Une suite de chiffres est une caractéristique ; le reste, ce que le héros porte.
fn stat(value: &str) -> bool { value.chars().all(|c| c.is_ascii_digit() || matches!(c, '/' | '%' | ' ' | '+' | '-')) }

/// Les caractéristiques, en colonnes : le nom à gauche, la valeur à droite.
fn stats(p: &egui::Painter, r: Rect, look: &Look, list: &[&(&'static str, String)], cols: usize) {
    p.rect_filled(r, 16.0, look.card);
    let rows = list.len().div_ceil(cols);
    let (w, h) = ((r.width() - 12.0) / cols as f32, (r.height() - 12.0) / rows as f32);
    for (k, (name, value)) in list.iter().enumerate() {
        let c = Rect::from_min_size(r.min + vec2(12.0 + (k / rows) as f32 * w, 6.0 + (k % rows) as f32 * h), vec2(w - 12.0, h));
        let taken = label(p, c.right_center(), Align2::RIGHT_CENTER, value, bold(13.0), look.text, w * 0.5);
        label(p, c.left_center(), Align2::LEFT_CENTER, name, body(11.5), look.dim, c.width() - taken - 5.0);
    }
}

/// L'équipe d'un jeu de rôle : une rangée chacun, avec ce qu'il porte et ses caractéristiques.
fn heroes(ui: &mut Ui, r: Rect, look: &Look, team: &[Monster], images: &mut Images) {
    const STAT: f32 = 19.0;
    const GEAR: f32 = 34.0;
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r).id_salt("héros"));
    child.spacing_mut().item_spacing.y = 0.0;
    let base = ((r.height() + 8.0) / team.len().clamp(1, 4) as f32 - 8.0).clamp(96.0, 132.0);
    scroll().id_salt("héros").show(&mut child, |ui| for (i, m) in team.iter().enumerate() {
        let worn = m.hero.as_ref().map_or(&[][..], |h| &h.worn);
        let (figures, gear): (Vec<_>, Vec<_>) = worn.iter().partition(|w| stat(&w.1));
        // Avec les deux, les chiffres vont sous le portrait ; seuls, à sa droite.
        let under = !figures.is_empty() && !gear.is_empty();
        let cols = if under && figures.iter().all(|f| f.0.chars().count() < 12) { 3 } else if figures.len() > 3 { 2 } else { 1 };
        let tall = figures.len().div_ceil(cols) as f32 * STAT + 12.0;
        let pair = if gear.len() > 4 { 2 } else { 1 };
        let lines = gear.len().div_ceil(pair);
        let card_high = if under { 96.0 } else { base };
        let high = if under { card_high + 6.0 + tall } else { base.max(tall) }.max(lines as f32 * GEAR + 10.0);
        let (q, _) = ui.allocate_exact_size(vec2(ui.available_width(), high + 8.0), Sense::hover());
        let q = Rect::from_min_size(q.min, vec2(q.width(), high));
        let left = if worn.is_empty() { q } else { Rect::from_min_size(q.min, vec2(q.width() * 0.52, high)) };
        let face = if under { left.with_max_y(left.bottom() - 6.0 - tall) } else { left };
        card(ui, face, look, m, images, &format!("équipe {i}"), true);
        let right = Rect::from_min_max(pos2(left.right() + 8.0, q.top()), q.max);
        if !figures.is_empty() {
            let b = if under { left.with_min_y(left.bottom() - tall) } else { right };
            stats(&ui.painter_at(b), b, look, &figures, cols);
        }
        if gear.is_empty() { continue }
        let p = ui.painter_at(right);
        p.rect_filled(right, 16.0, look.card);
        let (w, h) = ((right.width() - 24.0) / pair as f32, (high - 12.0) / lines as f32);
        for (k, (place, name)) in gear.iter().enumerate() {
            let at = pos2(right.left() + 12.0 + (k / lines) as f32 * w, right.top() + 6.0 + ((k % lines) as f32 + 0.5) * h);
            label(&p, at - vec2(0.0, 8.0), Align2::LEFT_CENTER, place, body(11.5), look.dim, w - 8.0);
            label(&p, at + vec2(0.0, 7.0), Align2::LEFT_CENTER, &crate::lang::quote(&nice(name)), bold(13.5), look.text, w - 8.0);
        }
    });
}

/// Fiche d'un Pokémon : portrait, nom, niveau, vie, types.
pub fn card(ui: &Ui, r: Rect, look: &Look, m: &Monster, images: &mut Images, name: &str, wide: bool) {
    let p = ui.painter_at(r);
    let tint = m.types.first().map_or(look.accent, |t| rgb(t.color));
    p.rect_filled(r, 16.0, mix(look.card, tint, 0.16));
    let k = m.hp as f32 / m.hp_max.max(1) as f32;
    let side = if wide { r.height() - 14.0 } else { (r.height() - 78.0).min(r.width() * 0.6) };
    let pic = if wide { Rect::from_min_size(r.min + vec2(8.0, 7.0), Vec2::splat(side)) } else { Rect::from_center_size(pos2(r.center().x, r.top() + 6.0 + side / 2.0), Vec2::splat(side)) };
    p.circle_filled(pic.center(), side * 0.46, mix(look.card, tint, 0.30));
    if let Some(i) = &m.picture {
        let t = images.picture(ui.ctx(), name, i);
        let s = t.resolution_vec2();
        let s = s * (side * 0.94 / s.x.max(s.y));
        picture(&p, &t, Rect::from_center_size(pic.center(), s));
    }
    // Un jeu sans niveaux laisse zéro.
    let level = if m.level == 0 { String::new() } else { format!("N. {}", m.level) };
    let hero = m.hero.as_ref();
    if hero.is_some() && m.picture.is_none() {
        let first = crate::lang::tr(&m.name).chars().next().map_or(String::new(), |c| c.to_uppercase().collect());
        p.write(pic.center(), Align2::CENTER_CENTER, first, title(side * 0.5), look.accent);
    }
    let hp = format!("{} / {}", m.hp, m.hp_max);
    let (x, w) = if wide { (pic.right() + 12.0, r.right() - pic.right() - 26.0) } else { (r.left() + 12.0, r.width() - 24.0) };
    // Sans types à montrer dessous, le reste se centre.
    let mut y = if wide { r.center().y - if m.types.is_empty() || r.height() < 92.0 { 24.0 } else { 36.0 } } else { r.bottom() - 62.0 };
    let lw = label(&p, pos2(x + w, y), Align2::RIGHT_CENTER, &level, bold(13.5), look.dim, 60.0);
    label(&p, pos2(x, y), Align2::LEFT_CENTER, &crate::lang::quote(&nice(&m.name)), bold(if wide { 18.0 } else { 15.0 }), look.text, w - lw - 8.0);
    y += if wide { 24.0 } else { 18.0 };
    bar(&p, Rect::from_min_size(pos2(x, y - 4.0), vec2(w, 8.0)), k, mix(look.card, Color32::BLACK, 0.35), life(k));
    y += if wide { 17.0 } else { 15.0 };
    label(&p, pos2(x, y), Align2::LEFT_CENTER, &hp, bold(12.5), look.text, w * 0.6);
    if let Some(s) = m.status {
        label(&p, pos2(x + w, y), Align2::RIGHT_CENTER, s, bold(12.5), if m.hp == 0 { BAD } else { WARN }, w * 0.4);
    }
    // Magie : une barre de plus, en couleur du thème.
    if let Some((mp, max)) = hero.and_then(|h| h.mp) {
        let at = y;
        if m.status.is_none() {
            label(&p, pos2(x + w, y), Align2::RIGHT_CENTER, &format!("{mp} / {max}"), bold(12.5), look.dim, w * 0.4);
        }
        bar(&p, Rect::from_min_size(pos2(x, at + 10.0), vec2(w, 4.0)), mp as f32 / max as f32, mix(look.card, Color32::BLACK, 0.35), look.accent);
    }
    y += if wide { 12.0 } else { 9.0 };
    if y + 14.0 < r.bottom() {
        let mut tx = x;
        for t in &m.types {
            tx += badge(&p, pos2(tx, y), t, if wide { 11.0 } else { 9.5 }) + 5.0;
        }
    }
}

fn attack(ui: &Ui, r: Rect, look: &Look, a: &Move, on: bool, hints: bool) {
    let p = ui.painter_at(r);
    let c = rgb(a.kind.color);
    let down = on && ui.input(|i| i.pointer.primary_down() && i.pointer.interact_pos().is_some_and(|q| r.contains(q)));
    let fill = if on { mix(c, if down { Color32::WHITE } else { Color32::BLACK }, if down { 0.15 } else { 0.18 }) } else { mix(look.card, c, 0.28) };
    p.rect_filled(r, 16.0, fill);
    let ink = if on { Color32::WHITE } else { look.dim };
    let soft = mix(ink, fill, 0.25);
    let wide = r.height() < 62.0 || r.width() > r.height() * 4.0;
    label(&p, r.min + vec2(14.0, if wide { r.height() * 0.32 } else { 22.0 }), Align2::LEFT_CENTER, &crate::lang::quote(&nice(&a.name)), bold(17.0), ink, r.width() - if wide { 110.0 } else { 26.0 });
    let facts = if a.power > 0 { format!("{}  ·  Force {}  ·  {} %", a.kind.name, a.power, a.accuracy) } else { format!("{}  ·  {} %", a.kind.name, a.accuracy) };
    label(&p, r.min + vec2(14.0, if wide { r.height() * 0.70 } else { 43.0 }), Align2::LEFT_CENTER, &facts, body(12.5), soft, r.width() - 24.0);
    let pp = format!("PP {}/{}", a.pp, a.pp_max);
    if wide {
        label(&p, pos2(r.right() - 14.0, r.top() + r.height() * 0.32), Align2::RIGHT_CENTER, &pp, bold(13.5), ink, 90.0);
    } else {
        label(&p, r.left_bottom() + vec2(14.0, -16.0), Align2::LEFT_CENTER, &pp, bold(13.5), ink, 90.0);
        if let Some(q) = a.effect.filter(|_| hints) {
            let good = if q > 4 { GOOD } else if q < 4 { WARN } else { soft };
            let b = Rect::from_center_size(r.right_bottom() + vec2(-32.0, -18.0), vec2(48.0, 24.0));
            p.rect_filled(b, 12.0, Color32::from_black_alpha(110));
            p.write(b.center(), Align2::CENTER_CENTER, times(q), bold(14.0), good);
        }
    }
}


pub fn event_icon(w: What) -> &'static str {
    match w { What::Level => icon::STAR, What::Friend => icon::TEAM, What::Thing => icon::BAG, What::Arm => icon::SWORD, What::Place => icon::PLACE, What::Catch => icon::RING }
}
pub fn event_name(e: &Event) -> String {
    if e.quoted { crate::lang::quote(&nice(&e.name)) } else { nice(&e.name) }
}
pub fn event_text(e: &Event) -> String {
    match e.what {
        What::Level => format!("Niveau {}", e.detail), What::Friend => "Nouveau compagnon".into(), What::Place => "Nouveau lieu".into(),
        What::Catch => "Capturé".into(), What::Thing | What::Arm => e.detail.clone(),
    }
}

/// Ce que le journal sait de la partie. Il y a toujours quelque chose à dire.
fn tally(ui: &mut Ui, v: &View, look: &Look) {
    let mut list = vec![(icon::CLOCK, "Cette partie", super::span(v.session)), (icon::PAD, "Au total", super::span(v.played))];
    if let Some(j) = v.journal {
        if j.best > 0 { list.insert(0, (icon::STAR, "Meilleur score", spaced(j.best))) }
        if j.places() > 0 { list.push((icon::MAP, "Lieux vus", if j.fresh > 0 && j.fresh < j.places() { format!("{}  (+{})", j.places(), j.fresh) } else { j.places().to_string() })) }
        if j.lost.1 > 0 { list.push((icon::HEART, "Vies perdues", if j.lost.0 == j.lost.1 { j.lost.1.to_string() } else { format!("{}  (+{})", j.lost.1, j.lost.0) })) }
    }
    head(ui, look, "Ma partie");
    let w = (ui.available_width() - 8.0) / 2.0;
    for pair in list.chunks(2) {
        let (q, _) = ui.allocate_exact_size(vec2(ui.available_width(), 60.0), Sense::hover());
        let w = if pair.len() == 1 { ui.available_width() } else { w };
        for (i, (ico, name, t)) in pair.iter().enumerate() {
            let b = Rect::from_min_size(q.min + vec2(i as f32 * (w + 8.0), 0.0), vec2(w, 56.0));
            let p = ui.painter();
            p.rect_filled(b, 14.0, look.card);
            p.text(pos2(b.left() + 24.0, b.center().y), Align2::CENTER_CENTER, *ico, icons(22.0), look.accent);
            label(p, pos2(b.left() + 44.0, b.center().y - 10.0), Align2::LEFT_CENTER, name, body(12.5), look.dim, w - 50.0);
            label(p, pos2(b.left() + 44.0, b.center().y + 10.0), Align2::LEFT_CENTER, t, bold(16.0), look.text, w - 50.0);
        }
    }
}

/// Un long nombre se lit mieux par groupes ; le reste ne change pas.
pub fn grouped(t: &str) -> String {
    t.parse().map_or_else(|_| t.into(), spaced)
}

/// Bouton « illimité » au bout d'une valeur. Faux si aucun code ne la concerne.
fn endless(ui: &mut Ui, r: Rect, v: &View, look: &Look, name: &str, out: &mut Vec<Action>) -> bool {
    let Some((c, b)) = v.cheats.filter(|_| v.now.bool("second.boosts")).and_then(|c| Some((c, c.boosts.iter().find(|b| b.name == name)?))) else { return false };
    let at = pos2(r.right() - 20.0, r.center().y);
    let resp = ui.interact(Rect::from_center_size(at, vec2(46.0, r.height())), ui.scope_id().with(("sans fin", name)), Sense::click());
    let on = ui.ctx().animate_bool_with_time(resp.id, c.boosted(b), 0.15);
    let p = ui.painter();
    p.circle_filled(at, if resp.is_pointer_button_down_on() { 16.5 } else { 14.5 }, mix(look.raised, look.accent, on));
    p.text(at, Align2::CENTER_CENTER, icon::INFINITE, icons(18.0), mix(look.dim, look.over(look.accent), on));
    if resp.clicked() {
        out.push(Action::Cheat(crate::cheats::Do::Known(b.at.0, b.at.1)));
    }
    true
}

/// 1234567 devient « 1 234 567 ».
fn spaced(n: u64) -> String {
    let t = n.to_string();
    t.chars().enumerate().flat_map(|(i, c)| (i > 0 && (t.len() - i) % 3 == 0).then_some('\u{a0}').into_iter().chain([c])).collect()
}

/// Aucun jeu ne tourne : les moments de celui choisi sur l'accueil.
fn next(ui: &mut Ui, r: Rect, v: &View, images: &mut Images, out: &mut Vec<Action>) {
    let look = &v.look;
    let id = v.next.map(|g| format!("{}/{}", g.system.map_or("", |s| s.0), g.name)).unwrap_or_default();
    let art = v.cover.as_ref().and_then(|f| images.art(&id, f));
    let blur = match v.next.and_then(|n| n.picture.as_ref()) {
        Some(img) => Some(super::blurred(images, ui.ctx(), img)),
        None => v.cover.as_ref().and_then(|f| images.haze(&id, f)),
    };
    images.trim("jaquette ", 24);
    images.trim("flou ", 40);
    super::backdrop(ui.painter(), r, None, look, blur.as_ref());
    let r = letters(ui, r, v, out);
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r.shrink(16.0)).id_salt("ensuite"));
    scroll().id_salt(("ensuite", v.next.map(|n| &n.name))).show(&mut child, |ui| {
        ui.spacing_mut().item_spacing.y = 8.0;
        if let Some((s, last)) = v.console {
            return console(ui, look, s, last, out);
        }
        let Some(game) = v.next else {
            head(ui, look, "Le compagnon");
            note(ui, look, "Pendant le jeu, cet écran montre ce que l'autre ne montre pas.");
            return promise(ui, look);
        };
        if v.first {
            head(ui, look, "Où vous en êtes");
        } else {
        let high = if v.cover.is_some() { 190.0 } else { 58.0 };
        let (q, _) = ui.allocate_exact_size(vec2(ui.available_width(), high), Sense::hover());
        let mut x = q.left();
        if let Some(t) = &art {
            let k = (high / t.resolution_vec2().y).min(q.width() * 0.44 / t.resolution_vec2().x);
            let b = Rect::from_min_size(q.min, t.resolution_vec2() * k);
            ui.painter().rect_filled(b.translate(vec2(0.0, 4.0)), 12.0, Color32::from_black_alpha(90));
            super::picture_rounded(ui.painter(), t, b, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), 12);
            x = b.right() + 18.0;
        }
        label(ui.painter(), pos2(x, q.top() + 10.0), Align2::LEFT_CENTER, v.shelf, bold(14.0), look.accent, q.right() - x);
        let mut job = egui::text::LayoutJob::simple(super::start::clean(&game.name), title(if v.cover.is_some() { 24.0 } else { 22.0 }), look.text, q.right() - x);
        job.wrap.max_rows = if v.cover.is_some() { 4 } else { 1 };
        let g = ui.painter().layout_job(job);
        ui.painter().galley(pos2(x, q.top() + 24.0), g, look.text);
        }
        // D'un jeu jamais lancé, il n'y a rien à compter.
        let fresh = v.known && game.age.is_none() && game.played < 60 && game.moments == 0;
        if !fresh { super::detail::row(ui, look, &[
            ("Temps de jeu".into(), if !v.known { "…".into() } else if game.played < 60 { "—".into() } else { super::span(game.played) }, false),
            ("Dernière partie".into(), if v.known { game.age.map_or("Jamais".into(), super::ago) } else { "…".into() }, false),
            ("Moments gardés".into(), if v.known { game.moments.to_string() } else { "…".into() }, false),
        ]) }
        let to = |k: &'static str, x: &str| Action::Play(game.path.to_string_lossy().into(), vec![(k, x.to_string())]);
        let mut tiles = vec![];
        if game.resumes { tiles.push((icon::RESET, "Depuis le début", to("state", "none"))) }
        tiles.push((icon::SLIDERS, "Régler ce jeu", to("configure", "game")));
        tiles.push((icon::CHIP, "Régler sa console", to("configure", "folder")));
        buttons(ui, look, tiles, out);
        if !v.moments.is_empty() {
            head(ui, look, "Repartir d'un moment");
        }
        let cols = if ui.available_width() > 460.0 { 3 } else { 2 };
        let mut asked = vec![];
        for row in v.moments.iter().rev().collect::<Vec<_>>().chunks(cols) {
            moment_row(ui, v, images, &mut asked, row, cols);
        }
        out.extend(asked.into_iter().filter_map(|a| if let Action::Moment(id) = a { Some(Action::Play(game.path.to_string_lossy().into(), vec![("moment", id.to_string())])) } else { None }));
        // Ce qui changera au lancement, d'ici ou d'un frontend.
        if game.own.iter().any(|n| n.is_some_and(|n| n > 0)) {
        head(ui, look, "Ce que vous avez réglé");
        let own = |n: Option<usize>| match n { _ if !v.known => "…".into(), None => "—".into(), Some(0) => "Rien".into(), Some(n) => format!("{n} réglage{}", if n > 1 { "s" } else { "" }) };
        super::detail::row(ui, look, &[
            ("Pour ce jeu".into(), own(game.own[0]), game.own[0].is_some_and(|n| n > 0)),
            ("Pour sa console".into(), own(game.own[1]), game.own[1].is_some_and(|n| n > 0)),
        ]);
        }
        if v.known {
            head(ui, look, "Pendant le jeu, cet écran montrera");
            let solid = v.next.and_then(|g| g.system).is_some_and(|s| solid(s.0));
            let mut list = if solid { vec![] } else { vec![(icon::MAP, "Carte")] };
            list.extend(v.tells.iter().map(|t| (fact_icon(t.1), t.0)));
            list.push((icon::CLOCK, "Moments"));
            marks(ui, look, &list);
            note(ui, look, if solid { "Toucher un moment gardé y ramène la partie. Les jeux en 3D n'ont pas de carte." } else if v.tells.is_empty() { "Ce jeu-là n'est pas encore connu du compagnon : la carte se dessine à mesure que vous avancez, et l'on peut revenir à un moment gardé." }
                else { "La carte se dessine à mesure que vous avancez. Toucher un moment gardé y ramène la partie." });
        }
    });
}

/// De petites étiquettes, autant que la largeur en tient.
fn marks(ui: &mut Ui, look: &Look, list: &[(&str, &str)]) {
    let cols = ((ui.available_width() + 8.0) / 170.0).max(2.0) as usize;
    for part in list.chunks(cols) {
        let (q, _) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::hover());
        let w = (q.width() + 8.0) / cols as f32 - 8.0;
        for (i, (ico, text)) in part.iter().enumerate() {
            let b = Rect::from_min_size(q.min + vec2(i as f32 * (w + 8.0), 0.0), vec2(w, 44.0));
            let p = ui.painter();
            p.rect_filled(b, 14.0, look.card);
            p.text(pos2(b.left() + 24.0, b.center().y), Align2::CENTER_CENTER, ico, icons(20.0), look.accent);
            label(p, pos2(b.left() + 44.0, b.center().y), Align2::LEFT_CENTER, text, bold(14.5), look.text, w - 52.0);
        }
    }
}

/// Une rangée de grands boutons de même largeur.
fn buttons(ui: &mut Ui, look: &Look, list: Vec<(&str, &str, Action)>, out: &mut Vec<Action>) {
    let (q, _) = ui.allocate_exact_size(vec2(ui.available_width(), 50.0), Sense::hover());
    let w = (q.width() + 8.0) / list.len() as f32 - 8.0;
    for (i, (ico, text, a)) in list.into_iter().enumerate() {
        let b = Rect::from_min_size(q.min + vec2(i as f32 * (w + 8.0), 0.0), vec2(w, 50.0));
        if tile(ui, b, look, Tile { icon: ico, text, on: false, enabled: true, hold: false }).clicked() {
            out.push(a);
        }
    }
}

/// Une console de l'accueil : ce qu'elle contient, et de quoi la régler.
fn console(ui: &mut Ui, look: &Look, s: &crate::library::Shelf, last: Option<&crate::recents::Recent>, out: &mut Vec<Action>) {
    label(ui.painter(), ui.cursor().min + vec2(2.0, 14.0), Align2::LEFT_CENTER, &s.name, title(24.0), look.text, ui.available_width());
    ui.add_space(34.0);
    super::detail::row(ui, look, &[
        ("Jeux".into(), s.games.len().to_string(), false),
        ("Dernier joué".into(), last.map_or("Aucun".into(), |r| super::start::clean(&r.name)), false),
        ("Quand".into(), last.and_then(|r| r.age).map_or("Jamais".into(), super::ago), false),
    ]);
    note(ui, look, &format!("Rangés dans {}", s.dir));
    buttons(ui, look, vec![
        (icon::SLIDERS, "Régler cette console", Action::Aim(Some(s.system), Some(s.dir.clone()))),
    ], out);
}

/// Barre de lettres sous le pouce : on y glisse le doigt pour sauter dans la liste.
fn letters(ui: &mut Ui, r: Rect, v: &View, out: &mut Vec<Action>) -> Rect {
    let (list, now) = &v.letters;
    if list.len() < 3 {
        return r;
    }
    let bar = Rect::from_min_max(pos2(r.left() + 12.0, r.bottom() - 58.0), pos2(r.right() - 12.0, r.bottom() - 10.0));
    let resp = ui.interact(bar, egui::Id::unique("lettres"), Sense::click_and_drag());
    let (p, w) = (ui.painter(), bar.width() / list.len() as f32);
    p.rect_filled(bar, 14.0, v.look.card);
    for (i, c) in list.iter().enumerate() {
        let b = Rect::from_min_size(bar.min + vec2(i as f32 * w, 0.0), vec2(w, bar.height()));
        if c == now {
            p.rect_filled(b.shrink2(vec2(0.0, 5.0)), 10.0, v.look.accent);
        }
        p.text(b.center(), Align2::CENTER_CENTER, c, bold(15.0), if c == now { v.look.over(v.look.accent) } else { v.look.text });
    }
    if let Some(at) = resp.interact_pointer_pos().filter(|_| resp.dragged() || resp.clicked()) {
        let c = list[(((at.x - bar.left()) / w).max(0.0) as usize).min(list.len() - 1)];
        if c != *now {
            out.push(Action::Letter(c));
        }
    }
    Rect::from_min_max(r.min, pos2(r.right(), bar.top() + 4.0))
}

/// Ce que cet écran apportera une fois le jeu lancé.
fn promise(ui: &mut Ui, look: &Look) {
    for (ico, name, under) in [
        (icon::MAP, "La carte", "Elle se dessine à mesure que vous avancez"),
        (icon::HEART, "Vies, énergie, objets", "Lus dans le jeu, quand il est reconnu"),
        (icon::CLOCK, "Les moments", "Pour revenir en arrière d'un toucher"),
    ] {
        let (q, _) = ui.allocate_exact_size(vec2(ui.available_width(), 58.0), Sense::hover());
        let p = ui.painter();
        p.rect_filled(q, 14.0, look.card);
        p.text(pos2(q.left() + 28.0, q.center().y), Align2::CENTER_CENTER, ico, icons(22.0), look.accent);
        label(p, pos2(q.left() + 56.0, q.center().y - 9.0), Align2::LEFT_CENTER, name, bold(15.5), look.text, q.width() - 66.0);
        label(p, pos2(q.left() + 56.0, q.center().y + 11.0), Align2::LEFT_CENTER, under, body(13.0), look.dim, q.width() - 66.0);
    }
}

fn moment_row(ui: &mut Ui, v: &View, images: &mut Images, out: &mut Vec<Action>, row: &[&Moment], cols: usize) {
    let look = v.look;
    let w = (ui.available_width() + 8.0) / cols as f32 - 8.0;
    let (q, _) = ui.allocate_exact_size(vec2(ui.available_width(), w * 0.66 + 46.0), Sense::hover());
    for (i, m) in row.iter().enumerate() {
        let b = Rect::from_min_size(q.min + vec2(i as f32 * (w + 8.0), 0.0), vec2(w, w * 0.66 + 38.0));
        let resp = ui.interact(b, ui.scope_id().with(("moment", m.id)), Sense::click());
        let t = images.picture(ui.ctx(), &format!("moment {}", m.id), &m.picture);
        let p = ui.painter();
        p.rect_filled(b, 14.0, if resp.is_pointer_button_down_on() { look.raised } else { look.card });
        let top = Rect::from_min_size(b.min + vec2(4.0, 4.0), vec2(w - 8.0, w * 0.66 - 4.0));
        picture_rounded(p, &t, top, cover(t.resolution_vec2(), top.size()), 11);
        label(p, pos2(b.left() + 10.0, b.bottom() - 25.0), Align2::LEFT_CENTER, &nice(&m.label), bold(12.5), look.text, w - 18.0);
        label(p, pos2(b.left() + 10.0, b.bottom() - 10.0), Align2::LEFT_CENTER, &ago(m.age()), body(11.5), look.dim, w - 18.0);
        if resp.clicked() {
            out.push(Action::Moment(m.id));
        }
    }
}

/// Interrupteurs : vies, énergie ou temps illimités, quand un code connu colle au jeu.
fn boosts(ui: &mut Ui, v: &View, look: &Look, out: &mut Vec<Action>) {
    let Some(c) = v.cheats.filter(|_| v.now.bool("second.boosts")) else { return };
    // Une valeur affichée porte déjà son bouton.
    let rest: Vec<_> = c.boosts.iter().filter(|b| !v.status.is_some_and(|s| s.facts.iter().any(|f| f.label == b.name))).collect();
    if rest.is_empty() {
        return;
    }
    head(ui, look, "Illimité");
    let w = (ui.available_width() - 7.0) / 2.0;
    for (row, pair) in rest.chunks(2).enumerate() {
        let (q, _) = ui.allocate_exact_size(vec2(ui.available_width(), 47.0), Sense::hover());
        for (i, b) in pair.iter().enumerate() {
            let r = Rect::from_min_size(q.min + vec2(i as f32 * (w + 7.0), 0.0), vec2(w, 40.0));
            let resp = ui.interact(r, ui.scope_id().with(("illimité", row * 2 + i)), Sense::click());
            let on = c.boosted(b);
            let slide = ui.ctx().animate_bool_with_time(resp.id, on, 0.12);
            let p = ui.painter();
            p.rect_filled(r, 13.0, mix(look.card, look.accent, 0.3 * slide));
            p.text(pos2(r.left() + 18.0, r.center().y), Align2::CENTER_CENTER, fact_icon(b.icon), icons(17.0), look.accent);
            fit(p, pos2(r.left() + 33.0, r.center().y), Align2::LEFT_CENTER, b.name, bold(13.0), look.text, w - 72.0);
            let s = Rect::from_center_size(pos2(r.right() - 21.0, r.center().y), vec2(28.0, 16.0));
            p.rect_filled(s, 8.0, mix(look.raised, look.accent, slide));
            p.circle_filled(pos2(s.left() + 8.0 + 12.0 * slide, s.center().y), 6.0, Color32::WHITE);
            if resp.clicked() {
                out.push(Action::Cheat(crate::cheats::Do::Known(b.at.0, b.at.1)));
            }
        }
    }
}

/// Dernière valeur connue d'un relevé, et son dernier changement.
struct Seen { value: String, at: f64, delta: i64 }

/// Nombre par lequel commence une valeur : « 3 / 5 », « 3300 ¥ », « 80 % ».
fn amount(t: &str) -> Option<i64> {
    t.split(|c: char| !c.is_ascii_digit()).next()?.parse().ok()
}

/// Ball pleine si le Pokémon est capturé, vide sinon.
fn ball(p: &egui::Painter, c: Pos2, size: f32, look: &Look, full: bool) {
    if !full {
        p.circle_stroke(c, size, Stroke::new(1.5, look.raised));
        return;
    }
    p.circle_filled(c, size, Color32::WHITE);
    p.with_clip_rect(Rect::from_min_max(c - Vec2::splat(size + 1.0), pos2(c.x + size + 1.0, c.y)).intersect(p.clip_rect())).circle_filled(c, size, BAD);
    let dark = Color32::from_rgb(0x20, 0x22, 0x2B);
    p.hline(c.x - size..=c.x + size, c.y, Stroke::new(size * 0.22, dark));
    p.circle(c, size * 0.32, Color32::WHITE, Stroke::new(size * 0.2, dark));
    p.circle_stroke(c, size, Stroke::new(size * 0.18, dark));
}

/// Rend transparent le blanc relié au bord de l'image.
fn cut_out(p: companion::Picture) -> Vec<u8> {
    let (w, h, mut px) = (p.width, p.height, p.rgba);
    let mut todo: Vec<usize> = (0..w * h).filter(|i| i % w == 0 || i % w == w - 1 || *i < w || *i >= w * (h - 1)).collect();
    while let Some(i) = todo.pop() {
        let q = &mut px[i * 4..i * 4 + 4];
        if q[3] == 0 || q[..3].iter().any(|c| *c < 0xF0) {
            continue;
        }
        q.fill(0);
        let x = i % w;
        todo.extend([(x > 0).then(|| i - 1), (x + 1 < w).then_some(i + 1), i.checked_sub(w), (i + w < w * h).then_some(i + w)].into_iter().flatten());
    }
    px
}
