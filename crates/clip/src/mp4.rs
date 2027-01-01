//! Le fichier MP4 : une piste d'images H.264, une piste de son AAC, mêlées par demi-seconde.

use crate::Packet;

/// Ce qu'il faut savoir pour lire les images : donné par l'encodeur au milieu d'elles.
#[derive(Default)]
pub struct Head { sequence: Vec<u8>, picture: Vec<u8> }

/// Les morceaux d'un flux, séparés par 00 00 01.
fn pieces(d: &[u8]) -> Vec<&[u8]> {
    let marks: Vec<usize> = d.windows(3).enumerate().filter(|(_, w)| *w == [0, 0, 1]).map(|(i, _)| i).collect();
    marks.iter().enumerate().map(|(k, &m)| {
        let mut end = marks.get(k + 1).copied().unwrap_or(d.len());
        while end > m + 3 && d[end - 1] == 0 { end -= 1 }
        &d[m + 3..end]
    }).filter(|p| !p.is_empty()).collect()
}

impl Head {
    pub fn ready(&self) -> bool { self.sequence.len() > 3 && !self.picture.is_empty() }
    /// Garde l'en-tête, et rend l'image avec la taille devant chaque morceau, comme le veut le MP4.
    pub fn strip(&mut self, d: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(d.len() + 8);
        for p in pieces(d) {
            match p[0] & 31 {
                7 => self.sequence = p.into(),
                8 => self.picture = p.into(),
                1..=6 => { out.extend((p.len() as u32).to_be_bytes()); out.extend(p) }
                _ => {}
            }
        }
        out
    }
}

fn atom(name: &[u8; 4], body: &[&[u8]]) -> Vec<u8> {
    let n = 8 + body.iter().map(|b| b.len()).sum::<usize>();
    let mut o = Vec::with_capacity(n);
    o.extend((n as u32).to_be_bytes());
    o.extend(name);
    body.iter().for_each(|b| o.extend(*b));
    o
}
fn words(list: impl IntoIterator<Item = u32>) -> Vec<u8> { list.into_iter().flat_map(u32::to_be_bytes).collect() }
const SQUARE: [u32; 9] = [0x10000, 0, 0, 0, 0x10000, 0, 0, 0, 0x4000_0000];

struct Track<'a> { samples: Vec<(&'a [u8], u32)>, keys: Option<Vec<u32>>, scale: u32, entry: Vec<u8>, size: (u32, u32) }

impl Track<'_> {
    fn length(&self) -> u64 { self.samples.iter().map(|s| s.1 as u64).sum() }
    /// Rang de la première image de chaque demi-seconde, et ce moment.
    fn chunks(&self) -> Vec<(std::ops::Range<usize>, f64)> {
        let (mut out, mut from, mut t, mut begun) = (vec![], 0, 0u64, 0u64);
        for (i, s) in self.samples.iter().enumerate() {
            t += s.1 as u64;
            if (t - begun) * 2 >= self.scale as u64 || i + 1 == self.samples.len() {
                out.push((from..i + 1, begun as f64 / self.scale as f64));
                (from, begun) = (i + 1, t);
            }
        }
        out
    }
    fn atom(&self, id: u32, places: &[u32]) -> Vec<u8> {
        let video = self.size.0 > 0;
        let long = |s: u32| (self.length() * s as u64 / self.scale as u64) as u32;
        let sound = if video { 0 } else { 0x0100_0000 };
        let head = atom(b"tkhd", &[&words([3, 0, 0, id, 0, long(1000), 0, 0, 0, sound]), &words(SQUARE), &words([self.size.0 << 16, self.size.1 << 16])]);
        let mut times: Vec<[u32; 2]> = vec![];
        for s in &self.samples {
            match times.last_mut() { Some(l) if l[1] == s.1 => l[0] += 1, _ => times.push([1, s.1]) }
        }
        let mut runs: Vec<[u32; 3]> = vec![];
        for (k, (r, _)) in self.chunks().iter().enumerate() {
            if runs.last().is_none_or(|l| l[1] != r.len() as u32) { runs.push([k as u32 + 1, r.len() as u32, 1]) }
        }
        let mut table = vec![
            atom(b"stsd", &[&words([0, 1]), &self.entry]),
            atom(b"stts", &[&words([0, times.len() as u32]), &words(times.into_iter().flatten())]),
            atom(b"stsc", &[&words([0, runs.len() as u32]), &words(runs.into_iter().flatten())]),
            atom(b"stsz", &[&words([0, 0, self.samples.len() as u32]), &words(self.samples.iter().map(|s| s.0.len() as u32))]),
            atom(b"stco", &[&words([0, places.len() as u32]), &words(places.iter().copied())]),
        ];
        if let Some(k) = &self.keys { table.push(atom(b"stss", &[&words([0, k.len() as u32]), &words(k.iter().copied())])) }
        let info = if video { atom(b"vmhd", &[&words([1, 0, 0])]) } else { atom(b"smhd", &[&words([0, 0])]) };
        let here = atom(b"dinf", &[&atom(b"dref", &[&words([0, 1]), &atom(b"url ", &[&words([1])])])]);
        let minf = atom(b"minf", &[&info, &here, &atom(b"stbl", &[&table.concat()])]);
        let kind: &[u8] = if video { b"vide" } else { b"soun" };
        // 0x55C4 : langue non précisée.
        let mdia = atom(b"mdia", &[&atom(b"mdhd", &[&words([0, 0, 0, self.scale, self.length() as u32, 0x55C4_0000])]), &atom(b"hdlr", &[&words([0, 0]), kind, &words([0, 0, 0]), b"MultiEmuRust\0"]), &minf]);
        atom(b"trak", &[&head, &mdia])
    }
}

pub fn write((w, h): (usize, usize), head: &Head, images: &[&Packet], end: i64, voice: &[Vec<u8>], rate: u32, fps: f64) -> Vec<u8> {
    let tick = |us: i64| us * 9 / 100;
    let start = images.first().map_or(0, |p| p.time);
    let last = images.last().map_or(0, |p| p.time);
    let end = end.max(last + (1e6 / fps) as i64);
    let samples = images.iter().enumerate().map(|(i, p)| {
        let next = images.get(i + 1).map_or(end, |n| n.time);
        (&p.data[..], (tick(next - start) - tick(p.time - start)).max(1) as u32)
    }).collect();
    let s = &head.sequence;
    let sets = atom(b"avcC", &[&[1, s[1], s[2], s[3], 0xFF, 0xE1], &(s.len() as u16).to_be_bytes(), s, &[1], &(head.picture.len() as u16).to_be_bytes(), &head.picture]);
    let place = (((w as u32) << 16) | h as u32).to_be_bytes();
    let avc = atom(b"avc1", &[&words([0, 1, 0, 0, 0, 0]), &place, &words([0x480000, 0x480000, 0, 0x10000]), &[0; 30], &[0, 24, 0xFF, 0xFF], &sets]);
    let keys = images.iter().enumerate().filter(|(_, p)| p.key).map(|(i, _)| i as u32 + 1).collect();
    let mut tracks = vec![Track { samples, keys: Some(keys), scale: 90_000, entry: avc, size: (w as u32, h as u32) }];
    if !voice.is_empty() {
        let index = [96000, 88200, 64000, 48000, 44100, 32000].iter().position(|r| *r == rate).unwrap_or(3) as u8;
        // AAC-LC, deux voix.
        let kind = [2 << 3 | index >> 1, (index & 1) << 7 | 2 << 3];
        let esds = atom(b"esds", &[&[0; 4], &[3, 25, 0, 0, 0, 4, 17, 0x40, 0x15, 0, 0, 0], &words([128_000, 96_000]), &[5, 2], &kind, &[6, 1, 2]]);
        let mp4a = atom(b"mp4a", &[&words([0, 1, 0, 0, 0x0002_0010, 0, rate << 16]), &esds]);
        tracks.push(Track { samples: voice.iter().map(|v| (&v[..], 1024)).collect(), keys: None, scale: rate, entry: mp4a, size: (0, 0) });
    }
    let mut order: Vec<(f64, usize, std::ops::Range<usize>)> = tracks.iter().enumerate().flat_map(|(t, k)| k.chunks().into_iter().map(move |(r, at)| (at, t, r))).collect();
    order.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    let ftyp = atom(b"ftyp", &[b"isom", &words([0x200]), b"isomiso2avc1mp41"]);
    let long = tracks.iter().map(|t| t.length() * 1000 / t.scale as u64).max().unwrap_or(0) as u32;
    let moov = |base: u32| {
        let (mut at, mut places) = (base, vec![vec![]; tracks.len()]);
        for (_, t, r) in &order {
            places[*t].push(at);
            at += tracks[*t].samples[r.clone()].iter().map(|s| s.0.len() as u32).sum::<u32>();
        }
        let mvhd = atom(b"mvhd", &[&words([0, 0, 0, 1000, long, 0x10000, 0x0100_0000, 0, 0]), &words(SQUARE), &[0; 24], &words([tracks.len() as u32 + 1])]);
        let all: Vec<u8> = tracks.iter().enumerate().flat_map(|(i, t)| t.atom(i as u32 + 1, &places[i])).collect();
        atom(b"moov", &[&mvhd, &all])
    };
    // La table vient avant les données : la vidéo démarre sans être entièrement reçue.
    let base = ftyp.len() + moov(0).len() + 8;
    let mut out = [ftyp, moov(base as u32)].concat();
    let body: Vec<u8> = order.iter().flat_map(|(_, t, r)| tracks[*t].samples[r.clone()].iter().flat_map(|s| s.0.iter().copied())).collect();
    out.extend(atom(b"mdat", &[&body]));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_points_at_its_own_data() {
        let mut h = Head::default();
        assert_eq!(h.strip(&[0, 0, 0, 1, 0x67, 66, 0, 30, 9, 0, 0, 0, 1, 0x68, 5, 0, 0, 1, 0x65, 7, 8]), [0, 0, 0, 3, 0x65, 7, 8]);
        assert!(h.ready());
        let p: Vec<Packet> = (0..90).map(|i| Packet { time: 5_000_000 + i * 16_667, key: i % 30 == 0, data: vec![i as u8; 10] }).collect();
        let voice: Vec<Vec<u8>> = (0..70).map(|i| vec![200 + (i % 50) as u8; 7]).collect();
        let d = write((640, 480), &h, &p.iter().collect::<Vec<_>>(), 6_500_000, &voice, 48_000, 60.0);
        let find = |n: &[u8]| d.windows(4).enumerate().filter(|(_, w)| *w == n).map(|(i, _)| i).collect::<Vec<_>>();
        let word = |i: usize| u32::from_be_bytes(d[i..i + 4].try_into().unwrap()) as usize;
        let places = find(b"stco");
        assert_eq!(places.len(), 2);
        // Le premier morceau de chaque piste tombe sur ses propres données.
        assert_eq!((d[word(places[0] + 12)], d[word(places[1] + 12)]), (0, 200));
        // Le deuxième morceau d'images commence une demi-seconde après.
        assert!((29..=31).contains(&d[word(places[0] + 16)]));
        // Les boîtes de premier niveau couvrent tout le fichier.
        let (mut at, mut names) = (0, vec![]);
        while at < d.len() { names.push(&d[at + 4..at + 8]); at += word(at) }
        assert_eq!((at, names), (d.len(), vec![&b"ftyp"[..], b"moov", b"mdat"]));
        // Une seconde et demie.
        assert_eq!(word(find(b"mvhd")[0] + 20), 1500);
    }
}
