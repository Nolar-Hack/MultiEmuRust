//! Le système de la console, refait : tâches, attentes, mémoire et modules. Aucun programme de Sony
//! n'est nécessaire.

use crate::cpu::{Regs, Stop};
use crate::ge::Ge;
use crate::iso::Iso;
use crate::mem::Mem;
use emu_core::{Persist, StateIo, persist};

/// Horloge du processeur, en battements par microseconde.
pub const MHZ: u64 = 222;
const BELL: u64 = 9;
pub const NONE: usize = usize::MAX;
const FOREVER: u64 = u64::MAX;

pub const TIMEOUT: u32 = 0x8002_01A8;
pub const NO_MEMORY: u32 = 0x8002_0190;

/// Une suite dont la longueur change.
pub fn list<T: Persist + Default>(v: &mut Vec<T>, s: &mut StateIo) {
    let mut n = v.len() as u32;
    n.persist(s);
    if s.loading() { v.clear(); v.resize_with((n as usize).min(1 << 24), T::default) }
    T::persist_all(v, s);
}
pub fn word(t: &mut String, s: &mut StateIo) {
    let mut b = std::mem::take(t).into_bytes();
    list(&mut b, s);
    *t = String::from_utf8_lossy(&b).into_owned();
}

#[derive(Clone, Copy, PartialEq, Default, Debug)]
pub struct Wait { pub kind: u32, pub id: u32, pub a: u32, pub b: u32, pub out: u32 }
persist!(Wait { kind, id, a, b, out });
pub mod why {
    pub const SLEEP: u32 = 1; pub const DELAY: u32 = 2; pub const SEMA: u32 = 3; pub const FLAG: u32 = 4; pub const MBX: u32 = 5;
    pub const VPL: u32 = 6; pub const FPL: u32 = 7; pub const PIPE: u32 = 8; pub const END: u32 = 9; pub const MUTEX: u32 = 13;
    pub const LIGHT: u32 = 14; pub const VBLANK: u32 = 20; pub const PIPE_SEND: u32 = 21;
}

pub const READY: u32 = 2;
pub const WAITING: u32 = 4;
pub const DORMANT: u32 = 16;

#[derive(Default)]
pub struct Thread {
    pub uid: u32, pub name: String, pub entry: u32, pub prio0: u32, pub prio: u32, pub stack: u32, pub size: u32, pub attr: u32,
    pub status: u32, pub suspended: bool, pub wait: Wait, pub until: u64, pub clock: u32, pub wakeups: u32, pub exit: u32, pub cb: bool,
    /// Rang d'arrivée parmi les tâches prêtes.
    pub turn: u64, pub ctx: Box<Regs>,
}
impl Persist for Thread {
    fn persist(&mut self, s: &mut StateIo) {
        word(&mut self.name, s);
        for v in [&mut self.uid, &mut self.entry, &mut self.prio0, &mut self.prio, &mut self.stack, &mut self.size, &mut self.attr, &mut self.status, &mut self.clock, &mut self.wakeups, &mut self.exit] { v.persist(s) }
        self.suspended.persist(s); self.wait.persist(s); self.until.persist(s); self.cb.persist(s); self.turn.persist(s); self.ctx.persist(s);
    }
}

#[derive(Clone, Copy, PartialEq, Default, Debug)]
#[repr(u32)]
pub enum Kind { #[default] Block, Sema, Flag, Mbx, Fpl, Vpl, Pipe, Mutex, Light, Call, Alarm, Timer, Module, Atrac }
/// Un objet du système ; `a` à `d` et `data` dépendent de sa sorte.
#[derive(Default)]
pub struct Obj { pub uid: u32, pub kind: Kind, pub name: String, pub attr: u32, pub a: u32, pub b: u32, pub c: u32, pub d: u32, pub data: Vec<u32> }
impl Persist for Obj {
    fn persist(&mut self, s: &mut StateIo) {
        let mut k = self.kind as u32;
        k.persist(s);
        use Kind::*;
        self.kind = [Block, Sema, Flag, Mbx, Fpl, Vpl, Pipe, Mutex, Light, Call, Alarm, Timer, Module, Atrac][(k as usize).min(13)];
        word(&mut self.name, s);
        for v in [&mut self.uid, &mut self.attr, &mut self.a, &mut self.b, &mut self.c, &mut self.d] { v.persist(s) }
        list(&mut self.data, s);
    }
}

#[derive(Default)]
pub struct Export { pub lib: String, pub nid: u32, pub at: u32 }
impl Persist for Export { fn persist(&mut self, s: &mut StateIo) { word(&mut self.lib, s); self.nid.persist(s); self.at.persist(s) } }

pub struct Psp {
    #[cfg(all(target_arch = "aarch64", target_os = "android"))]
    pub jit: Option<Box<crate::jit::Jit>>,
    pub cpu: Box<Regs>, pub mem: std::sync::Arc<Mem>, pub iso: Iso,
    pub now: u64, pub vblank: u64, pub vcount: u32, pub frame: bool,
    pub threads: Vec<Thread>, pub cur: usize, pub turns: u64, pub next_uid: u32,
    pub objs: Vec<Obj>,
    /// Mémoire donnée : début, taille.
    pub blocks: Vec<[u32; 2]>,
    pub exports: Vec<Export>, pub wanted: Vec<Export>,
    pub gp: u32, pub stack: u32,
    pub intr: Vec<[u32; 5]>,
    /// Vrai pendant qu'un morceau de programme répond à un événement : il ne peut pas attendre.
    pub nested: u32, pub returned: bool,
    pub ge: Ge,
    pub io: crate::io::Io,
    pub snd: crate::sound::Sound,
    pub ui: crate::utility::Dialogs,
    pub film: crate::film::Film,
    pub tunes: Vec<crate::music::Tune>,
    pub screen: [u32; 4], pub keys: u32, pub stick: [u8; 2], pub latch: [u32; 2], pub read_at: u32,
    pub umd: bool, pub id: String, pub title: String,
    pub names: Vec<(&'static str, Call)>, pub nids: std::collections::HashMap<u32, u32>,
    pub strange: Vec<String>, pub loud: bool, pub ended: bool, pub lang: u32, /** Le rond valide, au lieu de la croix. */ pub circle: bool,
}
pub type Call = fn(&mut Psp) -> u32;

impl Persist for Psp {
    fn persist(&mut self, s: &mut StateIo) {
        self.cpu.persist(s); self.mem.state(s);
        self.now.persist(s); self.vblank.persist(s); self.vcount.persist(s); self.cur.persist(s); self.turns.persist(s); self.next_uid.persist(s);
        list(&mut self.threads, s); list(&mut self.objs, s); list(&mut self.blocks, s); list(&mut self.exports, s); list(&mut self.wanted, s); list(&mut self.intr, s);
        self.gp.persist(s); self.ge.persist(s); self.io.persist(s); self.snd.persist(s); self.ui.persist(s);
        self.screen.persist(s); self.keys.persist(s); self.latch.persist(s); self.read_at.persist(s); self.umd.persist(s); self.ended.persist(s);
        let mut n = self.strange.len() as u32;
        n.persist(s);
        self.strange.resize((n as usize).min(9999), String::new());
        for t in &mut self.strange { word(t, s) }
        // Les sauvegardes d'avant les films s'arrêtent ici.
        if !s.over() { self.film.persist(s); list(&mut self.tunes, s) }
    }
}

/// Appels réservés : fin d'une tâche, retour d'une réponse à un événement, service inconnu.
/// Tâche qui lance un programme : finie, elle rend sa mémoire.
pub const BRIEF: u32 = 0x0100_0000;
const EXITED: u32 = 0xF_FFF0;
const RETURNED: u32 = 0xF_FFF1;
const STRANGE: u32 = 0x8_0000;
const EXIT_STUB: u32 = 0x0800_0100;
const RETURN_STUB: u32 = 0x0800_0110;
const INTR_STACK: u32 = 0x0810_0000;

pub fn nid(name: &str) -> u32 {
    let mut d = name.as_bytes().to_vec();
    let bits = d.len() as u64 * 8;
    d.push(0x80);
    while d.len() % 64 != 56 { d.push(0) }
    d.extend(bits.to_be_bytes());
    let mut h = [0x6745_2301u32, 0xEFCD_AB89, 0x98BA_DCFE, 0x1032_5476, 0xC3D2_E1F0];
    for c in d.as_chunks::<64>().0 {
        let mut w = [0u32; 80];
        for i in 0..16 { w[i] = u32::from_be_bytes(c[i * 4..i * 4 + 4].try_into().unwrap()) }
        for i in 16..80 { w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1) }
        let [mut a, mut b, mut c, mut d, mut e] = h;
        for (i, w) in w.iter().enumerate() {
            let (f, k) = match i / 20 { 0 => (b & c | !b & d, 0x5A82_7999), 1 => (b ^ c ^ d, 0x6ED9_EBA1), 2 => (b & c | b & d | c & d, 0x8F1B_BCDC), _ => (b ^ c ^ d, 0xCA62_C1D6u32) };
            let t = a.rotate_left(5).wrapping_add(f).wrapping_add(e).wrapping_add(k).wrapping_add(*w);
            (e, d, c, b, a) = (d, c, b.rotate_left(30), a, t);
        }
        for (h, v) in h.iter_mut().zip([a, b, c, d, e]) { *h = h.wrapping_add(v) }
    }
    h[0].swap_bytes()
}

impl Psp {
    // ---- Ce dont chaque service a besoin.
    pub fn a(&self, i: usize) -> u32 { self.cpu.r[4 + i] }
    pub fn text(&self, i: usize) -> String { self.mem.text(self.a(i)) }
    pub fn micros(&self) -> u64 { self.now / MHZ }
    pub fn uid(&mut self) -> u32 { self.next_uid += 1; self.next_uid }
    pub fn long(&mut self, v: u64) -> u32 { self.cpu.r[3] = (v >> 32) as u32; v as u32 }
    pub fn obj(&mut self, uid: u32, k: Kind) -> Option<&mut Obj> { self.objs.iter_mut().find(|o| o.uid == uid && o.kind == k) }
    pub fn add(&mut self, o: Obj) -> u32 { let uid = self.uid(); self.objs.push(Obj { uid, ..o }); uid }
    pub fn thread(&self, uid: u32) -> Option<usize> { if uid == 0 { Some(self.cur).filter(|c| *c != NONE) } else { self.threads.iter().position(|t| t.uid == uid) } }

    // ---- Mémoire.
    /// `how` : 0 en bas, 1 en haut, 2 à une adresse, 3 et 4 en bas et en haut, alignés sur `at`.
    pub fn give(&mut self, size: u32, how: u32, at: u32) -> Option<u32> {
        let size = size.max(1).checked_add(255)? & !255;
        let unit = if how >= 3 { at.max(256).next_power_of_two() } else { 256 };
        let (mut holes, mut from) = (vec![], 0x0880_4000u32);
        self.blocks.sort();
        for b in &self.blocks { if b[0] > from { holes.push([from, b[0]]) } from = from.max(b[0] + b[1]) }
        if from < 0x0A00_0000 { holes.push([from, 0x0A00_0000]) }
        let found = match how {
            1 | 4 => holes.iter().rev().find_map(|h| { let a = h[1].checked_sub(size)? & !(unit - 1); (a >= h[0]).then_some(a) }),
            2 => { let a = at & !255; holes.iter().any(|h| a >= h[0] && a as u64 + size as u64 <= h[1] as u64).then_some(a) }
            _ => holes.iter().find_map(|h| { let a = (h[0] + unit - 1) & !(unit - 1); (a as u64 + size as u64 <= h[1] as u64).then_some(a) }),
        }?;
        self.blocks.push([found, size]);
        Some(found)
    }
    pub fn free(&mut self, at: u32) { self.blocks.retain(|b| b[0] != at) }
    pub fn room(&self) -> (u32, u32) {
        let (mut from, mut most, mut all, mut v) = (0x0880_4000u32, 0, 0, self.blocks.clone());
        v.sort();
        v.push([0x0A00_0000, 0]);
        for b in v { let h = b[0].saturating_sub(from); most = most.max(h); all += h; from = from.max(b[0] + b[1]) }
        (most, all)
    }

    // ---- Tâches.
    pub fn new_thread(&mut self, name: String, entry: u32, prio: u32, size: u32, attr: u32) -> Option<u32> {
        let size = size.max(0x200).checked_add(255)? & !255;
        let stack = self.give(size, 1, 0)?;
        let uid = self.uid();
        self.threads.push(Thread { uid, name, entry, prio0: prio, prio, stack, size, attr, status: DORMANT, until: FOREVER, ..Default::default() });
        Some(uid)
    }
    pub fn start(&mut self, t: usize, n: u32, from: u32) {
        let args = self.mem.take(from, if from == 0 { 0 } else { n as usize });
        let turn = self.turn();
        let (gp, t) = (self.gp, &mut self.threads[t]);
        self.mem.fill(t.stack, 0xFF, t.size as usize);
        self.mem.w32(t.stack, t.uid);
        let k0 = t.stack + t.size - 0x100;
        self.mem.fill(k0, 0, 0x100);
        self.mem.w32(k0 + 0xC0, t.uid);
        self.mem.w32(k0 + 0xC8, t.stack);
        let sp = k0 - (args.len() as u32 + 15 & !15);
        self.mem.put(sp, &args);
        *t.ctx = Regs::default();
        let r = &mut t.ctx.r;
        (r[4], r[5], r[26], r[28], r[29], r[30], r[31]) = (n, if from == 0 { 0 } else { sp }, k0, gp, sp - 64, sp - 64, EXIT_STUB);
        t.ctx.jump(t.entry);
        (t.status, t.turn, t.prio, t.wait, t.until, t.wakeups, t.suspended) = (READY, turn, t.prio0, Wait::default(), FOREVER, 0, false);
    }
    fn turn(&mut self) -> u64 { self.turns += 1; self.turns }
    /// La tâche en cours attend. `clock` : adresse d'un délai en microsecondes, ou zéro.
    pub fn block(&mut self, w: Wait, clock: u32, cb: bool) -> u32 {
        let until = if clock != 0 { self.now + self.mem.r32(clock) as u64 * MHZ } else { FOREVER };
        self.block_until(w, until, clock, cb)
    }
    pub fn block_until(&mut self, w: Wait, until: u64, clock: u32, cb: bool) -> u32 {
        if self.nested > 0 || self.cur == NONE { return 0 }
        if cb { self.callbacks(self.cur); }
        let t = &mut self.threads[self.cur];
        (t.status, t.wait, t.until, t.clock, t.cb) = (WAITING, w, until, clock, cb);
        self.cpu.r[2] = 0;
        std::mem::swap(&mut t.ctx, &mut self.cpu);
        self.cur = NONE;
        0
    }
    pub fn sleep(&mut self, micros: u64, cb: bool) -> u32 {
        let until = self.now + micros * MHZ;
        self.block_until(Wait { kind: why::DELAY, ..Default::default() }, until, 0, cb)
    }
    pub fn wake(&mut self, i: usize, v: u32) {
        let turn = self.turn();
        let t = &mut self.threads[i];
        t.ctx.r[2] = v;
        if t.clock != 0 { self.mem.w32(t.clock, if v == TIMEOUT { 0 } else { (t.until.saturating_sub(self.now) / MHZ) as u32 }) }
        (t.status, t.turn, t.wait, t.until, t.clock, t.cb) = (READY, turn, Wait::default(), FOREVER, 0, false);
    }
    /// Ceux qui attendent un objet, dans l'ordre où ils seront servis.
    pub fn waiting(&self, kind: u32, id: u32) -> Vec<usize> {
        let mut v: Vec<_> = (0..self.threads.len()).filter(|i| { let t = &self.threads[*i]; t.status == WAITING && t.wait.kind == kind && t.wait.id == id }).collect();
        v.sort_by_key(|i| self.threads[*i].turn);
        v
    }
    pub fn end_thread(&mut self, i: usize, code: u32, delete: bool) {
        let uid = self.threads[i].uid;
        for w in self.waiting(why::END, uid) { let v = self.threads[w].wait.b; self.wake(w, if v != 0 { v } else { code }) }
        // Les verrous qu'elle tenait se libèrent avec elle.
        let held: Vec<u32> = self.objs.iter_mut().filter(|o| o.kind == Kind::Mutex && o.a == uid && o.b > 0).map(|o| { o.b = 0; o.uid }).collect();
        for m in held { self.pass_on(m) }
        if i == self.cur { self.cur = NONE }
        let t = &mut self.threads[i];
        (t.status, t.exit, t.until) = (DORMANT, code, FOREVER);
        if delete { self.remove_thread(i) }
    }
    /// Un verrou libre va à la première tâche qui l'attend.
    pub fn pass_on(&mut self, uid: u32) {
        let Some(w) = self.waiting(why::MUTEX, uid).first().copied() else { return };
        let (n, t) = (self.threads[w].wait.a, self.threads[w].uid);
        if let Some(o) = self.obj(uid, Kind::Mutex) { (o.a, o.b) = (t, n) }
        self.wake(w, 0);
    }
    pub fn remove_thread(&mut self, i: usize) {
        let t = self.threads.remove(i);
        self.free(t.stack);
        self.objs.retain(|o| o.kind != Kind::Call || o.d != t.uid);
        if self.cur != NONE && self.cur > i { self.cur -= 1 }
    }
    /// Laisse la main à une tâche plus pressée.
    fn choose(&mut self) {
        let best = (0..self.threads.len()).filter(|i| self.threads[*i].status == READY && !self.threads[*i].suspended && *i != self.cur).min_by_key(|i| (self.threads[*i].prio, self.threads[*i].turn));
        let Some(b) = best else { return };
        if self.cur != NONE {
            if self.threads[self.cur].prio <= self.threads[b].prio { return }
            // Elle garde son rang : elle reprendra avant ses égales.
            let t = &mut self.threads[self.cur];
            std::mem::swap(&mut t.ctx, &mut self.cpu);
            t.status = READY;
        }
        let t = &mut self.threads[b];
        std::mem::swap(&mut t.ctx, &mut self.cpu);
        t.status = 1;
        self.cur = b;
    }
    /// Cède la place à une égale.
    pub fn rotate(&mut self) {
        if self.cur == NONE || self.nested > 0 { return }
        let turn = self.turn();
        let t = &mut self.threads[self.cur];
        std::mem::swap(&mut t.ctx, &mut self.cpu);
        t.ctx.r[2] = 0;
        (t.status, t.turn) = (READY, turn);
        self.cur = NONE;
    }

    /// Fait tourner tout de suite un morceau du programme, et rend son résultat.
    pub fn invoke(&mut self, at: u32, args: &[u32]) -> u32 {
        if at == 0 { return 0 }
        let kept = self.cpu.clone();
        let was = self.returned;
        *self.cpu = Regs::default();
        let r = &mut self.cpu.r;
        for (i, v) in args.iter().enumerate() { r[4 + i] = *v }
        (r[28], r[29], r[31]) = (self.gp, INTR_STACK - 0x1_0000 * self.nested, RETURN_STUB);
        self.cpu.jump(at);
        self.nested += 1;
        self.returned = false;
        let mut left = 40_000_000i64;
        while !self.returned && left > 0 {
            let before = left;
            let stop = self.play(&mut left);
            self.now += (before - left) as u64;
            match stop { Stop::Call(n) => self.call(n), Stop::Bad(op) => self.bad(op), Stop::Slice => {} }
        }
        if left <= 0 && self.loud { eprintln!("réponse sans fin {at:X}, vers {:X} appelé de {:X} : {:X?}", self.cpu.pc, self.cpu.r[31], self.cpu.r) }
        self.nested -= 1;
        self.returned = was;
        let v = self.cpu.r[2];
        self.cpu = kept;
        v
    }
    /// Fait tourner le programme : traduit si l'appareil le permet, sinon par l'interprète.
    fn play(&mut self, left: &mut i64) -> Stop {
        #[cfg(all(target_arch = "aarch64", target_os = "android"))]
        if let Some(j) = &mut self.jit {
            use crate::jit::{Stop as Why, covers};
            while *left > 0 {
                if self.cpu.npc == self.cpu.pc.wrapping_add(4) && covers(self.cpu.pc) {
                    match j.go(&mut self.cpu, &self.mem, left) { Why::Seek => continue, Why::Late => break, Why::Step => {} }
                    if *left <= 0 { break }
                }
                let mut one = 1;
                *left -= 1;
                match self.cpu.run(&self.mem, &mut one) { Stop::Slice => {} s => return s }
            }
        }
        self.cpu.run(&self.mem, left)
    }
    /// Le programme a peut-être changé en mémoire.
    pub fn doubt(&mut self) {
        #[cfg(all(target_arch = "aarch64", target_os = "android"))]
        if let Some(j) = &mut self.jit { j.doubt() }
    }
    fn bad(&mut self, op: u32) { if self.loud { eprintln!("instruction inconnue {op:08X} vers {:08X}", self.cpu.pc) } }

    /// Prévient une tâche plus tard ; rangé avec les réponses de la carte graphique.
    pub fn notify_at(&mut self, when: u64, cb: u32, arg: u32) {
        let i = self.ge.due.partition_point(|d| d[0] <= when);
        self.ge.due.insert(i, [when, cb as u64, BELL, arg as u64, 0]);
    }
    pub fn notify(&mut self, cb: u32, arg: u32) {
        let Some(o) = self.obj(cb, Kind::Call) else { return };
        o.c += 1;
        o.data = vec![arg];
        let owner = o.d;
        if let Some(t) = self.thread(owner) && self.threads[t].status == WAITING && self.threads[t].cb { self.callbacks(t); }
    }
    pub fn callbacks(&mut self, t: usize) -> u32 {
        let (uid, mut n) = (self.threads[t].uid, 0);
        while let Some(o) = self.objs.iter_mut().find(|o| o.kind == Kind::Call && o.d == uid && o.c > 0) {
            let (id, f, common, count, arg) = (o.uid, o.a, o.b, std::mem::take(&mut o.c), o.data.first().copied().unwrap_or(0));
            n += 1;
            if self.invoke(f, &[count, arg, common]) != 0 { self.objs.retain(|o| o.uid != id) }
        }
        n
    }

    // ---- Le temps qui passe.
    fn next_event(&self) -> u64 {
        let mut n = self.vblank;
        for t in &self.threads { if t.status == WAITING { n = n.min(t.until) } }
        for o in &self.objs { if o.kind == Kind::Alarm || o.kind == Kind::Timer && o.attr != 0 && o.a != 0 { n = n.min(o.c as u64 | (o.d as u64) << 32) } }
        self.ge.due.first().map_or(n, |d| n.min(d[0]))
    }
    fn events(&mut self) {
        while let Some(d) = self.ge.due.first().copied().filter(|d| d[0] <= self.now) {
            self.ge.due.remove(0);
            if d[2] == BELL { self.notify(d[1] as u32, d[3] as u32); continue }
            let call = self.ge.calls.iter().find(|c| c[0] == d[1] as u32).copied();
            if let Some(c) = call { let k = if d[2] == 0 { 1 } else { 3 }; self.invoke(c[k], &[d[3] as u32, c[k + 1], d[4] as u32]); }
        }
        while let Some(o) = self.objs.iter_mut().find(|o| (o.kind == Kind::Alarm || o.kind == Kind::Timer && o.attr != 0 && o.a != 0) && (o.c as u64 | (o.d as u64) << 32) <= self.now) {
            let (uid, f, arg, alarm) = (o.uid, o.a, o.b, o.kind == Kind::Alarm);
            // Repoussé d'abord : la réponse peut le supprimer.
            (o.c, o.d) = (u32::MAX, u32::MAX);
            let again = if alarm { self.invoke(f, &[arg]) } else {
                let at = INTR_STACK + 0x100;
                let since = self.obj(uid, Kind::Timer).map_or(0, |o| o.data[0] as u64 | (o.data[1] as u64) << 32);
                self.mem.w64(at, since);
                self.mem.w64(at + 8, self.micros());
                self.invoke(f, &[uid, at, at + 8, arg])
            };
            let when = self.now + again as u64 * MHZ;
            if again == 0 { if alarm { self.objs.retain(|o| o.uid != uid) } else if let Some(o) = self.obj(uid, Kind::Timer) { o.a = 0 } }
            else if let Some(o) = self.objs.iter_mut().find(|o| o.uid == uid) { (o.c, o.d) = (when as u32, (when >> 32) as u32) }
        }
        if self.now >= self.vblank {
            self.vblank += MHZ * 1_001_000 / 60;
            self.vcount += 1;
            self.frame = true;
            self.ui.tick();
            for h in self.intr.clone() { if h[0] == 30 && h[4] != 0 { self.invoke(h[2], &[h[1], h[3]]); } }
            for i in 0..self.threads.len() { let t = &self.threads[i]; if t.status == WAITING && t.wait.kind == why::VBLANK && t.wait.a <= self.vcount { let v = t.wait.b; self.wake(i, v) } }
        }
        for i in 0..self.threads.len() {
            let t = &self.threads[i];
            if t.status == WAITING && t.until <= self.now { let v = if t.wait.kind == why::DELAY { 0 } else { TIMEOUT }; self.wake(i, v) }
        }
    }
    /// Jusqu'à la prochaine image.
    pub fn run_frame(&mut self) {
        self.frame = false;
        // Un programme changé sans prévenir est revu à chaque image.
        self.doubt();
        while !self.frame {
            self.choose();
            let next = self.next_event();
            if self.cur == NONE { self.now = self.now.max(next) }
            else if self.now < next {
                let mut left = (next - self.now) as i64;
                let full = left;
                let stop = self.play(&mut left);
                self.now += (full - left) as u64;
                match stop { Stop::Call(n) => self.call(n), Stop::Bad(op) => self.bad(op), Stop::Slice => {} }
            }
            if self.now >= next { self.events() }
        }
    }

    pub fn call(&mut self, n: u32) {
        self.now += 60;
        match n {
            EXITED => { let v = self.cpu.r[2]; if self.cur != NONE { self.end_thread(self.cur, v, self.threads[self.cur].attr & BRIEF != 0) } }
            RETURNED => self.returned = true,
            STRANGE.. => {
                if self.loud { eprintln!("service inconnu {} ({:X} {:X} {:X})", self.strange[(n - STRANGE) as usize], self.a(0), self.a(1), self.a(2)) }
                self.cpu.r[2] = 0;
            }
            _ => {
                let Some((name, f)) = self.names.get(n as usize).copied() else { return };
                let (cur, args, from) = (self.cur, [self.a(0), self.a(1), self.a(2), self.a(3)], self.cpu.r[31]);
                let turn = if cur == NONE { 0 } else { self.threads[cur].turn };
                let v = f(self);
                if name.starts_with("sceIo") || name.contains("Icache") || name.contains("Module") { self.doubt() }
                if self.loud && !matches!(name, "sceKernelCpuSuspendIntr" | "sceKernelCpuResumeIntr" | "sceDisplayGetVcount" | "sceKernelGetSystemTimeLow" | "sceKernelGetSystemTimeWide") {
                    eprintln!("{} {} {name}({:X}, {:X}, {:X}, {:X}) = {v:X} @{from:X}", self.vcount, if cur == NONE { "-" } else { self.threads.get(cur).map_or("?", |t| &t.name) }, args[0], args[1], args[2], args[3]);
                }
                // Une tâche qui s'est arrêtée recevra sa réponse au réveil.
                if self.cur == cur && (cur == NONE || self.threads.get(cur).is_some_and(|t| t.turn == turn)) { self.cpu.r[2] = v }
            }
        }
    }

    // ---- Chargement d'un programme.
    /// Rend le point d'entrée et le registre global.
    pub fn load(&mut self, d: &[u8]) -> Result<(u32, u32, String), String> {
        let w = |i: usize| d.get(i..i + 4).map_or(0, |b| u32::from_le_bytes(b.try_into().unwrap()));
        let h = |i: usize| w(i) & 0xFFFF;
        if !d.starts_with(b"\x7fELF") { return Err("programme illisible".into()) }
        let relocatable = h(16) == 0xFFA0;
        let segs: Vec<[u32; 8]> = (0..h(44)).map(|i| std::array::from_fn(|k| w((w(28) + i * 32) as usize + k * 4))).collect();
        let (low, high) = segs.iter().filter(|s| s[0] == 1).fold((u32::MAX, 0), |(l, h), s| (l.min(s[2]), h.max(s[2].wrapping_add(s[5]))));
        if low > high || high - low > 0x180_0000 { return Err("programme illisible".into()) }
        let base = if relocatable { self.give(high, 3, 0x1000).ok_or("mémoire pleine")? } else { self.give(high - low, 2, low).ok_or("mémoire pleine")?; 0 };
        for s in segs.iter().filter(|s| s[0] == 1) {
            let end = ((s[1] + s[4]) as usize).min(d.len());
            self.mem.fill(base + s[2], 0, s[5] as usize);
            self.mem.put(base + s[2], d.get(s[1] as usize..end).unwrap_or(&[]));
        }
        if relocatable {
            let mut parts: Vec<(u32, u32)> = segs.iter().filter(|s| s[0] == 0x7000_00A0).map(|s| (s[1], s[4])).collect();
            if parts.is_empty() {
                parts = (0..h(48)).map(|i| (w(32) + i * h(46)) as usize).filter(|s| w(s + 4) == 0x7000_00A0).map(|s| (w(s + 16), w(s + 20))).collect();
            }
            let bases: Vec<u32> = segs.iter().map(|s| base + s[2]).collect();
            for (from, n) in parts {
                let mut highs: Vec<u32> = vec![];
                for i in 0..n / 8 {
                    let (off, info) = (w((from + i * 8) as usize), w((from + i * 8 + 4) as usize));
                    let (Some(at), Some(add)) = (bases.get((info >> 8 & 255) as usize), bases.get((info >> 16 & 255) as usize)) else { continue };
                    let (at, add) = (at.wrapping_add(off), *add);
                    let op = self.mem.r32(at);
                    match info & 255 {
                        2 => self.mem.w32(at, op.wrapping_add(add)),
                        4 => self.mem.w32(at, op & 0xFC00_0000 | (op & 0x3FF_FFFF).wrapping_add(add >> 2) & 0x3FF_FFFF),
                        5 => highs.push(at),
                        6 => {
                            let lo = op as i16 as i32 as u32;
                            for h in highs.drain(..) {
                                let was = self.mem.r32(h);
                                let v = (was << 16).wrapping_add(lo).wrapping_add(add);
                                self.mem.w32(h, was & 0xFFFF_0000 | v.wrapping_add(0x8000) >> 16);
                            }
                            self.mem.w32(at, op & 0xFFFF_0000 | lo.wrapping_add(add) & 0xFFFF);
                        }
                        _ => {}
                    }
                }
            }
        }
        // La fiche du module : ce qu'il offre et ce qu'il demande.
        let first = segs.iter().find(|s| s[0] == 1).unwrap();
        let info = base.wrapping_add(first[2]).wrapping_add((first[3] & 0x7FFF_FFFF).wrapping_sub(first[1]));
        let name = self.mem.text(info + 4);
        let v: [u32; 5] = std::array::from_fn(|i| self.mem.r32(info + 32 + i as u32 * 4));
        let (mut at, mut entry) = (v[1], if w(24) == u32::MAX { 0 } else { base.wrapping_add(w(24)) });
        self.stack = 0x4_0000;
        while at < v[2] {
            let (lib, vars, funcs, table) = (self.mem.r32(at), self.mem.r8(at + 9) as u32, self.mem.r16(at + 10) as u32, self.mem.r32(at + 12));
            if lib == 0 {
                // Ce que le programme dit de lui-même : par où commencer, et avec quelle pile.
                for i in 0..funcs + vars {
                    let to = self.mem.r32(table + (funcs + vars + i) * 4);
                    match self.mem.r32(table + i * 4) { 0xD632_ACDB => entry = to, 0x0F7C_276C => self.stack = self.mem.r32(to + 8).clamp(0x1000, 0x10_0000), _ => {} }
                }
            } else {
                let lib = self.mem.text(lib);
                for i in 0..funcs { self.exports.push(Export { lib: lib.clone(), nid: self.mem.r32(table + i * 4), at: self.mem.r32(table + (funcs + vars + i) * 4) }) }
            }
            at += (self.mem.r8(at + 8) as u32).max(4) * 4;
        }
        let mut at = v[3];
        while at < v[4] {
            let (lib, funcs, nids, stub) = (self.mem.text(self.mem.r32(at)), self.mem.r16(at + 10) as u32, self.mem.r32(at + 12), self.mem.r32(at + 16));
            for i in 0..funcs { self.wanted.push(Export { lib: lib.clone(), nid: self.mem.r32(nids + i * 4), at: stub + i * 8 }) }
            at += (self.mem.r8(at + 8) as u32).max(5) * 4;
        }
        self.link();
        Ok((entry, v[0], name))
    }
    fn link(&mut self) {
        for i in 0..self.wanted.len() {
            let (nid, at) = (self.wanted[i].nid, self.wanted[i].at);
            if let Some(n) = self.nids.get(&nid) { self.stub(at, *n); continue }
            if let Some(e) = self.exports.iter().find(|e| e.nid == nid && e.lib == self.wanted[i].lib) {
                self.mem.w32(at, 0x0800_0000 | e.at >> 2 & 0x3FF_FFFF);
                self.mem.w32(at + 4, 0);
                continue;
            }
            let name = format!("{}:{nid:08X}", self.wanted[i].lib);
            let n = self.strange.iter().position(|s| *s == name).unwrap_or_else(|| { self.strange.push(name); self.strange.len() - 1 });
            self.stub(at, STRANGE + n as u32);
        }
    }
    fn stub(&self, at: u32, n: u32) { self.mem.w32(at, 0x03E0_0008); self.mem.w32(at + 4, n << 6 | 12) }

    pub fn boot(&mut self) -> Result<(), String> {
        self.stub(EXIT_STUB, EXITED);
        self.stub(RETURN_STUB, RETURNED);
        self.mem.w32(EXIT_STUB, 0);
        self.mem.w32(RETURN_STUB, 0);
        let clear = |d: &Vec<u8>| d.starts_with(b"\x7fELF");
        let main = self.iso.file("PSP_GAME/SYSDIR/EBOOT.BIN").filter(clear).or_else(|| self.iso.file("PSP_GAME/SYSDIR/BOOT.BIN").filter(clear))
            .ok_or("ce jeu PSP est verrouillé : son programme est protégé, et on ne sait pas encore le lire")?;
        let (entry, gp, _) = self.load(&main)?;
        self.gp = gp;
        let uid = self.new_thread("user_main".into(), entry, 0x20, self.stack, 0x8000_0000 | BRIEF).ok_or("mémoire pleine")?;
        let path = b"disc0:/PSP_GAME/SYSDIR/EBOOT.BIN\0";
        self.mem.put(0x0800_0200, path);
        let t = self.thread(uid).unwrap();
        self.start(t, path.len() as u32, 0x0800_0200);
        Ok(())
    }
}

#[test]
fn names_give_their_number() {
    assert_eq!(nid("sceKernelCreateThread"), 0x446D_8DE6);
    assert_eq!(nid("sceGeListEnQueue"), 0xAB49_E76A);
}
