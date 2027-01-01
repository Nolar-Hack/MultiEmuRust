//! Le bilan de jeu : un mois à la fois, ou tout depuis le début.

use super::*;
use crate::ui::span;

const MONTHS: [&str; 12] = ["Janvier", "Février", "Mars", "Avril", "Mai", "Juin", "Juillet", "Août", "Septembre", "Octobre", "Novembre", "Décembre"];
/// Au-delà, la liste ne dit plus rien.
const MANY: usize = 40;

fn system(id: &str) -> &str {
    crate::game::systems().find(|s| s.info.id == id).map_or(id, |s| s.info.name)
}

impl Menu {
    pub(super) fn diary(&mut self, r: &mut Rows, v: &View, out: &mut Vec<Action>) {
        let today = crate::clock::today();
        // « Depuis le début », puis chaque mois.
        let list: Vec<Option<u32>> = std::iter::once(None).chain(v.stats.months(today).into_iter().map(Some)).collect();
        let mut at = list.iter().position(|m| *m == self.month).unwrap_or(0);
        let h = r.row(ROW);
        let mut step = h.step;
        if let Some(b) = h.rect {
            let text = match list[at] { None => "Depuis le début".to_string(), Some(m) => format!("{} {}", MONTHS[(m % 100) as usize - 1], m / 100) };
            r.name(b, icon::CLOCK, "Période", "", b.width() * 0.55, false);
            let mid = self.arrows(r, b, &text, list.len() > 1, r.look.text);
            if let Some(t) = h.tap { step = if t.x < mid.left() { -1 } else { 1 } }
        }
        // Au bout, on revient de l'autre côté.
        if h.ok { step = 1 }
        if step != 0 {
            at = (at as i64 + step).rem_euclid(list.len() as i64) as usize;
            self.month = list[at];
        }
        if h.focused {
            r.hints.push(("◀ ▶", "Changer de mois"));
            r.help = Some("Un mois à la fois, ou tout depuis le début.".into());
        }

        let sum = v.stats.sum(list[at]);
        let look = r.look;
        let active = sum.days.iter().filter(|s| **s >= 60.0).count();
        let mut facts = vec![(span(sum.seconds as u64), "Temps de jeu"), (sum.games.iter().filter(|g| g.1 >= 60.0).count().to_string(), "Jeux joués"), (sum.done.to_string(), "Jeux finis")];
        if list[at].is_some() { facts.insert(1, (active.to_string(), "Jours joués")) }
        let (b, _) = r.place(76.0, false, Sense::hover());
        let w = (b.width() + 8.0) / facts.len() as f32;
        for (i, (value, name)) in facts.iter().enumerate() {
            let c = Rect::from_min_size(pos2(b.left() + i as f32 * w, b.top() + SPACE), vec2(w - 8.0, b.height() - SPACE * 2.0));
            let p = r.ui.painter();
            p.rect_filled(c, 14.0, look.card);
            crate::ui::fit(p, pos2(c.left() + 14.0, c.top() + 24.0), Align2::LEFT_CENTER, value, title(21.0), look.text, c.width() - 22.0);
            crate::ui::fit(p, pos2(c.left() + 14.0, c.bottom() - 15.0), Align2::LEFT_CENTER, name, body(12.5), look.dim, c.width() - 22.0);
        }

        if active > 0 { self.days(r, list[at].unwrap_or(today / 100), today, &sum.days) }
        if sum.systems.is_empty() && sum.games.is_empty() {
            return r.note("Rien pour l'instant : jouez, le bilan se remplit tout seul.");
        }
        if sum.systems.len() > 1 {
            r.title("Par console");
            let most = sum.systems[0].1;
            for (id, s) in &sum.systems {
                let (b, _) = r.place(32.0, false, Sense::hover());
                let (p, y) = (r.ui.painter(), b.center().y);
                let name = (b.width() * 0.34).min(170.0);
                crate::ui::fit(p, pos2(b.left() + 14.0, y), Align2::LEFT_CENTER, system(id), body(14.0), look.text, name - 10.0);
                let all = Rect::from_min_max(pos2(b.left() + 14.0 + name, y - 5.0), pos2(b.right() - 82.0, y + 5.0));
                p.rect_filled(Rect::from_min_size(all.min, vec2((all.width() * (s / most) as f32).max(4.0), 10.0)), 4.0, look.accent);
                label(p, pos2(b.right() - 14.0, y), Align2::RIGHT_CENTER, &span(*s as u64), bold(13.0), look.text, 80.0);
            }
        }
        r.split = Some(r.items.len());
        r.title("Vos jeux");
        for ((sys, name), s) in sum.games.iter().take(MANY) {
            let done = v.stats.is_done(sys, name);
            let time = if *s >= 60.0 { span(*s as u64) } else { String::new() };
            let value = match (done, time.is_empty()) { (true, true) => "Fini".into(), (true, _) => format!("Fini  ·  {time}"), _ => time };
            let h = r.button(if done { icon::CHECK } else { icon::PAD }, &super::super::start::clean(name), system(sys), &value, true);
            if h.focused {
                r.hints.push(("A", if done { "Pas fini" } else { "Marquer comme fini" }));
                r.help = Some("A, ou un toucher, marque le jeu comme fini.".into());
            }
            if h.ok { out.push(Action::Done(sys.clone(), name.clone())) }
        }
    }

    /// Une barre par jour. Seul le jour le plus joué porte son temps.
    fn days(&self, r: &mut Rows, month: u32, today: u32, days: &[f64]) {
        let look = r.look;
        r.title("Jour par jour");
        let (b, resp) = r.place(132.0, false, Sense::hover());
        let c = b.shrink2(vec2(0.0, SPACE));
        let p = r.ui.painter();
        p.rect_filled(c, 14.0, look.card);
        let plot = Rect::from_min_max(c.min + vec2(14.0, 28.0), c.max - vec2(14.0, 22.0));
        let step = plot.width() / days.len() as f32;
        let (best, most) = days.iter().copied().enumerate().fold((0, 1.0), |a, d| if d.1 > a.1 { d } else { a });
        // Le doigt ou la souris choisit un autre jour.
        let over = resp.hover_pos().map(|q| ((q.x - plot.left()) / step).max(0.0) as usize).filter(|i| days.get(*i).is_some_and(|s| *s >= 60.0));
        p.hline(plot.x_range(), plot.bottom(), Stroke::new(1.0, look.raised));
        for (i, s) in days.iter().enumerate() {
            let x = plot.left() + (i as f32 + 0.5) * step;
            if *s >= 60.0 {
                let high = (plot.height() * (s / most) as f32).max(4.0);
                let bar = Rect::from_min_max(pos2(x - (step - 2.0).min(16.0) / 2.0, plot.bottom() - high), pos2(x + (step - 2.0).min(16.0) / 2.0, plot.bottom()));
                p.rect_filled(bar, egui::CornerRadius { nw: 4, ne: 4, sw: 0, se: 0 }, if over.is_some_and(|o| o != i) { mix(look.card, look.accent, 0.5) } else { look.accent });
            }
            let now = month * 100 + i as u32 + 1 == today;
            if (i % 7 == 0 && !(now || month == today / 100 && (today % 100).abs_diff(i as u32 + 1) < 3)) || now {
                p.text(pos2(x, plot.bottom() + 11.0), Align2::CENTER_CENTER, (i + 1).to_string(), if now { bold(12.0) } else { body(12.0) }, if now { look.text } else { look.dim });
            }
        }
        let i = over.unwrap_or(best);
        let g = p.say_line(format!("Le {} : {}", i + 1, span(days[i] as u64)), bold(12.5), look.text);
        let x = (plot.left() + (i as f32 + 0.5) * step - g.size().x / 2.0).clamp(plot.left(), plot.right() - g.size().x);
        p.galley(pos2(x, c.top() + 7.0), g, look.text);
    }
}
