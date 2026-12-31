//! Le compagnon comprend-il autant un jeu en français qu'en anglais ?
//! `langues paires.tsv [images]` : console, nom, version française, version américaine.
//!
//! Le même robot joue les deux versions ; on écrit ce que le compagnon a su dire de chacune.
//! `BIOS` : dossier des bios. `CODES` : dossier des listes de codes. `FILS` : parties à la fois.

use emu_core::{Core, Frame, Media, Settings};
use std::{collections::{BTreeMap, BTreeSet}, io::Read, sync::{Mutex, atomic::{AtomicUsize, Ordering::Relaxed}}};

#[path = "../robot.rs"]
#[allow(dead_code)]
mod robot;
use robot::Robot;

fn load(sys: &str, path: &str, bios: &str) -> Option<Box<dyn Core>> {
    let system = systems::all().find(|s| s.info.id == sys)?;
    let good = |n: &str| system.info.extensions.contains(&n.rsplit('.').next().unwrap_or("").to_lowercase().as_str());
    let (mut rom, mut name) = (vec![], path.to_string());
    let mut z = zip::ZipArchive::new(std::fs::File::open(path).ok()?).ok()?;
    for i in 0..z.len() {
        let mut f = z.by_index(i).ok()?;
        let n = f.name().ok()?.to_string();
        if good(&n) { f.read_to_end(&mut rom).ok()?; name = n; break }
    }
    let firmware = system.info.firmware.iter().filter_map(|w| {
        std::fs::read_dir(bios).ok()?.flatten().find(|e| w.names.iter().any(|n| e.file_name().to_string_lossy().eq_ignore_ascii_case(n)))
            .and_then(|e| std::fs::read(e.path()).ok()).map(|d| (w.id, d))
    }).collect();
    (system.load)(Media { rom, name, firmware, ..Default::default() }, &Settings::with_defaults(system.info.settings)).ok()
}

fn told(sys: &str, path: &str, bios: &str, frames: usize) -> String {
    let file = path.rsplit('/').next().unwrap_or("").trim_end_matches(".zip");
    let Some(mut core) = load(sys, path, bios) else { return "ILLISIBLE".into() };
    let (mut hints, mut keep, want) = (vec![], false, companion::names(sys, file));
    if let Ok(d) = std::env::var("CODES") {
        for l in std::fs::read_to_string(format!("{d}/{sys}.txt")).unwrap_or_default().lines() {
            if let Some(g) = companion::heading(l) { keep = want.contains(&companion::key(g)) }
            else if keep && let Some((n, c)) = l.split_once('\t') && let Ok(patches) = emu_core::cheat::parse(core.info().id, c) {
                hints.push(companion::Hint { name: n.into(), patches });
            }
        }
    }
    let offers: Vec<_> = companion::offered(&*core, file, &hints).into_iter().map(|o| o.0).collect();
    let mut guide = companion::detect(&*core, file, &hints);
    let (mut f, mut robot) = (Frame::default(), Robot::new(1, 1));
    let mut facts = BTreeMap::<&str, BTreeSet<String>>::new();
    let (mut places, mut most, mut shelves, mut real) = (BTreeSet::new(), [0usize; 6], BTreeSet::new(), 0);
    for n in 0..frames {
        let mut i = robot.next(n, &mut *core, &f);
        guide.drive(&*core, &mut i.pads[0]);
        core.run_frame(&i, &mut f);
        real += robot.playing as usize;
        if n % 4 != 0 { continue }
        guide.update(&*core, &f);
        let s = guide.status();
        for x in &s.facts { let v = facts.entry(x.label).or_default(); if v.len() < 5 { v.insert(x.value.clone()); } }
        if let Some(m) = &s.map { places.insert(m.title.clone()); }
        for x in s.stock.iter() { shelves.insert(x.title); }
        for (m, x) in most.iter_mut().zip([s.team.len(), s.bag.len(), s.stock.iter().map(|x| x.things.len()).sum(), s.zones.iter().map(|z| z.things.len()).sum(), s.dex.len(), s.wild.len()]) { *m = (*m).max(x) }
    }
    // `CHERCHE` : un mot à trouver en mémoire, pour situer la partie d'une autre édition.
    if let Ok(w) = std::env::var("CHERCHE") {
        let m = core.memory(emu_core::Region::Ram);
        // La Nintendo 64 garde ses mots à l'envers.
        let m: Vec<u8> = if sys == "n64" { (0..m.len()).map(|i| m[i ^ 3]).collect() } else { m.to_vec() };
        let at: Vec<_> = m.windows(w.len()).enumerate().filter(|x| x.1 == w.as_bytes()).map(|x| format!("{:X}", x.0)).collect();
        println!("{file} {w} : {at:?} sur {:X}", m.len());
    }
    format!("propose {offers:?}\n     lu {facts:?}\n     équipe {} sac {} objets {} à trouver {} fiches {} sauvages {} rayons {shelves:?} lieux {:?} jeu {real}",
        most[0], most[1], most[2], most[3], most[4], most[5], places.iter().take(6).collect::<Vec<_>>())
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let (bios, text) = (std::env::var("BIOS").unwrap_or_default(), std::fs::read_to_string(&a[0]).unwrap());
    let frames = a.get(1).and_then(|n| n.parse().ok()).unwrap_or(5000);
    let lines: Vec<Vec<&str>> = text.lines().map(|l| l.split('\t').collect::<Vec<_>>()).filter(|l| l.len() == 4).collect();
    let (next, out) = (AtomicUsize::new(0), Mutex::new(BTreeMap::new()));
    std::thread::scope(|s| for _ in 0..std::env::var("FILS").ok().and_then(|n| n.parse().ok()).unwrap_or(8) {
        s.spawn(|| loop {
            let n = next.fetch_add(1, Relaxed);
            let Some(l) = lines.get(n / 2) else { break };
            let r = std::panic::catch_unwind(|| told(l[0], l[2 + n % 2], &bios, frames)).unwrap_or_else(|_| "PLANTAGE".into());
            out.lock().unwrap().insert(n, format!("{}{} {r}", if n % 2 == 0 { format!("== {} {}\n", l[0], l[1]) } else { String::new() }, ["FR", "US"][n % 2]));
        });
    });
    out.into_inner().unwrap().values().for_each(|l| println!("{l}"));
}
