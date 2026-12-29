//! Second écran : carte, équipe, combat, sac, actions et image. Tout se fait au doigt.

use super::menu::cover;
use super::{Action, BAD, GOOD, Images, Look, Tile, WARN, ago, bar, body, bold, icon, icons, label, mix, picture, picture_rounded, presets, slid, tile, title};
use crate::{game::Slot, pins::Pin};
use companion::{Icon, Map, MarkKind, Monster, Move, Order, Status, Type};
use egui::{Align2, Color32, CornerRadius, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};
use emu_core::{Settings, Value};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tab { Map, Team, Battle, Bag, Actions, Picture }

/// Sous-menu de l'onglet Image.
#[derive(Clone, Copy, PartialEq)]
enum Pic { Home, Style, Shader, Frame }

/// Repères à poser sur la carte. L'ordre est enregistré : n'ajouter qu'à la fin.
pub const PINS: [(&str, &str, Color32); 6] = [
    (icon::STAR, "À voir", WARN),
    (icon::KEY, "Fermé", Color32::from_rgb(0x4C, 0x9B, 0xFF)),
    (icon::BAG, "Trésor", Color32::from_rgb(0xC7, 0x8A, 0x4B)),
    (icon::HEART, "Soin", Color32::from_rgb(0xFF, 0x7A, 0xA8)),
    (icon::SWORD, "Danger", BAD),
    (icon::CHECK, "Fait", GOOD),
];

pub struct Dash {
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
}

pub struct View<'a> {
    pub look: Look,
    pub now: &'a Settings,
    pub game: Option<&'a str>,
    /// Code de la console, vide sans jeu.
    pub system: &'a str,
    pub guide: Option<&'a dyn companion::Guide>,
    pub pins: &'a [Pin],
    pub status: Option<&'a Status>,
    pub slots: &'a [Option<Slot>],
    pub slot: u32,
    pub fast: bool,
    pub paused: bool,
    pub muted: bool,
    /// Temps passé sur ce jeu, en secondes.
    pub played: u64,
    pub cheats: Option<&'a crate::cheats::Cheats>,
    /// Un chargement peut être annulé.
    pub undo: bool,
    pub favorites: &'a [String],
    pub presets: &'a presets::Presets,
}

fn rgb(c: [u8; 3]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

fn life(v: f32) -> Color32 {
    if v > 0.5 { GOOD } else if v > 0.2 { WARN } else { BAD }
}

fn badge(p: &egui::Painter, at: Pos2, t: &Type, size: f32) -> f32 {
    let g = p.layout_no_wrap(t.name.to_uppercase(), bold(size), Color32::WHITE);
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
        Self { tab: Tab::Map, before: None, center: None, zoom: None, shown: None, chosen: None, pic: Pic::Home, family: None, pin: None, pinning: false, places: None, opened: 0, away: false }
    }
}

impl Dash {
    /// Un autre jeu commence.
    pub fn reset(&mut self) {
        // Les vignettes gardées en mémoire vidéo portent ce numéro : il ne doit pas revenir en arrière.
        *self = Self { opened: self.opened, ..Self::default() };
    }

    fn tabs(v: &View) -> Vec<(Tab, &'static str, &'static str)> {
        let s = v.status;
        let mut t = vec![];
        if v.game.is_some() {
            t.push((Tab::Map, icon::MAP, "Carte"));
            if s.is_some_and(|s| s.battle.is_some()) {
                t.push((Tab::Battle, icon::SWORD, "Combat"));
            }
            if s.is_some_and(|s| !s.team.is_empty()) {
                t.push((Tab::Team, icon::TEAM, "Équipe"));
            }
            if s.is_some_and(|s| !s.bag.is_empty() || !s.facts.is_empty()) {
                t.push((Tab::Bag, icon::BAG, "Infos"));
            }
        }
        t.push((Tab::Actions, icon::BOLT, "Actions"));
        t.push((Tab::Picture, icon::WAND, "Image"));
        t
    }

    pub fn show(&mut self, ui: &mut Ui, area: Rect, v: &View, images: &mut Images) -> Vec<Action> {
        let mut out = vec![];
        let look = v.look;
        ui.painter().rect_filled(area, 0.0, look.panel);
        let battle = v.status.is_some_and(|s| s.battle.is_some());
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

        // Écran couché : la hauteur manque, les onglets vont sur le côté.
        let side = area.width() > area.height() * 1.1;
        let (foot, page) = if side {
            let x = area.left() + 72.0;
            (Rect::from_min_max(area.min, pos2(x, area.bottom())), Rect::from_min_max(pos2(x, area.top()), area.max))
        } else {
            let y = area.bottom() - 62.0;
            (Rect::from_min_max(pos2(area.left(), y), area.max), Rect::from_min_max(area.min, pos2(area.right(), y)))
        };
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(page).id_salt(("onglet", self.tab as u8)));
        child.set_clip_rect(page);
        match self.tab {
            Tab::Map => self.map(&mut child, page, v, images, &mut out),
            Tab::Team => self.team(&mut child, page, v, images),
            Tab::Battle => self.battle(&mut child, page, v, images, &mut out),
            Tab::Bag => self.bag(&mut child, page, v),
            Tab::Actions => self.actions(&mut child, page, v, images, &mut out),
            Tab::Picture => self.look(&mut child, page, v, &mut out),
        }

        let p = ui.painter().clone();
        p.rect_filled(foot, 0.0, mix(look.panel, look.card, 0.8));
        let n = tabs.len() as f32;
        let cell = |i: f32| {
            if side {
                let h = (foot.height() / n).min(84.0);
                let top = foot.center().y - h * n / 2.0;
                Rect::from_min_size(pos2(foot.left(), top + h * i), vec2(foot.width(), h))
            } else {
                Rect::from_min_size(pos2(foot.left() + foot.width() / n * i, foot.top()), vec2(foot.width() / n, foot.height()))
            }
        };
        let at = tabs.iter().position(|t| t.0 == self.tab).unwrap_or(0);
        let shown = ui.ctx().animate_value_with_time(egui::Id::unique("onglet"), at as f32, 0.14);
        let c = cell(shown);
        p.rect_filled(Rect::from_center_size(c.center(), vec2((c.width() - 8.0).min(110.0), (c.height() - 8.0).min(58.0).max(50.0))), 15.0, look.accent);
        for (i, (tab, ico, name)) in tabs.iter().enumerate() {
            let c = cell(i as f32);
            if ui.interact(c, egui::Id::unique(("onglet", *tab as u8)), Sense::click()).clicked() {
                // Toucher l'onglet ouvert ramène à son début.
                if self.tab == *tab {
                    self.pic = Pic::Home;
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
        let Some(m) = status.and_then(|s| s.map.as_ref()) else {
            let p = ui.painter();
            p.text(r.center() - vec2(0.0, 40.0), Align2::CENTER_CENTER, icon::MAP, icons(64.0), look.raised);
            let g = p.layout("La carte se dessine toute seule pendant que vous jouez.".into(), body(16.0), look.dim, r.width() * 0.7);
            p.galley(pos2(r.center().x - g.size().x / 2.0, r.center().y + 10.0), g, look.dim);
            return;
        };
        let t = images.get(ui.ctx(), "carte", m.version, true, || (m.image.width, m.image.height, m.image.rgba.clone()));
        let size = t.resolution_vec2();
        let resp = ui.interact(r, ui.scope_id().with("carte"), Sense::click_and_drag());

        let target = Self::follow(m, size);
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
            Some((_, at)) if (center - at).length() < 220.0 && self.center.is_none() => at + (center - at) * 0.25,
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
        picture(&p, &t, Rect::from_two_pos(at(0.0, 0.0), at(size.x, size.y)));
        if let Some([x, y, w, h]) = m.view {
            let q = Rect::from_two_pos(at(x, y), at(x + w, y + h));
            p.rect_stroke(q, 4.0, Stroke::new(4.0, Color32::from_black_alpha(110)), StrokeKind::Outside);
            p.rect_stroke(q, 4.0, Stroke::new(2.0, look.accent), StrokeKind::Outside);
        }
        let beat = (ui.input(|i| i.time) * 2.4).sin() as f32 * 0.5 + 0.5;
        for k in &m.marks {
            let c = at(k.x, k.y);
            match k.kind {
                MarkKind::Person if v.now.bool("map.people") => {
                    p.circle(c, (5.0 * zoom.sqrt()).clamp(3.0, 9.0), WARN, Stroke::new(1.5, Color32::from_black_alpha(160)));
                }
                MarkKind::Player => {
                    p.circle_filled(c, 11.0 + 7.0 * beat, look.accent.gamma_multiply(0.35 * (1.0 - beat)));
                    p.circle(c, 7.5, look.accent, Stroke::new(2.5, Color32::WHITE));
                }
                _ => {}
            }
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

        // Titre et chiffres, posés sur la carte.
        let veil = look.panel.gamma_multiply(0.86);
        if !m.title.is_empty() {
            let g = p.layout_no_wrap(nice(&m.title), title(17.0), look.text);
            let b = Rect::from_min_size(r.min + vec2(12.0, 12.0), g.size() + vec2(24.0, 12.0));
            p.rect_filled(b, 12.0, veil);
            p.galley(b.min + vec2(12.0, 6.0), g, look.text);
        }
        if v.now.bool("second.clock") {
            let g = p.layout_no_wrap(crate::clock::now(), bold(15.0), look.text);
            let b = Rect::from_min_size(pos2(r.right() - g.size().x - 34.0, r.top() + 12.0), g.size() + vec2(22.0, 12.0));
            p.rect_filled(b, 12.0, veil);
            p.galley(b.min + vec2(11.0, 6.0), g, look.text);
        }
        if self.pinning {
            self.palette(ui, r, &look);
        } else if v.now.bool("map.facts") {
            let mut x = r.left() + 12.0;
            for f in status.iter().flat_map(|s| &s.facts).take(4) {
                let g = p.layout_no_wrap(f.value.clone(), bold(13.5), look.text);
                let b = Rect::from_min_size(pos2(x, r.bottom() - 42.0), vec2(g.size().x + 42.0, 30.0));
                if b.right() > r.right() - 64.0 {
                    break;
                }
                p.rect_filled(b, 15.0, veil);
                p.text(pos2(b.left() + 17.0, b.center().y), Align2::CENTER_CENTER, fact_icon(f.icon), icons(16.0), look.accent);
                p.galley(pos2(b.left() + 31.0, b.center().y - g.size().y / 2.0), g, look.text);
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
        // Repères et lieux, de l'autre côté.
        let mut button = |i: f32, ico: &str, on: bool| {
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
        let g = ui.painter().layout_no_wrap("Touchez la carte pour poser, un repère pour l'enlever".into(), body(12.5), look.text);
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

    fn follow(m: &Map, size: Vec2) -> Pos2 {
        if let Some(k) = m.marks.iter().find(|k| k.kind == MarkKind::Player) {
            return pos2(k.x, k.y);
        }
        m.view.map_or((size / 2.0).to_pos2(), |[x, y, w, h]| pos2(x + w / 2.0, y + h / 2.0))
    }

    // --- Équipe et combat ---

    fn team(&mut self, ui: &mut Ui, r: Rect, v: &View, images: &mut Images) {
        let look = v.look;
        let Some(s) = v.status else { return };
        let r = r.shrink(10.0);
        if let Some(m) = self.chosen.and_then(|i| s.team.get(i)) {
            let i = self.chosen.unwrap_or(0);
            let head = Rect::from_min_size(r.min, vec2(r.width(), 150.0));
            card(ui, head, &look, m, images, &format!("équipe {i}"), true);
            let x = Rect::from_center_size(head.right_top() + vec2(-24.0, 24.0), vec2(44.0, 44.0));
            ui.painter().text(x.center(), Align2::CENTER_CENTER, icon::CROSS, icons(20.0), look.dim);
            if ui.interact(head, ui.scope_id().with("fermer"), Sense::click()).clicked() {
                self.chosen = None;
            }
            let h = ((r.bottom() - head.bottom() - 10.0) / 4.0 - 8.0).min(74.0);
            for (k, a) in m.moves.iter().enumerate() {
                let b = Rect::from_min_size(pos2(r.left(), head.bottom() + 10.0 + k as f32 * (h + 8.0)), vec2(r.width(), h));
                attack(ui, b, &look, a, true, false);
            }
            return;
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

    fn battle(&mut self, ui: &mut Ui, r: Rect, v: &View, images: &mut Images, out: &mut Vec<Action>) {
        let look = v.look;
        let Some(b) = v.status.and_then(|s| s.battle.as_ref()) else { return };
        let r = r.shrink(10.0);
        let head = Rect::from_min_size(r.min, vec2(r.width(), (r.height() * 0.27).clamp(104.0, 170.0)));
        card(ui, head, &look, &b.enemy, images, "adversaire", true);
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

        let run = !b.trainer;
        let bottom = r.bottom() - if run { 58.0 } else { 0.0 };
        let (w, h) = ((r.width() - 8.0) / 2.0, ((bottom - y - 8.0) / 2.0).min(130.0));
        for (i, a) in b.mine.moves.iter().enumerate() {
            let q = Rect::from_min_size(pos2(r.left() + (i % 2) as f32 * (w + 8.0), y + (i / 2) as f32 * (h + 8.0)), vec2(w, h));
            attack(ui, q, &look, a, b.ready && a.pp > 0, v.now.bool("second.hints"));
            if b.ready && a.pp > 0 && ui.interact(q, ui.scope_id().with(("attaque", i)), Sense::click()).clicked() {
                out.push(Action::Order(Order::Attack(i)));
            }
        }
        if run {
            let q = Rect::from_min_max(pos2(r.left(), r.bottom() - 50.0), r.max);
            if tile(ui, q, &look, Tile { icon: icon::RUN, text: "Fuir", on: false, enabled: b.ready, hold: false }).clicked() {
                out.push(Action::Order(Order::Run));
            }
        }
    }

    fn bag(&mut self, ui: &mut Ui, r: Rect, v: &View) {
        let look = v.look;
        let Some(s) = v.status else { return };
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r.shrink(10.0)));
        scroll().show(&mut child, |ui| {
            let (q, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());
            label(ui.painter(), q.left_center() + vec2(4.0, 0.0), Align2::LEFT_CENTER, v.game.unwrap_or(""), title(18.0), look.text, q.width() - 100.0);
            label(ui.painter(), q.right_center() - vec2(4.0, 0.0), Align2::RIGHT_CENTER, &super::span(v.played), bold(14.0), look.dim, 90.0);
            // Ce qui a un maximum mérite toute la largeur et une jauge.
            for (f, now, max) in s.facts.iter().filter_map(|f| gauge(&f.value).map(|g| (f, g.0, g.1))) {
                let (q, _) = ui.allocate_exact_size(vec2(ui.available_width(), 72.0), Sense::hover());
                let p = ui.painter();
                let b = Rect::from_min_size(q.min, vec2(q.width(), 68.0));
                p.rect_filled(b, 16.0, look.card);
                let ink = if matches!(f.icon, Icon::Heart | Icon::Energy | Icon::Life) { life(now / max) } else { look.accent };
                p.text(pos2(b.left() + 30.0, b.center().y), Align2::CENTER_CENTER, fact_icon(f.icon), icons(30.0), ink);
                label(p, pos2(b.left() + 60.0, b.top() + 20.0), Align2::LEFT_CENTER, f.label, body(13.5), look.dim, b.width() * 0.5);
                label(p, pos2(b.right() - 16.0, b.top() + 20.0), Align2::RIGHT_CENTER, &f.value, bold(18.0), look.text, b.width() * 0.4);
                let line = Rect::from_min_max(pos2(b.left() + 60.0, b.bottom() - 27.0), pos2(b.right() - 16.0, b.bottom() - 15.0));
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
                    bar(p, line, now / max, look.raised, ink);
                }
            }
            let rest: Vec<_> = s.facts.iter().filter(|f| gauge(&f.value).is_none()).collect();
            let cols = if ui.available_width() > 460.0 { 3 } else { 2 };
            let w = (ui.available_width() - 8.0 * (cols - 1) as f32) / cols as f32;
            for pair in rest.chunks(cols) {
                let (q, _) = ui.allocate_exact_size(vec2(ui.available_width(), 66.0), Sense::hover());
                for (i, f) in pair.iter().enumerate() {
                    let b = Rect::from_min_size(q.min + vec2(i as f32 * (w + 8.0), 0.0), vec2(w, 62.0));
                    let p = ui.painter();
                    p.rect_filled(b, 14.0, look.card);
                    p.text(pos2(b.left() + 27.0, b.center().y), Align2::CENTER_CENTER, fact_icon(f.icon), icons(26.0), look.accent);
                    label(p, pos2(b.left() + 52.0, b.center().y - 10.0), Align2::LEFT_CENTER, f.label, body(12.5), look.dim, w - 60.0);
                    label(p, pos2(b.left() + 52.0, b.center().y + 10.0), Align2::LEFT_CENTER, &f.value, bold(17.0), look.text, w - 60.0);
                }
            }
            if !s.bag.is_empty() {
                ui.add_space(8.0);
                let (q, _) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::hover());
                label(ui.painter(), q.left_center() + vec2(4.0, 0.0), Align2::LEFT_CENTER, if s.team.is_empty() { "Objets" } else { "Sac" }, title(18.0), look.text, 200.0);
            }
            for (name, n) in &s.bag {
                let (q, _) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::hover());
                let p = ui.painter();
                p.rect_filled(q, 11.0, look.card);
                label(p, q.left_center() + vec2(14.0, 0.0), Align2::LEFT_CENTER, &nice(name), body(15.0), look.text, q.width() - 80.0);
                if *n > 1 {
                    label(p, q.right_center() - vec2(14.0, 0.0), Align2::RIGHT_CENTER, &format!("×{n}"), bold(15.0), look.accent, 60.0);
                }
            }
        });
    }

    // --- Actions et image ---

    fn actions(&mut self, ui: &mut Ui, r: Rect, v: &View, images: &mut Images, out: &mut Vec<Action>) {
        let look = v.look;
        let on = v.game.is_some();
        let r = r.shrink(10.0);
        let mut y = r.top();
        let gap = 8.0;
        let p = ui.painter().clone();
        label(&p, pos2(r.left() + 4.0, y + 14.0), Align2::LEFT_CENTER, v.game.unwrap_or("MultiRust"), title(18.0), look.text, r.width() - 100.0);
        if on {
            label(&p, pos2(r.right() - 4.0, y + 14.0), Align2::RIGHT_CENTER, &super::span(v.played), bold(14.0), look.dim, 90.0);
        }
        y += 36.0;
        // Écran couché : la partie enregistrée à gauche, les commandes à droite.
        let side = r.width() > r.height() * 1.1;
        let half = (r.width() - gap) * 0.53;
        let (left, right) = if side {
            (Rect::from_min_size(r.min, vec2(half, r.height())), Rect::from_min_max(pos2(r.left() + half + gap, r.top()), r.max))
        } else {
            (r, r)
        };
        // Choix de l'emplacement, puis grande vignette.
        let shot = Rect::from_min_size(pos2(r.left(), y), vec2(left.width(), if side { r.bottom() - y - 58.0 - gap } else { (r.height() * 0.30).min(r.width() * 0.5) }));
        p.rect_filled(shot, 16.0, look.card);
        let used = v.slots.get(v.slot as usize).and_then(|s| s.as_ref());
        if let Some(s) = used && let Some(pic) = &s.picture {
            let t = images.get(ui.ctx(), &format!("état {}", v.slot), s.stamp(), false, || (pic.width, pic.height, pic.rgba.clone()));
            picture_rounded(&p, &t, shot, cover(t.resolution_vec2(), shot.size()), 16);
        }
        let strip = Rect::from_min_max(pos2(shot.left(), shot.bottom() - 34.0), shot.max);
        p.rect_filled(strip, CornerRadius { sw: 16, se: 16, ..Default::default() }, look.panel.gamma_multiply(0.82));
        label(&p, strip.left_center() + vec2(14.0, 0.0), Align2::LEFT_CENTER, &format!("Emplacement {}", v.slot), bold(14.5), look.text, 160.0);
        label(&p, strip.right_center() - vec2(14.0, 0.0), Align2::RIGHT_CENTER, &used.map_or("Vide".into(), |s| ago(s.age())), body(13.5), look.dim, 160.0);
        for (side, d) in [(icon::LEFT, 9), (icon::RIGHT, 1)] {
            let q = Rect::from_center_size(pos2(if d == 9 { shot.left() + 26.0 } else { shot.right() - 26.0 }, shot.center().y - 14.0), vec2(48.0, 64.0));
            p.circle_filled(q.center(), 18.0, look.panel.gamma_multiply(0.7));
            p.text(q.center(), Align2::CENTER_CENTER, side, icons(20.0), look.text);
            if ui.interact(q, ui.scope_id().with(side), Sense::click()).clicked() {
                out.push(Action::Slot((v.slot + d) % 10));
            }
        }
        y = shot.bottom() + gap;
        let mut grid = |out: &mut Vec<Action>, r: Rect, y: &mut f32, cols: usize, h: f32, list: Vec<(Tile, Option<Action>)>| {
            let w = (r.width() - gap * (cols - 1) as f32) / cols as f32;
            for (i, (t, a)) in list.into_iter().enumerate() {
                let q = Rect::from_min_size(pos2(r.left() + (i % cols) as f32 * (w + gap), *y + (i / cols) as f32 * (h + gap)), vec2(w, h));
                let hold = t.hold;
                let resp = tile(ui, q, &look, t);
                if (if hold { resp.is_pointer_button_down_on() } else { resp.clicked() }) && let Some(a) = a {
                    out.push(a);
                }
            }
            *y += h + gap;
        };
        let t = |icon, text, enabled| Tile { icon, text, on: false, enabled, hold: false };
        grid(out, left, &mut y, 2, 58.0, vec![
            (Tile { on: on, ..t(icon::SAVE, "Sauvegarder", on) }, Some(Action::Save(v.slot))),
            (t(icon::LOAD, "Charger", used.is_some()), Some(Action::Load(v.slot))),
        ]);
        let (top, r) = (r.top() + 36.0, right);
        if side {
            y = top;
        }
        // Les codes de triche que le joueur a gardés, à couper ou remettre d'un doigt.
        let list = v.cheats.map_or(&[][..], |c| &c.list);
        let codes = if list.is_empty() { 0.0 } else { 32.0 + 56.0 * list.len().min(3) as f32 };
        let rest = codes + if v.undo { 54.0 } else { 0.0 };
        let h = ((r.bottom() - y - gap - rest) / 2.0).clamp(46.0, 96.0);
        grid(out, r, &mut y, 3, h, vec![
            (Tile { hold: true, ..t(icon::BACK, "Reculer", on && v.now.bool("emu.rewind")) }, Some(Action::Rewind)),
            (Tile { on: v.paused, ..t(if v.paused { icon::PLAY } else { icon::PAUSE }, "Pause", on) }, Some(Action::Pause)),
            (Tile { on: v.fast, ..t(icon::FAST, "Accélérer", on) }, Some(Action::Fast)),
        ]);
        grid(out, r, &mut y, 3, h, vec![
            (t(icon::CAMERA, "Capture", on), Some(Action::Capture)),
            (Tile { on: v.muted, ..t(if v.muted { icon::MUTE } else { icon::SOUND }, "Son", true) }, Some(Action::Tune("audio.mute", Value::Bool(!v.muted)))),
            (t(icon::GEAR, "Menu", true), Some(Action::Menu)),
        ]);
        if v.undo {
            grid(out, r, &mut y, 1, 46.0, vec![(t(icon::BACK, "Annuler le chargement", true), Some(Action::UndoLoad))]);
        }
        if list.is_empty() || r.bottom() - y < 80.0 {
            return;
        }
        label(&p, pos2(r.left() + 4.0, y + 16.0), Align2::LEFT_CENTER, "Codes de triche", title(16.0), look.text, r.width());
        y += 32.0;
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_max(pos2(r.left(), y), r.max)));
        scroll().show(&mut child, |ui| {
            for (i, x) in list.iter().enumerate() {
                let (q, _) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::hover());
                let ico = if x.on { icon::CHECK } else { icon::WAND };
                if ui.push_id(i, |ui| tile(ui, q, &look, Tile { icon: ico, text: &x.name, on: x.on, enabled: true, hold: false })).inner.clicked() {
                    out.push(Action::Cheat(crate::cheats::Do::Switch(i)));
                }
            }
        });
    }

    fn look(&mut self, ui: &mut Ui, r: Rect, v: &View, out: &mut Vec<Action>) {
        let look = v.look;
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r.shrink(10.0)).id_salt(("image", self.pic as u8, self.family)));
        // Chaque sous-menu a son propre défilement.
        scroll().id_salt(("image", self.pic as u8, self.family)).show(&mut child, |ui| match self.pic {
            Pic::Home => self.look_home(ui, v, out),
            Pic::Style => {
                if back(ui, &look, "Style tout prêt") {
                    self.pic = Pic::Home;
                }
                let style = presets::style_now(v.now).map(|s| s.1);
                for (_, name, under, keys) in presets::STYLES {
                    if choice(ui, &look, icon::WAND, name, under, style == Some(*name)) {
                        out.extend(keys.iter().map(|(k, x)| Action::Tune(k, presets::style_value(x))));
                    }
                }
            }
            Pic::Frame => {
                if back(ui, &look, "Bordure") {
                    self.pic = Pic::Home;
                }
                for key in ["bezel.mode", "bezel.style"] {
                    let Some(d) = crate::options::OPTIONS.iter().find(|d| d.key == key) else { continue };
                    let emu_core::Kind::Choice(list) = d.kind else { continue };
                    if key == "bezel.style" {
                        if !matches!(v.now.text("bezel.mode"), "auto" | "builtin") {
                            continue;
                        }
                        head(ui, &look, d.label);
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
            (icon::WAND, "Style tout prêt", presets::style_now(v.now).map_or("À ma façon", |s| s.1), Pic::Style),
            (icon::BRUSH, "Shader", shader, Pic::Shader),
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
    }

    fn look_shader(&mut self, ui: &mut Ui, v: &View, out: &mut Vec<Action>) {
        let look = v.look;
        const LOVED: usize = usize::MAX;
        if back(ui, &look, "Shader") {
            self.pic = Pic::Home;
        }
        // D'abord l'écran d'époque de cette console.
        let family = self.family.unwrap_or_else(|| presets::family_of(v.system).unwrap_or(0));
        let group = presets::FAMILIES.get(family).map(|f| f.group);
        let mut top: Vec<_> = presets::GROUPS.iter().map(|g| (g.0, group == Some(g.0))).collect();
        top.push(("Favoris", family == LOVED));
        if let Some(i) = chips(ui, &look, "groupe", &top) {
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
            note(ui, &look, if family == LOVED { "Les favoris se choisissent dans le menu, avec l'étoile." } else { "Ces shaders ne sont pas installés." });
        }
        for (path, name, under) in list {
            let ico = if v.favorites.iter().any(|f| f == path) { icon::STAR } else { icon::BRUSH };
            if choice(ui, &look, ico, name, under, now == path) {
                out.push(Action::Tune("shader.enabled", Value::Bool(true)));
                out.push(Action::Tune("shader.preset", Value::Text(path.into())));
            }
        }
    }
}

fn head(ui: &mut Ui, look: &Look, text: &str) {
    let (q, _) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::hover());
    label(ui.painter(), q.left_bottom() + vec2(4.0, -4.0), Align2::LEFT_BOTTOM, text, title(16.0), look.text, q.width());
}
fn note(ui: &mut Ui, look: &Look, text: &str) {
    let g = ui.painter().layout(text.into(), body(14.0), look.dim, ui.available_width() - 12.0);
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
fn chips(ui: &mut Ui, look: &Look, id: &str, list: &[(&str, bool)]) -> Option<usize> {
    let (left, width) = (ui.cursor().left(), ui.available_width());
    let mut hit = None;
    let (mut x, mut row) = (0.0, None::<Rect>);
    for (i, (name, on)) in list.iter().enumerate() {
        let g = ui.painter().layout_no_wrap(name.to_string(), bold(14.0), Color32::WHITE);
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

fn scroll() -> egui::ScrollArea {
    egui::ScrollArea::vertical().auto_shrink([false; 2])
        .scroll_source(egui::scroll_area::ScrollSource { drag: egui::scroll_area::DragScroll::Always, ..Default::default() })
}

fn fact_icon(i: Icon) -> &'static str {
    match i {
        Icon::Heart => icon::HEART, Icon::Money => icon::MONEY, Icon::Time => icon::CLOCK, Icon::Badge => icon::BADGE,
        Icon::Book => icon::BOOK, Icon::Key => icon::KEY, Icon::Star => icon::STAR, Icon::Place => icon::PLACE,
        Icon::Life => icon::LIFE, Icon::Energy => icon::ENERGY, Icon::Ammo => icon::AMMO, Icon::Bomb => icon::BOMB, Icon::Coin => icon::COIN, Icon::Ring => icon::RING,
    }
}

/// Les vieux jeux écrivent tout en capitales : « PALLET TOWN » devient « Pallet Town ».
fn nice(t: &str) -> String {
    if t.chars().any(char::is_lowercase) {
        return t.into();
    }
    let mut first = true;
    t.chars().map(|c| {
        let c = if first { c } else { c.to_lowercase().next().unwrap_or(c) };
        first = matches!(c, ' ' | '-' | '.');
        c
    }).collect()
}

/// Fiche d'un Pokémon : portrait, nom, niveau, vie, types.
fn card(ui: &Ui, r: Rect, look: &Look, m: &Monster, images: &mut Images, name: &str, wide: bool) {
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
    let level = format!("N. {}", m.level);
    let hp = format!("{} / {}", m.hp, m.hp_max);
    let (x, w) = if wide { (pic.right() + 12.0, r.right() - pic.right() - 26.0) } else { (r.left() + 12.0, r.width() - 24.0) };
    let mut y = if wide { r.center().y - 36.0 } else { r.bottom() - 62.0 };
    let lw = label(&p, pos2(x + w, y), Align2::RIGHT_CENTER, &level, bold(13.5), look.dim, 60.0);
    label(&p, pos2(x, y), Align2::LEFT_CENTER, &nice(&m.name), bold(if wide { 18.0 } else { 15.0 }), look.text, w - lw - 8.0);
    y += if wide { 24.0 } else { 18.0 };
    bar(&p, Rect::from_min_size(pos2(x, y - 4.0), vec2(w, 8.0)), k, mix(look.card, Color32::BLACK, 0.35), life(k));
    y += if wide { 17.0 } else { 15.0 };
    label(&p, pos2(x, y), Align2::LEFT_CENTER, &hp, bold(12.5), look.text, w * 0.6);
    if let Some(s) = m.status {
        label(&p, pos2(x + w, y), Align2::RIGHT_CENTER, s, bold(12.5), if m.hp == 0 { BAD } else { WARN }, w * 0.4);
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
    label(&p, r.min + vec2(14.0, if wide { r.height() * 0.32 } else { 22.0 }), Align2::LEFT_CENTER, &nice(&a.name), bold(17.0), ink, r.width() - if wide { 110.0 } else { 26.0 });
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
            p.text(b.center(), Align2::CENTER_CENTER, times(q), bold(14.0), good);
        }
    }
}

