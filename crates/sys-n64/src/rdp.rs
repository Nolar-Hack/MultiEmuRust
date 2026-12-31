//! Puce de dessin : elle lit la liste des formes préparée par le jeu et les peint en mémoire.
//!
//! Comportement d'après ares et parallel-rdp (voir THIRD-PARTY.md). Le décodage se fait ici ; les
//! pixels sont fabriqués par une équipe de fils d'exécution, chacun tenant ses lignes.

use crate::chip::{Fine, Patch};
use crate::pixel::{self, *};
use crate::ram::{Ram, persist_list};
use emu_core::crew::{Crew, hands};
use emu_core::{Persist, StateIo};
use std::collections::HashMap;
use std::sync::Arc;

/// Finesse de l'image et goûts de chacun.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Look { pub scale: u32, pub smooth: bool, pub blocky: bool, pub chip: bool }

#[derive(Clone, Copy, Default, PartialEq)]
struct Tile { format: u8, size: u8, line: u32, tmem: u32, palette: u32, mask: [i32; 2], shift: [i32; 2], mirror: [bool; 2], clamp: [bool; 2], low: [i32; 2], high: [i32; 2] }

/// Un côté de triangle : position et pente, en 65536es de pixel.
#[derive(Clone, Copy)]
struct Edge { x: i32, dx: i32 }

enum Order {
    /// Reprend ce que le jeu a écrit lui-même dans l'image.
    Refresh(Arc<Target>, u32, Option<Arc<Patch>>),
    /// Aplat : bornes en pixels, droite et bas exclus.
    Fill { t: Arc<Target>, value: u32, x: [i32; 2], y: [i32; 2], field: Option<u32> },
    Triangle { st: Arc<Style>, sh: Shape, y: [i32; 3], major: Edge, minor: [Edge; 2], left: bool, seed: u32 },
    Rectangle { st: Arc<Style>, sh: Shape, x: [i32; 2], y: [i32; 2], seed: u32 },
}

/// Lignes voisines confiées au même fil.
const BAND: i32 = 4;

fn draw(ram: &Ram, k: usize, n: usize, o: &Order) {
    let mine = |y: i32| (y / BAND) as usize % n == k;
    match o {
        Order::Refresh(t, rows, patch) => for y in 0..*rows { if mine(y as i32) { t.refresh(ram, y, patch.as_deref()) } },
        Order::Fill { t, value, x, y, field } => for y in y[0]..y[1] {
            if !mine(y) || field.is_some_and(|f| y as u32 & 1 != f) { continue }
            fill(t, ram, *value, y, x[0], x[1]);
        },
        Order::Rectangle { st, sh, x, y, seed } => {
            // En quarts de pixel : tout pixel touché est peint.
            let [cx0, cy0, cx1, cy1] = st.clip;
            let mut reg = None;
            for line in (y[0].max(cy0) >> 2).max(0)..(y[1].min(cy1) + 3) >> 2 {
                if !mine(line) || st.field.is_some_and(|f| line as u32 & 1 != f) { continue }
                let reg = reg.get_or_insert_with(|| st.table());
                span::<false>(st, sh, reg, ram, line, x[0].max(cx0) >> 2, ((x[1].min(cx1) + 3) >> 2).min(st.color.pitch as i32), *seed);
                if st.color.own() > 0 && (line as u32) < st.color.rows {
                    let s = st.color.scale as i32;
                    for j in 0..s {
                        let y = line * s + j;
                        span::<true>(st, sh, reg, ram, y, (x[0].max(cx0) * s) >> 2, ((x[1].min(cx1) * s + 3) >> 2).min(st.color.pitch as i32 * s), *seed);
                    }
                }
            }
        }
        Order::Triangle { st, sh, y, major, minor, left, seed } => {
            let [yh, ym, yl] = *y;
            let base = (yh >> 2) as i64;
            let one = |reg: &mut [L; REGS], fine: bool, row: i32, s: i32| {
                // Position de la ligne en quarts de ligne d'origine, multipliée par la finesse.
                let q = row as i64 * 4;
                let s64 = s as i64;
                if q < yh as i64 * s64 || q >= yl as i64 * s64 { return }
                let along = |e: &Edge, from4: i64| e.x as i64 * s64 + e.dx as i64 * (q - from4 * s64) / 4;
                let a = along(major, base * 4);
                let b = if q < ym as i64 * s64 { along(&minor[0], base * 4) } else { along(&minor[1], ym as i64) };
                let (l, r) = if *left { (a, b) } else { (b, a) };
                let ceil = |v: i64| ((v + 0xFFFF) >> 16) as i32;
                let x0 = ceil(l).max((st.clip[0] * s + 3) >> 2).max(0);
                let x1 = ceil(r).min((st.clip[2] * s + 3) >> 2).min(st.color.pitch as i32 * s);
                if x0 < x1 { if fine { span::<true>(st, sh, reg, ram, row, x0, x1, *seed) } else { span::<false>(st, sh, reg, ram, row, x0, x1, *seed) } }
            };
            let mut reg = None;
            for line in (yh.max(st.clip[1]) >> 2).max(0)..(yl.min(st.clip[3]) + 3) >> 2 {
                if !mine(line) || st.field.is_some_and(|f| line as u32 & 1 != f) { continue }
                let reg = reg.get_or_insert_with(|| st.table());
                one(reg, false, line, 1);
                let s = st.color.own() as i32;
                if s > 0 && (line as u32) < st.color.rows { for j in 0..s { one(reg, true, line * s + j, s) } }
            }
        }
    }
}

fn fill(t: &Target, ram: &Ram, value: u32, y: i32, x0: i32, x1: i32) {
    let row = y as u32 * t.pitch;
    for x in x0..x1 {
        let i = row + x as u32;
        let v = match t.bytes { 1 => value >> ((3 - (i & 3)) * 8) & 255, 2 => if (t.addr / 2 + i) & 1 == 0 { value >> 16 } else { value & 0xFFFF }, _ => value };
        store(t, ram, i, v);
        if t.own() > 0 && i < t.pitch * t.rows {
            let s = t.scale;
            let f = if t.depth { unpack_z(v as i32) << 4 | ((v & 3) << 2) as i32 } else { (full(v, t.bytes) | 0xFF00_0000) as i32 } as u32;
            for j in 0..s { for k in 0..s { t.fine.set32((((y as u32 * s + j) * t.pitch + x as u32) * s + k) as usize * 4, f) } }
        }
    }
}

type TexKey = (u64, [u32; 3]);

pub struct Rdp {
    start: u32, end: u32, cur: u32, start_valid: bool, xbus: bool, freeze: bool,
    /// Ordre commencé, dont la suite n'est pas encore arrivée.
    part: Vec<u64>,
    tmem: Box<[u8; 0x1000]>,
    tiles: [Tile; 8],
    modes: u64, combine: u64,
    fill_color: u32, fog: u32, blend: u32, prim: u32, env: u32,
    prim_lod: i32, min_level: i32, prim_z: u32,
    key: [i32; 6], convert: [i32; 6],
    scissor: [i32; 4], field: Option<u32>,
    source: [u32; 4], // adresse, largeur, taille, format
    color: [u32; 4],
    depth: u32,
    /// Le jeu a demandé à savoir quand tout est peint ; et combien de pixels cela fait.
    pub sync: bool,
    pub work: u64,
    crew: Crew<Order>,
    targets: Vec<Arc<Target>>,
    current: Option<(Arc<Target>, Option<Arc<Target>>)>,
    style: Option<Arc<Style>>,
    /// Zones peintes depuis la dernière attente : début, fin, largeur.
    fresh: Vec<(u32, u32, u32)>,
    /// Zones de mémoire où il reste peut-être à peindre, et le repère au bout duquel c'est fait ;
    /// `u64::MAX` tant qu'on y dessine encore.
    pending: Vec<(u32, u32, u64)>,
    textures: HashMap<TexKey, Arc<Vec<u32>>>,
    /// Change à chaque écriture dans la mémoire de textures ; et la dernière texture tirée de chaque case.
    edits: u64,
    lately: [Option<(u64, Tile, u64, bool, Tex)>; 8],
    ram: Arc<Ram>,
    look: Look,
    seed: u32,
    /// La puce graphique, si elle se charge de la copie fine ; et jusqu'où l'équipe doit avoir fini avant de lui envoyer la suite.
    chip: Option<Box<Fine>>,
    due: u64,
    #[cfg(all(target_arch = "aarch64", target_os = "android"))]
    pens: Option<crate::jit_pixel::Pens>,
}

impl Persist for Tile {
    fn persist(&mut self, s: &mut StateIo) {
        let Self { format, size, line, tmem, palette, mask, shift, mirror, clamp, low, high } = self;
        (format.persist(s), size.persist(s), line.persist(s), tmem.persist(s), palette.persist(s), mask.persist(s), shift.persist(s), mirror.persist(s), clamp.persist(s), low.persist(s), high.persist(s));
    }
}
impl Persist for Rdp {
    fn persist(&mut self, s: &mut StateIo) {
        self.crew.wait();
        let (mut some, mut odd) = (self.field.is_some(), self.field.unwrap_or(0));
        for v in [&mut self.start, &mut self.end, &mut self.cur, &mut self.fill_color, &mut self.fog, &mut self.blend, &mut self.prim, &mut self.env, &mut self.prim_z, &mut self.depth, &mut odd, &mut self.seed] { v.persist(s) }
        for v in [&mut self.start_valid, &mut self.xbus, &mut self.freeze, &mut self.sync, &mut some] { v.persist(s) }
        self.field = some.then_some(odd);
        persist_list(&mut self.part, s);
        self.tmem.persist(s);
        for t in &mut self.tiles { t.persist(s) }
        (self.modes.persist(s), self.combine.persist(s), self.work.persist(s), self.prim_lod.persist(s), self.min_level.persist(s));
        (self.key.persist(s), self.convert.persist(s), self.scissor.persist(s), self.source.persist(s), self.color.persist(s));
        (self.style, self.current) = (None, None);
        self.edits += 1;
        (self.fresh.clear(), self.pending.clear());
    }
}

fn length(op: u32) -> usize {
    match op { 0x08 => 4, 0x09 => 6, 0x0A => 12, 0x0B => 14, 0x0C => 12, 0x0D => 14, 0x0E => 20, 0x0F => 22, 0x24 | 0x25 => 2, _ => 1 }
}

impl Rdp {
    pub fn new(ram: Arc<Ram>, look: Look) -> Self {
        Self {
            start: 0, end: 0, cur: 0, start_valid: false, xbus: false, freeze: false, part: vec![], tmem: Box::new([0; 0x1000]), tiles: [Tile::default(); 8],
            modes: 0, combine: 0, fill_color: 0, fog: 0, blend: 0, prim: 0, env: 0, prim_lod: 0, min_level: 0, prim_z: 0, key: [0; 6], convert: [0; 6],
            scissor: [0; 4], field: None, source: [0; 4], color: [0; 4], depth: 0, sync: false, work: 0, crew: Self::team(&ram, false), targets: vec![], current: None, style: None,
            fresh: vec![], pending: vec![], textures: HashMap::new(), edits: 0, lately: Default::default(), ram, look, seed: 1, chip: None, due: 0,
            #[cfg(all(target_arch = "aarch64", target_os = "android"))]
            pens: crate::jit_pixel::Pens::new(),
        }
    }
    /// Quand la puce fait l'image fine, il reste peu à dessiner : moins de monde, donc moins d'attentes.
    fn team(ram: &Arc<Ram>, helped: bool) -> Crew<Order> {
        let ram = ram.clone();
        Crew::new(hands(if helped { 2 } else { 4 }), Arc::new(move |k, n, o| draw(&ram, k, n, o)))
    }
    fn chip(look: Look) -> Option<Box<Fine>> { if look.chip && look.scale > 1 && !cfg!(test) { Fine::new(look.scale).map(Box::new) } else { None } }
    /// Donne à la puce tout ce qui attend.
    fn ship(&mut self) {
        let Some(c) = &mut self.chip else { return };
        self.crew.wait_for(self.due);
        c.flush();
    }
    /// Une forme pour la puce. Ses planches de textures sont parfois pleines : on les vide et on recommence.
    fn also(&mut self, f: impl Fn(&mut Fine) -> bool) {
        let Some(c) = &mut self.chip else { return };
        if !c.full() && f(c) { return }
        self.ship();
        if let Some(c) = &mut self.chip && !f(c) { c.empty(); f(c); }
    }
    /// La puce a lâché : le processeur reprend tout.
    fn rescue(&mut self) {
        if !self.chip.as_ref().is_some_and(|c| c.dead()) { return }
        self.crew.wait();
        self.hire(None);
        self.targets.clear();
        self.leave();
    }
    /// Confie l'image fine à la puce, ou à l'équipe. Tout ce qui attendait est fini.
    fn hire(&mut self, chip: Option<Box<Fine>>) {
        if chip.is_some() != self.chip.is_some() {
            self.crew = Self::team(&self.ram, chip.is_some());
            self.pending.clear();
            self.fresh.clear();
            self.due = 0;
        }
        self.chip = chip;
    }
    pub fn look(&self) -> Look { self.look }
    pub fn restyle(&mut self, look: Look) {
        if look == self.look { return }
        self.crew.wait();
        if (look.scale, look.chip) != (self.look.scale, self.look.chip) { self.hire(None); self.hire(Self::chip(look)) }
        self.look = look;
        self.targets.clear();
        self.textures.clear();
        self.leave();
    }
    /// Attend seulement ce qui se peint entre ces deux adresses.
    pub fn wait_at(&mut self, a: u32, b: u32) {
        let now = self.crew.mark();
        if let Some(n) = self.pending.iter().filter(|p| p.0 < b && a < p.1).map(|p| p.2.min(now)).max() { self.crew.wait_for(n) }
    }
    /// Les zones où il reste à peindre.
    pub fn busy(&mut self, out: &mut Vec<(u32, u32)>) {
        self.crew.send();
        out.clear();
        if !self.crew.done(self.crew.mark()) { out.extend(self.pending.iter().filter(|p| p.2 == u64::MAX || !self.crew.done(p.2)).map(|p| (p.0, p.1))) }
    }
    /// On quitte l'image en cours pour une autre.
    fn leave(&mut self) {
        let now = self.crew.mark();
        for p in &mut self.pending { p.2 = p.2.min(now) }
        (self.current, self.style) = (None, None);
    }

    // --- Registres ---

    pub fn read(&self, reg: u32) -> u32 {
        match reg & 7 {
            0 => self.start,
            1 => self.end,
            2 => self.cur,
            3 => self.xbus as u32 | (self.freeze as u32) << 1 | 0x80 | (self.start_valid as u32) << 10,
            _ => 0,
        }
    }
    pub fn write(&mut self, reg: u32, v: u32, ram: &Ram, dmem: &[u8; 0x1000]) {
        match reg & 7 {
            0 => { if !self.start_valid { self.start = v & 0xFF_FFF8 } self.start_valid = true }
            1 => {
                self.end = v & 0xFF_FFF8;
                if self.start_valid { self.cur = self.start; self.start_valid = false }
                self.pull(ram, dmem);
            }
            3 => {
                match v & 3 { 1 => self.xbus = false, 2 => self.xbus = true, _ => {} }
                match v >> 2 & 3 { 1 => { self.freeze = false; self.pull(ram, dmem) } 2 => self.freeze = true, _ => {} }
            }
            _ => {}
        }
    }
    fn pull(&mut self, ram: &Ram, dmem: &[u8; 0x1000]) {
        if self.freeze { return }
        while self.cur < self.end {
            let w = if self.xbus { let a = self.cur as usize & 0xFF8; u64::from_be_bytes(dmem[a..a + 8].try_into().unwrap()) } else { ram.r64(self.cur) };
            self.cur += 8;
            self.part.push(w);
            if self.part.len() >= length((self.part[0] >> 56) as u32 & 63) {
                let c = std::mem::take(&mut self.part);
                self.command(&c);
                self.part = c;
                self.part.clear();
            }
        }
        if self.sync { self.crew.send() } else { self.crew.nudge() }
    }

    fn command(&mut self, c: &[u64]) {
        let w = c[0];
        let f = |at: u32, bits: u32| (w >> at) as u32 & ((1u64 << bits) - 1) as u32;
        let op = f(56, 6);
        match op {
            0x08..=0x0F => self.triangle(op, c),
            0x24 | 0x25 => self.rectangle(op == 0x25, w, Some(c[1])),
            0x36 => if self.modes >> 52 & 3 == 3 { self.flat(w) } else { self.rectangle(false, w, None) },
            0x29 => {
                self.sync = true;
                // L'image est finie : la puce peut la préparer, si l'équipe ne la retient pas.
                if self.chip.is_some() && self.crew.done(self.due) {
                    self.ship();
                    if let (Some(c), Some((t, _))) = (&mut self.chip, &self.current) { c.guess(t) }
                }
            }
            0x2A => { for k in 0..2 { self.key[k + 1] = f(24 - 8 * k as u32 * 2, 8) as i32; self.key[k + 4] = f(16 - 16 * k as u32, 8) as i32 } self.style = None }
            0x2B => { (self.key[0], self.key[3]) = (f(8, 8) as i32, f(0, 8) as i32); self.style = None }
            0x2C => {
                for k in 0..6 { let v = f(45 - 9 * k as u32, 9) as i32; self.convert[k] = if k < 4 { (v << 23 >> 23) * 2 + 1 } else { v } }
                self.style = None;
            }
            0x2D => {
                self.scissor = [f(44, 12) as i32, f(32, 12) as i32, f(12, 12) as i32, f(0, 12) as i32];
                self.field = (f(25, 1) != 0).then(|| f(24, 1));
                self.style = None;
            }
            0x2E => { self.prim_z = w as u32; self.style = None }
            0x2F => { self.modes = w; self.style = None }
            0x30 => self.load_palette(w),
            0x32 => {
                let t = &mut self.tiles[f(24, 3) as usize];
                (t.low, t.high) = ([f(44, 12) as i32, f(32, 12) as i32], [f(12, 12) as i32, f(0, 12) as i32]);
                self.style = None;
            }
            0x33 => self.load_block(w),
            0x34 => self.load_tile(w),
            0x35 => {
                let t = &mut self.tiles[f(24, 3) as usize];
                (t.format, t.size, t.line, t.tmem, t.palette) = (f(53, 3) as u8, f(51, 2) as u8, f(41, 9), f(32, 9), f(20, 4));
                (t.clamp, t.mirror) = ([f(9, 1) != 0, f(19, 1) != 0], [f(8, 1) != 0, f(18, 1) != 0]);
                (t.mask, t.shift) = ([f(4, 4) as i32, f(14, 4) as i32], [f(0, 4) as i32, f(10, 4) as i32]);
                self.style = None;
            }
            0x37 => self.fill_color = w as u32,
            0x38 => { self.fog = w as u32; self.style = None }
            0x39 => { self.blend = w as u32; self.style = None }
            0x3A => { (self.prim, self.prim_lod, self.min_level) = (w as u32, f(32, 8) as i32, f(40, 5) as i32); self.style = None }
            0x3B => { self.env = w as u32; self.style = None }
            0x3C => { self.combine = w; self.style = None }
            0x3D => self.source = [f(0, 24), f(32, 10) + 1, f(51, 2), f(53, 3)],
            0x3E => { self.depth = f(0, 24) & !1; self.leave() }
            0x3F => {
                self.color = [f(0, 24), f(32, 10) + 1, f(51, 2), f(53, 3)];
                self.leave();
            }
            _ => {}
        }
    }

    // --- Images où l'on dessine ---

    fn target(&mut self, addr: u32, pitch: u32, bytes: u32, depth: bool, least: u32) -> Arc<Target> {
        let s = if self.look.scale > 1 || self.look.smooth { self.look.scale } else { 0 };
        let rows = (((self.scissor[3] + 3) >> 2) as u32).max(least).clamp(240, 1024);
        // Pour la puce, l'image et ses profondeurs ont la même taille.
        let apart = self.chip.is_some();
        let rows = if apart { [288, 576, 1024].into_iter().find(|n| *n >= rows).unwrap_or(1024) } else { rows };
        let same = |t: &Arc<Target>| t.addr == addr && t.pitch == pitch && t.bytes == bytes && t.depth == depth;
        let i = match self.targets.iter().position(|t| same(t) && t.rows >= rows) {
            Some(i) => i,
            None => {
                self.targets.retain(|t| !same(t));
                if self.targets.len() > 11 { self.targets.remove(0); }
                self.targets.push(Arc::new(Target::new(addr, pitch, bytes, rows, s, depth, apart)));
                self.targets.len() - 1
            }
        };
        // Les plus utiles restent en fin de liste.
        let t = self.targets.remove(i);
        self.targets.push(t.clone());
        t
    }
    fn touch(&mut self, t: &Target) -> bool {
        let (a, b) = (t.addr, t.addr + t.pitch * t.bytes * ((self.scissor[3] + 3) >> 2) as u32);
        let clash = self.fresh.iter().any(|f| f.0 < b && a < f.1 && (f.2 != t.pitch * t.bytes || (f.0.abs_diff(a)) % (f.2 * BAND as u32) != 0));
        if clash { self.fresh.clear() }
        if !self.fresh.iter().any(|f| f.0 == a && f.1 >= b && f.2 == t.pitch * t.bytes) { self.fresh.push((a, b, t.pitch * t.bytes)) }
        let c = &self.crew;
        self.pending.retain(|p| p.2 == u64::MAX || !c.done(p.2));
        // Les images de la puce ont des lignes en trop : les compter ferait attendre le jeu pour rien.
        let rows = ((self.scissor[3] + 3) >> 2) as u32;
        self.pending.push((a, t.addr + t.pitch * t.bytes * if t.apart { rows.max(240) } else { t.rows.max(rows) }, u64::MAX));
        clash
    }
    fn renew(&mut self, t: &Arc<Target>, rows: u32, apart: bool) {
        if t.scale == 0 { return }
        let patch = t.apart.then(|| Arc::new(Patch::default()));
        self.crew.push(Order::Refresh(t.clone(), rows, patch.clone()), apart);
        if let (Some(c), Some(p)) = (&mut self.chip, patch) { c.patch(t, p); self.due = self.crew.mark() }
    }
    fn screens(&mut self) -> (Arc<Target>, Option<Arc<Target>>) {
        let with_z = self.modes >> 4 & 3 != 0 && self.modes >> 52 & 3 < 2;
        if let Some((c, z)) = &self.current && (z.is_some() || !with_z) { return (c.clone(), z.clone()) }
        let [addr, pitch, size, _] = self.color;
        let bytes = [1, 1, 2, 4][size as usize];
        let rows = ((self.scissor[3] + 3) >> 2) as u32;
        let c = match &self.current { Some((c, _)) => c.clone(), None => {
            // Les profondeurs sont parfois déjà là, dans une taille plus grande.
            let least = if self.chip.is_some() { self.targets.iter().filter(|t| t.depth && (t.addr, t.pitch) == (self.depth, pitch)).map(|t| t.rows).max().unwrap_or(0) } else { 0 };
            let c = self.target(addr, pitch, bytes, bytes == 2 && addr == self.depth, least);
            let apart = self.touch(&c);
            self.renew(&c, rows, apart);
            c
        } };
        let z = with_z.then(|| {
            let z = self.target(self.depth, pitch, 2, true, if c.apart { c.rows } else { 0 });
            let apart = self.touch(&z);
            self.renew(&z, rows, apart);
            z
        });
        self.current = Some((c.clone(), z.clone()));
        (c, z)
    }

    // --- Réglages ---

    fn style(&mut self, tile: usize, levels: usize, textured: bool) -> Arc<Style> {
        if let Some(s) = &self.style && s.tile == tile && s.levels == levels && (!textured || !s.tex.is_empty()) { return s.clone() }
        let (color, depth) = self.screens();
        let (m, w) = (self.modes, self.combine);
        let bit = |b: u32| m >> b & 1 != 0;
        let two = |b: u32| (m >> b & 3) as u8;
        let kind = two(52);
        let c = |at: u32, bits: u32| (w >> at) as u8 & ((1u32 << bits) - 1) as u8;
        // Une source de couleur devient trois cases ; une source d'opacité, une seule.
        let common = |v: u8, k: u8| match v { 0 => COMBINED + k, 1 => TEX0 + k, 2 => TEX1 + k, 3 => PRIM + k, 4 => SHADE + k, 5 => ENV + k, _ => ZERO };
        let a = |v: u8, k: u8| match v { 6 => ONE, 7 => NOISE, _ => common(v, k) };
        let b = |v: u8, k: u8| match v { 6 => CENTER + k, 7 => K4, _ => common(v, k) };
        let cc = |v: u8, k: u8| match v { 6 => WIDTH + k, 7 => COMBINED + 3, 8 => TEX0 + 3, 9 => TEX1 + 3, 10 => PRIM + 3, 11 => SHADE + 3, 12 => ENV + 3, 13 => LOD, 14 => PRIM_LOD, 15 => K5, _ => common(v, k) };
        let d = |v: u8, k: u8| if v == 6 { ONE } else { common(v, k) };
        let ac = |v: u8| match v { 0 => LOD, 6 => PRIM_LOD, _ => common(v, 3) };
        let mix = |v: [u8; 8]| -> Mix {
            let rgb = |k| [a(v[0], k), b(v[1], k), cc(v[2], k), d(v[3], k)];
            [rgb(0), rgb(1), rgb(2), [d(v[4], 3), d(v[5], 3), ac(v[6]), d(v[7], 3)]]
        };
        let first = mix([c(52, 4), c(28, 4), c(47, 5), c(15, 3), c(44, 3), c(12, 3), c(41, 3), c(9, 3)]);
        let mut second = mix([c(37, 4), c(24, 4), c(32, 5), c(6, 3), c(21, 3), c(3, 3), c(18, 3), c(0, 3)]);
        let cycles = if kind == 1 { 2 } else { 1 };
        let copy = kind == 2;
        let blender = [[two(30), two(26), two(22), two(18)], [two(28), two(24), two(20), two(16)]];
        let force = bit(14);
        let mut uses = Uses::default();
        let mut look = |m: &Mix, swap: bool| for r in m {
            let [a, b, c, _] = *r;
            let useful = if a == b || c == ZERO { &r[3..] } else { &r[..] };
            for i in useful {
                match *i { TEX0..TEX1 => if swap { uses.tex1 = true } else { uses.tex0 = true }, TEX1..PRIM => if swap { uses.tex0 = true } else { uses.tex1 = true }, SHADE..ENV => uses.shade = true, NOISE => uses.noise = true, _ => {} }
            }
        };
        if cycles == 2 { look(&first, false); look(&second, true) } else { look(&second, false) }
        if copy { uses = Uses { tex0: true, ..Uses::default() } }
        // Au second passage, les deux textures ont échangé leurs places.
        if cycles == 2 { for i in second.as_flattened_mut() { if (TEX0..PRIM).contains(i) { *i ^= TEX0 ^ TEX1 } } }
        for (k, b) in blender.iter().take(cycles as usize).enumerate() {
            let last = k + 1 == cycles as usize;
            uses.memory |= b[0] == 1 || (b[2] == 1 && (!last || force) && b[3] != 3);
            uses.shade |= b[1] == 2;
        }
        let alpha_test = if !bit(0) { 0 } else if bit(1) && !copy { uses.noise = true; 2 } else { 1 };
        let rgba = |v: u32| [(v >> 24) as i32, (v >> 16 & 255) as i32, (v >> 8 & 255) as i32, (v & 255) as i32];
        let mut fixed = [0; REGS];
        fixed[PRIM as usize..][..4].copy_from_slice(&rgba(self.prim));
        fixed[ENV as usize..][..4].copy_from_slice(&rgba(self.env));
        fixed[ONE as usize] = 256;
        fixed[PRIM_LOD as usize] = self.prim_lod;
        (fixed[K4 as usize], fixed[K5 as usize]) = (self.convert[4], self.convert[5]);
        fixed[CENTER as usize..][..6].copy_from_slice(&self.key);
        let lod = bit(48) && cycles == 2;
        let mut tex = vec![];
        if textured {
            tex = vec![None; 8];
            let n = if lod { levels + 2 } else { 2 };
            for k in 0..n.min(8) { let k = (tile + k) & 7; tex[k] = Some(self.texture(k, copy)) }
        }
        let z_prim = bit(2).then(|| (((self.prim_z >> 16 & 0x7FFF) << 3) as i32, dz_code((self.prim_z & 0xFFFF) as i32)));
        let st = Arc::new(Style {
            #[cfg(all(target_arch = "aarch64", target_os = "android"))]
            kits: Default::default(),
            #[cfg(all(target_arch = "aarch64", target_os = "android"))]
            lods: Default::default(),
            cycles, copy, mix: [first, second], fixed, fog: rgba(self.fog), blend: rgba(self.blend), blender, force, alpha_test,
            alpha_cvg: bit(13), cvg_alpha: bit(12) && !copy, z_cmp: bit(4) && depth.is_some(), z_set: bit(5) && depth.is_some(), z_mode: two(10), z_prim, uses,
            persp: bit(51), filter: if !bit(45) || self.look.blocky { 0 } else if self.look.smooth { 2 } else { 1 },
            lod, detail: bit(50), sharpen: bit(49), min_level: self.min_level, tile, levels, tex, convert: [self.convert[0], self.convert[1], self.convert[2], self.convert[3]],
            color, depth, clip: self.scissor, field: self.field,
        });
        self.style = Some(st.clone());
        st
    }

    // --- Mémoire de textures ---

    fn tm(&self, a: u32) -> u32 { self.tmem[a as usize & 0xFFF] as u32 }

    /// Les textures peuvent venir d'une image tout juste dessinée : il faut alors l'attendre.
    fn settle(&mut self, a: u32, b: u32) {
        self.style = None;
        self.edits += 1;
        self.wait_at(a, b);
    }

    fn load_palette(&mut self, w: u64) {
        let f = |at: u32, bits: u32| (w >> at) as u32 & ((1 << bits) - 1);
        let (sl, tl, sh, tile) = (f(44, 12) >> 2, f(32, 12) >> 2, f(12, 12) >> 2, f(24, 3) as usize);
        let from = self.source[0] + (tl * self.source[1] + sl) * 2;
        let n = (sh + 1).saturating_sub(sl).min(256);
        self.settle(from, from + n * 2);
        let to = self.tiles[tile].tmem * 8;
        for i in 0..n {
            let v = self.ram.r16(from + i * 2).to_be_bytes();
            for k in 0..4 { let a = ((to + i * 8 + k * 2) & 0xFFF) as usize; self.tmem[a..a + 2].copy_from_slice(&v) }
        }
        let t = &mut self.tiles[tile];
        (t.low, t.high) = ([f(44, 12) as i32, f(32, 12) as i32], [f(12, 12) as i32, f(0, 12) as i32]);
    }

    /// Range huit octets ; sur une ligne impaire, les deux moitiés sont échangées.
    fn place(&mut self, to: u32, from: u32, odd: bool) {
        for k in 0..2 {
            let v = self.ram.r32((from + k * 4) & 0x7F_FFFF).to_be_bytes();
            let a = ((to + ((k ^ odd as u32) * 4)) & 0xFFC) as usize;
            self.tmem[a..a + 4].copy_from_slice(&v);
        }
    }
    /// En 32 bits, rouge et vert vont dans la première moitié, bleu et opacité dans la seconde.
    /// En vidéo, c'est la teinte dans la première et la lumière dans la seconde.
    fn place_wide(&mut self, to: u32, from: u32, odd: bool, video: bool) {
        for k in 0..4 {
            let mut v = self.ram.r32((from + k * 4) & 0x7F_FFFF).to_be_bytes();
            if video { v.swap(1, 2) }
            let a = ((to + k * 2) ^ (odd as u32 * 4)) & 0x7FE;
            let a = a as usize;
            self.tmem[a..a + 2].copy_from_slice(&v[..2]);
            self.tmem[a + 0x800..a + 0x802].copy_from_slice(&v[2..]);
        }
    }

    fn load_block(&mut self, w: u64) {
        let f = |at: u32, bits: u32| (w >> at) as u32 & ((1 << bits) - 1);
        let (sl, tl, sh, dxt, tile) = (f(44, 12), f(32, 12), f(12, 12), f(0, 12), f(24, 3) as usize);
        let size = self.source[2];
        let from = (self.source[0] + (((tl * self.source[1] + sl) << size) >> 1)) & !7;
        let n = ((((sh + 1).saturating_sub(sl)) << size) / 2 + 7) / 8;
        self.settle(from, from + n * 8);
        let to = self.tiles[tile].tmem * 8;
        let mut t = 0;
        let video = self.tiles[tile].format == 1;
        if self.tiles[tile].size == 3 || video {
            for i in 0..n / 2 { self.place_wide(to + i * 8, from + i * 16, t >> 11 & 1 != 0, video); t += dxt * 2 }
        } else {
            for i in 0..n { self.place(to + i * 8, from + i * 8, t >> 11 & 1 != 0); t += dxt }
        }
        let t = &mut self.tiles[tile];
        (t.low, t.high) = ([sl as i32, tl as i32], [sh as i32, dxt as i32]);
    }

    fn load_tile(&mut self, w: u64) {
        let f = |at: u32, bits: u32| (w >> at) as u32 & ((1 << bits) - 1);
        let tile = f(24, 3) as usize;
        let (sl, tl, sh, th) = (f(44, 12) >> 2, f(32, 12) >> 2, f(12, 12) >> 2, f(0, 12) >> 2);
        let [addr, pitch, size, _] = self.source;
        let rows = (th + 1).saturating_sub(tl);
        let bytes = ((sh + 1).saturating_sub(sl) << size) >> 1;
        let at = |t: u32| addr + (((tl + t) * pitch + sl) << size >> 1);
        self.settle(at(0), at(rows) + bytes);
        let video = self.tiles[tile].format == 1;
        let (to, line, wide) = (self.tiles[tile].tmem * 8, self.tiles[tile].line * 8, self.tiles[tile].size == 3 || video);
        for t in 0..rows {
            let (d, s) = (to + t * line, at(t));
            if wide { for i in 0..bytes.div_ceil(16) { self.place_wide(d + i * 8, s + i * 16, t & 1 != 0, video) } }
            else if s & 3 == 0 { for i in 0..bytes.div_ceil(8) { self.place(d + i * 8, s + i * 8, t & 1 != 0) } }
            else { for i in 0..bytes { self.tmem[((d + i) ^ ((t & 1) * 4)) as usize & 0xFFF] = self.ram.r8(s + i) } }
        }
        let t = &mut self.tiles[tile];
        (t.low, t.high) = ([f(44, 12) as i32, f(32, 12) as i32], [f(12, 12) as i32, f(0, 12) as i32]);
    }

    /// Un texel, lu et converti.
    fn texel(&self, t: &Tile, lut: Option<bool>, s: u32, y: u32) -> u32 {
        let odd = (y & 1) * 4;
        let row = t.tmem * 8 + y * t.line * 8;
        let grey = |i: u32, a: u32| a << 24 | i * 0x10101;
        let half = |v: u32| { let c = full(v, 2); c & 0xFF_FFFF | (v & 1) * 0xFF00_0000 };
        let byte = |a: u32| self.tm(a ^ odd);
        let bank = if lut.is_some() { 0x7FF } else { 0xFFF };
        let palette = |i: u32| {
            let a = 0x800 + i * 8;
            let v = self.tm(a) << 8 | self.tm(a + 1);
            if lut == Some(true) { grey(v >> 8, v & 255) } else { half(v) }
        };
        match t.size {
            0 => {
                let b = byte((row + s / 2) & bank);
                let v = if s & 1 == 0 { b >> 4 } else { b & 15 };
                if lut.is_some() { return palette(t.palette << 4 | v) }
                match t.format { 3 => { let i = v >> 1; let i = i << 5 | i << 2 | i >> 1; grey(i, (v & 1) * 255) } 2 => { let v = t.palette << 4 | v; grey(v, v) } _ => grey(v * 17, v * 17) }
            }
            1 => {
                let v = byte((row + s) & bank);
                if lut.is_some() { return palette(v) }
                match t.format { 3 => grey((v >> 4) * 17, (v & 15) * 17), _ => grey(v, v) }
            }
            2 => {
                if t.format == 1 {
                    // Vidéo : la teinte est partagée par deux points voisins, et rangée à part.
                    let y = self.tm((((row + s) & 0x7FF) ^ odd) | 0x800);
                    let uv = (row + (s & !1)) & 0x7FF;
                    return y << 24 | y << 16 | byte(uv + 1) << 8 | byte(uv);
                }
                let a = (row + s * 2) & bank;
                let v = byte(a) << 8 | byte(a + 1);
                if lut.is_some() { return palette(v >> 8) }
                match t.format { 3 => grey(v >> 8, v & 255), _ => half(v) }
            }
            _ => {
                let a = ((row + s * 2) & 0x7FF) ^ odd;
                let (r, g, b, o) = (self.tm(a), self.tm(a + 1), self.tm(a + 0x800), self.tm(a + 0x801));
                if lut.is_some() { return palette(r) }
                o << 24 | b << 16 | g << 8 | r
            }
        }
    }

    fn texture(&mut self, k: usize, copy: bool) -> Tex {
        let t = self.tiles[k];
        let modes = self.modes & (3 << 46 | 3 << 41);
        if let Some((e, was, m, c, tex)) = &self.lately[k] && (*e, *m, *c) == (self.edits, modes, copy) && *was == t { return tex.clone() }
        let tex = self.unpack(t, copy);
        self.lately[k] = Some((self.edits, t, modes, copy, tex.clone()));
        tex
    }
    fn unpack(&mut self, t: Tile, copy: bool) -> Tex {
        let lut = (self.modes >> 47 & 1 != 0).then_some(self.modes >> 46 & 1 != 0);
        let last: [i32; 2] = std::array::from_fn(|i| ((t.high[i] >> 2) - (t.low[i] >> 2)) & 0x3FF);
        let clamp: [bool; 2] = std::array::from_fn(|i| (t.clamp[i] && !copy) || t.mask[i] == 0);
        let mask = t.mask.map(|m| m.min(10));
        let extent = |i: usize| if clamp[i] && (mask[i] == 0 || last[i] < 1 << mask[i]) { last[i] + 1 } else { 1 << mask[i] } as u32;
        let width = extent(0);
        // Au-delà de la mémoire de textures, les lignes se répètent.
        let height = extent(1).min(if t.line == 0 { 2 } else { 1024 }).min((0x20000 / width).max(1));
        // Une grande image recopiée de l'écran : on convertit la mémoire de textures une fois, telle qu'elle est rangée.
        let raw = t.size == 2 && t.format == 0 && lut.is_none() && width * height > 0x1000;
        let key = {
            let per = (width << t.size).div_ceil(2);
            let mut h = 0xCBF2_9CE4_8422_2325u64;
            let mut eat = |b: &[u8]| {
                // Quatre sommes en parallèle.
                let (all, rest) = b.as_chunks::<8>();
                let (quads, few) = all.as_chunks::<4>();
                let add = |h: u64, w: &[u8; 8]| (h.rotate_left(5) ^ u64::from_le_bytes(*w)).wrapping_mul(0x517C_C1B7_2722_0A95);
                let mut four = [h, 1, 2, 3];
                for q in quads { for i in 0..4 { four[i] = add(four[i], &q[i]) } }
                h = four.iter().fold(0, |h, v| add(h, &v.to_le_bytes()));
                for w in few { h = add(h, w) }
                for v in rest { h = add(h, &[*v, 0, 0, 0, 0, 0, 0, 1]) }
            };
            let bytes = if t.line == 0 { per } else { (height * t.line * 8).max(per) };
            let from = (t.tmem * 8) as usize;
            if raw || t.size == 3 || t.format == 1 || from + bytes as usize > 0x1000 || (bytes as usize + from > 0x800 && lut.is_some()) { eat(&self.tmem[..]) } else { eat(&self.tmem[from..from + bytes as usize]) }
            if lut.is_some() { if t.size == 0 { let a = 0x800 + t.palette as usize * 128; eat(&self.tmem[a..a + 128]) } else { eat(&self.tmem[0x800..]) } }
            if raw { (h, [!0; 3]) } else { (h, [width << 16 | height, t.tmem << 16 | t.line, (t.format as u32) << 16 | (t.size as u32) << 8 | t.palette << 4 | lut.map_or(0, |l| 1 + l as u32)]) }
        };
        let data = match self.textures.get(&key) { Some(d) => d.clone(), None => {
            if self.textures.len() > 3000 { self.textures.clear() }
            let mut v = Vec::with_capacity(if raw { 0x1000 } else { (width * height) as usize });
            if raw {
                let color = |p: &[u8; 2]| {
                    let p = u16::from_be_bytes(*p) as u32;
                    let (r, g, b) = (p >> 11, p >> 6 & 31, p >> 1 & 31);
                    (r << 3 | r >> 2) | (g << 3 | g >> 2) << 8 | (b << 3 | b >> 2) << 16 | (p & 1) * 0xFF00_0000
                };
                v.extend(self.tmem.as_chunks::<2>().0.iter().map(color));
                // Les lignes impaires sont rangées par paires échangées.
                v.extend_from_within(..);
                for f in v[0x800..].as_chunks_mut::<4>().0 { *f = [f[2], f[3], f[0], f[1]] }
            } else { for y in 0..height { for x in 0..width { v.push(self.texel(&t, lut, x, y)) } } }
            let d = Arc::new(v);
            self.textures.insert(key, d.clone());
            d
        } };
        Tex {
            data, width: if raw { t.line as i32 * 4 } else { width as i32 }, from: if raw { t.tmem as i32 * 4 } else { 0 }, wrap: if raw { 0x7FF } else { -1 }, odd: raw as i32, shift: t.shift, mask, mirror: t.mirror, clamp, low: t.low.map(|v| v << 3), last,
            yuv: t.format == 1 && self.modes >> 41 & 3 != 3,
        }
    }

    // --- Formes ---

    fn seed(&mut self) -> u32 { self.seed = self.seed.wrapping_mul(0x343F_D5) .wrapping_add(0x26_9EC3); self.seed }

    fn triangle(&mut self, op: u32, c: &[u64]) {
        let w = c[0];
        let sign = |v: u64, bits: u32| ((v as u32) << (32 - bits)) as i32 >> (32 - bits);
        let y = [sign(w, 14), sign(w >> 16, 14), sign(w >> 32, 14)];
        let (left, tile, levels) = (w >> 55 & 1 != 0, (w >> 48 & 7) as usize, (w >> 51 & 7) as usize);
        let edge = |v: u64| Edge { x: ((v >> 32) as i32) << 4 >> 4, dx: (v as i32) << 2 >> 2 };
        let (low, major, mid) = (edge(c[1]), edge(c[2]), edge(c[3]));
        let (shaded, textured, deep) = (op & 4 != 0, op & 2 != 0, op & 1 != 0);
        let y0 = (y[0] >> 2) as f64;
        let (xh, slope) = (major.x as f64 / 65536.0, major.dx as f64 / 65536.0);
        // Valeur donnée le long du grand côté, transformée en plan sur toute l'image.
        let plane = |v: i32, dx: i32, de: i32| {
            let (dx, de) = (dx as f64, de as f64);
            let dy = de - slope * dx;
            Plane { at: v as f64 - xh * dx - y0 * dy, dx, dy }
        };
        let mut planes = [Plane::default(); 8];
        let mut at = 4;
        let half = |v: u64, k: usize| (v >> (48 - k * 16)) as u16 as u32;
        let read = |at: usize, k: usize| {
            let g = |i: usize| (half(c[at + i], k) << 16 | half(c[at + i + 2], k)) as i32;
            plane(g(0), g(1), g(4))
        };
        if shaded { for k in 0..4 { planes[k] = read(at, k) } at += 8 }
        if textured { for k in 0..3 { planes[4 + k] = read(at, k) } at += 8 }
        let mut dz = 0;
        if deep {
            let (z, dx, de, dy) = ((c[at] >> 32) as i32, c[at] as i32, (c[at + 1] >> 32) as i32, c[at + 1] as i32);
            planes[7] = plane(z, dx, de);
            dz = dz_code(((dx >> 16).unsigned_abs() + (dy >> 16).unsigned_abs()) as i32);
        }
        let st = self.style(tile, levels, textured);
        let wide = ((major.x - mid.x).unsigned_abs().max((major.x - low.x).unsigned_abs()) >> 16).min(320) as u64;
        self.work += wide * ((y[2] - y[0]).max(0) as u64 / 8) + 30;
        let seed = if st.uses.noise { self.seed() } else { 0 };
        self.prepare(&st, textured, false);
        let sh = Shape { planes, textured, exact: false, dz };
        if self.chip.is_some() { self.also(|c| c.triangle(&st, &sh, y, [major.x, major.dx], [[mid.x, mid.dx], [low.x, low.dx]], left, seed)) }
        self.crew.push(Order::Triangle { st, sh, y, major, minor: [mid, low], left, seed }, false);
    }

    /// Écrit d'avance le code qui peindra ces formes.
    fn prepare(&mut self, _st: &Style, _textured: bool, _exact: bool) {
        #[cfg(all(target_arch = "aarch64", target_os = "android"))]
        if let Some(p) = &mut self.pens {
            let (st, textured, exact) = (_st, _textured, _textured && _exact);
            if textured && st.lod && st.lods.get().is_some() || st.kits[textured as usize + exact as usize].get().is_some() { return }
            if p.full() && st.kits.iter().all(|k| k.get().is_none()) && st.lods.get().is_none() { self.crew.wait(); self.style = None; p.clear() }
            let mut kit = |lod: Option<crate::jit_pixel::Lod>| {
                let tiles = lod.map_or([0, 1], |l| l.tiles(st.levels));
                let tex = [(st.uses.tex0, tiles[0]), (st.uses.tex1, tiles[1])].map(|(yes, k)| if yes && textured { st.tex.get((st.tile + k) & 7).and_then(|t| t.as_ref()) } else { None });
                let codes = [p.find(st, textured, exact, false, lod), if st.color.own() > 0 { p.find(st, textured, exact, true, lod) } else { None }];
                Kit { tiles, codes, bank: Box::new(crate::jit_pixel::bank(st, tex)) }
            };
            if textured && st.lod { let _ = st.lods.set((0..st.levels + 2).map(|k| kit(Some(crate::jit_pixel::Lod::of(st, k)))).collect()); }
            else { let _ = st.kits[textured as usize + exact as usize].set(kit(None)); }
        }
    }

    fn rectangle(&mut self, flip: bool, w: u64, tex: Option<u64>) {
        let f = |at: u32, bits: u32| (w >> at) as i32 & ((1 << bits) - 1);
        let (mut x, mut y) = ([f(12, 12), f(44, 12)], [f(0, 12), f(32, 12)]);
        let kind = self.modes >> 52 & 3;
        // En copie ou en aplat, le dernier pixel est compris.
        if kind >= 2 { x = [x[0] & !3, (x[1] & !3) + 4]; y = [y[0] & !3, (y[1] & !3) + 4] }
        let tile = f(24, 3) as usize;
        let mut planes = [Plane::default(); 8];
        let mut exact = false;
        if let Some(v) = tex {
            let g = |at: u32| (v >> at) as i16 as f64;
            let (s, t, mut ds, dt) = (g(48) * 65536.0, g(32) * 65536.0, g(16) * 2048.0, g(0) * 2048.0);
            if kind == 2 { ds /= 4.0 }
            exact = (ds.abs(), dt.abs()) == (2097152.0, 2097152.0) || (kind == 2);
            let (x0, y0) = (x[0] as f64 / 4.0, (y[0] >> 2) as f64);
            let (a, b) = if flip { ((0.0, ds), (dt, 0.0)) } else { ((ds, 0.0), (0.0, dt)) };
            planes[4] = Plane { at: s - x0 * a.0 - y0 * a.1, dx: a.0, dy: a.1 };
            planes[5] = Plane { at: t - x0 * b.0 - y0 * b.1, dx: b.0, dy: b.1 };
        }
        let mut st = self.style(tile, 0, tex.is_some());
        // Un rectangle n'a pas de profondeur de perspective.
        if st.persp || st.lod {
            let old = self.modes;
            self.modes &= !(1 << 51 | 1 << 48);
            self.style = None;
            st = self.style(tile, 0, tex.is_some());
            (self.modes, self.style) = (old, None);
        }
        self.work += (((x[1] - x[0]) / 4).clamp(0, 640) * ((y[1] - y[0]) / 4).clamp(0, 480)) as u64 / if kind == 2 { 4 } else { 1 } + 30;
        let seed = if st.uses.noise { self.seed() } else { 0 };
        self.prepare(&st, tex.is_some(), exact);
        let sh = Shape { planes, textured: tex.is_some(), exact, dz: 0 };
        if self.chip.is_some() { self.also(|c| c.rectangle(&st, &sh, x, y, seed)) }
        self.crew.push(Order::Rectangle { st, sh, x, y, seed }, false);
    }

    fn flat(&mut self, w: u64) {
        let f = |at: u32| (w >> at) as i32 & 0xFFF;
        let (t, z) = self.screens();
        let [x0, y0, x1, y1] = self.scissor;
        let x = [(f(12).max(x0)) >> 2, ((f(44) >> 2) + 1).min((x1 + 3) >> 2).min(t.pitch as i32)];
        let y = [(f(0).max(y0)) >> 2, ((f(32) >> 2) + 1).min((y1 + 3) >> 2)];
        self.work += ((x[1] - x[0]).max(0) * (y[1] - y[0]).max(0)) as u64 / 4 + 30;
        let value = self.fill_color;
        if self.chip.is_some() { self.also(|c| { c.fill(&t, z.as_ref(), value, x, y); true }) }
        self.crew.push(Order::Fill { t, value: self.fill_color, x, y, field: self.field }, false);
    }

    // --- Image montrée ---

    /// Copie vers l'écran `w` x `h` points de la console, à partir de l'adresse donnée. Rend la
    /// finesse obtenue.
    pub fn show(&mut self, addr: u32, pitch: u32, bytes: u32, w: u32, h: u32, since: std::time::Instant, out: &mut Vec<[u8; 4]>) -> u32 {
        self.rescue();
        self.ship();
        self.wait_at(addr, addr + pitch * bytes * h);
        let ram = &self.ram;
        let from = self.targets.iter().rev().find_map(|t| {
            if t.depth || t.scale == 0 || t.bytes != bytes || t.pitch == 0 || addr < t.addr { return None }
            let i = (addr - t.addr) / bytes;
            let (x, y) = (i % t.pitch, i / t.pitch);
            (y < 64.min(t.rows) && (pitch == t.pitch || pitch == t.pitch * 2)).then_some((t, x, y))
        });
        let s = from.map_or(1, |f| f.0.scale);
        if let (Some((t, x0, y0)), Some(c)) = (from.filter(|f| f.0.apart), &mut self.chip) {
            let step = pitch / t.pitch;
            let rows = (h * step).min(t.rows - y0);
            let left = std::time::Duration::from_millis(14).saturating_sub(since.elapsed()).min(std::time::Duration::from_millis(3));
            let wide = (w * s) as usize;
            let there = x0 + w <= t.pitch && c.ask(t, [x0, y0, w, rows]) && c.take(left, [w * s, rows * s], out);
            // Une ligne sur deux seulement.
            if there && step > 1 { for y in 1..(rows / step * s) as usize { let from = (y / s as usize * step as usize * s as usize + y % s as usize) * wide; out.copy_within(from..from + wide, y * wide) } }
            out.resize(wide * (h * s) as usize, [0, 0, 0, 255]);
            // Ce que le jeu a écrit lui-même depuis, ou ce que la puce n'a pas.
            for y in 0..h {
                let (line, ty) = (addr + y * pitch * bytes, y0 + y * step);
                for x in 0..w {
                    let v = match bytes { 2 => ram.r16(line + x * 2) as u32, _ => ram.r32(line + x * 4) };
                    if there && ty < t.rows && t.seen.get32(((ty * t.pitch + x0 + x) * 4) as usize) == !v { continue }
                    let c = (pixel::full(v, bytes) | 0xFF00_0000).to_le_bytes();
                    for j in 0..s { out[((y * s + j) * w * s + x * s) as usize..][..s as usize].fill(c) }
                }
            }
            return s;
        }
        out.clear();
        out.reserve((w * h * s * s) as usize);
        for y in 0..h {
            let line = addr + y * pitch * bytes;
            let raw = |x: u32| match bytes { 2 => ram.r16(line + x * 2) as u32, _ => ram.r32(line + x * 4) };
            let fine = from.map(|(t, x0, y0)| (t, x0, y0 + y * (pitch / t.pitch))).filter(|(t, x0, ty)| *ty < t.rows && x0 + w <= t.pitch);
            // Le plus souvent, toute la ligne vient de la copie fine.
            let same = fine.is_some_and(|(t, x0, ty)| { let i = ty * t.pitch + x0; (0..w).fold(true, |ok, x| ok & (t.seen.get32(((i + x) * 4) as usize) == !raw(x))) });
            for j in 0..s {
                if let (true, Some((t, x0, ty))) = (same, fine) {
                    let at = (((ty * s + j) * t.pitch + x0) * s) as usize * 4;
                    out.extend_from_slice(t.fine.bytes()[at..at + (w * s) as usize * 4].as_chunks::<4>().0);
                    continue;
                }
                for x in 0..w {
                    let v = raw(x);
                    if let Some((t, x0, ty)) = fine && t.seen.get32(((ty * t.pitch + x0 + x) * 4) as usize) == !v {
                        let row = ((ty * s + j) * t.pitch + x0 + x) * s;
                        for k in 0..s { out.push(t.fine.get32((row + k) as usize * 4).to_le_bytes()) }
                    } else {
                        let c = (pixel::full(v, bytes) | 0xFF00_0000).to_le_bytes();
                        for _ in 0..s { out.push(c) }
                    }
                }
            }
        }
        s
    }
}

/// Pente de la profondeur, ramenée à une puissance de deux.
fn dz_code(v: i32) -> i32 { (32 - (v.max(1) as u32 & 0xFFFF).leading_zeros() as i32 - 1).clamp(0, 15) }
