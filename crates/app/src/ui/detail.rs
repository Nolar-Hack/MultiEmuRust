//! Écran du bas pendant qu'on est dans les réglages : jamais les mêmes
//! commandes qu'en haut, mais ce qu'il faut savoir de la ligne choisie, et le
//! jeu tel qu'il sera.

use super::menu::{Focus, Page, View, cover, readable};
use super::{Action, Images, Look, ago, body, bold, dash::{chips, head, scroll}, fit, icon, icons, label, picture_rounded, plan, span, title};
use crate::config::Scope;
use egui::{Align2, Color32, Rect, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};
use emu_core::{Kind, SettingDef, Settings, Value};

const PAD: f32 = 16.0;

/// Place du jeu sur cet écran, en points.
pub fn hole(size: Vec2, aspect: f32) -> Rect {
    let w = (size.x - PAD * 2.0).min(size.y * 0.5 * aspect);
    Rect::from_min_size(pos2((size.x - w) / 2.0, PAD), vec2(w, w / aspect))
}

/// Une valeur comme elle est écrite dans le menu.
fn spell(d: &SettingDef, s: &Settings) -> String {
    match d.kind {
        Kind::Bool(_) => if s.bool(d.key) { "Oui" } else { "Non" }.into(),
        Kind::Int { .. } => s.int(d.key).to_string(),
        Kind::Float { .. } => format!("{:.2}", s.float(d.key)),
        Kind::Choice(l) => l.iter().find(|c| c.0 == s.text(d.key)).map_or("", |c| c.1).into(),
        Kind::Bind(_) => readable(s.text(d.key)),
        Kind::Color(_) => s.text(d.key).into(),
        Kind::Path(_) => match s.text(d.key).rsplit(['/', '\\']).next() { Some("") | None => "Aucun".into(), Some(n) => n.into() },
    }
}

pub fn show(ui: &mut Ui, f: &Focus, v: &View, last: Option<&std::sync::Arc<companion::Picture>>, images: &mut Images) -> Vec<Action> {
    let mut out = vec![];
    let look = v.look;
    let all = ui.ctx().content_rect();
    let blur = super::menu::blur(ui, v, images, last);
    super::backdrop(ui.painter(), all, v.hole, &look, blur.as_ref());
    if let Some(h) = v.hole {
        ui.painter().rect_stroke(h, super::ROUND, Stroke::new(2.0, look.raised), StrokeKind::Middle);
    }
    let area = Rect::from_min_max(pos2(all.left() + PAD, v.hole.map_or(all.top() + PAD, |h| h.bottom() + 12.0)), all.max - vec2(PAD, 8.0));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(area).id_salt("détail"));
    scroll().id_salt(("détail", &f.title)).show(&mut child, |ui| {
        ui.spacing_mut().item_spacing.y = 8.0;
        header(ui, f, v, &look);
        if !f.help.is_empty() {
            let g = ui.painter().layout(f.help.clone(), body(15.0), look.dim, ui.available_width());
            let (q, _) = ui.allocate_exact_size(vec2(ui.available_width(), g.size().y), Sense::hover());
            ui.painter().galley(q.min, g, look.dim);
        }
        match (f.def, f.slot) {
            (Some(d), _) => setting(ui, f, d, v, &look, &mut out),
            (_, Some(i)) => slot(ui, i, v, &look, images),
            _ if !f.inside.is_empty() => {
                let scope = f.title.starts_with("S'applique");
                if v.hole.is_none() || scope {
                    head(ui, &look, if scope { "Déjà changés à ce niveau" } else if f.page == Page::General { "Ce que vous avez changé" } else { "Ce qu'on y règle" });
                }
                let cards: Vec<_> = f.inside.iter().map(|d| (d.label.to_string(), spell(d, v.now), v.now.0.get(d.key).is_some_and(|x| *x != d.default()))).collect();
                row(ui, &look, &cards);
            }
            _ if f.page == Page::Game && v.game.is_some() => row(ui, &look, &[
                ("Temps de jeu".into(), span(v.played.unwrap_or(0)), false),
                ("Dernier état gardé".into(), v.slots.iter().flatten().map(|s| s.age()).min().map_or("Aucun".into(), ago), false),
                ("Codes de triche".into(), match v.cheats.map_or(0, |c| c.active()) { 0 => "Aucun".into(), 1 => "1 actif".into(), n => format!("{n} actifs") }, false),
            ]),
            _ => {}
        }
        if f.page == Page::Controls && f.inside.is_empty() && f.def.is_none_or(|d| matches!(d.kind, Kind::Bind(_))) {
            buttons(ui, v, &look);
        }
    });
    out
}

fn header(ui: &mut Ui, f: &Focus, v: &View, look: &Look) {
    let (q, _) = ui.allocate_exact_size(vec2(ui.available_width(), 48.0), Sense::hover());
    let p = ui.painter();
    p.circle_filled(pos2(q.left() + 22.0, q.center().y), 22.0, look.card);
    p.text(pos2(q.left() + 22.0, q.center().y), Align2::CENTER_CENTER, f.icon, icons(22.0), look.accent);
    let value = match f.def { Some(d) => spell(d, &v.cfg.view(f.scope)), None => f.value.clone() };
    let used = if value.is_empty() { 0.0 } else { label(p, q.right_center(), Align2::RIGHT_CENTER, &value, bold(19.0), look.accent, q.width() * 0.42) + 12.0 };
    let room = q.width() - 56.0 - used;
    if f.title.is_empty() || f.title == f.section {
        label(p, pos2(q.left() + 56.0, q.center().y), Align2::LEFT_CENTER, &f.section, title(23.0), look.text, room);
    } else {
        label(p, pos2(q.left() + 56.0, q.top() + 11.0), Align2::LEFT_CENTER, &f.section, bold(13.5), look.accent, room);
        label(p, pos2(q.left() + 56.0, q.top() + 33.0), Align2::LEFT_CENTER, &f.title, title(21.0), look.text, room);
    }
}

/// Tous les choix d'un coup, puis d'où vient la valeur.
fn setting(ui: &mut Ui, f: &Focus, d: &'static SettingDef, v: &View, look: &Look, out: &mut Vec<Action>) {
    let s = v.cfg.view(f.scope);
    match d.kind {
        Kind::Choice(list) => {
            if let Some(i) = chips(ui, look, d.key, &list.iter().map(|c| (c.1, c.0 == s.text(d.key))).collect::<Vec<_>>()) {
                out.push(Action::Set(f.scope, d.key.into(), Some(Value::Text(list[i].0.into()))));
            }
        }
        Kind::Int { min, max, .. } => line(ui, look, &format!("De {min} à {max}")),
        Kind::Float { min, max, .. } => line(ui, look, &format!("De {min} à {max}")),
        _ => {}
    }
    let base = Settings([(d.key.to_string(), d.default())].into());
    let mut cards = vec![("D'origine".to_string(), spell(d, &base), false)];
    // Le dernier niveau qui dit quelque chose l'emporte.
    let last = Scope::ALL.into_iter().rfind(|s| v.cfg.has_scope(*s) && v.cfg.is_set(*s, d.key));
    cards[0].2 = last.is_none();
    for s in Scope::ALL.into_iter().filter(|s| v.cfg.has_scope(*s)) {
        let value = if v.cfg.is_set(s, d.key) { spell(d, &v.cfg.view(s)) } else { "—".into() };
        cards.push((super::menu::scope_name(s, v), value, last == Some(s)));
    }
    if v.hole.is_none() {
        head(ui, look, "D'où vient la valeur");
    }
    row(ui, look, &cards);
    if v.cfg.effective().0.get(d.key) != v.cfg.view(Scope::Game).0.get(d.key) {
        line(ui, look, "Le profil choisi, ou l'application qui a lancé le jeu, impose sa propre valeur.");
    }
}

fn line(ui: &mut Ui, look: &Look, text: &str) {
    let g = ui.painter().layout(text.into(), body(14.0), look.dim, ui.available_width());
    let (q, _) = ui.allocate_exact_size(vec2(ui.available_width(), g.size().y), Sense::hover());
    ui.painter().galley(q.min, g, look.dim);
}

/// Petites cartes : nom, valeur, et celle qui compte entourée.
pub fn row(ui: &mut Ui, look: &Look, cards: &[(String, String, bool)]) {
    let cols = cards.len().min((ui.available_width() / 116.0).max(2.0) as usize);
    for part in cards.chunks(cols) {
        let (q, _) = ui.allocate_exact_size(vec2(ui.available_width(), 56.0), Sense::hover());
        let w = (q.width() + 8.0) / cols as f32 - 8.0;
        for (i, (name, value, on)) in part.iter().enumerate() {
            let b = Rect::from_min_size(q.min + vec2(i as f32 * (w + 8.0), 0.0), vec2(w, 56.0));
            let p = ui.painter();
            p.rect_filled(b, 14.0, look.card);
            if *on {
                p.rect_stroke(b, 14.0, Stroke::new(2.0, look.accent), StrokeKind::Inside);
            }
            fit(p, b.left_top() + vec2(12.0, 17.0), Align2::LEFT_CENTER, name, body(12.5), look.dim, w - 18.0);
            fit(p, b.left_top() + vec2(12.0, 37.0), Align2::LEFT_CENTER, value, bold(15.5), look.text, w - 18.0);
        }
    }
}

/// L'état choisi en haut, en grand.
fn slot(ui: &mut Ui, i: usize, v: &View, look: &Look, images: &mut Images) {
    let slot = v.slots.get(i).and_then(|s| s.as_ref());
    let h = (ui.clip_rect().bottom() - ui.cursor().top() - 74.0).max(120.0);
    let (q, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
    let w = (h * 4.0 / 3.0).min(q.width());
    let b = Rect::from_center_size(q.center(), vec2(w, h));
    ui.painter().rect_filled(b.translate(vec2(0.0, 5.0)), super::ROUND, Color32::from_black_alpha(90));
    ui.painter().rect_filled(b, super::ROUND, look.card);
    match slot.and_then(|s| Some((s, s.picture.as_ref()?))) {
        Some((s, img)) => {
            let t = images.get(ui.ctx(), &format!("état {i}"), s.stamp(), false, || (img.width, img.height, img.rgba.clone()));
            picture_rounded(ui.painter(), &t, b, cover(t.resolution_vec2(), b.size()), super::ROUND as u8);
        }
        None => { ui.painter().text(b.center(), Align2::CENTER_CENTER, icon::STATES, icons(60.0), look.raised); }
    }
    row(ui, look, &[
        ("Gardé".into(), slot.map_or("Emplacement vide".into(), |s| ago(s.age())), false),
        ("Temps de jeu".into(), span(v.played.unwrap_or(0)), false),
    ]);
}

/// Toutes les commandes du joueur, d'un coup d'œil.
fn buttons(ui: &mut Ui, v: &View, look: &Look) {
    let group = if cfg!(target_os = "android") { ["Joueur 1, manette", "Raccourcis, manette"] } else { ["Joueur 1, clavier", "Raccourcis, clavier"] };
    for g in group {
        let list: Vec<_> = crate::options::OPTIONS.iter().filter(|d| d.group == g && !plan::absent(d) && !v.now.text(d.key).is_empty())
            .map(|d| (d.label.to_string(), readable(v.now.text(d.key)), false)).collect();
        if !list.is_empty() {
            head(ui, look, g);
            row(ui, look, &list);
        }
    }
}
