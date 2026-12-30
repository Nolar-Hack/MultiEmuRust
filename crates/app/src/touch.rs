//! Commandes affichées sur l'écran tactile, pour jouer sans manette.

use egui::{Align2, Color32, FontId, Pos2, Stroke, Vec2, pos2, vec2};
use emu_core::{Button, Pad, Settings};
use std::collections::HashMap;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Spot { Cross, Key(Button), Menu }

#[derive(Default)]
pub struct Touch {
    /// Doigts posés : la commande touchée au départ, et la position actuelle.
    fingers: HashMap<u64, (Option<Spot>, Pos2)>,
    /// Vrai si la dernière action venait de l'écran, et non d'une manette.
    pub last: bool,
    /// Il y a de vrais boutons : en automatique, rien ne se dessine sur le jeu.
    pub padded: bool,
}

struct Place { spot: Spot, at: Pos2, radius: f32, label: &'static str }

/// Place des commandes, en pixels, selon les boutons qu'a la console.
fn places(size: Vec2, buttons: &[Button], s: &Settings) -> Vec<Place> {
    // Quatre gâchettes : la manette de la PlayStation, avec ses formes.
    let four = buttons.contains(&Button::L2) && buttons.contains(&Button::Select);
    // Quatre gâchettes sans Select : celle de la Nintendo 64, et ses boutons C.
    let sixty = buttons.contains(&Button::L2) && !four;
    let u = size.x.min(size.y) * 0.085 * s.int("touch.size") as f32 / 100.0;
    let has = |b| buttons.contains(&b);
    let low = size.y - 3.2 * u;
    let mut v = vec![
        Place { spot: Spot::Cross, at: pos2(3.0 * u, low), radius: 2.4 * u, label: "" },
        Place { spot: Spot::Menu, at: pos2(size.x / 2.0, 0.9 * u), radius: 0.7 * u, label: "Menu" },
    ];
    let right = pos2(size.x - 3.0 * u, low);
    let mut key = |b: Button, d: Vec2, label| {
        if has(b) {
            v.push(Place { spot: Spot::Key(b), at: right + d * u, radius: 0.95 * u, label });
        }
    };
    if four {
        key(Button::A, vec2(1.6, 0.0), "○");
        key(Button::B, vec2(0.0, 1.6), "✕");
        key(Button::X, vec2(0.0, -1.6), "△");
        key(Button::Y, vec2(-1.6, 0.0), "□");
    } else if sixty {
        key(Button::A, vec2(-0.3, 1.5), "A");
        key(Button::B, vec2(-1.7, 0.0), "B");
        for (b, x, y, label) in [(Button::X, 1.0, 0.1, "C▼"), (Button::Y, 0.0, -1.0, "C◀"), (Button::R2, 2.0, -1.0, "C▶"), (Button::R3, 1.0, -2.1, "C▲")] {
            v.push(Place { spot: Spot::Key(b), at: right + vec2(x, y) * u, radius: 0.68 * u, label });
        }
    } else if has(Button::X) || has(Button::Y) {
        key(Button::A, vec2(1.6, 0.0), "A");
        key(Button::B, vec2(0.0, 1.6), "B");
        key(Button::X, vec2(0.0, -1.6), "X");
        key(Button::Y, vec2(-1.6, 0.0), "Y");
    } else {
        key(Button::A, vec2(1.2, -0.5), "A");
        key(Button::B, vec2(-1.2, 0.5), "B");
    }
    let (l, r) = if four { ("L1", "R1") } else { ("L", "R") };
    for (b, x, label) in [(Button::L, 1.8 * u, l), (Button::R, size.x - 1.8 * u, r), (Button::L2, 4.2 * u, if sixty { "Z" } else { "L2" }), (Button::R2, size.x - 4.2 * u, "R2")] {
        if has(b) && !(sixty && b == Button::R2) {
            v.push(Place { spot: Spot::Key(b), at: pos2(x, 1.4 * u), radius: 0.95 * u, label });
        }
    }
    // Écran étroit : entre les pouces il n'y a plus la place, on monte au-dessus.
    let y = size.y - if size.x > 15.0 * u { 0.9 } else { 7.0 } * u;
    for (b, x, label) in [(Button::Select, -1.3, "Select"), (Button::Start, 1.3, "Start")] {
        if has(b) {
            v.push(Place { spot: Spot::Key(b), at: pos2(size.x / 2.0 + x * u, y), radius: 0.75 * u, label });
        }
    }
    v
}

impl Touch {
    pub fn visible(&self, s: &Settings) -> bool {
        match s.text("touch.controls") {
            "on" => true,
            "off" => false,
            _ => self.last && !self.padded,
        }
    }

    /// Un doigt se pose. Rend la commande touchée, s'il y en a une.
    pub fn down(&mut self, id: u64, at: (f64, f64), size: Vec2, buttons: &[Button], s: &Settings) -> Option<Spot> {
        let at = pos2(at.0 as f32, at.1 as f32);
        let shown = self.visible(s);
        self.last = true;
        let spot = places(size, buttons, s).into_iter()
            // Un peu de marge autour : on ne regarde pas ses doigts en jouant.
            .filter(|p| shown && p.at.distance(at) < p.radius * 1.3)
            .min_by(|a, b| (a.at.distance(at) / a.radius).total_cmp(&(b.at.distance(at) / b.radius)))
            .map(|p| p.spot);
        self.fingers.insert(id, (spot, at));
        spot
    }

    pub fn moved(&mut self, id: u64, at: (f64, f64), size: Vec2, buttons: &[Button], s: &Settings) {
        let at = pos2(at.0 as f32, at.1 as f32);
        if let Some(f) = self.fingers.get_mut(&id) {
            f.1 = at;
            // Le pouce peut glisser d'un bouton à l'autre ; la croix, elle, garde son doigt.
            if let Some(Spot::Key(_)) = f.0
                && let Some(p) = places(size, buttons, s).into_iter().find(|p| matches!(p.spot, Spot::Key(_)) && p.at.distance(at) < p.radius)
            {
                f.0 = Some(p.spot);
            }
        }
    }

    pub fn up(&mut self, id: u64) {
        self.fingers.remove(&id);
    }
    pub fn clear(&mut self) {
        self.fingers.clear();
    }

    pub fn press(&self, pad: &mut Pad, size: Vec2, buttons: &[Button], s: &Settings) {
        let cross = places(size, buttons, s).into_iter().find(|p| p.spot == Spot::Cross);
        for (spot, at) in self.fingers.values() {
            match spot {
                Some(Spot::Key(b)) => pad.set(*b, true),
                Some(Spot::Cross) => {
                    let Some(c) = &cross else { continue };
                    let d = (*at - c.at) / c.radius;
                    if d.length() < 0.2 {
                        continue;
                    }
                    // Huit directions : chaque axe compte au-delà de 22,5°.
                    let d = d.normalized();
                    let edge = std::f32::consts::FRAC_PI_8.sin();
                    for (b, on) in [(Button::Left, d.x < -edge), (Button::Right, d.x > edge), (Button::Up, d.y < -edge), (Button::Down, d.y > edge)] {
                        if on {
                            pad.set(b, true);
                        }
                    }
                }
                _ => {}
            }
        }
    }

    pub fn draw(&self, ctx: &egui::Context, size: Vec2, buttons: &[Button], s: &Settings, pad: &Pad) {
        let k = ctx.pixels_per_point();
        let alpha = |v: f32| (s.int("touch.opacity") as f32 / 100.0 * v * 255.0) as u8;
        let paint = ctx.layer_painter(egui::LayerId::new(egui::Order::Background, egui::Id::unique("touch")));
        let light = |v| Color32::from_white_alpha(alpha(v));
        for p in places(size, buttons, s) {
            let (at, r) = (pos2(p.at.x / k, p.at.y / k), p.radius / k);
            let edge = Stroke::new(1.5, light(0.8));
            if p.spot == Spot::Cross {
                paint.circle(at, r, Color32::from_black_alpha(alpha(0.4)), edge);
                for (b, d) in [(Button::Up, vec2(0.0, -1.0)), (Button::Down, vec2(0.0, 1.0)), (Button::Left, vec2(-1.0, 0.0)), (Button::Right, vec2(1.0, 0.0))] {
                    let side = vec2(-d.y, d.x) * r * 0.22;
                    let (tip, base) = (at + d * r * 0.8, at + d * r * 0.45);
                    let fill = light(if pad.pressed(b) { 1.0 } else { 0.5 });
                    paint.add(egui::Shape::convex_polygon(vec![tip, base + side, base - side], fill, Stroke::NONE));
                }
                continue;
            }
            let on = matches!(p.spot, Spot::Key(b) if pad.pressed(b));
            paint.circle(at, r, if on { light(0.7) } else { Color32::from_black_alpha(alpha(0.4)) }, edge);
            let font = FontId::proportional(if p.label.len() > 3 { r * 0.55 } else { r * 0.9 });
            paint.text(at, Align2::CENTER_CENTER, p.label, font, light(1.0));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Une console à vrais boutons ne montre les autres que si on les demande.
    #[test]
    fn real_buttons_hide_the_drawn_ones() {
        let mut s = Settings(crate::options::OPTIONS.iter().map(|d| (d.key.to_string(), d.default())).collect());
        let mut t = Touch { last: true, ..Default::default() };
        assert!(t.visible(&s));
        t.padded = true;
        assert!(!t.visible(&s));
        s.0.insert("touch.controls".into(), emu_core::Value::Text("on".into()));
        assert!(t.visible(&s));
    }

    #[test]
    fn thumbs_press_what_they_touch() {
        let mut s = Settings(crate::options::OPTIONS.iter().map(|d| (d.key.to_string(), d.default())).collect());
        s.0.insert("touch.controls".into(), emu_core::Value::Text("on".into()));
        let buttons = [Button::Up, Button::Down, Button::Left, Button::Right, Button::A, Button::B, Button::Start, Button::Select];
        let sixty = [Button::Up, Button::Down, Button::Left, Button::Right, Button::A, Button::B, Button::L, Button::R, Button::Start, Button::X, Button::Y, Button::L2, Button::R2, Button::R3];
        assert_eq!(places(vec2(1920.0, 1080.0), &sixty, &s).len(), 12);
        for (buttons, size) in [(&buttons[..], vec2(1920.0, 1080.0)), (&sixty, vec2(1920.0, 1080.0)), (&sixty, vec2(1080.0, 2400.0))] {
            for (i, p) in places(size, buttons, &s).iter().enumerate() {
                for q in &places(size, buttons, &s)[i + 1..] { assert!(p.at.distance(q.at) > p.radius + q.radius, "{:?} et {:?} se touchent", p.spot, q.spot) }
            }
        }
        // En paysage, en portrait, et sur le second écran d'une console portable.
        for size in [vec2(1920.0, 1080.0), vec2(1080.0, 2400.0), vec2(768.0, 1024.0)] {
            let all = places(size, &buttons, &s);
            for (i, p) in all.iter().enumerate() {
                assert!(p.at.x - p.radius >= 0.0 && p.at.x + p.radius <= size.x && p.at.y + p.radius <= size.y, "{:?} sort de l'écran", p.spot);
                for q in &all[i + 1..] {
                    assert!(p.at.distance(q.at) > p.radius + q.radius, "{:?} et {:?} se touchent", p.spot, q.spot);
                }
                let mut t = Touch::default();
                assert_eq!(t.down(1, (p.at.x as f64, p.at.y as f64), size, &buttons, &s), Some(p.spot));
            }
            let c = &all[0];
            let mut t = Touch::default();
            t.down(1, (c.at.x as f64, c.at.y as f64), size, &buttons, &s);
            // Le pouce sort de la croix en diagonale : elle continue de répondre.
            t.moved(1, ((c.at.x + c.radius * 1.5) as f64, (c.at.y - c.radius * 1.5) as f64), size, &buttons, &s);
            let mut pad = Pad::default();
            t.press(&mut pad, size, &buttons, &s);
            assert!(pad.pressed(Button::Up) && pad.pressed(Button::Right) && !pad.pressed(Button::Down) && !pad.pressed(Button::Left));
            t.up(1);
            let mut pad = Pad::default();
            t.press(&mut pad, size, &buttons, &s);
            assert!(!pad.pressed(Button::Up));
        }
    }
}
