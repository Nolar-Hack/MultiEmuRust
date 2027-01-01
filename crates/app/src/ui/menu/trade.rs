//! Échanger des Pokémon entre deux parties : un jeu par colonne, et son équipe dessous.

use super::*;

/// Les deux jeux montrés, et le Pokémon choisi dans chacun.
#[derive(Default, Clone, Copy)]
pub(super) struct Deal { game: [Option<usize>; 2], pick: [Option<usize>; 2], sure: bool }

impl Menu {
    pub(super) fn trades(&mut self, r: &mut Rows, v: &View, images: &mut Images, out: &mut Vec<Action>) {
        let t = v.trades;
        if v.live { return r.note("Une partie est en cours : revenez à l'accueil pour échanger.") }
        let cards = &t.cards;
        if cards.is_empty() {
            return r.note(if t.busy() { "Lecture de vos parties…" } else { "Aucun jeu Pokémon avec une partie. Jouez, sauvegardez avec le menu du jeu, puis revenez ici." });
        }
        // Un second jeu de la même génération, autre que le premier.
        let full = |i: &usize| cards[*i].team.as_ref().is_ok_and(|t| !t.mons.is_empty());
        let pair = |i: &usize| full(i) && (0..cards.len()).any(|k| k != *i && cards[k].generation == cards[*i].generation && full(&k));
        // Tant que rien n'est choisi : un jeu qui a de quoi échanger, et avec qui.
        let first = self.deal.game[0].filter(|i| *i < cards.len()).or_else(|| (0..cards.len()).find(pair)).unwrap_or(0);
        let others: Vec<usize> = (0..cards.len()).filter(|i| *i != first && cards[*i].generation == cards[first].generation).collect();
        let second = self.deal.game[1].filter(|i| others.contains(i)).or_else(|| others.iter().copied().find(full)).or(others.first().copied());
        for (side, chosen) in [(0, Some(first)), (1, second)] {
            if side == 1 { r.split = Some(r.items.len()) }
            r.title(if side == 0 { "Vous donnez" } else { "Vous recevez" });
            let Some(card) = chosen.map(|i| &cards[i]) else {
                r.note(if t.busy() { "Lecture de vos parties…" } else { "Il faut un second jeu de la même génération, avec une partie sauvegardée." });
                continue;
            };
            let list: Vec<usize> = if side == 0 { (0..cards.len()).collect() } else { others.clone() };
            let h = r.row(58.0);
            let mut step = h.step;
            if let Some(b) = h.rect {
                let owner = card.team.as_ref().map_or(String::new(), |t| crate::lang::quote(&t.owner));
                r.name(b, icon::PAD, &crate::ui::start::clean(&card.spot.name), &owner, 64.0, false);
                let mid = self.arrows(r, b, "", list.len() > 1, r.look.text);
                if let Some(p) = h.tap { step = if p.x < mid.left() && p.x > b.right() - 64.0 { -1 } else { 1 } }
            }
            if h.ok { step = 1 }
            if h.focused {
                r.hints.push(("◀ ▶", "Changer de jeu"));
                r.help = Some("Seuls les jeux de la même génération s'échangent des Pokémon : Rouge, Bleu et Jaune ; Or, Argent et Cristal ; Rubis, Saphir, Émeraude, Rouge Feu et Vert Feuille.".into());
            }
            if step != 0 && list.len() > 1 {
                let at = list.iter().position(|i| Some(*i) == chosen).unwrap_or(0) as i64;
                self.deal.game[side] = Some(list[(at + step).rem_euclid(list.len() as i64) as usize]);
                self.deal = Deal { game: self.deal.game, ..Deal::default() };
            }
            let team = match &card.team { Ok(t) => t, Err(e) => { r.note(e); continue } };
            for (i, m) in team.mons.iter().enumerate() {
                let h = r.row(58.0);
                let on = self.deal.pick[side] == Some(i);
                if let Some(b) = h.rect {
                    let mut left = b;
                    if let Some(p) = &m.picture {
                        let tex = images.picture(r.ui.ctx(), &format!("echange {} {}", card.generation, m.species), p);
                        let size = 46.0 * vec2(1.0, p.height as f32 / p.width.max(1) as f32);
                        crate::ui::picture(r.ui.painter(), &tex, Rect::from_center_size(pos2(b.left() + 36.0, b.center().y), size));
                        left.min.x += 50.0;
                    }
                    let kinds = m.types.iter().map(|t| crate::lang::tr(t.name).into_owned()).collect::<Vec<_>>().join(", ");
                    let under = if m.name.eq_ignore_ascii_case(&m.species) { kinds } else { format!("{}  ·  {kinds}", m.species) };
                    r.name(left, "", &format!("{}  ·  {}", crate::lang::quote(&m.name), crate::lang::tr(&format!("N. {}", m.level))), &under, 40.0, m.stuck.is_some());
                    if on { r.ui.painter().text(pos2(b.right() - 22.0, b.center().y), Align2::CENTER_CENTER, icon::CHECK, icons(20.0), r.look.accent); }
                }
                if h.focused {
                    r.hop |= h.step != 0;
                    r.hints.push(("A", "Choisir"));
                    r.help = m.stuck.map(Into::into);
                }
                if (h.ok || h.tap.is_some()) && m.stuck.is_none() { (self.deal.pick[side], self.deal.sure) = ((!on).then_some(i), false) }
            }
        }
        let ready = second.zip(self.deal.pick[0]).zip(self.deal.pick[1]);
        let h = r.button(icon::CHECK, if self.deal.sure && ready.is_some() { "Appuyez encore pour confirmer" } else { "Échanger" }, "Une copie des deux sauvegardes est gardée avant.", "", ready.is_some());
        if h.focused {
            r.help = Some("L'échange part de la dernière sauvegarde faite avec le menu de chaque jeu, et la remplace. Une sauvegarde rapide d'avant ramènerait l'ancienne équipe.".into());
        }
        if let (true, Some(((b, i), j))) = (h.ok, ready) {
            if self.deal.sure {
                out.push(Action::Trade((first, i), (b, j)));
                self.deal = Deal { game: [Some(first), Some(b)], ..Deal::default() };
            } else {
                self.deal.sure = true;
            }
        }
        if t.can_undo() && r.button(icon::BACK, "Annuler le dernier échange", "", "", true).ok { out.push(Action::Untrade) }
    }
}
