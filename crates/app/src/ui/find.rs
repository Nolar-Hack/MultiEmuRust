//! Ce que le jeu ne montre pas : trouvailles posées sur la carte, liste de ce
//! qui reste à prendre, vraies statistiques des Pokémon.

use super::*;
use companion::{Secret, Spot, SpotKind, Status, Stored};
use std::sync::Arc;

const HIDE: Color32 = Color32::from_rgb(0xB0, 0x7C, 0xFF);
const LOOT: Color32 = Color32::from_rgb(0xFF, 0xC2, 0x3D);

/// Rayon de l'inventaire qui n'est pas une chose possédée.
pub const TO_FIND: &str = "À trouver";

/// Fiche d'un Pokémon du joueur.
#[derive(Clone, Copy, PartialEq)]
pub enum Sheet { Moves, Stats, More }

fn mark(k: SpotKind) -> (&'static str, &'static str, Color32) {
    match k {
        SpotKind::Item => (icon::BAG, "Objet au sol", LOOT),
        SpotKind::Hidden => (icon::SEARCH, "Objet caché", HIDE),
        SpotKind::Chest => (icon::BAG, "Coffre", LOOT),
        SpotKind::Trainer => (icon::SWORD, "Dresseur", BAD),
        SpotKind::Monster => (icon::STAR, "Pokémon unique", GOOD),
        SpotKind::Tree => (icon::LEAF, "Arbre à baies", GOOD),
        SpotKind::Door => (icon::HOME, "Entrée", Color32::from_rgb(0x5A, 0xA9, 0xFF)),
        SpotKind::Grass => (icon::LEAF, "Hautes herbes", GOOD),
        SpotKind::Person => (icon::PLACE, "", WARN),
    }
}

/// Selon le réglage : tout, sans les cachettes, ou rien.
fn wanted(v: &View, s: &Spot) -> bool {
    match v.now.text("map.loot") { "none" => false, "seen" => s.kind != SpotKind::Hidden, _ => true }
}

impl Dash {
    /// Pokémon sauvages du lieu : les manquants d'abord, sans doublon.
    fn wild<'a>(s: &'a Status) -> Vec<(&'a companion::Wild, &'a companion::Entry)> {
        let mut list: Vec<(&companion::Wild, &companion::Entry)> = vec![];
        for w in &s.wild {
            if let Some(e) = s.dex.get((w.number as usize).wrapping_sub(1)) && !list.iter().any(|x| x.0.number == w.number) {
                list.push((w, e));
            }
        }
        list.sort_by_key(|x| x.1.caught);
        list
    }

    /// Pose les trouvailles sur la carte. Rend celle qu'on vient de toucher.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn spots(&mut self, ui: &Ui, p: &egui::Painter, v: &View, images: &mut Images, list: &[Spot], zoom: f32, at: &dyn Fn(f32, f32) -> Pos2, small: bool, tap: Option<Pos2>) -> Option<usize> {
        let clock = ui.input(|i| i.time);
        let wild: Vec<u16> = v.status.map_or(vec![], |s| Self::wild(s).iter().filter(|x| !x.1.caught).map(|x| x.0.number).collect());
        let k = zoom.sqrt().clamp(0.75, 1.5) * if small { 0.72 } else { 1.0 };
        let mut near: Option<(f32, usize)> = None;
        for (i, s) in list.iter().enumerate().filter(|(_, s)| wanted(v, s)) {
            let c = at(s.x, s.y);
            if !p.clip_rect().expand(20.0).contains(c) || small && s.done {
                continue;
            }
            let (ico, _, ink) = mark(s.kind);
            let r = match s.kind { SpotKind::Door => 6.5, SpotKind::Trainer => 8.5, SpotKind::Grass => 15.0, _ => 12.0 } * k;
            // Une porte ne mérite un repère que si l'on voit la carte de près.
            if s.kind == SpotKind::Door && (small || zoom < 0.9) {
                continue;
            }
            let dark = Color32::from_black_alpha(170);
            if s.done {
                p.circle(c, r * 0.6, v.look.panel.gamma_multiply(0.7), Stroke::new(1.0, dark));
                p.text(c, Align2::CENTER_CENTER, icon::CHECK, icons(r * 0.8), GOOD);
            } else if s.kind == SpotKind::Grass {
                if wild.is_empty() {
                    continue;
                }
                // Les manquants se montrent l'un après l'autre.
                let turn = clock / 1.8 + i as f64 * 0.37;
                let n = wild[(turn as usize + i) % wild.len()];
                p.circle(c, r, v.look.panel.gamma_multiply(0.8), Stroke::new(2.0, GOOD));
                self.portrait(ui, Rect::from_center_size(c, Vec2::splat(r * 1.9)), v, images, n, false);
            } else {
                let beat = if s.kind == SpotKind::Hidden { (clock * 3.0 + i as f64).sin() as f32 * 0.5 + 0.5 } else { 0.0 };
                p.circle(c, r + beat * 2.0 * k, mix(v.look.panel, ink, 0.25), Stroke::new(if small { 1.5 } else { 2.0 }, ink));
                match &s.picture {
                    Some(pic) => picture(p, &images.picture(ui.ctx(), &format!("objet {}", s.name), pic), Rect::from_center_size(c, Vec2::splat(r * 1.7))),
                    None => { p.text(c, Align2::CENTER_CENTER, ico, icons(r * 1.15), ink); }
                }
            }
            if s.kind == SpotKind::Door && zoom >= 1.5 && !small && s.name != "Sortie" {
                let g = p.say_line(s.name.clone(), bold(11.5), Color32::WHITE);
                let b = Rect::from_center_size(c + vec2(0.0, r + 10.0), g.size() + vec2(10.0, 3.0));
                p.rect_filled(b, 7.0, dark);
                p.galley(b.center() - g.size() / 2.0, g, Color32::WHITE);
            }
            if let Some(d) = tap.map(|t| (t - c).length()).filter(|d| *d < (r + 9.0).max(20.0) && near.is_none_or(|n| *d < n.0)) {
                near = Some((d, i));
            }
        }
        near.map(|n| n.1)
    }

    /// Fiche de la trouvaille touchée, en bas de la carte.
    pub(super) fn found(&mut self, ui: &mut Ui, r: Rect, v: &View, images: &mut Images, m: &Map, out: &mut Vec<Action>) {
        let Some(s) = self.found.and_then(|(place, i)| (place == m.place).then(|| m.spots.get(i))?) else { self.found = None; return };
        let look = v.look;
        let q = Rect::from_min_max(pos2(r.left() + 8.0, r.bottom() - 76.0), pos2(r.right() - 64.0, r.bottom() - 8.0));
        // Le fond arrête le doigt.
        ui.interact(q, ui.scope_id().with("trouvaille"), Sense::click());
        let (ico, kind, ink) = mark(s.kind);
        let p = ui.painter().clone();
        p.rect_filled(q, 16.0, look.panel.gamma_multiply(0.96));
        p.rect_stroke(q, 16.0, Stroke::new(1.5, ink), StrokeKind::Inside);
        let c = pos2(q.left() + 31.0, q.center().y);
        let wild = v.status.map_or(vec![], Self::wild);
        match (&s.picture, s.kind, wild.first()) {
            (Some(pic), ..) => picture(&p, &images.picture(ui.ctx(), &format!("objet {}", s.name), pic), Rect::from_center_size(c, Vec2::splat(42.0))),
            (_, SpotKind::Grass, Some(w)) => self.portrait(ui, Rect::from_center_size(c, Vec2::splat(52.0)), v, images, w.0.number, false),
            _ => { p.text(c, Align2::CENTER_CENTER, ico, icons(26.0), ink); }
        }
        let walks = v.status.is_some_and(|s| s.walks && s.battle.is_none());
        let room = q.width() - 66.0 - if walks { 140.0 } else { 44.0 };
        let x = q.left() + 60.0;
        let (name, under) = if s.kind == SpotKind::Grass {
            let left: Vec<_> = wild.iter().filter(|w| !w.1.caught).collect();
            (if left.is_empty() { "Tous capturés ici".into() } else { format!("{} à capturer ici", left.len()) }, left.iter().map(|w| format!("{} {} %", nice(&w.1.name), w.0.chance)).collect::<Vec<_>>().join(", "))
        } else {
            let state = match s.kind { _ if !s.done => "", SpotKind::Trainer => "battu", _ => "déjà pris" };
            (if s.name.is_empty() { kind.to_string() } else { nice(&s.name) }, [if s.name == kind { "" } else { kind }, state, s.note.as_str()].iter().filter(|t| !t.is_empty()).copied().collect::<Vec<_>>().join("  ·  "))
        };
        label(&p, pos2(x, q.top() + 18.0), Align2::LEFT_CENTER, &name, bold(15.5), look.text, room);
        // Une équipe de dresseur tient sur deux lignes.
        let mut job = egui::text::LayoutJob::simple(under, body(12.5), look.dim, room);
        job.wrap.max_rows = 2;
        p.galley(pos2(x, q.top() + 29.0), ui.painter().layout_job(job), look.dim);
        let cross = Rect::from_center_size(pos2(q.right() - 22.0, q.center().y), vec2(42.0, 60.0));
        p.text(cross.center(), Align2::CENTER_CENTER, icon::CROSS, icons(17.0), look.dim);
        if walks {
            let b = Rect::from_min_max(pos2(q.right() - 136.0, q.top() + 13.0), pos2(q.right() - 44.0, q.bottom() - 13.0));
            if tile(ui, b, &look, Tile { icon: icon::PLACE, text: "Y aller", on: true, enabled: true, hold: false }).clicked() {
                // Devant la porte ou l'objet : le jeu trouve le chemin jusqu'à la case voisine.
                self.goal = Some((pos2(s.x, s.y), ui.input(|i| i.time)));
                out.push(Action::Order(Order::Go(s.x as i32, s.y as i32)));
            }
        }
        if ui.interact(cross, ui.scope_id().with("fermer trouvaille"), Sense::click()).clicked() {
            self.found = None;
        }
    }

    /// Nombre de choses qui attendent encore sur cette carte, hors portes et dresseurs.
    pub(super) fn waiting(v: &View, m: &Map) -> usize {
        let wild = v.status.map_or(0, |s| Self::wild(s).iter().filter(|w| !w.1.caught).count());
        wild + m.spots.iter().filter(|s| !s.done && wanted(v, s) && !matches!(s.kind, SpotKind::Door | SpotKind::Trainer | SpotKind::Grass | SpotKind::Person)).count()
    }

    /// Tout ce que ce lieu contient. Toucher une ligne la montre sur la carte.
    pub(super) fn hunt(&mut self, ui: &mut Ui, r: Rect, v: &View, images: &mut Images, m: &Map) {
        let look = v.look;
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r.shrink(10.0)).id_salt("à trouver ici"));
        scroll().id_salt("à trouver ici").show(&mut child, |ui| {
            if back(ui, &look, &format!("À trouver : {}", nice(&m.title))) {
                self.hunting = false;
            }
            let wild = v.status.map_or(vec![], Self::wild);
            if !wild.is_empty() {
                let left = wild.iter().filter(|w| !w.1.caught).count();
                head(ui, &look, &if left == 0 { "Pokémon : tous capturés".into() } else { format!("Pokémon  ·  {left} à capturer") });
                let cols = (ui.available_width() / 92.0).floor().max(1.0) as usize;
                let w = (ui.available_width() + 7.0) / cols as f32 - 7.0;
                for row in wild.chunks(cols) {
                    let (q, _) = ui.allocate_exact_size(vec2(ui.available_width(), 104.0), Sense::hover());
                    for (i, (w0, e)) in row.iter().enumerate() {
                        let b = Rect::from_min_size(q.min + vec2(i as f32 * (w + 7.0), 0.0), vec2(w, 98.0));
                        let resp = ui.interact(b, ui.scope_id().with(("à capturer", e.number)), Sense::click());
                        ui.painter().rect_filled(b, 14.0, if resp.is_pointer_button_down_on() { look.raised } else { look.card });
                        self.portrait(ui, Rect::from_center_size(pos2(b.center().x, b.top() + 34.0), Vec2::splat(58.0)), v, images, e.number, false);
                        let p = ui.painter();
                        fit(p, pos2(b.center().x, b.bottom() - 25.0), Align2::CENTER_CENTER, &nice(&e.name), bold(12.5), look.text, w - 8.0);
                        fit(p, pos2(b.center().x, b.bottom() - 10.0), Align2::CENTER_CENTER, &format!("{} %  ·  N. {}", w0.chance, w0.high), body(11.0), look.dim, w - 8.0);
                        ball(p, pos2(b.right() - 12.0, b.top() + 12.0), 6.5, &look, e.caught);
                        if resp.clicked() {
                            self.open_sheet(v, e.number);
                            self.tab = Tab::Dex;
                        }
                    }
                }
            }
            for (title, kinds) in [("Objets", &[SpotKind::Item, SpotKind::Hidden, SpotKind::Chest, SpotKind::Tree][..]), ("Pokémon uniques", &[SpotKind::Monster]), ("Dresseurs", &[SpotKind::Trainer]), ("Portes et passages", &[SpotKind::Door])] {
                let mut list: Vec<(usize, &Spot)> = m.spots.iter().enumerate().filter(|(_, s)| kinds.contains(&s.kind) && wanted(v, s) && s.name != "Sortie").collect();
                if list.is_empty() {
                    continue;
                }
                let done = list.iter().filter(|s| s.1.done).count();
                head(ui, &look, &if kinds[0] == SpotKind::Door { title.into() } else { format!("{title}  ·  {done} / {}", list.len()) });
                list.sort_by_key(|s| s.1.done);
                for (i, s) in list {
                    if line(ui, &look, images, s, i) {
                        (self.hunting, self.found) = (false, Some((m.place, i)));
                        self.center = Some(pos2(s.x, s.y));
                    }
                }
            }
            if wild.is_empty() && !m.spots.iter().any(|s| wanted(v, s)) {
                note(ui, &look, "Rien de connu à cet endroit.");
            }
        });
    }

    /// Tout le jeu, lieu par lieu.
    pub(super) fn zones(&mut self, ui: &mut Ui, look: &Look, s: &Status, images: &mut Images) {
        let (all, have) = s.zones.iter().flat_map(|z| &z.things).fold((0, 0), |a, t| (a.0 + 1, a.1 + t.have as usize));
        let (q, _) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::hover());
        let p = ui.painter();
        label(p, pos2(q.left() + 4.0, q.top() + 14.0), Align2::LEFT_CENTER, &format!("{have} trouvé{} sur {all}", if have > 1 { "s" } else { "" }), title(17.0), look.text, 260.0);
        label(p, pos2(q.right() - 4.0, q.top() + 14.0), Align2::RIGHT_CENTER, "cachettes comprises", body(12.5), look.dim, 160.0);
        bar(p, Rect::from_min_max(pos2(q.left(), q.top() + 28.0), pos2(q.right(), q.top() + 35.0)), have as f32 / all.max(1) as f32, look.raised, look.accent);
        for (i, z) in s.zones.iter().enumerate() {
            let got = z.things.iter().filter(|t| t.have).count();
            let full = got == z.things.len();
            let (q, _) = ui.allocate_exact_size(vec2(ui.available_width(), 50.0), Sense::hover());
            let b = Rect::from_min_size(q.min, vec2(q.width(), 46.0));
            let resp = ui.interact(b, ui.scope_id().with(("lieu", i)), Sense::click());
            let open = if self.zone.0 { self.zone.1 == z.name } else { z.here };
            let p = ui.painter();
            p.rect_filled(b, 14.0, if resp.is_pointer_button_down_on() { look.raised } else if z.here { mix(look.card, look.accent, 0.2) } else { look.card });
            p.text(pos2(b.left() + 24.0, b.center().y), Align2::CENTER_CENTER, if full { icon::CHECK } else { icon::PLACE }, icons(19.0), if full { GOOD } else { look.accent });
            label(p, pos2(b.left() + 46.0, b.center().y), Align2::LEFT_CENTER, &nice(&z.name), bold(14.5), look.text, b.width() - 200.0);
            bar(p, Rect::from_min_max(pos2(b.right() - 146.0, b.center().y - 3.5), pos2(b.right() - 66.0, b.center().y + 3.5)), got as f32 / z.things.len().max(1) as f32, look.raised, if full { GOOD } else { look.accent });
            label(p, pos2(b.right() - 14.0, b.center().y), Align2::RIGHT_CENTER, &format!("{got} / {}", z.things.len()), bold(13.5), look.dim, 48.0);
            if resp.clicked() {
                self.zone = (true, if open { String::new() } else { z.name.clone() });
            }
            if !open {
                continue;
            }
            let cols = if ui.available_width() > 460.0 { 3 } else { 2 };
            let w = (ui.available_width() + 7.0) / cols as f32 - 7.0;
            // Les objets pareils tiennent sur une seule tuile, avec leur nombre.
            let mut piles: Vec<(&companion::Thing, usize)> = vec![];
            for t in &z.things {
                match piles.iter_mut().find(|(o, _)| (&o.name, &o.note, o.have) == (&t.name, &t.note, t.have)) { Some(o) => o.1 += 1, None => piles.push((t, 1)) }
            }
            for row in piles.chunks(cols) {
                let (q, _) = ui.allocate_exact_size(vec2(ui.available_width(), 43.0), Sense::hover());
                for (i, (t, many)) in row.iter().enumerate() {
                    let b = Rect::from_min_size(q.min + vec2(i as f32 * (w + 7.0), 0.0), vec2(w, 39.0));
                    let p = ui.painter().clone();
                    p.rect_filled(b, 12.0, look.card.gamma_multiply(if t.have { 0.95 } else { 0.55 }));
                    let c = pos2(b.left() + 20.0, b.center().y);
                    match &t.picture {
                        Some(pic) => picture(&p, &images.picture(ui.ctx(), &format!("objet {}", t.name), pic), Rect::from_center_size(c, Vec2::splat(28.0))),
                        None => { p.text(c, Align2::CENTER_CENTER, if t.note == "caché" { icon::SEARCH } else { icon::BAG }, icons(16.0), if t.note == "caché" { HIDE } else { LOOT }); }
                    }
                    let ink = if t.have { look.dim } else { look.text };
                    let count = if *many > 1 { 30.0 } else { 0.0 };
                    let room = w - 40.0 - count - if t.have { 26.0 } else { 6.0 };
                    if t.note.is_empty() {
                        fit(&p, pos2(b.left() + 38.0, b.center().y), Align2::LEFT_CENTER, &nice(&t.name), bold(13.0), ink, room);
                    } else {
                        fit(&p, pos2(b.left() + 38.0, b.center().y - 7.0), Align2::LEFT_CENTER, &nice(&t.name), bold(13.0), ink, room);
                        fit(&p, pos2(b.left() + 38.0, b.center().y + 9.0), Align2::LEFT_CENTER, &t.note, body(11.0), look.dim, room);
                    }
                    if *many > 1 {
                        label(&p, pos2(b.right() - if t.have { 28.0 } else { 10.0 }, b.center().y), Align2::RIGHT_CENTER, &format!("×{many}"), bold(13.0), look.accent, count);
                    }
                    if t.have {
                        p.text(pos2(b.right() - 15.0, b.center().y), Align2::CENTER_CENTER, icon::CHECK, icons(14.0), GOOD);
                    }
                }
            }
            ui.add_space(4.0);
        }
    }

    /// Où mène une valeur touchée dans l'onglet Jeu.
    pub(super) fn leads(s: &Status, f: &companion::Fact) -> Option<(Tab, Option<&'static str>)> {
        let shelf = |i: Icon, name: &str| s.stock.iter().find(|x| x.title == name).or_else(|| s.stock.iter().find(|x| x.icon == i)).map(|x| x.title);
        match f.icon {
            Icon::Book if !s.dex.is_empty() => Some((Tab::Dex, None)),
            Icon::Place => s.map.as_ref().map(|_| (Tab::Map, None)),
            Icon::Time => Some((Tab::Moments, None)),
            Icon::Badge | Icon::Star | Icon::Key => shelf(f.icon, f.label).map(|x| (Tab::Bag, Some(x))),
            _ if carried(f.icon) && !s.stock.is_empty() => Some((Tab::Bag, shelf(f.icon, f.label))),
            // Vies, énergie, points : ce qu'on peut y changer est dans les codes.
            Icon::Life | Icon::Energy | Icon::Heart if s.team.is_empty() => Some((Tab::Actions, None)),
            _ => None,
        }
    }
    /// Rend une valeur touchable, si elle mène quelque part.
    pub(super) fn lead(&mut self, ui: &Ui, b: Rect, look: &Look, s: &Status, f: &companion::Fact) {
        let Some(to) = Self::leads(s, f) else { return };
        let resp = ui.interact(b, ui.scope_id().with(("mène", f.label)), Sense::click());
        if resp.is_pointer_button_down_on() {
            ui.painter().rect_filled(b, 14.0, look.raised);
        }
        if resp.clicked() {
            self.follow_fact(to);
        }
    }
    pub(super) fn follow_fact(&mut self, to: (Tab, Option<&'static str>)) {
        self.tab = to.0;
        match to.0 {
            Tab::Bag => (self.shelf, self.thing) = (to.1, None),
            Tab::Actions => self.act = Act::Cheats,
            Tab::Dex => self.sheet = None,
            _ => {}
        }
    }

    /// Attaques, vraies statistiques et secrets d'un membre de l'équipe.
    pub(super) fn member(&mut self, ui: &mut Ui, r: Rect, v: &View, m: &Monster) {
        let look = v.look;
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r).id_salt("fiche équipe"));
        let ui = &mut child;
        if m.secret.is_some() {
            let list = [("Attaques", Sheet::Moves), ("Statistiques", Sheet::Stats), ("Détails", Sheet::More)];
            if let Some(i) = chips(ui, &look, "fiche", &list.map(|(n, t)| (n, t == self.page))) {
                self.page = list[i].1;
            }
        }
        scroll().id_salt(("fiche équipe", self.page as u8)).show(ui, |ui| match (&m.secret, self.page) {
            (Some(s), Sheet::Stats) => stats(ui, &look, s, m.level),
            (Some(s), Sheet::More) => {
                lines(ui, &look, &s.lines);
                weak(ui, &look, &m.weak);
            }
            _ => {
                m.moves.iter().for_each(|a| told(ui, &look, a));
                if let Some((l, name)) = m.secret.as_ref().and_then(|s| s.next.as_ref()) {
                    note(ui, &look, &format!("Prochaine attaque : {name}, au niveau {l}."));
                }
            }
        });
    }

    /// En combat : ce que font les attaques, et ce qu'on sait de l'adversaire.
    pub(super) fn briefing(&mut self, ui: &mut Ui, v: &View, b: &companion::Battle) {
        let look = v.look;
        scroll().id_salt("infos combat").show(ui, |ui| {
            head(ui, &look, "Vos attaques");
            b.mine.moves.iter().for_each(|a| told(ui, &look, a));
            head(ui, &look, &format!("Face à {}", nice(&b.enemy.name)));
            if let Some(c) = b.catch {
                note(ui, &look, &format!("Une Poké Ball simple a {c} % de chances de le capturer maintenant. Moins il a de PV, plus c'est facile ; endormi ou paralysé aussi."));
            }
            weak(ui, &look, &b.enemy.weak);
            if v.now.bool("second.hints") {
                head(ui, &look, "Ses attaques");
                b.enemy.moves.iter().for_each(|a| told(ui, &look, a));
            }
        });
    }

    /// Dans la fiche du Pokédex : ceux que le joueur possède, avec leurs vraies valeurs.
    pub(super) fn mine(&mut self, ui: &mut Ui, look: &Look, s: &Status, name: &str, stored: &[Stored]) {
        let team: Vec<(usize, &Monster, &Arc<Secret>)> = s.team.iter().enumerate().filter(|(_, m)| m.species == name).filter_map(|(i, m)| Some((i, m, m.secret.as_ref()?))).collect();
        if team.is_empty() && stored.is_empty() {
            return;
        }
        head(ui, look, if team.len() + stored.len() > 1 { "Les vôtres" } else { "Le vôtre" });
        let all = team.iter().map(|(_, m, s)| ("Équipe", nice(&m.name), m.level, *s, m.moves.iter().map(|a| nice(&a.name)).collect::<Vec<_>>()))
            .chain(stored.iter().map(|b| (b.place.as_str(), b.name.clone(), b.level, &b.secret, b.moves.clone())));
        for (i, (place, name, level, secret, moves)) in all.enumerate() {
            let open = self.own == Some(i);
            let (q, _) = ui.allocate_exact_size(vec2(ui.available_width(), 52.0), Sense::hover());
            let b = Rect::from_min_size(q.min, vec2(q.width(), 48.0));
            let resp = ui.interact(b, ui.scope_id().with(("le mien", i)), Sense::click());
            let p = ui.painter();
            p.rect_filled(b, 14.0, if resp.is_pointer_button_down_on() { look.raised } else { mix(look.card, look.accent, if open { 0.3 } else { 0.14 }) });
            label(p, pos2(b.left() + 14.0, b.center().y - 9.0), Align2::LEFT_CENTER, &format!("{name}  ·  N. {level}"), bold(14.5), look.text, b.width() - 170.0);
            label(p, pos2(b.left() + 14.0, b.center().y + 10.0), Align2::LEFT_CENTER, place, body(12.0), look.dim, b.width() - 170.0);
            label(p, b.right_center() - vec2(14.0, 0.0), Align2::RIGHT_CENTER, &format!("Potentiel {} %", secret.potential), bold(13.5), look.accent, 140.0);
            if resp.clicked() {
                self.own = if open { None } else { Some(i) };
            }
            if open {
                stats(ui, look, secret, level);
                lines(ui, look, &secret.lines);
                note(ui, look, &format!("Attaques : {}", moves.join(", ")));
            }
        }
    }
}

/// Une trouvaille dans une liste.
fn line(ui: &mut Ui, look: &Look, images: &mut Images, s: &Spot, i: usize) -> bool {
    let (ico, kind, ink) = mark(s.kind);
    let (q, _) = ui.allocate_exact_size(vec2(ui.available_width(), 50.0), Sense::hover());
    let b = Rect::from_min_size(q.min, vec2(q.width(), 46.0));
    let resp = ui.interact(b, ui.scope_id().with(("trouvaille", i)), Sense::click());
    let p = ui.painter().clone();
    p.rect_filled(b, 13.0, if resp.is_pointer_button_down_on() { look.raised } else { look.card.gamma_multiply(if s.done { 0.5 } else { 1.0 }) });
    let c = pos2(b.left() + 25.0, b.center().y);
    match &s.picture {
        Some(pic) => picture(&p, &images.picture(ui.ctx(), &format!("objet {}", s.name), pic), Rect::from_center_size(c, Vec2::splat(34.0))),
        None => { p.text(c, Align2::CENTER_CENTER, ico, icons(19.0), if s.done { look.dim } else { ink }); }
    }
    let under = if s.note.is_empty() { kind } else { &s.note };
    label(&p, pos2(b.left() + 50.0, b.center().y - 9.0), Align2::LEFT_CENTER, &nice(&s.name), bold(14.0), if s.done { look.dim } else { look.text }, b.width() - 90.0);
    label(&p, pos2(b.left() + 50.0, b.center().y + 10.0), Align2::LEFT_CENTER, under, body(12.0), look.dim, b.width() - 90.0);
    p.text(pos2(b.right() - 20.0, b.center().y), Align2::CENTER_CENTER, if s.done { icon::CHECK } else { icon::RIGHT }, icons(15.0), if s.done { GOOD } else { look.dim });
    resp.clicked()
}

/// Attaque et ce qu'elle fait.
fn told(ui: &mut Ui, look: &Look, a: &Move) {
    let g = ui.painter().say(a.about.clone(), body(13.5), look.text, ui.available_width() - 28.0);
    let more = if a.about.is_empty() { 0.0 } else { g.size().y + 14.0 };
    let (q, _) = ui.allocate_exact_size(vec2(ui.available_width(), 58.0 + more), Sense::hover());
    let q = Rect::from_min_max(q.min, q.max - vec2(0.0, 7.0));
    ui.painter().rect_filled(q, 16.0, mix(look.card, rgb(a.kind.color), 0.16));
    attack(ui, Rect::from_min_size(q.min, vec2(q.width(), 51.0)), look, a, true, false);
    if more > 0.0 {
        ui.painter().galley(q.min + vec2(14.0, 57.0), g, look.text);
    }
}

fn lines(ui: &mut Ui, look: &Look, list: &[(&'static str, String)]) {
    for (name, value) in list {
        let g = ui.painter().say(value.clone(), bold(13.5), look.text, ui.available_width() - 154.0);
        let h = (g.size().y + 14.0).max(34.0);
        let (q, _) = ui.allocate_exact_size(vec2(ui.available_width(), h + 4.0), Sense::hover());
        let b = Rect::from_min_size(q.min, vec2(q.width(), h));
        let p = ui.painter();
        p.rect_filled(b, 11.0, look.card);
        label(p, pos2(b.left() + 12.0, b.center().y), Align2::LEFT_CENTER, name, body(13.0), look.dim, 126.0);
        p.galley(pos2(b.left() + 142.0, b.center().y - g.size().y / 2.0), g, look.text);
    }
}

pub fn species_lines(ui: &mut Ui, look: &Look, list: &[(&'static str, String)]) {
    lines(ui, look, list);
}

fn weak(ui: &mut Ui, look: &Look, list: &[(Type, u8)]) {
    if list.is_empty() {
        return;
    }
    head(ui, look, "Craint");
    let (mut row, mut at) = (Rect::NOTHING, f32::MAX);
    for (t, k) in list {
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

/// Vraies statistiques, et ce qui les compose.
fn stats(ui: &mut Ui, look: &Look, s: &Secret, level: u8) {
    let (q, _) = ui.allocate_exact_size(vec2(ui.available_width(), 50.0), Sense::hover());
    let p = ui.painter();
    let half = (q.width() - 8.0) / 2.0;
    let ink = match s.potential { 80.. => GOOD, 50.. => look.accent, _ => WARN };
    let boxes = [("Potentiel (IV)".to_string(), format!("{} %", s.potential), s.potential as f32 / 100.0, ink),
        match s.exp { Some((a, b)) => (format!("Vers le niveau {}", level as u32 + 1), format!("encore {}", spaced(b.saturating_sub(a) as u64)), a as f32 / b.max(1) as f32, look.accent), None => ("Expérience".into(), "au maximum".into(), 1.0, GOOD) }];
    for (i, (name, value, part, ink)) in boxes.into_iter().enumerate() {
        let b = Rect::from_min_size(q.min + vec2(i as f32 * (half + 8.0), 0.0), vec2(half, 46.0));
        p.rect_filled(b, 13.0, look.card);
        fit(p, pos2(b.left() + 12.0, b.top() + 15.0), Align2::LEFT_CENTER, &name, body(12.5), look.dim, half * 0.5);
        fit(p, pos2(b.right() - 12.0, b.top() + 15.0), Align2::RIGHT_CENTER, &value, bold(14.0), look.text, half * 0.45);
        bar(p, Rect::from_min_max(pos2(b.left() + 12.0, b.bottom() - 14.0), pos2(b.right() - 12.0, b.bottom() - 8.0)), part, look.raised, ink);
    }
    // Colonnes : nom, valeur, puis espèce, IV, EV.
    let col = |q: Rect, k: f32| q.left() + 84.0 + (q.width() - 96.0) * k;
    let (q, _) = ui.allocate_exact_size(vec2(ui.available_width(), 20.0), Sense::hover());
    for (k, t) in [(0.16, "Réelle"), (0.42, "Espèce"), (0.70, "IV"), (1.0, "EV")] {
        label(ui.painter(), pos2(col(q, k), q.center().y), Align2::RIGHT_CENTER, t, bold(12.0), look.dim, 70.0);
    }
    for x in &s.stats {
        let (q, _) = ui.allocate_exact_size(vec2(ui.available_width(), 33.0), Sense::hover());
        let b = Rect::from_min_size(q.min, vec2(q.width(), 30.0));
        let p = ui.painter();
        p.rect_filled(b, 10.0, look.card);
        let y = b.center().y;
        let (arrow, tint) = match x.lean { 1 => (" +", GOOD), -1 => (" −", BAD), _ => ("", look.text) };
        label(p, pos2(b.left() + 12.0, y), Align2::LEFT_CENTER, &format!("{}{arrow}", x.name), body(13.0), if x.lean == 0 { look.dim } else { tint }, 84.0);
        label(p, pos2(col(b, 0.16), y), Align2::RIGHT_CENTER, &x.value.to_string(), bold(16.0), look.text, 50.0);
        label(p, pos2(col(b, 0.42), y), Align2::RIGHT_CENTER, &x.base.to_string(), body(13.0), look.dim, 50.0);
        let good = if x.iv == x.iv_max { GOOD } else if x.iv as f32 >= x.iv_max as f32 * 0.8 { look.accent } else { look.text };
        label(p, pos2(col(b, 0.70), y), Align2::RIGHT_CENTER, &format!("{} / {}", x.iv, x.iv_max), bold(13.0), good, 70.0);
        label(p, pos2(col(b, 1.0), y), Align2::RIGHT_CENTER, &format!("{} / {}", spaced(x.ev as u64), spaced(x.ev_max as u64)), body(13.0), if x.ev > 0 { look.text } else { look.dim }, 120.0);
    }
    note(ui, look, "Espèce : la même pour tous. IV : reçus à la naissance, ils ne changent jamais. EV : gagnés en combattant. Avec + ou −, la nature change la statistique de 10 %.");
}
