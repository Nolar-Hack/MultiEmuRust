//! Contrôle du décodage des codes de triche sur une collection de fichiers `.cht`.
//! `triche <console> <dossier des .cht> [dossier des jeux]` : avec les jeux, vérifie
//! que la valeur attendue par chaque code Game Genie existe bien à son adresse.
//! `triche --range <console> <dossier des .cht>` : écrit sur la sortie la base livrée
//! avec l'application, sans les codes que MultiEmuRust ne comprend pas.

use std::collections::BTreeMap;
use std::io::Read;

fn rom(dir: &str, name: &str) -> Option<Vec<u8>> {
    let mut z = zip::ZipArchive::new(std::fs::File::open(format!("{dir}/{name}.zip")).ok()?).ok()?;
    let mut v = vec![];
    z.by_index(0).ok()?.read_to_end(&mut v).ok()?;
    Some(v)
}

/// Une ligne `#Jeu (USA) (Game Genie)` par fichier, puis `description<tabulation>code`.
fn pack(sys: &str, dir: &str) {
    let mut files: Vec<_> = std::fs::read_dir(dir).unwrap().flatten().map(|e| e.path()).collect();
    files.sort();
    let mut out = String::new();
    for f in files {
        let text = String::from_utf8_lossy(&std::fs::read(&f).unwrap()).into_owned();
        let (mut desc, mut lines) = (String::new(), String::new());
        for l in text.lines() {
            let Some(v) = l.split_once('=').map(|(k, v)| (k.trim(), v.trim().trim_matches('"').replace('\t', " "))) else { continue };
            if v.0.ends_with("_desc") {
                desc = v.1.trim().to_string();
            } else if v.0.ends_with("_code") && !desc.is_empty() && emu_core::cheat::parse(sys, &v.1).is_ok() {
                lines += &format!("{desc}\t{}\n", v.1.trim());
            }
        }
        if !lines.is_empty() {
            out += &format!("#{}\n{lines}", f.file_stem().unwrap().to_string_lossy());
        }
    }
    print!("{out}");
}

/// Une valeur changée au point de départ du jeu doit tout dérégler : la retouche passe bien par le processeur.
fn wire(sys: &str, dir: &str, name: &str, bios: &str) {
    let system = systems::all().find(|s| s.info.id == sys).unwrap();
    let start = match sys { "nes" => 0xFFFD, "snes" => 0xFFEB, "gb" | "gbc" => 0x103, "sms" | "gg" => 1, "md" => 6, _ => 0x0800_0000 };
    let run = |code: &str| {
        let mut firmware = BTreeMap::new();
        if sys == "gba" { firmware.insert("gba", std::fs::read(bios).unwrap()); }
        let media = emu_core::Media { rom: rom(dir, name).unwrap(), name: name.into(), firmware, ..Default::default() };
        let set = emu_core::Settings(system.info.settings.iter().map(|d| (d.key.to_string(), d.default())).collect());
        let mut core = (system.load)(media, &set).unwrap();
        core.set_cheats(&if code.is_empty() { vec![] } else { emu_core::cheat::parse(sys, code).unwrap() });
        core.reset();
        let mut f = emu_core::Frame::default();
        (0..600).for_each(|_| core.run_frame(&Default::default(), &mut f));
        f.pixels
    };
    let (plain, same, bad) = (run(""), run(&format!("{:06X}:55", start ^ 0x40)), run(&format!("{start:06X}:55")));
    println!("{sys} {name} : {}, ailleurs {}", if plain != bad { "la retouche agit" } else { "SANS EFFET" }, if plain == same { "rien ne change" } else { "l'image change aussi" });
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    if a[1] == "--essai" {
        return wire(&a[2], &a[3], &a[4], &a[5]);
    }
    if a[1] == "--range" {
        return pack(&a[2], &a[3]);
    }
    let (sys, dir, roms) = (&a[1], &a[2], a.get(3));
    let (mut good, mut bad, mut seen, mut hit, mut games) = (0, 0, 0, 0, 0);
    let mut why: BTreeMap<String, u32> = BTreeMap::new();
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let text = String::from_utf8_lossy(&std::fs::read(e.path()).unwrap()).into_owned();
        let name = e.path().file_stem().unwrap().to_string_lossy().into_owned();
        // Les fichiers portent la marque de l'appareil en dernier : « Jeu (USA) (Game Genie) ».
        let game = name.rsplit_once(" (").map_or(name.as_str(), |n| n.0).to_string();
        let data = roms.and_then(|r| rom(r, &game).or_else(|| rom(r, &name)));
        games += data.is_some() as u32;
        for l in text.lines().filter(|l| l.contains("_code")) {
            let Some(code) = l.split('"').nth(1).filter(|c| !c.is_empty()) else { continue };
            match emu_core::cheat::parse(sys, code) {
                Err(_) => {
                    bad += 1;
                    let shape: String = code.chars().take(20).map(|c| if c.is_ascii_hexdigit() { 'x' } else if c.is_alphabetic() { 'L' } else { c }).collect();
                    let n = why.entry(shape).or_default();
                    *n += 1;
                    if *n == 1 && std::env::var("VOIR").is_ok() { println!("{name} : {code}"); }
                }
                Ok(list) => {
                    good += 1;
                    let Some(d) = &data else { continue };
                    for p in list {
                        let Some(c) = p.compare else { continue };
                        let (head, bank) = if sys == "nes" { (16, 0x2000) } else { (0, 0x4000) };
                        seen += 1;
                        let at = p.addr as usize % bank;
                        hit += d[head.min(d.len())..].chunks(bank).any(|b| b.get(at).is_some_and(|x| *x as u16 == c)) as u32;
                    }
                }
            }
        }
    }
    println!("{sys} : {good} codes lus, {bad} refusés ; {games} jeux présents, {hit}/{seen} valeurs attendues trouvées");
    let mut why: Vec<_> = why.into_iter().collect();
    why.sort_by_key(|w| std::cmp::Reverse(w.1));
    why.iter().take(6).for_each(|(s, n)| println!("   {n} × {s}"));
}
