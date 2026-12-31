//! La mémoire de la console : une seule suite d'octets, dont chaque adresse donne la place.

use emu_core::StateIo;
use std::cell::UnsafeCell;

pub const RAM: usize = 32 << 20;
pub const VRAM: usize = 2 << 20;
pub const SPAD: usize = 16 << 10;
const ALL: usize = RAM + VRAM + SPAD + 64;

/// Partagée entre le processeur et les fils qui dessinent : chacun de ceux-ci ne touche que ses
/// lignes de l'écran, et le processeur attend qu'ils aient fini avant de reprendre.
pub struct Mem(Box<UnsafeCell<[u8; ALL]>>);
unsafe impl Sync for Mem {}
unsafe impl Send for Mem {}

/// Place d'une adresse ; tout ce qui n'existe pas tombe dans un recoin sans effet.
#[inline(always)]
pub fn place(a: u32) -> usize {
    let a = a & 0x1FFF_FFFF;
    if a.wrapping_sub(0x0800_0000) < RAM as u32 { (a - 0x0800_0000) as usize }
    else if a.wrapping_sub(0x0400_0000) < 0x80_0000 { RAM + (a as usize & VRAM - 1) }
    else if a.wrapping_sub(0x1_0000) < SPAD as u32 { RAM + VRAM + (a - 0x1_0000) as usize }
    else { RAM + VRAM + SPAD + (a & 15) as usize }
}
pub fn valid(a: u32) -> bool { place(a) < RAM + VRAM + SPAD }

impl Mem {
    pub fn new() -> Self {
        let v = vec![0u8; ALL].into_boxed_slice();
        // Même taille, même alignement : seul le type change.
        Self(unsafe { Box::from_raw(Box::into_raw(v) as *mut UnsafeCell<[u8; ALL]>) })
    }
    #[inline(always)]
    fn ptr(&self, at: usize, n: usize) -> *mut u8 {
        assert!(at + n <= ALL);
        unsafe { (self.0.get() as *mut u8).add(at) }
    }
    #[inline(always)]
    pub fn block(&self, a: u32) -> [u8; 64] {
        let i = place(a);
        if place(a.wrapping_add(63)) == i + 63 { unsafe { (self.ptr(i, 64) as *const [u8; 64]).read() } } else { std::array::from_fn(|k| self.r8(a.wrapping_add(k as u32))) }
    }
    #[inline(always)]
    pub fn r8(&self, a: u32) -> u8 { unsafe { *self.ptr(place(a), 1) } }
    #[inline(always)]
    pub fn r16(&self, a: u32) -> u16 { u16::from_le(unsafe { (self.ptr(place(a), 2) as *const u16).read_unaligned() }) }
    #[inline(always)]
    pub fn r32(&self, a: u32) -> u32 { u32::from_le(unsafe { (self.ptr(place(a), 4) as *const u32).read_unaligned() }) }
    #[inline(always)]
    pub fn w8(&self, a: u32, v: u8) { unsafe { *self.ptr(place(a), 1) = v } }
    #[inline(always)]
    pub fn w16(&self, a: u32, v: u16) { unsafe { (self.ptr(place(a), 2) as *mut u16).write_unaligned(v.to_le()) } }
    #[inline(always)]
    pub fn w32(&self, a: u32, v: u32) { unsafe { (self.ptr(place(a), 4) as *mut u32).write_unaligned(v.to_le()) } }
    #[allow(dead_code)]
    pub fn start(&self) -> *mut u8 { self.ptr(0, ALL) }
    pub fn vram_ptr(&self) -> *mut u8 { self.ptr(RAM, VRAM) }
    pub fn vram(&self) -> &[u8] { unsafe { std::slice::from_raw_parts(self.vram_ptr(), VRAM) } }
    pub fn rf(&self, a: u32) -> f32 { f32::from_bits(self.r32(a)) }
    pub fn w64(&self, a: u32, v: u64) { self.w32(a, v as u32); self.w32(a + 4, (v >> 32) as u32) }
    pub fn r64(&self, a: u32) -> u64 { self.r32(a) as u64 | (self.r32(a + 4) as u64) << 32 }

    /// Combien d'octets se suivent vraiment à partir d'une adresse.
    fn room(a: u32, n: usize) -> usize {
        let p = place(a);
        let end = if p < RAM { RAM } else if p < RAM + VRAM { RAM + VRAM } else if p < RAM + VRAM + SPAD { RAM + VRAM + SPAD } else { p };
        n.min(end - p)
    }
    pub fn put(&self, a: u32, d: &[u8]) {
        let n = Self::room(a, d.len());
        unsafe { std::ptr::copy_nonoverlapping(d.as_ptr(), self.ptr(place(a), n), n) }
    }
    pub fn take(&self, a: u32, n: usize) -> Vec<u8> {
        let mut v = vec![0; n.min(64 << 20)];
        let m = Self::room(a, v.len());
        unsafe { std::ptr::copy_nonoverlapping(self.ptr(place(a), m), v.as_mut_ptr(), m) }
        v
    }
    pub fn fill(&self, a: u32, v: u8, n: usize) {
        let n = Self::room(a, n);
        unsafe { std::ptr::write_bytes(self.ptr(place(a), n), v, n) }
    }
    pub fn copy(&self, to: u32, from: u32, n: usize) {
        let n = Self::room(to, Self::room(from, n));
        unsafe { std::ptr::copy(self.ptr(place(from), n), self.ptr(place(to), n), n) }
    }
    /// Un nombre qui change si l'un de ces octets change.
    pub fn sum(&self, a: u32, n: usize) -> u64 {
        const K: u64 = 0x9E37_79B9_7F4A_7C15;
        let n = Self::room(a, n);
        let d = unsafe { std::slice::from_raw_parts(self.ptr(place(a), n), n) };
        let word = |b: &[u8]| u64::from_le_bytes(b.try_into().unwrap());
        let (rows, rest) = d.as_chunks::<32>();
        let mut l = [1u64, 2, 3, 4];
        for r in rows { for i in 0..4 { l[i] = (l[i] ^ word(&r[i * 8..i * 8 + 8])).wrapping_mul(K).rotate_left(29) } }
        let mut s = l.into_iter().fold(n as u64, |s, v| (s ^ v).wrapping_mul(K).rotate_left(31));
        for b in rest { s = (s ^ *b as u64).wrapping_mul(K).rotate_left(29) }
        s
    }
    pub fn text(&self, a: u32) -> String {
        if a == 0 { return String::new() }
        let b: Vec<u8> = (0..512).map(|i| self.r8(a + i)).take_while(|c| *c != 0).collect();
        String::from_utf8_lossy(&b).into_owned()
    }
    /// Un texte dans une case de taille fixe, toujours terminé.
    pub fn put_text(&self, a: u32, t: &str, room: usize) {
        self.fill(a, 0, room);
        self.put(a, &t.as_bytes()[..t.len().min(room.saturating_sub(1))]);
    }
    pub fn ram(&self) -> &[u8] { unsafe { &(&*self.0.get())[..RAM] } }
}
impl Mem {
    /// Toute la mémoire, gardée ou relue. Personne ne dessine à ce moment-là.
    pub fn state(&self, s: &mut StateIo) { s.bytes(unsafe { &mut (&mut *self.0.get())[..] }) }
}
