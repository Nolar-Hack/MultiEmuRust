//! Format `.chd` (version 5) : le disque découpé en morceaux comprimés à part.

use crate::{SECTOR, Sector, Track, flac, lzma};
use emu_core::Source;

/// Un secteur suivi de ses 96 octets annexes.
const UNIT: usize = SECTOR + 96;

pub struct Chd {
    file: Box<dyn Source>,
    codecs: [[u8; 4]; 4],
    hunk: usize,
    meta: u64,
    /// Méthode, place et taille de chaque morceau.
    map: Vec<(u8, u64, u32)>,
    /// Le dernier morceau ouvert.
    now: usize,
    data: Vec<u8>,
}

fn be(b: &[u8]) -> u64 {
    b.iter().fold(0, |v, b| v << 8 | *b as u64)
}

/// Lecteur de bits, le plus fort d'abord.
struct Bits<'a> { b: &'a [u8], at: usize }
impl Bits<'_> {
    fn peek(&self, n: usize) -> u32 {
        (0..n).fold(0, |v, i| { let p = self.at + i; v << 1 | (self.b.get(p / 8).copied().unwrap_or(0) >> (7 - p % 8) & 1) as u32 })
    }
    fn take(&mut self, n: usize) -> u32 {
        let v = self.peek(n);
        self.at += n;
        v
    }
}

/// Codes de Huffman de la table : 16 symboles, 8 bits au plus.
struct Codes(Vec<(u8, u8)>);
impl Codes {
    fn read(b: &mut Bits) -> Option<Self> {
        let mut len = vec![];
        while len.len() < 16 {
            match b.take(4) {
                1 => match b.take(4) {
                    1 => len.push(1),
                    n => { let r = b.take(4) + 3; len.extend((0..r).map(|_| n as u8)) }
                },
                n => len.push(n as u8),
            }
        }
        if len.len() > 16 { return None }
        let mut start = [0u32; 17];
        let mut at = 0;
        for l in (1..=16).rev() {
            start[l] = at;
            at = (at + len.iter().filter(|n| **n as usize == l).count() as u32) >> 1;
        }
        let mut t = vec![(0, 0); 256];
        for (s, l) in len.iter().enumerate().filter(|l| *l.1 > 0) {
            let l = *l as usize;
            let code = start[l];
            start[l] += 1;
            if l > 8 { return None }
            t.get_mut((code as usize) << (8 - l)..((code + 1) as usize) << (8 - l))?.fill((s as u8, l as u8));
        }
        Some(Self(t))
    }
    fn next(&self, b: &mut Bits) -> u8 {
        let (s, l) = self.0[b.peek(8) as usize];
        b.at += l.max(1) as usize;
        s
    }
}

impl Chd {
    pub fn open(mut file: Box<dyn Source>) -> Result<Self, String> {
        let mut h = [0; 124];
        if !file.read_at(0, &mut h) { return Err("fichier incomplet".into()) }
        if be(&h[12..16]) != 5 { return Err("ce fichier .chd est d'un ancien format".into()) }
        if h[104..124].iter().any(|b| *b != 0) { return Err("ce fichier .chd dépend d'un autre".into()) }
        let codecs: [[u8; 4]; 4] = std::array::from_fn(|i| h[16 + i * 4..20 + i * 4].try_into().unwrap());
        if codecs.iter().any(|c| *c != [0; 4] && !matches!(c, b"cdlz" | b"cdzl" | b"cdfl")) { return Err("ce fichier .chd est comprimé d'une façon que je ne connais pas".into()) }
        let (total, hunk) = (be(&h[32..40]), be(&h[56..60]) as usize);
        if be(&h[60..64]) as usize != UNIT || hunk == 0 || hunk % UNIT != 0 || hunk > 1 << 22 { return Err("ce fichier .chd n'est pas un disque".into()) }
        let count = total.div_ceil(hunk as u64) as usize;
        if count > 1 << 20 { return Err("fichier abîmé".into()) }
        let at = be(&h[40..48]);
        let map = if codecs[0] == [0; 4] {
            let mut t = vec![0; count * 4];
            if !file.read_at(at, &mut t) { return Err("fichier incomplet".into()) }
            t.chunks(4).map(|c| (4, be(c) * hunk as u64, hunk as u32)).collect()
        } else {
            Self::table(&mut *file, at, count, hunk as u32).ok_or("table illisible : fichier abîmé")?
        };
        Ok(Self { file, codecs, hunk, meta: be(&h[48..56]), map, now: usize::MAX, data: vec![0; hunk] })
    }

    fn table(file: &mut dyn Source, at: u64, count: usize, hunk: u32) -> Option<Vec<(u8, u64, u32)>> {
        let mut h = [0; 16];
        if !file.read_at(at, &mut h) { return None }
        let size = be(&h[..4]) as usize;
        if size > 1 << 24 { return None }
        let mut raw = vec![0; size];
        if !file.read_at(at + 16, &mut raw) { return None }
        let mut b = Bits { b: &raw, at: 0 };
        let codes = Codes::read(&mut b)?;
        let (mut kinds, mut last, mut repeat) = (Vec::with_capacity(count), 0, 0);
        while kinds.len() < count {
            if repeat > 0 {
                repeat -= 1;
            } else {
                match codes.next(&mut b) {
                    7 => repeat = 2 + codes.next(&mut b) as u32,
                    8 => { repeat = 18 + ((codes.next(&mut b) as u32) << 4); repeat += codes.next(&mut b) as u32 }
                    k => last = k,
                }
            }
            kinds.push(last);
        }
        let mut place = be(&h[4..10]);
        let (len_bits, self_bits) = (h[12] as usize, h[13] as usize);
        let mut same = 0u64;
        let mut out = Vec::with_capacity(count);
        for k in kinds {
            out.push(match k {
                0..=4 => {
                    let n = if k == 4 { hunk } else { b.take(len_bits) };
                    b.take(16);
                    place += n as u64;
                    (k, place - n as u64, n)
                }
                5 => { same = b.take(self_bits) as u64; (5, same, 0) }
                9 => (5, same, 0),
                10 => { same += 1; (5, same, 0) }
                _ => return None,
            });
        }
        Some(out)
    }

    /// Les pistes, décrites dans des fiches à part.
    pub fn tracks(&mut self) -> Result<Vec<Track>, String> {
        let (mut at, mut out, mut lba, mut unit) = (self.meta, vec![], 0, 0u64);
        while at != 0 && out.len() < 99 {
            let mut h = [0; 16];
            if !self.file.read_at(at, &mut h) { break }
            let mut text = vec![0; (be(&h[5..8]) as usize).min(1 << 12)];
            self.file.read_at(at + 16, &mut text);
            at = be(&h[8..16]);
            if &h[..4] != b"CHT2" && &h[..4] != b"CHTR" { continue }
            let text = String::from_utf8_lossy(&text).into_owned();
            let field = |k: &str| text.split([' ', '\0']).find_map(|w| w.strip_prefix(k)?.strip_prefix(':')).unwrap_or("").to_string();
            let num = |k: &str| field(k).parse::<i32>().unwrap_or(0);
            let (frames, gap) = (num("FRAMES"), num("PREGAP"));
            let (data, kind) = (field("TYPE") != "AUDIO", field("TYPE"));
            if data && !kind.ends_with("_RAW") { return Err(format!("piste d'un genre inconnu : {kind}")) }
            // Le blanc du début n'est dans le fichier que s'il porte cette marque.
            let inside = field("PGTYPE").starts_with('V');
            // Avant la première piste, il ne compte pas.
            let (gap, from) = if out.is_empty() && !inside { (0, lba) } else { (gap, if inside { lba } else { lba + gap }) };
            let start = lba + gap;
            let end = from + frames;
            out.push(Track { gap: lba, start, end, data, from, file: 0, at: unit, size: SECTOR });
            lba = end;
            unit += (frames as u64).div_ceil(4) * 4;
        }
        if out.is_empty() { Err("ce fichier .chd ne décrit aucune piste".into()) } else { Ok(out) }
    }

    pub fn read(&mut self, unit: u64, out: &mut Sector) -> bool {
        let (h, k) = ((unit as usize * UNIT) / self.hunk, (unit as usize * UNIT) % self.hunk);
        if h != self.now {
            self.now = usize::MAX;
            if self.open_hunk(h).is_none() { return false }
            self.now = h;
        }
        out.copy_from_slice(&self.data[k..k + SECTOR]);
        true
    }

    fn open_hunk(&mut self, h: usize) -> Option<()> {
        let (mut kind, mut at, mut n) = *self.map.get(h)?;
        // Un morceau pareil à un autre renvoie à lui.
        for _ in 0..8 {
            if kind != 5 { break }
            (kind, at, n) = *self.map.get(at as usize)?;
        }
        if kind == 4 { return self.file.read_at(at, &mut self.data).then_some(()) }
        let codec = self.codecs.get(kind as usize)?;
        let mut raw = vec![0; n as usize];
        if !self.file.read_at(at, &mut raw) { return None }
        let frames = self.hunk / UNIT;
        let mut flat = vec![0; frames * SECTOR];
        let marks = frames.div_ceil(8);
        match codec {
            b"cdfl" => flac::decode(&raw, &mut flat)?,
            b"cdlz" | b"cdzl" => {
                let wide = if self.hunk < 65536 { 2 } else { 3 };
                let head = marks + wide;
                let size = be(raw.get(marks..head)?) as usize;
                let body = raw.get(head..head + size)?;
                if codec == b"cdlz" {
                    lzma::decode(body, &mut flat)?;
                } else {
                    let n = miniz_oxide::inflate::decompress_slice_iter_to_slice(&mut flat, std::iter::once(body), false, true).ok()?;
                    if n != frames * SECTOR { return None }
                }
            }
            _ => return None,
        }
        for (i, s) in flat.as_chunks_mut::<SECTOR>().0.iter_mut().enumerate() {
            // L'en-tête d'un secteur de données a été retiré ; ses codes de correction
            // aussi, mais aucune console ne les réclame.
            if codec != b"cdfl" && raw[i / 8] >> (i % 8) & 1 != 0 { s[..12].copy_from_slice(b"\0\xFF\xFF\xFF\xFF\xFF\xFF\xFF\xFF\xFF\xFF\0") }
            self.data[i * UNIT..i * UNIT + SECTOR].copy_from_slice(s);
        }
        Some(())
    }
}
