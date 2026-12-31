//! L'image plus fine : la mémoire d'image existe en plusieurs exemplaires, un par point ajouté.
//!
//! Chaque exemplaire est une image d'origine complète, prise à un endroit un peu différent de chaque
//! point. Mis côte à côte, ils donnent l'image fine ; et profondeur, transparence ou copies marchent
//! dans chacun comme sur la vraie console.

use crate::mem::{Mem, VRAM};
use std::cell::UnsafeCell;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

/// Une mémoire d'image où dessiner. L'exemplaire d'origine est la mémoire du jeu ; `echo` retient
/// alors ce que le dessin y a mis, pour repérer ce que le jeu y change lui-même.
#[derive(Clone, Copy)]
pub struct Sheet { at: *mut u8, echo: *mut u8 }
unsafe impl Send for Sheet {}
impl Sheet {
    /// La mémoire du jeu elle-même.
    pub fn own(m: &Mem) -> Self { Sheet { at: m.vram_ptr(), echo: std::ptr::null_mut() } }
    #[inline(always)]
    pub fn r16(&self, a: u32) -> u16 { unsafe { u16::from_le((self.at.add(a as usize & (VRAM - 2)) as *const u16).read()) } }
    #[inline(always)]
    pub fn r32(&self, a: u32) -> u32 { unsafe { u32::from_le((self.at.add(a as usize & (VRAM - 4)) as *const u32).read()) } }
    /// 64 octets à la suite.
    pub fn block(&self, a: u32) -> [u8; 64] {
        let i = a as usize & (VRAM - 2);
        // SAFETY : chaque exemplaire fait `VRAM` octets.
        if i + 64 <= VRAM { unsafe { (self.at.add(i) as *const [u8; 64]).read() } } else { std::array::from_fn(|k| unsafe { *self.at.add((i + k) & (VRAM - 1)) }) }
    }
    /// La place de `n` octets à la suite, et celle de leur écho s'il y en a un.
    #[cfg(target_arch = "aarch64")]
    pub fn stretch(&self, a: u32, n: usize) -> Option<(*mut u8, Option<*mut u8>)> {
        let i = a as usize & (VRAM - 2);
        // SAFETY : chaque exemplaire fait `VRAM` octets.
        (i + n <= VRAM).then(|| unsafe { (self.at.add(i), (!self.echo.is_null()).then(|| self.echo.add(i))) })
    }
    #[inline(always)]
    pub fn w16(&self, a: u32, v: u16) {
        let i = a as usize & (VRAM - 2);
        unsafe { (self.at.add(i) as *mut u16).write(v.to_le()); if !self.echo.is_null() { (self.echo.add(i) as *mut u16).write(v.to_le()) } }
    }
    #[inline(always)]
    pub fn w32(&self, a: u32, v: u32) {
        let i = a as usize & (VRAM - 4);
        unsafe { (self.at.add(i) as *mut u32).write(v.to_le()); if !self.echo.is_null() { (self.echo.add(i) as *mut u32).write(v.to_le()) } }
    }
}

/// Partagée entre les fils qui dessinent, comme `Mem` : chacun ne touche que ses lignes.
///
/// Un dessin à plat est le même dans tous les exemplaires. Chaque bloc de 64 octets retient s'il
/// l'est encore : seul celui du jeu est alors tenu à jour, et les autres le rejoignent au besoin.
pub struct Fine { pub scale: usize, data: Box<[UnsafeCell<u64>]>, same: Box<[AtomicBool]> }
unsafe impl Sync for Fine {}
unsafe impl Send for Fine {}

const BLOCK: usize = 64;
/// Les blocs que touchent `n` octets à partir de `at`.
fn blocks(at: usize, n: usize) -> impl Iterator<Item = usize> { (at / BLOCK..(at + n).div_ceil(BLOCK)).map(|b| b & (VRAM / BLOCK - 1)) }

/// L'exemplaire d'origine : celui du milieu s'il y en a un.
pub fn home(scale: usize) -> usize { if scale % 2 == 1 { scale * scale / 2 } else { 0 } }

impl Fine {
    pub fn new(scale: usize, m: &Mem) -> Self {
        let f = Self { scale, data: (0..scale * scale * VRAM / 8).map(|_| UnsafeCell::new(0)).collect(), same: (0..VRAM / BLOCK).map(|_| AtomicBool::new(true)).collect() };
        f.line(home(scale), 0, VRAM).copy_from_slice(m.vram());
        f
    }
    fn base(&self, k: usize) -> *mut u8 { assert!(k < self.scale * self.scale); unsafe { (self.data.as_ptr() as *mut u8).add(k * VRAM) } }
    /// La place de l'exemplaire d'origine garde l'écho.
    pub fn sheet(&self, k: usize, m: &Mem) -> Sheet {
        if k == home(self.scale) { Sheet { at: m.vram_ptr(), echo: self.base(k) } } else { Sheet { at: self.base(k), echo: std::ptr::null_mut() } }
    }
    /// Un morceau d'un exemplaire ; à n'appeler que lorsque personne d'autre n'y dessine.
    #[allow(clippy::mut_from_ref)]
    fn line(&self, k: usize, at: usize, n: usize) -> &mut [u8] {
        assert!(at + n <= VRAM);
        unsafe { std::slice::from_raw_parts_mut(self.base(k).add(at), n) }
    }
    /// Ces octets sont-ils les mêmes partout ?
    pub fn same(&self, at: usize, n: usize) -> bool { blocks(at, n).all(|b| self.same[b].load(Relaxed)) }
    /// Ces octets, entièrement redessinés, redeviennent les mêmes partout. Faux s'ils ne remplissent pas leurs blocs.
    pub fn gather(&self, at: usize, n: usize) -> bool {
        if (at | n) % BLOCK != 0 { return false }
        blocks(at, n).for_each(|b| self.same[b].store(true, Relaxed));
        true
    }
    /// Met tous les exemplaires à jour avant d'y dessiner des choses différentes.
    pub fn spread(&self, m: &Mem, at: usize, n: usize) {
        for b in blocks(at, n) {
            if !self.same[b].load(Relaxed) { continue }
            let own = &m.vram()[b * BLOCK..][..BLOCK];
            for k in (0..self.scale * self.scale).filter(|k| *k != home(self.scale)) { self.line(k, b * BLOCK, BLOCK).copy_from_slice(own) }
            self.same[b].store(false, Relaxed);
        }
    }
    /// Reporte dans tous les exemplaires ce que le jeu a écrit lui-même.
    pub fn catch_up(&self, m: &Mem, at: usize, n: usize) {
        let at = at.min(VRAM) & !(BLOCK - 1);
        let n = (n + BLOCK).min(VRAM - at) & !(BLOCK - 1);
        let echo = self.line(home(self.scale), at, n);
        let own = &m.vram()[at..at + n];
        for (i, (o, e)) in own.chunks_exact(BLOCK).zip(echo.chunks_exact_mut(BLOCK)).enumerate() {
            if o == e { continue }
            if !self.same[at / BLOCK + i].load(Relaxed) {
                for j in (0..BLOCK).step_by(2) {
                    if o[j..j + 2] == e[j..j + 2] { continue }
                    for k in (0..self.scale * self.scale).filter(|k| *k != home(self.scale)) { self.line(k, at + i * BLOCK + j, 2).copy_from_slice(&o[j..j + 2]) }
                }
            }
            e.copy_from_slice(o);
        }
    }
    /// Montre chaque bloc de 64 octets que le jeu a changé lui-même, avant et après, et en prend note.
    pub fn changes(&self, m: &Mem, at: usize, n: usize, mut show: impl FnMut(u32, &[u8; BLOCK], &[u8; BLOCK])) {
        let from = at.min(VRAM) & !(BLOCK - 1);
        let n = (at + n).next_multiple_of(BLOCK).min(VRAM) - from;
        let echo = self.line(home(self.scale), from, n);
        for (i, (o, e)) in m.vram()[from..from + n].as_chunks::<BLOCK>().0.iter().zip(echo.as_chunks_mut::<BLOCK>().0).enumerate() {
            if o != e { show((from + i * BLOCK) as u32, e, o); *e = *o }
        }
    }
    /// Ces octets sont connus : ils ne viennent pas du jeu.
    pub fn settle(&self, m: &Mem, at: usize, n: usize) {
        if at + n <= VRAM { self.line(home(self.scale), at, n).copy_from_slice(&m.vram()[at..at + n]) }
    }
    /// Copie d'un endroit à l'autre de la mémoire d'image, déjà faite chez le jeu.
    pub fn copy(&self, m: &Mem, to: usize, from: usize, n: usize) {
        if to.max(from) + n > VRAM { return }
        if !self.same(to, n) || !self.same(from, n) {
            self.spread(m, to, n);
            self.spread(m, from, n);
            for k in 0..self.scale * self.scale { self.line(k, 0, VRAM).copy_within(from..from + n, to) }
        }
        self.line(home(self.scale), to, n).copy_from_slice(&m.vram()[to..to + n]);
    }
    /// Un morceau d'un exemplaire, après `catch_up`.
    pub fn take(&self, m: &Mem, k: usize, at: usize, n: usize) -> Vec<u8> {
        let at = at & (VRAM - 1);
        let end = (at + n).min(VRAM);
        let mut v = self.line(k, at, end - at).to_vec();
        for b in blocks(at, end - at).filter(|b| self.same[*b].load(Relaxed)) {
            let (x, y) = ((b * BLOCK).max(at), ((b + 1) * BLOCK).min(end));
            v[x - at..y - at].copy_from_slice(&m.vram()[x..y]);
        }
        v.resize(n, 0);
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_what_the_game_writes() {
        let m = Mem::new();
        let f = Fine::new(3, &m);
        f.spread(&m, 0x100, 4);
        for k in 0..9 { f.sheet(k, &m).w32(0x0400_0100, 100 + k as u32) }
        assert_eq!(m.r32(0x0400_0100), 104);
        f.catch_up(&m, 0, 4096);
        assert_eq!(f.sheet(8, &m).r32(0x100), 108, "un dessin reste fin");
        m.w32(0x0400_0100, 7);
        f.catch_up(&m, 0, 4096);
        for k in 0..9 { assert_eq!(f.sheet(k, &m).r32(0x100), 7) }
    }

    /// Un exemplaire en retard rejoint l'origine avant de s'en écarter, et le jeu peut écrire entre les deux.
    #[test]
    fn flat_drawings_are_kept_once() {
        let m = Mem::new();
        let f = Fine::new(2, &m);
        f.sheet(0, &m).w32(0x40, 5);
        m.w32(0x0400_0044, 6);
        assert!(f.same(0x40, 8) && !f.gather(0x44, 60));
        f.catch_up(&m, 0, 4096);
        assert_eq!(f.take(&m, 3, 0x40, 8), [5, 0, 0, 0, 6, 0, 0, 0]);
        f.spread(&m, 0x40, 8);
        f.sheet(3, &m).w32(0x44, 9);
        assert_eq!((f.sheet(3, &m).r32(0x40), f.same(0x40, 8)), (5, false));
        // Une copie entière emporte la finesse avec elle.
        m.copy(0x0400_0200, 0x0400_0040, 64);
        f.copy(&m, 0x200, 0x40, 64);
        assert_eq!((f.sheet(3, &m).r32(0x204), f.sheet(1, &m).r32(0x204), m.r32(0x0400_0204)), (9, 6, 6));
        assert!(f.gather(0x200, 64) && f.same(0x200, 64));
    }
}
