//! Un joueur automatique, commun aux outils qui cherchent et contrôlent des valeurs.

use emu_core::{Button, Core, Frame, Input};
use std::collections::HashMap;
use std::hash::{Hash, Hasher};

pub type Shot = Vec<[u8; 4]>;

/// Une image réduite, pour comparer deux parties.
pub fn small(f: &Frame) -> Vec<[u8; 4]> {
    (1..f.height).step_by(3).flat_map(|y| (1..f.width).step_by(3).map(move |x| (x, y))).map(|(x, y)| f.pixels[y * f.width + x]).collect()
}
/// Part de l'image qui diffère.
pub fn apart(a: &[[u8; 4]], b: &[[u8; 4]]) -> f32 {
    if a.len() != b.len() || a.is_empty() { return 1.0 }
    a.iter().zip(b).filter(|(a, b)| (0..3).any(|n| a[n].abs_diff(b[n]) > 24)).count() as f32 / a.len() as f32
}

/// Durée d'une partie, et moment où l'on renonce à trouver le jeu derrière les menus.
pub const LENGTH: usize = 7500;
pub const GIVE_UP: usize = 3600;

/// Un robot qui sait s'il joue : il essaie de temps en temps droite et gauche, et regarde si
/// l'image s'en éloigne de plus en plus. Sinon, c'est un menu, qu'il explore méthodiquement.
pub struct Robot {
    seed: u32,
    /// 0 : fonce à droite sans se défendre. 1 : va partout et attaque.
    style: usize,
    pub playing: bool,
    /// Première image où l'on joue vraiment.
    pub since: Option<usize>,
    /// Ce qu'on a déjà essayé devant chaque écran.
    tried: HashMap<u64, [u16; 8]>,
    plan: std::collections::VecDeque<Input>,
    failed: usize,
    next_probe: usize,
    pub idle: usize,
    /// L'image du dernier essai, et combien de fois de suite elle n'a pas changé : on bute.
    last: Option<Shot>,
    stuck: usize,
}
impl Robot {
    pub fn new(style: usize, seed: u32) -> Self {
        Self { seed: seed.wrapping_mul(0x9E37_79B9) | 1, style, playing: false, since: None, tried: HashMap::new(), plan: Default::default(), failed: 0, next_probe: 240, idle: 0, last: None, stuck: 0 }
    }
    fn dice(&mut self, n: u32) -> u32 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 17;
        self.seed ^= self.seed << 5;
        (self.seed >> 8) % n
    }
    fn add(&mut self, frames: usize, buttons: &[Button]) {
        let mut i = Input::default();
        buttons.iter().for_each(|b| i.pads[0].set(*b, true));
        self.plan.extend(std::iter::repeat_n(i, frames));
    }
    /// Droite et gauche mènent-elles à des images de plus en plus différentes ?
    fn probe(core: &mut dyn Core) -> bool {
        let s = core.save_state();
        let mut f = Frame::default();
        let mut shots: Vec<Shot> = vec![];
        for b in [Button::Right, Button::Left] {
            if core.load_state(&s).is_err() { return false }
            let mut i = Input::default();
            i.pads[0].set(b, true);
            for n in 0..40 {
                core.run_frame(&i, &mut f);
                if n == 11 || n == 39 { shots.push(small(&f)) }
            }
        }
        _ = core.load_state(&s);
        let (near, far) = (apart(&shots[0], &shots[2]), apart(&shots[1], &shots[3]));
        if far > 0.008 && far > near * 1.2 { return true }
        // Un petit personnage sur un écran fixe : il continue d'avancer là où la direction compte.
        // Un curseur de menu, lui, fait un pas et s'arrête.
        let [r0, r1, l0, l1] = &shots[..] else { return false };
        if near < 0.002 || far < 0.002 || [r0, r1, l0].iter().any(|s| s.len() != l1.len()) { return false }
        let other = |a: &[u8; 4], b: &[u8; 4]| (0..3).any(|n| a[n].abs_diff(b[n]) > 24);
        let going = |s0: &Shot, s1: &Shot| (0..l1.len()).filter(|i| other(&r1[*i], &l1[*i]) && other(&s0[*i], &s1[*i])).count() as f32 / l1.len() as f32;
        going(r0, r1) > 0.001 && going(l0, l1) > 0.001
    }
    /// L'écran en très gros, pour le reconnaître.
    fn screen(f: &Frame) -> u64 {
        let mut h = std::hash::DefaultHasher::new();
        for y in 0..6 {
            for x in 0..8 {
                let (w, k) = (f.width / 8, f.height / 6);
                let sum: u32 = (0..k).step_by(4).flat_map(|b| (0..w).step_by(4).map(move |a| (a, b))).map(|(a, b)| f.pixels[(y * k + b) * f.width + x * w + a][..3].iter().map(|v| *v as u32).sum::<u32>()).sum();
                (sum / ((k.div_ceil(4) * w.div_ceil(4)).max(1) as u32 * 150)).hash(&mut h);
            }
        }
        h.finish()
    }
    pub fn next(&mut self, n: usize, core: &mut dyn Core, f: &Frame) -> Input {
        use Button::*;
        if n >= self.next_probe && self.plan.is_empty() {
            let ok = Self::probe(core);
            self.failed = if ok { 0 } else { self.failed + 1 };
            // Une scène ou une mort coupe les commandes un moment : on attend une fois.
            let pause = !ok && self.playing && self.failed < 2;
            self.playing = ok || pause;
            if ok && self.since.is_none() { self.since = Some(n) }
            self.next_probe = n + if pause { 60 } else if ok { 300 } else { 90 };
            if pause { self.add(60, &[]) }
            if ok {
                let now = small(f);
                self.stuck = if self.last.as_ref().is_some_and(|l| apart(l, &now) < 0.05) { self.stuck + 1 } else { 0 };
                self.last = Some(now);
            }
        }
        if self.plan.is_empty() {
            if n < 200 {
                self.add(20, &[]);
            } else if !self.playing {
                const MOVES: [Button; 8] = [Start, A, Down, B, Right, Select, Up, Left];
                let screen = Self::screen(f);
                let t = self.tried.entry(screen).or_default();
                if t.iter().sum::<u16>() >= 14 && self.dice(3) > 0 {
                    // On tourne en rond : quelques pas au hasard, puis on valide. Reculer n'aide plus.
                    let d = [Down, Right, Up, Left][self.dice(4) as usize];
                    for _ in 0..[0, 1, 1, 2, 4, 9][self.dice(6) as usize] { self.add(5, &[d]); self.add(7, &[]) }
                    let ok = [A, A, A, Start, Start, Y, X, B][self.dice(8) as usize];
                    self.add(6, &[ok]);
                    self.add(34, &[]);
                    if ok == Start { self.next_probe = n + self.plan.len() }
                } else {
                    // Le bouton le moins essayé devant cet écran ; à égalité, le plus utile d'abord.
                    let t = self.tried.entry(screen).or_default();
                    let i = (0..8).min_by_key(|i| t[*i] as usize * 4 + [0, 0, 5, 6, 7, 9, 9, 10][*i]).unwrap_or(0);
                    t[i] += 1;
                    self.add(6, &[MOVES[i]]);
                    self.add(30, &[]);
                    // Start a pu lancer le jeu, ou lever une pause : on regarde tout de suite.
                    if i == 0 { self.next_probe = n + 36 }
                }
            } else if self.stuck > 0 && self.dice(4) > 0 {
                // Bloqué : une longue marche au hasard, en sautant.
                let d = [Up, Down, Left, Right][self.dice(4) as usize];
                let b = [A, B][self.dice(2) as usize];
                for _ in 0..1 + self.dice(4) { self.add(26, &[d]); self.add(20, &[d, b]) }
            } else {
                let (kind, long) = (self.dice(20), 30 + self.dice(50) as usize);
                match (self.style, kind) {
                    (_, 0) => self.add(90, &[]),
                    // Un dialogue, une porte : les deux styles essaient parfois.
                    (_, 1) => { self.add(6, &[A]); self.add(20, &[]); self.add(6, &[B]); self.add(20, &[]) }
                    (0, 2..=3) => self.add(long, &[Left]),
                    (0, 4) => self.add(long, &[Down]),
                    (0, 5) => self.add(long, &[Up]),
                    (0, 6..=11) => { self.add(long, &[Right]); self.add(18, &[Right, A]) }
                    (0, _) => { self.add(long * 2, &[Right]); self.add(18, &[Right, B]) }
                    (_, 2..=5) => self.add(long, &[Left]),
                    (_, 6..=8) => self.add(long, &[Down]),
                    (_, 9..=11) => self.add(long, &[Up]),
                    (_, 12..=14) => { self.add(long, &[Right]); (0..3).for_each(|_| { self.add(5, &[B]); self.add(9, &[]) }) }
                    _ => { self.add(long, &[Right]); (0..3).for_each(|_| { self.add(14, &[Right, A]); self.add(9, &[Right]) }) }
                }
            }
        }
        let i = self.plan.pop_front().unwrap_or_default();
        self.idle = if i.pads[0].0 == 0 { self.idle + 1 } else { 0 };
        i
    }
}
