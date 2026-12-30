//! Empreinte de chaque jeu : `empreinte jeux.tsv [images]`, une ligne « console jeu empreintes ».
//!
//! Image, son et mémoire de toute une partie, tapée toujours pareil. Deux versions d'un cœur
//! qui donnent la même empreinte se comportent exactement pareil. `BIOS` : dossier des bios.

use emu_core::{Button, Frame, Input, Media, Region, Settings};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::Read;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

fn game(line: &str, frames: usize, bios: &str) -> Option<String> {
    let c: Vec<&str> = line.split('\t').collect();
    let system = systems::all().find(|s| s.info.id == c[0])?;
    let mut z = zip::ZipArchive::new(std::fs::File::open(c[2]).ok()?).ok()?;
    let (mut rom, mut name) = (vec![], String::new());
    for i in 0..z.len() {
        let mut f = z.by_index(i).ok()?;
        let n = f.name().ok()?.to_string();
        if system.info.extensions.contains(&n.rsplit('.').next()?.to_lowercase().as_str()) { f.read_to_end(&mut rom).ok()?; name = n; break }
    }
    let firmware = system.info.firmware.iter().filter_map(|w| {
        std::fs::read_dir(bios).ok()?.flatten().find(|e| w.names.iter().any(|n| e.file_name().to_string_lossy().eq_ignore_ascii_case(n)))
            .and_then(|e| std::fs::read(e.path()).ok()).map(|d| (w.id, d))
    }).collect();
    let mut core = (system.load)(Media { rom, name, firmware, ..Default::default() }, &Settings::with_defaults(system.info.settings)).ok()?;
    let mut f = Frame::default();
    let (mut h, mut out) = (DefaultHasher::new(), String::new());
    for n in 0..frames {
        let mut i = Input::default();
        let mut set = |b, on| if on { i.pads[0].set(b, true) };
        set(Button::Start, n % 97 < 4);
        set(Button::A, n % 61 < 9);
        set(Button::B, n % 71 < 5 && n > 600);
        set([Button::Right, Button::Down, Button::Right, Button::Up, Button::Left][n / 83 % 5], n > 300 && n % 83 < 70);
        // Un état gardé puis repris ne doit rien changer.
        if n % 400 == 399 { let s = core.save_state(); if std::env::var_os("SANS_ETAT").is_none() { s.hash(&mut h) } core.load_state(&s).ok()? }
        core.run_frame(&i, &mut f);
        f.pixels.iter().for_each(|p| p.hash(&mut h));
        f.audio.iter().for_each(|a| a.map(f32::to_bits).hash(&mut h));
        core.memory(Region::Ram).hash(&mut h);
        if n % 300 == 299 { out += &format!(" {:08x}", h.finish() as u32) }
    }
    Some(format!("{}\t{}\t{out}", c[0], c[1]))
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let (frames, bios) = (a.get(1).map_or(1500, |n| n.parse().unwrap()), std::env::var("BIOS").unwrap_or_default());
    let text = std::fs::read_to_string(&a[0]).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    let next = AtomicUsize::new(0);
    std::thread::scope(|s| for _ in 0..std::env::var("FILS").ok().and_then(|n| n.parse().ok()).unwrap_or(10) {
        s.spawn(|| while let Some(l) = lines.get(next.fetch_add(1, Relaxed)) {
            let r = std::panic::catch_unwind(|| game(l, frames, &bios)).ok().flatten();
            println!("{}", r.unwrap_or_else(|| format!("{l}\tECHEC")));
        });
    });
}
