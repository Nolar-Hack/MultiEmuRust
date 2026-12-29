//! Écran d'accueil, quand aucun jeu ne tourne : la dernière partie en grand,
//! les précédentes dessous, puis ce qu'on peut faire d'autre.

use super::{Action, BrowseFor, Images, Look, Tile, WARN, ago, bold, body, icon, icons, label, mix, picture, picture_rounded, span, tile, title};
use super::menu::{Key, cover};
use crate::recents::Recent;
use egui::{Align2, Color32, CornerRadius, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

/// Où mène un bouton du bas.
#[derive(Clone, Copy, PartialEq)]
pub enum Go { Settings, Cocoon }

#[derive(Default)]
pub struct Start {
    /// Jeu choisi, puis bouton du bas s'il a la main.
    pub card: usize,
    foot: Option<usize>,
    /// Effacer demande un second appui.
    armed: bool,
    follow: bool,
}

const FEET: [(&str, &str); 4] = [(icon::FOLDER, "Ouvrir un jeu"), (icon::GEAR, "Réglages"), (icon::PAD, "Cocoon"), (icon::QUIT, "Quitter")];

impl Start {
    pub fn show(&mut self, ui: &mut Ui, list: &[Recent], look: &Look, key: Option<Key>, images: &mut Images, out: &mut Vec<Action>) -> Option<Go> {
        let all = ui.ctx().content_rect();
        let mut go = None;
        self.card = self.card.min(list.len().saturating_sub(1));
        if list.is_empty() && self.foot.is_none() {
            self.foot = Some(0);
        }
        let (mut play, mut fresh, mut pushed) = (false, false, None);
        if let Some(k) = key {
            let armed = std::mem::take(&mut self.armed);
            self.follow = true;
            match (k, self.foot) {
                (Key::Down, None) => self.foot = Some(0),
                (Key::Up, Some(_)) if !list.is_empty() => self.foot = None,
                (Key::Left, None) => self.card = self.card.saturating_sub(1),
                (Key::Right, None) => self.card = (self.card + 1).min(list.len() - 1),
                (Key::Left, Some(i)) => self.foot = Some(i.saturating_sub(1)),
                (Key::Right, Some(i)) => self.foot = Some((i + 1).min(FEET.len() - 1)),
                (Key::Ok, None) => play = true,
                (Key::Ok, Some(i)) => pushed = Some(i),
                (Key::Alt, None) => fresh = true,
                (Key::Reset, None) if armed => out.push(Action::Recent(self.card, false)),
                (Key::Reset, None) => self.armed = true,
                (Key::Prev | Key::Next, _) => go = Some(Go::Settings),
                _ => {}
            }
        }

        let now = list.get(self.card);
        let p = ui.painter().clone();
        p.rect_filled(all, 0.0, mix(look.panel, Color32::BLACK, 0.25));
        // La dernière image, très floue, donne sa couleur à tout l'écran.
        if let Some(r) = now && let Some(img) = &r.picture {
            let t = images.get(ui.ctx(), &format!("fond {}", r.path.display()), std::sync::Arc::as_ptr(img) as u64, false, || (12, 8, tiny(img, 12, 8)));
            picture(&p, &t, all);
            p.rect_filled(all, 0.0, look.panel.gamma_multiply(0.62));
        }

        let tall = all.height() > all.width();
        let pad = if all.width() < 500.0 { 16.0 } else { 30.0 };
        let area = all.shrink2(vec2(pad, 22.0));
        p.text(area.min + vec2(0.0, 14.0), Align2::LEFT_CENTER, icon::PAD, icons(26.0), look.accent);
        p.text(area.min + vec2(36.0, 14.0), Align2::LEFT_CENTER, "MultiRust", title(23.0), look.text);

        // De bas en haut : boutons, cartes, partie en grand.
        let foot = Rect::from_min_max(pos2(area.left(), area.bottom() - 74.0), pos2(area.right(), area.bottom() - 22.0));
        let gap = 10.0;
        let w = (foot.width() - gap * 3.0) / 4.0;
        for (i, (ico, text)) in FEET.into_iter().enumerate() {
            let b = Rect::from_min_size(foot.min + vec2(i as f32 * (w + gap), 0.0), vec2(w, foot.height()));
            // Sur un écran étroit, l'icône passe au-dessus du texte.
            if tile(ui, b, look, Tile { icon: ico, text, on: self.foot == Some(i), enabled: true, hold: false }).clicked() {
                pushed = Some(i);
            }
        }
        let hint = match (self.foot, self.armed) {
            (_, true) => "X : appuyer encore pour retirer ce jeu de la liste",
            (Some(_), _) => "A : choisir",
            _ => "A : jouer      Y : depuis le début      X : retirer      L1 R1 : réglages",
        };
        label(&p, pos2(area.left() + 2.0, area.bottom() - 4.0), Align2::LEFT_CENTER, hint, body(12.5), if self.armed { WARN } else { look.dim }, area.width());

        let Some(r) = now else {
            let c = pos2(area.center().x, (area.top() + foot.top()) / 2.0);
            p.text(c - vec2(0.0, 62.0), Align2::CENTER_CENTER, icon::PAD, icons(84.0), look.accent);
            p.text(c + vec2(0.0, 14.0), Align2::CENTER_CENTER, "Prêt à jouer", title(36.0), look.text);
            let names: Vec<_> = crate::game::systems().map(|s| s.info.name).collect();
            let g = p.layout(format!("Ouvrez un jeu ici, ou lancez-le depuis Cocoon.\n{}", names.join("  ·  ")), body(14.5), look.dim, area.width() - 40.0);
            p.galley(pos2(c.x - g.size().x / 2.0, c.y + 44.0), g, look.dim);
            return self.push(pushed, go, out);
        };

        let card = ((foot.top() - area.top()) * 0.26).clamp(84.0, 150.0);
        let row = Rect::from_min_max(pos2(area.left(), foot.top() - 16.0 - card), pos2(area.right(), foot.top() - 16.0));
        let hero = Rect::from_min_max(pos2(area.left(), area.top() + 44.0), pos2(area.right(), row.top() - 18.0));

        // Partie en grand : image d'un côté, texte et boutons de l'autre.
        let (shot, side) = if tall {
            let h = (hero.height() - 170.0).max(80.0);
            (Rect::from_min_size(hero.min, vec2(hero.width(), h)), Rect::from_min_max(pos2(hero.left(), hero.top() + h + 14.0), hero.max))
        } else {
            let w = (hero.height() * 1.4).min(hero.width() * 0.52);
            (Rect::from_min_max(pos2(hero.right() - w, hero.top()), hero.max), Rect::from_min_max(hero.min, pos2(hero.right() - w - 26.0, hero.bottom())))
        };
        p.rect_filled(shot.translate(vec2(0.0, 5.0)), 20.0, Color32::from_black_alpha(90));
        p.rect_filled(shot, 20.0, look.card);
        match &r.picture {
            Some(img) => {
                let t = images.picture(ui.ctx(), &format!("jeu {}", r.path.display()), img);
                picture_rounded(&p, &t, shot, cover(t.resolution_vec2(), shot.size()), 20);
            }
            None => { p.text(shot.center(), Align2::CENTER_CENTER, icon::PAD, icons(64.0), look.raised); }
        }
        if ui.interact(shot, egui::Id::unique("grande image"), Sense::click()).clicked() {
            play = true;
        }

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
        let mut facts = vec![];
        if r.played >= 60 { facts.push(format!("{} de jeu", span(r.played))) }
        if let Some(a) = r.age { facts.push(ago(a)) }
        if r.moments > 0 { facts.push(format!("{} moment{}", r.moments, if r.moments > 1 { "s" } else { "" })) }
        label(&p, pos2(side.left(), y), Align2::LEFT_TOP, &facts.join("  ·  "), body(14.5), look.dim, side.width());

        let bw = (side.width().min(420.0) - 10.0) / 2.0;
        let at = pos2(side.left(), side.bottom() - 56.0);
        let main = Rect::from_min_size(at, vec2(if r.resumes { bw } else { side.width().min(260.0) }, 54.0));
        play |= tile(ui, main, look, Tile { icon: icon::PLAY, text: if r.resumes { "Reprendre" } else { "Jouer" }, on: true, enabled: true, hold: false }).clicked();
        if self.foot.is_none() {
            ui.painter().rect_stroke(main.expand(3.0), 17.0, Stroke::new(2.0, look.text), StrokeKind::Outside);
        }
        if r.resumes {
            fresh |= tile(ui, Rect::from_min_size(at + vec2(bw + 10.0, 0.0), vec2(bw, 54.0)), look, Tile { icon: icon::RESET, text: "Depuis le début", on: false, enabled: true, hold: false }).clicked();
        }

        // Les autres jeux, qui défilent.
        let cw = card * 1.32;
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(row.expand2(vec2(0.0, 5.0))).id_salt("derniers jeux"));
        let follow = std::mem::take(&mut self.follow);
        egui::ScrollArea::horizontal().id_salt("derniers jeux").auto_shrink([false; 2])
            .scroll_source(egui::scroll_area::ScrollSource { drag: egui::scroll_area::DragScroll::Always, ..Default::default() })
            .show(&mut child, |ui| {
                let (space, _) = ui.allocate_exact_size(vec2(list.len() as f32 * (cw + 12.0), row.height() + 8.0), Sense::hover());
                for (i, r) in list.iter().enumerate() {
                    let b = Rect::from_min_size(space.min + vec2(5.0 + i as f32 * (cw + 12.0), 5.0), vec2(cw, card));
                    let on = i == self.card;
                    if on && follow {
                        ui.scroll_to_rect(b.expand2(vec2(cw * 0.6, 0.0)), None);
                    }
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
                        None => { p.text(b.center() - vec2(0.0, 10.0), Align2::CENTER_CENTER, icon::PAD, icons(30.0), look.dim); }
                    }
                    let foot = Rect::from_min_max(pos2(b.left(), b.bottom() - 24.0), b.max);
                    p.rect_filled(foot, CornerRadius { sw: 14, se: 14, ..Default::default() }, look.panel.gamma_multiply(0.88));
                    label(p, foot.center(), Align2::CENTER_CENTER, &clean(&r.name), bold(12.0), if on { look.text } else { look.dim }, cw - 14.0);
                    if grow > 0.0 {
                        p.rect_stroke(b, 14.0, Stroke::new(3.0 * grow, look.accent), StrokeKind::Outside);
                    }
                    if resp.clicked() {
                        play |= on && self.foot.is_none();
                        (self.card, self.foot, self.armed) = (i, None, false);
                    }
                }
            });
        if play {
            out.push(Action::Recent(self.card, true));
        } else if fresh {
            out.push(Action::Fresh(self.card));
        }
        self.push(pushed, go, out)
    }

    fn push(&mut self, button: Option<usize>, go: Option<Go>, out: &mut Vec<Action>) -> Option<Go> {
        match button {
            Some(0) => out.push(Action::Browse(&[], BrowseFor::Game)),
            Some(1) => return Some(Go::Settings),
            Some(2) => return Some(Go::Cocoon),
            Some(_) => out.push(Action::Quit),
            None => {}
        }
        go
    }
}

/// Le nom sans les précisions de version : « Zelda (USA) (Rev 1) » devient « Zelda ».
fn clean(name: &str) -> String {
    let t = name.split([' ', '_']).take_while(|w| !w.starts_with(['(', '['])).collect::<Vec<_>>().join(" ");
    if t.is_empty() { name.into() } else { t }
}

/// Moyenne de l'image sur quelques points : agrandie, elle devient un flou.
fn tiny(p: &companion::Picture, w: usize, h: usize) -> Vec<u8> {
    let mut out = vec![];
    for y in 0..h {
        for x in 0..w {
            let (mut sum, mut n) = ([0u32; 3], 0);
            for j in (y * p.height / h..((y + 1) * p.height / h)).step_by(2) {
                for i in (x * p.width / w..((x + 1) * p.width / w)).step_by(2) {
                    let o = (j * p.width + i) * 4;
                    (0..3).for_each(|c| sum[c] += p.rgba[o + c] as u32);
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
    out
}
