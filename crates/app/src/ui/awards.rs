//! Onglet « Succès » : ceux de RetroAchievements pour le jeu en cours.

use super::*;
use crate::cheevos::{Cheevos, State};
use cheevos::{Award, Kind};

const SHOWN: [&str; 3] = ["À faire", "Obtenus", "À ne pas rater"];

fn many(n: usize, one: &str) -> String { format!("{n} {one}{}", if n > 1 { "s" } else { "" }) }

impl Dash {
    pub(super) fn awards(&mut self, ui: &mut Ui, r: Rect, v: &View, images: &mut Images, out: &mut Vec<Action>) {
        let (look, c) = (v.look, v.cheevos);
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r.shrink(10.0)).id_salt("succès"));
        scroll().id_salt("succès").show(&mut child, |ui| {
            match &c.state {
                State::Out | State::Refused(_) => {
                    head(ui, &look, "Succès RetroAchievements");
                    if let State::Refused(e) = &c.state { warn(ui, &look, e) }
                    note(ui, &look, "Des défis à réussir dans vos jeux : battre un boss, trouver un objet… Ils se gagnent tout seuls en jouant et restent sur votre compte, le même que dans RetroArch.");
                    if choice(ui, &look, icon::USER, "Se connecter", "Avec votre compte RetroAchievements", false) {
                        out.push(Action::AskText(crate::ui::TextFor::Login, String::new()));
                    }
                    note(ui, &look, "Pas de compte ? Il se crée gratuitement sur retroachievements.org. Votre mot de passe n'est pas gardé.");
                    return;
                }
                State::Loading => return note(ui, &look, "Recherche des succès de ce jeu…"),
                State::Unknown => {
                    head(ui, &look, "Jeu non reconnu");
                    note(ui, &look, "RetroAchievements ne connaît pas cette version du jeu. Les versions américaines d'origine sont le plus souvent reconnues ; les traductions et les jeux modifiés, rarement.");
                }
                State::Empty => {
                    head(ui, &look, &c.title);
                    note(ui, &look, "Personne n'a encore créé de succès pour ce jeu.");
                }
                State::Failed(e) => {
                    head(ui, &look, "Succès indisponibles");
                    warn(ui, &look, e);
                    note(ui, &look, "Nouvel essai tout seul dans un instant. Vous pouvez jouer en attendant.");
                }
                State::Ready => self.earned(ui, v, c, images),
            }
            ui.add_space(8.0);
            let clock = ui.input(|i| i.time);
            let sure = self.sure("compte", clock);
            if choice(ui, &look, icon::QUIT, if sure { "Se déconnecter ?" } else { "Se déconnecter" }, &if c.player.is_empty() { String::new() } else { format!("Connecté : {}", c.player) }, sure) && self.confirm("compte", clock) {
                out.push(Action::SignOut);
            }
        });
    }

    fn earned(&mut self, ui: &mut Ui, v: &View, c: &Cheevos, images: &mut Images) {
        let look = v.look;
        let sum = |won: bool| c.awards.iter().filter(|a| a.won || !won).map(|a| a.points).sum::<u32>();
        let (n, all) = (c.won(), c.awards.len());
        let (q, _) = ui.allocate_exact_size(vec2(ui.available_width(), 84.0), Sense::hover());
        let p = ui.painter();
        p.rect_filled(q, 16.0, look.card);
        let b = Rect::from_min_size(q.min + vec2(10.0, 10.0), vec2(64.0, 64.0));
        badge(p, b, &c.cover, icon::PAD, c, images, &look);
        let (x, w) = (b.right() + 14.0, q.right() - b.right() - 28.0);
        fit(p, pos2(x, q.top() + 20.0), Align2::LEFT_CENTER, &c.title, title(17.0), look.text, w);
        label(p, pos2(x, q.top() + 42.0), Align2::LEFT_CENTER, &format!("{n} sur {}  ·  {} points sur {}", many(all, "succès").replace("succèss", "succès"), sum(true), sum(false)), body(13.5), look.dim, w);
        bar(p, Rect::from_min_size(pos2(x, q.top() + 58.0), vec2(w, 10.0)), n as f32 / all.max(1) as f32, look.raised, look.accent);
        ui.add_space(6.0);
        let miss = |a: &&Award| !a.won && a.kind == Kind::Missable;
        let there = c.awards.iter().any(|a| miss(&a));
        if !there && self.awarded == 2 { self.awarded = 0 }
        if let Some(i) = chips(ui, &look, "succès montrés", &SHOWN.iter().enumerate().filter(|(i, _)| *i < 2 || there).map(|(i, t)| (*t, i == self.awarded)).collect::<Vec<_>>()) { self.awarded = i }
        let mut list: Vec<&Award> = c.awards.iter().filter(|a| match self.awarded { 0 => !a.won, 1 => a.won, _ => miss(a) }).collect();
        // Les derniers gagnés d'abord ; sinon, l'ordre du site : ce qui avance, puis l'histoire.
        if self.awarded == 1 { list.sort_by_key(|a| -a.time) } else { list.sort_by_key(|a| (!a.close, a.done <= 0.0)) }
        if list.is_empty() { note(ui, &look, if self.awarded == 1 { "Rien pour l'instant : jouez, ils arrivent tout seuls." } else { "Vous les avez tous !" }) }
        for a in list { line(ui, a, c, images, &look) }
    }
}

fn warn(ui: &mut Ui, look: &Look, text: &str) {
    let g = ui.painter().say(text, bold(14.0), look.text, ui.available_width() - 60.0);
    let (q, _) = ui.allocate_exact_size(vec2(ui.available_width(), g.size().y + 20.0), Sense::hover());
    ui.painter().rect_filled(q, 14.0, mix(look.card, WARN, 0.22));
    ui.painter().text(pos2(q.left() + 24.0, q.center().y), Align2::CENTER_CENTER, icon::WARNING, icons(20.0), WARN);
    ui.painter().galley(q.min + vec2(46.0, 10.0), g, look.text);
}

/// L'image du site, ou une icône tant qu'elle n'est pas là.
fn badge(p: &egui::Painter, b: Rect, url: &str, other: &str, c: &Cheevos, images: &mut Images, look: &Look) {
    p.rect_filled(b, 10.0, look.raised);
    match c.picture(url).and_then(|f| images.art(&format!("succès {}", f.display()), &f)) {
        Some(t) => picture_rounded(p, &t, b, Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), 10),
        None => { p.text(b.center(), Align2::CENTER_CENTER, other, icons(b.width() * 0.45), look.dim); }
    }
}

fn line(ui: &mut Ui, a: &Award, c: &Cheevos, images: &mut Images, look: &Look) {
    let width = ui.available_width();
    let text = ui.painter().say(a.text.clone(), body(13.0), look.dim, width - 150.0);
    let going = !a.won && !a.progress.is_empty();
    let tall = (38.0 + text.size().y + if going { 20.0 } else { 0.0 } + if a.kind == Kind::Normal { 0.0 } else { 18.0 }).max(68.0);
    let (q, _) = ui.allocate_exact_size(vec2(width, tall), Sense::hover());
    // Une longue liste ne demande que les images qu'on voit.
    if !ui.is_rect_visible(q) { return }
    let p = ui.painter();
    p.rect_filled(q, 14.0, look.card);
    if a.close { p.rect_stroke(q, 14.0, Stroke::new(2.0, look.accent), StrokeKind::Inside); }
    let b = Rect::from_min_size(q.min + vec2(9.0, 9.0), vec2(50.0, 50.0));
    badge(p, b, if a.won { &a.badge } else { &a.locked }, icon::BADGE, c, images, look);
    let (x, w) = (b.right() + 12.0, width - 150.0);
    fit(p, pos2(x, q.top() + 18.0), Align2::LEFT_CENTER, &a.title, bold(15.0), look.text, w);
    let mut y = q.top() + 30.0 + text.size().y;
    p.galley(pos2(x, q.top() + 28.0), text, look.dim);
    let (tag, tint) = match a.kind { Kind::Missable => ("Peut se rater", WARN), Kind::Story => ("Histoire", look.accent), Kind::Ending => ("Finir le jeu", GOOD), Kind::Normal => ("", look.dim) };
    if !tag.is_empty() {
        label(p, pos2(x, y + 8.0), Align2::LEFT_CENTER, tag, bold(12.0), if look.light() { mix(tint, Color32::BLACK, 0.4) } else { tint }, w);
        y += 18.0;
    }
    if going {
        let r = Rect::from_min_size(pos2(x, y + 6.0), vec2(w * 0.6, 8.0));
        bar(p, r, a.done, look.raised, look.accent);
        label(p, pos2(r.right() + 10.0, r.center().y), Align2::LEFT_CENTER, &a.progress, bold(12.0), look.text, w * 0.4);
    }
    let end = q.right() - 12.0;
    label(p, pos2(end, q.top() + 20.0), Align2::RIGHT_CENTER, &many(a.points as usize, "point"), bold(13.5), if a.won { GOOD } else { look.accent }, 70.0);
    if a.won {
        p.text(pos2(end - 8.0, q.top() + 43.0), Align2::CENTER_CENTER, icon::CHECK, icons(17.0), GOOD);
    } else if a.rarity > 0.0 {
        label(p, pos2(end, q.top() + 41.0), Align2::RIGHT_CENTER, &format!("{:.0} % l'ont", a.rarity.max(1.0)), body(11.5), look.dim, 70.0);
    }
}
