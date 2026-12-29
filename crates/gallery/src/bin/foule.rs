//! Contrôle des personnages montrés sur la carte : `foule jeux.tsv SORTIE.tsv [filtre]`
//!
//! Joue tout seul, puis, à plusieurs moments, appuie à droite, revient en arrière et appuie
//! à gauche : celui dont le chemin change est le joueur, quoi qu'en pense le compagnon.
//! `jeux.tsv` : console, nom, chemin. `BIOS` : dossier des bios. `VUES` : dossier d'images.

use companion::{Guide, MarkKind};
use emu_core::{Button, Core, Frame, Input, Media, Scenery, Settings};
use std::io::{Read, Write};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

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
    (system.load)(Media { rom, name, firmware }, &Settings::with_defaults(system.info.settings)).ok()
}

/// Appuis d'un joueur pressé : Start et A pour passer les menus, puis surtout vers la droite.
fn play(n: usize) -> Input {
    let mut i = Input::default();
    let mut set = |b, on| if on { i.pads[0].set(b, true) };
    let t = n % 240;
    set(Button::Start, n < 2400 && t < 5 || n >= 2400 && matches!(n % 1500, 0..5 | 40..45));
    set(Button::A, matches!(t, 60..65 | 110..125 | 170..175 | 210..222));
    set(Button::B, n > 2400 && matches!(t, 80..100 | 140..150));
    if n > 1800 {
        let d = [Button::Right, Button::Right, Button::Down, Button::Right, Button::Up, Button::Left][n / 90 % 6];
        set(d, n % 90 < 70);
    }
    i
}

type Pos = [i32; 2];

/// Milieu de chaque groupe de sprites.
fn groups(core: &dyn Core) -> Vec<Pos> {
    let mut all = vec![];
    core.sprites(&mut all);
    let mut out: Vec<[i32; 4]> = vec![];
    for s in all.iter().filter(|s| s[0] > -s[2] && s[1] > -s[3] && s[0] < 320 && s[1] < 240) {
        let mut a = [s[0], s[1], s[2], s[3]];
        while let Some(i) = out.iter().position(|b| (0..2).all(|n| a[n] <= b[n] + b[n + 2] + 1 && b[n] <= a[n] + a[n + 2] + 1)) {
            let b = out.swap_remove(i);
            let end = [0, 1].map(|n| (a[n] + a[n + 2]).max(b[n] + b[n + 2]));
            let from = [0, 1].map(|n| a[n].min(b[n]));
            a = [from[0], from[1], end[0] - from[0], end[1] - from[1]];
        }
        out.push(a);
    }
    out.iter().filter(|a| a[2] * a[3] > 64).map(|a| [a[0] + a[2] / 2, a[1] + a[3] / 2]).collect()
}

fn far(a: Pos, b: Pos) -> i32 {
    (a[0] - b[0]).abs().max((a[1] - b[1]).abs())
}

/// Où finit chaque groupe, sur le terrain, en tenant ce bouton.
fn hold(core: &mut dyn Core, from: &[Pos], b: Button) -> Vec<Option<Pos>> {
    let (mut s, mut f, mut way) = (Scenery::default(), Frame::default(), [0; 2]);
    let mut last = core.scenery(&mut s).then_some(s.scroll);
    let mut at: Vec<Option<Pos>> = from.iter().map(|p| Some(*p)).collect();
    for _ in 0..24 {
        let mut i = Input::default();
        i.pads[0].set(b, true);
        core.run_frame(&i, &mut f);
        if core.scenery(&mut s) {
            if let Some(l) = last {
                for n in 0..2 {
                    let w = s.wrap[n].max(1);
                    way[n] += (s.scroll[n] - l[n] + w / 2).rem_euclid(w) - w / 2;
                }
            }
            last = Some(s.scroll);
        }
        let now = groups(core);
        for p in &mut at {
            *p = p.and_then(|p| now.iter().copied().min_by_key(|q| far(*q, p)).filter(|q| far(*q, p) < 14));
        }
    }
    at.into_iter().map(|p| p.map(|p| [p[0] + way[0], p[1] + way[1]])).collect()
}

/// Bon, faux, pas trouvé ; rien si l'essai ne dit pas qui est le joueur.
fn judge(core: &mut dyn Core, hero: Option<Pos>) -> Option<usize> {
    let from = groups(core);
    let s = core.save_state();
    let a = hold(core, &from, Button::Right);
    core.load_state(&s).ok()?;
    let b = hold(core, &from, Button::Left);
    core.load_state(&s).ok()?;
    let moved: Vec<bool> = a.iter().zip(&b).map(|(a, b)| matches!((a, b), (Some(a), Some(b)) if far(*a, *b) > 5)).collect();
    let n = moved.iter().filter(|m| **m).count();
    // Tout bouge : c'est le défilement qui est mal lu.
    if n == 0 || n > 2 && n * 2 > moved.len() {
        return None;
    }
    let Some(h) = hero else { return Some(2) };
    let i = (0..from.len()).min_by_key(|i| far(from[*i], h))?;
    // Perdu de vue en route, ou tenu par autre chose que des sprites : l'essai ne dit rien.
    if a[i].is_none() || b[i].is_none() || far(from[i], h) >= 20 {
        return None;
    }
    Some(if moved[i] { 0 } else { 1 })
}

fn view(f: &Frame, marks: &[(Pos, MarkKind)]) -> image::RgbImage {
    let mut o = image::RgbImage::from_fn(f.width as u32, f.height as u32, |x, y| {
        let c = f.pixels[y as usize * f.width + x as usize];
        image::Rgb([c[0], c[1], c[2]])
    });
    for (p, k) in marks {
        let c = match k { MarkKind::Player => [255; 3], MarkKind::Item => [0, 255, 0], MarkKind::Enemy => [255, 0, 0], MarkKind::Person => [255, 220, 0] };
        for (x, y) in (-4..5).flat_map(|y| (-4..5).map(move |x| (x, y))) {
            let (a, b) = (p[0] + x, p[1] + y);
            if a >= 0 && b >= 0 && a < f.width as i32 && b < f.height as i32 {
                o.put_pixel(a as u32, b as u32, image::Rgb(if i32::abs(x).max(i32::abs(y)) == 4 { [255, 0, 255] } else { c }));
            }
        }
    }
    o
}

/// Les repères, en pixels de l'écran.
fn marks(guide: &dyn Guide) -> Vec<(Pos, MarkKind)> {
    let Some(m) = &guide.status().map else { return vec![] };
    let Some([x, y, ..]) = m.view else { return vec![] };
    m.marks.iter().map(|k| ([((k.x - x) * m.step) as i32, ((k.y - y) * m.step) as i32], k.kind)).collect()
}

fn game(line: &str, bios: &str) -> String {
    let c: Vec<&str> = line.split('\t').collect();
    let (sys, name) = (c[0], c[1]);
    let Some(mut core) = load(sys, c[2], bios) else { return format!("{sys}\t{name}\tILLISIBLE\n") };
    // CODES : dossier des bases de codes, pour lire l'énergie et le reste.
    let (mut hints, mut keep) = (vec![], false);
    if let Ok(d) = std::env::var("CODES") {
        for l in std::fs::read_to_string(format!("{d}/{sys}.txt")).unwrap_or_default().lines() {
            if let Some(g) = l.strip_prefix('#') {
                keep = companion::key(g) == companion::key(name);
            } else if keep && let Some((n, c)) = l.split_once('\t') && let Ok(patches) = emu_core::cheat::parse(core.info().id, c) {
                hints.push(companion::Hint { name: n.into(), patches });
            }
        }
    }
    let mut guide = companion::detect(&*core, name, &hints);
    let mut f = Frame::default();
    let (mut seen, mut map, mut hero, mut most, mut cost, mut notes) = (0, 0, 0, 0, 0.0, [0; 3]);
    let mut shots: Vec<image::RgbImage> = vec![];
    // Images où l'on montre au moins un ennemi, un objet.
    let mut told = [0; 2];
    for n in 0..4800 {
        let mut i = play(n);
        guide.drive(&*core, &mut i.pads[0]);
        core.run_frame(&i, &mut f);
        let t = std::time::Instant::now();
        if n % 4 == 0 { guide.update(&*core, &f) } else { guide.pace(&*core) }
        cost += t.elapsed().as_secs_f64() * 1e3;
        if n < 2000 { continue }
        let m = marks(&*guide);
        let player = m.iter().find(|m| m.1 == MarkKind::Player).map(|m| m.0);
        map += guide.status().map.as_ref().is_some_and(|m| m.view.is_some()) as usize;
        hero += player.is_some() as usize;
        seen += m.iter().filter(|m| m.1 != MarkKind::Player).count();
        most = most.max(m.len());
        let has = |k| m.iter().any(|m| m.1 == k);
        for (t, k) in told.iter_mut().zip([MarkKind::Enemy, MarkKind::Item]) {
            *t += has(k) as usize;
            if has(k) && *t == 60 && let Ok(d) = std::env::var("APPRIS") {
                let file: String = name.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
                view(&f, &m).save(format!("{d}/{sys}-{file}-{k:?}.png")).unwrap();
            }
        }
        if n % 400 == 399 {
            if shots.len() < 4 && n % 800 == 799 { shots.push(view(&f, &m)) }
        }
        if n % 200 == 199 && map > 0 && let Some(k) = judge(&mut *core, player) {
            notes[k] += 1;
            // De quoi comprendre une erreur.
            if k == 1 && let Ok(d) = std::env::var("ERREURS") {
                let file: String = name.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
                view(&f, &m).save(format!("{d}/{sys}-{file}-{n}.png")).unwrap();
            }
        }
    }
    if let Ok(d) = std::env::var("VUES") {
        let mut o = image::RgbImage::new(4 * 324, 244);
        for (i, s) in shots.iter().enumerate() { image::imageops::overlay(&mut o, s, i as i64 * 324, 0) }
        let file: String = name.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
        o.save(format!("{d}/{sys}-{file}.png")).unwrap();
    }
    format!("{sys}\t{name}\t{}\t{}\t{:.1}\t{most}\t{:.2}\t{}\t{}\t{}\t{}\t{}\n", map * 100 / 2800, hero * 100 / 2800, seen as f32 / 2800.0, cost / 4800.0, notes[0], notes[1], notes[2], told[0], told[1])
}

/// Colonnes : console, jeu, temps avec carte et avec joueur (%), autres personnages en moyenne,
/// au plus, millisecondes par image, puis essais où le joueur est bon, faux, pas trouvé,
/// puis images où l'on montre un ennemi, un objet.
fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let bios = std::env::var("BIOS").unwrap_or_default();
    let text = std::fs::read_to_string(&a[0]).unwrap();
    let lines: Vec<&str> = text.lines().filter(|l| a.get(2).is_none_or(|f| l.contains(f.as_str()))).collect();
    let (next, out) = (AtomicUsize::new(0), Mutex::new(std::fs::File::create(&a[1]).unwrap()));
    std::thread::scope(|s| for _ in 0..std::env::var("FILS").ok().and_then(|n| n.parse().ok()).unwrap_or(8) {
        s.spawn(|| while let Some(l) = lines.get(next.fetch_add(1, Relaxed)) {
            let r = std::panic::catch_unwind(|| game(l, &bios)).unwrap_or_else(|_| format!("{l}\tPLANTAGE\n"));
            out.lock().unwrap().write_all(r.as_bytes()).unwrap();
        });
    });
}
