//! Jeux presque identiques sous des noms différents : `jumeaux jeux.tsv SORTIE.tsv [part]`
//!
//! Autre pays, autre titre, jeu modifié : ils rangent souvent leurs valeurs au même endroit.
//! Chaque jeu est réduit à quelques milliers d'extraits pris au hasard, toujours les mêmes ;
//! on compte ceux que deux jeux partagent. `jeux.tsv` : console, nom, chemin.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::io::{Read, Write};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

const KEPT: usize = 3000;
const LONG: usize = 24;

fn rom(sys: &str, path: &str) -> Option<Vec<u8>> {
    let path = path.replacen("D:/", "/mnt/d/", 1);
    let good = |n: &str| systems::all().any(|s| s.info.extensions.contains(&n.rsplit('.').next().unwrap_or("").to_lowercase().as_str()));
    let mut out = vec![];
    if path.ends_with(".zip") {
        let mut z = zip::ZipArchive::new(std::fs::File::open(&path).ok()?).ok()?;
        for i in 0..z.len() {
            let mut f = z.by_index(i).ok()?;
            if good(f.name().ok()?.as_ref()) { f.read_to_end(&mut out).ok()?; break }
        }
    } else {
        out = std::fs::read(&path).ok()?;
    }
    // Sans l'image de la NES, qui se partage sans que le programme soit le même.
    if sys == "nes" && out.len() > 16 && out.starts_with(b"NES\x1A") {
        let end = 16 + out[4] as usize * 0x4000;
        if out[4] > 0 && end < out.len() { out.truncate(end) }
    }
    (!out.is_empty()).then_some(out)
}

/// Les plus petites empreintes des suites de 24 octets, où qu'elles soient dans le jeu.
fn sketch(d: &[u8]) -> Vec<u64> {
    const M: u64 = 0x0000_0100_0000_01B3;
    let out = (0..LONG).fold(1u64, |a, _| a.wrapping_mul(M));
    let (mut h, mut kept, mut same) = (0u64, BTreeSet::new(), 0);
    for i in 0..d.len() {
        h = h.wrapping_mul(M).wrapping_add(d[i] as u64 + 1);
        if i >= LONG { h = h.wrapping_sub(out.wrapping_mul(d[i - LONG] as u64 + 1)) }
        // Le remplissage ne dit rien.
        same = if i > 0 && d[i] == d[i - 1] { same + 1 } else { 0 };
        if i + 1 < LONG || same > 8 { continue }
        let x = (h ^ h >> 29).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        let x = x ^ x >> 32;
        if kept.len() < KEPT || kept.last().is_some_and(|l| x < *l) {
            kept.insert(x);
            if kept.len() > KEPT { kept.pop_last(); }
        }
    }
    kept.into_iter().collect()
}

/// Part d'extraits communs, comme dans l'ensemble des deux jeux.
fn alike(a: &[u64], b: &[u64]) -> f32 {
    let has: HashSet<u64> = b.iter().copied().collect();
    // Au-delà du plus petit des deux derniers, on ne sait plus.
    let top = (*a.last().unwrap_or(&0)).min(*b.last().unwrap_or(&0));
    let both = a.iter().filter(|x| **x <= top && has.contains(x)).count();
    let all = a.iter().filter(|x| **x <= top).count() + b.iter().filter(|x| **x <= top).count() - both;
    both as f32 / all.max(1) as f32
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let least: f32 = a.get(2).and_then(|p| p.parse().ok()).unwrap_or(0.3);
    let text = std::fs::read_to_string(&a[0]).unwrap();
    let games: Vec<Vec<&str>> = text.lines().map(|l| l.split('\t').collect()).collect();
    let (next, all) = (AtomicUsize::new(0), Mutex::new(vec![vec![]; games.len()]));
    std::thread::scope(|s| for _ in 0..std::env::var("FILS").ok().and_then(|n| n.parse().ok()).unwrap_or(8) {
        s.spawn(|| loop {
            let i = next.fetch_add(1, Relaxed);
            let Some(g) = games.get(i) else { break };
            let k = rom(g[0], g[2]).map(|d| sketch(&d)).unwrap_or_default();
            all.lock().unwrap()[i] = k;
        });
    });
    let all = all.into_inner().unwrap();
    let mut out = std::fs::File::create(&a[1]).unwrap();
    for sys in games.iter().map(|g| g[0]).collect::<BTreeSet<_>>() {
        let mut by: HashMap<u64, Vec<usize>> = HashMap::new();
        for (i, k) in all.iter().enumerate().filter(|(i, _)| games[*i][0] == sys) {
            k.iter().for_each(|x| by.entry(*x).or_default().push(i));
        }
        let mut pairs: HashMap<(usize, usize), u32> = HashMap::new();
        // Un extrait présent partout vient d'une bibliothèque commune.
        for l in by.values().filter(|l| l.len() < 120) {
            for (n, i) in l.iter().enumerate() { l[n + 1..].iter().for_each(|j| *pairs.entry((*i, *j)).or_default() += 1) }
        }
        let mut found: Vec<_> = pairs.into_iter().filter(|p| p.1 >= 100).map(|((i, j), _)| (alike(&all[i], &all[j]), i, j)).filter(|p| p.0 >= least).collect();
        found.sort_by(|a, b| b.0.total_cmp(&a.0));
        for (k, i, j) in found { writeln!(out, "{sys}\t{k:.2}\t{}\t{}", games[i][1], games[j][1]).unwrap() }
    }
}
