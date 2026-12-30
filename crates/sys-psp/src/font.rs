//! Les lettres de la console : une police libre, dessinée à la demande du jeu.

use crate::kernel::Psp;
use ab_glyph::{Font, FontRef, OutlinedGlyph, ScaleFont, VariableFont};
use std::sync::OnceLock;

/// Taille en points et graisse de chaque police proposée ; la première est la japonaise sur la vraie console.
const SHELF: [(f32, bool); 5] = [(10.125, false), (10.125, false), (10.125, true), (7.0, false), (7.0, true)];
const LIB: u32 = 0x1000;
const OPEN: u32 = 0x2000;
const BAD: u32 = 0x8046_0003;
/// Points vers pixels, à 128 points par pouce.
const DPI: f32 = 128.0 / 72.0;

struct Face { font: &'static FontRef<'static>, size: f32 }
/// Une lettre : son dessin s'il y en a un, et son avance.
struct Letter { drawn: Option<OutlinedGlyph>, w: u32, h: u32, left: i32, top: i32, advance: f32 }

fn face(i: usize) -> Face {
    static BOTH: OnceLock<[FontRef<'static>; 2]> = OnceLock::new();
    let both = BOTH.get_or_init(|| [500.0, 800.0].map(|w| {
        let mut f = FontRef::try_from_slice(include_bytes!("../../app/assets/Nunito.ttf")).expect("police");
        f.set_variation(b"wght", w);
        f
    }));
    let (size, bold) = SHELF[i];
    Face { font: &both[bold as usize], size: size * DPI }
}
impl Face {
    fn letter(&self, c: u32) -> Letter {
        let id = self.font.glyph_id(char::from_u32(c).unwrap_or(' '));
        let advance = self.font.as_scaled(self.size).h_advance(id);
        let drawn = self.font.outline_glyph(id.with_scale(self.size));
        let b = drawn.as_ref().map(|g| g.px_bounds()).unwrap_or_default();
        Letter { drawn, w: b.width() as u32, h: b.height() as u32, left: b.min.x as i32, top: -b.min.y as i32, advance }
    }
}

/// La police derrière le numéro donné au jeu.
fn opened(p: &Psp) -> Option<Face> {
    p.a(0).checked_sub(OPEN).map(|i| i as usize).filter(|&i| i < SHELF.len()).map(face)
}
fn told(p: &Psp, at: u32, error: u32) { if at != 0 { p.mem.w32(at, error) } }
fn fixed(v: f32) -> u32 { (v * 64.0).round() as i32 as u32 }

/// La fiche d'une police, telle que les jeux la choisissent.
fn style(p: &Psp, at: u32, i: usize) {
    let (size, bold) = SHELF[i];
    p.mem.fill(at, 0, 0xA8);
    for (k, v) in [size, size, 128.0, 128.0].into_iter().enumerate() { p.mem.w32(at + k as u32 * 4, v.to_bits()) }
    // Famille sans empattement, style, langue (1 japonais, 2 latin).
    for (k, v) in [1, if bold { 5 } else { 1 }, 0, if i == 0 { 1 } else { 2 }, 0, 1].into_iter().enumerate() { p.mem.w16(at + 0x14 + k as u32 * 2, v) }
    let name = if i == 0 { "jpn0.pgf".into() } else { format!("ltn{}.pgf", i - 1) };
    for (k, b) in "Nunito".bytes().enumerate() { p.mem.w8(at + 0x20 + k as u32, b) }
    for (k, b) in name.bytes().enumerate() { p.mem.w8(at + 0x60 + k as u32, b) }
}

pub fn new_lib(p: &mut Psp) -> u32 { told(p, p.a(1), 0); LIB }
pub fn open(p: &mut Psp) -> u32 {
    let i = p.a(1);
    if i as usize >= SHELF.len() { told(p, p.a(3), BAD); return 0 }
    told(p, p.a(3), 0);
    OPEN + i
}
/// Le jeu apporte sa propre police : on lui prête la nôtre.
pub fn open_own(p: &mut Psp) -> u32 { told(p, p.a(3), 0); OPEN + 1 }
pub fn count(p: &mut Psp) -> u32 { told(p, p.a(1), 0); SHELF.len() as u32 }
pub fn list(p: &mut Psp) -> u32 {
    for i in 0..SHELF.len().min(p.a(2) as usize) { style(p, p.a(1) + i as u32 * 0xA8, i) }
    0
}
/// La police la plus proche de ce que le jeu demande.
pub fn best(p: &mut Psp) -> u32 {
    let at = p.a(1);
    let (high, wide) = (f32::from_bits(p.mem.r32(at + 4)), f32::from_bits(p.mem.r32(at)));
    let want = if high > 0.0 { high } else { wide };
    let bold = p.mem.r16(at + 0x16) == 5;
    told(p, p.a(2), 0);
    let far = |i: &usize| { let (s, b) = SHELF[*i]; (if want > 0.0 { ((s - want).abs() * 100.0) as u32 } else { 0 }) + (b != bold) as u32 };
    (1..SHELF.len()).min_by_key(far).unwrap_or(1) as u32
}

pub fn info(p: &mut Psp) -> u32 {
    let (Some(f), at) = (opened(p), p.a(1)) else { return BAD };
    let s = f.font.as_scaled(f.size);
    let (up, down) = (s.ascent(), s.descent());
    let max = [f.size * 1.2, up - down, up, down, 0.0, up, 0.0, up, f.size * 1.2, up - down];
    p.mem.fill(at, 0, 0x108);
    for (k, v) in max.into_iter().enumerate() {
        p.mem.w32(at + k as u32 * 4, fixed(v));
        p.mem.w32(at + 0x28 + k as u32 * 4, v.to_bits());
    }
    p.mem.w16(at + 0x50, max[0].ceil() as u16);
    p.mem.w16(at + 0x52, max[1].ceil() as u16);
    p.mem.w32(at + 0x54, f.font.glyph_count() as u32);
    style(p, at + 0x5C, (p.a(0) - OPEN) as usize);
    p.mem.w8(at + 0x104, 4);
    0
}
pub fn char_info(p: &mut Psp) -> u32 {
    let (Some(f), at) = (opened(p), p.a(2)) else { return BAD };
    let l = f.letter(p.a(1));
    let line = f.font.as_scaled(f.size).height();
    let whole = |v: i32| (v * 64) as u32;
    let v = [l.w, l.h, l.left as u32, l.top as u32, whole(l.w as i32), whole(l.h as i32), whole(l.top), whole(l.top - l.h as i32),
        whole(l.left), whole(l.top), whole(-(l.w as i32) / 2), 0, fixed(l.advance), fixed(line)];
    for (k, v) in v.into_iter().enumerate() { p.mem.w32(at + k as u32 * 4, v) }
    p.mem.w32(at + 0x38, 0);
    0
}
pub fn rect(p: &mut Psp) -> u32 {
    let (Some(f), at) = (opened(p), p.a(2)) else { return BAD };
    let l = f.letter(p.a(1));
    p.mem.w16(at, l.w as u16);
    p.mem.w16(at + 2, l.h as u16);
    0
}

pub fn image(p: &mut Psp) -> u32 { paint(p, [0, 0, i32::MAX, i32::MAX]) }
pub fn image_clip(p: &mut Psp) -> u32 { paint(p, [3, 4, 5, 6].map(|i| p.a(i) as i32)) }
/// Pose une lettre dans l'image du jeu, sans sortir de la zone permise.
fn paint(p: &mut Psp, [cx, cy, cw, ch]: [i32; 4]) -> u32 {
    let (Some(f), at) = (opened(p), p.a(2)) else { return BAD };
    let Some(g) = f.letter(p.a(1)).drawn else { return 0 };
    let [kind, x, y] = [0, 4, 8].map(|o| p.mem.r32(at + o));
    let [wide, high, line] = [0xC, 0xE, 0x10].map(|o| p.mem.r16(at + o) as i32);
    let (x, y, to) = (x as i32 >> 6, y as i32 >> 6, p.mem.r32(at + 0x14));
    let mem = &p.mem;
    g.draw(|gx, gy, v| {
        let (px, py) = (x + gx as i32, y + gy as i32);
        let inside = |v: i32, from: i32, size: i32, end: i32| v >= from.max(0) && v < from.saturating_add(size).min(end);
        if v <= 0.0 || !inside(px, cx, cw, wide) || !inside(py, cy, ch, high) { return }
        let v = (v.min(1.0) * 255.0).round() as u8;
        let row = to.wrapping_add((py * line) as u32);
        match kind {
            0 | 1 => {
                let at = row + px as u32 / 2;
                let old = mem.r8(at);
                mem.w8(at, if (px as u32 & 1) == kind { old & 0xF0 | v >> 4 } else { old & 0x0F | v & 0xF0 });
            }
            2 => mem.w8(row + px as u32, v),
            _ => { let n = kind.min(4); for i in 0..n { mem.w8(row + px as u32 * n + i, v) } }
        }
    });
    0
}
