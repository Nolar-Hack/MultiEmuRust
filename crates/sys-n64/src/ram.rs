//! Mémoires partagées entre le jeu et les fils de dessin.
//!
//! La console range ses octets dans l'ordre inverse du nôtre. On garde chaque mot de 32 bits dans
//! l'ordre de l'appareil : les lectures de 32 bits, les plus fréquentes, ne coûtent rien.

use emu_core::Persist;
use std::alloc::{Layout, alloc_zeroed, dealloc, handle_alloc_error};
use std::sync::atomic::{AtomicU8, AtomicU16, AtomicU32, Ordering::Relaxed};

/// Un bloc à zéro, réservé d'avance mais occupé seulement là où l'on écrit.
pub struct Block { p: *mut u8, layout: Layout }

// SAFETY : tous les accès passent par des opérations atomiques, et le bloc vit aussi longtemps que lui.
unsafe impl Send for Block {}
unsafe impl Sync for Block {}

impl Block {
    /// `size` : une puissance de deux, pour que chaque accès retombe dedans.
    pub fn new(size: usize) -> Self {
        assert!(size.is_power_of_two() && size >= 8);
        let layout = Layout::from_size_align(size, 16).unwrap();
        // SAFETY : la taille n'est pas nulle.
        let p = unsafe { alloc_zeroed(layout) };
        if p.is_null() { handle_alloc_error(layout) }
        Self { p, layout }
    }
    /// Début du bloc, pour le code traduit.
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    pub fn start(&self) -> *const u8 { self.p }
    #[inline(always)]
    fn at(&self, a: usize) -> *mut u8 {
        // SAFETY : le masque garde l'adresse dans le bloc.
        unsafe { self.p.add(a & (self.layout.size() - 1)) }
    }
    // SAFETY, pour les six : adresse dans le bloc, alignée par le masque, valable tant que `self` vit.
    #[inline(always)]
    pub fn get8(&self, a: usize) -> u8 { unsafe { AtomicU8::from_ptr(self.at(a)) }.load(Relaxed) }
    #[inline(always)]
    pub fn set8(&self, a: usize, v: u8) { unsafe { AtomicU8::from_ptr(self.at(a)) }.store(v, Relaxed) }
    #[inline(always)]
    pub fn get16(&self, a: usize) -> u16 { unsafe { AtomicU16::from_ptr(self.at(a & !1).cast()) }.load(Relaxed) }
    #[inline(always)]
    pub fn set16(&self, a: usize, v: u16) { unsafe { AtomicU16::from_ptr(self.at(a & !1).cast()) }.store(v, Relaxed) }
    #[inline(always)]
    pub fn get32(&self, a: usize) -> u32 { unsafe { AtomicU32::from_ptr(self.at(a & !3).cast()) }.load(Relaxed) }
    #[inline(always)]
    pub fn set32(&self, a: usize, v: u32) { unsafe { AtomicU32::from_ptr(self.at(a & !3).cast()) }.store(v, Relaxed) }
    /// Vue brute, pour le compagnon. À n'utiliser qu'entre deux images.
    pub fn bytes(&self) -> &[u8] {
        // SAFETY : tout le bloc est initialisé ; plus aucun fil de dessin n'écrit à ce moment-là.
        unsafe { std::slice::from_raw_parts(self.p, self.layout.size()) }
    }
    /// Pour les sauvegardes : l'ordre des octets ne compte pas, tant qu'il est le même au retour.
    pub fn persist(&self, s: &mut emu_core::StateIo) {
        let mut b = [0u8; 4096];
        for page in (0..self.layout.size()).step_by(4096) {
            if !s.loading() { b.copy_from_slice(&self.bytes()[page..page + 4096]) }
            s.bytes(&mut b);
            if s.loading() { for (i, w) in b.as_chunks::<4>().0.iter().enumerate() { self.set32(page + i * 4, u32::from_le_bytes(*w)) } }
        }
    }
}
/// Une suite dont la longueur change en cours de jeu.
pub fn persist_list<T: emu_core::Persist + Default + Clone>(v: &mut Vec<T>, s: &mut emu_core::StateIo) {
    let mut n = v.len() as u32;
    emu_core::Persist::persist(&mut n, s);
    v.resize((n as usize).min(1 << 20), T::default());
    v.persist(s);
}
impl Drop for Block {
    fn drop(&mut self) {
        // SAFETY : même bloc et même forme qu'à la réservation.
        unsafe { dealloc(self.p, self.layout) }
    }
}

pub const RAM: usize = 0x80_0000;

/// Mémoire principale, aux adresses de la console.
pub struct Ram(pub Block);

impl Ram {
    pub fn new() -> Self { Self(Block::new(RAM)) }
    #[inline(always)]
    pub fn r8(&self, a: u32) -> u8 { self.0.get8(a as usize ^ 3) }
    #[inline(always)]
    pub fn r16(&self, a: u32) -> u16 { self.0.get16(a as usize ^ 2) }
    #[inline(always)]
    pub fn r32(&self, a: u32) -> u32 { self.0.get32(a as usize) }
    #[inline(always)]
    pub fn r64(&self, a: u32) -> u64 { (self.r32(a & !7) as u64) << 32 | self.r32(a & !7 | 4) as u64 }
    #[inline(always)]
    pub fn w8(&self, a: u32, v: u8) { self.0.set8(a as usize ^ 3, v) }
    #[inline(always)]
    pub fn w16(&self, a: u32, v: u16) { self.0.set16(a as usize ^ 2, v) }
    #[inline(always)]
    pub fn w32(&self, a: u32, v: u32) { self.0.set32(a as usize, v) }
    #[inline(always)]
    pub fn w64(&self, a: u32, v: u64) { self.w32(a & !7, (v >> 32) as u32); self.w32(a & !7 | 4, v as u32) }
}
