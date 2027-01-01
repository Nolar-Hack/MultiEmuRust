//! Ce que le compagnon reconnaît de chaque jeu : `etat jeux.tsv CODES SORTIE.tsv [filtre]`
//!
//! Un robot joue un moment, et l'on garde le plus qui ait été montré.
//! `jeux.tsv` : console, nom, chemin. `BIOS` : dossier des bios. `FILS` : jeux à la fois. `IMAGES` : durée jouée.

use emu_core::Frame;
use std::collections::BTreeSet;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

#[path = "../robot.rs"]
#[allow(dead_code)]
mod robot;
use robot::Robot;
#[path = "../jeux.rs"]
mod jeux;

/// Colonnes : console, jeu, onglets promis, relevés vus, équipe, rayons et objets du sac,
/// lieux et coffres, bestiaire, fiches avec point faible ou butin, ennemis vus, taille de la carte, autres lieux, images jouées.
fn game(line: &str, codes: &str, bios: &str) -> String {
    let c: Vec<&str> = line.split('\t').collect();
    let (sys, name) = (c[0], c[1]);
    let Some(mut core) = jeux::load(sys, c[2], bios) else { return format!("{sys}\t{name}\tILLISIBLE\n") };
    let hints = jeux::hints(codes, sys, name);
    let tabs = companion::offered(&*core, name, &hints).iter().map(|t| t.0).collect::<Vec<_>>().join(",");
    let mut guide = companion::detect(&*core, name, &hints);
    let (mut f, mut robot) = (Frame::default(), Robot::new(1, 1));
    let (mut facts, mut most, mut map, mut played) = (BTreeSet::new(), [0usize; 9], 0, 0);
    let long = std::env::var("IMAGES").ok().and_then(|n| n.parse().ok()).unwrap_or(7200);
    for at in 0..long {
        let i = robot.next(at, &mut *core, &f);
        core.run_frame(&i, &mut f);
        played += robot.playing as u32;
        if at % 4 != 0 { continue }
        guide.update(&*core, &f);
        if at % 32 != 0 { continue }
        let s = guide.status();
        facts.extend(s.facts.iter().map(|f| f.label));
        let things = |l: &[companion::Shelf]| l.iter().map(|s| s.things.len()).sum();
        let now = [s.team.len(), s.stock.len(), things(&s.stock), s.zones.len(), s.zones.iter().map(|z| z.things.len()).sum(), s.beasts.len(),
            s.beasts.iter().filter(|b| !b.weak.is_empty() || !b.drop.is_empty()).count(), s.foes.len(), s.world.is_some() as usize];
        most.iter_mut().zip(now).for_each(|(m, n)| *m = (*m).max(n));
        map = map.max(s.map.as_ref().map_or(0, |m| m.image.width * m.image.height / 1000));
    }
    let facts = facts.into_iter().collect::<Vec<_>>().join(",");
    format!("{sys}\t{name}\t{tabs}\t{facts}\t{}\t{map}\t{played}\n", most.map(|n| n.to_string()).join("\t"))
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let bios = std::env::var("BIOS").unwrap_or_default();
    let text = std::fs::read_to_string(&a[0]).unwrap();
    let lines: Vec<&str> = text.lines().filter(|l| a.get(3).is_none_or(|f| l.contains(f.as_str()))).collect();
    let (next, out) = (AtomicUsize::new(0), Mutex::new(std::fs::File::create(&a[2]).unwrap()));
    std::thread::scope(|s| for _ in 0..std::env::var("FILS").ok().and_then(|n| n.parse().ok()).unwrap_or(9) {
        s.spawn(|| while let Some(l) = lines.get(next.fetch_add(1, Relaxed)) {
            let r = std::panic::catch_unwind(|| game(l, &a[1], &bios)).unwrap_or_else(|_| format!("{l}\tPLANTAGE\n"));
            std::io::Write::write_all(&mut *out.lock().unwrap(), r.as_bytes()).unwrap();
        });
    });
}
