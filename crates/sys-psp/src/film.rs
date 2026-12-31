//! Les films : le jeu apporte le fichier morceau par morceau, on sépare l'image du son et on décode l'image.

use crate::kernel::{Psp, list};
use emu_core::{Persist, StateIo, persist};
use openh264::OpenH264API;
use openh264::decoder::{Decoder, DecoderConfig, Flush};
use openh264::formats::YUVSource;

const PACK: usize = 2048;
/// Une image, un morceau de son, en 90 000es de seconde.
const PICTURE: u64 = 3003;
const SOUND: u64 = 4180;

/// Ce qu'il faut pour décoder une image, et l'instant où elle se montre.
#[derive(Default)]
struct Unit { at: u64, data: Vec<u8> }
impl Persist for Unit { fn persist(&mut self, s: &mut StateIo) { self.at.persist(s); list(&mut self.data, s) } }

#[derive(Default)]
struct Mark { pos: u32, at: u64 }
persist!(Mark { pos, at });

#[derive(Default)]
pub struct Film {
    /// L'image, à la suite, et où commence chacune ; `packs` : où finit chaque morceau reçu.
    video: Vec<u8>, cuts: Vec<u32>, scan: u32, marks: Vec<Mark>, packs: Vec<u32>,
    sound: Vec<u8>, times: [u64; 2],
    /// Morceaux reçus, attendus (0 : inconnu), et demandes restées sans réponse depuis.
    got: u32, total: u32, asked: u32,
    /// Images prises par le jeu et pas encore décodées.
    queue: Vec<Unit>,
    pub format: u32,
    /// Morceaux de son pris et pas encore décodés.
    heard: Vec<Unit>, track: crate::music::Track,
    decoder: Option<Decoder>,
    /// La dernière image, en rouge, vert, bleu.
    pic: Picture,
}
impl Persist for Film {
    fn persist(&mut self, s: &mut StateIo) {
        list(&mut self.video, s); list(&mut self.cuts, s); self.scan.persist(s); list(&mut self.marks, s); list(&mut self.packs, s);
        list(&mut self.sound, s); self.times.persist(s); self.got.persist(s); self.total.persist(s); self.asked.persist(s);
        list(&mut self.queue, s); self.format.persist(s); list(&mut self.heard, s);
        // Le décodeur ne se garde pas : le film reprend à sa prochaine image complète.
        if s.loading() { self.decoder = None }
    }
}

/// Une image décodée : clarté, puis les deux couleurs, moitié moins fines.
#[derive(Default)]
struct Picture { wide: usize, high: usize, planes: Vec<u8> }

fn stamp(t: &[u8]) -> u64 {
    let [a, b, c, d, e] = [0, 1, 2, 3, 4].map(|i| t[i] as u64);
    (a >> 1 & 7) << 30 | b << 22 | (c >> 1) << 15 | d << 7 | e >> 1
}

impl Film {
    /// Un nouveau film, de tant d'octets.
    pub fn start(&mut self, size: u32) {
        *self = Film { total: size / PACK as u32, format: self.format, times: [90_000; 2], ..Default::default() };
    }

    /// Range un morceau reçu.
    pub fn feed(&mut self, d: &[u8]) {
        for pack in d.chunks_exact(PACK) {
            self.unpack(pack);
            self.packs.push(self.video.len() as u32);
            self.got += 1;
        }
        self.asked = 0;
        // Chaque image commence par un repère.
        while let Some(w) = self.video.get(self.scan as usize..self.scan as usize + 4) {
            if w[..3] == [0, 0, 1] && w[3] & 31 == 9 { self.cuts.push(self.scan) }
            self.scan += 1;
        }
    }
    fn unpack(&mut self, d: &[u8]) {
        let mut p = 0;
        while p + 14 <= d.len() && d[p..p + 3] == [0, 0, 1] {
            let kind = d[p + 3];
            if kind == 0xBA { p += 14 + (d[p + 13] & 7) as usize; continue }
            let end = p + 6 + u16::from_be_bytes([d[p + 4], d[p + 5]]) as usize;
            let from = p + 9 + d[p + 8] as usize;
            if end > d.len() { return }
            match kind {
                0xE0 if from <= end => {
                    if d[p + 7] & 0x80 != 0 { self.marks.push(Mark { pos: self.video.len() as u32, at: stamp(&d[p + 9..]) }) }
                    self.video.extend_from_slice(&d[from..end]);
                }
                0xBD if from + 4 <= end => self.sound.extend_from_slice(&d[from + 4..end]),
                _ => {}
            }
            p = end;
        }
    }
    /// Morceaux reçus dont l'image n'a pas encore été prise.
    pub fn left(&self) -> u32 { if self.cuts.len() < 2 && !self.complete() { 0 } else { self.packs.len() as u32 } }
    fn complete(&self) -> bool { self.total != 0 && self.got >= self.total || self.asked > 60 }

    /// Prend l'image suivante ; donne son instant.
    fn picture(&mut self) -> Option<u64> {
        self.asked += 1;
        let from = *self.cuts.first()?;
        let end = match self.cuts.get(1) { Some(&e) => e, None if self.complete() => self.video.len() as u32, None => return None };
        let n = self.marks.partition_point(|m| m.pos <= from);
        let at = self.marks.drain(..n).next_back().map_or(self.times[0], |m| m.at);
        self.times[0] = at + PICTURE;
        self.queue.push(Unit { at, data: self.video[from as usize..end as usize].to_vec() });
        self.video.drain(..end as usize);
        self.cuts.remove(0);
        self.cuts.iter_mut().for_each(|c| *c -= end);
        self.marks.iter_mut().for_each(|m| m.pos = m.pos.saturating_sub(end));
        self.scan = self.scan.saturating_sub(end);
        self.packs.retain_mut(|p| { let keep = *p > end; *p = p.saturating_sub(end); keep });
        self.asked = 0;
        Some(at)
    }
    /// Prend le morceau de son suivant ; donne son instant.
    fn noise(&mut self) -> Option<u64> {
        let start = self.sound.windows(2).position(|w| w == [0x0F, 0xD0])?;
        let h = self.sound.get(start..start + 4)?;
        let n = start + ((h[2] as usize & 3) << 8 | h[3] as usize) * 8 + 16;
        if self.sound.len() < n { return None }
        let at = self.times[1];
        self.heard.push(Unit { at, data: self.sound.drain(..n).skip(start).collect() });
        self.times[1] += SOUND;
        Some(at)
    }

    /// Décode tout ce que le jeu a pris jusqu'à cet instant.
    fn decode(&mut self, at: u64) {
        let n = self.queue.iter().rposition(|u| u.at == at).map_or(self.queue.len().min(1), |i| i + 1);
        for u in self.queue.drain(..n) {
            if self.decoder.is_none() {
                let c = DecoderConfig::new().flush_after_decode(Flush::NoFlush);
                self.decoder = Decoder::with_api_config(OpenH264API::from_source(), c).ok();
            }
            let Some(Ok(Some(y))) = self.decoder.as_mut().map(|d| d.decode(&u.data)) else { continue };
            let ((w, h), (sy, su, sv)) = (y.dimensions(), y.strides());
            let p = &mut self.pic;
            (p.wide, p.high) = (w, h);
            p.planes.clear();
            for (d, s, w, h) in [(y.y(), sy, w, h), (y.u(), su, w / 2, h / 2), (y.v(), sv, w / 2, h / 2)] {
                for l in d.chunks(s).take(h) { p.planes.extend_from_slice(&l[..w]) }
            }
        }
    }
}

const NO_DATA: u32 = 0x8061_8001;
/// Le jeu demande l'image ou le son qui suit.
pub fn unit(p: &mut Psp, sound: bool) -> u32 {
    let (au, ring) = (p.a(2), p.ui.movie[0]);
    let at = if sound { p.film.noise() } else { p.film.picture() };
    if ring != 0 && !sound { p.mem.w32(ring + 12, p.film.left()) }
    let Some(at) = at else { return NO_DATA };
    for i in 0..2 { p.mem.w32(au + i * 8, (at >> 32) as u32); p.mem.w32(au + i * 8 + 4, at as u32) }
    0
}

/// Décode le son que le jeu a pris.
pub fn hear(p: &mut Psp) -> u32 {
    let (at, to) = (when(p), p.a(2));
    let f = &mut p.film;
    let n = f.heard.iter().rposition(|u| u.at == at).map_or(f.heard.len().min(1), |i| i + 1);
    let mut out = vec![0; 8192];
    for u in f.heard.drain(..n) { out = f.track.play(&u.data) }
    p.mem.put(to, &out);
    0
}

fn when(p: &Psp) -> u64 { let au = p.a(1); (p.mem.r32(au) as u64) << 32 | p.mem.r32(au + 4) as u64 }
/// Décode vers l'image du jeu.
pub fn decode(p: &mut Psp) -> u32 {
    let (line, to, done) = (p.a(2), p.mem.r32(p.a(3)), p.a(4));
    p.film.decode(when(p));
    if !p.film.pic.planes.is_empty() { show(p, &p.film.pic, to, line as usize, [0, 0, usize::MAX, usize::MAX]) }
    p.mem.w32(done, 1);
    p.sleep(3000, false)
}

/// En tête d'une image gardée dans la mémoire du jeu, avant ses couleurs.
const SEAL: u32 = 0x4D4C_4946;
/// Décode vers une image intermédiaire, que le jeu fera convertir ensuite.
pub fn decode_raw(p: &mut Psp) -> u32 {
    let (to, done) = (p.mem.r32(p.a(2)), p.a(3));
    p.film.decode(when(p));
    let c = &p.film.pic;
    for (i, v) in [if c.planes.is_empty() { 0 } else { SEAL }, c.wide as u32, c.high as u32].into_iter().enumerate() { p.mem.w32(to + i as u32 * 4, v) }
    p.mem.put(to + 128, &c.planes);
    p.mem.w32(done, 1);
    p.sleep(3000, false)
}
/// Compte rendu de la dernière image : réussite, sa taille, ses bords, et si elle est prête à montrer.
pub fn detail(p: &mut Psp) -> u32 {
    let (to, c) = (p.a(1), &p.film.pic);
    let ready = !c.planes.is_empty() as u32;
    for (i, v) in [ready, ready, c.wide as u32, c.high as u32, 0, 0, 0, 0, ready].into_iter().enumerate() { p.mem.w32(to + i as u32 * 4, v) }
    0
}
pub fn convert(p: &mut Psp) -> u32 {
    let (from, zone, line, to) = (p.a(1), p.a(2), p.a(3), p.a(4));
    let [seal, wide, high] = [0, 4, 8].map(|o| p.mem.r32(from + o));
    if seal != SEAL || wide > 1024 || high > 1024 { return 0 }
    let (wide, high) = (wide as usize, high as usize);
    let c = Picture { wide, high, planes: p.mem.take(from + 128, wide * high * 3 / 2) };
    show(p, &c, to, line as usize, [0, 4, 8, 12].map(|o| p.mem.r32(zone + o) as usize));
    0
}

/// Écrit une image dans la mémoire du jeu, aux couleurs qu'il a choisies.
fn show(p: &Psp, c: &Picture, to: u32, line: usize, [zx, zy, zw, zh]: [usize; 4]) {
    let size = if p.film.format == 3 { 4 } else { 2 };
    let (y, rest) = c.planes.split_at(c.wide * c.high);
    let (u, v) = rest.split_at(rest.len() / 2);
    let mut row = Vec::with_capacity(c.wide * 4);
    let (x0, x1) = (zx.min(c.wide), zx.saturating_add(zw).min(c.wide).min(zx + line));
    for (i, l) in (zy..zy.saturating_add(zh).min(c.high)).enumerate() {
        row.clear();
        let (ys, half) = (&y[l * c.wide..][..c.wide], l / 2 * (c.wide / 2));
        for x in x0..x1 {
            let (y, u, v) = ((ys[x] as i32 - 16) * 298 + 128, u[half + x / 2] as i32 - 128, v[half + x / 2] as i32 - 128);
            let [r, g, b] = [y + 409 * v, y - 100 * u - 208 * v, y + 516 * u].map(|c| (c >> 8).clamp(0, 255) as u32);
            match p.film.format {
                0 => row.extend(((r >> 3 | g >> 2 << 5 | b >> 3 << 11) as u16).to_le_bytes()),
                1 => row.extend(((r >> 3 | g >> 3 << 5 | b >> 3 << 10 | 0x8000) as u16).to_le_bytes()),
                2 => row.extend(((r >> 4 | g >> 4 << 4 | b >> 4 << 8 | 0xF000) as u16).to_le_bytes()),
                _ => row.extend([r as u8, g as u8, b as u8, 255]),
            }
        }
        p.mem.put(to + (i * line * size) as u32, &row);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Un morceau de film : en-tête, puis des paquets d'une sorte donnée.
    fn pack(kind: u8, body: &[u8], at: Option<u64>) -> Vec<u8> {
        let mut d = vec![0, 0, 1, 0xBA, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0xF8];
        let time = at.map_or(vec![], |t| vec![0x21 | (t >> 29) as u8 & 14, (t >> 22) as u8, (t >> 14) as u8 | 1, (t >> 7) as u8, (t << 1) as u8 | 1]);
        let n = 3 + time.len() + body.len();
        d.extend([0, 0, 1, kind, (n >> 8) as u8, n as u8, 0x81, if at.is_some() { 0x80 } else { 0 }, time.len() as u8]);
        d.extend(time);
        d.extend(body);
        d.resize(PACK, 0xFF);
        d
    }

    #[test]
    fn splits_pictures_and_sound() {
        let mut f = Film::default();
        f.start(4 * PACK as u32);
        assert!(f.picture().is_none());
        f.feed(&pack(0xE0, &[0, 0, 1, 9, 1, 2, 3], Some(1_234_567)));
        assert!(f.picture().is_none(), "la suite manque");
        f.feed(&pack(0xE0, &[4, 0, 0, 1, 9, 5], None));
        let mut sound = vec![0, 0, 0, 0, 0x0F, 0xD0, 0, 1];
        sound.extend([7; 16]);
        f.feed(&pack(0xBD, &sound, Some(90_000)));
        assert_eq!(f.picture(), Some(1_234_567));
        assert_eq!(f.queue[0].data, [0, 0, 1, 9, 1, 2, 3, 4]);
        assert!(f.noise().is_none(), "il manque quatre octets");
        f.feed(&pack(0xBD, &[0, 0, 0, 0, 7, 7, 7, 7], None));
        assert_eq!((f.noise(), f.noise()), (Some(90_000), None));
        // Tout est arrivé : la dernière image se prend sans attendre de suite.
        assert_eq!((f.picture(), f.picture(), f.left()), (Some(1_234_567 + PICTURE), None, 0));
    }
}
