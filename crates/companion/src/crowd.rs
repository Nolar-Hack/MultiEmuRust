//! Qui bouge autour du joueur, dans les jeux dont la carte se dessine au fil du défilement.
//! Le décor ne le dit pas : il faut lire la mémoire du jeu.

use crate::{Gb, MarkKind};
use emu_core::{BEHIND, Core, Frame, Scenery, Sprite};
use std::collections::BTreeMap;

/// Position dans l'écran, qui peut en sortir.
type Pos = [i32; 2];

/// Au-delà, le jeu lui-même ne sait plus très bien.
const FAR: i32 = 320;
const SCREEN: Pos = [160, 144];

/// Metroid II : seize places pour tout ce qui n'est pas Samus.
#[derive(Default)]
pub struct Crowd {
    /// Le défilement voulu par le jeu, à l'instant de ces positions.
    pub scroll: Pos,
    pub list: Vec<(Pos, MarkKind)>,
    /// Dernière position connue de chaque place : le jeu ne garde qu'un octet, qui fait le tour.
    last: [Option<Pos>; 16],
}

/// Le plus court écart, sur un octet.
pub fn gap(from: i32, to: i32) -> i32 {
    (to - from) as i8 as i32
}

/// Rien pour ce qui ne se voit pas ou ne compte pas : portes, éclats, points d'apparition.
fn kind(sprite: u8) -> Option<MarkKind> {
    match sprite {
        0x80..=0x99 | 0x9B..=0x9D | 0xE0 | 0xEC | 0xEE => Some(MarkKind::Item),
        0x19 | 0x1A | 0x3C | 0x3D | 0x4C | 0x6D | 0x75 | 0xB2 | 0xDB..=0xDF | 0xE1..=0xEF | 0xF8..=0xFF => None,
        // La reine est faite de plusieurs morceaux : sa tête suffit.
        0xF0 | 0xF2 | 0xF3..=0xF7 => None,
        _ => Some(MarkKind::Enemy),
    }
}

impl Crowd {
    pub fn detect(core: &dyn Core) -> Option<Self> {
        Gb::new(core).filter(|g| g.title().starts_with(b"METROID2")).map(|_| Self::default())
    }

    pub fn read(&mut self, core: &dyn Core) {
        self.list.clear();
        let Some(gb) = Gb::new(core) else { return };
        self.scroll = [gb.ram(0xC206) as i32, gb.ram(0xC205) as i32];
        // En jeu, ou en pause.
        if !matches!(gb.ram(0xFF9B), 4 | 8) {
            self.last = Default::default();
            return;
        }
        for i in 0..16 {
            let slot = 0xC600 + i as u16 * 32;
            let [state, y, x, sprite] = [0, 1, 2, 3].map(|n| gb.ram(slot + n));
            self.last[i] = follow(self.last[i], state, [x as i32 - 8, y as i32 - 16]);
            if let (Some(p), Some(k)) = (self.last[i], kind(sprite)) {
                self.list.push((p, k));
            }
        }
        self.list.push(([gb.ram(0xD03C) as i32 - 8, gb.ram(0xD03B) as i32 - 16], MarkKind::Player));
    }
}

fn follow(last: Option<Pos>, state: u8, raw: Pos) -> Option<Pos> {
    if state == 0xFF {
        return None;
    }
    // Le tour le plus proche du milieu de l'écran.
    let near: Pos = std::array::from_fn(|n| SCREEN[n] / 2 + gap(SCREEN[n] / 2, raw[n]));
    if state & 15 == 0 {
        return Some(near);
    }
    let inside = (0..2).all(|n| (0..SCREEN[n]).contains(&near[n]));
    let p = match last {
        Some(l) => std::array::from_fn(|n| l[n] + gap(l[n], raw[n])),
        // Hors de l'écran d'après le jeu, dedans d'après l'octet : on ne sait pas de quel côté.
        None if inside => return None,
        None => near,
    };
    (0..2).all(|n| (-FAR..SCREEN[n] + FAR).contains(&p[n])).then_some(p)
}

/// Gauche, haut, largeur, hauteur.
type Area = [i32; 4];

/// Un personnage suivi d'une image à l'autre, reconnu à ses seuls sprites.
#[derive(Clone)]
struct Actor {
    area: Area,
    /// Chemin de la caméra fait avec elle, sans bouger à l'écran.
    ride: f32,
    /// Combien il suit les flèches de la manette.
    obey: f32,
    /// Son dernier pas, et s'il doit encore répondre à la dernière flèche appuyée ou lâchée.
    went: Pos,
    owes: bool,
    /// Images depuis sa dernière apparition.
    gone: u32,
    /// Où il est apparu à l'écran, et s'il s'en est vraiment éloigné : un score, jamais.
    home: Pos,
    roamed: bool,
    /// Il est allé bien plus loin : des chiffres qui changent n'y suffisent pas.
    strayed: bool,
    /// Il y a bien un dessin, pas seulement des sprites vides.
    drawn: bool,
    /// Tous les dessins qu'on lui a vus.
    looks: Vec<i32>,
    /// Images où il s'est déplacé tout seul sur le terrain.
    walked: u32,
}

/// Quelqu'un que le joueur vient de toucher.
struct Met {
    looks: Vec<i32>,
    /// Images depuis le dernier contact.
    ago: u32,
    /// Il était là lors d'un coup ou d'un gain.
    counted: bool,
}

impl Actor {
    fn center(&self) -> Pos {
        middle(&self.area)
    }
    /// Chances que ce soit le joueur ; rien si rien ne le dit.
    /// `other` : ce que vaut le plus obéissant des autres.
    fn worth(&self, size: Pos, other: f32) -> f32 {
        let sure = self.ride > SURE && self.obey > -20.0 || self.obey > 24.0 || self.obey > 9.0 && self.obey > other + 8.0;
        if sure && (self.roamed || self.obey > 9.0) && !self.fixed(size) { self.ride.min(200.0) + self.obey * 5.0 + 100.0 } else { 0.0 }
    }
    /// Un score, une barre de vie : collé à la caméra, au bord, ou en haut sans jamais bouger.
    fn fixed(&self, size: Pos) -> bool {
        self.ride > SURE && !(self.strayed && self.obey > 5.0) && (edge(&self.area, size) || !self.strayed && self.center()[1] < size[1] / 3)
    }
}

/// Pour tous les autres jeux : ce que la console dessine par-dessus le décor.
/// On ne sait pas qui est ennemi, mais on sait où chacun se trouve.
#[derive(Default)]
pub struct Cast {
    sprites: Vec<Sprite>,
    /// Chemin de la caméra que chaque sprite du haut et du bas a fait sans bouger à l'écran.
    stuck: BTreeMap<Area, f32>,
    actors: Vec<Actor>,
    /// Celui que la caméra suit, ou qui obéit à la manette.
    hero: Option<usize>,
    /// Le milieu de ses seuls dessins, quand il est collé à quelqu'un.
    spot: Option<Pos>,
    /// Flèches tenues : vers la droite et vers le bas.
    pub pad: Pos,
    /// Les précédentes, et images depuis qu'elles ont changé.
    before: Pos,
    since: u32,
    held: Pos,
    met: Vec<Met>,
    /// Images avant de regarder qui a disparu, après un gain.
    gain: Option<u32>,
    /// Pour chaque dessin : combien de fois il a fait mal, combien de fois il a été ramassé.
    pub known: BTreeMap<i32, [u8; 2]>,
    /// Les dessins du joueur, et combien de temps on les a vus sur lui.
    own: BTreeMap<i32, u32>,
    /// Ces mêmes dessins, vus sur d'autres pendant que le joueur était connu.
    shared: BTreeMap<i32, u32>,
    /// Clignotement du joueur : est-il visible, images depuis sa première absence,
    /// nombre d'absences, et qui le touchait à ce moment.
    blink: (bool, u32, u32, Vec<Vec<i32>>),
    /// `known` a changé.
    pub news: bool,
    /// Images depuis qu'on a perdu le joueur, et depuis le dernier coup reçu.
    alone: u32,
    sore: u32,
    led: bool,
}

/// Coups reçus près de lui avant de le dire ennemi : un seul peut être un hasard.
const PROOF: u8 = 3;

/// La caméra doit avoir fait ce chemin avant qu'on désigne le joueur ou un score.
const SURE: f32 = 48.0;

fn middle(a: &Area) -> Pos {
    [a[0] + a[2] / 2, a[1] + a[3] / 2]
}

/// Réunit les morceaux qui se touchent.
fn gather(sprites: &[Sprite], size: Pos) -> Vec<Area> {
    let mut out: Vec<Area> = vec![];
    for s in sprites.iter().filter(|s| s[0] < size[0] && s[1] < size[1] && s[0] + s[2] > 0 && s[1] + s[3] > 0) {
        let mut a = [s[0], s[1], s[2], s[3]];
        // Chaque réunion peut en toucher d'autres.
        while let Some(i) = out.iter().position(|b| (0..2).all(|n| a[n] <= b[n] + b[n + 2] + 1 && b[n] <= a[n] + a[n + 2] + 1)) {
            let b = out.swap_remove(i);
            let end = [0, 1].map(|n| (a[n] + a[n + 2]).max(b[n] + b[n + 2]));
            let from = [0, 1].map(|n| a[n].min(b[n]));
            a = [from[0], from[1], end[0] - from[0], end[1] - from[1]];
        }
        out.push(a);
    }
    // Trop petit : un tir, une étincelle. Trop grand : un décor ou un message fait de sprites.
    out.retain(|a| a[2] * a[3] > 64 && a[2] * 3 < size[0] * 2 && a[3] * 2 < size[1] + 32);
    out
}

impl Cast {
    /// Suit tout le monde d'une image à la suivante ; `d` : chemin de la caméra depuis.
    pub fn step(&mut self, core: &dyn Core, size: Pos, d: Pos) {
        self.sprites.clear();
        core.sprites(&mut self.sprites);
        self.stick(size, d);
        let areas = gather(&self.sprites, size);
        self.track(areas, size, d);
        self.meet();
        self.led |= self.hero.is_some();
        self.alone = if self.hero.is_some() { 0 } else { self.alone.saturating_add(1) };
        self.sore = self.sore.saturating_add(1);
    }

    /// Retire les compteurs : des sprites en haut ou en bas, qui ne bougent pas d'un point quand le décor
    /// défile. Sinon, un ennemi qui passe dessous s'y colle, et l'ensemble a l'air de bouger.
    fn stick(&mut self, size: Pos, d: Pos) {
        let way = (d[0].abs() + d[1].abs()) as f32;
        let place = |s: &Sprite| [s[0], s[1], s[2], s[3]];
        if way > 0.0 {
            // Les absents s'oublient : un clignotement ne suffit pas, un vrai départ, si.
            self.stuck.retain(|_, n| { *n -= way; *n > 0.0 });
            for s in &self.sprites {
                let c = s[1] + s[3] / 2;
                if c < size[1] / 4 || c > size[1] * 7 / 8 {
                    let n = self.stuck.entry(place(s)).or_default();
                    *n = (*n + 2.0 * way).min(8.0 * SURE);
                }
            }
        }
        let stuck = &self.stuck;
        self.sprites.retain(|s| stuck.get(&place(s)).is_none_or(|n| *n < 3.0 * SURE));
    }

    /// Un joueur qui vient d'être blessé clignote, dans presque tous les jeux d'action.
    fn flicker(&mut self) {
        let Some(h) = self.hero else { return self.blink = Default::default() };
        let a = self.actors[h].area;
        let seen = self.sprites.iter().any(|s| s[4] != 0 && (0..2).all(|n| s[n] < a[n] + a[n + 2] && a[n] < s[n] + s[n + 2]));
        let (was, ago, times, _) = &mut self.blink;
        *ago += 1;
        if *was && !seen {
            if *times == 0 || *ago > 45 {
                (*ago, *times) = (0, 0);
                self.blink.3 = self.met.iter().filter(|m| m.ago < 12).map(|m| m.looks.clone()).collect();
            }
            self.blink.2 += 1;
            if self.blink.2 == 4 {
                let near = std::mem::take(&mut self.blink.3);
                self.blame(&near);
            }
        }
        self.blink.0 = seen;
    }

    /// Retient les dessins de chacun, et qui touche le joueur.
    fn meet(&mut self) {
        self.flicker();
        let hero = self.hero.filter(|h| self.actors[*h].gone == 0);
        let sprites = &self.sprites;
        let on = |a: &Area| {
            let a = *a;
            sprites.iter().filter(move |s| s[4] != 0 && (0..2).all(|n| s[n] >= a[n] && s[n] + s[n + 2] <= a[n] + a[n + 2])).map(|s| s[4])
        };
        self.met.iter_mut().for_each(|m| m.ago += 1);
        // Collé à quelqu'un, leurs dessins se mélangent.
        if let Some(h) = hero && self.met.iter().all(|m| m.ago < 2) {
            for l in on(&self.actors[h].area) {
                *self.own.entry(l).or_default() += 1;
            }
        }
        // Perdu dans la mêlée : on le reconnaît à ses dessins.
        if self.hero.is_none() && !self.own.is_empty() {
            let mut like: Vec<(f32, usize)> = self.actors.iter().enumerate().filter(|(_, k)| k.gone == 0 && k.drawn).map(|(i, k)| {
                let (mut all, mut his) = (0, 0);
                for l in on(&k.area) {
                    all += 1;
                    his += self.signs(l) as usize;
                }
                (his as f32 / all.max(1) as f32, i)
            }).collect();
            like.sort_by(|a, b| b.0.total_cmp(&a.0));
            if like.first().is_some_and(|b| b.0 >= 0.6) && like.get(1).is_none_or(|b| b.0 < 0.3) {
                let i = like[0].1;
                self.actors[i].obey = self.actors[i].obey.max(4.0);
                self.hero = Some(i);
            }
        } else if let Some(h) = hero {
            for (_, k) in self.actors.iter().enumerate().filter(|(i, k)| *i != h && k.gone == 0) {
                for l in on(&k.area) {
                    if self.own.contains_key(&l) { *self.shared.entry(l).or_default() += 1 }
                }
            }
        }
        let body = hero.map(|h| self.actors[h].area);
        self.spot = body.and_then(|b| {
            let inside = |s: &&Sprite| s[4] != 0 && (0..2).all(|n| s[n] >= b[n] && s[n] + s[n + 2] <= b[n] + b[n + 2]);
            let (mut all, mut his, mut r) = (0, 0, [i32::MAX, i32::MAX, i32::MIN, i32::MIN]);
            for s in sprites.iter().filter(inside) {
                all += 1;
                if self.signs(s[4]) {
                    his += 1;
                    r = [r[0].min(s[0]), r[1].min(s[1]), r[2].max(s[0] + s[2]), r[3].max(s[1] + s[3])];
                }
            }
            (his > 0 && his < all).then(|| [(r[0] + r[2]) / 2, (r[1] + r[3]) / 2])
        });
        for (_, k) in self.actors.iter_mut().enumerate().filter(|(i, k)| Some(*i) != hero && k.gone == 0) {
            for l in on(&k.area) {
                if k.looks.len() < 24 && !k.looks.contains(&l) {
                    k.looks.push(l);
                }
            }
            let close = body.is_some_and(|b| (0..2).all(|n| k.area[n] < b[n] + b[n + 2] + 6 && b[n] < k.area[n] + k.area[n + 2] + 6));
            if close && k.drawn && !k.looks.is_empty() {
                match self.met.iter_mut().find(|m| m.looks.iter().any(|l| k.looks.contains(l))) {
                    Some(m) => (m.looks, m.ago) = (k.looks.clone(), 0),
                    None => self.met.push(Met { looks: k.looks.clone(), ago: 0, counted: false }),
                }
            }
        }
        // Touché sans que rien n'arrive : il ne fait sans doute pas mal.
        let quiet: Vec<Vec<i32>> = self.met.iter().filter(|m| m.ago >= 40 && !m.counted && self.sore > 160).map(|m| m.looks.clone()).collect();
        for l in quiet.iter().flatten() {
            if let Some(k) = self.known.get_mut(l) && k[0] > 0 && k[0] < 2 * PROOF {
                k[0] -= 1;
                self.news = true;
            }
        }
        self.met.retain(|m| m.ago < 40);
        self.gain = match self.gain {
            Some(0) => {
                // Ramassé : il n'est plus nulle part près du joueur.
                let here: Vec<i32> = body.map(|b| on(&[b[0] - 16, b[1] - 16, b[2] + 32, b[3] + 32]).collect()).unwrap_or_default();
                let gone: Vec<Vec<i32>> = self.met.iter().filter(|m| !m.looks.iter().any(|l| here.contains(l))).map(|m| m.looks.clone()).collect();
                // Deux à la fois : impossible de savoir lequel.
                if let [one] = &gone[..] {
                    self.learn(one, 1, 1);
                }
                None
            }
            g => g.map(|g| g - 1),
        };
        // Des dessins refaits à chaque image rempliraient la mémoire pour rien.
        if self.own.len() > 4000 {
            self.own.clear();
            self.shared.clear();
        }
    }

    /// Ce qu'il faut retenir d'une partie à l'autre : pour chaque dessin, combien de fois il a fait mal,
    /// a été ramassé, et s'il est au joueur.
    pub fn memory(&self) -> BTreeMap<i32, [u8; 4]> {
        let mut out: BTreeMap<i32, [u8; 4]> = self.known.iter().map(|(l, v)| (*l, [v[0], v[1], 0, 0])).collect();
        for l in self.own.keys().filter(|l| self.signs(**l)).take(2000) {
            out.entry(*l).or_default()[2] = 1;
        }
        out
    }
    pub fn remember(&mut self, look: i32, [bad, good, own, _]: [u8; 4]) {
        if bad | good > 0 { self.known.insert(look, [bad, good]); }
        // Juste assez pour le reconnaître : s'il change, on doit pouvoir l'oublier.
        if own > 0 { self.own.insert(look, 60); }
    }

    /// Un dessin que l'on ne voit que sur le joueur.
    fn signs(&self, look: i32) -> bool {
        self.own.get(&look).is_some_and(|n| *n >= 60 && *n > 5 * self.shared.get(&look).copied().unwrap_or(0))
    }

    /// Surtout des dessins du joueur : c'est lui, perdu de vue un instant.
    fn mine(&self, looks: &[i32]) -> bool {
        looks.iter().filter(|l| self.own.get(l).is_some_and(|n| *n >= 60)).count() * 2 >= looks.len().max(1)
    }

    fn learn(&mut self, looks: &[i32], what: usize, much: u8) {
        if self.mine(looks) {
            return;
        }
        for l in looks {
            // Un dessin du joueur n'apprend rien sur les autres.
            if self.own.get(l).is_none_or(|n| *n < 60) && (self.known.len() < 2000 || self.known.contains_key(l)) {
                let k = self.known.entry(*l).or_default();
                k[what] = k[what].saturating_add(much);
                // Disparu en faisant monter un compteur : bien plus sûr que d'avoir été là lors d'un coup.
                if what == 1 { k[0] /= 2 }
                self.news = true;
            }
        }
    }

    /// Le joueur vient de perdre, ou de gagner quelque chose.
    pub fn felt(&mut self, hurt: bool) {
        if !hurt {
            self.gain = Some(8);
            self.met.iter_mut().for_each(|m| m.counted = true);
            return;
        }
        let near: Vec<Vec<i32>> = self.met.iter().filter(|m| m.ago < 12).map(|m| m.looks.clone()).collect();
        self.blame(&near);
    }

    /// Un seul suspect : c'est lui. Sinon, il faudra le revoir.
    fn blame(&mut self, near: &[Vec<i32>]) {
        self.sore = 0;
        self.met.iter_mut().for_each(|m| m.counted = true);
        // Ce qu'on ramasse d'habitude n'a pas fait mal : les anneaux perdus tombent autour du blessé.
        let good = |m: &&Vec<i32>| m.iter().filter_map(|l| self.known.get(l)).any(|k| k[1] >= 2 && k[1] > k[0]);
        let bad: Vec<Vec<i32>> = near.iter().filter(|m| !good(m)).cloned().collect();
        for m in &bad {
            self.learn(m, 0, if bad.len() == 1 { 2 } else { 1 });
        }
    }

    pub fn jumped(&mut self) {
        self.met.clear();
        self.gain = None;
    }

    /// Ennemi, objet, ou on ne sait pas encore.
    fn kind(&self, k: &Actor) -> MarkKind {
        if self.mine(&k.looks) {
            return MarkKind::Person;
        }
        let [bad, good] = k.looks.iter().filter(|l| self.own.get(l).is_none_or(|n| *n < 60)).filter_map(|l| self.known.get(l)).fold([0; 2], |a, v| [a[0].max(v[0]), a[1].max(v[1])]);
        if bad >= PROOF && bad >= good { MarkKind::Enemy } else if good >= 2 && good > bad { MarkKind::Item } else { MarkKind::Person }
    }

    fn track(&mut self, areas: Vec<Area>, size: Pos, d: Pos) {
        let far = |a: Pos, b: Pos| (a[0] - b[0]).abs().max((a[1] - b[1]).abs());
        let way = (d[0].abs() + d[1].abs()) as f32;
        self.since = self.since.saturating_add(1);
        let turned = self.pad != self.held;
        if turned {
            (self.before, self.held, self.since) = (self.held, self.pad, 0);
        }
        let (pad, before, since) = (self.pad, self.before, self.since);
        // Il fait ce que les flèches demandent ; sans flèche, il s'arrête.
        let does = |went: Pos| if pad == [0; 2] {
            (0..2).all(|n| before[n] == 0 || went[n] != before[n])
        } else {
            (0..2).any(|n| pad[n] != 0 && went[n] == pad[n])
        };
        let mut free: Vec<Option<Area>> = areas.into_iter().map(Some).collect();
        for (n, k) in self.actors.iter_mut().enumerate() {
            let (still, fixed) = (k.center(), [k.center()[0] - d[0], k.center()[1] - d[1]]);
            let old = k.area;
            // Toucher un voisin déplace son milieu d'un coup, sans que ce soit un autre.
            let near = |a: &Area| {
                let n = far(middle(a), still).min(far(middle(a), fixed));
                if n < 32 && (0..2).all(|n| a[n] < old[n] + old[n + 2] && old[n] < a[n] + a[n + 2]) { n.min(12) } else { n }
            };
            let best = (0..free.len()).filter(|i| free[*i].is_some_and(|a| near(&a) <= 12)).min_by_key(|i| near(&free[*i].unwrap_or_default()));
            let Some(a) = best.and_then(|i| free[i].take()) else {
                k.gone += 1;
                // Un clignotement ne le fait pas glisser avec l'écran ; le joueur, lui, y reste.
                if self.hero != Some(n) {
                    (k.area[0], k.area[1]) = (k.area[0] - d[0], k.area[1] - d[1]);
                }
                continue;
            };
            if way > 0.0 {
                let c = middle(&a);
                k.ride = if far(c, still) < far(c, fixed) { (k.ride + way).min(600.0) } else { (k.ride - way).max(0.0) };
            }
            let (c, held) = (middle(&a), pad != [0; 2]);
            // Un score avance avec la caméra sans rien prouver.
            let went: Pos = if c == still && way > 0.0 { [0; 2] } else { std::array::from_fn(|n| (c[n] - fixed[n]).signum()) };
            if turned {
                // Celui qui le faisait déjà ne prouve rien.
                k.owes = !does(k.went);
            }
            if k.owes && since > 0 && does(went) {
                // Un ennemi peut tourner au même instant, mais pas à chaque fois.
                k.obey += if pad == [0; 2] { 6.0 } else { 12.0 };
                k.owes = false;
            } else if k.owes && since == 12 {
                k.obey -= if went == [0; 2] { 1.0 } else { 10.0 };
                k.owes = false;
            }
            k.went = went;
            k.walked += (went != [0; 2]) as u32;
            for n in 0..2 {
                // Ce qu'il a parcouru sur le terrain.
                k.obey += match went[n] * pad[n] {
                    1 => 0.4,
                    -1 => -1.0,
                    // Il bouge tout seul ; mais il y a des niveaux qui avancent d'eux-mêmes.
                    _ if n == 0 && went[n] != 0 && !held && since > 12 && k.obey > -15.0 => -0.5,
                    _ => 0.0,
                };
            }
            // Immobile alors qu'on appuie : contre un mur, ou ce n'était pas lui.
            if held && c == fixed && k.obey > 0.0 {
                k.obey -= 0.1;
            }
            k.obey = k.obey.clamp(-40.0, 80.0);
            (k.area, k.gone) = (a, 0);
            k.roamed |= far(middle(&a), k.home) > 5;
            k.strayed |= far(middle(&a), k.home) > 24;
        }
        let hero = self.hero.map(|h| self.actors[h].area);
        self.actors.retain(|k| k.gone < if Some(k.area) == hero { 60 } else { 6 });
        self.actors.extend(free.into_iter().flatten().take(64).map(|area| Actor { area, ride: 0.0, obey: 0.0, went: [0; 2], owes: false, gone: 0, home: middle(&area), roamed: false, strayed: false, drawn: false, looks: vec![], walked: 0 }));
        // Le joueur ne change pas pour un rien.
        let kept = hero.and_then(|h| self.actors.iter().position(|k| k.area == h && k.ride + k.obey.max(0.0) > 0.0 && k.obey > -30.0 && !k.fixed(size)));
        let mut first = [-40.0f32; 2];
        for k in self.actors.iter().filter(|k| k.drawn) {
            if k.obey > first[0] { first = [k.obey, first[0]] } else { first[1] = first[1].max(k.obey) }
        }
        let worth = |i: usize| {
            let k = &self.actors[i];
            k.worth(size, if k.obey == first[0] { first[1] } else { first[0] })
        };
        let best = (0..self.actors.len()).filter(|i| self.actors[*i].drawn && worth(*i) > 0.0).max_by(|a, b| worth(*a).total_cmp(&worth(*b)));
        self.hero = match (kept, best) {
            (Some(k), Some(b)) if worth(b) > worth(k) * 1.3 + 60.0 => Some(b),
            (Some(k), _) => Some(k),
            (None, b) => b,
        };
    }

    /// Compare l'image au décor seul : là où rien ne change, les sprites sont vides.
    pub fn check(&mut self, screen: &Frame, s: &Scenery) {
        let same = (screen.width, screen.height) == (s.width, s.height) && screen.pixels.len() == s.pixels.len();
        for k in &mut self.actors {
            let [x, y, w, h] = k.area;
            let (mut known, mut other) = (0, 0);
            for b in y.max(0)..(y + h).min(s.height as i32) {
                for a in x.max(0)..(x + w).min(s.width as i32) {
                    let i = b as usize * s.width + a as usize;
                    if same && s.pixels[i][3] > BEHIND {
                        known += 1;
                        other += (s.pixels[i][..3] != screen.pixels[i][..3]) as i32;
                    }
                }
            }
            k.drawn = known * 3 < w * h || other * 12 > known;
        }
    }

    /// Ce qu'on peut montrer sur la carte sans se tromper. Dans un jeu où l'on ne dirige
    /// personne, tout ce qui bouge n'est que décor ou objet.
    pub fn sure(&self, size: Pos) -> Vec<(Pos, MarkKind)> {
        if !self.led || self.alone > 600 { return vec![] }
        self.actors.iter().enumerate().filter_map(|(i, k)| self.mark(i, k, size).filter(|m| m.1 != MarkKind::Person || k.walked >= 12)).collect()
    }

    #[cfg(test)]
    fn list(&self, size: Pos) -> impl Iterator<Item = (Pos, MarkKind)> {
        self.actors.iter().enumerate().filter_map(move |(i, k)| self.mark(i, k, size))
    }
    fn mark(&self, i: usize, k: &Actor, size: Pos) -> Option<(Pos, MarkKind)> {
            let hero = self.hero == Some(i);
            (hero || k.drawn && k.gone < 4 && !k.fixed(size)).then(|| (self.spot.filter(|_| hero).unwrap_or(k.center()), if hero { MarkKind::Player } else { self.kind(k) }))
    }
}

fn edge(a: &Area, size: Pos) -> bool {
    let c = middle(a);
    (0..2).any(|n| c[n] < size[n] / 8 || c[n] > size[n] - size[n] / 8)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counters_are_not_people() {
        let (mut c, size) = (Cast::default(), [320, 224]);
        for i in 0..90 {
            // Un compteur, et un joueur qui saute devant lui.
            c.sprites = vec![[16, 8, 32, 16, 1], [150, 40 + i % 9, 16, 16, 2]];
            c.stick(size, [3, 0]);
            assert!(c.sprites.iter().any(|s| s[4] == 2));
        }
        assert_eq!(c.sprites.len(), 1);
        // Le compteur parti, sa place redevient libre.
        for _ in 0..200 {
            c.sprites.clear();
            c.stick(size, [3, 0]);
        }
        assert!(c.stuck.is_empty());
    }

    #[test]
    fn finds_who_the_camera_follows() {
        let (mut c, size) = (Cast::default(), [256, 224]);
        for i in 0..60 {
            // Le joueur en deux morceaux, qui saute ; un ennemi posé dans le décor ; un score, un autre plus bas.
            let y = 150 - (i / 4 % 8) * 3 * (i < 32) as i32;
            let s = [[120, y, 16, 16], [120, y + 16, 16, 16], [330 - i * 2, 160, 16, 16], [16, 8, 16, 16], [100, 40, 32, 16]].map(|[x, y, w, h]| [x, y, w, h, 1]);
            c.track(gather(&s, size), size, [2, 0]);
            c.actors.iter_mut().for_each(|k| k.drawn = true);
        }
        let mut l: Vec<_> = c.list(size).collect();
        l.sort_by_key(|k| k.0);
        assert_eq!(l, [([128, 166], MarkKind::Player), ([220, 168], MarkKind::Person)]);
    }

    #[test]
    fn finds_who_obeys_when_nothing_scrolls() {
        let (mut c, size) = (Cast::default(), [256, 224]);
        let mut x = 60;
        for i in 0..90 {
            // Trente images à droite, trente sans rien, trente à gauche ; l'autre marche tout seul.
            c.pad = [[1, 0, -1][i as usize / 30], 0];
            x += c.pad[0];
            c.track(vec![[x, 100, 16, 16], [100 + i, 180, 16, 16]], size, [0, 0]);
            c.actors.iter_mut().for_each(|k| k.drawn = true);
        }
        assert_eq!(c.hero.map(|h| c.actors[h].area), Some([60, 100, 16, 16]));
    }

    #[test]
    fn learns_who_hurts_and_who_is_picked_up() {
        let (mut c, size) = (Cast::default(), [256, 224]);
        let mut x = 40;
        for i in 0..200 {
            // Il avance par à-coups, touche l'un puis l'autre ; le second disparaît.
            c.pad = [(i % 20 < 12) as i32, 0];
            x += c.pad[0];
            c.sprites = vec![[x, 100, 16, 16, 7], [100, 120, 16, 16, 8], [220, 40, 16, 16, 8], [220, 80, 16, 16, 9]];
            if x < 140 { c.sprites.push([160, 100, 16, 16, 9]) }
            let areas = gather(&c.sprites, size);
            c.track(areas, size, [0, 0]);
            c.actors.iter_mut().for_each(|k| k.drawn = true);
            c.meet();
            if x == 95 && c.pad[0] == 1 { c.felt(true) }
            if x == 97 && c.pad[0] == 1 {
                // Une seule fois peut être un hasard.
                assert!(!c.list(size).any(|k| k.1 == MarkKind::Enemy));
                c.felt(true);
            }
            if x == 141 && c.pad[0] == 1 { c.felt(false); c.felt(false) }
        }
        let l: Vec<_> = c.list(size).collect();
        assert!(l.contains(&([228, 48], MarkKind::Enemy)), "{l:?}");
        // Une seule fois ne suffit pas pour un objet.
        assert!(l.contains(&([228, 88], MarkKind::Person)), "{l:?}");
        c.learn(&[9], 1, 1);
        assert!(c.list(size).any(|k| k == ([228, 88], MarkKind::Item)));
    }

    #[test]
    fn recognizes_the_player_in_a_crowd() {
        let (mut c, size) = (Cast::default(), [256, 224]);
        let play = |c: &mut Cast, sprites: Vec<Sprite>| {
            c.sprites = sprites;
            let areas = gather(&c.sprites, size);
            c.track(areas, size, [0, 0]);
            c.actors.iter_mut().for_each(|k| k.drawn = true);
            c.meet();
        };
        for i in 0..200 {
            // Il obéit ; l'autre se promène.
            c.pad = [(i % 20 < 12) as i32, 0];
            let x = 40 + i / 20 * 12 + (i % 20).min(12);
            play(&mut c, vec![[x, 100, 16, 16, 7], [250 - i, 40, 16, 16, 8]]);
        }
        // Une autre partie : on le connaît déjà, où qu'il soit.
        let mut d = Cast::default();
        c.memory().into_iter().for_each(|(l, v)| d.remember(l, v));
        (0..3).for_each(|_| play(&mut d, vec![[90, 60, 16, 16, 8], [180, 120, 16, 16, 7]]));
        assert_eq!(d.list(size).find(|k| k.1 == MarkKind::Player).map(|k| k.0), Some([188, 128]));
    }

    #[test]
    fn learns_from_a_blinking_player() {
        let (mut c, size) = (Cast::default(), [256, 224]);
        let mut x = 40;
        for i in 0..200 {
            c.pad = [(i % 20 < 12) as i32, 0];
            x += c.pad[0];
            // Touché vers x = 90, il clignote ; un autre, au loin, n'y est pour rien.
            c.sprites = vec![[100, 120, 16, 16, 8], [220, 40, 16, 16, 8], [220, 80, 16, 16, 9]];
            if !(x > 90 && x < 115 && i / 3 % 2 == 0) { c.sprites.push([x, 100, 16, 16, 7]) }
            let areas = gather(&c.sprites, size);
            c.track(areas, size, [0, 0]);
            c.actors.iter_mut().for_each(|k| k.drawn = true);
            c.meet();
        }
        // Un coup le rend suspect, un second le confirme.
        assert_eq!(c.known.get(&8), Some(&[2, 0]));
        assert!(!c.list(size).any(|k| k.1 == MarkKind::Enemy));
        c.blame(&[vec![8]]);
        let l: Vec<_> = c.list(size).collect();
        assert!(l.contains(&([228, 48], MarkKind::Enemy)) && l.contains(&([228, 88], MarkKind::Person)), "{l:?}");
    }

    #[test]
    fn drops_shots_and_messages() {
        assert!(gather(&[[50, 50, 8, 8, 1], [0, 0, 64, 32, 1], [64, 0, 64, 32, 1], [128, 0, 64, 32, 1]], [256, 224]).is_empty());
    }

    #[test]
    fn follows_past_the_screen_edge() {
        let mut p = follow(None, 0, [100, 40]);
        assert_eq!(p, Some([100, 40]));
        // Le joueur avance de 300 points : l'ennemi reste derrière, sans réapparaître devant.
        for i in 1..=100i32 {
            let x = 100 - i * 3;
            p = follow(p, (x < -8) as u8, [x.rem_euclid(256), 40]);
            assert_eq!(p, Some([x, 40]));
        }
        assert_eq!(follow(p, 0xFF, [0, 0]), None);
        assert_eq!(follow(None, 1, [60, 40]), None);
        assert_eq!(follow(None, 1, [231, 40]), Some([-25, 40]));
    }

    #[test]
    fn tells_enemies_from_items() {
        assert_eq!([0x14, 0xA0, 0xF1, 0x97, 0xEE, 0xE8, 0xF8].map(kind),
            [Some(MarkKind::Enemy), Some(MarkKind::Enemy), Some(MarkKind::Enemy), Some(MarkKind::Item), Some(MarkKind::Item), None, None]);
    }
}
