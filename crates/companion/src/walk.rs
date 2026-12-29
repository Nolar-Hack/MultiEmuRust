//! Marche jusqu'à un point touché sur la carte, une case à la fois.

use emu_core::Button;
use std::collections::{HashMap, HashSet, VecDeque};

pub type Cell = (i32, i32);
const WAYS: [(Button, i32, i32); 4] = [(Button::Up, 0, -1), (Button::Down, 0, 1), (Button::Left, -1, 0), (Button::Right, 1, 0)];

pub struct Walk {
    /// Lieu du départ : en changer arrête la marche.
    place: u64,
    goals: Vec<Cell>,
    /// Personne ou objet à aborder une fois à côté.
    talk: Option<Cell>,
    /// Passages qui se sont révélés bouchés.
    walls: HashSet<(Cell, usize)>,
    last: Option<Cell>,
    since: u32,
    fails: u32,
    way: Option<usize>,
    /// Se tourner, attendre, puis appuyer sur A.
    ending: Option<(u32, usize)>,
}

impl Walk {
    /// `pass(a, b)` : peut-on aller de la case `a` à sa voisine `b` ?
    /// `busy` : la case demandée porte quelqu'un ou un obstacle.
    pub fn new(place: u64, from: Cell, to: Cell, busy: bool, pass: impl Fn(Cell, Cell) -> bool) -> Option<Self> {
        let mut w = Self { place, goals: vec![to], talk: None, walls: HashSet::new(), last: None, since: 0, fails: 0, way: None, ending: None };
        let reach = spread(&[from], |a, b| pass(a, b));
        if busy || !reach.contains_key(&to) {
            // On s'approche : à côté, ou de l'autre côté d'un comptoir.
            let near = |n: i32| WAYS.iter().map(|w| (to.0 - w.1 * n, to.1 - w.2 * n)).filter(|c| reach.contains_key(c)).collect::<Vec<_>>();
            let side = if near(1).is_empty() { near(2) } else { near(1) };
            if side.is_empty() {
                // Hors d'atteinte : la case accessible la plus proche.
                let far = |c: &Cell| (c.0 - to.0).pow(2) + (c.1 - to.1).pow(2);
                let best = *reach.keys().min_by_key(|c| (far(c), reach[*c], **c))?;
                w.goals = vec![best];
            } else {
                (w.goals, w.talk) = (side, Some(to));
            }
        }
        Some(w)
    }

    /// Bouton à tenir pour cette image. `None` : c'est fini.
    pub fn step(&mut self, place: u64, at: Cell, pass: impl Fn(Cell, Cell) -> bool) -> Option<Option<Button>> {
        if place != self.place {
            return None;
        }
        if let Some((n, way)) = &mut self.ending {
            *n += 1;
            return match *n {
                1..=5 => Some(Some(WAYS[*way].0)),
                6..=24 => Some(None),
                25..=30 => Some(Some(Button::A)),
                _ => None,
            };
        }
        self.since += 1;
        let moved = self.last != Some(at);
        if moved {
            (self.last, self.since) = (Some(at), 0);
            if self.goals.contains(&at) {
                let to = self.talk?;
                let way = WAYS.iter().position(|w| (w.1, w.2) == ((to.0 - at.0).signum(), (to.1 - at.1).signum()))?;
                // Le temps que le pas se termine.
                self.ending = Some((0, way));
                return Some(None);
            }
        }
        let stuck = self.since > 45;
        if stuck && let Some(w) = self.way {
            // Le but lui-même ne laisse pas passer : quelqu'un s'y tient, on lui parle.
            if self.goals == [(at.0 + WAYS[w].1, at.1 + WAYS[w].2)] {
                self.ending = Some((5, w));
                return Some(None);
            }
            self.walls.insert((at, w));
            (self.since, self.fails) = (0, self.fails + 1);
            if self.fails > 4 {
                return None;
            }
        }
        if moved || stuck {
            let walls = &self.walls;
            // Du but vers le joueur : la distance dit ensuite de quel côté partir.
            let dist = spread(&self.goals, |a, b| {
                let w = WAYS.iter().position(|w| (b.0 + w.1, b.1 + w.2) == a);
                w.is_some_and(|w| !walls.contains(&(b, w))) && pass(b, a)
            });
            let next = |w: usize| (at.0 + WAYS[w].1, at.1 + WAYS[w].2);
            self.way = (0..4).filter(|w| !walls.contains(&(at, *w)) && pass(at, next(*w)))
                // À distance égale, tout droit.
                .filter_map(|w| Some((*dist.get(&next(w))?, self.way != Some(w), w))).min().map(|w| w.2);
        }
        Some(Some(WAYS[self.way?].0))
    }
}

/// Nombre de pas jusqu'à chaque case accessible.
fn spread(from: &[Cell], pass: impl Fn(Cell, Cell) -> bool) -> HashMap<Cell, u32> {
    let mut dist: HashMap<Cell, u32> = from.iter().map(|c| (*c, 0)).collect();
    let mut queue: VecDeque<Cell> = from.iter().copied().collect();
    while let Some(a) = queue.pop_front() {
        for (_, x, y) in WAYS {
            let b = (a.0 + x, a.1 + y);
            // Aucune carte n'est plus grande.
            if dist.len() < 40_000 && !dist.contains_key(&b) && pass(a, b) {
                dist.insert(b, dist[&a] + 1);
                queue.push_back(b);
            }
        }
    }
    dist
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Joue la marche sur un plan ; `#` est un mur connu, `x` un mur que le plan ignore.
    fn play(plan: &[&str], from: Cell, to: Cell, busy: bool) -> (Cell, bool) {
        let cell = |c: Cell| plan.get(c.1 as usize).and_then(|l| l.as_bytes().get(c.0 as usize)).copied().unwrap_or(b'#');
        let pass = |_: Cell, b: Cell| cell(b) != b'#';
        let mut w = Walk::new(1, from, to, busy, pass).unwrap();
        let (mut at, mut talked) = (from, false);
        for t in 0..20_000 {
            let Some(b) = w.step(1, at, pass) else { return (at, talked) };
            talked |= b == Some(Button::A);
            if t % 16 == 0 && w.ending.is_none() && let Some(b) = b && let Some(d) = WAYS.iter().find(|d| d.0 == b) {
                let n = (at.0 + d.1, at.1 + d.2);
                if !b"#x".contains(&cell(n)) { at = n }
            }
        }
        panic!("n'arrive jamais");
    }

    #[test]
    fn walks_around_walls_and_talks() {
        let plan = ["......", ".####.", ".#...x", ".#.##.", "......"];
        assert_eq!(play(&plan, (0, 0), (3, 2), false), ((3, 2), false));
        // Le passage direct est bouché sans que le plan le dise.
        assert_eq!(play(&plan, (5, 0), (5, 4), false).0, (5, 4));
        // Quelqu'un occupe la case : on s'arrête à côté et on lui parle.
        let (at, talked) = play(&plan, (0, 0), (4, 4), true);
        assert!(talked && (at.0 - 4).abs() + (at.1 - 4).abs() == 1);
        // Hors d'atteinte : au plus près.
        assert_eq!(play(&["..##.", "..##.", "..##."], (0, 0), (4, 1), false), ((1, 1), false));
        // Un comptoir sépare du vendeur.
        assert_eq!(play(&["#.#", "###", "...", "..."], (0, 3), (1, 0), true), ((1, 2), true));
    }
}
