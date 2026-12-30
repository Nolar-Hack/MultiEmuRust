//! Écran du bas pendant qu'on est dans les réglages : la ligne choisie en haut,
//! expliquée, et le jeu ou le compagnon tel qu'il sera.

use super::menu::{Focus, Menu, Page, View, cover};
use super::{Action, Images, Look, Tile, ago, body, bold, dash::{chips, scroll}, fit, icon, icons, label, picture_rounded, span, tile, title, words};
use crate::config::Scope;
use egui::{Align2, Color32, Rect, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};
use emu_core::{Kind, SettingDef, Settings, Value};

const PAD: f32 = 16.0;

/// Place du jeu sur cet écran, en points ; plus petite quand on règle dessous.
pub fn hole(size: Vec2, aspect: f32, lower: bool) -> Rect {
    let w = (size.x - PAD * 2.0).min(size.y * if lower { 0.38 } else { 0.46 } * aspect);
    Rect::from_min_size(pos2((size.x - w) / 2.0, PAD), vec2(w, w / aspect))
}

/// Toujours le même ordre : ce qu'on règle, à quoi ça sert, les choix, puis pour qui.
pub fn show(ui: &mut Ui, menu: &mut Menu, v: &View, images: &mut Images) -> Vec<Action> {
    let mut out = vec![];
    let Some(f) = &menu.focus.clone() else { return out };
    let last = menu.picture(v);
    let look = v.look;
    let all = ui.ctx().content_rect();
    let mut top = all.top() + PAD;
    if v.sheet {
        let r = Rect::from_min_max(pos2(all.left(), all.top() + all.height() * if menu.lower() { 0.36 } else { 0.52 }), all.max);
        // Ce qui est dessous ne reçoit pas les appuis.
        ui.interact(r, egui::Id::unique("fond du détail"), Sense::click_and_drag());
        ui.painter().rect_filled(r.translate(vec2(0.0, -4.0)), egui::CornerRadius { nw: 22, ne: 22, sw: 0, se: 0 }, look.accent);
        ui.painter().rect_filled(r.translate(vec2(0.0, -2.0)), egui::CornerRadius { nw: 22, ne: 22, sw: 0, se: 0 }, look.panel);
        top = r.top() + 12.0;
    } else {
        let blur = super::menu::blur(ui, v, images, last);
        super::backdrop(ui.painter(), all, v.hole, &look, blur.as_ref());
    }
    if let Some(h) = v.hole {
        ui.painter().rect_stroke(h, super::ROUND, Stroke::new(2.0, look.raised), StrokeKind::Middle);
        top = h.bottom() + 12.0;
    }
    let area = Rect::from_min_max(pos2(all.left() + PAD, top), all.max - vec2(PAD, 8.0));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(area).id_salt("détail"));
    scroll().id_salt(("détail", &f.title)).show(&mut child, |ui| {
        ui.spacing_mut().item_spacing.y = 8.0;
        header(ui, f, &look);
        // L'aide du menu, ou celle du réglage : la même des deux côtés.
        let help = f.def.map_or_else(|| f.help.clone(), words::help);
        // Sous l'image du jeu, la place va aux réglages.
        if !help.is_empty() && !(menu.lower() && v.hole.is_some()) {
            text(ui, &help, 15.0, look.text);
        }
        // Les réglages eux-mêmes : c'est ici qu'on les change.
        if menu.lower() {
            out.extend(menu.lower_show(ui, v, images));
            return;
        }
        if let Some((step, own)) = &f.step { return stair(ui, *step, own, &look) }
        match (f.def, f.slot) {
            (Some(d), _) => setting(ui, f, d, v, &look, &mut out),
            (_, Some(i)) => slot(ui, i, v, &look, images),
            _ if f.page == Page::Game && v.live => row(ui, &look, &[
                ("Temps de jeu".into(), span(v.played.unwrap_or(0)), false),
                ("Dernière sauvegarde".into(), v.slots.iter().flatten().map(|s| s.age()).min().map_or("Aucune".into(), ago), false),
                ("Codes de triche".into(), match v.cheats.map_or(0, |c| c.active()) { 0 => "Aucun".into(), 1 => "1 actif".into(), n => format!("{n} actifs") }, false),
            ]),
            _ => {}
        }
    });
    out
}

/// Du plus général au plus précis : chaque marche suit celle d'avant, sauf pour ce qu'elle change.
fn stair(ui: &mut Ui, step: usize, own: &[(String, String)], look: &Look) {
    let list = [(icon::GLOBE, "Tous les jeux", "La règle générale."), (icon::CHIP, "Une console", "Suit la règle, sauf ce que vous changez pour elle."), (icon::PAD, "Un seul jeu", "Suit sa console, sauf ce que vous changez pour lui.")];
    ui.spacing_mut().item_spacing.y = 5.0;
    for (i, (ico, name, about)) in list.into_iter().enumerate() {
        let (q, _) = ui.allocate_exact_size(vec2(ui.available_width(), 50.0), Sense::hover());
        let b = q.with_min_x(q.left() + i as f32 * 26.0);
        let p = ui.painter();
        p.rect_filled(b, 14.0, if i == step { look.raised } else { look.card });
        if i == step { p.rect_stroke(b, 14.0, Stroke::new(2.0, look.accent), StrokeKind::Inside); }
        p.text(pos2(b.left() + 26.0, b.center().y), Align2::CENTER_CENTER, ico, icons(20.0), look.accent);
        label(p, pos2(b.left() + 50.0, b.center().y - 9.0), Align2::LEFT_CENTER, name, bold(15.0), look.text, b.width() - 60.0);
        label(p, pos2(b.left() + 50.0, b.center().y + 10.0), Align2::LEFT_CENTER, about, body(12.5), look.dim, b.width() - 60.0);
    }
    ui.spacing_mut().item_spacing.y = 8.0;
    if own.is_empty() { return }
    text(ui, if step == 0 { "Ce que vous avez changé" } else { "À part ici" }, 14.0, look.accent);
    row(ui, look, &own.iter().map(|(n, x)| (n.clone(), x.clone(), false)).collect::<Vec<_>>());
}

fn header(ui: &mut Ui, f: &Focus, look: &Look) {
    let (q, _) = ui.allocate_exact_size(vec2(ui.available_width(), 48.0), Sense::hover());
    let p = ui.painter();
    p.circle_filled(pos2(q.left() + 22.0, q.center().y), 22.0, look.card);
    p.text(pos2(q.left() + 22.0, q.center().y), Align2::CENTER_CENTER, f.icon, icons(22.0), look.accent);
    // La valeur se lit déjà en haut.
    let room = q.width() - 56.0;
    if f.title.is_empty() || f.title == f.section {
        label(p, pos2(q.left() + 56.0, q.center().y), Align2::LEFT_CENTER, &f.section, title(23.0), look.text, room);
    } else {
        label(p, pos2(q.left() + 56.0, q.top() + 11.0), Align2::LEFT_CENTER, &f.section, bold(13.5), look.accent, room);
        label(p, pos2(q.left() + 56.0, q.top() + 33.0), Align2::LEFT_CENTER, &f.title, title(21.0), look.text, room);
    }
}

/// « pour tous les jeux », « pour les jeux Game Boy »…
fn whom(s: Scope, v: &View) -> String {
    match s {
        Scope::Global => "pour tous les jeux".into(),
        Scope::System | Scope::Folder => format!("pour tous les jeux {}", super::menu::scope_name(s, v)),
        Scope::Game => "pour ce jeu seulement".into(),
    }
}

/// Tous les choix d'un coup et ce qu'ils font, puis pour qui.
fn setting(ui: &mut Ui, f: &Focus, d: &'static SettingDef, v: &View, look: &Look, out: &mut Vec<Action>) {
    let s = v.cfg.view(f.scope);
    let mut set = |x: Option<Value>| out.push(Action::Set(f.scope, d.key.into(), x));
    match d.kind {
        Kind::Choice(list) => {
            // En haut, seule la valeur choisie se voit : ici, toutes, et ce qu'elles font.
            let picked = if list.iter().any(|c| !words::choice(d.key, c.0).is_empty()) {
                options(ui, look, d, list, s.text(d.key))
            } else {
                chips(ui, look, d.key, &list.iter().map(|c| (c.1, c.0 == s.text(d.key))).collect::<Vec<_>>())
            };
            if let Some(i) = picked {
                set(Some(Value::Text(list[i].0.into())));
            }
        }
        _ => {}
    }
    // Le niveau le plus précis qui dit quelque chose l'emporte.
    let told: Vec<_> = v.cfg.levels().into_iter().filter(|s| v.cfg.is_set(*s, d.key)).collect();
    let wins = told.last().copied();
    let mine = told.contains(&f.scope);
    let line = match wins {
        _ if v.cfg.effective().0.get(d.key) != v.cfg.view(Scope::Game).0.get(d.key) => "En ce moment, votre profil ou Cocoon décide à la place de ce réglage.".into(),
        None if f.scoped => format!("D'origine. Si vous le changez, ce sera {}.", whom(f.scope, v)),
        None => "D'origine.".into(),
        Some(w) if w == f.scope && !f.scoped => "Changé par vous.".into(),
        Some(w) if w == f.scope && f.scope != Scope::Global => format!("À part, {}.", whom(w, v)),
        Some(w) if w == f.scope => format!("Changé par vous, {}.", whom(w, v)),
        Some(w) if Scope::ALL.iter().position(|x| *x == w) > Scope::ALL.iter().position(|x| *x == f.scope) =>
            format!("Attention : votre réglage {} passe avant celui-ci.", whom(w, v)),
        Some(Scope::Global) => format!("Suit la règle générale. Si vous le changez ici, ce sera à part, {}.", whom(f.scope, v)),
        Some(w) => format!("Réglé {}. Si vous le changez ici, ce sera {}.", whom(w, v), whom(f.scope, v)),
    };
    text(ui, &line, 13.5, look.dim);
    if mine {
        let base = Settings([(d.key.to_string(), d.default())].into());
        // Au niveau d'au-dessus, une autre valeur peut encore s'appliquer.
        let back = if let Some(up) = v.cfg.above(f.scope) { format!("{} : {}", if up == Scope::Global { "Suivre la règle générale" } else { "Suivre sa console" }, words::spell(d, &v.cfg.view(up))) } else { format!("Remettre d'origine : {}", words::spell(d, &base)) };
        let (q, _) = ui.allocate_exact_size(vec2(ui.available_width(), 42.0), Sense::hover());
        let b = Rect::from_min_size(q.min, vec2(q.width().min(450.0), 42.0));
        if tile(ui, b, look, Tile { icon: icon::RESET, text: &back, on: false, enabled: true, hold: false }).clicked() {
            set(None);
        }
    }
}

/// Un choix par ligne, avec ce qu'il fait ; celui en cours est coché.
fn options(ui: &mut Ui, look: &Look, d: &SettingDef, list: &[(&str, &str)], now: &str) -> Option<usize> {
    let mut to = None;
    ui.spacing_mut().item_spacing.y = 5.0;
    for (i, (id, name)) in list.iter().enumerate() {
        let on = *id == now;
        let about = ui.painter().layout(words::choice(d.key, id).into(), body(13.0), look.dim, ui.available_width() - 60.0);
        let more = if about.text().is_empty() { 0.0 } else { about.size().y + 2.0 };
        let (b, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0 + more), Sense::click());
        let p = ui.painter();
        p.rect_filled(b, 12.0, if resp.hovered() || on { look.raised } else { look.card });
        let c = pos2(b.left() + 24.0, b.top() + 18.0);
        p.circle_stroke(c, 8.0, Stroke::new(2.0, if on { look.accent } else { look.dim }));
        if on { p.circle_filled(c, 4.5, look.accent); }
        label(p, pos2(b.left() + 46.0, b.top() + 18.0), Align2::LEFT_CENTER, name, bold(15.0), look.text, b.width() - 60.0);
        p.galley(pos2(b.left() + 46.0, b.top() + 30.0), about, look.dim);
        if resp.clicked() { to = Some(i) }
    }
    ui.spacing_mut().item_spacing.y = 8.0;
    to
}

fn text(ui: &mut Ui, text: &str, size: f32, ink: Color32) {
    let g = ui.painter().layout(text.into(), body(size), ink, ui.available_width());
    let (q, _) = ui.allocate_exact_size(vec2(ui.available_width(), g.size().y), Sense::hover());
    ui.painter().galley(q.min, g, ink);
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
