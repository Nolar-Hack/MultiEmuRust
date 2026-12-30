//! Contrôle des valeurs que le compagnon devine : `preuve jeux.tsv CODES SORTIE.tsv [filtre]`
//!
//! Joue tout seul, puis, à plusieurs moments, impose deux valeurs différentes au même
//! endroit : si l'image change, c'est bien ce que le jeu affiche.
//! `jeux.tsv` : console, nom, chemin. `CODES` : dossier des listes décompressées.
//! `BIOS` : dossier des bios. `VUES` : dossier où garder images et mémoires au lieu d'essayer.
//! `CARTES` : dossier où garder la carte assemblée de chaque jeu.

use emu_core::cheat::{Patch, parse};
use emu_core::{Core, Frame, Input, Media, Settings};
use std::fmt::Write;
use std::io::Read;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

#[path = "../robot.rs"]
#[allow(dead_code)]
mod robot;
use robot::Robot;

fn load(sys: &str, path: &str, bios: &str) -> Option<Box<dyn Core>> {
    let path = path.replacen("D:/", "/mnt/d/", 1);
    let system = systems::all().find(|s| s.info.id == sys)?;
    let good = |n: &str| system.info.extensions.contains(&n.rsplit('.').next().unwrap_or("").to_lowercase().as_str());
    let (mut rom, mut name) = (vec![], path.clone());
    if path.ends_with(".zip") {
        let mut z = zip::ZipArchive::new(std::fs::File::open(&path).ok()?).ok()?;
        for i in 0..z.len() {
            let mut f = z.by_index(i).ok()?;
            let n = f.name().ok()?.to_string();
            if good(&n) { f.read_to_end(&mut rom).ok()?; name = n; break }
        }
    } else {
        rom = std::fs::read(&path).ok()?;
    }
    let firmware = system.info.firmware.iter().filter_map(|w| {
        std::fs::read_dir(bios).ok()?.flatten().find(|e| w.names.iter().any(|n| e.file_name().to_string_lossy().eq_ignore_ascii_case(n)))
            .and_then(|e| std::fs::read(e.path()).ok()).map(|d| (w.id, d))
    }).collect();
    (system.load)(Media { rom, name, firmware, ..Default::default() }, &Settings::with_defaults(system.info.settings)).ok()
}

fn hints(codes: &str, sys: &str, name: &str) -> Vec<companion::Hint> {
    let want = companion::names(sys, name);
    let files: Vec<&str> = match sys { "gb" => vec!["gb", "gbc"], "gbc" => vec!["gbc", "gb"], s => vec![s] };
    let mut lists: Vec<Vec<companion::Hint>> = vec![];
    for f in files {
        let text = std::fs::read_to_string(format!("{codes}/{f}.txt")).unwrap_or_default();
        let mut keep = false;
        for l in text.lines() {
            if let Some(g) = companion::heading(l) {
                keep = want.contains(&companion::key(g));
                if keep { lists.push(vec![]) }
            } else if keep && let Some((n, c)) = l.split_once('\t') && let Ok(patches) = parse(sys, c) {
                lists.last_mut().unwrap().push(companion::Hint { name: n.into(), patches });
            }
        }
    }
    lists.sort_by_key(|l| std::cmp::Reverse(l.len()));
    lists.into_iter().flatten().collect()
}

/// Part de l'image qui diffère, et cadre de ce qui diffère.
fn differs(a: &Frame, b: &Frame) -> Option<(f32, [usize; 4])> {
    if a.width != b.width || a.pixels.len() != b.pixels.len() { return None }
    let (mut n, mut r) = (0, [usize::MAX, usize::MAX, 0, 0]);
    for (i, (x, y)) in a.pixels.iter().zip(&b.pixels).enumerate() {
        if x != y {
            let (x, y) = (i % a.width, i / a.width);
            n += 1;
            r = [r[0].min(x), r[1].min(y), r[2].max(x), r[3].max(y)];
        }
    }
    (n > 0).then(|| (n as f32 / a.pixels.len() as f32, r))
}

/// Joue, puis garde côte à côte la dernière image, la carte du compagnon et ses autres lieux.
fn chart(sys: &str, name: &str, core: &mut dyn Core, dir: &str) -> String {
    let mut guide = companion::detect(core, "", &[]);
    let mut f = Frame::default();
    let mut robot = Robot::new(1, 1);
    for n in 0..7000 {
        let i = robot.next(n, core, &f);
        core.run_frame(&i, &mut f);
        if n % 4 == 0 { guide.update(core, &f) }
    }
    let mut out = image::RgbImage::from_pixel(800, 270, image::Rgb([40, 0, 60]));
    let mut put = |w: usize, h: usize, at: &dyn Fn(usize) -> [u8; 4], x0: u32, mw: u32, mh: u32| if w > 0 && h > 0 {
        let s = (mw as f32 / w as f32).min(mh as f32 / h as f32).min(2.0);
        for y in 0..((h as f32 * s) as u32).min(mh) { for x in 0..((w as f32 * s) as u32).min(mw) {
            let c = at(((y as f32 / s) as usize).min(h - 1) * w + ((x as f32 / s) as usize).min(w - 1));
            if c[3] > 0 { out.put_pixel(x0 + x, y, image::Rgb([c[0], c[1], c[2]])) }
        } }
    };
    put(f.width, f.height, &|i| f.pixels[i], 0, 240, 260);
    let map = guide.status().map.clone();
    if let Some(m) = &map { put(m.image.width, m.image.height, &|i| m.image.rgba[i * 4..i * 4 + 4].try_into().unwrap(), 244, 380, 266) }
    let places = guide.places();
    let mut big: Vec<_> = places.iter().filter(|p| Some(p.0) != map.as_ref().map(|m| m.place)).collect();
    big.sort_by_key(|p| std::cmp::Reverse(p.1.width * p.1.height));
    for (i, p) in big.iter().take(1).enumerate() { put(p.1.width, p.1.height, &|k| p.1.rgba[k * 4..k * 4 + 4].try_into().unwrap(), 630 + i as u32 * 84, 168, 266) }
    let file: String = name.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
    out.save(format!("{dir}/{sys}-{file}.png")).unwrap();
    format!("{sys}\t{name}\t{}\t{}\n", map.map_or(String::new(), |m| format!("{}x{}", m.image.width * m.step as usize, m.image.height * m.step as usize)), places.len())
}

fn game(line: &str, codes: &str, bios: &str) -> String {
    let c: Vec<&str> = line.split('\t').collect();
    let (sys, name) = (c[0], c[1]);
    let Some(mut core) = load(sys, c[2], bios) else { return format!("{sys}\t{name}\tILLISIBLE\n") };
    if let Ok(d) = std::env::var("CARTES") {
        return chart(sys, name, &mut *core, &d);
    }
    let (mut known, mut list) = companion::sources(&*core, name, &hints(codes, sys, name));
    // `DONNE` : essaie ces valeurs-là à la place. Console, jeu, intitulé, adresse, forme.
    if let Ok(d) = std::env::var("DONNE") {
        known = false;
        list = std::fs::read_to_string(d).unwrap().leak().lines().filter_map(|l| {
            let c: Vec<&str> = l.split('\t').collect();
            (c[0] == sys && c[1] == name).then(|| Some((c[2], u32::from_str_radix(c[3], 16).ok()?, c[4].into()))).flatten()
        }).collect();
    }
    let mut out = String::new();
    let views = std::env::var("VUES").ok();
    if list.is_empty() && views.is_none() {
        return format!("{sys}\t{name}\tRIEN\n");
    }
    let mut f = Frame::default();
    // Preuves, essais, plus petite et plus grande part changée, cadre.
    let mut seen = vec![(0, 0, 9f32, 0f32, [0; 4]); list.len()];
    let mut at = 0;
    let mut robot = Robot::new(1, 1);
    // Tout ce que chaque valeur a contenu en jouant, avec ses deux voisines : de quoi savoir comment elle s'écrit.
    let mut held = vec![(std::collections::BTreeSet::new(), 0u8, 0u8, 0u32, 0u8, 0u32, 0u32); list.len()];
    let mut played = 0;
    // `LISTE` : dit seulement où sont les valeurs, sans jouer. `JOUE` : joue sans rien imposer, bien plus vite.
    let watch = std::env::var("JOUE").is_ok();
    let stops: &[usize] = if std::env::var("LISTE").is_ok() { &[] } else if watch { &[6300] } else { &[1500, 2700, 3900, 5100, 6300, 7500] };
    for &stop in stops {
        while at < stop {
            let i = robot.next(at, &mut *core, &f);
            core.run_frame(&i, &mut f);
            at += 1;
            if robot.playing {
                played += 1;
                for (x, h) in list.iter().zip(&mut held) {
                    let [low, v, high] = [-1i32, 0, 1].map(|d| companion::peek(&*core, x.1.wrapping_add_signed(d)).unwrap_or(0));
                    h.3 += (v != h.4) as u32;
                    // Images à zéro, et remontées : un compte à rebours est presque toujours à zéro.
                    h.5 += (v == 0) as u32;
                    h.6 += (v > h.4) as u32;
                    h.4 = v;
                    h.0.insert(v);
                    (h.1, h.2) = (h.1.max(low), h.2.max(high));
                }
            }
        }
        if watch { continue }
        let s = core.save_state();
        if let Some(d) = &views {
            // De quoi relire l'image et la mémoire plus tard, sans rejouer.
            let name: String = name.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
            let raw: Vec<u8> = f.pixels.iter().flat_map(|p| [p[0], p[1], p[2]]).collect();
            image::RgbImage::from_raw(f.width as u32, f.height as u32, raw).unwrap().save(format!("{d}/{sys}-{name}-{stop}.png")).unwrap();
            use emu_core::Region::*;
            let ram: Vec<u8> = [Ram, High, SaveRam].iter().flat_map(|r| {
                let m = core.memory(*r);
                (m.len() as u32).to_le_bytes().into_iter().chain(m.iter().copied()).collect::<Vec<_>>()
            }).collect();
            std::fs::write(format!("{d}/{sys}-{name}-{stop}.ram"), ram).unwrap();
            continue;
        }
        for ((_, a, how), r) in list.iter().zip(&mut seen) {
            let size: u32 = how.trim_end_matches(')').rsplit('(').next().and_then(|n| n.parse().ok()).unwrap_or(1);
            let low = if sys == "md" || how.contains("Digits") || how.contains("Pairs") { a + size - 1 } else { *a };
            let two: [Frame; 2] = [3, 7].map(|v| {
                let mut f = Frame::default();
                core.load_state(&s).unwrap();
                core.set_cheats(&[Patch { addr: low, value: if how.contains("Digits") { v } else { v | v << 4 & 0x30 }, compare: None, wide: false }]);
                (0..30).for_each(|_| core.run_frame(&Input::default(), &mut f));
                f
            });
            r.1 += 1;
            if let Some((p, b)) = differs(&two[0], &two[1]) {
                r.0 += 1;
                if p < r.2 { (r.2, r.4) = (p, b) }
                r.3 = r.3.max(p);
            }
        }
        core.set_cheats(&[]);
        core.load_state(&s).unwrap();
    }
    for (((label, a, how), r), h) in list.iter().zip(&seen).zip(&held) {
        // Valeurs différentes, plus petite, plus grande, chiffres au-delà de 9, changements, voisines au plus haut.
        let odd = h.0.iter().filter(|v| **v & 15 > 9 || **v >> 4 > 9).count();
        let form = format!("{}/{}/{}/{odd}/{}/{}/{}/{played}/{}/{}", h.0.len(), h.0.first().unwrap_or(&0), h.0.last().unwrap_or(&0), h.3, h.1, h.2, h.5, h.6);
        writeln!(out, "{sys}\t{name}\t{}\t{label}\t{a:X}\t{how}\t{}/{}\t{:.2}\t{:.2}\t{:?}\t{form}", if known { "fiche" } else { "code" }, r.0, r.1, r.2 * 100.0, r.3 * 100.0, r.4).unwrap();
    }
    out
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let bios = std::env::var("BIOS").unwrap_or_default();
    let text = std::fs::read_to_string(&a[0]).unwrap();
    let lines: Vec<&str> = text.lines().filter(|l| a.get(3).is_none_or(|f| l.contains(f.as_str()))).collect();
    let (next, out) = (AtomicUsize::new(0), Mutex::new(std::fs::File::create(&a[2]).unwrap()));
    std::thread::scope(|s| for _ in 0..std::env::var("FILS").ok().and_then(|n| n.parse().ok()).unwrap_or(9) {
        s.spawn(|| while let Some((n, l)) = Some(next.fetch_add(1, Relaxed)).and_then(|n| Some((n, lines.get(n)?))) {
            if n % 100 == 99 { eprintln!("{n} sur {}", lines.len()) }
            let r = std::panic::catch_unwind(|| game(l, &a[1], &bios)).unwrap_or_else(|_| format!("{l}\tPLANTAGE\n"));
            // Au fur et à mesure : une longue épreuve interrompue garde ce qu'elle a trouvé.
            std::io::Write::write_all(&mut *out.lock().unwrap(), r.as_bytes()).unwrap();
        });
    });
}
