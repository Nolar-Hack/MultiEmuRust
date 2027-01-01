//! Joue à un jeu sur disque sans fenêtre : `BIOS=dossier disque jeu.chd planche.png "gestes"`
//!
//! Gestes : `run=600`, `press=Start` (dix images), `hold=Up*60`, `shot`, `every=60` (une vue
//! toutes les 60 images), `etat` (sauve, joue une seconde, recharge et vérifie que la même seconde se
//! rejoue à l'identique). Les vues sont réunies sur une planche, quatre par ligne.
//! `SON=fichier.wav` garde le son, `VUE=960` change la largeur des vues, `REGLAGES="clé=valeur …"`
//! règle la console, `CHRONO=1` donne la vitesse de chaque geste.

use emu_core::{Button, Frame, Input, Media, Settings, Source, Value};

/// `disque --reunir dossier` : une page par vingtaine de planches, deux jeux par ligne.
fn gather(dir: &str) {
    let mut all: Vec<_> = std::fs::read_dir(dir).unwrap().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "png") && !p.file_name().unwrap().to_string_lossy().starts_with('_')).collect();
    all.sort();
    for (n, page) in all.chunks(18).enumerate() {
        let mut out = image::RgbaImage::new(1300, page.len().div_ceil(2) as u32 * 124);
        for (i, p) in page.iter().enumerate() {
            println!("page {n} ligne {} {} : {}", i / 2 + 1, ["gauche", "droite"][i % 2], p.file_stem().unwrap().to_string_lossy());
            let im = image::open(p).unwrap().to_rgba8();
            for (y, x) in (0..120).flat_map(|y| (0..640).map(move |x| (y, x))) { out.put_pixel(i as u32 % 2 * 660 + x, i as u32 / 2 * 124 + y, *im.get_pixel(x * 2, y * 2)) }
        }
        out.save(format!("{dir}/_{n}.png")).unwrap();
    }
}

/// `disque --serrer dossier` : deux vues par jeu, quatre jeux par ligne.
fn squeeze(dir: &str) {
    let mut all: Vec<_> = std::fs::read_dir(dir).unwrap().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "png") && !p.file_name().unwrap().to_string_lossy().starts_with('_')).collect();
    all.sort();
    for (n, page) in all.chunks(40).enumerate() {
        let mut out = image::RgbaImage::new(1300, page.len().div_ceil(4) as u32 * 124);
        for (i, p) in page.iter().enumerate() {
            if i % 4 == 0 { print!("\n{n}.{} ", i / 4 + 1) }
            print!("| {} ", p.file_stem().unwrap().to_string_lossy().chars().take(24).collect::<String>());
            let Ok(im) = image::open(p) else { continue };
            let im = im.to_rgba8();
            for (y, x) in (0..120).flat_map(|y| (0..320).map(move |x| (y, x))) { if let Some(c) = im.get_pixel_checked(x * 2, y * 2) { out.put_pixel(i as u32 % 4 * 326 + x, i as u32 / 4 * 124 + y, *c) } }
        }
        out.save(format!("{dir}/_s{n}.png")).unwrap();
    }
    println!();
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    if a[1] == "--reunir" { return gather(&a[2]) }
    if a[1] == "--serrer" { return squeeze(&a[2]) }
    let path = std::path::Path::new(&a[1]);
    let bios = std::env::var("BIOS").unwrap_or_else(|_| "/mnt/d/05-Retro/Bios".into());
    let id = std::env::var("CONSOLE").unwrap_or_else(|_| "psx".into());
    let system = systems::all().find(|s| s.info.id == id).expect("console inconnue");
    let firmware = system.info.firmware.iter().filter_map(|w| w.names.iter().find_map(|n| std::fs::read(format!("{bios}/{n}")).ok()).map(|d| (w.id, d))).collect();
    let name = path.file_name().unwrap().to_string_lossy().into_owned();
    let mut settings = Settings::with_defaults(system.info.settings);
    for s in std::env::var("REGLAGES").unwrap_or_default().split(' ').filter_map(|s| s.split_once('=')) {
        let choice = system.info.settings.iter().any(|d| d.key == s.0 && matches!(d.kind, emu_core::Kind::Choice(_)));
        let v = match s.1 { t if choice => Value::Text(t.into()), "true" => Value::Bool(true), "false" => Value::Bool(false), t => t.parse().map(Value::Int).unwrap_or(Value::Text(t.into())) };
        settings.0.insert(s.0.into(), v);
    }
    let program = std::fs::File::open(path).is_ok_and(|mut f| { let mut b = [0; 8]; f.read_at(0, &mut b) && &b == b"PS-X EXE" });
    let mut media = Media { name: name.clone(), firmware, ..Default::default() };
    // Une cartouche, seule ou dans une archive.
    let cartridge = |n: &str| system.info.extensions.iter().any(|e| n.to_lowercase().ends_with(&format!(".{e}"))) && ![".chd", ".cue", ".iso", ".cso"].iter().any(|e| n.to_lowercase().ends_with(e));
    if path.extension().is_some_and(|e| e == "zip") {
        let mut z = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
        for i in 0..z.len() {
            let mut f = z.by_index(i).unwrap();
            if cartridge(&f.name().unwrap()) { std::io::Read::read_to_end(&mut f, &mut media.rom).unwrap(); break }
        }
    } else if program || cartridge(&media.name) {
        media.rom = std::fs::read(path).unwrap();
    } else {
        media.disc.push((name, Box::new(std::fs::File::open(path).unwrap())));
        if path.extension().is_some_and(|e| e == "cue") {
            for n in disc::cited(&std::fs::read_to_string(path).unwrap()) {
                media.disc.push((n.clone(), Box::new(std::fs::File::open(path.with_file_name(&n)).expect("piste absente"))));
            }
        }
    }
    let mut core = (system.load)(media, &settings).unwrap_or_else(|e| panic!("{e}"));
    // `CODES=dossier` : les listes de codes de l'application, `console.txt.gz`.
    let title = path.file_stem().unwrap().to_string_lossy().into_owned();
    let mut hints = vec![];
    if let Ok(d) = std::env::var("CODES") {
        let mut text = String::new();
        std::io::Read::read_to_string(&mut flate2::read::GzDecoder::new(std::fs::File::open(format!("{d}/{id}.txt.gz")).unwrap()), &mut text).unwrap();
        let (want, mut keep) = (companion::names(&id, &title), false);
        for l in text.lines() {
            if let Some(g) = companion::heading(l) {
                keep = want.contains(&companion::key(g)) && companion::same_land(&id, g, &title);
            } else if keep && let Some((n, c)) = l.split_once('\t') && let Ok(patches) = emu_core::cheat::parse(&id, c) {
                hints.push(companion::Hint { name: n.into(), patches });
            }
        }
    }
    let follow = a.get(3).is_some_and(|g| g.contains("fiche"));
    let mut guide = companion::detect(core.as_ref(), &title, &hints);
    let (mut f, mut shots, mut every, mut tick, mut sound) = (Frame::default(), vec![], 0, 0, vec![]);
    let start = std::time::Instant::now();
    let mut slowest = 0f64;
    for g in a.get(3).map_or("run=600 shot", |s| s).split_whitespace() {
        let (k, v) = g.split_once('=').unwrap_or((g, ""));
        let (what, n) = v.split_once('*').map_or((v, 10), |(w, n)| (w, n.parse().unwrap()));
        let mut i = Input::default();
        let count = match k {
            "every" => { every = v.parse().unwrap(); 0 }
            // Ce que le compagnon montre à cet instant.
            "fiche" => {
                let t = guide.status();
                println!("fiche : {}", t.facts.iter().map(|f| format!("{} {}", f.label, f.value)).collect::<Vec<_>>().join(" · "));
                for m in &t.team { println!("  {} niv {} vie {}/{} {:?}", m.name, m.level, m.hp, m.hp_max, m.hero.as_ref().map(|h| (h.mp, h.worn.clone()))) }
                println!("  coffres : {} sur {}", t.zones.iter().flat_map(|z| &z.things).filter(|t| t.have).count(), t.zones.iter().map(|z| z.things.len()).sum::<usize>());
                for z in t.zones.iter().filter(|z| z.here) { println!("  ici {} : {}", z.name, z.things.iter().map(|t| format!("{}{}", if t.have { "+" } else { "-" }, t.name)).collect::<Vec<_>>().join(", ")) }
                for s in t.stock.iter() { println!("  {} : {}", s.title, s.things.iter().map(|t| format!("{} x{}", t.name, t.count)).collect::<Vec<_>>().join(", ")) }
                0
            }
            "ram" => { std::fs::write(v, core.memory(emu_core::Region::Ram)).unwrap(); 0 }
            // Un code de triche en service jusqu'au prochain, pour essayer une adresse.
            "code" => { core.set_cheats(&emu_core::cheat::parse(&id, v).unwrap_or_default()); 0 }
            "save" => { std::fs::write(v, core.save_state()).unwrap(); 0 }
            "load" => { core.load_state(&std::fs::read(v).unwrap()).unwrap(); guide.jumped(); 0 }
            // Une sauvegarde de cartouche ou une carte mémoire, à donner avant le premier `run`.
            "carte" => { core.load_save_ram(&std::fs::read(v).unwrap()); 0 }
            "lire" => { println!("{v} : {:?}", core.file(v).map(|d| (d.len(), String::from_utf8_lossy(&d[..d.len().min(80)]).into_owned()))); 0 }
            "shot" => { shots.push((tick, f.width, f.height, f.pixels.clone())); 0 }
            "etat" => {
                let saved = core.save_state();
                let mut second = |core: &mut Box<dyn emu_core::Core>| (0..60).map(|_| { core.run_frame(&i, &mut f); (f.pixels.clone(), f.audio.clone()) }).collect::<Vec<_>>();
                let one = second(&mut core);
                if let Err(e) = core.load_state(&saved) { println!("état refusé : {e}"); continue }
                let two = second(&mut core);
                match one.iter().zip(&two).position(|(a, b)| a != b) {
                    None => println!("état : fidèle, {} Ko", saved.len() / 1024),
                    Some(n) => println!("état : DIFFÉRENT à l'image {n} (image {}, son {})", one[n].0 != two[n].0, one[n].1 != two[n].1),
                }
                0
            }
            // Au rythme de la vraie console : temps de chaque image, retards, et processeurs occupés.
            "vrai" => {
                let room = 1.0 / core.fps();
                let used = || std::fs::read_to_string("/proc/self/stat").ok().and_then(|t| { let v: Vec<u64> = t.rsplit(')').next()?.split_whitespace().filter_map(|w| w.parse().ok()).collect(); Some((v[9] + v[10]) as f64 / 100.0) }).unwrap_or(0.0);
                let (n, begun, before) = (v.parse::<u32>().unwrap(), std::time::Instant::now(), used());
                let mut all: Vec<f64> = (0..n).map(|k| {
                    std::thread::sleep(std::time::Duration::from_secs_f64((k as f64 * room - begun.elapsed().as_secs_f64()).max(0.0)));
                    let t = std::time::Instant::now();
                    core.run_frame(&i, &mut f);
                    tick += 1;
                    t.elapsed().as_secs_f64()
                }).collect();
                let long = begun.elapsed().as_secs_f64();
                all.sort_by(f64::total_cmp);
                println!("{g} : {:.0} images par seconde, {:.1} ms en moyenne, {:.1} pour les plus lentes, {} en retard sur {n}, {:.0} % d'un processeur", n as f64 / long, all.iter().sum::<f64>() * 1000.0 / n as f64, all[(n as usize * 99) / 100] * 1000.0, all.iter().filter(|t| **t > room).count(), (used() - before) / long * 100.0);
                0
            }
            "run" => v.parse().unwrap(),
            _ => {
                for b in what.split('+') { i.pads[0].set(Button::ALL.into_iter().find(|x| format!("{x:?}").eq_ignore_ascii_case(b)).expect("bouton inconnu"), true) }
                n
            }
        };
        let (part, before) = (std::time::Instant::now(), tick);
        for n in 0..count + if k == "press" { 10 } else { 0 } {
            if n == count { i = Input::default() }
            let t = std::time::Instant::now();
            core.run_frame(&i, &mut f);
            slowest = slowest.max(t.elapsed().as_secs_f64());
            sound.extend_from_slice(&f.audio);
            tick += 1;
            if tick % 4 == 0 && follow { guide.update(core.as_ref(), &f) }
            if every > 0 && tick % every == 0 { shots.push((tick, f.width, f.height, f.pixels.clone())) }
        }
        if std::env::var("CHRONO").is_ok() && tick > before + 50 { println!("{g} : {:.0} par seconde", (tick - before) as f64 / part.elapsed().as_secs_f64()) }
    }
    let t = start.elapsed().as_secs_f64();
    println!("{tick} images en {t:.1} s : {:.0} par seconde, la pire en {:.1} ms ; {} vues", tick as f64 / t, slowest * 1000.0, shots.len());
    let peak = sound.iter().flatten().fold(0f32, |m, s| m.max(s.abs()));
    println!("son : {} échantillons, au plus {peak:.2}", sound.len());
    let w = std::env::var("VUE").map_or(320u32, |v| v.parse().unwrap());
    let (h, cols) = (w * 3 / 4, 1280u32.div_ceil(w).max(1));
    let mut out = image::RgbaImage::new(cols * w, (shots.len() as u32).div_ceil(cols).max(1) * h);
    for (n, (_, sw, sh, p)) in shots.iter().enumerate() {
        for y in 0..h {
            for x in 0..w {
                let c = p[(y as usize * sh / h as usize) * sw + x as usize * sw / w as usize];
                out.put_pixel(n as u32 % cols * w + x, n as u32 / cols * h + y, image::Rgba(c));
            }
        }
    }
    out.save(&a[2]).unwrap();
    if let Ok(p) = std::env::var("SON") {
        let data: Vec<u8> = sound.iter().flatten().flat_map(|s| ((s * 32767.0) as i16).to_le_bytes()).collect();
        let mut o = b"RIFF".to_vec();
        o.extend((data.len() as u32 + 36).to_le_bytes());
        o.extend(b"WAVEfmt \x10\0\0\0\x01\0\x02\0");
        o.extend(44_100u32.to_le_bytes());
        o.extend(176_400u32.to_le_bytes());
        o.extend(b"\x04\0\x10\0data");
        o.extend((data.len() as u32).to_le_bytes());
        o.extend(data);
        std::fs::write(p, o).unwrap();
    }
}
