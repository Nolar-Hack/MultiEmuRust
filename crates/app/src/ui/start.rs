//! Accueil sans jeu : les derniers joués, puis une étagère par dossier.

use super::{Action, BrowseFor, Images, TextFor, WARN, ago, backdrop, blurred, bold, body, icon, icons, label, mix, picture_rounded, span, tile, title, Tile};
use super::menu::{Key, View, cover};
use crate::library::{Library, letter};
use egui::{Align2, Color32, CornerRadius, Rect, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};
use std::collections::HashMap;

/// Pages du menu où mène l'accueil.
#[derive(Clone, Copy, PartialEq)]
pub enum Go { Settings, Games, Ask(TextFor) }

#[derive(Clone, Copy, PartialEq, Eq, Hash, Default, Debug)]
pub enum Tab { #[default] Home, Loved, Shelf(usize), Found, Add }

#[derive(Default)]
pub struct Start {
    pub tab: Tab,
    /// Jeu choisi sur chaque étagère.
    at: HashMap<Tab, usize>,
    /// Bouton du haut, s'il a la main.
    head: Option<usize>,
    /// Ligne de la petite fenêtre ouverte sur un jeu.
    pop: Option<usize>,
    follow: bool,
    /// Le bandeau « Reprendre » de l'étagère a la main.
    last: bool,
    slid: bool,
    pub find: String,
    list: Vec<(usize, usize)>,
}

/// Jeu mis en avant, pour l'écran du bas.
pub struct Choice<'a> { pub dir: &'a str, pub rank: Option<usize>, pub source: &'a str, pub name: &'a str, pub system: &'static str, pub shelf: &'a str }

const HEAD: [(&str, &str); 4] = [(icon::SEARCH, "Chercher"), (icon::FOLDER, "Mes jeux"), (icon::GEAR, "Réglages"), (icon::QUIT, "Quitter")];

/// Taille d'une case, selon la forme des boîtes de cette console.
fn cell(tab: Tab, l: &Library) -> Vec2 {
    match tab {
        Tab::Shelf(i) => match l.shelves.get(i).map_or("", |s| s.system) {
            "snes" if !l.shelves[i].name.starts_with("Super Famicom") => vec2(190.0, 138.0),
            "gb" | "gbc" | "gba" => vec2(150.0, 150.0),
            _ => vec2(126.0, 172.0),
        },
        _ => vec2(146.0, 158.0),
    }
}

impl Start {
    /// Le jeu qu'on vient de quitter est le premier de la liste.
    pub fn top(&mut self) {
        self.at.insert(Tab::Home, 0);
        self.follow = true;
    }
    pub fn card(&self) -> usize {
        self.at.get(&Tab::Home).copied().unwrap_or(0)
    }

    fn tabs(&self, l: &Library) -> Vec<Tab> {
        let mut t = vec![Tab::Home];
        if !self.find.is_empty() { t.push(Tab::Found) }
        if l.all().any(|a| l.loves(a)) { t.push(Tab::Loved) }
        t.extend((0..l.shelves.len()).map(Tab::Shelf));
        if l.shelves.is_empty() { t.push(Tab::Add) }
        t
    }

    fn games(&self, l: &Library) -> Vec<(usize, usize)> {
        match self.tab {
            Tab::Shelf(i) => (0..l.shelves.get(i).map_or(0, |s| s.games.len())).map(|g| (i, g)).collect(),
            Tab::Loved => l.favorites(),
            Tab::Found => l.search(&self.find),
            _ => vec![],
        }
    }

    pub fn choice<'a>(&self, l: &'a Library, recents: &'a [crate::recents::Recent]) -> Option<Choice<'a>> {
        if self.tab == Tab::Home {
            let r = recents.get(self.card())?;
            return Some(Choice { dir: "", rank: Some(self.card()), source: r.path.to_str()?, name: &r.name, system: r.system.map_or("", |s| s.0), shelf: r.system.map_or("", |s| s.1) });
        }
        let &(s, g) = self.list.get(self.at.get(&self.tab).copied().unwrap_or(0))?;
        let (shelf, game) = (l.shelves.get(s)?, l.shelves.get(s)?.games.get(g)?);
        Some(Choice { dir: &shelf.dir, rank: None, source: &game.source, name: &game.name, system: shelf.system, shelf: &shelf.name })
    }

    /// Lettres présentes dans la liste, et celle du jeu choisi.
    pub fn letters(&self, l: &Library) -> (Vec<char>, char) {
        let name = |a: &(usize, usize)| l.shelves.get(a.0).and_then(|s| s.games.get(a.1)).map_or('#', |g| letter(&g.name));
        let mut all: Vec<char> = self.list.iter().map(name).collect();
        let now = all.get(self.at.get(&self.tab).copied().unwrap_or(0)).copied().unwrap_or('#');
        all.sort();
        all.dedup();
        (if self.list.len() > 20 { all } else { vec![] }, now)
    }
    pub fn jump(&mut self, l: &Library, c: char) {
        if let Some(i) = self.list.iter().position(|a| l.shelves.get(a.0).and_then(|s| s.games.get(a.1)).is_some_and(|g| letter(&g.name) == c)) {
            self.at.insert(self.tab, i);
            (self.follow, self.head, self.pop, self.last) = (true, None, None, false);
        }
    }

    pub fn found(&mut self, text: String) {
        self.find = text;
        self.tab = if self.find.is_empty() { Tab::Home } else { Tab::Found };
        self.at.remove(&Tab::Found);
        (self.follow, self.slid, self.head, self.pop) = (true, true, None, None);
    }

    fn turn(&mut self, tab: Tab) {
        self.tab = tab;
        // En arrivant sur une console, A reprend la dernière partie.
        self.last = true;
        (self.follow, self.slid, self.pop) = (true, true, None);
        if self.head.is_some() { self.head = None }
    }

    pub fn show(&mut self, ui: &mut Ui, v: &View, mut key: Option<Key>, images: &mut Images, out: &mut Vec<Action>) -> Option<Go> {
        let (all, look, l) = (ui.ctx().content_rect(), &v.look, v.library);
        let mut go = None;
        let tabs = self.tabs(l);
        if !tabs.contains(&self.tab) {
            self.tab = Tab::Home;
        }
        // Rien de joué encore : autant montrer les jeux.
        if self.tab == Tab::Home && v.recents.is_empty() && tabs.len() > 1 && key.is_none() && !self.at.contains_key(&Tab::Add) {
            self.at.insert(Tab::Add, 0);
            self.turn(tabs[1]);
        }
        self.list = self.games(l);
        let count = if self.tab == Tab::Home { v.recents.len() } else { self.list.len() };
        let at = self.at.entry(self.tab).or_default();
        *at = (*at).min(count.saturating_sub(1));
        let mut at = *at;
        let last = match self.tab {
            Tab::Shelf(i) => v.lasts.get(i).and_then(|l| l.as_ref()).filter(|l| l.0 < count),
            _ => None,
        };
        self.last &= last.is_some();
        if let Some((i, _)) = last.filter(|_| self.last) {
            at = *i;
        }
        let (mut play, mut love, mut pushed) = (false, false, None);

        // La petite fenêtre passe avant tout le reste.
        let pop_key = if self.pop.is_some() { key.take() } else { None };

        let pad = if all.width() < 500.0 { 16.0 } else { 30.0 };
        let area = all.shrink2(vec2(pad, 22.0));
        let size = cell(self.tab, l);
        let gap = 14.0;
        let cols = (((area.width() + gap) / (size.x + gap)) as usize).max(2);
        if let Some(k) = key {
            self.follow = true;
            let here = tabs.iter().position(|t| *t == self.tab).unwrap_or(0);
            let row = if self.tab == Tab::Home { usize::MAX } else { cols };
            match (k, self.head) {
                (Key::Prev, _) => { self.turn(tabs[(here + tabs.len() - 1) % tabs.len()]); return None }
                (Key::Next, _) => { self.turn(tabs[(here + 1) % tabs.len()]); return None }
                (Key::Back, None) if self.tab != Tab::Home => { self.turn(Tab::Home); return None }
                (Key::Back | Key::Down, Some(_)) => self.head = None,
                (Key::Left, Some(i)) => self.head = Some(i.saturating_sub(1)),
                (Key::Right, Some(i)) => self.head = Some((i + 1).min(HEAD.len() - 1)),
                (Key::Ok, Some(i)) => pushed = Some(i),
                (Key::Up, None) if self.last => self.head = Some(1),
                (Key::Down, None) if self.last => (self.last, at) = (false, 0),
                (Key::Left | Key::Right, None) if self.last => {}
                (Key::Up, None) if at < row && last.is_some() => {
                    self.last = true;
                    at = last.map_or(0, |l| l.0);
                }
                (Key::Up, None) if at < row || count == 0 => self.head = Some(1),
                (Key::Up, None) => at -= row,
                (Key::Down, None) if row < count => if at + row < count { at += row } else if at / row < (count - 1) / row { at = count - 1 },
                (Key::Left, None) => at = at.saturating_sub(1),
                (Key::Right, None) => at = (at + 1).min(count.saturating_sub(1)),
                (Key::Ok, None) if self.tab == Tab::Add => out.push(Action::AddRoot),
                (Key::Ok, None) => play = true,
                (Key::Alt, None) => love = true,
                (Key::Reset, None) if count > 0 => self.pop = Some(0),
                _ => {}
            }
        }
        self.at.insert(self.tab, at);

        let p = ui.painter().clone();
        let chosen = v.recents.get(at).filter(|_| self.tab == Tab::Home);
        let back = match chosen {
            Some(r) => r.picture.as_ref().map(|img| blurred(images, ui.ctx(), img)),
            None => self.list.get(at).and_then(|&(s, g)| {
                let (s, g) = (&l.shelves[s], &l.shelves[s].games[g]);
                let f = v.covers.file(s.system, &g.name)?;
                Some(images.haze(ui.ctx(), &format!("{}/{}", s.system, g.name), &f))
            }),
        };
        backdrop(&p, all, None, look, back.as_ref());

        // En haut : le nom, puis les boutons de l'application.
        p.text(area.min + vec2(0.0, 14.0), Align2::LEFT_CENTER, icon::PAD, icons(26.0), look.accent);
        p.text(area.min + vec2(36.0, 14.0), Align2::LEFT_CENTER, "MultiRust", title(23.0), look.text);
        let named = area.width() > 720.0;
        let mut x = area.right();
        for (i, (ico, text)) in HEAD.into_iter().enumerate().rev() {
            let w = if named { p.layout_no_wrap(text.into(), bold(14.0), look.text).size().x + 50.0 } else { 46.0 };
            let b = Rect::from_min_size(pos2(x - w, area.top() - 8.0), vec2(w, 44.0));
            x -= w + 8.0;
            if tile(ui, b, look, Tile { icon: ico, text: if named { text } else { "" }, on: self.head == Some(i), enabled: true, hold: false }).clicked() {
                pushed = Some(i);
            }
        }
        if let Some((done, total)) = v.covers.progress() {
            label(&p, pos2(area.left() + 170.0, area.top() + 15.0), Align2::LEFT_CENTER, &format!("Jaquettes : {done} / {total}"), body(13.0), look.dim, (x - area.left() - 190.0).max(10.0));
        }

        let turned = self.strip(ui, Rect::from_min_size(pos2(area.left(), area.top() + 46.0), vec2(area.width(), 48.0)), &tabs, v);
        let room = Rect::from_min_max(pos2(area.left(), area.top() + 108.0), pos2(area.right(), area.bottom() - 14.0));
        let hint = match (self.head, self.tab) {
            (Some(_), _) => "A : choisir      B : revenir aux jeux",
            (_, Tab::Add) => "A : choisir un dossier",
            (_, Tab::Home) => "A : jouer      X : options      L1 R1 : consoles",
            _ => "A : jouer      X : options et réglages      Y : favori      L1 R1 : consoles",
        };
        label(&p, pos2(area.left() + 2.0, area.bottom() + 2.0), Align2::LEFT_CENTER, hint, body(12.5), look.dim, area.width());

        match self.tab {
            Tab::Add => if self.welcome(ui, room, v) { out.push(Action::AddRoot) },
            Tab::Home if v.recents.is_empty() => { p.text(room.center(), Align2::CENTER_CENTER, "Les jeux auxquels vous jouez apparaîtront ici.", body(16.0), look.dim); }
            Tab::Home => play |= self.home(ui, room, v, at, images, out),
            _ => play |= self.grid(ui, room, v, at, (cols, size, gap), last, images),
        }

        let at = self.at.get(&self.tab).copied().unwrap_or(0);
        let source = self.choice(l, v.recents).map(|c| c.source.to_string());
        if play && let Some(s) = &source {
            out.push(Action::Play(s.clone(), vec![]));
        }
        if love && let Some(a) = self.list.get(at) {
            out.push(Action::Love(*a));
        }
        if self.pop.is_some() && let Some(s) = source {
            self.menu(ui, all, v, &s, at, pop_key, out);
        }
        match pushed {
            Some(0) => go = Some(Go::Ask(TextFor::Game)),
            Some(1) => go = Some(Go::Games),
            Some(2) => go = Some(Go::Settings),
            Some(_) => out.push(Action::Quit),
            None => {}
        }
        // L'étagère touchée s'ouvre à l'image suivante : la liste et la position dessinées ici sont celles de l'ancienne.
        if let Some(t) = turned {
            self.turn(t);
            ui.ctx().request_repaint();
        }
        go
    }

    fn art(&self, ui: &Ui, v: &View, r: &crate::recents::Recent, images: &mut Images) -> Option<egui::TextureHandle> {
        let id = r.system?.0;
        let f = v.covers.file(id, &r.name)?;
        Some(images.art(ui.ctx(), &format!("jaquette {id}/{}", r.name), &f))
    }

    /// Les étagères, qui défilent de côté.
    fn strip(&mut self, ui: &mut Ui, r: Rect, tabs: &[Tab], v: &View) -> Option<Tab> {
        let look = &v.look;
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r).id_salt("étagères"));
        let (slid, mut to) = (std::mem::take(&mut self.slid), None);
        egui::ScrollArea::horizontal().id_salt("étagères").auto_shrink([false; 2]).scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .scroll_source(egui::scroll_area::ScrollSource { drag: egui::scroll_area::DragScroll::Always, ..Default::default() })
            .show(&mut child, |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                ui.horizontal(|ui| for t in tabs {
                    let (ico, name) = match t {
                        Tab::Home => (icon::HOME, "Accueil".to_string()),
                        Tab::Loved => (icon::STAR, "Favoris".into()),
                        Tab::Found => (icon::SEARCH, format!("« {} »", self.find)),
                        Tab::Add => (icon::PLUS, "Ajouter mes jeux".into()),
                        Tab::Shelf(i) => (icon::PAD, v.library.shelves[*i].name.clone()),
                    };
                    let g = ui.painter().layout_no_wrap(name.clone(), bold(14.0), look.text);
                    let (b, resp) = ui.allocate_exact_size(vec2(g.size().x + 54.0, r.height()), Sense::click());
                    let on = *t == self.tab;
                    if on && slid { ui.scroll_to_rect(b.expand2(vec2(120.0, 0.0)), None) }
                    let ink = if on { look.over(look.accent) } else { look.text };
                    let p = ui.painter();
                    p.rect_filled(b, 14.0, if on { look.accent } else if resp.hovered() { look.raised } else { look.card });
                    p.text(pos2(b.left() + 24.0, b.center().y), Align2::CENTER_CENTER, ico, icons(18.0), if on { ink } else { look.accent });
                    p.galley_with_override_text_color(pos2(b.left() + 42.0, b.center().y - g.size().y / 2.0), g, ink);
                    if resp.clicked() { to = Some(*t) }
                });
            });
        to
    }

    /// Premier pas : aucun dossier choisi.
    fn welcome(&mut self, ui: &mut Ui, r: Rect, v: &View) -> bool {
        let (look, p) = (&v.look, ui.painter().clone());
        let c = r.center() - vec2(0.0, 30.0);
        p.text(c - vec2(0.0, 92.0), Align2::CENTER_CENTER, icon::PAD, icons(76.0), look.accent);
        let busy = v.library.busy();
        p.text(c - vec2(0.0, 24.0), Align2::CENTER_CENTER, if busy { "Recherche des jeux…" } else { "Tous vos jeux, ici" }, title(30.0), look.text);
        let names: Vec<_> = crate::game::systems().map(|s| s.info.name).collect();
        let g = p.layout(format!("Choisissez le dossier qui contient vos jeux : chaque sous-dossier deviendra une étagère, avec ses propres réglages.\n{}", names.join("  ·  ")), body(14.5), look.dim, r.width().min(640.0));
        let h = g.size().y;
        p.galley(pos2(c.x - g.size().x / 2.0, c.y + 6.0), g, look.dim);
        let b = Rect::from_center_size(pos2(c.x, c.y + h + 50.0), vec2(280.0, 54.0));
        !busy && tile(ui, b, look, Tile { icon: icon::FOLDER, text: "Choisir un dossier", on: true, enabled: true, hold: false }).clicked()
    }

    /// La dernière partie en grand, les précédentes dessous.
    fn home(&mut self, ui: &mut Ui, area: Rect, v: &View, at: usize, images: &mut Images, out: &mut Vec<Action>) -> bool {
        let (look, list, p) = (&v.look, v.recents, ui.painter().clone());
        let Some(r) = list.get(at) else { return false };
        let (mut play, mut fresh) = (false, false);
        let tall = area.height() > area.width();
        let card = (area.height() * 0.28).clamp(84.0, 150.0);
        let row = Rect::from_min_max(pos2(area.left(), area.bottom() - card - 6.0), pos2(area.right(), area.bottom() - 6.0));
        let hero = Rect::from_min_max(area.min, pos2(area.right(), row.top() - 18.0));

        let (shot, side) = if tall {
            let h = (hero.height() - 170.0).max(80.0);
            (Rect::from_min_size(hero.min, vec2(hero.width(), h)), Rect::from_min_max(pos2(hero.left(), hero.top() + h + 14.0), hero.max))
        } else {
            let w = (hero.height() * 1.5).min(hero.width() * 0.52);
            (Rect::from_min_max(pos2(hero.right() - w, hero.top()), hero.max), Rect::from_min_max(hero.min, pos2(hero.right() - w - 26.0, hero.bottom())))
        };
        p.rect_filled(shot.translate(vec2(0.0, 5.0)), 20.0, Color32::from_black_alpha(90));
        p.rect_filled(shot, 20.0, look.card);
        match &r.picture {
            Some(img) => {
                let t = images.picture(ui.ctx(), &format!("jeu {}", r.path.display()), img);
                picture_rounded(&p, &t, shot, cover(t.resolution_vec2(), shot.size()), 20);
            }
            None => match self.art(ui, v, r, images) {
                Some(t) => { let k = (shot.width() / t.resolution_vec2().x).min(shot.height() / t.resolution_vec2().y) * 0.94; picture_rounded(&p, &t, Rect::from_center_size(shot.center(), t.resolution_vec2() * k), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), 10); }
                None => { p.text(shot.center(), Align2::CENTER_CENTER, icon::PAD, icons(64.0), look.raised); }
            },
        }
        play |= ui.interact(shot, egui::Id::unique("grande image"), Sense::click()).clicked();

        let mut y = side.top();
        if let Some((_, name)) = r.system {
            p.text(pos2(side.left(), y), Align2::LEFT_TOP, name, bold(14.0), look.accent);
            y += 24.0;
        }
        let mut job = egui::text::LayoutJob::simple(clean(&r.name), title(if tall { 24.0 } else { 30.0 }), look.text, side.width());
        job.wrap.max_rows = 2;
        let g = p.layout_job(job);
        let h = g.size().y;
        p.galley(pos2(side.left(), y), g, look.text);
        y += h + 8.0;
        // Avec un second écran, c'est lui qui les donne.
        if !v.helped {
            let mut facts = vec![];
            if r.played >= 60 { facts.push(format!("{} de jeu", span(r.played))) }
            if let Some(a) = r.age { facts.push(ago(a)) }
            if r.moments > 0 { facts.push(format!("{} moment{}", r.moments, if r.moments > 1 { "s" } else { "" })) }
            label(&p, pos2(side.left(), y), Align2::LEFT_TOP, &facts.join("  ·  "), body(14.5), look.dim, side.width());
        }

        let bw = (side.width().min(420.0) - 10.0) / 2.0;
        let place = pos2(side.left(), side.bottom() - 56.0);
        let main = Rect::from_min_size(place, vec2(if r.resumes { bw } else { side.width().min(260.0) }, 54.0));
        play |= tile(ui, main, look, Tile { icon: icon::PLAY, text: if r.resumes { "Reprendre" } else { "Jouer" }, on: true, enabled: true, hold: false }).clicked();
        if self.head.is_none() {
            ui.painter().rect_stroke(main.expand(3.0), 17.0, Stroke::new(2.0, look.text), StrokeKind::Outside);
        }
        if r.resumes {
            fresh |= tile(ui, Rect::from_min_size(place + vec2(bw + 10.0, 0.0), vec2(bw, 54.0)), look, Tile { icon: icon::RESET, text: "Depuis le début", on: false, enabled: true, hold: false }).clicked();
        }

        let cw = card * 1.32;
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(row.expand2(vec2(0.0, 5.0))).id_salt("derniers jeux"));
        let follow = std::mem::take(&mut self.follow);
        egui::ScrollArea::horizontal().id_salt("derniers jeux").auto_shrink([false; 2])
            .scroll_source(egui::scroll_area::ScrollSource { drag: egui::scroll_area::DragScroll::Always, ..Default::default() })
            .show(&mut child, |ui| {
                let (space, _) = ui.allocate_exact_size(vec2(list.len() as f32 * (cw + 12.0), row.height() + 8.0), Sense::hover());
                for (i, r) in list.iter().enumerate() {
                    let b = Rect::from_min_size(space.min + vec2(5.0 + i as f32 * (cw + 12.0), 5.0), vec2(cw, card));
                    let on = i == at;
                    if on && follow { ui.scroll_to_rect(b.expand2(vec2(cw * 0.6, 0.0)), None) }
                    if !ui.is_rect_visible(b) { continue }
                    let resp = ui.interact(b, egui::Id::unique(("jeu", i)), Sense::click());
                    let grow = ui.ctx().animate_bool_with_time(resp.id.with("choisi"), on, 0.12);
                    let p = ui.painter();
                    p.rect_filled(b, 14.0, look.card);
                    match &r.picture {
                        Some(img) => {
                            let t = images.picture(ui.ctx(), &format!("jeu {}", r.path.display()), img);
                            picture_rounded(p, &t, b, cover(t.resolution_vec2(), b.size()), 14);
                        }
                        None => match self.art(ui, v, r, images) {
                            Some(t) => picture_rounded(p, &t, b, cover(t.resolution_vec2(), b.size()), 14),
                            None => { p.text(b.center() - vec2(0.0, 10.0), Align2::CENTER_CENTER, icon::PAD, icons(30.0), look.dim); }
                        },
                    }
                    let foot = Rect::from_min_max(pos2(b.left(), b.bottom() - 24.0), b.max);
                    p.rect_filled(foot, CornerRadius { sw: 14, se: 14, ..Default::default() }, look.panel.gamma_multiply(0.88));
                    label(p, foot.center(), Align2::CENTER_CENTER, &clean(&r.name), bold(12.0), if on { look.text } else { look.dim }, cw - 14.0);
                    if grow > 0.0 {
                        p.rect_stroke(b, 14.0, Stroke::new(3.0 * grow, look.accent), StrokeKind::Outside);
                    }
                    if resp.clicked() {
                        play |= on && self.head.is_none();
                        self.at.insert(Tab::Home, i);
                        self.head = None;
                    }
                }
            });
        if fresh {
            out.push(Action::Fresh(at));
        }
        play
    }

    /// Les jeux d'une étagère. Vrai si l'on touche celui qui est déjà choisi.
    #[allow(clippy::too_many_arguments)]
    fn grid(&mut self, ui: &mut Ui, r: Rect, v: &View, at: usize, (cols, size, gap): (usize, Vec2, f32), last: Option<&(usize, crate::recents::Recent)>, images: &mut Images) -> bool {
        let (look, l) = (&v.look, v.library);
        if self.list.is_empty() {
            let t = if self.tab == Tab::Found { "Aucun jeu ne porte ce nom." } else { "Aucun jeu ici." };
            ui.painter().text(r.center(), Align2::CENTER_CENTER, t, body(16.0), look.dim);
            return false;
        }
        let (w, high) = ((r.width() + gap) / cols as f32 - gap, size.y + 30.0);
        let img = vec2(w, size.y);
        let (mut play, mut budget, mut used) = (false, 3, vec![]);
        let follow = std::mem::take(&mut self.follow);
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r).id_salt(("grille", self.tab)));
        child.set_clip_rect(r.expand2(vec2(6.0, 0.0)));
        egui::ScrollArea::vertical().id_salt(("grille", self.tab)).auto_shrink([false; 2])
            .scroll_source(egui::scroll_area::ScrollSource { drag: egui::scroll_area::DragScroll::Always, ..Default::default() })
            .show(&mut child, |ui| {
                let rows = self.list.len().div_ceil(cols);
                if let Some((i, game)) = last {
                    let (b, resp) = ui.allocate_exact_size(vec2(r.width(), 96.0), Sense::click());
                    if self.last && follow { ui.scroll_to_rect(b.expand(20.0), None) }
                    self.banner(ui, b.shrink2(vec2(0.0, 5.0)), v, game, images);
                    if resp.clicked() {
                        play = true;
                        self.at.insert(self.tab, *i);
                        (self.last, self.head) = (true, None);
                    }
                }
                let (space, _) = ui.allocate_exact_size(vec2(r.width(), rows as f32 * (high + 10.0) + 8.0), Sense::hover());
                let top = ((ui.clip_rect().top() - space.top()) / (high + 10.0)).max(0.0) as usize * cols;
                if follow && !self.last {
                    let y = space.top() + (at / cols) as f32 * (high + 10.0);
                    ui.scroll_to_rect(Rect::from_min_size(pos2(space.left(), y - 14.0), vec2(1.0, high + 34.0)), None);
                }
                for (i, &(s, g)) in self.list.iter().enumerate().skip(top).take(cols * ((r.height() / high) as usize + 3)) {
                    let b = Rect::from_min_size(space.min + vec2((i % cols) as f32 * (w + gap), 5.0 + (i / cols) as f32 * (high + 10.0)), vec2(w, high));
                    if !ui.is_rect_visible(b) { continue }
                    let (shelf, game) = (&l.shelves[s], &l.shelves[s].games[g]);
                    let on = i == at && self.head.is_none() && !self.last;
                    let resp = ui.interact(b, egui::Id::unique(("rayon", i)), Sense::click());
                    let grow = ui.ctx().animate_bool_with_time(resp.id.with("choisi"), on, 0.12);
                    let p = ui.painter();
                    let case = Rect::from_min_size(b.min, img);
                    let mut frame = case;
                    let name = format!("jaquette {}/{}", shelf.system, game.name);
                    let file = v.covers.file(shelf.system, &game.name).filter(|_| images.has(&name, 0) || budget > 0);
                    if let Some(f) = &file {
                        budget -= !images.has(&name, 0) as i32;
                        let t = images.art(ui.ctx(), &name, f);
                        // La boîte entière, posée sur l'étagère.
                        let k = (img.x / t.resolution_vec2().x).min(img.y / t.resolution_vec2().y);
                        let q = t.resolution_vec2() * k;
                        frame = Rect::from_min_size(pos2(case.center().x - q.x / 2.0, case.bottom() - q.y), q);
                        p.rect_filled(frame.translate(vec2(0.0, 4.0)), 9.0, Color32::from_black_alpha(90));
                        picture_rounded(p, &t, frame, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), 9);
                        used.push(name);
                    } else {
                        p.rect_filled(case, 12.0, look.card);
                        p.text(case.center_top() + vec2(0.0, 34.0), Align2::CENTER_CENTER, icon::PAD, icons(26.0), mix(look.card, look.accent, 0.7));
                        let mut job = egui::text::LayoutJob::simple(clean(&game.name), bold(14.0), look.text, w - 18.0);
                        (job.wrap.max_rows, job.halign) = (4, egui::Align::Center);
                        let t = p.layout_job(job);
                        p.galley(pos2(case.center().x, case.center().y + 14.0 - t.size().y / 2.0), t, look.text);
                    }
                    if l.loves((s, g)) {
                        let c = frame.right_top() + vec2(-14.0, 14.0);
                        p.circle_filled(c, 11.0, look.panel.gamma_multiply(0.85));
                        p.text(c, Align2::CENTER_CENTER, icon::STAR, icons(13.0), WARN);
                    }
                    if grow > 0.0 {
                        p.rect_stroke(frame, if file.is_some() { 9.0 } else { 12.0 }, Stroke::new(3.0 * grow, look.accent), StrokeKind::Outside);
                    }
                    if file.is_some() { label(p, pos2(b.center().x, b.bottom() - 13.0), Align2::CENTER_CENTER, &clean(&game.name), bold(12.5), if on { look.text } else { look.dim }, w - 4.0); }
                    if resp.clicked() {
                        play |= on;
                        self.at.insert(self.tab, i);
                        (self.head, self.last) = (None, false);
                    }
                }
            });
        images.trim("jaquette ", &used, 140);
        images.trim("flou ", &[], 40);
        play
    }

    /// La dernière partie sur cette console.
    fn banner(&self, ui: &Ui, b: Rect, v: &View, game: &crate::recents::Recent, images: &mut Images) {
        let (look, p) = (&v.look, ui.painter());
        let on = self.last && self.head.is_none();
        p.rect_filled(b, 16.0, if on { look.raised } else { look.card });
        let shot = Rect::from_min_size(b.min + vec2(6.0, 6.0), vec2((b.height() - 12.0) * 1.4, b.height() - 12.0));
        let seen = match &game.picture {
            Some(img) => Some(images.picture(ui.ctx(), &format!("jeu {}", game.path.display()), img)),
            None => self.art(ui, v, game, images),
        };
        match seen {
            Some(t) => picture_rounded(p, &t, shot, cover(t.resolution_vec2(), shot.size()), 11),
            None => { p.text(shot.center(), Align2::CENTER_CENTER, icon::PAD, icons(30.0), look.dim); }
        }
        let c = pos2(b.right() - 40.0, b.center().y);
        p.circle_filled(c, 23.0, look.accent);
        p.text(c, Align2::CENTER_CENTER, icon::PLAY, icons(22.0), look.over(look.accent));
        let (x, w) = (shot.right() + 18.0, c.x - 40.0 - shot.right());
        let mut top = if game.resumes { "Reprendre" } else { "Rejouer" }.to_string();
        if let Some(a) = game.age { top += &format!("  ·  {}", ago(a)) }
        if !v.helped && game.played >= 60 { top += &format!("  ·  {} de jeu", span(game.played)) }
        label(p, pos2(x, b.center().y - 14.0), Align2::LEFT_CENTER, &top, bold(13.5), look.accent, w);
        label(p, pos2(x, b.center().y + 12.0), Align2::LEFT_CENTER, &clean(&game.name), title(20.0), look.text, w);
        if on {
            p.rect_stroke(b, 16.0, Stroke::new(3.0, look.accent), StrokeKind::Outside);
        }
    }

    /// Ce qu'on peut faire d'un jeu.
    #[allow(clippy::too_many_arguments)]
    fn menu(&mut self, ui: &mut Ui, all: Rect, v: &View, source: &str, at: usize, key: Option<Key>, out: &mut Vec<Action>) {
        let look = &v.look;
        let Some(c) = self.choice(v.library, v.recents) else { return self.pop = None };
        let loved = self.list.get(at).is_some_and(|a| v.library.loves(*a));
        let folder = format!("Régler tout le dossier « {} »", c.shelf);
        let mut rows: Vec<(&str, &str, u8)> = vec![(icon::PLAY, "Jouer", 0), (icon::RESET, "Jouer depuis le début", 1)];
        if c.rank.is_none() { rows.push((icon::STAR, if loved { "Retirer des favoris" } else { "Ajouter aux favoris" }, 2)) }
        rows.push((icon::SLIDERS, "Régler ce jeu", 3));
        rows.push((icon::FOLDER, if c.rank.is_none() { &folder } else { "Régler tout son dossier" }, 4));
        rows.push((icon::CHIP, "Régler toute la console", 5));
        if c.rank.is_some() { rows.push((icon::TRASH, "Retirer de la liste", 6)) }
        let mut cur = self.pop.unwrap_or(0);
        let (mut done, mut close) = (None, false);
        match key {
            Some(Key::Up) => cur = cur.saturating_sub(1),
            Some(Key::Down) => cur = (cur + 1).min(rows.len() - 1),
            Some(Key::Ok) => done = Some(rows[cur].2),
            Some(Key::Back | Key::Reset) => close = true,
            _ => {}
        }
        close |= ui.interact(all, egui::Id::unique("derrière"), Sense::click()).clicked();
        let size = vec2(all.width().min(460.0) - 20.0, 66.0 + rows.len() as f32 * 52.0);
        let r = Rect::from_center_size(all.center(), size);
        ui.interact(r, egui::Id::unique("fenêtre du jeu"), Sense::click());
        let p = ui.painter().clone();
        p.rect_filled(all, 0.0, Color32::from_black_alpha(150));
        p.rect_filled(r, 20.0, look.panel);
        p.rect_stroke(r, 20.0, Stroke::new(1.5, look.raised), StrokeKind::Inside);
        label(&p, r.left_top() + vec2(20.0, 30.0), Align2::LEFT_CENTER, &clean(c.name), title(19.0), look.text, r.width() - 40.0);
        for (i, (ico, text, act)) in rows.iter().enumerate() {
            let b = Rect::from_min_size(r.min + vec2(12.0, 54.0 + i as f32 * 52.0), vec2(r.width() - 24.0, 46.0));
            let resp = ui.interact(b, egui::Id::unique(("option du jeu", i)), Sense::click());
            let on = i == cur;
            p.rect_filled(b, 14.0, if on { look.accent } else if resp.hovered() { look.raised } else { look.card });
            let ink = if on { look.over(look.accent) } else { look.text };
            p.text(pos2(b.left() + 26.0, b.center().y), Align2::CENTER_CENTER, *ico, icons(20.0), if on { ink } else { look.accent });
            label(&p, pos2(b.left() + 50.0, b.center().y), Align2::LEFT_CENTER, text, bold(15.0), ink, b.width() - 60.0);
            if resp.clicked() { done = Some(*act) }
        }
        self.pop = Some(cur);
        if let Some(a) = done {
            let set = |k: &'static str, x: &str| Action::Play(source.into(), vec![(k, x.to_string())]);
            out.push(match a {
                0 => Action::Play(source.into(), vec![]),
                1 => set("state", "none"),
                2 => Action::Love(self.list[at]),
                3 => set("configure", "game"),
                4 => set("configure", "folder"),
                5 => set("configure", "system"),
                _ => Action::Recent(at, false),
            });
            close = true;
        }
        if close { self.pop = None }
    }
}

/// Le nom sans les précisions de version : « Zelda (USA) (Rev 1) » devient « Zelda ».
pub fn clean(name: &str) -> String {
    let t = name.split([' ', '_']).take_while(|w| !w.starts_with(['(', '['])).collect::<Vec<_>>().join(" ");
    if t.is_empty() { name.into() } else { t }
}

/// Pour ouvrir un fichier à la main, sans dossier.
pub fn by_hand() -> Action {
    Action::Browse(&[], BrowseFor::Game)
}

