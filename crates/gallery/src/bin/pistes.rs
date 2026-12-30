//! Ce que protège chaque code, lu dans la partie elle-même : `pistes jeux.tsv SORTIE.tsv [filtre]`
//!
//! Un code « vies infinies » neutralise une instruction du jeu. On rejoue donc la même partie
//! avec et sans lui, par petits bouts : le premier octet qui diffère, et qui baisse sans le code,
//! est la valeur cherchée. Un code « invincible » montre de même où est l'énergie.
//! `jeux.tsv` : console, nom, chemin. `CODES` : dossier des listes. `BIOS` : dossier des bios.
//! `TOUT` : essaie aussi les codes dont l'adresse est déjà connue, pour la contrôler.

use emu_core::cheat::{Patch, parse};
use emu_core::{Core, Frame, Input, Media, Region, Settings};
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

#[path = "../robot.rs"]
#[allow(dead_code)]
mod robot;
use robot::Robot;

/// Images d'un bout de partie, et d'une partie entière.
const PART: usize = 60;
const LENGTH: usize = 4800;
/// Assez pour juger un code.
const ENOUGH: u32 = 3;
const TRIES: usize = 12;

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

/// Les codes du jeu qui changent sa cartouche, et la valeur que chacun protège.
fn codes(sys: &str, name: &str, known: &[&str]) -> Vec<(&'static str, Vec<Patch>)> {
    let Ok(dir) = std::env::var("CODES") else { return vec![] };
    let (mut out, mut keep): (Vec<(&'static str, Vec<Patch>)>, bool) = (vec![], false);
    let want = companion::names(sys, name);
    for s in match sys { "gb" => vec!["gb", "gbc"], "gbc" => vec!["gbc", "gb"], s => vec![s] } {
        for l in std::fs::read_to_string(format!("{dir}/{s}.txt")).unwrap_or_default().lines() {
            if let Some(g) = companion::heading(l) {
                keep = want.contains(&companion::key(g));
                continue;
            }
            let Some((n, c)) = l.split_once('\t').filter(|_| keep) else { continue };
            let low = n.to_lowercase();
            let safe = ["invincib", "invulnerab", "no damage", "never take damage", "don't take damage", "immune", "unverwundbar"].iter().any(|w| low.contains(w))
                && !["enemy", "enemies", "cpu", "p2", "player 2", "boss"].iter().any(|w| low.contains(w));
            let what = match companion::subject(n) { Some((w, true)) => w, _ if safe => "Énergie", _ => continue };
            if known.contains(&what) { continue }
            let Ok(p) = parse(sys, c) else { continue };
            let rom = |a: u32| match sys { "nes" => a >= 0x8000, "gb" | "gbc" => a & 0xFFFF < 0x8000, "sms" | "gg" => a < 0xC000, "md" => a < 0x40_0000, "snes" => a >> 17 != 0x3F, "gba" => a >> 24 >= 8, _ => false };
            if !p.is_empty() && p.len() <= 4 && p.iter().all(|p| rom(p.addr)) && !out.iter().any(|o| o.1 == p) { out.push((what, p)) }
        }
    }
    // Deux codes par intitulé au plus : les listes répètent souvent le même.
    let mut kept: Vec<(&'static str, Vec<Patch>)> = vec![];
    for o in out {
        if kept.iter().filter(|k| k.0 == o.0).count() < 2 && kept.len() < 7 { kept.push(o) }
    }
    let out = kept;
    out
}

/// Toute la mémoire vive, bout à bout, et ce qu'en dit le compagnon.
const PLACES: [Region; 3] = [Region::Ram, Region::High, Region::SaveRam];
fn memory(core: &dyn Core, sys: &str) -> Vec<u8> {
    PLACES.iter().filter(|r| !(sys == "nes" || sys == "fds" || sys == "snes" || sys == "md") || !matches!(r, Region::High)).flat_map(|r| core.memory(*r).iter().copied()).collect()
}
fn address(core: &dyn Core, sys: &str, mut i: usize) -> Option<u32> {
    for r in PLACES {
        if matches!(sys, "nes" | "fds" | "snes" | "md") && matches!(r, Region::High) { continue }
        let n = core.memory(r).len();
        if i >= n { i -= n; continue }
        let a = i as u32;
        return Some(match (r, sys) {
            (Region::Ram, "gb" | "gbc") => if a < 0x2000 { 0xC000 + a } else { a >> 12 << 16 | 0xD000 | a & 0xFFF },
            (Region::Ram, "sms" | "gg") => 0xC000 + a,
            (Region::Ram, "md") => 0xFF_0000 + a,
            (Region::Ram, "snes") => 0x7E_0000 + a,
            (Region::Ram, "gba") => 0x200_0000 + a,
            (Region::Ram, _) => a,
            (Region::High, "gb" | "gbc") => 0xFF80 + a,
            (Region::High, "gba") => 0x300_0000 + a,
            (Region::SaveRam, "nes") if a < 0x2000 => 0x6000 + a,
            (Region::SaveRam, "gb" | "gbc") if a < 0x2000 => 0xA000 + a,
            _ => return None,
        });
    }
    None
}
fn print(core: &dyn Core) -> u64 {
    PLACES.iter().flat_map(|r| core.memory(*r).chunks(8)).fold(0, |h: u64, c| {
        let mut b = [0; 8];
        b[..c.len()].copy_from_slice(c);
        (h.rotate_left(5) ^ u64::from_le_bytes(b)).wrapping_mul(0x517C_C1B7_2722_0A95)
    })
}

fn game(line: &str, bios: &str) -> String {
    let c: Vec<&str> = line.split('\t').collect();
    let (sys, name) = (c[0], c[1]);
    let Some(mut core) = load(sys, c[2], bios) else { return format!("{sys}\t{name}\tILLISIBLE\n") };
    let known: Vec<&str> = if std::env::var_os("TOUT").is_some() { vec![] } else {
        companion::sources(&*core, name, &std::env::var("CODES").map(|d| hints(&d, sys, name)).unwrap_or_default()).1.iter().map(|w| w.0).collect()
    };
    let list = codes(sys, name, &known);
    if list.is_empty() { return format!("{sys}\t{name}\tRIEN\n") }
    // Pour chaque code et chaque octet : combien de fois il a baissé seulement sans le code.
    let mut votes: Vec<BTreeMap<u32, (u32, u8, u8, u8)>> = vec![BTreeMap::new(); list.len()];
    let mut events = vec![0u32; list.len()];
    let fresh = core.save_state();
    for style in 0..2 {
        if core.load_state(&fresh).is_err() { break }
        core.set_cheats(&[]);
        let (mut f, mut robot) = (Frame::default(), Robot::new(style, 1 + style as u32));
        // La partie normale, coupée en petits bouts dont on garde le début.
        let mut parts: Vec<(Vec<u8>, Vec<Input>, u64)> = vec![];
        for n in 0..LENGTH / PART {
            let state = core.save_state();
            let mut tape = vec![];
            for k in 0..PART {
                let i = robot.next(n * PART + k, &mut *core, &f);
                core.run_frame(&i, &mut f);
                tape.push(i);
            }
            parts.push((state, tape, print(&*core)));
        }
        // Tous les codes à la fois : là où rien ne change, aucun n'a servi.
        let every: Vec<Patch> = list.iter().enumerate().filter(|(k, _)| events[*k] < ENOUGH).flat_map(|(_, l)| l.1.clone()).collect();
        parts.retain(|(state, tape, end)| {
            core.set_cheats(&[]);
            if core.load_state(state).is_err() { return false }
            core.set_cheats(&every);
            tape.iter().for_each(|i| core.run_frame(i, &mut f));
            print(&*core) != *end
        });
        for (k, (_, patches)) in list.iter().enumerate() {
            // Des bouts pris un peu partout : un code qui ne sert jamais ne doit pas coûter la nuit.
            for j in 0..parts.len().min(TRIES) {
                if events[k] >= ENOUGH { break }
                let (state, tape, end) = &parts[if parts.len() % 37 == 0 { j } else { j * 37 % parts.len() }];
                core.set_cheats(&[]);
                if core.load_state(state).is_err() { break }
                core.set_cheats(patches);
                tape.iter().for_each(|i| core.run_frame(i, &mut f));
                if print(&*core) == *end { continue }
                // Image par image, jusqu'à la première différence.
                let mut run = |core: &mut dyn Core, p: &[Patch], n: usize, see: &mut dyn FnMut(&dyn Core)| {
                    core.set_cheats(&[]);
                    core.load_state(state).unwrap();
                    core.set_cheats(p);
                    tape[..n].iter().for_each(|i| { core.run_frame(i, &mut f); see(core) });
                };
                let mut prints = vec![];
                run(&mut *core, &[], PART, &mut |c| prints.push(print(c)));
                let (mut n, mut first) = (0, None);
                run(&mut *core, patches, PART, &mut |c| { if first.is_none() && prints[n] != print(c) { first = Some(n) } n += 1 });
                if let Some(n) = first {
                    core.set_cheats(&[]);
                    core.load_state(state).unwrap();
                    let mut before = memory(&*core, sys);
                    let mut left = n;
                    run(&mut *core, &[], n, &mut |c| { left -= 1; if left == 0 { before = memory(c, sys) } });
                    let (mut plain, mut held) = (vec![], vec![]);
                    run(&mut *core, &[], n + 1, &mut |c| plain = memory(c, sys));
                    run(&mut *core, patches, n + 1, &mut |c| held = memory(c, sys));
                    events[k] += 1;
                    for b in 0..plain.len() {
                        if plain[b] == held[b] || held[b] != before[b] { continue }
                        // La pile de la NES change à chaque instant.
                        if sys == "nes" && (0x100..0x200).contains(&b) { continue }
                        if let Some(a) = address(&*core, sys, b) {
                            let v = votes[k].entry(a).or_insert((0, 0, 0, 0));
                            v.0 += 1;
                            v.1 += (plain[b] < before[b]) as u8;
                            (v.2, v.3) = (v.2.max(before[b]), v.3.max(before[b].abs_diff(plain[b])));
                        }
                    }
                }
            }
        }
        core.set_cheats(&[]);
        // Une seconde partie, seulement si un code n'a pas servi.
        if style == 1 || events.iter().any(|e| *e > 1) { break }
    }
    let mut out = String::new();
    for (k, (what, p)) in list.iter().enumerate() {
        let mut l: Vec<_> = votes[k].iter().map(|(a, v)| (*a, *v)).collect();
        l.sort_by_key(|(a, v)| (std::cmp::Reverse(v.0), std::cmp::Reverse(v.1), *a));
        l.truncate(5);
        let show: Vec<String> = l.iter().map(|(a, v)| format!("{a:X}:{}:{}:{}:{}", v.0, v.1, v.2, v.3)).collect();
        out += &format!("{sys}\t{name}\t{what}\t{:X}\t{}\t{}\t{}\n", p[0].addr, events[k], votes[k].len(), show.join(" "));
    }
    out
}

fn hints(dir: &str, sys: &str, name: &str) -> Vec<companion::Hint> {
    let (mut hints, mut keep) = (vec![], false);
    let want = companion::names(sys, name);
    for s in match sys { "gb" => vec!["gb", "gbc"], "gbc" => vec!["gbc", "gb"], s => vec![s] } {
        for l in std::fs::read_to_string(format!("{dir}/{s}.txt")).unwrap_or_default().lines() {
            if let Some(g) = companion::heading(l) {
                keep = want.contains(&companion::key(g));
            } else if keep && let Some((n, c)) = l.split_once('\t') && let Ok(patches) = parse(sys, c) {
                hints.push(companion::Hint { name: n.into(), patches });
            }
        }
    }
    hints
}

/// Colonnes : console, jeu, intitulé, adresse changée par le code, fois où il a servi, octets
/// suspects, puis pour les premiers : adresse, fois, fois en baisse, plus haute valeur, plus grand pas.
fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let bios = std::env::var("BIOS").unwrap_or_default();
    let text = std::fs::read_to_string(&a[0]).unwrap();
    let lines: Vec<&str> = text.lines().filter(|l| a.get(2).is_none_or(|f| l.contains(f.as_str()))).collect();
    let (next, out) = (AtomicUsize::new(0), Mutex::new(std::fs::File::options().create(true).append(true).open(&a[1]).unwrap()));
    std::thread::scope(|s| for _ in 0..std::env::var("FILS").ok().and_then(|n| n.parse().ok()).unwrap_or(8) {
        s.spawn(|| while let Some(l) = lines.get(next.fetch_add(1, Relaxed)) {
            let r = std::panic::catch_unwind(|| game(l, &bios)).unwrap_or_else(|_| format!("{}\tPLANTAGE\n", l.rsplit_once('\t').unwrap().0));
            out.lock().unwrap().write_all(r.as_bytes()).unwrap();
        });
    });
}
