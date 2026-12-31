//! Où un disque range un texte : `cherche JEU texte…` dit le fichier et la place dedans.
//! `=FICHIER:SORTIE` à la place d'un texte sort ce fichier du disque, `=tout:SORTIE` le disque entier.

use disc::{Disc, SECTOR};
use emu_core::Source;

fn main() {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let path = std::path::Path::new(&args[0]);
    let mut files: Vec<(String, Box<dyn Source>)> = vec![(path.file_name().unwrap().to_string_lossy().into_owned(), Box::new(std::fs::File::open(path).unwrap()))];
    if path.extension().is_some_and(|e| e == "cue") {
        for n in disc::cited(&std::fs::read_to_string(path).unwrap()) {
            files.push((n.clone(), Box::new(std::fs::File::open(path.with_file_name(&n)).unwrap())));
        }
    }
    let mut d = Disc::open(files).unwrap();
    let mut s = [0; SECTOR];
    let mut sector = |d: &mut Disc, lba: i32| d.read(lba, &mut s).then(|| { let at = if s[15] == 1 { 16 } else { 24 }; s[at..at + 2048].to_vec() });
    let word = |r: &[u8], a: usize| u32::from_le_bytes(r[a..a + 4].try_into().unwrap());
    // Tous les fichiers, dossier par dossier.
    let root = sector(&mut d, 16).unwrap();
    let mut dirs = vec![(String::new(), word(&root, 158) as i32, word(&root, 166) as usize)];
    let mut all = vec![];
    while let Some((name, lba, size)) = dirs.pop() {
        for n in 0..size.div_ceil(2048) as i32 {
            let Some(b) = sector(&mut d, lba + n) else { break };
            let mut at = 0;
            while at < 2048 && b[at] != 0 {
                let r = &b[at..at + b[at] as usize];
                let own = String::from_utf8_lossy(&r[33..33 + r[32] as usize]).split(';').next().unwrap().to_string();
                let (l, z) = (word(r, 2) as i32, word(r, 10) as usize);
                if r[32] > 1 { if r[25] & 2 != 0 { dirs.push((format!("{name}{own}/"), l, z)) } else { all.push((l, z, format!("{name}{own}"))) } }
                at += r.len();
            }
        }
    }
    all.sort();
    let words: Vec<_> = args[1..].iter().filter(|w| !w.starts_with('=')).collect();
    for w in args[1..].iter().filter_map(|w| w.strip_prefix('=')) {
        let (from, to) = w.split_once(':').unwrap();
        if from == "tout" {
            use std::io::Write;
            let mut out = std::io::BufWriter::new(std::fs::File::create(to).unwrap());
            for lba in 0..d.tracks[0].end { out.write_all(&sector(&mut d, lba).unwrap_or_else(|| vec![0; 2048])).unwrap() }
            continue;
        }
        std::fs::write(to, d.file(from).expect("fichier absent")).unwrap();
    }
    if args.len() == 1 { for (l, z, n) in &all { println!("{l:7} {z:9} {n}") } }
    if words.is_empty() { return }
    let mut before: Vec<u8> = vec![];
    let end = d.tracks[0].end;
    for lba in 0..end {
        let b = sector(&mut d, lba).unwrap_or_else(|| vec![0; 2048]);
        let keep = before.len();
        before.extend(&b);
        for w in &words {
            let w = w.as_bytes();
            for i in (0..before.len().saturating_sub(w.len() - 1)).filter(|i| i + w.len() > keep && before[*i..].starts_with(w)) {
                let place = lba as i64 * 2048 + i as i64 - keep as i64;
                let f = all.iter().rev().find(|f| f.0 as i64 * 2048 <= place && place < f.0 as i64 * 2048 + f.1 as i64);
                println!("{} : {} + {:#x}", String::from_utf8_lossy(w), f.map_or("?", |f| &f.2), place - f.map_or(0, |f| f.0 as i64 * 2048));
            }
        }
        before.drain(..before.len().saturating_sub(64));
    }
}
