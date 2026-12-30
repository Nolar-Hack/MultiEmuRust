//! Le disque : une image de l'UMD, telle quelle ou serrée (CSO).

use emu_core::Source;

pub struct Iso { from: Box<dyn Source>, size: u64, packed: Option<Packed> }
struct Packed { block: u32, index: Vec<u32>, shift: u32, last: Option<(u32, Vec<u8>)> }

#[derive(Clone, Default, Debug)]
pub struct Entry { pub name: String, pub lba: u32, pub size: u32, pub dir: bool }

impl Iso {
    pub fn open(mut from: Box<dyn Source>) -> Result<Self, String> {
        let (size, mut h) = (from.size(), [0u8; 24]);
        if !from.read_at(0, &mut h) { return Err("ce fichier est vide".into()) }
        let word = |i: usize| u32::from_le_bytes(h[i..i + 4].try_into().unwrap());
        let mut iso = Self { from, size, packed: None };
        if &h[..4] == b"CISO" {
            let (size, block) = (word(8) as u64 | (word(12) as u64) << 32, word(16));
            if !(512..=1 << 20).contains(&block) || size > 4 << 30 { return Err("ce fichier CSO est abîmé".into()) }
            let mut raw = vec![0; (size.div_ceil(block as u64) as usize + 1) * 4];
            if !iso.from.read_at(24, &mut raw) { return Err("ce fichier CSO est abîmé".into()) }
            iso.size = size;
            iso.packed = Some(Packed { block, index: raw.as_chunks::<4>().0.iter().map(|b| u32::from_le_bytes(*b)).collect(), shift: h[21] as u32, last: None });
        }
        Ok(iso)
    }
    pub fn size(&self) -> u64 { self.size }

    pub fn read(&mut self, at: u64, out: &mut [u8]) {
        let Some(p) = &mut self.packed else {
            let n = (self.size.saturating_sub(at) as usize).min(out.len());
            self.from.read_at(at, &mut out[..n]);
            return;
        };
        let (mut at, mut done) = (at, 0);
        while done < out.len() && at < self.size {
            let (b, k) = ((at / p.block as u64) as u32, (at % p.block as u64) as usize);
            if p.last.as_ref().is_none_or(|l| l.0 != b) {
                let (i, j) = (p.index[b as usize], p.index[b as usize + 1]);
                let place = |v: u32| ((v & 0x7FFF_FFFF) as u64) << p.shift;
                let mut raw = vec![0; (place(j).saturating_sub(place(i)) as usize).min(2 << 20)];
                self.from.read_at(place(i), &mut raw);
                let mut full = if i >> 31 != 0 { raw } else { crate::inflate::inflate(&raw).0 };
                full.resize(p.block as usize, 0);
                p.last = Some((b, full));
            }
            let src = &p.last.as_ref().unwrap().1[k..];
            let n = src.len().min(out.len() - done);
            out[done..done + n].copy_from_slice(&src[..n]);
            (done, at) = (done + n, at + n as u64);
        }
    }

    pub fn list(&mut self, dir: &Entry) -> Vec<Entry> {
        let mut d = vec![0; (dir.size as usize).min(4 << 20)];
        self.read(dir.lba as u64 * 2048, &mut d);
        let (mut at, mut out) = (0, vec![]);
        while at + 34 <= d.len() {
            let n = d[at] as usize;
            if n == 0 { at = (at / 2048 + 1) * 2048; continue }
            let Some(r) = d.get(at..at + n) else { break };
            at += n;
            if n < 34 { continue }
            let word = |i: usize| u32::from_le_bytes(r[i..i + 4].try_into().unwrap());
            let raw = &r[33..(33 + r[32] as usize).min(n)];
            if raw == [0] || raw == [1] { continue }
            let name = String::from_utf8_lossy(raw).split(';').next().unwrap_or("").to_string();
            out.push(Entry { name, lba: word(2), size: word(10), dir: r[25] & 2 != 0 });
        }
        out
    }
    pub fn find(&mut self, path: &str) -> Option<Entry> {
        let mut v = [0; 190];
        self.read(16 * 2048, &mut v);
        if &v[1..6] != b"CD001" { return None }
        let word = |i: usize| u32::from_le_bytes(v[i..i + 4].try_into().unwrap());
        let mut e = Entry { name: String::new(), lba: word(158), size: word(166), dir: true };
        for part in path.split(['/', '\\']).filter(|p| !p.is_empty() && *p != ".") {
            if !e.dir { return None }
            e = self.list(&e).into_iter().find(|x| x.name.eq_ignore_ascii_case(part))?;
        }
        Some(e)
    }
    pub fn file(&mut self, path: &str) -> Option<Vec<u8>> {
        let e = self.find(path).filter(|e| !e.dir && e.size < 32 << 20)?;
        let mut d = vec![0; e.size as usize];
        self.read(e.lba as u64 * 2048, &mut d);
        Some(d)
    }
}

/// Une valeur du fichier de présentation du jeu (PARAM.SFO).
pub fn sfo(d: &[u8], key: &str) -> Option<Vec<u8>> {
    let word = |i: usize| Some(u32::from_le_bytes(d.get(i..i + 4)?.try_into().ok()?) as usize);
    let half = |i: usize| Some(u16::from_le_bytes(d.get(i..i + 2)?.try_into().ok()?) as usize);
    let (keys, data) = (word(8)?, word(12)?);
    for i in 0..word(16)?.min(256) {
        let e = 20 + i * 16;
        let name = d.get(keys + half(e)?..)?;
        if name.starts_with(key.as_bytes()) && name.get(key.len()) == Some(&0) {
            return d.get(data + word(e + 12)?..data + word(e + 12)? + word(e + 4)?).map(<[u8]>::to_vec);
        }
    }
    None
}
