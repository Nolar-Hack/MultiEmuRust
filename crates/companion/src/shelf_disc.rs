//! Les noms que les jeux de rôle de la PlayStation gardent dans des fichiers du disque,
//! donc dans la langue du disque.

use crate::rpg::OWN;
use std::io::Read;

pub type File<'a> = &'a dyn Fn(&str) -> Option<Vec<u8>>;

/// Le numéro imprimé sur le disque, comme `SCUS_941.63` : il dit le jeu et son édition.
pub fn serial(file: File) -> Vec<u8> {
    let Some(t) = file("SYSTEM.CNF") else { return vec![] };
    let t = String::from_utf8_lossy(&t).to_uppercase();
    let line = t.lines().find(|l| l.trim_start().starts_with("BOOT")).unwrap_or("");
    line.rsplit(['\\', ':', '/', '=']).next().unwrap_or("").split(';').next().unwrap_or("").trim().into()
}

fn two(b: &[u8], a: usize) -> Option<usize> {
    Some(u16::from_le_bytes(b.get(a..a + 2)?.try_into().ok()?) as usize)
}

/// Lettres de Final Fantasy VII : celles de l'ASCII décalées de 32, puis les accents des vieux Mac.
fn seven(b: &[u8], at: usize) -> String {
    const ACCENTS: &str = "ÄÅÇÉÑÖÜáàâäãåçéèêëíìîïñóòôöõúùûü♥°¢£ß";
    let (mut raw, mut i) = (vec![], at);
    while let Some(&c) = b.get(i).filter(|c| **c != 0xFF && raw.len() < 200) {
        if c == 0xF9 {
            // Un morceau déjà écrit plus haut : longueur et recul dans le même octet.
            let v = b.get(i + 1).copied().unwrap_or(0) as usize;
            let from = i.saturating_sub(1 + (v & 0x3F));
            raw.extend(b.iter().skip(from).take((v >> 6) * 2 + 4).take_while(|c| **c != 0xFF));
            i += 2;
        } else {
            // Les codes de couleur portent un second octet.
            if c < 0xE0 { raw.push(c) }
            i += if c >= 0xF8 { 2 } else { 1 };
        }
    }
    raw.iter().filter_map(|c| match c { 0..=0x5F => Some((c + 32) as char), 0x60.. => ACCENTS.chars().nth(*c as usize - 0x60), _ => None }).collect::<String>().trim().into()
}

/// Final Fantasy VII : objets, armes, protections et accessoires à la suite, puis les matérias.
pub fn ff7(file: File) -> [Vec<String>; 2] {
    let data = file("INIT/KERNEL.BIN").unwrap_or_default();
    let (mut parts, mut at) = (vec![], 0);
    while let (Some(n), Some(size)) = (two(&data, at), two(&data, at + 2)) {
        let mut out = vec![];
        let Some(part) = data.get(at + 6..at + 6 + n) else { break };
        if n == 0 || flate2::read::GzDecoder::new(part).take(size as u64 + 4096).read_to_end(&mut out).is_err() { break }
        parts.push(out);
        at += 6 + n;
    }
    let list = |first: usize| {
        let mut all = vec![String::new(); OWN];
        for (k, (base, n)) in [(0, 128), (128, 128), (256, 32), (288, 32), (320, 96)].into_iter().enumerate() {
            let Some(p) = parts.get(first + k) else { continue };
            for i in 0..n { if let Some(at) = two(p, i * 2).filter(|a| *a < p.len()) { all[base + i] = seven(p, at) } }
        }
        all
    };
    [list(19), list(11)]
}
