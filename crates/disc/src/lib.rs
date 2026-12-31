//! Images de disques : `.chd`, `.cue` avec ses `.bin`, `.bin`, `.img` ou `.iso` seuls.
//! Tout se lit secteur par secteur, au numéro que la console emploie.

mod chd;
mod flac;
mod lzma;

use emu_core::Source;

pub const SECTOR: usize = 2352;
pub type Sector = [u8; SECTOR];

#[derive(Clone, Debug, PartialEq)]
pub struct Track {
    /// Numéros de secteur : début du blanc qui précède, début, et fin.
    pub gap: i32,
    pub start: i32,
    pub end: i32,
    pub data: bool,
    /// Premier secteur présent dans le fichier, et sa place.
    from: i32,
    file: usize,
    at: u64,
    size: usize,
}

enum Store { Files(Vec<Box<dyn Source>>), Chd(chd::Chd) }

pub struct Disc {
    pub tracks: Vec<Track>,
    store: Store,
}

impl Disc {
    /// `files` : le fichier choisi, puis ceux qu'il cite.
    pub fn open(files: Vec<(String, Box<dyn Source>)>) -> Result<Self, String> {
        let names: Vec<_> = files.iter().map(|f| f.0.to_lowercase()).collect();
        let mut files: Vec<_> = files.into_iter().map(|f| f.1).collect();
        let first = files.first_mut().ok_or("aucun fichier")?;
        let mut head = [0; 16];
        first.read_at(0, &mut head);
        if &head[..8] == b"MComprHD" {
            let mut chd = chd::Chd::open(files.swap_remove(0))?;
            let tracks = chd.tracks()?;
            return Ok(Self { tracks, store: Store::Chd(chd) });
        }
        let tracks = if names[0].ends_with(".cue") {
            let mut text = vec![0; first.size().min(1 << 16) as usize];
            first.read_at(0, &mut text);
            cue(&String::from_utf8_lossy(&text), &names, &mut files)?
        } else {
            // Un fichier seul : tout est une piste de données.
            let size = if &head[..4] == b"\0\xFF\xFF\xFF" { SECTOR } else { 2048 };
            let n = (first.size() / size as u64) as i32;
            if n < 20 { return Err("ce fichier n'est pas une image de disque".into()) }
            vec![Track { gap: 0, start: 0, end: n, data: true, from: 0, file: 0, at: 0, size }]
        };
        Ok(Self { tracks, store: Store::Files(files) })
    }

    pub fn end(&self) -> i32 {
        self.tracks.last().map_or(0, |t| t.end)
    }
    pub fn track(&self, lba: i32) -> Option<usize> {
        self.tracks.iter().position(|t| lba < t.end)
    }

    /// Un secteur entier. Un blanc entre deux pistes donne du silence.
    pub fn read(&mut self, lba: i32, out: &mut Sector) -> bool {
        out.fill(0);
        let Some(t) = self.track(lba).map(|i| &self.tracks[i]) else { return false };
        if lba < t.from { return true }
        let n = (lba - t.from) as u64;
        match &mut self.store {
            Store::Chd(c) => {
                let ok = c.read(t.at + n, out);
                // Ce format range le son dans l'autre ordre.
                if !t.data { out.as_chunks_mut::<2>().0.iter_mut().for_each(|b| b.swap(0, 1)) }
                ok
            }
            Store::Files(f) if t.size == SECTOR => f[t.file].read_at(t.at + n * SECTOR as u64, out),
            Store::Files(f) => {
                // L'enveloppe du secteur manque : on la refait.
                let msf = msf(lba);
                out[1..11].fill(0xFF);
                out[12..15].copy_from_slice(&msf);
                (out[15], out[18], out[22]) = (2, 8, 8);
                f[t.file].read_at(t.at + n * 2048, &mut out[24..2072])
            }
        }
    }
}

impl Disc {
    /// Un morceau de fichier : début et taille.
    fn bytes(&mut self, lba: i32, size: usize) -> Option<Vec<u8>> {
        let (mut out, mut s) = (Vec::with_capacity(size), [0; SECTOR]);
        for n in 0..size.div_ceil(2048) as i32 {
            if !self.read(lba + n, &mut s) { return None }
            // Un secteur porte ses données après 16 ou 24 octets d'enveloppe, selon sa sorte.
            let at = if s[15] == 1 { 16 } else { 24 };
            out.extend_from_slice(&s[at..at + 2048]);
        }
        out.truncate(size);
        Some(out)
    }
    /// Un fichier du disque, dossiers séparés par `/`. Rien s'il manque ou dépasse seize mégaoctets.
    /// Certains jeux n'ont qu'un immense fichier, ou aucun : `NOM@secteur+taille` en lit un morceau, `@secteur+taille` compte depuis le début du disque.
    pub fn file(&mut self, path: &str) -> Option<Vec<u8>> {
        let (path, piece) = match path.split_once('@') {
            Some((p, w)) => {
                let (from, size) = w.split_once('+')?;
                (p, Some((from.parse::<i32>().ok()?, size.parse::<usize>().ok().filter(|s| *s <= 16 << 20)?)))
            }
            None => (path, None),
        };
        if let (true, Some((from, size))) = (path.is_empty(), piece) { return self.bytes(from, size) }
        let place = |r: &[u8]| Some((u32::from_le_bytes(r.get(2..6)?.try_into().ok()?) as i32, u32::from_le_bytes(r.get(10..14)?.try_into().ok()?) as usize));
        let (mut lba, mut size) = place(self.bytes(16, 2048)?.get(156..190)?)?;
        for part in path.split('/') {
            let dir = self.bytes(lba, size.min(1 << 18))?;
            let mut at = 0;
            (lba, size) = loop {
                let n = *dir.get(at)? as usize;
                // Une fiche ne passe jamais d'un secteur à l'autre.
                if n == 0 { at = (at / 2048 + 1) * 2048; continue }
                let r = dir.get(at..at + n)?;
                let name = r.get(33..33 + *r.get(32)? as usize)?;
                if name.split(|b| *b == b';').next()?.eq_ignore_ascii_case(part.as_bytes()) { break place(r)? }
                at += n;
            };
        }
        if let Some((from, size)) = piece { return self.bytes(lba + from, size) }
        if size > 16 << 20 { return None }
        self.bytes(lba, size)
    }
}

pub fn bcd(v: i32) -> u8 {
    (v / 10 * 16 + v % 10) as u8
}
/// Minute, seconde, image, en décimal codé, telles qu'écrites sur le disque.
pub fn msf(lba: i32) -> [u8; 3] {
    let n = lba + 150;
    [bcd(n / 4500), bcd(n / 75 % 60), bcd(n % 75)]
}

/// Noms des fichiers qu'une feuille `.cue` cite.
pub fn cited(text: &str) -> Vec<String> {
    text.lines().filter_map(|l| {
        let l = l.trim();
        let rest = l.get(..5).filter(|k| k.eq_ignore_ascii_case("FILE ")).map(|_| l[5..].trim())?;
        Some(match rest.strip_prefix('"') { Some(r) => r.split('"').next()?.into(), None => rest.rsplit_once(' ').map_or(rest, |r| r.0).into() })
    }).collect()
}

fn cue(text: &str, names: &[String], files: &mut [Box<dyn Source>]) -> Result<Vec<Track>, String> {
    let base = |n: &str| n.rsplit(['/', '\\']).next().unwrap_or(n).to_lowercase();
    let mut cited = cited(text).into_iter();
    let mut out: Vec<Track> = vec![];
    // Début du fichier en cours sur le disque, et blancs qui n'y figurent pas.
    let (mut file, mut origin, mut extra) = (0, 0, 0);
    let mut index0 = None;
    let sectors = |files: &mut [Box<dyn Source>], i: usize, size: usize| (files[i].size() / size as u64) as i32;
    for l in text.lines() {
        let w: Vec<_> = l.split_whitespace().collect();
        let time = |s: &str| { let v: Vec<i32> = s.split(':').filter_map(|n| n.parse().ok()).collect(); (v.len() == 3).then(|| (v[0] * 60 + v[1]) * 75 + v[2]) };
        match w.first().map(|k| k.to_uppercase()).as_deref() {
            Some("FILE") => {
                if let Some(t) = out.last() { origin += sectors(files, file, t.size) + extra; extra = 0 }
                let name = cited.next().unwrap_or_default();
                file = names.iter().position(|n| base(n) == base(&name)).ok_or(format!("il manque le fichier « {} » à côté", base(&name)))?;
            }
            Some("TRACK") if w.len() > 2 => {
                let size = match w[2].to_uppercase().as_str() { "MODE1/2048" => 2048, "AUDIO" | "MODE1/2352" | "MODE2/2352" => SECTOR, k => return Err(format!("piste d'un genre inconnu : {k}")) };
                index0 = None;
                out.push(Track { gap: 0, start: -1, end: 0, data: !w[2].eq_ignore_ascii_case("AUDIO"), from: 0, file, at: 0, size });
            }
            Some("PREGAP") if w.len() > 1 => extra += time(w[1]).unwrap_or(0),
            Some("INDEX") if w.len() > 2 => {
                let (Some(t), Some(at)) = (out.last_mut(), time(w[2])) else { continue };
                match w[1].parse() {
                    Ok(0) => index0 = Some(at),
                    Ok(1) => {
                        let first = index0.unwrap_or(at);
                        (t.start, t.from) = (origin + extra + at, origin + extra + first);
                        t.gap = t.from;
                        t.at = first as u64 * t.size as u64;
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
    out.retain(|t| t.start >= 0);
    let n = out.len();
    let last = out.last().ok_or("cette feuille ne décrit aucune piste")?;
    let total = origin + extra + sectors(files, last.file, last.size);
    for i in 0..n { out[i].end = out.get(i + 1).map_or(total, |t| t.gap) }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sheet_with_two_files() {
        let text = "FILE \"Jeu (Piste 1).bin\" BINARY\n  TRACK 01 MODE2/2352\n    INDEX 01 00:00:00\nFILE \"Jeu (Piste 2).bin\" BINARY\n  TRACK 02 AUDIO\n    INDEX 00 00:00:00\n    INDEX 01 00:02:00\n";
        let mut son = vec![0u8; SECTOR * 200];
        son[SECTOR * 150] = 9;
        let files: Vec<(String, Box<dyn Source>)> = vec![
            ("Jeu.cue".into(), Box::new(text.as_bytes().to_vec())),
            ("Jeu (Piste 1).bin".into(), Box::new(vec![1u8; SECTOR * 100])),
            ("Jeu (Piste 2).bin".into(), Box::new(son)),
        ];
        let mut d = Disc::open(files).unwrap();
        assert_eq!((d.tracks[1].gap, d.tracks[1].start, d.end()), (100, 250, 300));
        let mut s = [0; SECTOR];
        assert!(d.read(99, &mut s) && s[0] == 1);
        assert!(d.read(250, &mut s) && s[0] == 9);
        assert!(!d.read(300, &mut s));
    }

    #[test]
    fn times_are_written_in_decimal() {
        assert_eq!(msf(0), [0, 2, 0]);
        assert_eq!(msf(4500 * 12 + 75 * 34 + 56 - 150), [0x12, 0x34, 0x56]);
    }
}
