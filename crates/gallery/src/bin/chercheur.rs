//! Trouve tout seul où un jeu range la vie : `chercheur jeux.tsv SORTIE.tsv [filtre]`
//!
//! Un robot joue, avec des moments où il ne touche à rien, et note chaque octet qui baisse.
//! Pour chaque suspect, on revient juste avant sa baisse, on lui donne la plus petite valeur
//! possible et on rejoue les mêmes touches : si rien ne change avant le coup, mais que le coup
//! est devenu mortel, c'était bien la vie. `CODES` : bases de codes, pour se corriger soi-même.
//!
//! Avec une adresse en quatrième colonne de `jeux.tsv`, ne cherche pas : joue d'autres parties
//! et contre-interroge cette seule adresse (voir `confirm`).

use emu_core::cheat::Patch;
use emu_core::{Button, Core, Frame, Input, Media, Region, Settings};
use std::collections::{BTreeMap, HashMap};
use std::hash::{Hash, Hasher};
use std::io::{Read, Write};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

fn load(sys: &str, path: &str, bios: &str) -> Option<Box<dyn Core>> {
    let system = systems::all().find(|s| s.info.id == sys)?;
    let good = |n: &str| system.info.extensions.contains(&n.rsplit('.').next().unwrap_or("").to_lowercase().as_str());
    let mut z = zip::ZipArchive::new(std::fs::File::open(path).ok()?).ok()?;
    let (mut rom, mut name) = (vec![], String::new());
    for i in 0..z.len() {
        let mut f = z.by_index(i).ok()?;
        let n = f.name().ok()?.to_string();
        if good(&n) { f.read_to_end(&mut rom).ok()?; name = n; break }
    }
    let firmware = system.info.firmware.iter().filter_map(|w| {
        std::fs::read_dir(bios).ok()?.flatten().find(|e| w.names.iter().any(|n| e.file_name().to_string_lossy().eq_ignore_ascii_case(n)))
            .and_then(|e| std::fs::read(e.path()).ok()).map(|d| (w.id, d))
    }).collect();
    if rom.is_empty() { return None }
    (system.load)(Media { rom, name, firmware }, &Settings::with_defaults(system.info.settings)).ok()
}

/// Durée d'une partie, et moment où l'on renonce à trouver le jeu derrière les menus.
const LENGTH: usize = 7500;
const GIVE_UP: usize = 3600;

/// Un robot qui sait s'il joue : il essaie de temps en temps droite et gauche, et regarde si
/// l'image s'en éloigne de plus en plus. Sinon, c'est un menu, qu'il explore méthodiquement.
struct Robot {
    seed: u32,
    /// 0 : fonce à droite sans se défendre. 1 : va partout et attaque.
    style: usize,
    playing: bool,
    /// Première image où l'on joue vraiment.
    since: Option<usize>,
    /// Ce qu'on a déjà essayé devant chaque écran.
    tried: HashMap<u64, [u16; 8]>,
    plan: std::collections::VecDeque<Input>,
    failed: usize,
    next_probe: usize,
    idle: usize,
    /// L'image du dernier essai, et combien de fois de suite elle n'a pas changé : on bute.
    last: Option<Shot>,
    stuck: usize,
}
impl Robot {
    fn new(style: usize, seed: u32) -> Self {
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
        far > 0.008 && far > near * 1.2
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
    fn next(&mut self, n: usize, core: &mut dyn Core, f: &Frame) -> Input {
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
                // Le bouton le moins essayé devant cet écran ; à égalité, le plus utile d'abord.
                const MOVES: [Button; 8] = [Start, A, Down, B, Right, Select, Up, Left];
                let t = self.tried.entry(Self::screen(f)).or_default();
                let i = (0..8).min_by_key(|i| t[*i] as usize * 4 + [0, 0, 5, 6, 7, 9, 9, 10][*i]).unwrap_or(0);
                t[i] += 1;
                self.add(6, &[MOVES[i]]);
                self.add(30, &[]);
                // Start a pu lancer le jeu, ou lever une pause : on regarde tout de suite.
                if i == 0 { self.next_probe = n + 36 }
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

/// La mémoire de travail, à la suite, et l'adresse que voit le processeur.
struct Ram { sys: &'static str }
impl Ram {
    fn parts<'a>(&self, c: &'a dyn Core) -> [&'a [u8]; 2] {
        [c.memory(Region::Ram), if matches!(self.sys, "gb" | "gbc" | "gba") { c.memory(Region::High) } else { &[] }]
    }
    fn address(&self, first: usize, i: usize) -> u32 {
        let a = i as u32;
        match self.sys {
            "gb" | "gbc" if i >= first => 0xFF80 + (i - first) as u32,
            "gb" | "gbc" => if a < 0x2000 { 0xC000 + a } else { a >> 12 << 16 | 0xD000 | a & 0xFFF },
            "gba" if i >= first => 0x300_0000 + (i - first) as u32,
            "gba" => 0x200_0000 + a,
            "sms" | "gg" => 0xC000 + a,
            "md" => 0xFF_0000 + a,
            "snes" => 0x7E_0000 + a,
            _ => a,
        }
    }
}

/// Une image réduite, pour comparer deux parties.
fn small(f: &Frame) -> Vec<[u8; 4]> {
    (1..f.height).step_by(3).flat_map(|y| (1..f.width).step_by(3).map(move |x| (x, y))).map(|(x, y)| f.pixels[y * f.width + x]).collect()
}
/// Part de l'image qui diffère.
fn apart(a: &[[u8; 4]], b: &[[u8; 4]]) -> f32 {
    if a.len() != b.len() || a.is_empty() { return 1.0 }
    a.iter().zip(b).filter(|(a, b)| (0..3).any(|n| a[n].abs_diff(b[n]) > 24)).count() as f32 / a.len() as f32
}

/// Une baisse : quand, de combien à combien.
#[derive(Clone, Copy)]
struct Drop { at: u32, frame: u32, from: u8, to: u8 }

/// Un suspect et tout ce qu'on a mesuré sur lui.
struct Found {
    at: usize, style: usize,
    /// Changements, baisses franches, baisses pareilles, baisses sans toucher à rien, retours au plus haut.
    count: u8, drops: usize, same: usize, rest: usize, back: u8,
    first: u8, top: u8, step: u8,
    /// Baisses qui arrivent au même moment quoi que fasse le joueur : un chronomètre.
    clock: u8,
    /// Une retenue de 10 a été vue : le nombre est écrit en décimal.
    ten: bool,
    /// Baisses suivies d'une coupure de l'image, et plus court délai entre deux baisses.
    cut: usize, gap: u32,
    /// Temps entre deux baisses, s'il est toujours le même : un compte à rebours.
    tick: usize,
    /// Pour chaque essai, ce que la valeur change à l'écran avant le coup : points, et cadre.
    shown: Vec<[usize; 5]>,
    /// Pour chaque baisse essayée : écart avant le coup, puis après, en ne laissant que juste
    /// de quoi mourir ; et la même chose en partant de zéro.
    tests: Vec<[f32; 4]>,
    /// La partie normale passe-t-elle par un écran noir juste après ? C'est alors une vie entière.
    dark: bool,
    rank: usize,
    /// De quoi provoquer la mort à nouveau : image du coup, valeur à donner.
    kills: Vec<(usize, u8)>,
}
impl Found {
    fn proofs(&self) -> usize {
        self.tests.iter().filter(|t| fatal(t[0], t[1]) || fatal(t[2], t[3])).count()
    }
}
/// Le calme avant le coup, puis tout change.
fn fatal(before: f32, after: f32) -> bool {
    before <= 2.0 * CALM && after > 0.12 + 3.0 * before
}
/// Les vies, pour chaque baisse essayée : écarts mesurés à zéro, à un, et avec trois de plus.
struct Lives { cut: usize, at: usize, first: u8, drops: usize, count: u8, tests: Vec<[f32; 6]>, shown: [usize; 5] }

const KEEP: usize = 45;
const AFTER: usize = 420;
/// Avant le coup, seul un compteur à l'écran peut changer.
const CALM: f32 = 0.05;

type Shot = Vec<[u8; 4]>;

struct Hunt<'a> { core: &'a mut dyn Core, ram: Ram, first: usize, tape: Vec<Input>, states: Vec<Vec<u8>>, f: Frame, spent: usize }

impl Hunt<'_> {
    fn read(&self, i: usize) -> u8 {
        let [a, b] = self.ram.parts(&*self.core);
        if i < a.len() { a[i] } else { b[i - a.len()] }
    }
    /// Rejoue à partir d'un point gardé, avec une valeur changée au départ. `each` : à chaque image.
    fn replay(&mut self, slot: usize, poke: Option<(usize, u8)>, to: usize, other: usize, each: &mut dyn FnMut(usize, &Self) -> bool) {
        if self.core.load_state(&self.states[slot]).is_err() { return }
        if let Some((i, v)) = poke {
            self.core.set_cheats(&[Patch { addr: self.ram.address(self.first, i), value: v as u16, compare: None, wide: false }]);
        }
        for n in slot * KEEP..to {
            let mut f = std::mem::take(&mut self.f);
            let i = match other {
                1 => Input::default(),
                2 => { let mut i = Input::default(); i.pads[0].set(Button::Left, true); i.pads[0].set(Button::A, n % 40 < 16); i }
                _ => self.tape.get(n).cloned().unwrap_or_default(),
            };
            self.core.run_frame(&i, &mut f);
            self.f = f;
            self.spent += 1;
            if n == slot * KEEP { self.core.set_cheats(&[]) }
            if each(n, self) { break }
        }
        self.core.set_cheats(&[]);
    }
    /// Écart avec la partie normale, avant puis après le coup.
    fn effect(&mut self, slot: usize, poke: (usize, u8), event: usize, base: &BTreeMap<usize, Shot>, full: &Frame, seen: &mut [usize; 5], long: bool) -> [f32; 2] {
        let (mut before, mut after) = (0.0f32, 0.0f32);
        self.replay(slot, Some(poke), event + AFTER, 0, &mut |n, h| {
            // Le jeu recalcule cette case : ce n'est qu'une copie, la changer ne sert à rien.
            if n == slot * KEEP + 4 && n < event && h.read(poke.0) != poke.1 { before = 9.0; return true }
            if n % 10 != 9 { return false }
            if n + 1 == event / 10 * 10 && h.f.pixels.len() == full.pixels.len() {
                let mut b = [0, usize::MAX, usize::MAX, 0, 0];
                for (i, (p, q)) in h.f.pixels.iter().zip(&full.pixels).enumerate() {
                    if p != q {
                        let (x, y) = (i % full.width, i / full.width);
                        b = [b[0] + 1, b[1].min(x), b[2].min(y), b[3].max(x), b[4].max(y)];
                    }
                }
                if b[0] > 0 { *seen = b }
            }
            let Some(b) = base.get(&n) else { return false };
            let d = apart(&small(&h.f), b);
            if n < event { before = before.max(d) } else { after = after.max(d) }
            // Rien n'a bougé longtemps après le coup : cette valeur ne sert à rien ici.
            before > 0.3 || after > 0.6 || !long && n > event + 80 && after == 0.0
        });
        [before, after]
    }
}

/// Deux baisses d'affilée en moins de deux secondes : ce n'est pas une vie.
fn d_far(l: &[Drop]) -> bool {
    l.windows(2).all(|w| w[1].frame > w[0].frame + 120)
}

/// L'image a-t-elle sauté juste après cette baisse, comme après une mort ?
fn near_cut(cuts: &[usize], d: &Drop) -> bool {
    cuts.iter().any(|c| (*c as i64 - d.frame as i64 + 60) as u64 <= 480)
}

fn hunt(core: &mut dyn Core, sys: &'static str, truth: &[u32], style: usize, until: std::time::Instant) -> (Vec<Found>, Vec<Lives>, usize) {
    let ram = Ram { sys };
    let first = ram.parts(core)[0].len();
    let size = first + ram.parts(core)[1].len();
    let (mut last, mut seen) = (vec![0u8; size], false);
    let (mut count, mut top, mut back) = (vec![0u8; size], vec![0u8; size], vec![0u8; size]);
    let mut log: Vec<Drop> = vec![];
    let mut h = Hunt { core, ram, first, tape: vec![], states: vec![], f: Frame::default(), spent: 0 };
    let mut robot = Robot::new(style, style as u32 + 1);
    // On ne regarde la mémoire qu'une fois en jeu.
    let mut from = GIVE_UP;
    let mut still = vec![false; LENGTH];
    // Coupures : l'image change d'un coup, comme après une mort.
    let (mut cuts, mut view): (Vec<usize>, Shot) = (vec![], vec![]);
    for n in 0..LENGTH {
        if n % KEEP == 0 { let s = h.core.save_state(); h.states.push(s) }
        let i = robot.next(n, &mut *h.core, &h.f);
        still[n] = robot.idle > 20;
        from = from.min(robot.since.unwrap_or(GIVE_UP));
        h.tape.push(i.clone());
        h.core.run_frame(&i, &mut h.f);
        // `VUES` : quelques images de la partie, pour voir où le robot en est.
        if n % 1200 == 1199 && let Ok(d) = std::env::var("VUES") {
            let raw: Vec<u8> = h.f.pixels.iter().flat_map(|p| [p[0], p[1], p[2]]).collect();
            _ = image::RgbImage::from_raw(h.f.width as u32, h.f.height as u32, raw).unwrap().save(format!("{d}-{style}-{n}.png"));
        }
        if n >= from && n % 10 == 9 {
            let now = small(&h.f);
            if apart(&now, &view) > 0.6 { cuts.push(n) }
            view = now;
        }
        if n < from || (n - from) % 2 == 1 { continue }
        let mut base = 0;
        for p in h.ram.parts(&*h.core) {
            for (c, (now, old)) in p.chunks(16).zip(last[base..base + p.len()].chunks_mut(16)).enumerate() {
                if now == &old[..] { continue }
                for k in 0..now.len() {
                    if now[k] == old[k] { continue }
                    let i = base + c * 16 + k;
                    if seen {
                        count[i] = count[i].saturating_add(1);
                        if now[k] < old[k] && count[i] < 60 && log.len() < 1_500_000 {
                            log.push(Drop { at: i as u32, frame: n as u32, from: old[k], to: now[k] });
                        }
                        if now[k] > old[k] && now[k] == top[i] { back[i] = back[i].saturating_add(1) }
                    }
                    top[i] = top[i].max(now[k]);
                    old[k] = now[k];
                }
            }
            base += p.len();
        }
        if !seen { top.copy_from_slice(&last) }
        seen = true;
    }
    // Les suspects : peu de changements, et des baisses franches après un moment de calme.
    let mut by: BTreeMap<u32, Vec<Drop>> = BTreeMap::new();
    for d in &log {
        if count[d.at as usize] < 60 { by.entry(d.at).or_default().push(*d) }
    }
    // Une image où tout retombe à la fois est un chargement, pas un coup reçu.
    let mut falling = vec![0u32; LENGTH];
    by.values().flatten().for_each(|d| falling[d.frame as usize] += 1);
    let mut list: Vec<(f32, Found, Vec<Drop>)> = vec![];
    for (at, l) in &by {
        let i = *at as usize;
        let gaps: Vec<u32> = l.windows(2).map(|w| w[1].frame - w[0].frame).collect();
        let mut sorted = gaps.clone();
        sorted.sort();
        let mid = sorted.get(sorted.len() / 2).copied().unwrap_or(0);
        let tick = if gaps.len() >= 4 && gaps.iter().filter(|g| g.abs_diff(mid) <= 4.max(mid / 20)).count() * 4 >= gaps.len() * 3 { mid as usize } else { 0 };
        // Une remise à zéro d'un coup n'est pas une blessure.
        let calm: Vec<Drop> = l.iter().enumerate().filter(|(i, d)| (*i == 0 || d.frame > l[i - 1].frame + 20) && (d.to > 0 || d.from <= 4 || d.from - d.to <= 32)).map(|(_, d)| *d).collect();
        let Some(one) = calm.first() else { continue };
        let step = one.from - one.to;
        let rest = calm.iter().filter(|d| still[d.frame as usize]).count();
        let ten = calm.iter().any(|d| d.from & 15 == 0 && d.from >= 16 && d.to == d.from - 7) && calm.iter().all(|d| d.from & 15 < 10 && d.to & 15 < 10);
        let same = calm.iter().filter(|d| d.from - d.to == step).count();
        // La vie baisse bien plus souvent qu'elle ne remonte ; un dessin animé fait autant des deux.
        let falls = l.len() as f32 / count[i].max(1) as f32;
        let score = calm.len().min(6) as f32 * (falls * 4.0 - 1.8) + same.min(4) as f32 + rest.min(2) as f32 - if one.from > 200 { 4.0 } else { 0.0 } - if step > 40 { 4.0 } else { 0.0 };
        // Au premier coup, la valeur était pleine et ne bougeait pas depuis le début.
        let quiet = calm.iter().filter(|d| falling[d.frame as usize] < 60).count();
        let score = score + if one.from == top[i] && one.from > 1 { 1.5 } else { 0.0 } + if one.to > 0 { 1.0 } else { 0.0 }
            - if quiet * 2 < calm.len() { 3.0 } else { 0.0 } - if top[i] < 2 { 2.0 } else { 0.0 }
            // Des cœurs perdus puis repris, encore et encore, à intervalles humains.
            + if calm.len() >= 4 && mid >= 200 && tick == 0 && falls >= 0.4 && one.to > 0 { 3.0 } else { 0.0 };
        let use_: Vec<Drop> = calm.iter().filter(|d| (d.frame as usize) < LENGTH - 200 && d.frame as usize > from + 30).copied().collect();
        if use_.is_empty() { continue }
        list.push((score, Found { at: i, style, count: count[i], drops: calm.len(), same, rest, back: back[i], first: one.from, top: top[i], step, clock: 0, ten, cut: calm.iter().filter(|d| near_cut(&cuts, d)).count(), gap: sorted.first().copied().unwrap_or(9999), tick, shown: vec![], tests: vec![], dark: false, rank: 0, kills: vec![] }, use_));
    }
    list.sort_by(|a, b| b.0.total_cmp(&a.0));
    let trace = std::env::var_os("TRACE").is_some();
    if trace {
        for a in truth {
            let Some(i) = (0..size).find(|i| h.ram.address(first, *i) == *a) else { println!("  façon {style} : vrai {a:X} hors mémoire"); continue };
            let d = by.get(&(i as u32));
            println!("  façon {style} : vrai {a:X} rang {:?} sur {} ; {} changements, plus haut {}, baisses {:?}", list.iter().position(|l| l.1.at == i), list.len(), count[i], top[i],
                d.map(|d| d.iter().take(8).map(|d| (d.frame, d.from, d.to)).collect::<Vec<_>>()).unwrap_or_default());
        }
    }
    let many: usize = std::env::var("ESSAIS").ok().and_then(|n| n.parse().ok()).unwrap_or(40);
    let falls: Vec<(usize, Vec<Drop>)> = by.iter().filter(|(at, l)| {
        l.len() <= 7 && count[**at as usize] as usize <= l.len() + 2 && l.iter().all(|d| d.from <= 9 && d.from == d.to + 1 && (d.frame as usize) > from + 30)
            && d_far(l)
    }).map(|(at, l)| (*at as usize, l.clone())).collect();
    let mut bases: BTreeMap<(usize, usize), (Frame, BTreeMap<usize, Shot>)> = BTreeMap::new();
    let mut out: Vec<Found> = vec![];
    for (rank, (_, mut k, drops)) in list.into_iter().take(many).enumerate() {
        if std::time::Instant::now() > until { break }
        k.rank = rank;
        // Trois baisses, prises sur toute la partie.
        let picks: Vec<Drop> = if drops.len() <= 3 { drops } else { [0, drops.len() / 2, drops.len() - 1].map(|n| drops[n]).to_vec() };
        for (n, d) in picks.iter().enumerate() {
            let event = d.frame as usize;
            let slot = (event - 16) / KEEP;
            let (full, base) = bases.entry((slot, event / 10)).or_default();
            if base.is_empty() {
                h.replay(slot, None, event + AFTER, 0, &mut |n, h| {
                    if n % 10 == 9 { base.insert(n, small(&h.f)); }
                    if n + 1 == event / 10 * 10 { full.width = h.f.width; full.height = h.f.height; full.pixels.clone_from(&h.f.pixels) }
                    false
                });
            }
            let mut seen = [0; 5];
            if n == 0 {
                k.dark = base.range(event..).any(|(_, p)| p.iter().filter(|c| c[..3].iter().all(|v| *v < 24)).count() * 20 > p.len() * 19);
            }
            let need = d.from - d.to;
            let a = if d.from == need { [0.0; 2] } else { h.effect(slot, (k.at, need), event, base, full, &mut seen, false) };
            // Une case recalculée, ou sans le moindre effet, ne mérite pas de second essai.
            let dead = d.from != need && (a[0] >= 9.0 || a == [0.0; 2] && rank > 5);
            let b = if dead || fatal(a[0], a[1]) { [0.0; 2] } else { h.effect(slot, (k.at, 0), event, base, full, &mut seen, false) };
            k.shown.push(seen);
            k.tests.push([a[0], a[1], b[0], b[1]]);
            if !fatal(a[0], a[1]) && !fatal(b[0], b[1]) {
                // Les mieux classés ont droit à un second essai ; un compte à rebours aussi.
                if n == 0 && rank < 6 { continue }
                break;
            }
            k.kills.push((event, if fatal(a[0], a[1]) { need } else { 0 }));
            if k.kills.len() > 1 { continue }
            // La même baisse, au même instant, quoi que fasse le joueur ?
            let mut same = 0;
            for other in 1..3 {
                let (mut was, mut hit) = (None, false);
                h.replay(slot, None, event + 3, other, &mut |n, h| {
                    let v = h.read(k.at);
                    hit |= was == Some(d.from) && v == d.to && n + 3 > event;
                    was = Some(v);
                    false
                });
                same += hit as u8;
            }
            k.clock += (same == 2) as u8;
        }
        if !k.tests.is_empty() { out.push(k) }
    }
    // Les vies : ce qui perd une unité juste avant une coupure, et finit la partie à zéro.
    let mut lives = vec![];
    let mut falls = falls;
    let near = |l: &[Drop]| l.iter().all(|d| near_cut(&cuts, d));
    falls.sort_by_key(|(at, l)| (!near(l), std::cmp::Reverse(l.len().min(3)), count[*at], *at));
    if trace { println!("  coupures {cuts:?}, vies possibles {:X?}", falls.iter().map(|f| h.ram.address(first, f.0)).collect::<Vec<_>>()) }
    for (at, l) in falls.into_iter().take(many.min(20)) {
        if std::time::Instant::now() > until { break }
        let mut k = Lives { cut: l.iter().filter(|d| near_cut(&cuts, d)).count(), at, first: l[0].from, drops: l.len(), count: count[at], tests: vec![], shown: [0; 5] };
        for d in l.iter().filter(|d| (d.frame as usize) < LENGTH - 100).take(2) {
            let event = d.frame as usize;
            let slot = (event - 16) / KEEP;
            let (full, base) = bases.entry((slot, event / 10)).or_default();
            if base.is_empty() {
                h.replay(slot, None, event + AFTER, 0, &mut |n, h| {
                    if n % 10 == 9 { base.insert(n, small(&h.f)); }
                    if n + 1 == event / 10 * 10 { full.width = h.f.width; full.height = h.f.height; full.pixels.clone_from(&h.f.pixels) }
                    false
                });
            }
            let mut seen = [0; 5];
            let a = h.effect(slot, (at, 0), event, base, full, &mut seen, true);
            let b = if fatal(a[0], a[1]) || d.from == 1 { [0.0; 2] } else { h.effect(slot, (at, 1), event, base, full, &mut seen, true) };
            let good = fatal(a[0], a[1]) || fatal(b[0], b[1]);
            let c = if good { h.effect(slot, (at, d.from + 3), event, base, full, &mut seen, true) } else { [1.0; 2] };
            k.tests.push([a[0], a[1], b[0], b[1], c[0], c[1]]);
            k.shown = seen;
            if !good || c[1] > 0.12 { break }
        }
        if !k.tests.is_empty() { lives.push(k) }
    }
    (out, lives, h.spent)
}

/// Contre-épreuve d'une adresse, sur quatre parties différentes. Colonnes : baisses, essais mortels
/// et réussis, remises au plus haut et celles que le jeu respecte, morts évitées et essayées, baisses
/// qui ne dépendent pas du joueur et essayées, délai médian et part des délais pareils (%), plus haut,
/// remontées, sauts de l'image ; puis les cadres changés à l'écran.
fn confirm(core: &mut dyn Core, sys: &'static str, address: u32) -> String {
    let ram = Ram { sys };
    let first = ram.parts(core)[0].len();
    let size = first + ram.parts(core)[1].len();
    let Some(at) = (0..size).find(|i| ram.address(first, *i) == address) else { return "HORS MEMOIRE".into() };
    let fresh = core.save_state();
    let mut h = Hunt { core, ram, first, tape: vec![], states: vec![], f: Frame::default(), spent: 0 };
    let (mut kill, mut spare, mut save, mut clock) = ([0; 2], [0; 2], [0; 2], [0; 2]);
    let (mut falls, mut top, mut rises, mut gaps, mut boxes, mut moved) = (0, 0, 0, vec![], vec![], 0);
    for style in [2, 3, 4, 5] {
        // Assez de preuves, ou rien à espérer : une valeur qui ne bouge jamais.
        if clock[1] >= 4 || style == 4 && falls == 0 || h.core.load_state(&fresh).is_err() { break }
        (h.tape, h.states) = (vec![], vec![]);
        let mut robot = Robot::new(style & 1, style as u32 + 1);
        let (mut log, mut was): (Vec<Drop>, Option<u8>) = (vec![], None);
        for n in 0..LENGTH {
            if n % KEEP == 0 { let s = h.core.save_state(); h.states.push(s) }
            let i = robot.next(n, &mut *h.core, &h.f);
            h.tape.push(i.clone());
            h.core.run_frame(&i, &mut h.f);
            if n < robot.since.unwrap_or(GIVE_UP) { continue }
            let v = h.read(at);
            if let Some(a) = was {
                if v < a { log.push(Drop { at: at as u32, frame: n as u32, from: a, to: v }) }
                rises += (v > a) as usize;
            }
            top = top.max(v);
            was = Some(v);
        }
        falls += log.len();
        gaps.extend(log.windows(2).map(|w| w[1].frame - w[0].frame));
        let calm: Vec<Drop> = log.iter().enumerate().filter(|(i, d)| (*i == 0 || d.frame > log[i - 1].frame + 20) && (d.frame as usize) < LENGTH - 200).map(|(_, d)| *d).collect();
        let mut picks: Vec<Drop> = if calm.len() <= 3 { calm.clone() } else { [0, calm.len() / 2, calm.len() - 1].map(|n| calm[n]).to_vec() };
        // La mort elle-même : lui rendre toute sa vie doit l'éviter.
        if let Some(d) = calm.iter().find(|d| d.to == 0) && !picks.iter().any(|p| p.frame == d.frame) { picks.push(*d) }
        for d in picks {
            let event = d.frame as usize;
            let slot = (event - 16) / KEEP;
            let (mut full, mut base) = (Frame::default(), BTreeMap::new());
            h.replay(slot, None, event + AFTER, 0, &mut |n, h| {
                if n % 10 == 9 { base.insert(n, small(&h.f)); }
                if n + 1 == event / 10 * 10 { full.width = h.f.width; full.height = h.f.height; full.pixels.clone_from(&h.f.pixels) }
                false
            });
            let (need, mut seen) = (d.from - d.to, [0; 5]);
            if d.to > 0 {
                kill[1] += 1;
                let a = h.effect(slot, (at, need), event, &base, &full, &mut seen, false);
                let good = fatal(a[0], a[1]) || { let b = h.effect(slot, (at, 0), event, &base, &full, &mut seen, false); fatal(b[0], b[1]) };
                kill[0] += good as usize;
            }
            // Le plus haut, puis la même baisse : le jeu compte bien à partir de ce qu'on a écrit.
            if d.from != top {
                let (mut last, mut ok) = (top, false);
                h.replay(slot, Some((at, top)), event + 3, 0, &mut |n, h| {
                    let v = h.read(at);
                    ok |= n + 3 > event && last == top && v == top.saturating_sub(need);
                    last = v;
                    false
                });
                spare = [spare[0] + ok as usize, spare[1] + 1];
                let a = h.effect(slot, (at, top), event, &base, &full, &mut seen, false);
                if d.to == 0 { save = [save[0] + fatal(a[0], a[1]) as usize, save[1] + 1] }
                moved += (a[0] > 2.0 * CALM) as usize;
            }
            boxes.push(seen);
            clock[1] += 1;
            clock[0] += (1..3).all(|other| {
                let (mut was, mut hit) = (None, false);
                h.replay(slot, None, event + 3, other, &mut |n, h| {
                    let v = h.read(at);
                    hit |= was == Some(d.from) && v == d.to && n + 3 > event;
                    was = Some(v);
                    false
                });
                hit
            }) as usize;
        }
    }
    gaps.sort();
    let mid = gaps.get(gaps.len() / 2).copied().unwrap_or(0);
    let even = gaps.iter().filter(|g| g.abs_diff(mid) <= 4.max(mid / 20)).count() * 100 / gaps.len().max(1);
    let two = |a: [usize; 2]| format!("{}/{}", a[0], a[1]);
    format!("{falls}\t{}\t{}\t{}\t{}\t{mid}\t{even}\t{top}\t{rises}\t{moved}\t{}", two(kill), two(spare), two(save), two(clock), boxes.iter().map(|s| s.map(|v| v.to_string()).join("/")).collect::<Vec<_>>().join(";"))
}

fn hints(sys: &str, name: &str) -> Vec<companion::Hint> {
    let (mut hints, mut keep) = (vec![], false);
    let Ok(d) = std::env::var("CODES") else { return hints };
    for s in match sys { "gb" => vec!["gb", "gbc"], "gbc" => vec!["gbc", "gb"], s => vec![s] } {
        for l in std::fs::read_to_string(format!("{d}/{s}.txt")).unwrap_or_default().lines() {
            if let Some(g) = l.strip_prefix('#') {
                keep = companion::key(g) == companion::key(name);
            } else if keep && let Some((n, c)) = l.split_once('\t') && let Ok(patches) = emu_core::cheat::parse(sys, c) {
                hints.push(companion::Hint { name: n.into(), patches });
            }
        }
    }
    hints
}

fn game(line: &str, bios: &str) -> String {
    let c: Vec<&str> = line.split('\t').collect();
    let (sys, name) = (c[0], c[1]);
    let Some(mut core) = load(sys, c[2], bios) else { return format!("{sys}\t{name}\tILLISIBLE\n") };
    let sys = core.info().id;
    if let Some(at) = c.get(3).and_then(|a| u32::from_str_radix(a, 16).ok()) {
        return format!("{}\t{name}\t{at:X}\t{}\n", c[0], confirm(&mut *core, sys, at));
    }
    let t = std::time::Instant::now();
    let limit = std::time::Duration::from_secs(std::env::var("LIMITE").ok().and_then(|n| n.parse().ok()).unwrap_or(90));
    let known: Vec<String> = companion::sources(&*core, name, &hints(sys, name)).1.iter()
        .filter(|w| matches!(w.0, "Énergie" | "Vies" | "Cœurs")).map(|w| format!("{}={:X}:{}", w.0, w.1, w.2)).collect();
    let truth: Vec<u32> = companion::sources(&*core, name, &hints(sys, name)).1.iter().filter(|w| matches!(w.0, "Énergie" | "Vies" | "Cœurs")).map(|w| w.1).collect();
    if std::env::var_os("TRACE").is_some() { println!("{sys} {name} {known:?}") }
    let fresh = core.save_state();
    let first = core.memory(Region::Ram).len();
    let (mut found, mut lives) = (vec![], vec![]);
    let mut looked = 0;
    for style in 0..2 {
        if core.load_state(&fresh).is_err() || t.elapsed() > limit / 2 { break }
        let (f, l, n) = hunt(&mut *core, sys, &truth, style, t + limit);
        looked += n;
        let good = |f: &Found| f.clock == 0 && f.drops >= 2 && f.proofs() >= 2;
        let done = f.iter().any(good);
        found.extend(f);
        lives.extend(l);
        if done { break }
    }
    let ram = Ram { sys };
    let show: Vec<String> = found.iter().map(|f| format!("{:X},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{}", ram.address(first, f.at), f.style, f.rank, f.count, f.drops, f.same, f.rest, f.back, f.first, f.top, f.step, f.clock, f.dark as u8,
        f.tests.iter().map(|t| format!("{:.3}/{:.2}/{:.3}/{:.2}", t[0], t[1], t[2], t[3])).collect::<Vec<_>>().join(";"), f.tick, f.shown.iter().map(|s| s.map(|v| v.to_string()).join("/")).collect::<Vec<_>>().join(";"), f.ten as u8, f.cut, f.gap)).collect();
    let counts: Vec<String> = lives.iter().map(|l| format!("{:X},{},{},{},{},{},{}", ram.address(first, l.at), l.first, l.drops, l.count,
        l.tests.iter().map(|t| t.map(|v| format!("{v:.3}")).join("/")).collect::<Vec<_>>().join(";"), l.shown.map(|v| v.to_string()).join("/"), l.cut)).collect();
    format!("{}\t{name}\tOK\t{:.0}\t{looked}\t{}\t{}\t{}\n", c[0], t.elapsed().as_secs_f32(), known.join(" "), show.join(" "), counts.join(" "))
}

/// Colonnes : console, jeu, état, secondes, images rejouées, ce que disent les codes, puis pour
/// chaque suspect, dans l'ordre des champs de `Found`, ses mesures.
fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let bios = std::env::var("BIOS").unwrap_or_default();
    let text = std::fs::read_to_string(&a[0]).unwrap();
    let lines: Vec<&str> = text.lines().filter(|l| a.get(2).is_none_or(|f| l.contains(f.as_str()))).collect();
    let (next, out) = (AtomicUsize::new(0), Mutex::new(std::fs::File::options().create(true).append(true).open(&a[1]).unwrap()));
    std::thread::scope(|s| for _ in 0..std::env::var("FILS").ok().and_then(|n| n.parse().ok()).unwrap_or(8) {
        s.spawn(|| while let Some(l) = lines.get(next.fetch_add(1, Relaxed)) {
            let r = std::panic::catch_unwind(|| game(l, &bios)).unwrap_or_else(|_| format!("{}\tPLANTAGE\n", l.rsplit_once('\t').unwrap().0));
            out.lock().unwrap().write_all(r.as_bytes()).unwrap();
        });
    });
}
