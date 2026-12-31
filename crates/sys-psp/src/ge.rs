//! La carte graphique : lit les listes d'ordres, place les triangles, et les confie à une équipe qui
//! colorie, chacun ses lignes.

use crate::chip::{Fine as Chip, Place};
use crate::kernel::list;
use crate::four::F4;
use crate::fine::{Fine, Sheet, home};
use crate::mem::Mem;
use emu_core::{Persist, StateIo, crew::{Crew, hands}};
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Default, Clone)]
pub struct List { pub uid: u32, pub pc: u32, pub stall: u32, pub call: u32, pub back: Vec<u32>, pub base: u32, pub offset: u32, pub signal: u32 }
impl Persist for List {
    fn persist(&mut self, s: &mut StateIo) { for v in [&mut self.uid, &mut self.pc, &mut self.stall, &mut self.call, &mut self.base, &mut self.offset, &mut self.signal] { v.persist(s) } list(&mut self.back, s) }
}

/// Une couleur de 16 bits, étendue.
#[inline(always)]
pub fn full(v: u32, format: u32) -> u32 {
    let up5 = |v: u32| { let v = v & 31; v << 3 | v >> 2 };
    match format {
        0 => { let g = v >> 5 & 63; up5(v) | (g << 2 | g >> 4) << 8 | up5(v >> 11) << 16 | 0xFF00_0000 }
        1 => up5(v) | up5(v >> 5) << 8 | up5(v >> 10) << 16 | if v & 0x8000 != 0 { 0xFF00_0000 } else { 0 },
        2 => (v & 15 | (v & 0xF0) << 4 | (v & 0xF00) << 8 | (v & 0xF000) << 12) * 17,
        _ => v,
    }
}
/// Les couleurs, opaques, d'un morceau de 64 octets de l'écran : 32 points, ou 16 en couleurs pleines.
pub fn opened(d: &[u8; 64], format: u32) -> [u32; 32] {
    #[inline(always)]
    fn half(d: &[u8; 64], format: u32) -> [u32; 32] { std::array::from_fn(|i| full(u16::from_le_bytes([d[i * 2], d[i * 2 + 1]]) as u32, format) | 0xFF00_0000) }
    match format {
        0 => half(d, 0),
        1 => half(d, 1),
        2 => half(d, 2),
        _ => std::array::from_fn(|i| if i < 16 { u32::from_le_bytes([d[i * 4], d[i * 4 + 1], d[i * 4 + 2], d[i * 4 + 3]]) | 0xFF00_0000 } else { 0 }),
    }
}
fn small(c: u32, format: u32) -> u32 {
    match format {
        0 => c >> 3 & 31 | (c >> 10 & 63) << 5 | (c >> 19 & 31) << 11,
        1 => c >> 3 & 31 | (c >> 11 & 31) << 5 | (c >> 19 & 31) << 10 | (c >> 31) << 15,
        2 => c >> 4 & 15 | (c >> 12 & 15) << 4 | (c >> 20 & 15) << 8 | (c >> 28) << 12,
        _ => c,
    }
}

/// Lignes gardées d'une image haute dont seul le haut sert.
const TOP: u32 = 288;

pub struct Tex { pub w: u32, pub h: u32, pub px: Vec<u32> }
struct Kept { tex: Arc<Tex>, sum: u64, quick: u64, turn: u32, age: u32 }

#[derive(Clone, Copy, Default)]
pub struct Vert { pub p: [f32; 4], pub uv: [f32; 3], pub c: [f32; 4], pub spec: [f32; 3], pub fog: f32, n: [f32; 3], world: [f32; 3] }

/// Tout ce qui ne change pas pendant un tracé.
/// `texs` : quand l'image posée vient de l'écran, une par exemplaire fin ; `from` : ou la planche de la puce qui la contient, et où.
pub struct Draw { r: [u32; 256], short: bool, pub tex: Option<Arc<Tex>>, texs: Vec<Tex>, pub from: Option<(u32, [u32; 2])>, fine: Option<Arc<Fine>>, pub tris: Vec<[Vert; 3]>, pub rects: Vec<[Vert; 2]>, pub through: bool }

pub struct Ge {
    pub reg: [u32; 256], pub lists: Vec<List>, pub calls: Vec<[u32; 5]>,
    /// Réponses à venir : instant, abonné, sorte, valeur, liste.
    pub due: Vec<[u64; 5]>,
    world: [f32; 12], view: [f32; 12], proj: [f32; 16], tgen: [f32; 12], bones: [f32; 96], at: [u32; 5],
    clut: Vec<u32>, clut_sum: u64, vaddr: u32, iaddr: u32,
    cache: HashMap<(u32, u32, u32, u32, u64), Kept>, epoch: u32, turn: u32,
    crew: Option<Crew<Draw>>, pub drawn: u32, loud: bool,
    /// Le tracé en cours, que les suivants complètent tant que `changed` est faux.
    open: Option<Draw>, changed: bool, spare: Vec<Vert>, mem: Option<Arc<Mem>>, told: u32,
    /// Les zones de la mémoire vidéo où l'équipe dessine : début, fin, pas d'une ligne, et le dernier tracé qui les touche.
    marks: Vec<(u32, u32, u32, u64)>,
    pub fine: Option<Arc<Fine>>,
    /// Laisser voir les pixels des textures, même quand le jeu demande à les adoucir.
    pub blocky: bool,
    /// La puce graphique, si elle se charge de l'image fine ; `fine` ne garde alors que l'écho.
    chip: Option<Box<Chip>>, wish: bool,
}
impl Persist for Ge {
    fn persist(&mut self, s: &mut StateIo) {
        self.reg.persist(s); self.world.persist(s); self.view.persist(s); self.proj.persist(s); self.tgen.persist(s); self.bones.persist(s); self.at.persist(s);
        self.clut.persist(s); self.clut_sum.persist(s); self.vaddr.persist(s); self.iaddr.persist(s);
        list(&mut self.lists, s); list(&mut self.calls, s); list(&mut self.due, s);
    }
}

fn f24(v: u32) -> f32 { f32::from_bits(v << 8) }
fn mul3(v: [f32; 3], m: &[f32], w: f32) -> [f32; 3] { std::array::from_fn(|i| v[0] * m[i] + v[1] * m[3 + i] + v[2] * m[6 + i] + w * m[9 + i]) }
fn dot(a: [f32; 3], b: [f32; 3]) -> f32 { a[0] * b[0] + a[1] * b[1] + a[2] * b[2] }
fn unit(a: [f32; 3]) -> [f32; 3] { let l = dot(a, a).sqrt(); if l > 0.0 { a.map(|v| v / l) } else { [0.0, 0.0, 1.0] } }
fn rgb(v: u32) -> [f32; 3] { [(v & 255) as f32, (v >> 8 & 255) as f32, (v >> 16 & 255) as f32] }

impl Ge {
    pub fn new() -> Self {
        let mut reg = [0; 256];
        (reg[0x9D], reg[0x9F], reg[0xD5], reg[0x16]) = (512, 512, 479 | 271 << 10, 479 | 271 << 10);
        Self {
            reg, lists: vec![], calls: vec![], due: vec![], world: [0.0; 12], view: [0.0; 12], proj: [0.0; 16], tgen: [0.0; 12], bones: [0.0; 96], at: [0; 5],
            blocky: false, clut: vec![0; 512], clut_sum: 0, vaddr: 0, iaddr: 0, cache: HashMap::new(), epoch: 0, turn: 0, crew: None, drawn: 0, open: None, changed: true, spare: vec![], mem: None, told: 0, marks: vec![], fine: None, chip: None, wish: false, loud: std::env::var("PSP_GE").is_ok(),
        }
    }
    /// Attend que l'image montrée soit complète ; la suivante peut continuer pendant ce temps.
    pub fn ready(&mut self, at: u32, bytes: u32) {
        self.settle(at, bytes);
    }
    /// Attend les tracés qui touchent à cette zone de la mémoire vidéo, et eux seuls.
    fn settle(&mut self, at: u32, bytes: u32) {
        self.close();
        let (lo, hi) = (at & 0x1F_FFC0, ((at & 0x1F_FFFF) + bytes + 63) & !63);
        // Une zone qui déborde revient au début.
        let near = |k: &&(u32, u32, u32, u64)| k.0 < hi && lo < k.1 || k.0 + 0x20_0000 < hi || lo + 0x20_0000 < k.1;
        if let (Some(mark), Some(c)) = (self.marks.iter().filter(near).map(|k| k.3).max(), &mut self.crew) && !c.done(mark) { c.wait_for(mark) }
    }
    pub fn finish(&mut self) { self.close(); if let Some(c) = &mut self.crew { c.wait() } }
    pub fn forget(&mut self, m: &Mem) {
        self.cache.clear();
        self.changed = true;
        let n = self.scale();
        (self.fine, self.chip) = (None, None);
        self.refine(n, self.wish, m)
    }
    pub fn scale(&self) -> usize { self.chip.as_ref().map(|c| c.scale as usize).or(self.fine.as_ref().map(|f| f.scale)).unwrap_or(1) }
    pub fn chip(&self) -> bool { self.wish }
    /// L'image montrée, si la puce l'a. `since` : début du calcul de cette image, dont le retard raccourcit l'attente.
    pub fn show(&mut self, m: &Mem, [at, pitch, format, _]: [u32; 4], since: std::time::Instant, out: &mut Vec<[u8; 4]>) -> bool {
        if self.chip.as_ref().is_some_and(|c| c.dead()) { self.finish(); let n = self.scale(); (self.fine, self.chip, self.wish) = (None, None, false); self.refine(n, false, m) }
        let Some(c) = &mut self.chip else { return false };
        let left = std::time::Duration::from_millis(14).saturating_sub(since.elapsed()).min(std::time::Duration::from_millis(3));
        place_vram(at) && c.ask(Some(m), Place { at: at & 0x1F_FFFF, pitch, format, rows: 272 }) && c.take(left, out)
    }
    /// Le jeu vient de choisir l'image à montrer : autant la demander tout de suite.
    pub fn guess(&mut self, [at, pitch, format, _]: [u32; 4]) {
        self.close();
        if let Some(c) = &mut self.chip && place_vram(at) { c.ask(None, Place { at: at & 0x1F_FFFF, pitch, format, rows: 272 }); }
    }
    /// Dessine avec `n` fois plus de points dans chaque sens.
    /// `wish` : par la puce graphique, si elle sait faire.
    pub fn refine(&mut self, n: usize, wish: bool, m: &Mem) {
        if self.scale() == n && self.wish == wish { return }
        self.finish();
        self.changed = true;
        self.wish = wish;
        self.chip = None;
        // L'équipe change de taille selon ce qu'il lui reste à dessiner.
        self.crew = None;
        self.marks.clear();
        self.chip = if wish && n > 1 { Chip::new(n as u32, m).map(Box::new) } else { None };
        self.fine = match &self.chip { Some(c) => Some(c.echo.clone()), None => (n > 1).then(|| Arc::new(Fine::new(n, m))) };
    }

    /// Avance dans les listes prêtes ; rend le temps que cela prend.
    pub fn run(&mut self, m: &Arc<Mem>, now: u64) -> u64 {
        self.turn = self.turn.wrapping_add(1);
        self.changed = true;
        let e = (now / (crate::kernel::MHZ * 16_683)) as u32;
        if e != self.epoch { self.epoch = e; if let Some(c) = &mut self.chip { c.tick(e) } if e % 64 == 0 { self.cache.retain(|_, k| e.abs_diff(k.age) < 120) } }
        let before = self.drawn;
        while !self.lists.is_empty() {
            let mut l = self.lists[0].clone();
            let ended = self.follow(m, &mut l, now);
            if ended { self.lists.remove(0); } else { self.lists[0] = l; break }
        }
        self.close();
        // La liste attend la suite, qui vient souvent aussitôt : réveiller l'équipe pour si peu coûte plus que le dessin.
        if (self.lists.is_empty() || self.drawn.wrapping_sub(self.told) > 30_000) && let Some(c) = &mut self.crew { c.send(); self.told = self.drawn }
        if self.lists.is_empty() && let Some(c) = &mut self.chip && c.busy() { c.flush() }
        200 + (self.drawn - before) as u64 / 8
    }
    fn follow(&mut self, m: &Arc<Mem>, l: &mut List, now: u64) -> bool {
        for _ in 0..4_000_000 {
            if l.stall != 0 && l.pc == l.stall { return false }
            let v = m.r32(l.pc);
            l.pc += 4;
            if self.loud { eprintln!("{:08X} : {v:08X}", l.pc - 4) }
            let (op, a) = ((v >> 24) as usize, v & 0xFF_FFFF);
            let far = |a: u32| ((l.base << 8 & 0xFF00_0000 | a).wrapping_add(l.offset)) & 0x0FFF_FFFF;
            match op {
                0x01 => self.vaddr = far(a),
                0x02 => self.iaddr = far(a),
                0x04 => self.prim(m, a >> 16 & 7, a & 0xFFFF),
                0x05 | 0x06 => self.patch(m, a, op == 6),
                0x08 => l.pc = far(a & !3),
                0x0A => { let to = far(a & !3); l.back.push(l.pc); l.back.push(l.offset); l.pc = to }
                0x0B => { if let (Some(o), Some(pc)) = (l.back.pop(), l.back.pop()) { (l.offset, l.pc) = (o, pc) } }
                0x0C => {
                    let before = m.r32(l.pc.wrapping_sub(8));
                    match before >> 24 {
                        0x0F => { self.due.push([now + 2000, l.call as u64, 1, before as u64 & 0xFFFF, l.pc as u64]); return true }
                        0x0E => {
                            let (how, arg) = (before >> 16 & 255, before & 0xFFFF);
                            let to = arg << 16 | a & 0xFFFF;
                            match how {
                                0x10 | 0x13 => l.pc = if how == 0x10 { to & 0x0FFF_FFFC } else { (l.pc - 8).wrapping_add(to) & 0x0FFF_FFFC },
                                0x11 | 0x14 => { l.back.push(l.pc); l.back.push(l.offset); l.pc = if how == 0x11 { to & 0x0FFF_FFFC } else { (l.pc - 8).wrapping_add(to) & 0x0FFF_FFFC } }
                                0x12 => if let (Some(o), Some(pc)) = (l.back.pop(), l.back.pop()) { (l.offset, l.pc) = (o, pc) },
                                1..=3 => self.due.push([now + 1000, l.call as u64, 0, arg as u64, l.pc as u64]),
                                _ => {}
                            }
                        }
                        _ => return true,
                    }
                }
                0x10 => l.base = a,
                0x13 => l.offset = a << 8,
                0x14 => l.offset = l.pc - 4,
                0x2A | 0x3A | 0x3C | 0x3E | 0x40 => self.at[match op { 0x2A => 0, 0x3A => 1, 0x3C => 2, 0x3E => 3, _ => 4 }] = a & 0x7F,
                0x2B | 0x3B | 0x3D | 0x3F | 0x41 => {
                    let k = match op { 0x2B => 0, 0x3B => 1, 0x3D => 2, 0x3F => 3, _ => 4 };
                    let to: &mut [f32] = match k { 0 => &mut self.bones, 1 => &mut self.world, 2 => &mut self.view, 3 => &mut self.proj, _ => &mut self.tgen };
                    if let Some(c) = to.get_mut(self.at[k] as usize) { *c = f24(a) }
                    self.at[k] += 1;
                }
                0xC4 => self.load_clut(m, a),
                0xEA => { self.reg[op] = a; self.transfer(m, a) }
                _ => if self.reg[op] != a {
                    self.reg[op] = a;
                    // Ce qui ne sert qu'à placer et éclairer les sommets ne change rien au tracé en cours.
                    self.changed |= !matches!(op, 0..=0x14 | 0x17..=0x1B | 0x1D | 0x2A..=0x9B | 0xB0 | 0xB1 | 0xC0 | 0xC1 | 0xCD | 0xCE);
                }
            }
        }
        true
    }

    fn transfer(&mut self, m: &Mem, wide: u32) {
        self.close();
        let r = &self.reg;
        let (src, dst) = (r[0xB2] & 0xFF_FFF0 | r[0xB3] << 8 & 0xFF00_0000, r[0xB4] & 0xFF_FFF0 | r[0xB5] << 8 & 0xFF00_0000);
        let (sw, dw, b) = (r[0xB3] & 0x7F8, r[0xB5] & 0x7F8, if wide & 1 != 0 { 4 } else { 2 });
        let ((sx, sy), (dx, dy), (w, h)) = ((r[0xEB] & 1023, r[0xEB] >> 10 & 1023), (r[0xEC] & 1023, r[0xEC] >> 10 & 1023), ((r[0xEE] & 1023) + 1, (r[0xEE] >> 10 & 1023) + 1));
        for (at, stride, y) in [(src, sw, sy), (dst, dw, dy)] { if place_vram(at) { self.settle(at, (y + h + 1) * stride * b) } }
        let both = self.fine.as_ref().filter(|_| place_vram(src) && place_vram(dst) && self.chip.is_none());
        if let Some(f) = both { f.catch_up(m, (src & 0x1F_FFFF) as usize, ((sy + h) * sw * b) as usize) }
        for y in 0..h {
            let (to, from, n) = (dst + ((dy + y) * dw + dx) * b, src + ((sy + y) * sw + sx) * b, (w * b) as usize);
            m.copy(to, from, n);
            if let Some(f) = both { f.copy(m, (to & 0x1F_FFFF) as usize, (from & 0x1F_FFFF) as usize, n) }
        }
        if let Some(c) = &mut self.chip && place_vram(src) && place_vram(dst) {
            let place = |at: u32, pitch: u32, y: u32, format: u32| Place { at: at & 0x1F_FFFF, pitch, format, rows: y + h };
            for format in if b == 4 { 3..4 } else { 0..3 } { if c.copy(m, place(src, sw, sy, format), place(dst, dw, dy, format), [sx, sy], [dx, dy], [w, h]) { break } }
        }
    }
    fn load_clut(&mut self, m: &Mem, n: u32) {
        let at = self.reg[0xB0] & 0xFF_FFF0 | self.reg[0xB1] << 8 & 0xFF00_0000;
        if place_vram(at) { self.settle(at, 2048) }
        let mut h = 0u64;
        for i in 0..((n & 0x3F) * 8).min(512) { let v = m.r32(at + i * 4); self.clut[i as usize] = v; h = (h ^ v as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15).rotate_left(23) }
        self.changed |= self.clut_sum != h;
        self.clut_sum = h;
    }

    /// Une image de 512 lignes dont ce tracé ne lit que le haut : souvent un décor de la taille de l'écran,
    /// et dessous autre chose qui change sans arrêt.
    fn short(&self, v: &[Vert], through: bool) -> bool {
        let r = &self.reg;
        (r[0xB8] >> 8 & 15) == 9 && v.iter().all(|v| { let y = if through { v.uv[1] } else { v.uv[1] * 512.0 }; v.uv[2] == 1.0 && (0.0..=(TOP - 2) as f32).contains(&y) })
    }
    fn texture(&mut self, m: &Mem, short: bool) -> Option<Arc<Tex>> {
        let r = &self.reg;
        let at = (r[0xA0] & 0xFF_FFF0 | r[0xA8] << 8 & 0x0F00_0000) & 0x0FFF_FFFF;
        let (format, swizzled, pitch) = (r[0xC3] & 15, r[0xC2] & 1 != 0, (r[0xA8] & 0x7FF).max(1));
        let h = if short { TOP } else { 1u32 << (r[0xB8] >> 8 & 15).min(9) };
        if at == 0 { return None }
        let vram = place_vram(at);
        let bits = match format { 0..=2 | 6 => 16, 3 | 7 => 32, 4 => 4, _ => 8 };
        let paletted = (4..8).contains(&format);
        let bytes = match format { 8 => pitch * h / 2, 9 | 10 => pitch * h, _ => pitch * h * bits / 8 };
        if vram { self.settle(at, bytes + 16) }
        let key = (at, format | (swizzled as u32) << 4 | (short as u32) << 5 | pitch << 8, self.reg[0xB8], if paletted { self.reg[0xC5] } else { 0 }, if paletted { self.clut_sum } else { 0 });
        // Tout est vérifié une fois par image ; entre deux, quelques points répartis suffisent.
        let quick = || { let step = (bytes / 32).max(8) & !7; (0..bytes / step).fold(0u64, |q, i| (q ^ m.r64(at + i * step)).wrapping_mul(0x9E37_79B9_7F4A_7C15).rotate_left(29)) };
        if !vram && let Some(k) = self.cache.get_mut(&key) && k.age == self.epoch {
            if k.turn == self.turn { return Some(k.tex.clone()) }
            if k.quick == quick() { k.turn = self.turn; return Some(k.tex.clone()) }
        }
        let sum = m.sum(at, bytes as usize);
        if let Some(k) = self.cache.get_mut(&key) && k.sum == sum { (k.age, k.turn) = (self.epoch, self.turn); return Some(k.tex.clone()) }
        let quick = quick();
        let tex = Arc::new(self.unpack(m.take(at, bytes as usize + 16), if short { TOP } else { 512 }));
        self.cache.insert(key, Kept { tex: tex.clone(), sum, quick, turn: self.turn, age: self.epoch });
        Some(tex)
    }

    /// L'image posée, lue dans chaque exemplaire fin : pour un écran recopié tel quel, qui garde ainsi sa finesse.
    fn textures(&self, m: &Mem) -> Vec<Tex> {
        let r = &self.reg;
        let at = (r[0xA0] & 0xFF_FFF0 | r[0xA8] << 8 & 0x0F00_0000) & 0x0FFF_FFFF;
        let Some(f) = self.fine.as_ref().filter(|_| place_vram(at)) else { return vec![] };
        let bits = match r[0xC3] & 15 { 0..=2 | 6 => 16, 3 | 7 => 32, 4 => 4, _ => 8 };
        let bytes = ((r[0xA8] & 0x7FF).max(1) * (1 << (r[0xB8] >> 8 & 15).min(9)) * bits / 8) as usize + 16;
        let at = (at & 0x1F_FFFF) as usize;
        f.catch_up(m, at, bytes);
        // Partout la même : celle du jeu suffit.
        if f.same(at, bytes) { return vec![] }
        (0..f.scale * f.scale).map(|k| self.unpack(f.take(m, k, at, bytes), 512)).collect()
    }
    /// Déplie une image en couleurs.
    fn unpack(&self, raw: Vec<u8>, rows: u32) -> Tex {
        let r = &self.reg;
        let (format, swizzled, pitch) = (r[0xC3] & 15, r[0xC2] & 1 != 0, (r[0xA8] & 0x7FF).max(1));
        let (w, h) = (1u32 << (r[0xB8] & 15).min(9), 1u32 << (r[0xB8] >> 8 & 15).min(9));
        let bits = match format { 0..=2 | 6 => 16, 3 | 7 => 32, 4 => 4, _ => 8 };
        let row = (pitch * bits / 8) as usize;
        // Rangée par petits blocs de 16 octets sur 8 lignes.
        let raw = if swizzled && format < 8 && row >= 16 {
            let mut o = vec![0u8; raw.len().max(row * (h as usize + 7 & !7))];
            let blocks = row / 16;
            for (i, b) in raw.chunks_exact(16).enumerate() {
                let (block, line) = (i / 8, i % 8);
                let to = (block / blocks * 8 + line) * row + block % blocks * 16;
                if let Some(d) = o.get_mut(to..to + 16) { d.copy_from_slice(b) }
            }
            o
        } else { raw };
        let half = |i: usize| raw.get(i * 2..i * 2 + 2).map_or(0, |b| u16::from_le_bytes([b[0], b[1]]) as u32);
        let word = |i: usize| raw.get(i * 4..i * 4 + 4).map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
        let cf = self.reg[0xC5];
        let color = |i: u32| {
            let i = (i >> (cf >> 2 & 31) & (cf >> 8 & 255) | (cf >> 16 & 31) << 4) as usize;
            if cf & 3 == 3 { self.clut[i & 511] } else { full(self.clut[i / 2 & 511] >> (i % 2 * 16) & 0xFFFF, cf & 3) }
        };
        let mut px = Vec::with_capacity((w * h) as usize);
        for y in 0..h.min(rows) {
            for x in 0..w {
                let i = (y * pitch + x) as usize;
                px.push(match format {
                    0..=2 => full(half(i), format),
                    3 => word(i),
                    4 => { let b = raw.get(i / 2).copied().unwrap_or(0) as u32; color(b >> (i % 2 * 4) & 15) }
                    5 => color(raw.get(i).copied().unwrap_or(0) as u32),
                    6 => color(half(i)),
                    7 => color(word(i)),
                    8..=10 => dxt(&raw, pitch, x, y, format),
                    _ => 0,
                });
            }
        }
        px.resize((w * h) as usize, 0);
        Tex { w, h, px }
    }

    /// Lit `n` sommets et les place.
    fn vertices(&mut self, m: &Mem, n: u32) -> Vec<Vert> {
        let t = self.reg[0x12];
        let size = |k: u32| [0, 1, 2, 4][k as usize & 3];
        let (tt, ct, nt, pt, wt, it) = (t & 3, t >> 2 & 7, t >> 5 & 3, t >> 7 & 3, t >> 9 & 3, t >> 11 & 3);
        let (weights, morphs, through) = (if wt != 0 { (t >> 14 & 7) + 1 } else { 0 }, (t >> 18 & 7) + 1, t >> 23 & 1 != 0);
        let mut at = 0u32;
        let mut most = 1;
        let mut lay = |s: u32, k: u32| { if s == 0 { return 0 } at = (at + s - 1) & !(s - 1); most = most.max(s); let a = at; at += s * k; a };
        let cs = match ct { 0 => 0, 7 => 4, _ => 2 };
        let (ow, ot, oc, on, op) = (lay(size(wt), weights), lay(size(tt), 2), lay(cs, 1), lay(size(nt), 3), lay(size(pt), 3));
        let one = (at + most - 1) & !(most - 1);
        let stride = one * morphs;
        let signed = |a: u32, k: u32, i: u32| match k { 1 => m.r8(a + i) as i8 as f32 / 128.0, 2 => m.r16(a + i * 2) as i16 as f32 / 32768.0, _ => m.rf(a + i * 4) };
        let lit = self.reg[0x17] & 1 != 0 && !through;
        let flat = { let c = rgb(self.reg[0x55]); [c[0], c[1], c[2], (self.reg[0x58] & 255) as f32] };
        let scale = [f24(self.reg[0x48]), f24(self.reg[0x49]), f24(self.reg[0x4A]), f24(self.reg[0x4B])];
        let mut out = std::mem::take(&mut self.spare);
        out.clear();
        // « Seule l'image compte » revient à la teinter de blanc, ce qui a un chemin rapide.
        let white = self.alone();
        let base = self.vaddr;
        let mut seen = [(u32::MAX, u32::MAX); 64];
        for i in 0..n {
            let k = match it { 0 => i, 1 => m.r8(self.iaddr + i) as u32, 2 => m.r16(self.iaddr + i * 2) as u32, _ => m.r32(self.iaddr + i * 4) };
            // Des triangles voisins partagent leurs sommets.
            if it != 0 {
                let (known, at) = seen[k as usize & 63];
                if known == k && let Some(v) = out.get(at as usize).copied() { out.push(v); continue }
                seen[k as usize & 63] = (k, i);
            }
            let mut v = Vert { c: flat, ..Default::default() };
            let (mut pos, mut nor, mut uv, mut col) = ([0f32; 3], [0f32; 3], [0f32; 2], [0f32; 4]);
            for g in 0..morphs {
                let a = base.wrapping_add(k * stride + g * one);
                let f = if morphs == 1 { 1.0 } else { f24(self.reg[0x2C + g as usize]) };
                for j in 0..3 {
                    pos[j] += f * if through { match pt { 1 => m.r8(a + op + j as u32) as i8 as f32, 2 => { let h = m.r16(a + op + j as u32 * 2); if j == 2 { h as f32 } else { h as i16 as f32 } } _ => m.rf(a + op + j as u32 * 4) } } else { signed(a + op, pt, j as u32) };
                    if nt != 0 { nor[j] += f * signed(a + on, nt, j as u32) }
                }
                for j in 0..2 {
                    uv[j] += f * match tt { 0 => 0.0, 1 => m.r8(a + ot + j as u32) as f32 / if through { 1.0 } else { 128.0 }, 2 => m.r16(a + ot + j as u32 * 2) as f32 / if through { 1.0 } else { 32768.0 }, _ => m.rf(a + ot + j as u32 * 4) };
                }
                if ct != 0 { let c = if ct == 7 { m.r32(a + oc) } else { full(m.r16(a + oc) as u32, ct & 3) }; for j in 0..4 { col[j] += f * (c >> (j * 8) & 255) as f32 } }
            }
            if ct != 0 { v.c = col }
            if white { v.c = [255.0; 4] }
            if through { v.p = [pos[0], pos[1], pos[2], 1.0]; v.uv = [uv[0], uv[1], 1.0]; v.fog = 1.0; out.push(v); continue }
            if weights > 0 {
                let a = base.wrapping_add(k * stride + ow);
                let (mut p2, mut n2) = ([0f32; 3], [0f32; 3]);
                for j in 0..weights {
                    let w = match wt { 1 => m.r8(a + j) as f32 / 128.0, 2 => m.r16(a + j * 2) as f32 / 32768.0, _ => m.rf(a + j * 4) };
                    if w == 0.0 { continue }
                    let b = &self.bones[j as usize * 12..][..12];
                    let (p, n) = (mul3(pos, b, 1.0), mul3(nor, b, 0.0));
                    for x in 0..3 { p2[x] += p[x] * w; n2[x] += n[x] * w }
                }
                (pos, nor) = (p2, n2);
            }
            if self.reg[0x51] & 1 != 0 { nor = nor.map(|x| -x) }
            let world = mul3(pos, &self.world, 1.0);
            let normal = unit(mul3(nor, &self.world, 0.0));
            if lit { self.light(&mut v, world, normal, ct != 0); if white { v.c = [255.0; 4] } }
            let eye = mul3(world, &self.view, 1.0);
            v.fog = if self.reg[0x1F] & 1 != 0 { ((eye[2] + f24(self.reg[0xCD])) * f24(self.reg[0xCE])).clamp(0.0, 1.0) } else { 1.0 };
            v.p = std::array::from_fn(|j| eye[0] * self.proj[j] + eye[1] * self.proj[4 + j] + eye[2] * self.proj[8 + j] + self.proj[12 + j]);
            v.uv = match self.reg[0xC0] & 3 {
                1 => { let s = match self.reg[0xC0] >> 8 & 3 { 0 => pos, 1 => [uv[0], uv[1], 0.0], 2 => unit(nor), _ => nor }; mul3(s, &self.tgen, 1.0) }
                2 => {
                    let l = |k: u32| { let k = (k & 3) as usize * 3; unit(std::array::from_fn(|j| f24(self.reg[0x63 + k + j]))) };
                    let s = self.reg[0xC1];
                    [(1.0 + dot(l(s), normal)) / 2.0, (1.0 + dot(l(s >> 8), normal)) / 2.0, 1.0]
                }
                _ => [uv[0] * scale[0] + scale[2], uv[1] * scale[1] + scale[3], 1.0],
            };
            out.push(v);
        }
        if it != 0 { self.iaddr += n * [0, 1, 2, 4][it as usize] } else { self.vaddr += n * stride }
        out
    }
    /// La couleur vient entièrement de l'image posée.
    fn alone(&self) -> bool { let r = &self.reg; r[0x1E] & 1 != 0 && r[0xD3] & 1 == 0 && r[0xC9] & 0x107 == 0x103 && (r[0xA0] & 0xFF_FFF0 | r[0xA8] << 8 & 0x0F00_0000) != 0 }
    fn light(&self, v: &mut Vert, world: [f32; 3], n: [f32; 3], colored: bool) {
        let (r, up) = (&self.reg, if colored { self.reg[0x53] } else { 0 });
        let own = [v.c[0], v.c[1], v.c[2]];
        let (amb, dif, spe) = (if up & 1 != 0 { own } else { rgb(r[0x55]) }, if up & 2 != 0 { own } else { rgb(r[0x56]) }, if up & 4 != 0 { own } else { rgb(r[0x57]) });
        let alpha = if up & 1 != 0 { v.c[3] } else { (r[0x58] & 255) as f32 };
        let (e, ga) = (rgb(r[0x54]), rgb(r[0x5C]));
        let (mut c, mut s): ([f32; 3], [f32; 3]) = (std::array::from_fn(|i| e[i] + ga[i] * amb[i] / 255.0), [0.0; 3]);
        for k in 0..4 {
            if r[0x18 + k] & 1 == 0 { continue }
            let (kind, how) = (r[0x5F + k] >> 8 & 3, r[0x5F + k] & 3);
            let get = |b: usize| -> [f32; 3] { std::array::from_fn(|j| f24(r[b + k * 3 + j])) };
            let mut l = get(0x63);
            let mut f = 1.0;
            if kind != 0 {
                l = std::array::from_fn(|i| l[i] - world[i]);
                let d = dot(l, l).sqrt();
                let a = get(0x7B);
                f = (1.0 / (a[0] + a[1] * d + a[2] * d * d)).clamp(0.0, 1.0);
            }
            let l = unit(l);
            if kind == 2 {
                let c = -dot(unit(get(0x6F)), l);
                f *= if c >= f24(r[0x8B + k]) { c.max(0.0).powf(f24(r[0x87 + k])) } else { 0.0 };
            }
            let mut d = dot(l, n);
            if how == 2 { d = d.max(0.0).powf(f24(r[0x5B])) }
            let (la, ld, ls) = (rgb(r[0x8F + k * 3]), rgb(r[0x90 + k * 3]), rgb(r[0x91 + k * 3]));
            for i in 0..3 { c[i] += f * (la[i] * amb[i] + ld[i] * dif[i] * d.max(0.0)) / 255.0 }
            if how == 1 && d >= 0.0 {
                let h = unit([l[0], l[1], l[2] + 1.0]);
                let p = dot(h, n).max(0.0).powf(f24(r[0x5B]));
                for i in 0..3 { s[i] += f * ls[i] * spe[i] * p / 255.0 }
            }
        }
        let apart = r[0x5E] & 1 != 0;
        for i in 0..3 { v.c[i] = if apart { c[i].min(255.0) } else { (c[i] + s[i]).min(255.0) }; if apart { v.spec[i] = s[i].min(255.0) } }
        v.c[3] = (alpha * (r[0x5D] & 255) as f32 / 255.0).min(255.0);
    }

    fn prim(&mut self, m: &Arc<Mem>, kind: u32, n: u32) {
        let v = self.vertices(m, n);
        self.shapes(m, kind, &v);
        self.spare = v;
    }
    fn shapes(&mut self, m: &Arc<Mem>, kind: u32, v: &[Vert]) {
        let through = self.reg[0x12] >> 23 & 1 != 0;
        // Des milliers de petits tracés se suivent souvent sans rien changer : ils n'en font qu'un.
        let short = self.short(v, through);
        let more = !self.changed && self.open.as_ref().is_some_and(|d| d.through == through && (short || !d.short) && if (3..6).contains(&kind) { d.rects.is_empty() } else { d.tris.is_empty() });
        let (mut tris, mut rects) = match &mut self.open { Some(d) if more => (std::mem::take(&mut d.tris), std::mem::take(&mut d.rects)), _ => (vec![], vec![]) };
        let (t0, r0) = (tris.len(), rects.len());
        let flat = self.reg[0x50] & 1 == 0;
        let mut add = |ge: &Self, a: Vert, b: Vert, c: Vert, turn: bool| {
            let mut t = [a, b, c];
            if flat { for i in 0..2 { (t[i].c, t[i].spec) = (c.c, c.spec) } }
            ge.clip(t, through, turn, &mut tris);
        };
        match kind {
            3 => for t in v.as_chunks::<3>().0 { add(self, t[0], t[1], t[2], false) },
            4 => for (i, t) in v.windows(3).enumerate() { add(self, t[0], t[1], t[2], i % 2 == 1) },
            5 => for t in v.get(1..).unwrap_or(&[]).windows(2) { add(self, v[0], t[0], t[1], false) },
            6 => for t in v.as_chunks::<2>().0 {
                let mut t = *t;
                (t[0].c, t[0].spec) = (t[1].c, t[1].spec);
                if !through { let ok = t.iter().all(|v| v.p[3] > 0.0); if !ok { continue } t = t.map(|v| self.screen(v)) }
                rects.push(t);
            },
            0 | 1 | 2 => {
                let line = |a: Vert, b: Vert, rects: &mut Vec<[Vert; 2]>, ge: &Self| {
                    let (a, b) = if through { (a, b) } else if a.p[3] > 0.0 && b.p[3] > 0.0 { (ge.screen(a), ge.screen(b)) } else { return };
                    let n = (a.p[0] - b.p[0]).abs().max((a.p[1] - b.p[1]).abs()).min(1000.0) as i32;
                    for i in 0..=n { let v = mix(&a, &b, i as f32 / n.max(1) as f32); let mut e = v; (e.p[0], e.p[1]) = (v.p[0].floor() + 1.0, v.p[1].floor() + 1.0); let mut s = v; (s.p[0], s.p[1]) = (v.p[0].floor(), v.p[1].floor()); rects.push([s, e]) }
                };
                match kind { 0 => for a in v { line(*a, *a, &mut rects, self) }, 1 => for t in v.as_chunks::<2>().0 { line(t[0], t[1], &mut rects, self) }, _ => for t in v.windows(2) { line(t[0], t[1], &mut rects, self) } }
            }
            _ => {}
        }
        for t in &tris[t0..] { self.drawn += ((t[1].p[0] - t[0].p[0]) * (t[2].p[1] - t[0].p[1]) - (t[2].p[0] - t[0].p[0]) * (t[1].p[1] - t[0].p[1])).abs().min(260_000.0) as u32 / 2 }
        for t in &rects[r0..] { self.drawn += ((t[1].p[0] - t[0].p[0]) * (t[1].p[1] - t[0].p[1])).abs().min(130_000.0) as u32 }
        if more { if let Some(d) = &mut self.open { (d.tris, d.rects) = (tris, rects) } return }
        if tris.is_empty() && rects.is_empty() { return }
        self.close();
        let tex = if self.reg[0x1E] & 1 != 0 && self.reg[0xD3] & 1 == 0 { self.texture(m, short) } else { None };
        // Un écran recopié point pour point garde sa finesse.
        let plain = tex.as_ref().is_some_and(|t| match (tris.first(), rects.first()) { (Some(t3), _) => level(&slopes(t3, t, through)), (_, Some(q)) => { let [w, h] = [0, 1].map(|i| (q[1].p[i] - q[0].p[i]).abs()); let k = |v: &Vert, i: usize| if through { v.uv[i] } else { v.uv[i] / v.uv[2] * [t.w, t.h][i] as f32 }; near((k(&q[1], 0) - k(&q[0], 0)).abs() / w, 1.0) && near((k(&q[1], 1) - k(&q[0], 1)).abs() / h, 1.0) } _ => false });
        let texs = if plain && self.chip.is_none() { self.textures(m) } else { vec![] };
        let r = &self.reg;
        let at = (r[0xA0] & 0xFF_FFF0 | r[0xA8] << 8 & 0x0F00_0000) & 0x0FFF_FFFF;
        let from = match &mut self.chip {
            Some(c) if tex.is_some() && place_vram(at) && r[0xC3] & 15 < 4 && r[0xC2] & 1 == 0 => c.source(m, Place { at: at & 0x1F_FFFF, pitch: (r[0xA8] & 0x7FF).max(1), format: r[0xC3] & 3, rows: 1 << (r[0xB8] >> 8 & 15).min(9) }),
            _ => None,
        };
        let mut r = self.reg;
        if self.alone() { r[0xC9] &= !7 }
        // Au choix du joueur, pour le décor seulement : textes et menus restent tels quels.
        if self.blocky && !through { r[0xC6] &= !0x100 }
        let d = Draw { r, short, tex, texs, from, fine: self.fine.clone(), tris, rects, through };
        if self.loud { eprintln!("regs {:X?}", [0x20usize, 0x21, 0x22, 0x23, 0x24, 0x27, 0xDB, 0xDE, 0xDC, 0xE0, 0xE1, 0xE8, 0xE9, 0xC9, 0xC5, 0xD8, 0xD4, 0xD5, 0x15, 0x16].map(|i| (i, d.r[i]))); eprintln!("trace {kind} {} tri {} rect, sommets {:06X}, image {:?} {:X} {}x{} pas {} sorte {} mode {:X}, vers {:X} f{} z{:X}, mélange {:X} clair {:X}, {:?}", d.tris.len(), d.rects.len(), d.r[0x12], d.r[0xA0], d.r[0xA8], 1 << (d.r[0xB8] & 15), 1 << (d.r[0xB8] >> 8 & 15), d.r[0xA8] & 0x7FF, d.r[0xC3], d.r[0xC2], d.r[0x9C], d.r[0xD2], d.r[0x9E], d.r[0xDF], d.r[0xD3], d.rects.first().map(|r| r.map(|v| (v.p, v.uv, v.c))).or(d.tris.first().map(|r| [r[0], r[1]].map(|v| (v.p, v.uv, v.c))))) }
        // Une image prise dans l'écran peut changer d'un tracé à l'autre : on la relit chaque fois.
        self.changed = d.tex.is_some() && place_vram((self.reg[0xA0] & 0xFF_FFF0 | self.reg[0xA8] << 8 & 0x0F00_0000) & 0x0FFF_FFFF);
        self.mem.get_or_insert_with(|| m.clone());
        self.open = Some(d);
    }
    /// Confie le tracé en cours à l'équipe.
    fn close(&mut self) {
        let (Some(d), Some(m)) = (self.open.take(), self.mem.clone()) else { return };
        if self.chip.is_some() {
            let l = look(Sheet::own(&m), &d);
            // La puce repart de ce que montre la mémoire du jeu : l'équipe doit y avoir fini.
            if self.chip.as_mut().is_some_and(|c| c.waits(&l)) {
                let (rows, size) = (l.y[1].max(1) as u32, if l.ff == 3 { 4 } else { 2 });
                self.settle(l.fb, rows * l.fw * size);
                self.settle(l.zb, rows * l.zw * 2);
            }
            if let Some(c) = &mut self.chip { c.add(&m, &d, &l) }
        }
        // Où ce tracé écrit : ses couleurs, et sa profondeur s'il s'en sert.
        let r = &d.r;
        let corner = |a: usize, b: usize, k: u32| (r[a] >> k & 1023).min(r[b] >> k & 1023) + 1;
        let (right, low) = (corner(0xD5, 0x16, 0), corner(0xD5, 0x16, 10));
        let zone = |at: u32, line: u32, size: u32| { let (lo, line) = (at & 0x1F_FFF0, (line & 0x7FC).max(4) * size); (lo, lo + (low - 1) * line + right.max(line / size) * size, line) };
        let deep = if r[0xD3] & 1 != 0 { r[0xD3] >> 10 & 1 != 0 } else { r[0x23] & 1 != 0 };
        let zones = [Some(zone(r[0x9C], r[0x9D], if r[0xD2] & 3 == 3 { 4 } else { 2 })), deep.then(|| zone(r[0x9E], r[0x9F], 2))];
        let n = if self.chip.is_some() { 3 } else { 6 };
        let crew = self.crew.get_or_insert_with(|| { let m = m.clone(); Crew::new(hands(n), Arc::new(move |k, n, d: &Draw| paint(&m, d, k as i32, n as i32))) });
        // Deux tracés rangés de la même façon se partagent les mêmes lignes et se suivent tout seuls ; les autres doivent s'attendre.
        let apart = zones.iter().flatten().any(|z| self.marks.iter().any(|k| (k.0, k.2) != (z.0, z.2) && (k.0 < z.1 && z.0 < k.1 || k.0 + 0x20_0000 < z.1 || z.0 + 0x20_0000 < k.1) && !crew.done(k.3)));
        crew.push(d, apart);
        let mark = crew.mark();
        if self.marks.len() > 24 { self.marks.retain(|k| !crew.done(k.3)) }
        for z in zones.into_iter().flatten() { match self.marks.iter_mut().find(|k| (k.0, k.2) == (z.0, z.2)) { Some(k) => (k.1, k.3) = (if crew.done(k.3) { z.1 } else { k.1.max(z.1) }, mark), None => self.marks.push((z.0, z.1, z.2, mark)) } }
        // Assez de travail pour occuper l'équipe : elle commence sans attendre la fin de la liste.
        if self.drawn.wrapping_sub(self.told) > 24_000 { crew.send(); self.told = self.drawn }
    }
    fn screen(&self, mut v: Vert) -> Vert {
        let r = &self.reg;
        let w = 1.0 / v.p[3];
        v.p = [
            v.p[0] * w * f24(r[0x42]) + f24(r[0x45]) - (r[0x4C] & 0xFFFF) as f32 / 16.0,
            v.p[1] * w * f24(r[0x43]) + f24(r[0x46]) - (r[0x4D] & 0xFFFF) as f32 / 16.0,
            (v.p[2] * w * f24(r[0x44]) + f24(r[0x47])).clamp(0.0, 65535.0), w,
        ];
        v
    }
    fn clip(&self, t: [Vert; 3], through: bool, turn: bool, out: &mut Vec<[Vert; 3]>) {
        let mut push = |t: [Vert; 3]| {
            let a = (t[1].p[0] - t[0].p[0]) * (t[2].p[1] - t[0].p[1]) - (t[2].p[0] - t[0].p[0]) * (t[1].p[1] - t[0].p[1]);
            if a == 0.0 || !a.is_finite() { return }
            if !through && self.reg[0x1D] & 1 != 0 && self.reg[0xD3] & 1 == 0 && ((a > 0.0) != turn) != (self.reg[0x9B] & 1 != 0) { return }
            out.push(if a > 0.0 { t } else { [t[0], t[2], t[1]] });
        };
        if through { return push(t) }
        let side = |v: &Vert| v.p[3] + v.p[2] - v.p[3].abs() * 1e-6;
        let ok = t.map(|v| side(&v) > 0.0 && v.p[3] > 1e-6);
        if ok == [true; 3] { return push(t.map(|v| self.screen(v))) }
        if ok == [false; 3] { return }
        let mut poly = vec![];
        for i in 0..3 {
            let (a, b) = (&t[i], &t[(i + 1) % 3]);
            if ok[i] { poly.push(*a) }
            if ok[i] != ok[(i + 1) % 3] { let (x, y) = (side(a), side(b)); let v = mix(a, b, x / (x - y)); if v.p[3] > 1e-6 { poly.push(v) } }
        }
        let poly: Vec<Vert> = poly.into_iter().map(|v| self.screen(v)).collect();
        for i in 2..poly.len() { push([poly[0], poly[i - 1], poly[i]]) }
    }

    /// Surfaces courbes, découpées en petits carrés.
    fn patch(&mut self, m: &Arc<Mem>, a: u32, spline: bool) {
        let (nu, nv) = ((a & 255) as usize, (a >> 8 & 255) as usize);
        if nu < 4 || nv < 4 { return }
        let v = self.vertices(m, (nu * nv) as u32);
        let (du, dv) = ((self.reg[0x36] & 127).clamp(1, 16) as usize, (self.reg[0x36] >> 8 & 127).clamp(1, 16) as usize);
        let basis = |t: f32| -> [f32; 4] { let s = 1.0 - t; if spline { [s * s * s / 6.0, (3.0 * t * t * t - 6.0 * t * t + 4.0) / 6.0, (-3.0 * t * t * t + 3.0 * t * t + 3.0 * t + 1.0) / 6.0, t * t * t / 6.0] } else { [s * s * s, 3.0 * t * s * s, 3.0 * t * t * s, t * t * t] } };
        let step = if spline { 1 } else { 3 };
        let mut out = vec![];
        for pv in (0..=nv - 4).step_by(step) {
            for pu in (0..=nu - 4).step_by(step) {
                let grid: Vec<Vert> = (0..=dv).flat_map(|j| (0..=du).map(move |i| (i, j))).map(|(i, j)| {
                    let (bu, bv) = (basis(i as f32 / du as f32), basis(j as f32 / dv as f32));
                    let mut o = Vert::default();
                    for y in 0..4 { for x in 0..4 {
                        let (s, w) = (&v[(pv + y) * nu + pu + x], bu[x] * bv[y]);
                        for k in 0..4 { o.p[k] += s.p[k] * w; o.c[k] += s.c[k] * w }
                        for k in 0..3 { o.uv[k] += s.uv[k] * w; o.spec[k] += s.spec[k] * w }
                        o.fog += s.fog * w;
                    } }
                    if self.reg[0x12] & 3 == 0 { o.uv = [(pu / step) as f32 + i as f32 / du as f32, (pv / step) as f32 + j as f32 / dv as f32, 1.0] }
                    o
                }).collect();
                for j in 0..dv { for i in 0..du { let q = j * (du + 1) + i; out.extend([grid[q], grid[q + 1], grid[q + du + 1], grid[q + 1], grid[q + du + 2], grid[q + du + 1]]) } }
            }
        }
        self.shapes(m, 3, &out);
    }
}
fn place_vram(a: u32) -> bool { (0x0400_0000..0x0480_0000).contains(&(a & 0x0FFF_FFFF)) }

fn mix(a: &Vert, b: &Vert, t: f32) -> Vert {
    let l = |x: f32, y: f32| x + (y - x) * t;
    Vert { p: std::array::from_fn(|i| l(a.p[i], b.p[i])), uv: std::array::from_fn(|i| l(a.uv[i], b.uv[i])), c: std::array::from_fn(|i| l(a.c[i], b.c[i])), spec: std::array::from_fn(|i| l(a.spec[i], b.spec[i])), fog: l(a.fog, b.fog), ..*a }
}

fn dxt(d: &[u8], pitch: u32, x: u32, y: u32, format: u32) -> u32 {
    let size = if format == 8 { 8 } else { 16 };
    let b = ((y / 4) * (pitch / 4) + x / 4) as usize * size;
    let Some(b) = d.get(b..b + size) else { return 0 };
    let h = |i: usize| b[i] as u32 | (b[i + 1] as u32) << 8;
    let (c0, c1, k) = (h(4), h(6), b[(y & 3) as usize] >> ((x & 3) * 2) & 3);
    // Le rouge est en haut : l'ordre inverse des autres images de la console.
    let up = |v: u32| { let f = full(v, 0); [f >> 16 & 255, f >> 8 & 255, f & 255] };
    let (a, z) = (up(c0), up(c1));
    let clear = format == 8 && c0 <= c1;
    let c: [u32; 3] = std::array::from_fn(|i| match k { 0 => a[i], 1 => z[i], 2 => if clear { (a[i] + z[i]) / 2 } else { (a[i] * 2 + z[i]) / 3 }, _ => if clear { 0 } else { (a[i] + z[i] * 2) / 3 } });
    let alpha = match format {
        8 => if clear && k == 3 { 0 } else { 255 },
        9 => (h(8 + (y & 3) as usize * 2) >> ((x & 3) * 4) & 15) * 17,
        _ => {
            let bits = (0..6).fold(0u64, |v, i| v | (b[8 + i] as u64) << (i * 8));
            let (a0, a1, k) = (b[14] as u32, b[15] as u32, (bits >> (((y & 3) * 4 + (x & 3)) * 3) & 7) as u32);
            match k { 0 => a0, 1 => a1, _ if a0 > a1 => (a0 * (8 - k) + a1 * (k - 1)) / 7, 6 => 0, 7 => 255, _ => (a0 * (6 - k) + a1 * (k - 1)) / 5 }
        }
    };
    c[0] | c[1] << 8 | c[2] << 16 | alpha << 24
}

/// Ce qu'il faut savoir pour colorier, tiré des registres.
#[derive(Clone, Copy)]
pub struct Look<'a> {
    m: Sheet, r: &'a [u32; 256], tex: Option<&'a Tex>, pub fb: u32, pub fw: u32, pub ff: u32, pub zb: u32, pub zw: u32, pub x: [i32; 2], pub y: [i32; 2],
    pub clear: bool, pub ztest: u32, pub zwrite: bool, pub linear: bool, pub wrap: [bool; 2], pub func: u32, pub tex_alpha: bool, pub double: bool, pub env: [f32; 3],
    pub atest: Option<[u32; 3]>, pub blend: Option<[u32; 3]>, pub fix: [[f32; 3]; 2], pub fog: Option<[f32; 3]>, pub stencil: Option<[u32; 3]>, pub ops: [u32; 3], pub keep: u32, pub ctest: Option<[u32; 3]>, dither: bool,
}
const ROWS: i32 = 8;

fn look(m: Sheet, d: &Draw) -> Look<'_> {
    let r = &d.r;
    let on = |i: usize| r[i] & 1 != 0;
    let clear = on(0xD3);
    let xy = |v: u32| [(v & 1023) as i32, (v >> 10 & 1023) as i32];
    let (s0, s1, r0, r1) = (xy(r[0xD4]), xy(r[0xD5]), xy(r[0x15]), xy(r[0x16]));
    Look {
        m, r, tex: d.tex.as_deref(), fb: 0x0400_0000 | r[0x9C] & 0x1F_FFF0, fw: (r[0x9D] & 0x7FC).max(4), ff: r[0xD2] & 3, zb: 0x0400_0000 | r[0x9E] & 0x1F_FFF0, zw: (r[0x9F] & 0x7FC).max(4),
        x: [s0[0].max(r0[0]), s1[0].min(r1[0]) + 1], y: [s0[1].max(r0[1]), s1[1].min(r1[1]) + 1], clear,
        ztest: if clear { 1 } else if on(0x23) { r[0xDE] & 7 } else { 1 }, zwrite: if clear { r[0xD3] >> 10 & 1 != 0 } else { on(0x23) && !on(0xE7) },
        linear: r[0xC6] >> 8 & 1 != 0, wrap: [r[0xC7] & 1 == 0, r[0xC7] >> 8 & 1 == 0], func: r[0xC9] & 7, tex_alpha: r[0xC9] >> 8 & 1 != 0, double: r[0xC9] >> 16 & 1 != 0, env: rgb(r[0xCA]),
        atest: (on(0x22) && !clear).then(|| [r[0xDB] & 7, r[0xDB] >> 8 & 255, r[0xDB] >> 16 & 255]),
        blend: (on(0x21) && !clear).then(|| [r[0xDF] & 15, r[0xDF] >> 4 & 15, r[0xDF] >> 8 & 7]), fix: [rgb(r[0xE0]), rgb(r[0xE1])],
        fog: (on(0x1F) && !clear && !d.through).then(|| rgb(r[0xCF])),
        stencil: (on(0x24) && !clear).then(|| [r[0xDC] & 7, r[0xDC] >> 8 & 255, r[0xDC] >> 16 & 255]), ops: [r[0xDD] & 7, r[0xDD] >> 8 & 7, r[0xDD] >> 16 & 7],
        keep: if clear { (if r[0xD3] >> 8 & 1 != 0 { 0 } else { 0xFF_FFFF }) | if r[0xD3] >> 9 & 1 != 0 { 0 } else { 0xFF00_0000 } } else { r[0xE8] & 0xFF_FFFF | r[0xE9] << 24 },
        ctest: (on(0x27) && !clear).then(|| [r[0xD8] & 3, r[0xD9], r[0xDA]]), dither: on(0x20) && r[0xD2] & 3 != 3,
    }
}
fn paint(m: &Mem, d: &Draw, k: i32, n: i32) {
    let l = look(Sheet::own(m), d);
    let clear = l.clear;
    // Les tracés les plus courants ont leur version, sans les questions dont la réponse est connue.
    let bare = l.tex.is_none();
    if l.keep == !0 && !l.zwrite && !clear { return }
    let plain = (bare || l.func == 0) && l.stencil.is_none_or(|s| (l.ops[0] == 0 || s[0] == 1) && (l.ops[1] == 0 || l.ztest == 1)) && l.ctest.is_none() && !clear && !(l.dither && l.stencil.is_some())
        && (l.keep == 0 || l.keep == !0 || l.keep == 0xFF00_0000 && l.stencil.is_none())
        && d.tris.iter().all(|t| t.iter().all(|v| v.spec == [0.0; 3] && (bare || v.uv[2] == 1.0))) && d.rects.iter().all(|t| t[1].spec == [0.0; 3]);
    let kind = if plain { SOME | if bare { BARE } else if l.linear { SOFT } else { 0 } | if l.stencil.is_some() { MARK } else { 0 } | if l.blend.is_some() { MIX } else { 0 } | if l.fog.is_some() { FOG } else { 0 } | if l.ff == 3 { WIDE } else { 0 } | if l.double && !bare { TWICE } else { 0 } } else { 0 };
    macro_rules! pick { ($($k:literal)*) => { match kind { $($k => fill::<$k>(m, d, l, k, n),)* _ => fill::<0>(m, d, l, k, n) } } }
    pick!(1 3 5 7 9 11 13 15 17 19 21 23 25 27 29 31 33 35 37 39 41 43 45 47 49 51 53 55 57 59 61 63 65 69 73 77 81 85 89 93 129 131 133 135 137 139 141 143 145 147 149 151 153 155 157 159 161 163 165 167 169 171 173 175 177 179 181 183 185 187 189 191 193 197 201 205 209 213 217 221)
}
const SOME: u32 = 1;
const SOFT: u32 = 2;
const MIX: u32 = 4;
const FOG: u32 = 8;
const WIDE: u32 = 16;
const TWICE: u32 = 32;
/// Sans image posée dessus.
const BARE: u32 = 64;
/// Avec le pochoir de la console : des points protégés, d'autres marqués.
const MARK: u32 = 128;

fn fill<'a, const K: u32>(m: &Mem, d: &'a Draw, mut l: Look<'a>, k: i32, n: i32) {
    let scale = d.fine.as_ref().map_or(1, |f| f.scale);
    let sheets: Vec<Sheet> = d.fine.as_ref().map_or(vec![Sheet::own(m)], |f| (0..scale * scale).map(|i| f.sheet(i, m)).collect());
    // Où chaque exemplaire regarde dans un point : au milieu pour l'image d'origine.
    let look = |i: usize| [i % scale, i / scale].map(|v| (v as f32 + 0.5) / scale as f32);
    // Les lignes de cette part.
    let rows = |from: i32, to: i32| {
        let b = from.max(0) / ROWS;
        (b + (k - b % n + n) % n..(to.max(0) + ROWS - 1) / ROWS).step_by(n as usize).flat_map(move |b| (b * ROWS).max(from)..((b + 1) * ROWS).min(to))
    };
    let own = home(scale);
    // Ce que ce tracé fait de la couleur et de la profondeur, pour savoir quand un seul exemplaire suffit.
    let through = l.ztest == 1 && l.atest.is_none() && l.stencil.is_none();
    let (skip_c, all_c) = (l.keep == !0, l.keep == 0 && through && (l.clear || K & SOME != 0 && K & MIX == 0));
    let (skip_z, all_z) = (l.ztest == 1 && !l.zwrite, l.zwrite && through && (l.clear || K & SOME != 0 && K & MIX == 0));
    let (fb, fw, zb, zw, wide) = (l.fb, l.fw, l.zb, l.zw, if l.ff == 3 { 4 } else { 2 });
    // Prépare une ligne ; vrai si l'exemplaire d'origine suffit. `flat` : le tracé y est le même partout ; `whole` : il la remplit.
    let once = |y: i32, x0: i32, x1: i32, flat: bool, whole: bool| -> bool {
        let Some(f) = &d.fine else { return false };
        if x0 >= x1 { return true }
        let (x, w) = (x0 as u32, (x1 - x0) as usize);
        let c = (((fb + (y as u32 * fw + x) * wide) & 0x1F_FFFF) as usize, w * wide as usize);
        let z = (((zb + (y as u32 * zw + x) * 2) & 0x1F_FFFF) as usize, w * 2);
        if flat {
            let c = skip_c || whole && all_c && f.gather(c.0, c.1) || f.same(c.0, c.1);
            let z = skip_z || whole && all_z && f.gather(z.0, z.1) || f.same(z.0, z.1);
            if c && z { return true }
        }
        if !skip_c { f.spread(m, c.0, c.1) }
        if !skip_z { f.spread(m, z.0, z.1) }
        false
    };
    let round = |v: &Vert| v.p[0].fract() == 0.0 && v.p[1].fract() == 0.0;
    let mut ones = [false; 1024];
    let size = l.tex.map_or([1.0; 2], |t| [t.w as f32, t.h as f32]);
    for t in &d.tris {
        let p = t.map(|v| v.p);
        let (top, low) = (p[0][1].min(p[1][1]).min(p[2][1]), p[0][1].max(p[1][1]).max(p[2][1]));
        // La plupart sont petits, et entièrement dans les lignes d'un autre.
        let (from, to) = (top.max(l.y[0] as f32) as i32, low.min(l.y[1] as f32).ceil() as i32);
        if from >= to || (from / ROWS..=(to - 1) / ROWS).all(|b| b % n != k) { continue }
        let area = (p[1][0] - p[0][0]) * (p[2][1] - p[0][1]) - (p[2][0] - p[0][0]) * (p[1][1] - p[0][1]);
        let inv = 1.0 / area;
        // Chaque grandeur est une surface plane : valeur en un point, pente en x et en y.
        let w = if d.through { [1.0; 3] } else { [p[0][3], p[1][3], p[2][3]] };
        let col = |v: &Vert, w: f32| -> [f32; 13] { [v.p[2], w, v.uv[0] * w, v.uv[1] * w, v.uv[2] * w, v.c[0] * w, v.c[1] * w, v.c[2] * w, v.c[3] * w, v.spec[0] * w, v.spec[1] * w, v.spec[2] * w, v.fog * w] };
        let (a, b, c) = (col(&t[0], w[0]), col(&t[1], w[1]), col(&t[2], w[2]));
        let (mut dx, mut dy) = ([0f32; 13], [0f32; 13]);
        for i in 0..13 {
            let (e, f) = (b[i] - a[i], c[i] - a[i]);
            dx[i] = (e * (p[2][1] - p[0][1]) - f * (p[1][1] - p[0][1])) * inv;
            dy[i] = (f * (p[1][0] - p[0][0]) - e * (p[2][0] - p[0][0])) * inv;
        }
        // Un dessin à plat posé point pour point reste tel quel : plus fin, il baverait sur ses voisins.
        let still = scale > 1 && l.tex.is_some_and(|x| level(&slopes(t, x, d.through)));
        if scale > 1 {
            let flat = still && d.texs.is_empty() && t.iter().all(|v| round(v) && (v.p[2] == t[0].p[2] || skip_z) && v.p[3] == t[0].p[3] && v.c == t[0].c && v.spec == t[0].spec && v.fog == t[0].fog);
            let (left, right) = (p[0][0].min(p[1][0]).min(p[2][0]), p[0][0].max(p[1][0]).max(p[2][0]));
            let (left, right) = (left.max(l.x[0] as f32) as i32, right.min(l.x[1] as f32).ceil() as i32);
            for y in rows(from, to) { ones[y as usize & 1023] = once(y, left, right, flat, false) }
        }
        for (i, s) in sheets.iter().enumerate() {
            let [cx, oy] = look(i);
            (l.m, l.tex) = (*s, d.texs.get(i).or(d.tex.as_deref()));
            let (y0, y1) = ((top - oy).ceil().max(l.y[0] as f32) as i32, (low - oy).ceil().min(l.y[1] as f32) as i32);
            for y in rows(y0, y1) {
                if i != own && ones[y as usize & 1023] { continue }
                let cy = y as f32 + oy;
                let (mut lo, mut hi) = (f32::MIN, f32::MAX);
                for i in 0..3 {
                    let (s, e) = (p[i], p[(i + 1) % 3]);
                    let h = e[1] - s[1];
                    if h == 0.0 { continue }
                    let x = s[0] + (cy - s[1]) * (e[0] - s[0]) / h;
                    if h < 0.0 { lo = lo.max(x) } else { hi = hi.min(x) }
                }
                let (x0, x1) = ((lo - cx).ceil().max(l.x[0] as f32) as i32, (hi - cx).ceil().min(l.x[1] as f32) as i32);
                if x0 >= x1 { continue }
                let (ox, oy) = (x0 as f32 + cx - p[0][0], cy - p[0][1]);
                let mut v: [f32; 13] = std::array::from_fn(|i| a[i] + dx[i] * ox + dy[i] * oy);
                if still { for i in 2..4 { v[i] = a[i] + dx[i] * (x0 as f32 + 0.5 - p[0][0]) + dy[i] * (y as f32 + 0.5 - p[0][1]) } }
                if K & SOME != 0 { l.span::<K>(y, x0, x1, &v, &dx, d.through, size); continue }
                let start = v;
                for x in x0..x1 {
                    // Le même calcul que `span` : deux dessins au même endroit ont exactement la même profondeur.
                    let far = (x - x0) as f32;
                    v = std::array::from_fn(|i| start[i] + dx[i] * far);
                    let w = if d.through { 1.0 } else { 1.0 / v[1] };
                    let q = if d.through { [1.0, 1.0] } else { let q = 1.0 / v[4]; [size[0] * q, size[1] * q] };
                    l.dot(x, y, v[0], [v[2] * q[0], v[3] * q[1]], [v[5] * w, v[6] * w, v[7] * w, v[8] * w], [v[9] * w, v[10] * w, v[11] * w], v[12] * w);
                }
            }
        }
    }
    for [a, b] in &d.rects {
        let (x0, x1, y0, y1) = (a.p[0].min(b.p[0]), a.p[0].max(b.p[0]), a.p[1].min(b.p[1]), a.p[1].max(b.p[1]));
        let k = if d.through { [1.0; 4] } else { [size[0] / a.uv[2], size[1] / a.uv[2], size[0] / b.uv[2], size[1] / b.uv[2]] };
        let (ua, va, ub, vb) = (a.uv[0] * k[0], a.uv[1] * k[1], b.uv[0] * k[2], b.uv[1] * k[3]);
        // Retourné dans un seul sens et dans l'autre : la console fait pivoter l'image.
        let turned = (b.p[0] - a.p[0]) * (b.p[1] - a.p[1]) < 0.0;
        let (w, h) = (b.p[0] - a.p[0], b.p[1] - a.p[1]);
        let (iw, ih) = (1.0 / w, 1.0 / h);
        let still = near((ub - ua).abs(), w.abs()) && near((vb - va).abs(), h.abs());
        if scale > 1 {
            let flat = (still || l.tex.is_none()) && d.texs.is_empty() && round(a) && round(b);
            let (left, right) = (x0.max(l.x[0] as f32) as i32, x1.min(l.x[1] as f32).ceil() as i32);
            let (from, to) = (y0.max(l.y[0] as f32) as i32, y1.min(l.y[1] as f32).ceil() as i32);
            for y in rows(from, to) { ones[y as usize & 1023] = once(y, left, right, flat, true) }
        }
        for (i, s) in sheets.iter().enumerate() {
            let [cx, cy] = look(i);
            (l.m, l.tex) = (*s, d.texs.get(i).or(d.tex.as_deref()));
            let [tx0, ty0] = if still { [0.5; 2] } else { [cx, cy] };
            let (x0, x1) = (((x0 - cx).ceil().max(l.x[0] as f32)) as i32, ((x1 - cx).ceil().min(l.x[1] as f32)) as i32);
            if x0 >= x1 { continue }
            for y in rows((y0 - cy).ceil().max(l.y[0] as f32) as i32, (y1 - cy).ceil().min(l.y[1] as f32) as i32) {
                if i != own && ones[y as usize & 1023] { continue }
                let ty = (y as f32 + ty0 - a.p[1]) * ih;
                let at = |x: i32| { let tx = (x as f32 + tx0 - a.p[0]) * iw; let (fu, fv) = if turned { (ty, tx) } else { (tx, ty) }; [ua + (ub - ua) * fu, va + (vb - va) * fv] };
                if K & SOME != 0 {
                    let ([u, v], mut dx) = (at(x0), [0f32; 13]);
                    if turned { dx[3] = (vb - va) * iw } else { dx[2] = (ub - ua) * iw }
                    l.span::<K>(y, x0, x1, &[b.p[2], 1.0, u, v, 1.0, b.c[0], b.c[1], b.c[2], b.c[3], 0.0, 0.0, 0.0, b.fog], &dx, true, size);
                    continue;
                }
                if l.clear && l.tex.is_none() { l.wipe(y, x0, x1, b); continue }
                for x in x0..x1 { l.dot(x, y, b.p[2], at(x), b.c, b.spec, b.fog) }
            }
        }
    }
}

pub fn near(a: f32, b: f32) -> bool { (a - b).abs() < 0.01 * b.abs().max(1.0) }
/// De combien l'image posée avance d'un point de l'écran au suivant, en x puis en y.
pub fn slopes(t: &[Vert; 3], x: &Tex, through: bool) -> [f32; 4] {
    if !through && !(near(t[0].p[3] / t[1].p[3], 1.0) && near(t[0].p[3] / t[2].p[3], 1.0)) { return [0.0; 4] }
    let k = |v: &Vert| if through { [v.uv[0], v.uv[1]] } else { [v.uv[0] / v.uv[2] * x.w as f32, v.uv[1] / v.uv[2] * x.h as f32] };
    let (o, [e, f], p) = (k(&t[0]), [k(&t[1]), k(&t[2])], t.map(|v| v.p));
    let ([ax, ay], [bx, by]) = ([p[1][0] - p[0][0], p[1][1] - p[0][1]], [p[2][0] - p[0][0], p[2][1] - p[0][1]]);
    let inv = 1.0 / (ax * by - bx * ay);
    let g = |i: usize| { let (e, f) = (e[i] - o[i], f[i] - o[i]); [(e * by - f * ay) * inv, (f * ax - e * bx) * inv] };
    let (u, v) = (g(0), g(1));
    [u[0], u[1], v[0], v[1]]
}
/// Posée point pour point, sans agrandir ni tourner.
pub fn level(s: &[f32; 4]) -> bool { near(s[0].abs(), 1.0) && near(s[3].abs(), 1.0) && s[1].abs() < 0.01 && s[2].abs() < 0.01 }

/// L'entier juste en dessous.
#[inline(always)]
fn down(v: f32) -> i32 { let i = v as i32; i - (v < i as f32) as i32 }

/// Ce que devient la marque du pochoir.
fn mark(op: u32, v: u32, st: u32) -> u32 { match op { 1 => 0, 2 => v, 3 => !st & 255, 4 => (st + 1).min(255), 5 => st.saturating_sub(1), _ => st } }
pub fn passes(test: u32, a: u32, b: u32) -> bool { match test { 0 => false, 1 => true, 2 => a == b, 3 => a != b, 4 => a < b, 5 => a <= b, 6 => a > b, _ => a >= b } }

impl Look<'_> {
    #[inline(always)]
    fn texel(&self, t: &Tex, x: i32, y: i32) -> u32 {
        let (w, h) = (t.w as i32, t.h as i32);
        let x = if self.wrap[0] { x & (w - 1) } else { x.clamp(0, w - 1) };
        let y = if self.wrap[1] { y & (h - 1) } else { y.clamp(0, h - 1) };
        t.px[(y * w + x) as usize]
    }
    #[inline(always)]
    fn sample(&self, t: &Tex, uv: [f32; 2], linear: bool) -> [f32; 4] {
        if !linear { let c = self.texel(t, down(uv[0]), down(uv[1])); return std::array::from_fn(|i| (c >> (i * 8) & 255) as f32) }
        let (u, v) = (uv[0] - 0.5, uv[1] - 0.5);
        let (x, y) = (down(u), down(v));
        let (fx, fy) = (((u - x as f32) * 256.0) as i32 as u32, ((v - y as f32) * 256.0) as i32 as u32);
        let (a, b, c, d) = (self.texel(t, x, y), self.texel(t, x + 1, y), self.texel(t, x, y + 1), self.texel(t, x + 1, y + 1));
        // Deux couleurs à la fois dans un même nombre.
        let two = |s: u32| {
            let g = |v: u32| (v >> s & 255) as u64 | ((v >> (s + 16) & 255) as u64) << 32;
            let (p, q) = (g(a) * (256 - fx) as u64 + g(b) * fx as u64, g(c) * (256 - fx) as u64 + g(d) * fx as u64);
            p * (256 - fy) as u64 + q * fy as u64
        };
        let (p, q) = (two(0), two(8));
        [p >> 16 & 255, q >> 16 & 255, p >> 48, q >> 48].map(|v| v as u32 as i32 as f32)
    }
    /// Efface une ligne.
    fn wipe(&self, y: i32, x0: i32, x1: i32, b: &Vert) {
        let c: [u32; 4] = std::array::from_fn(|i| (b.c[i] + if i < 3 { b.spec[i] } else { 0.0 } + 0.25).clamp(0.0, 255.0) as u32);
        let c = c[0] | c[1] << 8 | c[2] << 16 | c[3] << 24;
        if self.zwrite { for x in x0..x1 { self.m.w16(self.zb + (y as u32 * self.zw + x as u32) * 2, b.p[2] as u32 as u16) } }
        if self.keep == !0 { return }
        for x in x0..x1 {
            let at = self.fb + (y as u32 * self.fw + x as u32) * if self.ff == 3 { 4 } else { 2 };
            let old = if self.keep == 0 { 0 } else if self.ff == 3 { self.m.r32(at) } else { full(self.m.r16(at) as u32, self.ff) };
            self.write(self.ff, at, c, old);
        }
    }
    /// Un tracé courant, quatre points à la fois. `v` : les grandeurs au premier point ; `dx` : leur pente.
    #[allow(clippy::too_many_arguments)]
    fn span<const K: u32>(&self, y: i32, x0: i32, x1: i32, v: &[f32; 13], dx: &[f32; 13], through: bool, size: [f32; 2]) {
        const NONE: &[u32] = &[0];
        let (px, tw, th) = if K & BARE != 0 { (NONE, 1, 1) } else { let Some(t) = self.tex else { return }; (&t.px[..], t.w as i32, t.h as i32) };
        assert!(tw > 0 && th > 0 && px.len() >= (tw * th) as usize);
        let (wx, wy) = (self.wrap[0], self.wrap[1]);
        let col = |x: i32| if wx { x & (tw - 1) } else { x.clamp(0, tw - 1) };
        let row = |y: i32| (if wy { y & (th - 1) } else { y.clamp(0, th - 1) }) * tw;
        // Largeurs et hauteurs sont des puissances de deux : la place est toujours dans l'image.
        // Une image dont la transparence ne compte pas se lit comme si elle était pleine.
        let solid = if self.tex_alpha { 0 } else { 0xFF00_0000u32 };
        let texel = |x: i32, y: i32| unsafe { *px.get_unchecked((y + x) as usize) } | solid;
        let two = |a: i32, b: i32, y: i32| if b == a + 1 { (unsafe { u64::from_le((px.as_ptr().add((y + a) as usize) as *const u64).read_unaligned()) }) | (solid as u64) << 32 | solid as u64 } else { texel(a, y) as u64 | (texel(b, y) as u64) << 32 };
        let ff = if K & WIDE != 0 { 3 } else { self.ff };
        let (za, at) = (self.zb + y as u32 * self.zw * 2, self.fb + y as u32 * self.fw * if ff == 3 { 4 } else { 2 });
        let (c0, dc) = (F4::new([v[5], v[6], v[7], v[8]]), F4::new([dx[5], dx[6], dx[7], dx[8]]));
        let (c0, dc) = if K & BARE != 0 && self.double { let k = F4::new([2.0, 2.0, 2.0, 1.0]); (c0 * k, dc * k) } else { (c0, dc) };
        let (mute, grain) = (self.keep == !0, self.dither);
        // Le tramage : un petit écart, propre à chaque point, pour cacher le manque de couleurs.
        let speck: [i32; 4] = std::array::from_fn(|x| { let k = (self.r[0xE2 + (y & 3) as usize] >> (x * 4) & 15) as i32; if k > 7 { k - 16 } else { k } });
        let tone = if K & TWICE != 0 { F4::new([2.0 / 255.0, 2.0 / 255.0, 2.0 / 255.0, 1.0 / 255.0]) } else { F4::all(1.0 / 255.0) };
        let (low, one, top, bit) = (F4::all(0.0), F4::all(1.0), F4::all(255.0), F4::all(0.25));
        let plain = K & (TWICE | FOG | BARE) == 0 && self.atest.is_none() && v[5..9] == [255.0; 4] && dx[5..9] == [0.0; 4];
        let mist = self.fog.map_or(low, |f| F4::new([f[0], f[1], f[2], 0.0]));
        let usual = self.blend == Some([2, 3, 0]);
        let hues = F4::new([1.0, 1.0, 1.0, 0.0]);
        // Quelles comparaisons de profondeur passent : plus loin, pareil, plus près.
        let deep = [0u32, 7, 2, 5, 1, 3, 4, 6][self.ztest as usize & 7];
        // Posé point pour point : il n'y a qu'à recopier, sauf les points à demi transparents.
        // Adouci mais au milieu exact des points de l'image, c'est encore une copie.
        let mid = |v: f32| (v - v.floor() - 0.5).abs() < 0.002;
        let flat = K & (FOG | BARE | TWICE) == 0 && !mute && !grain && (K & SOFT == 0 || mid(v[2]) && mid(v[3])) && through && usual | (K & MIX == 0) && (dx[2] == 1.0 && dx[3] == 0.0 || K & SOFT != 0 && (dx[2] - 1.0).abs() < 1e-5 && dx[3].abs() < 1e-5) && (dx[0] == 0.0 || deep == 7 && !self.zwrite) && v[5..9] == [255.0; 4] && dx[5..9] == [0.0; 4];
        if flat {
            let (z, u, ty) = (v[0].max(0.0) as u32 & 0xFFFF, down(v[2]) - x0, row(down(v[3])));
            for x in x0..x1 {
                let s = texel(col(u + x), ty);
                let a = s >> 24;
                if K & MIX != 0 && K & MARK == 0 && a == 0 && !self.zwrite { continue }
                let px = x as u32;
                if let Some([f, v, k]) = self.atest && !passes(f, a & k, v & k) { continue }
                if deep != 7 {
                    let old = self.m.r16(za + px * 2) as u32;
                    if deep >> (1 + (z > old) as u32 - (z < old) as u32) & 1 == 0 { continue }
                }
                let old = if ff == 3 { self.m.r32(at + px * 4) } else { full(self.m.r16(at + px * 2) as u32, ff) };
                let mut st = old >> 24;
                if K & MARK != 0 && let Some([f, v, k]) = self.stencil {
                    if !passes(f, v & k, st & k) { continue }
                    st = mark(self.ops[2], v, st);
                }
                if self.zwrite { self.m.w16(za + px * 2, z as u16) }
                let c = if K & MIX == 0 || a == 255 { s } else {
                    let n = F4::all(a as f32 * (1.0 / 255.0));
                    ((F4::color(s) + bit) * n + F4::color(old) * (one - n) + bit).min(top).to_color()
                };
                let c = c & 0xFF_FFFF | st << 24;
                if ff == 3 { self.m.w32(at + px * 4, c) } else { self.m.w16(at + px * 2, small(c, ff) as u16) }
            }
            return;
        }
        let mut x = x0;
        #[cfg(target_arch = "aarch64")]
        if !mute {
            x = self.fours::<K>(x0, x1, v, dx, through, size, [za, at], px, deep, speck);
            if x >= x1 { return }
        }
        // Une couleur unie : calculée une fois pour toute la ligne.
        if K & (BARE | FOG) == BARE && dx[5..9] == [0.0; 4] && dx[1] == 0.0 && dx[0] == 0.0 && (K & MIX == 0 || usual) && !grain && !mute {
            let z = v[0].max(0.0) as i32 as u32 & 0xFFFF;
            let c = (c0 * if through { one } else { one / F4::all(v[1]) } + bit).max(low).min(top);
            let p = c.to_color();
            if let Some([f, v, k]) = self.atest && !passes(f, p >> 24 & k, v & k) { return }
            let full_on = K & MIX == 0 || p >> 24 == 255;
            let a = F4::all(c.floats()[3] * (1.0 / 255.0));
            let (ca, rest) = (c * a, one - a);
            for px in x as u32..x1 as u32 {
                if deep != 7 {
                    let old = self.m.r16(za + px * 2) as u32;
                    if deep >> (1 + (z > old) as u32 - (z < old) as u32) & 1 == 0 { continue }
                }
                let old = if ff == 3 { self.m.r32(at + px * 4) } else { full(self.m.r16(at + px * 2) as u32, ff) };
                let mut st = old >> 24;
                if K & MARK != 0 && let Some([f, v, k]) = self.stencil {
                    if !passes(f, v & k, st & k) { continue }
                    st = mark(self.ops[2], v, st);
                }
                if self.zwrite { self.m.w16(za + px * 2, z as u16) }
                let p = if full_on { p } else { (ca + F4::color(old) * rest + bit).min(top).to_color() };
                let p = p & 0xFF_FFFF | st << 24;
                if ff == 3 { self.m.w32(at + px * 4, p) } else { self.m.w16(at + px * 2, small(p, ff) as u16) }
            }
            return;
        }
        // Un mélange à dose fixe, courant dans les films et les lumières.
        let dose = |f: &[f32; 3]| F4::new([f[0], f[1], f[2], 0.0]) * F4::all(1.0 / 255.0);
        let fixed = match self.blend { Some([s @ (2 | 10), d, 0]) if d >= 10 => Some((if s == 2 { None } else { Some(dose(&self.fix[0])) }, dose(&self.fix[1]))), _ => None };
        while x < x1 {
            let n = (x1 - x).min(4) as usize;
            let far = (x - x0) as f32;
            let step = F4::new([far, far + 1.0, far + 2.0, far + 3.0]);
            let line = |i: usize| F4::all(v[i]) + F4::all(dx[i]) * step;
            let z = line(0).max(low).ints();
            let mut on = (1u32 << n) - 1;
            if deep != 7 {
                for (i, z) in z.iter().enumerate().take(n) {
                    let (z, old) = (*z as u32 & 0xFFFF, self.m.r16(za + (x as u32 + i as u32) * 2) as u32);
                    on &= !((!(deep >> (1 + (z > old) as u32 - (z < old) as u32)) & 1) << i);
                }
                if on == 0 { x += 4; continue }
            }
            let inv = if through { one } else { one / line(1) };
            let (iu, iv, fu, fv) = if K & BARE != 0 { ([0; 4], [0; 4], [0; 4], [0; 4]) } else {
                let place = |i: usize, size: f32| { let p = line(i) * inv; if through { p } else { p * F4::all(size) } };
                let half = F4::all(if K & SOFT != 0 { 0.5 } else { 0.0 });
                let (u, w) = (place(2, size[0]) - half, place(3, size[1]) - half);
                let (tu, tv) = (u.floor(), w.floor());
                (tu.ints(), tv.ints(), ((u - tu) * F4::all(256.0)).ints(), ((w - tv) * F4::all(256.0)).ints())
            };
            let k = inv.floats();
            let fog = if K & FOG != 0 { (one - line(12) * inv).floats() } else { [0.0; 4] };
            while on != 0 {
                let i = on.trailing_zeros() as usize;
                on &= on - 1;
                let px = x as u32 + i as u32;
                // Le pochoir d'abord : un point protégé ne coûte rien.
                let mut st = 0;
                if K & MARK != 0 && let Some([f, v, k]) = self.stencil {
                    st = if ff == 3 { self.m.r32(at + px * 4) } else { full(self.m.r16(at + px * 2) as u32, ff) } >> 24;
                    if !passes(f, v & k, st & k) { continue }
                    st = mark(self.ops[2], v, st);
                }
                let put = |c: u32| if mute {} else if K & MARK == 0 {
                    let c = if grain { let k = speck[(px & 3) as usize]; [0, 8, 16].iter().fold(0, |o, s| o | (((c >> s & 255) as i32 + k).clamp(0, 255) as u32) << s) } else { c };
                    self.put(ff, at, px, c)
                } else {
                    let c = c & 0xFF_FFFF | st << 24;
                    if ff == 3 { self.m.w32(at + px * 4, c) } else { self.m.w16(at + px * 2, small(c, ff) as u16) }
                };
                let (tx, ty) = (iu[i], iv[i]);
                let mut c = (c0 + dc * F4::all(far + i as f32)) * F4::all(k[i]);
                if K & SOFT != 0 {
                    let (a, b, c0, c1) = (col(tx), col(tx.wrapping_add(1)), row(ty), row(ty.wrapping_add(1)));
                    let (q0, q1) = (two(a, b, c0), two(a, b, c1));
                    let s = q0 as u32;
                    // Quatre points voisins de la même couleur : rien à adoucir.
                    if q0 == q1 && (q0 >> 32) as u32 == s {
                        if K & MIX != 0 && K & MARK == 0 && s >> 24 == 0 && usual && !grain {
                            if self.zwrite && self.atest.is_none_or(|[f, v, k]| passes(f, 0, v & k)) { self.m.w16(za + px * 2, z[i] as u16) }
                            continue;
                        }
                        if plain && (K & MIX == 0 || s >> 24 == 255 && usual) {
                            if self.zwrite { self.m.w16(za + px * 2, z[i] as u16) }
                            put(s);
                            continue;
                        }
                        c = c * F4::color(s) * tone;
                    } else { c = c * F4::blend(q0, q1, fu[i] as u32 & 511, fv[i] as u32 & 511) * tone }
                } else if K & BARE == 0 {
                    let s = texel(col(tx), row(ty));
                    if K & MIX != 0 && K & MARK == 0 && s >> 24 == 0 && usual && !grain {
                        if self.zwrite && self.atest.is_none_or(|[f, v, k]| passes(f, 0, v & k)) { self.m.w16(za + px * 2, z[i] as u16) }
                        continue;
                    }
                    if plain && (K & MIX == 0 || s >> 24 == 255 && usual) {
                        if self.zwrite { self.m.w16(za + px * 2, z[i] as u16) }
                        put(s);
                        continue;
                    }
                    c = c * F4::color(s) * tone;
                }
                if K & FOG != 0 { let m = c.min(top); c = m + (mist - m) * (hues * F4::all(fog[i])) }
                let c = (c + bit).max(low).min(top);
                let mut p = c.to_color();
                if let Some([f, v, k]) = self.atest && !passes(f, p >> 24 & k, v & k) { continue }
                if self.zwrite { self.m.w16(za + px * 2, z[i] as u16) }
                if K & MIX != 0 && !(usual && p >> 24 == 255) {
                    let old = if ff == 3 { self.m.r32(at + px * 4) } else { full(self.m.r16(at + px * 2) as u32, ff) };
                    let o = F4::color(old);
                    if usual {
                        let a = F4::all(c.floats()[3] * (1.0 / 255.0));
                        p = (c * a + o * (one - a) + bit).min(top).to_color();
                    } else if let Some((s, d)) = fixed {
                        let s = s.unwrap_or_else(|| F4::all(c.floats()[3] / 255.0));
                        p = (c * s + o * d + bit).max(low).min(top).to_color();
                    } else if let Some(b) = self.blend {
                        p = (self.mingle(b, c, o, (old >> 24) as f32) + bit).max(low).min(top).to_color();
                    }
                }
                put(p);
            }
            x += 4;
        }
    }
    /// La même chose quatre points à la fois, en nombres entiers, pour les réglages les plus courants.
    /// Rend le point où s'arrêter : le reste, ou tout, revient à `span`.
    #[cfg(target_arch = "aarch64")]
    #[allow(clippy::too_many_arguments)]
    fn fours<const K: u32>(&self, x0: i32, x1: i32, v: &[f32; 13], dx: &[f32; 13], through: bool, size: [f32; 2], [za, at]: [u32; 2], px: &[u32], deep: u32, speck: [i32; 4]) -> i32 {
        use std::arch::aarch64::*;
        // La fin de la ligne compte aussi, si ce qui la suit fait encore partie du dessin.
        let long = x1 - x0;
        let count = if x0 + (long + 3 & !3) <= self.x[1] as i32 { long + 3 & !3 } else { long & !3 };
        if count <= 0 { return x0 }
        let Some(cut) = (match self.atest { None | Some([1, ..]) => Some(0), Some([3, 0, 255]) => Some(1), Some([6, v, 255]) => Some(v + 1), Some([7, v, 255]) => Some(v), _ => None }) else { return x0 };
        let add = match self.blend {
            _ if K & MIX == 0 => false,
            Some([2, 3, 0]) => false,
            Some([2, d, 0]) if d >= 10 && self.fix[1] == [255.0; 3] => true,
            _ => return x0,
        };
        let depth = deep != 7 || self.zwrite;
        let ff = if K & WIDE != 0 { 3 } else { self.ff };
        let wide = if ff == 3 { 4 } else { 2 };
        let Some(paper) = self.m.stretch(at + x0 as u32 * wide, count as usize * wide as usize) else { return x0 };
        let heights = if depth { let Some(p) = self.m.stretch(za + x0 as u32 * 2, count as usize * 2) else { return x0 }; p } else { paper };
        if (at | za) & 3 != 0 { return x0 }
        let (tw, th) = if K & BARE != 0 { (1, 1) } else { let Some(t) = self.tex else { return x0 }; (t.w as i32, t.h as i32) };
        assert!(tw > 0 && th > 0 && tw as u32 & (tw as u32 - 1) == 0 && th as u32 & (th as u32 - 1) == 0 && px.len() >= (tw * th) as usize);
        // SAFETY : `stretch` garantit les deux lignes, et chaque place lue dans l'image est ramenée dans ses bords.
        unsafe {
            let (heights, depths) = (heights.0 as *mut u16, heights.1.map(|p| p as *mut u16));
            let (px, all, none) = (px.as_ptr(), |v| vdupq_n_f32(v), vdupq_n_f32(0.0));
            let one = all(1.0);
            let rise = [0.0f32, 1.0, 2.0, 3.0];
            let rise = vld1q_f32(rise.as_ptr());
            let solid = vdupq_n_u32(if self.tex_alpha { 0 } else { 0xFF00_0000 });
            let (mw, mh) = (vdupq_n_s32(tw - 1), vdupq_n_s32(th - 1));
            let shift = vdupq_n_s32(tw.trailing_zeros() as i32);
            let into = |p: int32x4_t, wrap: bool, last: int32x4_t| if wrap { vandq_s32(p, last) } else { vminq_s32(vmaxq_s32(p, vdupq_n_s32(0)), last) };
            // t / 255, exact tant que t tient dans seize bits.
            let by255 = |t: uint16x8_t| { let t = vaddq_u16(t, vdupq_n_u16(1)); vshrq_n_u16::<8>(vsraq_n_u16::<8>(t, t)) };
            let twice = if K & BARE != 0 && self.double { [2.0, 2.0, 2.0, 1.0] } else { [1.0; 4] };
            let shades = [5, 6, 7, 8].map(|i| (v[i] * twice[i - 5], dx[i] * twice[i - 5]));
            // Doubler sans déborder : au-delà de la moitié, tout est déjà au plus clair.
            let (most, lift) = ([32512u16, 32512, 32512, 65025, 32512, 32512, 32512, 65025], [1i16, 1, 1, 0, 1, 1, 1, 0]);
            let (most, lift) = (vld1q_u16(most.as_ptr()), vld1q_s16(lift.as_ptr()));
            // Le tramage de quatre points : ce qui s'ajoute, ce qui s'enlève.
            let grain = |sign: i32| { let g: [u32; 4] = std::array::from_fn(|i| (speck[(x0 as usize + i) & 3] * sign).max(0) as u32 * 0x01_0101); vreinterpretq_u8_u32(vld1q_u32(g.as_ptr())) };
            let (lighter, darker) = (grain(1), grain(-1));
            let low = |v: uint32x4_t, n: u32| vandq_u32(v, vdupq_n_u32(n));
            let open = |p: *const u8| if ff == 3 { vld1q_u32(p as *const u32) } else {
                let v = vmovl_u16(vld1_u16(p as *const u16));
                let up5 = |v: uint32x4_t| { let v = low(v, 31); vorrq_u32(vshlq_n_u32::<3>(v), vshrq_n_u32::<2>(v)) };
                let join = |r, g, b, a| vorrq_u32(vorrq_u32(r, vshlq_n_u32::<8>(g)), vorrq_u32(vshlq_n_u32::<16>(b), a));
                match ff {
                    0 => { let g = low(vshrq_n_u32::<5>(v), 63); join(up5(v), vorrq_u32(vshlq_n_u32::<2>(g), vshrq_n_u32::<4>(g)), up5(vshrq_n_u32::<11>(v)), vdupq_n_u32(0xFF00_0000)) }
                    1 => join(up5(v), up5(vshrq_n_u32::<5>(v)), up5(vshrq_n_u32::<10>(v)), vshlq_n_u32::<24>(vandq_u32(vtstq_u32(v, vdupq_n_u32(0x8000)), vdupq_n_u32(255)))),
                    _ => vmulq_n_u32(join(low(v, 15), low(vshrq_n_u32::<4>(v), 15), low(vshrq_n_u32::<8>(v), 15), vshlq_n_u32::<24>(vshrq_n_u32::<12>(v))), 17),
                }
            };
            let shut = |c: uint32x4_t| {
                let join = |r, g, b, a| vmovn_u32(vorrq_u32(vorrq_u32(r, g), vorrq_u32(b, a)));
                match ff {
                    0 => join(low(vshrq_n_u32::<3>(c), 31), low(vshrq_n_u32::<5>(c), 63 << 5), low(vshrq_n_u32::<8>(c), 31 << 11), vdupq_n_u32(0)),
                    1 => join(low(vshrq_n_u32::<3>(c), 31), low(vshrq_n_u32::<6>(c), 31 << 5), low(vshrq_n_u32::<9>(c), 31 << 10), vshlq_n_u32::<15>(vshrq_n_u32::<31>(c))),
                    _ => join(low(vshrq_n_u32::<4>(c), 15), low(vshrq_n_u32::<8>(c), 15 << 4), low(vshrq_n_u32::<12>(c), 15 << 8), vshlq_n_u32::<12>(vshrq_n_u32::<28>(c))),
                }
            };
            let even = shades.iter().all(|s| s.1 == 0.0) && (through || dx[1] == 0.0);
            // La teinte de quatre points, à partir de leur avance.
            let tint = |step: float32x4_t, inv: float32x4_t| {
                let c = |i: usize| { let (v, d) = shades[i]; vcvtq_u32_f32(vminq_f32(vaddq_f32(vmulq_f32(vaddq_f32(all(v), vmulq_f32(all(d), step)), inv), all(0.25)), all(255.0))) };
                vorrq_u32(vorrq_u32(c(0), vshlq_n_u32::<8>(c(1))), vorrq_u32(vshlq_n_u32::<16>(c(2)), vshlq_n_u32::<24>(c(3))))
            };
            let hue = if even { tint(none, if through { one } else { vdivq_f32(one, all(v[1])) }) } else { solid };
            let white = even && vminvq_u32(hue) == !0;
            let mist = self.fog.map_or(solid, |f| vdupq_n_u32(f[0] as u32 | (f[1] as u32) << 8 | (f[2] as u32) << 16));
            let (more, less, same) = (vdupq_n_u16((deep >> 2 & 1) as u16 * !0), vdupq_n_u16((deep & 1) as u16 * !0), vdupq_n_u16((deep >> 1 & 1) as u16 * !0));
            let alphas = [3u8, 3, 3, 3, 7, 7, 7, 7, 11, 11, 11, 11, 15, 15, 15, 15];
            let alphas = vld1q_u8(alphas.as_ptr());
            let (least, cut) = (cut, vdupq_n_u32(cut));
            // La dernière couleur unie rencontrée, et ce qu'elle devient une fois teintée.
            let (mut seen, mut turned) = (0u32, 0u32);
            let tinted_one = |s: u32| if white && K & TWICE == 0 { s } else {
                let h = vgetq_lane_u32::<0>(hue);
                (0..4).fold(0, |o, i| { let q = (s >> (i * 8) & 255) * (h >> (i * 8) & 255); o | (((if K & TWICE != 0 && i < 3 { q.min(32512) * 2 } else { q }) + 63) / 255) << (i * 8) })
            };
            turned = if K & BARE == 0 && even { tinted_one(seen) } else { turned };
            let mut far = 0;
            while far < count {
                let here = far as usize;
                far += 4;
                let step = vaddq_f32(all(here as f32), rise);
                let line = |i: usize| vaddq_f32(all(v[i]), vmulq_f32(all(dx[i]), step));
                let mut on = if far <= long { vdupq_n_u32(!0) } else { vcltq_f32(rise, all((long - here as i32) as f32)) };
                let mut z = vdup_n_u16(0);
                if depth {
                    z = vmovn_u32(vreinterpretq_u32_s32(vcvtq_s32_f32(vmaxq_f32(line(0), none))));
                    if deep != 7 {
                        let old = vld1_u16(heights.add(here));
                        let ok = vorr_u16(vorr_u16(vand_u16(vcgt_u16(z, old), vget_low_u16(more)), vand_u16(vclt_u16(z, old), vget_low_u16(less))), vand_u16(vceq_u16(z, old), vget_low_u16(same)));
                        if vget_lane_u64::<0>(vreinterpret_u64_u16(ok)) == 0 { continue }
                        on = vandq_u32(on, vreinterpretq_u32_s32(vmovl_s16(vreinterpret_s16_u16(ok))));
                    }
                }
                let inv = if through { one } else { vdivq_f32(one, line(1)) };
                let mut clear = false;
                let c = if K & BARE != 0 { vreinterpretq_u8_u32(if even { hue } else { tint(step, inv) }) } else {
                let place = |i: usize, size: f32| {
                    let p = if through { line(i) } else { vmulq_f32(vmulq_f32(line(i), inv), all(size)) };
                    if K & SOFT != 0 { vsubq_f32(p, all(0.5)) } else { p }
                };
                let (u, w) = (place(2, size[0]), place(3, size[1]));
                let (tu, tv) = (vrndmq_f32(u), vrndmq_f32(w));
                let (iu, iv) = (vcvtq_s32_f32(tu), vcvtq_s32_f32(tv));
                let a = into(iu, self.wrap[0], mw);
                let first = vaddq_s32(vshlq_s32(into(iv, self.wrap[1], mh), shift), a);
                let mut spots = [0i32; 4];
                vst1q_s32(spots.as_mut_ptr(), first);
                let (s0, s1) = if K & SOFT == 0 {
                    let s = [*px.add(spots[0] as usize), *px.add(spots[1] as usize), *px.add(spots[2] as usize), *px.add(spots[3] as usize)];
                    let s = vreinterpretq_u8_u32(vorrq_u32(vld1q_u32(s.as_ptr()), solid));
                    (vmovl_u8(vget_low_u8(s)), vmovl_u8(vget_high_u8(s)))
                } else {
                    let one = vdupq_n_s32(1);
                    let below = vaddq_s32(vshlq_s32(into(vaddq_s32(iv, one), self.wrap[1], mh), shift), a);
                    let mut lower = [0i32; 4];
                    vst1q_s32(lower.as_mut_ptr(), below);
                    // Au bord droit, le voisin est ailleurs dans l'image.
                    let next = vsubq_s32(into(vaddq_s32(iu, one), self.wrap[0], mw), a);
                    let mut hop = [1i32; 4];
                    if vminvq_s32(next) != 1 { vst1q_s32(hop.as_mut_ptr(), next) }
                    let mut weights = [[0u32; 4]; 2];
                    vst1q_u32(weights[0].as_mut_ptr(), vreinterpretq_u32_s32(vcvtq_s32_f32(vmulq_f32(vsubq_f32(u, tu), all(256.0)))));
                    vst1q_u32(weights[1].as_mut_ptr(), vreinterpretq_u32_s32(vcvtq_s32_f32(vmulq_f32(vsubq_f32(w, tv), all(256.0)))));
                    if hop == [1; 4] {
                        // Partout la même couleur : rien à adoucir, et souvent rien à mélanger.
                        let pair = |i: usize| ((px.add(spots[i] as usize) as *const u64).read_unaligned(), (px.add(lower[i] as usize) as *const u64).read_unaligned());
                        let ((a, b), (c, d), (e, f), (g, h)) = (pair(0), pair(1), pair(2), pair(3));
                        let s = a as u32;
                        if K & FOG == 0 && even && (a >> 32) as u32 == s && (a ^ b | a ^ c | a ^ d | a ^ e | a ^ f | a ^ g | a ^ h) == 0 {
                            let s = s | if self.tex_alpha { 0 } else { 0xFF00_0000 };
                            if s != seen { (seen, turned) = (s, tinted_one(s)) }
                            let a = turned >> 24;
                            if a < least || a == 0 && K & MIX != 0 && !self.zwrite && K & MARK == 0 { continue }
                            clear = K & MIX == 0 || a == 255 && !add;
                        }
                    }
                    if clear { (vdupq_n_u16(0), vdupq_n_u16(0)) } else {
                    let soft = |i: usize| {
                        let (p, q) = (px.offset(spots[i] as isize), px.offset(lower[i] as isize));
                        let (l, r) = if hop[i] == 1 {
                            let (p, q) = (vld1_u32(p), vld1_u32(q));
                            (vzip1_u32(p, q), vzip2_u32(p, q))
                        } else {
                            let h = hop[i] as isize;
                            (vcreate_u32(*p as u64 | (*q as u64) << 32), vcreate_u32(*p.offset(h) as u64 | (*q.offset(h) as u64) << 32))
                        };
                        let full = vget_low_u32(solid);
                        let (l, r) = (vmovl_u8(vreinterpret_u8_u32(vorr_u32(l, full))), vmovl_u8(vreinterpret_u8_u32(vorr_u32(r, full))));
                        let (fx, fy) = (weights[0][i] as u16, weights[1][i] as u16);
                        // Entre quatre voisins : d'abord en largeur, puis en hauteur.
                        let h = vmlaq_n_u16(vmulq_n_u16(l, 256u16.wrapping_sub(fx)), r, fx);
                        vshrn_n_u32::<16>(vmlal_n_u16(vmull_n_u16(vget_low_u16(h), 256u16.wrapping_sub(fy)), vget_high_u16(h), fy))
                    };
                    (vcombine_u16(soft(0), soft(1)), vcombine_u16(soft(2), soft(3)))
                    }
                };
                if clear { vreinterpretq_u8_u32(vdupq_n_u32(turned)) } else if white && K & TWICE == 0 { vcombine_u8(vmovn_u16(s0), vmovn_u16(s1)) } else {
                    let h = vreinterpretq_u8_u32(if even { hue } else { tint(step, inv) });
                    let (h0, h1) = (vmovl_u8(vget_low_u8(h)), vmovl_u8(vget_high_u8(h)));
                    let tinted = |s, h| {
                        let c = vmulq_u16(s, h);
                        let c = if K & TWICE != 0 { vshlq_u16(vminq_u16(c, most), lift) } else { c };
                        vmovn_u16(by255(vaddq_u16(c, vdupq_n_u16(63))))
                    };
                    vcombine_u8(tinted(s0, h0), tinted(s1, h1))
                }
                };
                // Deux couleurs, dosées par `a` et par ce qui reste ; l'arrondi est celui du calcul à virgule.
                let dose = |c: uint8x16_t, a: uint8x16_t, o: uint8x16_t| {
                    let r = vmvnq_u8(a);
                    let half = |c: uint8x8_t, a: uint8x8_t, o: uint8x8_t, r: uint8x8_t| vmovn_u16(by255(vaddq_u16(vmlal_u8(vmull_u8(c, a), o, r), vshrq_n_u16::<2>(vaddw_u8(vdupq_n_u16(255), a)))));
                    vcombine_u8(half(vget_low_u8(c), vget_low_u8(a), vget_low_u8(o), vget_low_u8(r)), half(vget_high_u8(c), vget_high_u8(a), vget_high_u8(o), vget_high_u8(r)))
                };
                let c = if K & FOG == 0 { c } else {
                    // La part de l'objet, puis celle du brouillard ; la transparence n'y touche pas.
                    let part = vcvtq_u32_f32(vaddq_f32(vmulq_f32(vminq_f32(vmaxq_f32(vmulq_f32(line(12), inv), none), vdupq_n_f32(1.0)), all(255.0)), all(0.5)));
                    let part = vreinterpretq_u8_u32(vorrq_u32(vmulq_n_u32(part, 0x01_0101), vdupq_n_u32(0xFF00_0000)));
                    dose(c, part, vreinterpretq_u8_u32(mist))
                };
                on = vandq_u32(on, vcgeq_u32(vshrq_n_u32::<24>(vreinterpretq_u32_u8(c)), cut));
                let to = paper.0.add(here * wide as usize);
                let old = open(to);
                let mut kept = old;
                if K & MARK != 0 && let Some([f, v, k]) = self.stencil {
                    // Le pochoir vit dans la transparence de l'image.
                    let (st, k, new) = (vshrq_n_u32::<24>(old), vdupq_n_u32(k), vdupq_n_u32(v));
                    let (a, b) = (vandq_u32(new, k), vandq_u32(st, k));
                    on = vandq_u32(on, match f { 0 => vdupq_n_u32(0), 1 => vdupq_n_u32(!0), 2 => vceqq_u32(a, b), 3 => vmvnq_u32(vceqq_u32(a, b)), 4 => vcltq_u32(a, b), 5 => vcleq_u32(a, b), 6 => vcgtq_u32(a, b), _ => vcgeq_u32(a, b) });
                    let st = match self.ops[2] { 1 => vdupq_n_u32(0), 2 => low(new, 255), 3 => veorq_u32(st, vdupq_n_u32(255)), 4 => vminq_u32(vaddq_u32(st, vdupq_n_u32(1)), vdupq_n_u32(255)), 5 => vqsubq_u32(st, vdupq_n_u32(1)), _ => st };
                    kept = vorrq_u32(low(old, 0xFF_FFFF), vshlq_n_u32::<24>(st));
                }
                let c = if K & MIX == 0 || clear { c } else {
                    let a = vqtbl1q_u8(c, alphas);
                    if add { vqaddq_u8(dose(c, a, vdupq_n_u8(0)), vreinterpretq_u8_u32(old)) } else { dose(c, a, vreinterpretq_u8_u32(old)) }
                };
                if self.zwrite {
                    let kept = vmovn_u32(on);
                    let to = heights.add(here);
                    vst1_u16(to, vbsl_u16(kept, z, vld1_u16(to)));
                    // L'écho ne retient que ce qui est vraiment dessiné.
                    if let Some(e) = depths { let e = e.add(here); vst1_u16(e, vbsl_u16(kept, z, vld1_u16(e))) }
                }
                let c = if self.dither { vqsubq_u8(vqaddq_u8(c, lighter), darker) } else { c };
                let new = vbslq_u32(vdupq_n_u32(0xFF_FFFF), vreinterpretq_u32_u8(c), kept);
                let echo = paper.1.map(|e| e.add(here * wide as usize));
                if ff == 3 {
                    vst1q_u32(to as *mut u32, vbslq_u32(on, new, old));
                    if let Some(e) = echo { let e = e as *mut u32; vst1q_u32(e, vbslq_u32(on, new, vld1q_u32(e))) }
                } else {
                    let (on, new) = (vmovn_u32(on), shut(new));
                    for to in [Some(to), echo].into_iter().flatten() { let to = to as *mut u16; vst1_u16(to, vbsl_u16(on, new, vld1_u16(to))) }
                }
            }
        }
        x0 + count.min(long)
    }
    /// Les mélanges plus rares : additions, ombres, reflets.
    #[inline(always)]
    fn mingle(&self, [src, dst, eq]: [u32; 3], c: F4, o: F4, da: f32) -> F4 {
        let (one, n) = (F4::all(1.0), F4::all(1.0 / 255.0));
        let sa = c.floats()[3];
        let f = |k: u32, other: F4, fix: &[f32; 3]| match k {
            0 => other * n, 1 => one - other * n, 2 => F4::all(sa / 255.0), 3 => F4::all(1.0 - sa / 255.0), 4 => F4::all(da / 255.0), 5 => F4::all(1.0 - da / 255.0),
            6 => F4::all(sa / 127.5), 7 => F4::all(1.0 - (sa / 127.5).min(1.0)), 8 => F4::all(da / 127.5), 9 => F4::all(1.0 - (da / 127.5).min(1.0)), _ => F4::new([fix[0], fix[1], fix[2], 0.0]) * n,
        };
        let (a, b) = (c * f(src, o, &self.fix[0]), o * f(dst, c, &self.fix[1]));
        match eq { 0 => a + b, 1 => a - b, 2 => b - a, 3 => c.min(o), 4 => c.max(o), _ => (c - o).max(o - c) }
    }
    /// Pose une couleur en laissant la transparence déjà là.
    #[inline(always)]
    fn put(&self, ff: u32, at: u32, x: u32, c: u32) {
        if ff == 3 { let at = at + x * 4; self.m.w32(at, c & 0xFF_FFFF | self.m.r32(at) & 0xFF00_0000) } else {
            let at = at + x * 2;
            let old = full(self.m.r16(at) as u32, ff);
            self.m.w16(at, small(c & 0xFF_FFFF | old & 0xFF00_0000, ff) as u16)
        }
    }
    #[inline(always)]
    fn dot(&self, x: i32, y: i32, z: f32, uv: [f32; 2], mut c: [f32; 4], spec: [f32; 3], fog: f32) {
        let (func, tex_alpha, double, stencil, ctest, dither, linear) = (self.func, self.tex_alpha, self.double, self.stencil, self.ctest, self.dither, self.linear);
        let (blend, fogged, ff) = (self.blend, self.fog, self.ff);
        let (za, z) = (self.zb + (y as u32 * self.zw + x as u32) * 2, z as u32 & 0xFFFF);
        let near = self.ztest == 1 || passes(self.ztest, z, self.m.r16(za) as u32);
        if !near && stencil.is_none() { return }
        if let Some(t) = self.tex {
            let s = self.sample(t, uv, linear);
            let a = if tex_alpha { s[3] / 255.0 } else { 1.0 };
            // Un point tout à fait transparent ne change rien à l'image : la plupart des dessins en sont pleins.
            if a == 0.0 && func == 0 && blend == Some([2, 3, 0]) && stencil.is_none() && ctest.is_none() && !dither {
                if self.zwrite && self.atest.is_none_or(|[f, v, k]| passes(f, 0, v & k)) { self.m.w16(za, z as u16) }
                return;
            }
            const ONE: f32 = 1.0 / 255.0;
            if func == 0 { c = std::array::from_fn(|i| if i < 3 || tex_alpha { c[i] * s[i] * ONE } else { c[i] }) } else { for i in 0..3 {
                c[i] = match func {
                    1 => c[i] * (1.0 - a) + s[i] * a,
                    2 => c[i] * (1.0 - s[i] / 255.0) + self.env[i] * s[i] / 255.0,
                    3 => s[i],
                    _ => c[i] + s[i],
                };
            } }
            if tex_alpha && func != 0 { c[3] = match func { 1 => c[3], 3 => s[3], _ => c[3] * a } }
        }
        if double { for v in &mut c[..3] { *v *= 2.0 } }
        for i in 0..3 { c[i] += spec[i] }
        if let Some(f) = fogged { for i in 0..3 { c[i] = f[i] + (c[i].min(255.0) - f[i]) * fog } }
        let mut c = c.map(|v| (v + 0.25).max(0.0).min(255.0));
        if let Some([f, v, k]) = self.atest && !passes(f, c[3] as u32 & k, v & k) { return }
        // Tout à fait transparent : rien à changer.
        if c[3] < 1.0 && blend == Some([2, 3, 0]) && stencil.is_none() && ctest.is_none() && !dither { if self.zwrite { self.m.w16(za, z as u16) } return }
        if let Some([f, v, k]) = ctest { let q = c[0] as u32 | (c[1] as u32) << 8 | (c[2] as u32) << 16; if !passes(f, q & k, v & k) { return } }
        let at = self.fb + (y as u32 * self.fw + x as u32) * if ff == 3 { 4 } else { 2 };
        let old = if ff == 3 { self.m.r32(at) } else { full(self.m.r16(at) as u32, ff) };
        let mut st = old >> 24;
        if let Some([f, v, k]) = stencil {
            let hit = passes(f, v & k, st & k);
            let op = if !hit { self.ops[0] } else if !near { self.ops[1] } else { self.ops[2] };
            st = mark(op, v, st);
            if !hit || !near { return self.write(ff, at, old & 0xFF_FFFF | st << 24, old) }
        }
        if self.zwrite { self.m.w16(za, z as u16) }
        if blend == Some([2, 3, 0]) && c[3] == 255.0 {
            for v in &mut c[..3] { *v = (*v + 0.25).min(255.0) }
        } else if blend == Some([2, 3, 0]) {
            let a = c[3] * (1.0 / 255.0);
            let o: [f32; 4] = std::array::from_fn(|i| (old >> (i * 8) & 255) as i32 as f32);
            let v: [f32; 4] = std::array::from_fn(|i| (c[i] * a + o[i] * (1.0 - a) + 0.25).min(255.0));
            c = [v[0], v[1], v[2], c[3]];
        } else if let Some([src, dst, eq]) = blend {
            let o = rgb(old);
            let da = (old >> 24) as f32;
            let f = |k: u32, i: usize, other: &[f32; 3], fix: &[f32; 3]| -> f32 {
                match k {
                    0 => other[i] / 255.0, 1 => 1.0 - other[i] / 255.0, 2 => c[3] / 255.0, 3 => 1.0 - c[3] / 255.0, 4 => da / 255.0, 5 => 1.0 - da / 255.0,
                    6 => c[3] / 127.5, 7 => 1.0 - (c[3] / 127.5).min(1.0), 8 => da / 127.5, 9 => 1.0 - (da / 127.5).min(1.0), _ => fix[i] / 255.0,
                }
            };
            let s = [c[0], c[1], c[2]];
            let v: [f32; 3] = std::array::from_fn(|i| {
                let (a, b) = (s[i] * f(src, i, &o, &self.fix[0]), o[i] * f(dst, i, &s, &self.fix[1]));
                match eq { 0 => a + b, 1 => a - b, 2 => b - a, 3 => s[i].min(o[i]), 4 => s[i].max(o[i]), _ => (s[i] - o[i]).abs() }
            });
            for i in 0..3 { c[i] = (v[i] + 0.25).clamp(0.0, 255.0) }
        }
        if dither { let k = self.r[0xE2 + (y & 3) as usize] >> ((x & 3) * 4) & 15; let k = if k > 7 { k as f32 - 16.0 } else { k as f32 }; for v in &mut c[..3] { *v = (*v + k).clamp(0.0, 255.0) } }
        let a = if self.clear { c[3] as u32 } else { st };
        self.write(ff, at, c[0] as u32 | (c[1] as u32) << 8 | (c[2] as u32) << 16 | a << 24, old);
    }
    #[inline(always)]
    fn write(&self, ff: u32, at: u32, v: u32, old: u32) {
        let v = v & !self.keep | old & self.keep;
        if ff == 3 { self.m.w32(at, v) } else { self.m.w16(at, small(v, ff) as u16) }
    }
}
