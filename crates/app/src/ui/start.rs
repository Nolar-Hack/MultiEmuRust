//! Accueil sans jeu : les derniers joués, puis une étagère par dossier.

use crate::lang::Speak as _;
use super::{Action, BrowseFor, Images, TextFor, WARN, ago, backdrop, blurred, bold, body, icon, icons, label, mix, picture_rounded, span, tile, title, Tile};
use super::menu::{Key, View, cover};
use crate::library::{Library, letter};
use crate::mine::List;
use egui::{Align2, Color32, CornerRadius, Rect, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};
use std::collections::HashMap;

/// Pages du menu où mène l'accueil.
#[derive(Clone, Copy, PartialEq)]
pub enum Go { Settings, Folders, Covers, Ask(TextFor) }

#[derive(Clone, Copy, PartialEq, Eq, Hash, Default, Debug)]
pub enum Tab { #[default] Home, Loved, Shelf(usize), Found, Add }

#[derive(Default)]
pub struct Start {
    pub tab: Tab,
    /// Jeu choisi sur chaque étagère.
    at: HashMap<Tab, usize>,
    /// Console choisie sur l'accueil ; après la dernière, le bouton d'ajout.
    row: Option<usize>,
    /// Favori choisi sur l'accueil.
    fav: Option<usize>,
    /// Les favoris, et la version de la bibliothèque où on les a lus.
    loves: (u64, Vec<(usize, usize)>),
    /// Ce que montre l'accueil, du haut vers le bas, et la hauteur de chaque bloc.
    plan: Vec<(Block, f32)>,
    /// Comment ranger une étagère, et combien de jeux y passent devant les lettres.
    order: Order,
    past: usize,
    /// Dernière étagère ouverte.
    seen: Option<Tab>,
    /// Bouton du haut, s'il a la main.
    head: Option<usize>,
    /// Ligne de la petite fenêtre ouverte sur un jeu.
    pop: Option<usize>,
    follow: bool,
    /// Le bandeau « Reprendre » de l'étagère a la main.
    last: bool,
    slid: bool,
    held: Option<Held>,
    pub find: String,
    list: Vec<(usize, usize)>,
    /// Pour quoi cette liste a été faite : étagère, version de la bibliothèque, mots cherchés.
    listed: Option<(Tab, u64, String)>,
    /// Dernière partie et temps de jeu, console par console, pour les jeux de la liste.
    clocks: HashMap<&'static str, std::collections::BTreeMap<String, (std::time::SystemTime, u64)>>,
}

/// Comment le joueur veut ses listes.
#[derive(Default, PartialEq)]
struct Order { loved: bool, sort: String, single: bool, tiles: bool }

/// Un bloc de l'accueil.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Block { Hero, Recent, Loved, Shelves }

/// Titre au-dessus d'une rangée, et vide entre deux blocs.
const HEAD: f32 = 26.0;
const APART: f32 = 12.0;

/// La grande carte ne descend pas plus bas ; au-delà, l'accueil défile.
const LEAST: f32 = 140.0;

/// Partage la hauteur entre les blocs voulus. La grande carte prend ce qui reste ;
/// sans elle, ce sont les rangées de jeux.
fn share(want: &[Block], high: f32, cards: f32) -> Vec<(Block, f32)> {
    let has = |b: Block| want.contains(&b);
    let rows = has(Block::Recent) as usize + has(Block::Loved) as usize;
    let fixed = (want.len() as f32 - 1.0).max(0.0) * APART + (want.len() - has(Block::Hero) as usize) as f32 * HEAD + if has(Block::Shelves) { cards } else { 0.0 };
    let each = if has(Block::Hero) { (high * 0.2).clamp(84.0, 120.0) } else { ((high - fixed) / rows.max(1) as f32).clamp(84.0, 170.0) };
    let left = (high - fixed - each * rows as f32).max(LEAST);
    want.iter().map(|b| (*b, match b { Block::Hero => left, Block::Shelves => cards, _ => each })).collect()
}

/// Une console qu'on est en train de déplacer.
#[derive(Clone, Copy)]
struct Held {
    at: usize,
    /// Le doigt ne l'a pas encore lâchée.
    finger: bool,
    moved: bool,
}

/// Où se retrouve la place `i` quand une console passe de `from` à `to`.
fn after(i: usize, from: usize, to: usize) -> usize {
    match i {
        _ if i == from => to,
        _ if from < i && i <= to => i - 1,
        _ if to <= i && i < from => i + 1,
        _ => i,
    }
}

/// Jeu mis en avant, pour l'écran du bas.
pub struct Choice<'a> { pub dir: &'a str, pub rank: Option<usize>, pub source: &'a str, pub name: &'a str, pub system: &'static str, pub shelf: &'a str }

/// La barre du haut, la même partout tant qu'aucun jeu ne tourne : trois lieux, puis deux actions.
pub const HOME: usize = 0;
pub const GAMES: usize = 1;
pub const SETTINGS: usize = 2;
pub const SEARCH: usize = 3;
const BAR: [(&str, &str); 5] = [(icon::HOME, "Accueil"), (icon::PAD, "Mes jeux"), (icon::GEAR, "Réglages"), (icon::SEARCH, "Chercher"), (icon::QUIT, "Quitter")];
pub const HIGH: f32 = 46.0;

/// Dessine la barre ; rend le bouton touché. `hand` : celui que la manette désigne.
pub fn bar(ui: &mut Ui, area: Rect, look: &super::Look, here: usize, hand: Option<usize>, battery: Option<(u8, bool)>) -> Option<usize> {
    let p = ui.painter().clone();
    let y = area.top() - 8.0;
    let wide = area.width() > 720.0;
    let mut out = None;
    let mut put = |ui: &mut Ui, i: usize, x: f32, w: f32| {
        let b = Rect::from_min_size(pos2(x, y), vec2(w, HIGH));
        let text = if wide || i == here { BAR[i].1 } else { "" };
        if tile(ui, b, look, Tile { icon: BAR[i].0, text, on: i == here, enabled: true, hold: false }).clicked() { out = Some(i) }
        if hand == Some(i) { ui.painter().rect_stroke(b.expand(3.0), 17.0, Stroke::new(2.0, look.text), StrokeKind::Outside); }
    };
    let width = |i: usize| if wide || i == here { p.say_line(BAR[i].1, bold(14.0), look.text).size().x + 52.0 } else { 48.0 };
    let mut x = area.left();
    if wide {
        p.text(pos2(x, y + HIGH / 2.0), Align2::LEFT_CENTER, icon::PAD, icons(26.0), look.accent);
        x += 36.0 + label(&p, pos2(x + 36.0, y + HIGH / 2.0), Align2::LEFT_CENTER, "MultiEmuRust", title(21.0), look.text, 190.0) + 22.0;
    }
    for i in [HOME, GAMES, SETTINGS] {
        let w = width(i);
        put(ui, i, x, w);
        x += w + 8.0;
    }
    x = area.right();
    for i in [4, SEARCH] {
        let w = width(i);
        put(ui, i, x - w, w);
        x -= w + 8.0;
    }
    if wide { super::vitals(&p, pos2(x - 8.0, y + HIGH / 2.0), look, battery); }
    out
}

/// Case d'un jeu quand l'étagère n'a aucune jaquette.
const SLIM: Vec2 = vec2(186.0, 62.0);

/// Taille d'une case, selon la forme des boîtes de cette console.
fn cell(tab: Tab, l: &Library) -> Vec2 {
    match tab {
        Tab::Shelf(i) => match l.shelves.get(i).map_or("", |s| s.system) {
            "snes" if !l.shelves[i].name.starts_with("Super Famicom") => vec2(190.0, 138.0),
            "n64" => vec2(190.0, 138.0),
            "gb" | "gbc" | "gba" | "psx" => vec2(150.0, 150.0),
            _ => vec2(126.0, 172.0),
        },
        _ => vec2(146.0, 158.0),
    }
}

impl Start {
    /// Le jeu qu'on vient de quitter est le premier de la liste.
    pub fn top(&mut self) {
        self.at.insert(Tab::Home, 0);
        // Il change peut-être de place dans « Mes jeux ».
        (self.fav, self.listed) = (None, None);
        self.follow = true;
    }
    pub fn card(&self) -> usize {
        self.at.get(&Tab::Home).copied().unwrap_or(0)
    }

    pub fn tabs(&self, l: &Library) -> Vec<Tab> {
        let mut t = vec![];
        if !self.find.is_empty() { t.push(Tab::Found) }
        if l.fond() { t.push(Tab::Loved) }
        t.extend((0..l.shelves.len()).map(Tab::Shelf));
        t.push(Tab::Add);
        t
    }
    /// Ouvre « Mes jeux » là où on l'avait laissé.
    pub fn games_tab(&mut self, l: &Library) {
        let tabs = self.tabs(l);
        let to = self.seen.filter(|t| tabs.contains(t)).or(tabs.first().copied()).unwrap_or(Tab::Add);
        self.turn(to);
    }
    pub fn go_home(&mut self) {
        self.turn(Tab::Home);
        (self.row, self.fav) = (None, None);
    }
    /// Étagère voisine de celle ouverte.
    pub fn beside(&mut self, l: &Library, step: usize) {
        let tabs = self.tabs(l);
        let at = tabs.iter().position(|t| *t == self.tab).unwrap_or(0);
        self.turn(tabs[(at + tabs.len() + step - 1) % tabs.len()]);
    }
    /// La console désignée sur l'accueil.
    pub fn console<'a>(&self, l: &'a Library, lasts: &'a [Option<(usize, crate::recents::Recent)>]) -> Option<(&'a crate::library::Shelf, Option<&'a crate::recents::Recent>)> {
        let i = self.row.filter(|_| self.tab == Tab::Home && self.head.is_none())?;
        Some((l.shelves.get(i)?, lasts.get(i).and_then(|x| x.as_ref()).map(|x| &x.1)))
    }

    /// Une console a changé de place : tout ce qui la désigne par son rang la suit.
    pub fn shifted(&mut self, from: usize, to: usize) {
        let tab = |t: Tab| if let Tab::Shelf(i) = t { Tab::Shelf(after(i, from, to)) } else { t };
        self.at = self.at.drain().map(|(t, n)| (tab(t), n)).collect();
        (self.tab, self.seen) = (tab(self.tab), self.seen.map(tab));
        self.row = self.row.map(|r| after(r, from, to));
        if let Some(h) = &mut self.held { (h.at, h.moved) = (after(h.at, from, to), true) }
        self.follow = true;
    }
    /// Les rangs ne veulent plus rien dire.
    pub fn forget(&mut self) {
        self.at.retain(|t, _| !matches!(t, Tab::Shelf(_)));
        (self.seen, self.row, self.held) = (None, None, None);
        if matches!(self.tab, Tab::Shelf(_)) { self.tab = Tab::Home }
    }

    /// Déplace la console tenue. `cards` : les consoles à l'écran, dans l'ordre ; `touched` : celle qu'on vient de toucher.
    fn carry(&mut self, ui: &Ui, cards: &[Rect], touched: Option<usize>, out: &mut Vec<Action>) {
        let Some(h) = &mut self.held else { return };
        let Some(me) = cards.get(h.at) else { return self.held = None };
        if !h.finger {
            // Reposée sans avoir bougé : toucher une place l'y envoie.
            if let Some(to) = touched.filter(|t| *t != h.at) { out.push(Action::Shift(h.at, to)) }
            if ui.input(|i| i.pointer.any_click()) { self.held = None }
            return;
        }
        let (down, at, from) = ui.input(|i| (i.pointer.any_down(), i.pointer.latest_pos(), i.pointer.press_origin()));
        let Some(at) = at.filter(|_| down) else {
            h.finger = false;
            if h.moved { self.held = None }
            return;
        };
        // Près d'un bord, la rangée défile.
        let clip = ui.clip_rect();
        if h.moved || from.is_some_and(|f| f.distance(at) > 12.0) {
            let push = if at.x > clip.right() - 50.0 { -10.0 } else if at.x < clip.left() + 50.0 { 10.0 } else { 0.0 };
            if push != 0.0 { ui.scroll_with_delta(vec2(push, 0.0)) }
        }
        // Le milieu de la voisine franchi, elles échangent leurs places.
        let next = cards.get(h.at + 1).filter(|c| at.x > c.center().x && at.x > me.right()).map(|_| h.at + 1);
        let before = h.at.checked_sub(1).filter(|i| at.x < cards[*i].center().x);
        if let Some(to) = next.or(before) { out.push(Action::Shift(h.at, to)) }
        ui.ctx().request_repaint();
    }
    /// Pendant qu'on déplace, le doigt ne fait plus défiler la rangée.
    fn sliding(&self) -> egui::scroll_area::ScrollSource {
        let drag = if self.held.is_some_and(|h| h.finger) { egui::scroll_area::DragScroll::Never } else { egui::scroll_area::DragScroll::Always };
        egui::scroll_area::ScrollSource { drag, ..Default::default() }
    }

    /// Aucune jaquette encore : l'accueil dit où les prendre.
    fn offers(&self, v: &View) -> bool {
        v.covers.none() && !v.library.shelves.is_empty() && v.now.text("home.cards") != "small"
    }
    /// Rang du premier jeu de la rangée « Joués récemment » : la grande carte a déjà le tout premier.
    fn first(&self) -> usize {
        self.plan.iter().any(|b| b.0 == Block::Hero) as usize
    }
    /// Le bloc de l'accueil qui a la main.
    fn spot(&self) -> Block {
        if self.row.is_some() { Block::Shelves } else if self.fav.is_some() { Block::Loved } else if self.card() < self.first() { Block::Hero } else { Block::Recent }
    }
    fn enter(&mut self, b: Block) {
        (self.row, self.fav) = (None, None);
        match b {
            Block::Hero => { self.at.insert(Tab::Home, 0); }
            Block::Recent => { self.at.insert(Tab::Home, self.first()); }
            Block::Loved => self.fav = Some(0),
            Block::Shelves => self.row = Some(0),
        }
        self.follow = true;
    }
    /// Ce que montre l'accueil en ce moment.
    fn lay(&mut self, v: &View, high: f32) {
        if self.loves.0 != v.library.version { self.loves = (v.library.version, v.library.favorites()) }
        let on = |id: &str| v.mine.list(List::Home).iter().any(|i| i.on && i.id == id);
        let mut want: Vec<Block> = v.mine.list(List::Home).iter().filter(|i| i.on).filter_map(|i| match i.id.as_str() {
            "reprendre" => Some(Block::Hero),
            "recents" => (v.recents.len() > on("reprendre") as usize).then_some(Block::Recent),
            "favoris" => (!self.loves.1.is_empty()).then_some(Block::Loved),
            _ => Some(Block::Shelves),
        }).collect();
        // Tout cacher ne laisserait aucun moyen de jouer.
        if !want.iter().any(|b| *b != Block::Hero) { want.push(Block::Shelves) }
        self.plan = share(&want, high, if v.now.text("home.cards") == "small" { 58.0 } else { 94.0 });
        self.fav = self.fav.map(|f| f.min(self.loves.1.len().saturating_sub(1)));
        let can = self.stops(v);
        if !can.contains(&self.spot()) { self.enter(can[0]) }
    }
    /// Les blocs où la manette s'arrête.
    fn stops(&self, v: &View) -> Vec<Block> {
        self.plan.iter().map(|b| b.0).filter(|b| *b != Block::Hero || !v.recents.is_empty()).collect()
    }
    /// Place dans la bibliothèque du jeu choisi, s'il vient d'elle.
    fn aimed(&self) -> Option<(usize, usize)> {
        if self.tab == Tab::Home { self.loves.1.get(self.fav?).copied() } else { self.list.get(self.at.get(&self.tab).copied().unwrap_or(0)).copied() }
    }

    fn games(&mut self, l: &Library) -> Vec<(usize, usize)> {
        match self.tab {
            Tab::Shelf(i) => {
                let Some(s) = l.shelves.get(i) else { return vec![] };
                let mut all: Vec<_> = (0..s.games.len()).map(|g| (i, g)).collect();
                let clocks = if self.order.sort == "name" && !self.order.single { Default::default() } else { l.clocks(s.system) };
                let clock = |a: &(usize, usize)| clocks.get(&s.games[a.1].name);
                if self.order.single {
                    // Un favori ou une partie commencée l'emporte sur toutes les autres versions, et reste visible.
                    let merit = |a: &(usize, usize)| if l.loves(*a) || clock(a).is_some() { 1000 } else { crate::library::merit(&s.games[a.1].name) };
                    let title = |a: &(usize, usize)| clean(&s.games[a.1].name).to_lowercase();
                    let mut best: HashMap<String, (i32, usize)> = HashMap::new();
                    for a in &all {
                        let new = (merit(a), a.1);
                        best.entry(title(a)).and_modify(|b| if new.0 > b.0 { *b = new }).or_insert(new);
                    }
                    all.retain(|a| merit(a) == 1000 || best.get(&title(a)).is_some_and(|b| b.1 == a.1));
                }
                match self.order.sort.as_str() {
                    "recent" => all.sort_by_key(|a| std::cmp::Reverse(clock(a).map(|c| c.0))),
                    "played" => all.sort_by_key(|a| std::cmp::Reverse(clock(a).map_or(0, |c| c.1))),
                    _ => {}
                }
                if self.order.loved { all.sort_by_key(|a| !l.loves(*a)) }
                // Au-delà, l'ordre est celui des lettres.
                self.past = match self.order.sort.as_str() {
                    "recent" => all.iter().filter(|a| self.order.loved && l.loves(**a) || clock(a).is_some()).count(),
                    "played" => all.iter().filter(|a| self.order.loved && l.loves(**a) || clock(a).is_some_and(|c| c.1 > 0)).count(),
                    _ if self.order.loved => all.iter().filter(|a| l.loves(**a)).count(),
                    _ => 0,
                };
                all
            }
            Tab::Loved => l.favorites(),
            Tab::Found => l.search(&self.find),
            _ => vec![],
        }
    }

    pub fn choice<'a>(&self, l: &'a Library, recents: &'a [crate::recents::Recent]) -> Option<Choice<'a>> {
        if self.tab == Tab::Home && self.fav.is_none() {
            let r = recents.get(self.card())?;
            return Some(Choice { dir: "", rank: Some(self.card()), source: r.path.to_str()?, name: &r.name, system: r.system.map_or("", |s| s.0), shelf: r.system.map_or("", |s| s.1) });
        }
        let (s, g) = self.aimed()?;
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
        let is = |a: &(usize, usize)| l.shelves.get(a.0).and_then(|s| s.games.get(a.1)).is_some_and(|g| letter(&g.name) == c);
        // Les jeux mis devant ont leur propre ordre : on les saute.
        let past = if matches!(self.tab, Tab::Shelf(_)) { self.past } else { 0 };
        if let Some(i) = self.list.iter().skip(past).position(is).map(|i| i + past).or(self.list.iter().position(is)) {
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

    pub fn turn(&mut self, tab: Tab) {
        self.tab = tab;
        // En arrivant sur une console, A reprend la dernière partie.
        self.last = true;
        (self.follow, self.slid, self.pop) = (true, true, None);
        (self.head, self.held) = (None, None);
        if tab != Tab::Home { self.seen = Some(tab) }
    }

    pub fn show(&mut self, ui: &mut Ui, v: &View, mut key: Option<Key>, images: &mut Images, out: &mut Vec<Action>) -> Option<Go> {
        let (all, look, l) = (ui.ctx().content_rect(), &v.look, v.library);
        let mut go = None;
        let tabs = self.tabs(l);
        if self.tab != Tab::Home && !tabs.contains(&self.tab) {
            self.turn(tabs[0]);
        }
        if self.tab == Tab::Add && !l.shelves.is_empty() {
            return Some(Go::Folders);
        }
        let order = Order { loved: v.now.bool("home.loved"), sort: v.now.text("home.sort").into(), single: v.now.bool("home.single"), tiles: v.now.text("home.view") == "tiles" };
        if order != self.order { (self.order, self.listed) = (order, None) }
        // Chercher et trier à chaque image coûterait cher avec des milliers de jeux.
        if self.listed.as_ref().is_none_or(|(t, n, f)| (*t, *n) != (self.tab, l.version) || self.tab == Tab::Found && *f != self.find) {
            self.list = self.games(l);
            self.listed = Some((self.tab, l.version, self.find.clone()));
            self.clocks = self.list.iter().filter_map(|a| l.shelves.get(a.0)).map(|s| s.system).collect::<std::collections::HashSet<_>>().into_iter().map(|s| (s, l.clocks(s))).collect();
        }
        let tiles = self.order.tiles && self.tab != Tab::Home;
        // En tuiles, la liste s'ouvre sur le dernier jeu lancé.
        if tiles && !self.at.contains_key(&self.tab) && let Tab::Shelf(i) = self.tab && let Some((g, _)) = v.lasts.get(i).and_then(|l| l.as_ref()) {
            self.at.insert(self.tab, self.list.iter().position(|a| *a == (i, *g)).unwrap_or(0));
        }
        let count = if self.tab == Tab::Home { v.recents.len() } else { self.list.len() };
        let at = self.at.entry(self.tab).or_default();
        *at = (*at).min(count.saturating_sub(1));
        let art = self.offers(v);
        self.row = self.row.map(|r| r.min(l.shelves.len() + art as usize));
        let side = if all.width() < 500.0 { 16.0 } else { 30.0 };
        if self.tab == Tab::Home { self.lay(v, all.height() - 44.0 - 52.0 - 14.0) }
        let mut at = self.at.get(&self.tab).copied().unwrap_or(0);
        let last = match self.tab {
            // Sa place dans la liste telle qu'elle est rangée.
            Tab::Shelf(i) if !tiles => v.lasts.get(i).and_then(|l| l.as_ref()).and_then(|(g, r)| Some((self.list.iter().position(|a| *a == (i, *g))?, r))),
            _ => None,
        };
        self.last &= last.is_some();
        if let Some((i, _)) = last.filter(|_| self.last) {
            at = i;
        }
        let (mut play, mut love, mut pushed) = (false, false, None);

        // Une console tenue : la manette ne sert qu'à la déplacer.
        if let Some(h) = self.held && let Some(k) = key.take() {
            match k {
                Key::Left if h.at > 0 => out.push(Action::Shift(h.at, h.at - 1)),
                Key::Right if h.at + 1 < l.shelves.len() => out.push(Action::Shift(h.at, h.at + 1)),
                Key::Left | Key::Right => {}
                _ => self.held = None,
            }
        }
        // La petite fenêtre passe avant tout le reste.
        let pop_key = if self.pop.is_some() { key.take() } else { None };

        let area = all.shrink2(vec2(side, 22.0));
        // Sans aucune jaquette, de grandes boîtes vides cacheraient la liste.
        let boxes = self.list.iter().any(|&(s, g)| l.shelves.get(s).is_some_and(|s| s.games.get(g).is_some_and(|g| v.covers.file(s.system, &g.name).is_some())));
        let zoom = v.now.int("home.size") as f32 / 100.0;
        let size = if boxes { cell(self.tab, l) * zoom } else { vec2(SLIM.x * zoom, SLIM.y) };
        let gap = 14.0;
        let cols = if tiles { if area.width() > 820.0 { 2 } else { 1 } } else { (((area.width() + gap) / (size.x + gap)) as usize).max(2) };
        if let Some(k) = key {
            self.follow = true;
            let here = tabs.iter().position(|t| *t == self.tab).unwrap_or(0);
            let row = cols;
            let home = self.tab == Tab::Home;
            let n = l.shelves.len();
            match (k, self.head) {
                (Key::Next, _) if home => { self.games_tab(l); return None }
                (Key::Prev, _) if home => return Some(Go::Settings),
                (Key::Prev, _) => { self.turn(tabs[(here + tabs.len() - 1) % tabs.len()]); return None }
                (Key::Next, _) => { self.turn(tabs[(here + 1) % tabs.len()]); return None }
                (Key::Back, None) if self.tab != Tab::Home => { self.turn(Tab::Home); return None }
                (Key::Back | Key::Down, Some(_)) => self.head = None,
                (Key::Left, Some(i)) => self.head = Some(i.saturating_sub(1)),
                (Key::Right, Some(i)) => self.head = Some((i + 1).min(BAR.len() - 1)),
                (Key::Ok, Some(i)) => pushed = Some(i),
                // Accueil : d'un bloc à l'autre, dans l'ordre choisi par le joueur.
                (Key::Up | Key::Down, None) if home => {
                    let can = self.stops(v);
                    let i = can.iter().position(|b| *b == self.spot()).unwrap_or(0);
                    match if k == Key::Up { i.checked_sub(1) } else { Some(i + 1) } {
                        None => self.head = Some(HOME),
                        Some(i) => if let Some(b) = can.get(i) { self.enter(*b); at = self.card() }
                    }
                }
                (Key::Left | Key::Right, None) if home && self.fav.is_some() => {
                    let end = self.loves.1.len().saturating_sub(1);
                    self.fav = self.fav.map(|f| if k == Key::Left { f.saturating_sub(1) } else { (f + 1).min(end) });
                }
                (Key::Right, None) if home && self.row.is_none() && !self.plan.iter().any(|b| b.0 == Block::Recent) => {}
                (Key::Left, None) if home && self.row.is_some() => self.row = self.row.map(|r| r.saturating_sub(1)),
                (Key::Right, None) if home && self.row.is_some() => self.row = self.row.map(|r| (r + 1).min(n + art as usize)),
                (Key::Ok, None) if home && self.row.is_some() => {
                    match self.row { Some(i) if i > n => return Some(Go::Covers), Some(i) if i < n => self.turn(Tab::Shelf(i)), _ => out.push(Action::AddRoot) }
                    return None;
                }
                (Key::Reset, None) if home && self.row.is_some_and(|i| i < n) => self.held = self.row.map(|at| Held { at, finger: false, moved: false }),
                (Key::Reset | Key::Alt, None) if home && self.row.is_some() => {}
                (Key::Up, None) if self.last => self.head = Some(GAMES),
                (Key::Down, None) if self.last => (self.last, at) = (false, 0),
                (Key::Left | Key::Right, None) if self.last => {}
                (Key::Up, None) if at < row && last.is_some() => {
                    self.last = true;
                    at = last.map_or(0, |l| l.0);
                }
                (Key::Up, None) if at < row || count == 0 => self.head = Some(GAMES),
                (Key::Up, None) => at -= row,
                (Key::Down, None) if row < count => if at + row < count { at += row } else if at / row < (count - 1) / row { at = count - 1 },
                (Key::Left, None) => at = at.saturating_sub(1),
                (Key::Right, None) => at = (at + 1).min(count.saturating_sub(1)),
                (Key::Ok, None) if self.tab == Tab::Add => out.push(Action::AddRoot),
                (Key::Ok, None) => play = count > 0,
                (Key::Alt, None) => love = true,
                (Key::Fore | Key::Aft, None) if !home => {
                    // D'une lettre à l'autre. En arrière, on va d'abord au début de la lettre où l'on est.
                    let name = |i: usize| self.list.get(i).and_then(|a| Some(letter(&l.shelves.get(a.0)?.games.get(a.1)?.name)));
                    let start = |i: usize| (0..=i).rev().take_while(|j| name(*j) == name(i)).last().unwrap_or(i);
                    at = if k == Key::Aft { (at..count).find(|i| name(*i) != name(at)).unwrap_or(count.saturating_sub(1)) }
                        else if start(at) < at { start(at) } else { start(at.saturating_sub(1)) };
                    self.last = false;
                }
                (Key::Reset, None) if count > 0 || self.fav.is_some() => self.pop = Some(0),
                _ => {}
            }
        }
        self.at.insert(self.tab, at);

        let p = ui.painter().clone();
        let home = self.tab == Tab::Home;
        let chosen = v.recents.get(at).filter(|_| home && self.fav.is_none());
        let back = match chosen {
            _ if home && !v.now.bool("home.glow") => None,
            Some(r) => r.picture.as_ref().map(|img| blurred(images, ui.ctx(), img)),
            None => self.aimed().and_then(|(s, g)| {
                let (s, g) = (&l.shelves[s], &l.shelves[s].games[g]);
                let f = v.covers.file(s.system, &g.name)?;
                images.haze(&format!("{}/{}", s.system, g.name), &f)
            }),
        };
        backdrop(&p, all, None, look, back.as_ref());

        if let Some(i) = bar(ui, area, look, if self.tab == Tab::Home { HOME } else { GAMES }, self.head, v.battery.filter(|_| v.now.bool("home.clock"))) { pushed = Some(i) }
        let mut turned = None;
        let mut top = area.top() + 52.0;
        if tiles {
            let high = self.tiles(ui, Rect::from_min_size(pos2(area.left(), top), vec2(area.width(), 0.0)), &tabs, v, &mut turned);
            top += high + 12.0;
        } else if self.tab != Tab::Home {
            turned = self.strip(ui, Rect::from_min_size(pos2(area.left(), top), vec2(area.width(), 46.0)), &tabs, v, out);
            top += 60.0;
        }
        let room = Rect::from_min_max(pos2(area.left(), top), pos2(area.right(), area.bottom() - 14.0));
        let working = v.covers.progress();
        let hints: &[(&str, &str)] = match (self.head, self.tab) {
            _ if self.held.is_some_and(|h| h.finger) => &[("Glisser", "Déplacer la console")],
            _ if self.held.is_some() && v.by_touch => &[("Toucher", "La place où la mettre")],
            _ if self.held.is_some() => &[("◀ ▶", "Déplacer la console"), ("A", "Poser ici")],
            (_, Tab::Add) if v.by_touch => &[],
            (_, Tab::Home) if v.by_touch => &[("Toucher", "Choisir"), ("Encore", "Jouer"), ("Appui long", "Options, ou déplacer une console")],
            _ if tiles && v.by_touch && !v.helped => &[("Toucher", "Voir le jeu")],
            _ if v.by_touch => &[("Toucher", "Choisir"), ("Encore", "Jouer"), ("Appui long", "Options, réglages et favori")],
            (Some(_), _) => &[("A", "Ouvrir"), ("B", "Revenir aux jeux")],
            (_, Tab::Add) => &[("A", "Choisir un dossier")],
            (_, Tab::Home) if self.row.is_some_and(|i| i < l.shelves.len()) => &[("A", "Ouvrir"), ("X", "Déplacer"), ("R1", "Mes jeux"), ("L1", "Réglages")],
            (_, Tab::Home) if self.row.is_some() => &[("A", "Ouvrir"), ("R1", "Mes jeux"), ("L1", "Réglages")],
            (_, Tab::Home) if self.fav.is_some() => &[("A", "Jouer"), ("X", "Options et réglages"), ("Y", "Retirer des favoris"), ("R1", "Mes jeux"), ("L1", "Réglages")],
            (_, Tab::Home) => &[("A", "Jouer"), ("X", "Options"), ("R1", "Mes jeux"), ("L1", "Réglages")],
            _ if tiles && !v.helped => &[("A", "Voir le jeu"), ("Y", "Favori"), ("L1 R1", "Consoles"), ("L2 R2", "Lettre")],
            _ if self.list.len() > 20 => &[("A", "Jouer"), ("X", "Options et réglages"), ("Y", "Favori"), ("L1 R1", "Consoles"), ("L2 R2", "Lettre")],
            _ => &[("A", "Jouer"), ("X", "Options et réglages"), ("Y", "Favori"), ("L1 R1", "Consoles")],
        };
        hints.iter().fold(area.left_bottom() + vec2(2.0, 2.0), |at, (key, text)| super::hint(&p, at, &look, key, text));
        if let Some((done, total)) = working {
            label(&p, pos2(area.right(), area.bottom() + 2.0), Align2::RIGHT_CENTER, &format!("Jaquettes : {done} / {total}"), body(12.5), look.accent, 220.0);
        }

        match self.tab {
            Tab::Add => if self.welcome(ui, room, v) { out.push(Action::AddRoot) },
            Tab::Home if l.shelves.is_empty() && v.recents.is_empty() => if self.welcome(ui, room, v) { out.push(Action::AddRoot) },
            Tab::Home => {
                let (again, covers) = self.home(ui, room, v, at, images, out);
                play |= again;
                if covers { go = Some(Go::Covers) }
            }
            _ if tiles => {
                play |= self.rows(ui, room, v, at, cols, images);
                // Avec un second écran, la page du jeu choisi y est déjà.
                if play && !v.helped { (play, self.pop) = (false, Some(0)) }
            }
            _ => play |= self.grid(ui, room, v, at, (cols, size, gap, !boxes), last, images),
        }

        let at = self.at.get(&self.tab).copied().unwrap_or(0);
        let source = self.choice(l, v.recents).map(|c| c.source.to_string());
        if play && let Some(s) = &source {
            out.push(Action::Play(s.clone(), vec![]));
        }
        if love && let Some(a) = self.aimed() {
            out.push(Action::Love(a));
        }
        if self.pop.is_some() && let Some(s) = source {
            self.menu(ui, all, v, &s, at, pop_key, images, out);
        }
        match pushed {
            Some(HOME) => self.go_home(),
            Some(GAMES) => if self.tab == Tab::Home { self.games_tab(l) } else { self.head = None },
            Some(SETTINGS) => go = Some(Go::Settings),
            Some(SEARCH) => go = Some(Go::Ask(TextFor::Game)),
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

    /// Les étagères, qui défilent de côté.
    pub fn strip(&mut self, ui: &mut Ui, r: Rect, tabs: &[Tab], v: &View, out: &mut Vec<Action>) -> Option<Tab> {
        let look = &v.look;
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r).id_salt("étagères"));
        let (slid, mut to) = (std::mem::take(&mut self.slid), None);
        let (source, carried, mut cards) = (self.sliding(), self.held, vec![]);
        egui::ScrollArea::horizontal().id_salt("étagères").auto_shrink([false; 2]).scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .scroll_source(source)
            .show(&mut child, |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                ui.horizontal(|ui| for t in tabs {
                    let (ico, name) = match t {
                        Tab::Home => (icon::HOME, "Accueil".to_string()),
                        Tab::Loved => (icon::STAR, "Favoris".into()),
                        Tab::Found => (icon::SEARCH, format!("« {} »", self.find)),
                        Tab::Add => (icon::PLUS, "Ajouter".into()),
                        Tab::Shelf(i) => (icon::PAD, v.library.shelves[*i].name.clone()),
                    };
                    let g = ui.painter().say_line(name.clone(), bold(14.0), look.text);
                    let (b, resp) = ui.allocate_exact_size(vec2(g.size().x + 54.0, r.height()), Sense::click());
                    let on = *t == self.tab;
                    let held = matches!(t, Tab::Shelf(i) if carried.is_some_and(|h| h.at == *i));
                    if on && slid { ui.scroll_to_rect(b.expand2(vec2(120.0, 0.0)), None) }
                    let ink = if on { look.over(look.accent) } else { look.text };
                    let p = ui.painter();
                    p.rect_filled(b, 14.0, if on { look.accent } else if resp.hovered() { look.raised } else { look.card });
                    p.text(pos2(b.left() + 24.0, b.center().y), Align2::CENTER_CENTER, ico, icons(18.0), if on { ink } else { look.accent });
                    p.galley_with_override_text_color(pos2(b.left() + 42.0, b.center().y - g.size().y / 2.0), g, ink);
                    if held { p.rect_stroke(b, 14.0, Stroke::new(3.0, look.text), StrokeKind::Inside); }
                    if resp.clicked() { to = Some(*t) }
                    if let Tab::Shelf(i) = *t {
                        cards.push(b);
                        if resp.secondary_clicked() { self.held = Some(Held { at: i, finger: resp.long_touched(), moved: false }) }
                    }
                });
                let place = to.and_then(|t| if let Tab::Shelf(i) = t { Some(i) } else { None });
                if carried.is_some() {
                    self.carry(ui, &cards, place, out);
                    // Ce toucher posait la console, il n'ouvre rien.
                    if place.is_some() { to = None }
                }
            });
        to
    }

    /// Premier pas : aucun dossier choisi.
    fn welcome(&mut self, ui: &mut Ui, r: Rect, v: &View) -> bool {
        let (look, p) = (&v.look, ui.painter().clone());
        let c = r.center() - vec2(0.0, 30.0);
        p.text(c - vec2(0.0, 92.0), Align2::CENTER_CENTER, icon::PAD, icons(76.0), look.accent);
        let busy = v.library.busy();
        p.write(c - vec2(0.0, 24.0), Align2::CENTER_CENTER, if busy { "Recherche des jeux…" } else { "Tous vos jeux, ici" }, title(30.0), look.text);
        let names: Vec<_> = crate::game::systems().map(|s| s.info.name).collect();
        let g = p.say(format!("Choisissez le dossier qui contient vos jeux : MultiEmuRust reconnaît chaque console tout seul.\n{}", names.join("  ·  ")), body(14.5), look.dim, r.width().min(640.0));
        let h = g.size().y;
        p.galley(pos2(c.x - g.size().x / 2.0, c.y + 6.0), g, look.dim);
        let b = Rect::from_center_size(pos2(c.x, c.y + h + 50.0), vec2(280.0, 54.0));
        !busy && tile(ui, b, look, Tile { icon: icon::FOLDER, text: "Choisir un dossier", on: true, enabled: true, hold: false }).clicked()
    }

    /// Les blocs choisis par le joueur, du haut vers le bas. Rend « jouer » et « prendre les images ».
    fn home(&mut self, ui: &mut Ui, area: Rect, v: &View, at: usize, images: &mut Images, out: &mut Vec<Action>) -> (bool, bool) {
        let tall = area.height() > area.width();
        let (mut play, mut folders) = (false, false);
        let (spot, plan) = (self.spot(), self.plan.clone());
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(area).id_salt("accueil"));
        // Le contour du bloc choisi déborde un peu.
        child.set_clip_rect(area.expand2(vec2(5.0, 4.0)));
        super::dash::scroll().id_salt("accueil").source(self.sliding()).show(&mut child, |ui| {
            let high = |b: &(Block, f32)| b.1 + if b.0 == Block::Hero { 0.0 } else { HEAD };
            let (space, _) = ui.allocate_exact_size(vec2(area.width(), plan.iter().map(high).sum::<f32>() + (plan.len() - 1) as f32 * APART + 2.0), Sense::hover());
            let mut y = space.top();
            for b in &plan {
                let all = Rect::from_min_size(pos2(space.left(), y), vec2(space.width(), high(b)));
                y = all.bottom() + APART;
                if self.follow && b.0 == spot && self.head.is_none() { ui.scroll_to_rect(all.expand2(vec2(0.0, 6.0)), None) }
                let name = match b.0 { Block::Hero => "", Block::Recent => "Joués récemment", Block::Loved => "Mes favoris", Block::Shelves => "Mes consoles" };
                label(ui.painter(), all.min + vec2(2.0, 2.0), Align2::LEFT_TOP, name, bold(14.0), v.look.dim, area.width());
                let r = Rect::from_min_max(pos2(all.left(), all.bottom() - b.1), all.max);
                play |= match b.0 {
                    Block::Hero => self.hero(ui, r, v, tall, images, out),
                    Block::Recent => self.before(ui, r, v, at, images),
                    Block::Loved => self.loved(ui, r, v, images),
                    Block::Shelves => { folders |= self.consoles(ui, r, v, images, out); false }
                };
            }
        });
        self.follow = false;
        (play, folders)
    }

    /// La dernière partie : une grande carte, avec de quoi la reprendre.
    #[allow(clippy::too_many_arguments)]
    fn hero(&mut self, ui: &mut Ui, r: Rect, v: &View, tall: bool, images: &mut Images, out: &mut Vec<Action>) -> bool {
        let (look, p) = (&v.look, ui.painter().clone());
        let resp = ui.interact(r, egui::Id::unique("dernière partie"), Sense::click());
        let ink = v.recents.first().and_then(|g| g.system).map(|s| super::tint(s.0));
        p.rect_filled(r, 22.0, ink.map_or(look.card, |i| mix(look.card, i, 0.12)));
        let Some(g) = v.recents.first() else {
            p.text(r.center() - vec2(0.0, 26.0), Align2::CENTER_CENTER, icon::PAD, icons(54.0), look.accent);
            p.write(r.center() + vec2(0.0, 22.0), Align2::CENTER_CENTER, "À quoi joue-t-on ?", title(26.0), look.text);
            p.write(r.center() + vec2(0.0, 50.0), Align2::CENTER_CENTER, "Choisissez une console plus bas. Votre dernière partie vous attendra ici.", body(14.5), look.dim);
            return false;
        };
        let on = self.spot() == Block::Hero && self.head.is_none();
        let art = art(v, g, images);
        let seen = g.picture.as_ref().map(|img| images.picture(ui.ctx(), &format!("jeu {}", g.path.display()), img));
        // Le fond de la carte prend les couleurs du jeu.
        let glow = match (&g.picture, g.system) {
            (Some(img), _) => Some(blurred(images, ui.ctx(), img)),
            (None, Some((id, _))) => v.covers.file(id, &g.name).and_then(|f| images.haze(&format!("{id}/{}", g.name), &f)),
            _ => None,
        };
        if let Some(t) = &glow {
            picture_rounded(&p, t, r, cover(t.resolution_vec2(), r.size()), 22);
            p.rect_filled(r, 22.0, look.panel.gamma_multiply(if look.light() { 0.8 } else { 0.55 }));
        }
        let inner = r.shrink(16.0);
        // Carte peu haute : un titre d'une ligne et un bouton plus fin.
        let low = !tall && inner.height() < 150.0;
        let foot = if low { 42.0 } else { 54.0 };
        // L'image entière, à sa forme : rien n'est coupé.
        let room = if tall { vec2(inner.width(), inner.height() - 176.0) } else { vec2(inner.width() * 0.48, inner.height()) };
        let mut text = inner;
        if let Some(t) = seen.as_ref().or(art.as_ref()) {
            let k = (room.x / t.resolution_vec2().x).min(room.y / t.resolution_vec2().y);
            let q = t.resolution_vec2() * k;
            let b = if tall { Rect::from_min_size(pos2(inner.center().x - q.x / 2.0, inner.top()), q) } else { Rect::from_min_size(pos2(inner.right() - q.x, inner.center().y - q.y / 2.0), q) };
            p.rect_filled(b.translate(vec2(0.0, 5.0)), 14.0, Color32::from_black_alpha(100));
            picture_rounded(&p, t, b, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), 14);
            if tall { text.min.y = b.bottom() + 12.0 } else { text.max.x = b.left() - 22.0 }
        } else if !tall {
            p.with_clip_rect(r.shrink(6.0)).text(pos2(r.right() - r.height() * 0.62, r.center().y + 14.0), Align2::CENTER_CENTER, icon::PAD, icons(r.height() * 0.95), mix(look.card, ink.unwrap_or(look.accent), 0.28));
        }
        // La boîte du jeu à gauche, quand l'image montre déjà la partie.
        if let (false, Some(t), Some(_)) = (tall, &art, &seen) {
            let k = (inner.height() * 0.62 / t.resolution_vec2().y).min(inner.width() * 0.17 / t.resolution_vec2().x);
            let b = Rect::from_min_size(text.min, t.resolution_vec2() * k);
            p.rect_filled(b.translate(vec2(0.0, 4.0)), 10.0, Color32::from_black_alpha(100));
            picture_rounded(&p, t, b, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), 10);
            text.min.x = b.right() + 20.0;
        }
        let mut y = text.top() + 2.0;
        let mut line = g.system.map_or("", |s| s.1).to_string();
        if let Some(a) = g.age { line += &format!("{}{}", if line.is_empty() { "" } else { "  ·  " }, ago(a)) }
        if !line.is_empty() {
            label(&p, pos2(text.left(), y), Align2::LEFT_TOP, &line, bold(14.0), look.accent, text.width());
            y += 24.0;
        }
        let mut job = egui::text::LayoutJob::simple(clean(&g.name), title(if low { 22.0 } else if text.width() < 360.0 { 24.0 } else { 30.0 }), look.text, text.width());
        job.wrap.max_rows = if low { 1 } else { 2 };
        let t = p.layout_job(job);
        let h = t.size().y;
        p.galley(pos2(text.left(), y), t, look.text);
        if !v.helped && !low {
            let mut facts = vec![];
            if g.played >= 60 { facts.push(format!("{} de jeu", span(g.played))) }
            if g.moments > 0 { facts.push(format!("{} moment{} gardé{0}", g.moments, if g.moments > 1 { "s" } else { "" })) }
            label(&p, pos2(text.left(), y + h + 8.0), Align2::LEFT_TOP, &facts.join("  ·  "), body(14.5), look.dim, text.width());
        }
        let place = pos2(inner.left().max(text.left()), inner.bottom() - foot);
        let main = Rect::from_min_size(place, vec2(text.width().min(230.0), foot));
        let play = tile(ui, main, look, Tile { icon: icon::PLAY, text: if g.resumes { "Reprendre" } else { "Jouer" }, on: true, enabled: true, hold: false }).clicked();
        // Avec un second écran, c'est lui qui le propose.
        if g.resumes && !v.helped && text.width() > 420.0
            && tile(ui, main.translate(vec2(main.width() + 10.0, 0.0)), look, Tile { icon: icon::RESET, text: "Depuis le début", on: false, enabled: true, hold: false }).clicked()
        {
            out.push(Action::Fresh(0));
        }
        if on { p.rect_stroke(r, 22.0, Stroke::new(3.0, look.accent), StrokeKind::Inside); }
        if play || resp.clicked() {
            self.at.insert(Tab::Home, 0);
            (self.head, self.row, self.fav) = (None, None, None);
        }
        if resp.long_touched() {
            self.at.insert(Tab::Home, 0);
            (self.head, self.row, self.fav, self.pop) = (None, None, None, Some(0));
        }
        play
    }

    /// Les jeux d'avant, de gauche à droite. Vrai si l'on touche celui déjà choisi.
    fn before(&mut self, ui: &mut Ui, row: Rect, v: &View, at: usize, images: &mut Images) -> bool {
        let first = self.first();
        let on = (self.spot() == Block::Recent && self.head.is_none()).then(|| at - first);
        let (touched, long) = rail(ui, row, &v.look, "derniers jeux", (v.recents.len() - first, 1.45), (on, self.follow), &mut |ui, i| {
            let r = &v.recents[i + first];
            let seen = match &r.picture { Some(img) => Some(images.picture(ui.ctx(), &format!("jeu {}", r.path.display()), img)), None => art(v, r, images) };
            (seen, clean(&r.name), r.system.map_or("", |s| s.0))
        });
        if let Some(i) = touched.or(long) {
            self.at.insert(Tab::Home, i + first);
            (self.head, self.row, self.fav) = (None, None, None);
            if long.is_some() { self.pop = Some(0) }
        }
        touched.is_some() && touched == on
    }

    /// Les jeux marqués d'une étoile. Vrai si l'on touche celui déjà choisi.
    fn loved(&mut self, ui: &mut Ui, row: Rect, v: &View, images: &mut Images) -> bool {
        let on = self.fav.filter(|_| self.spot() == Block::Loved && self.head.is_none());
        let list = &self.loves.1;
        let (touched, long) = rail(ui, row, &v.look, "favoris", (list.len(), if v.covers.none() { 1.45 } else { 1.0 }), (on, self.follow), &mut |_, i| {
            let Some((s, g)) = v.library.shelves.get(list[i].0).and_then(|s| Some((s, s.games.get(list[i].1)?))) else { return (None, String::new(), "") };
            (v.covers.file(s.system, &g.name).and_then(|f| images.art(&format!("{}/{}", s.system, g.name), &f)), clean(&g.name), s.system)
        });
        if let Some(i) = touched.or(long) {
            (self.head, self.row, self.fav) = (None, None, Some(i));
            if long.is_some() { self.pop = Some(0) }
        }
        touched.is_some() && touched == on
    }

    /// Une carte par console, et « Ajouter » toujours visible au bout.
    /// Vrai si l'on veut les images des jeux.
    fn consoles(&mut self, ui: &mut Ui, r: Rect, v: &View, images: &mut Images, out: &mut Vec<Action>) -> bool {
        let (look, l) = (&v.look, v.library);
        let (big, tall) = (r.height() > 70.0, r.height() - 6.0);
        let bare = self.offers(v);
        let add = Rect::from_min_size(pos2(r.right() - 130.0, r.top()), vec2(130.0, if bare { (tall - 8.0) / 2.0 } else { tall }));
        let mut folders = false;
        if bare {
            let b = add.translate(vec2(0.0, add.height() + 8.0));
            let text = v.covers.progress().map_or("Images".into(), |(a, n)| format!("{a} / {n}"));
            folders = tile(ui, b, look, Tile { icon: icon::SCREEN, text: &text, on: false, enabled: true, hold: false }).clicked();
            if self.row == Some(l.shelves.len() + 1) && self.head.is_none() { ui.painter().rect_stroke(b, 14.0, Stroke::new(3.0, look.accent), StrokeKind::Outside); }
        }
        if tile(ui, add, look, Tile { icon: icon::PLUS, text: "Ajouter", on: false, enabled: true, hold: false }).clicked() { out.push(Action::AddRoot) }
        if self.row == Some(l.shelves.len()) && self.head.is_none() { ui.painter().rect_stroke(add, 14.0, Stroke::new(3.0, look.accent), StrokeKind::Outside); }
        let list = Rect::from_min_max(r.min - vec2(0.0, 4.0), pos2(add.left() - 14.0, r.bottom()));
        if l.shelves.is_empty() {
            let t = if l.busy() { "Recherche des jeux…" } else { "Ajoutez le dossier de vos jeux : chaque console trouvée aura sa carte ici." };
            label(ui.painter(), pos2(list.left() + 2.0, r.top() + tall / 2.0), Align2::LEFT_CENTER, t, body(14.5), look.dim, list.width());
        }
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(list).id_salt("consoles"));
        let (source, carried, mut cards, mut open, mut grab) = (self.sliding(), self.held, vec![], None, None);
        let row = self.row.filter(|_| self.head.is_none());
        egui::ScrollArea::horizontal().id_salt("consoles").auto_shrink([false; 2]).scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .scroll_source(source)
            .show(&mut child, |ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                ui.horizontal(|ui| for (i, s) in l.shelves.iter().enumerate() {
                    let g = ui.painter().say_line(s.name.clone(), bold(14.5), look.text);
                    // Une grande carte montre la boîte du dernier jeu lancé sur cette console.
                    let last = v.lasts.get(i).and_then(|l| l.as_ref()).map(|l| &l.1).filter(|_| big);
                    let art = last.and_then(|r| art(v, r, images));
                    let wide = if big { (g.size().x + 40.0).max(if last.is_some() { 150.0 } else { 120.0 }) + if art.is_some() { tall } else { 34.0 } } else { g.size().x + 63.0 };
                    let (b, resp) = ui.allocate_exact_size(vec2(wide + 3.0, r.height()), Sense::click());
                    let b = Rect::from_min_size(b.min + vec2(3.0, 4.0), vec2(wide, tall));
                    let on = row == Some(i);
                    if on && !carried.is_some_and(|h| h.finger) { ui.scroll_to_rect(b.expand2(vec2(90.0, 0.0)), None) }
                    let p = ui.painter();
                    let ink = super::tint(s.system);
                    let n = format!("{} jeu{}", s.games.len(), if s.games.len() > 1 { "x" } else { "" });
                    if big {
                        let fill = mix(look.card, ink, if resp.hovered() || on { 0.30 } else { 0.16 });
                        p.rect_filled(b, 16.0, fill);
                        if let Some(t) = &art {
                            let q = Rect::from_min_size(pos2(b.right() - tall + 8.0, b.top() + 8.0), vec2(tall - 16.0, tall - 16.0));
                            picture_rounded(p, t, q, cover(t.resolution_vec2(), q.size()), 11);
                        } else {
                            p.with_clip_rect(b.shrink(4.0).intersect(ui.clip_rect())).text(pos2(b.right() - 26.0, b.bottom() - 24.0), Align2::CENTER_CENTER, icon::PAD, icons(64.0), mix(fill, ink, 0.28));
                        }
                        let lines = if last.is_some() { 3.0 } else { 2.0 };
                        let mut y = b.center().y - lines * 11.0 + 9.0;
                        p.galley(pos2(b.left() + 16.0, y - g.size().y / 2.0), g, look.text);
                        y += 22.0;
                        p.write(pos2(b.left() + 16.0, y), Align2::LEFT_CENTER, n, bold(12.5), mix(ink, look.text, 0.25));
                        if let Some(r) = last {
                            label(p, pos2(b.left() + 16.0, y + 20.0), Align2::LEFT_CENTER, &clean(&r.name), body(12.0), look.dim, wide - 32.0 - if art.is_some() { tall - 10.0 } else { 0.0 });
                        }
                    } else {
                        p.rect_filled(b, 14.0, if resp.hovered() || on { look.raised } else { look.card });
                        p.text(pos2(b.left() + 24.0, b.center().y), Align2::CENTER_CENTER, icon::PAD, icons(20.0), ink);
                        p.galley(pos2(b.left() + 44.0, b.center().y - 18.0), g, look.text);
                        p.write(pos2(b.left() + 44.0, b.center().y + 10.0), Align2::LEFT_CENTER, n, body(12.0), look.dim);
                    }
                    let held = carried.is_some_and(|h| h.at == i);
                    if on || held { p.rect_stroke(b, 14.0, Stroke::new(3.0, if held { look.text } else { look.accent }), StrokeKind::Inside); }
                    if resp.clicked() { open = Some(i) }
                    if resp.secondary_clicked() {
                        grab = Some(Held { at: i, finger: resp.long_touched(), moved: false });
                    }
                    cards.push(b);
                });
                if let Some(h) = grab {
                    (self.held, self.row, self.head, self.fav) = (grab, Some(h.at), None, None);
                }
                if carried.is_some() {
                    self.carry(ui, &cards, open, out);
                    open = None;
                }
            });
        if let Some(i) = open { self.turn(Tab::Shelf(i)) }
        folders
    }

    /// Une tuile par console, toutes visibles d'un coup. Rend la hauteur prise.
    fn tiles(&self, ui: &mut Ui, r: Rect, tabs: &[Tab], v: &View, to: &mut Option<Tab>) -> f32 {
        let (look, l, gap, high) = (&v.look, v.library, 8.0, 50.0);
        // Deux rangées si les noms y tiennent, davantage sinon.
        let cols = (((r.width() + gap) / (150.0 + gap)) as usize).max(tabs.len().div_ceil(2).min(((r.width() + gap) / (128.0 + gap)) as usize)).clamp(2, tabs.len().max(2));
        let w = (r.width() + gap) / cols as f32 - gap;
        let games = |n: usize| format!("{n} jeu{}", if n > 1 { "x" } else { "" });
        for (i, t) in tabs.iter().enumerate() {
            let b = Rect::from_min_size(r.min + vec2((i % cols) as f32 * (w + gap), (i / cols) as f32 * (high + gap)), vec2(w, high));
            let (ico, ink, name, n) = match *t {
                Tab::Shelf(i) => (icon::PAD, super::tint(l.shelves[i].system), l.shelves[i].name.clone(), games(l.shelves[i].games.len())),
                Tab::Loved => (icon::STAR, WARN, "Favoris".into(), games(l.favorites().len())),
                Tab::Found => (icon::SEARCH, look.accent, format!("« {} »", self.find), "Recherche".into()),
                _ => (icon::PLUS, look.accent, "Ajouter".into(), "Un dossier".into()),
            };
            let resp = ui.interact(b, egui::Id::unique(("console en tuile", i)), Sense::click());
            let (p, on) = (ui.painter(), *t == self.tab);
            p.rect_filled(b, 14.0, if on { look.accent } else { mix(look.card, ink, if resp.hovered() { 0.30 } else { 0.16 }) });
            let text = if on { look.over(look.accent) } else { look.text };
            p.text(pos2(b.left() + 23.0, b.center().y), Align2::CENTER_CENTER, ico, icons(20.0), if on { text } else { ink });
            super::fit(p, pos2(b.left() + 42.0, b.center().y - 9.0), Align2::LEFT_CENTER, &name, bold(13.5), text, w - 50.0);
            label(p, pos2(b.left() + 42.0, b.center().y + 10.0), Align2::LEFT_CENTER, &n, body(12.0), if on { text } else { look.dim }, w - 50.0);
            if resp.clicked() { *to = Some(*t) }
        }
        tabs.len().div_ceil(cols) as f32 * (high + gap) - gap
    }

    /// Dernière partie et temps de jeu d'un jeu de la liste.
    fn told(&self, system: &str, name: &str) -> String {
        let c = self.clocks.get(system).and_then(|c| c.get(name));
        told(c.map(|c| c.0.elapsed().map_or(0, |d| d.as_secs())), c.map_or(0, |c| c.1))
    }

    /// Les jeux en liste, avec un résumé. Vrai si l'on ouvre celui qui est choisi.
    fn rows(&mut self, ui: &mut Ui, r: Rect, v: &View, at: usize, cols: usize, images: &mut Images) -> bool {
        let (look, l) = (&v.look, v.library);
        if self.list.is_empty() {
            let t = if self.tab == Tab::Found { "Aucun jeu ne porte ce nom." } else { "Aucun jeu ici." };
            ui.painter().write(r.center(), Align2::CENTER_CENTER, t, body(16.0), look.dim);
            return false;
        }
        const HIGH: f32 = 62.0;
        const GAP: f32 = 8.0;
        let w = (r.width() + GAP) / cols as f32 - GAP;
        let (mut play, follow) = (false, std::mem::take(&mut self.follow));
        let mixed = !matches!(self.tab, Tab::Shelf(_));
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r).id_salt(("liste", self.tab)));
        child.set_clip_rect(r.expand2(vec2(6.0, 0.0)));
        super::dash::scroll().id_salt(("liste", self.tab)).show(&mut child, |ui| {
            let (space, _) = ui.allocate_exact_size(vec2(r.width(), self.list.len().div_ceil(cols) as f32 * (HIGH + GAP) + 6.0), Sense::hover());
            let spot = |i: usize| Rect::from_min_size(space.min + vec2((i % cols) as f32 * (w + GAP), 4.0 + (i / cols) as f32 * (HIGH + GAP)), vec2(w, HIGH));
            if follow { ui.scroll_to_rect(spot(at).expand2(vec2(0.0, 24.0)), None) }
            let top = ((ui.clip_rect().top() - space.top()) / (HIGH + GAP)).max(0.0) as usize * cols;
            for (i, &(s, g)) in self.list.iter().enumerate().skip(top).take(cols * ((r.height() / HIGH) as usize + 3)) {
                let b = spot(i);
                if !ui.is_rect_visible(b) { continue }
                let (shelf, game) = (&l.shelves[s], &l.shelves[s].games[g]);
                let on = i == at && self.head.is_none();
                let resp = ui.interact(b, egui::Id::unique(("ligne de jeu", i)), Sense::click());
                let p = ui.painter();
                p.rect_filled(b, 14.0, if on || resp.hovered() { look.raised } else { look.card });
                let case = Rect::from_min_size(b.min + vec2(6.0, 6.0), vec2(64.0, HIGH - 12.0));
                match v.covers.file(shelf.system, &game.name).and_then(|f| images.art(&format!("{}/{}", shelf.system, game.name), &f)) {
                    Some(t) => {
                        let k = (case.width() / t.resolution_vec2().x).min(case.height() / t.resolution_vec2().y);
                        picture_rounded(p, &t, Rect::from_center_size(case.center(), t.resolution_vec2() * k), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), 6);
                    }
                    None => { p.text(case.center(), Align2::CENTER_CENTER, icon::PAD, icons(24.0), super::tint(shelf.system)); }
                }
                let loved = l.loves((s, g));
                let (x, room) = (case.right() + 12.0, b.right() - case.right() - if loved { 50.0 } else { 24.0 });
                label(p, pos2(x, b.center().y - 11.0), Align2::LEFT_CENTER, &clean(&game.name), bold(15.0), look.text, room);
                let mut line = self.told(shelf.system, &game.name);
                if mixed { line = format!("{}  ·  {line}", shelf.name) }
                if let Some(t) = version(&game.name) { line += &format!("  ·  {t}") }
                label(p, pos2(x, b.center().y + 12.0), Align2::LEFT_CENTER, &line, body(12.5), look.dim, room);
                if loved { p.text(pos2(b.right() - 22.0, b.center().y), Align2::CENTER_CENTER, icon::STAR, icons(15.0), WARN); }
                if on { p.rect_stroke(b, 14.0, Stroke::new(3.0, look.accent), StrokeKind::Outside); }
                if resp.clicked() {
                    // Le premier appui suffit quand la page du jeu s'ouvre par-dessus.
                    play |= on || !v.helped;
                    self.at.insert(self.tab, i);
                    self.head = None;
                }
                if resp.long_touched() {
                    self.at.insert(self.tab, i);
                    (self.head, self.pop) = (None, Some(0));
                }
            }
        });
        images.trim("jaquette ", 140);
        images.trim("flou ", 40);
        play
    }

    /// Les jeux d'une étagère. Vrai si l'on touche celui qui est déjà choisi.
    #[allow(clippy::too_many_arguments)]
    fn grid(&mut self, ui: &mut Ui, r: Rect, v: &View, at: usize, (cols, size, gap, slim): (usize, Vec2, f32, bool), last: Option<(usize, &crate::recents::Recent)>, images: &mut Images) -> bool {
        let (look, l) = (&v.look, v.library);
        if self.list.is_empty() {
            let t = if self.tab == Tab::Found { "Aucun jeu ne porte ce nom." } else { "Aucun jeu ici." };
            ui.painter().write(r.center(), Align2::CENTER_CENTER, t, body(16.0), look.dim);
            return false;
        }
        // Le nom s'écrit sous la boîte, s'il y en a une.
        let named = v.now.bool("home.names");
        let (w, high) = ((r.width() + gap) / cols as f32 - gap, size.y + if slim { 0.0 } else if named { 30.0 } else { 6.0 });
        let img = vec2(w, size.y);
        let mut play = false;
        let follow = std::mem::take(&mut self.follow);
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r).id_salt(("grille", self.tab)));
        child.set_clip_rect(r.expand2(vec2(6.0, 0.0)));
        super::dash::scroll().id_salt(("grille", self.tab))
            .show(&mut child, |ui| {
                let rows = self.list.len().div_ceil(cols);
                if let Some((i, game)) = last {
                    let (b, resp) = ui.allocate_exact_size(vec2(r.width(), 96.0), Sense::click());
                    if self.last && follow { ui.scroll_to_rect(b.expand(20.0), None) }
                    self.banner(ui, b.shrink2(vec2(0.0, 5.0)), v, game, images);
                    if resp.clicked() {
                        play = true;
                        self.at.insert(self.tab, i);
                        (self.last, self.head) = (true, None);
                    }
                    if resp.long_touched() {
                        self.at.insert(self.tab, i);
                        (self.last, self.head, self.pop) = (true, None, Some(0));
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
                    let box_art = v.covers.file(shelf.system, &game.name).and_then(|f| images.art(&format!("{}/{}", shelf.system, game.name), &f));
                    if let Some(t) = &box_art {
                        // La boîte entière, posée sur l'étagère.
                        let k = (img.x / t.resolution_vec2().x).min(img.y / t.resolution_vec2().y);
                        let q = t.resolution_vec2() * k;
                        frame = Rect::from_min_size(pos2(case.center().x - q.x / 2.0, case.bottom() - q.y), q);
                        p.rect_filled(frame.translate(vec2(0.0, 4.0)), 9.0, Color32::from_black_alpha(90));
                        picture_rounded(p, t, frame, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), 9);
                    } else if slim {
                        p.rect_filled(case, 12.0, look.card);
                        // La couleur de la console, utile quand la liste en mêle plusieurs.
                        p.rect_filled(Rect::from_center_size(case.left_center() + vec2(13.0, 0.0), vec2(4.0, 26.0)), 2.0, super::tint(shelf.system));
                        let write = |size, rows| {
                            let mut job = egui::text::LayoutJob::simple(clean(&game.name), bold(size), look.text, w - if l.loves((s, g)) { 56.0 } else { 34.0 });
                            job.wrap.max_rows = rows;
                            p.layout_job(job)
                        };
                        // La fin d'un titre dit souvent duquel il s'agit : plutôt plus petit que coupé.
                        let mut t = write(14.0, 2);
                        if t.elided { t = write(12.5, 3) }
                        p.galley(pos2(case.left() + 24.0, case.center().y - t.size().y / 2.0), t, look.text);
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
                        p.rect_stroke(frame, if box_art.is_some() { 9.0 } else { 12.0 }, Stroke::new(3.0 * grow, look.accent), StrokeKind::Outside);
                    }
                    if named && box_art.is_some() { label(p, pos2(b.center().x, b.bottom() - 13.0), Align2::CENTER_CENTER, &clean(&game.name), bold(12.5), if on { look.text } else { look.dim }, w - 4.0); }
                    if resp.clicked() {
                        play |= on;
                        self.at.insert(self.tab, i);
                        (self.head, self.last) = (None, false);
                    }
                    if resp.long_touched() {
                        self.at.insert(self.tab, i);
                        (self.head, self.last, self.pop) = (None, false, Some(0));
                    }
                }
            });
        images.trim("jaquette ", 140);
        images.trim("flou ", 40);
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
            None => art(v, game, images),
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
    fn menu(&mut self, ui: &mut Ui, all: Rect, v: &View, source: &str, at: usize, key: Option<Key>, images: &mut Images, out: &mut Vec<Action>) {
        let look = &v.look;
        let Some(c) = self.choice(v.library, v.recents) else { return self.pop = None };
        let place = self.aimed();
        let loved = place.is_some_and(|a| v.library.loves(a));
        let console = if c.shelf.is_empty() { "Régler toute la console".into() } else { format!("Régler tous les jeux {}", c.shelf) };
        let mut rows: Vec<(&str, &str, u8)> = vec![(icon::PLAY, "Jouer", 0), (icon::RESET, "Jouer depuis le début", 1)];
        if c.rank.is_none() { rows.push((icon::STAR, if loved { "Retirer des favoris" } else { "Ajouter aux favoris" }, 2)) }
        let over = v.stats.is_done(c.system, c.name);
        if !c.system.is_empty() { rows.push((icon::CHECK, if over { "Jeu pas encore fini" } else { "Marquer comme fini" }, 7)) }
        rows.push((icon::SLIDERS, "Régler ce jeu", 3));
        rows.push((icon::CHIP, &console, 4));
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
        // La boîte à gauche, s'il y a la place.
        let art = v.covers.file(c.system, c.name).and_then(|f| images.art(&format!("{}/{}", c.system, c.name), &f)).filter(|_| all.width() > 640.0);
        let left = if art.is_some() { 220.0 } else { 0.0 };
        let facts = match c.rank.and_then(|r| v.recents.get(r)) {
            Some(r) => told(r.age, r.played),
            None => self.told(c.system, c.name),
        };
        let size = vec2(all.width().min(480.0 + left) - 20.0, 88.0 + rows.len() as f32 * 52.0);
        let r = Rect::from_center_size(all.center(), size);
        ui.interact(r, egui::Id::unique("fenêtre du jeu"), Sense::click());
        let p = ui.painter().clone();
        p.rect_filled(all, 0.0, Color32::from_black_alpha(150));
        p.rect_filled(r, 20.0, look.panel);
        p.rect_stroke(r, 20.0, Stroke::new(1.5, look.raised), StrokeKind::Inside);
        if let Some(t) = &art {
            let k = (left - 26.0) / t.resolution_vec2().x;
            let k = k.min((r.height() - 40.0) / t.resolution_vec2().y);
            picture_rounded(&p, t, Rect::from_center_size(pos2(r.left() + 14.0 + left / 2.0, r.center().y), t.resolution_vec2() * k), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), 12);
        }
        label(&p, r.left_top() + vec2(20.0 + left, 28.0), Align2::LEFT_CENTER, &clean(c.name), title(19.0), look.text, r.width() - left - 40.0);
        let facts = if over { format!("Fini  ·  {facts}") } else { facts };
        let line = if c.shelf.is_empty() { facts } else { format!("{}  ·  {facts}", c.shelf) };
        label(&p, r.left_top() + vec2(20.0 + left, 54.0), Align2::LEFT_CENTER, &line, body(13.5), look.dim, r.width() - left - 40.0);
        for (i, (ico, text, act)) in rows.iter().enumerate() {
            let b = Rect::from_min_size(r.min + vec2(12.0 + left, 76.0 + i as f32 * 52.0), vec2(r.width() - left - 24.0, 46.0));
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
                2 => match place { Some(a) => Action::Love(a), None => return self.pop = None },
                3 => set("configure", "game"),
                4 => set("configure", "folder"),
                7 => Action::Done(c.system.into(), c.name.into()),
                _ => Action::Recent(at, false),
            });
            close = true;
        }
        if close { self.pop = None }
    }
}

/// « hier · 2 h 05 de jeu ».
fn told(age: Option<u64>, played: u64) -> String {
    let Some(a) = age else { return "Jamais joué".into() };
    let last = format!("Joué {}", ago(a));
    if played >= 60 { format!("{last}  ·  {} de jeu", span(played)) } else { last }
}

/// D'où vient cette version, d'après le nom du fichier : « (Europe) (En,Fr) ».
fn version(name: &str) -> Option<&'static str> {
    // Seulement dans les parenthèses : un titre peut contenir les mêmes lettres.
    let marks = &name[name.find(['(', '['])?..];
    let has = |w: &[&str]| marks.split(['(', ')', ',', ' ', '_', '[', ']']).any(|x| w.contains(&x));
    if has(&["France", "Fr", "F"]) { Some("En français") } else if has(&["Europe", "E"]) { Some("Version Europe") }
        else if has(&["USA", "U"]) { Some("Version USA") } else if has(&["Japan", "J"]) { Some("Version Japon") } else { None }
}

/// La boîte d'un jeu, si on l'a.
fn art(v: &View, r: &crate::recents::Recent, images: &mut Images) -> Option<egui::TextureHandle> {
    let id = r.system?.0;
    let f = v.covers.file(id, &r.name)?;
    images.art(&format!("{id}/{}", r.name), &f)
}

/// Une rangée de jeux qui défile de côté : `n` cases, plus ou moins larges. Rend celle
/// qu'on touche, et celle où le doigt reste posé.
#[allow(clippy::too_many_arguments)]
fn rail(ui: &mut Ui, row: Rect, look: &super::Look, id: &str, (n, shape): (usize, f32), (chosen, follow): (Option<usize>, bool), game: &mut dyn FnMut(&Ui, usize) -> (Option<egui::TextureHandle>, String, &'static str)) -> (Option<usize>, Option<usize>) {
    let (card, cw) = (row.height(), row.height() * shape);
    let (mut touched, mut long) = (None, None);
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(row.expand2(vec2(0.0, 5.0))).id_salt(id));
    egui::ScrollArea::horizontal().id_salt(id).auto_shrink([false; 2]).scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .scroll_source(egui::scroll_area::ScrollSource { drag: egui::scroll_area::DragScroll::Always, ..Default::default() })
        .show(&mut child, |ui| {
            let (space, _) = ui.allocate_exact_size(vec2(n as f32 * (cw + 12.0), card + 8.0), Sense::hover());
            for i in 0..n {
                let b = Rect::from_min_size(space.min + vec2(3.0 + i as f32 * (cw + 12.0), 5.0), vec2(cw, card));
                let on = chosen == Some(i);
                if on && follow { ui.scroll_to_rect(b.expand2(vec2(cw * 0.6, 0.0)), None) }
                if !ui.is_rect_visible(b) { continue }
                let resp = ui.interact(b, egui::Id::unique((id, i)), Sense::click());
                let grow = ui.ctx().animate_bool_with_time(resp.id.with("choisi"), on, 0.12);
                let (seen, name, system) = game(ui, i);
                let p = ui.painter();
                // Un titre long prend deux lignes.
                let mut job = egui::text::LayoutJob::simple(name, bold(12.0), if on { look.text } else { mix(look.dim, look.text, 0.4) }, cw - 14.0);
                (job.wrap.max_rows, job.halign) = (2, egui::Align::Center);
                let ink = super::tint(system);
                if seen.is_none() {
                    // Sans image, c'est le titre qu'on doit lire de loin.
                    p.rect_filled(b, 14.0, mix(look.card, ink, if on { 0.34 } else { 0.18 }));
                    p.rect_filled(Rect::from_min_max(b.min + vec2(14.0, 12.0), pos2(b.left() + 38.0, b.top() + 16.0)), 2.0, mix(ink, look.text, 0.15));
                    (job.wrap.max_rows, job.halign) = (((card - 34.0) / 17.0).max(2.0) as usize, egui::Align::Min);
                    job.wrap.max_width = cw - 26.0;
                    job.sections.iter_mut().for_each(|s| (s.format.font_id, s.format.color) = (bold(13.5), look.text));
                    p.galley(b.min + vec2(14.0, 23.0), p.layout_job(job), look.text);
                    if grow > 0.0 { p.rect_stroke(b, 14.0, Stroke::new(3.0 * grow, look.accent), StrokeKind::Outside); }
                    if resp.clicked() { touched = Some(i) }
                    if resp.long_touched() { long = Some(i) }
                    continue;
                }
                let t = p.layout_job(job);
                let foot = Rect::from_min_max(pos2(b.left(), b.bottom() - t.size().y - 9.0), b.max);
                if let Some(t) = seen { picture_rounded(p, &t, b, cover(t.resolution_vec2(), b.size()), 14) }
                p.rect_filled(foot, CornerRadius { sw: 14, se: 14, ..Default::default() }, look.panel.gamma_multiply(0.88));
                p.galley(pos2(foot.center().x, foot.center().y - t.size().y / 2.0), t, look.text);
                if grow > 0.0 {
                    let c = pos2(b.center().x, (b.top() + foot.top()) / 2.0);
                    p.circle_filled(c, 19.0 * grow, look.accent);
                    p.text(c, Align2::CENTER_CENTER, icon::PLAY, icons(18.0 * grow), look.over(look.accent));
                    p.rect_stroke(b, 14.0, Stroke::new(3.0 * grow, look.accent), StrokeKind::Outside);
                }
                if resp.clicked() { touched = Some(i) }
                if resp.long_touched() { long = Some(i) }
            }
        });
    (touched, long)
}

/// Le nom sans les précisions de version : « Zelda (USA) (Rev 1) » devient « Zelda ».
pub fn clean(name: &str) -> String {
    let t = name.split([' ', '_']).take_while(|w| !w.starts_with(['(', '['])).collect::<Vec<_>>().join(" ");
    if t.is_empty() { return name.into() }
    // Les listes rangent l'article après le nom : « Addams Family, The ».
    for a in ["The", "Les", "Le", "La", "L'"] {
        if let Some((front, rest)) = t.split_once(&format!(", {a}")) && (rest.is_empty() || rest.starts_with(" - ")) {
            return format!("{a}{}{front}{rest}", if a.ends_with('\'') { "" } else { " " });
        }
    }
    t
}

/// Pour ouvrir un fichier à la main, sans dossier.
pub fn by_hand() -> Action {
    Action::Browse(&[], BrowseFor::Game)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn articles_come_back_in_front() {
        assert_eq!(clean("Addams Family, The (USA)"), "The Addams Family");
        assert_eq!(clean("Legend of Zelda, The - Link's Awakening (France)"), "The Legend of Zelda - Link's Awakening");
        assert_eq!(clean("Schtroumpfs, Les"), "Les Schtroumpfs");
        assert_eq!(clean("Lion, Laurent (Europe)"), "Lion, Laurent");
        assert_eq!(clean("(Prototype)"), "(Prototype)");
    }

    #[test]
    fn a_list_line_says_where_the_version_comes_from() {
        assert_eq!(version("Zelda (Europe) (En,Fr,De)"), Some("En français"));
        assert_eq!(version("Tetris (USA) (Rev 1)"), Some("Version USA"));
        assert_eq!((version("F E U"), version("Chakan")), (None, None));
        assert_eq!((told(None, 0), told(Some(90000), 7500)), ("Jamais joué".into(), "Joué hier  ·  2 h 05 de jeu".into()));
    }

    #[test]
    fn home_blocks_share_the_height() {
        use Block::*;
        let sum = |p: &[(Block, f32)]| p.iter().map(|b| b.1 + if b.0 == Hero { 0.0 } else { HEAD }).sum::<f32>() + (p.len() - 1) as f32 * APART;
        // Tout l'écran sert, dans l'ordre du joueur.
        let p = share(&[Shelves, Recent, Hero, Loved], 610.0, 94.0);
        assert!((sum(&p) - 610.0).abs() < 0.01 && p[2] == (Hero, 610.0 - 36.0 - 78.0 - 94.0 - 240.0));
        // Sur un petit écran, rien n'est écrasé : la page défile.
        let p = share(&[Hero, Recent, Shelves, Loved], 430.0, 94.0);
        assert!(p[0].1 == LEAST && sum(&p) > 430.0);
        // La rangée suivante dépasse un peu : on voit qu'il y a une suite.
        assert!(sum(&p[..3]) < 430.0 - HEAD);
        let p = share(&[Loved, Shelves, Recent], 430.0, 94.0);
        assert!(sum(&p) <= 430.0 && p[0].1 > 100.0);
        assert_eq!(share(&[Shelves], 100.0, 94.0), [(Shelves, 94.0)]);
    }
}
