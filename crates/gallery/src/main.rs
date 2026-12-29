//! Banc d'essai sur de vrais jeux : `gallery DOSSIER SORTIE.png [images] [filtre]`
//!
//! Lance chaque jeu du dossier avec des appuis simulés, signale les anomalies
//! et range les captures (milieu et fin) sur des planches, 8 jeux par ligne.
//! `FILM=n` prend n captures par jeu ; `APPUIS=sauts` alterne A et toutes les
//! directions sans jamais mettre en pause, pour les jeux qui se bloquent dans un menu.
//! `APPUIS="600:start 700:a"` appuie 6 images à partir de l'image donnée.
//! `TIR="600:0.5,0.4"` vise ce point de l'image et tire 6 images.
//! `CARTE=1` montre la dernière image et la carte du compagnon.
//! `REGLAGES="sms.fm=on;sms.region=us"` change des réglages.
//! `EPREUVE=1` lance à la place l'épreuve de solidité (voir `soak.rs`).
//! Il ne lit que les jeux : rien n'est écrit à côté d'eux.

mod soak;

use emu_core::{Button, Frame, Input, Media, Pointer, Settings, System, Value};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::Read;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

thread_local! {
    static LAST_PANIC: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
}

const COLUMNS: usize = 8;
const ROWS: usize = 6;

fn read(path: &Path) -> Result<(Vec<u8>, &'static System, String), String> {
    let find = |n: &str| {
        let ext = n.rsplit('.').next()?.to_lowercase();
        systems::all().find(|s| s.info.extensions.contains(&ext.as_str()))
    };
    let e = |e: &dyn std::fmt::Display| e.to_string();
    let name = path.to_string_lossy();
    if !name.to_lowercase().ends_with(".zip") {
        return Ok((std::fs::read(path).map_err(|x| e(&x))?, find(&name).ok_or("format inconnu")?, name.into()));
    }
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path).map_err(|x| e(&x))?).map_err(|x| e(&x))?;
    for i in 0..zip.len() {
        let mut f = zip.by_index(i).map_err(|x| e(&x))?;
        let inner = f.name().map(|n| n.to_string()).unwrap_or_default();
        if let Some(s) = find(&inner) {
            let mut v = vec![];
            f.read_to_end(&mut v).map_err(|x| e(&x))?;
            return Ok((v, s, inner));
        }
    }
    Err("aucun jeu reconnu dans l'archive".into())
}

/// Start puis A pour passer les menus, puis des mouvements.
fn buttons(n: usize) -> Input {
    let mut i = Input::default();
    let down = n % 60 < 6;
    for (at, aim) in std::env::var("TIR").unwrap_or_default().split_whitespace().filter_map(|t| t.split_once(':')) {
        let at: usize = at.parse().expect("TIR=image:x,y");
        let (x, y) = aim.split_once(',').expect("TIR=image:x,y");
        // On vise un peu avant de tirer, comme un joueur.
        if (at.saturating_sub(20)..at + 20).contains(&n) {
            i.pointer = Some(Pointer { x: x.parse().unwrap(), y: y.parse().unwrap(), down: (at..at + 6).contains(&n) });
        }
    }
    let mut set = |b, on| i.pads[0].set(b, on);
    let script = std::env::var("APPUIS").unwrap_or_default();
    if script.contains(':') {
        for (at, name) in script.split_whitespace().filter_map(|t| t.split_once(':')) {
            let at: usize = at.parse().expect("APPUIS=image:bouton");
            let b = Button::ALL.into_iter().find(|b| format!("{b:?}").eq_ignore_ascii_case(name)).expect("bouton inconnu");
            if (at..at + 6).contains(&n) {
                set(b, true);
            }
        }
        return i;
    }
    if script == "sauts" {
        let dir = [Button::Right, Button::Down, Button::Left, Button::Up][n / 480 % 4];
        match n / 60 % 4 {
            0 if n < 1200 => set(Button::Start, down),
            1 | 3 => set(Button::A, down),
            _ => set(dir, true),
        }
        return i;
    }
    match n / 60 % 8 {
        1 | 5 => set(Button::Start, down),
        2 | 3 | 6 => set(Button::A, down),
        4 => set(Button::Right, true),
        7 => {
            set(Button::Right, true);
            set(Button::A, down);
        }
        _ => {}
    }
    i
}

/// Sur les consoles Sega, le bouton 1 valide et Start met en pause.
fn adapt(mut i: Input, id: &str, n: usize) -> Input {
    let p = &mut i.pads[0];
    let (a, start) = (p.pressed(Button::A), p.pressed(Button::Start));
    if matches!(id, "sms" | "gg") {
        p.set(Button::B, a && n / 60 % 2 == 0 || start && id == "sms");
        p.set(Button::A, a && n / 60 % 2 == 1);
        p.set(Button::Start, start && id == "gg");
    }
    if id == "md" {
        // Selon le jeu, valider se fait avec A, B ou C.
        p.set(Button::A, a && n / 60 % 3 == 0);
        p.set(Button::B, a && n / 60 % 3 == 1);
        p.set(Button::C, a && n / 60 % 3 == 2);
    }
    i
}

fn hash(f: &Frame) -> u64 {
    let mut h = DefaultHasher::new();
    f.pixels.hash(&mut h);
    h.finish()
}

/// Les fichiers système que la console exige.
fn firmware(system: &emu_core::System) -> Result<std::collections::BTreeMap<&'static str, Vec<u8>>, String> {
    let bios = std::env::var("BIOS").unwrap_or("/mnt/d/05-Retro/Bios".into());
    system.info.firmware.iter().filter(|f| f.required).map(|f| {
        let data = f.names.iter().find_map(|n| std::fs::read(Path::new(&bios).join(n)).ok()).ok_or(format!("bios absent : {}", f.id))?;
        Ok((f.id, data))
    }).collect()
}

struct Report {
    problems: Vec<String>,
    shots: Vec<Frame>,
}

fn play(path: &Path, frames: usize, film: usize) -> Result<Report, String> {
    let (rom, system, name) = read(path)?;
    let mut settings = Settings::with_defaults(system.info.settings);
    for (k, v) in std::env::var("REGLAGES").unwrap_or_default().split(';').filter_map(|t| t.split_once('=')) {
        let d = system.info.settings.iter().find(|d| d.key == k).ok_or(format!("réglage inconnu : {k}"))?;
        let v = [v.parse().map(Value::Bool).ok(), v.parse().map(Value::Int).ok(), Some(Value::Text(v.into()))]
            .into_iter().flatten().find_map(|v| d.sanitize(&v)).ok_or(format!("valeur refusée : {k}"))?;
        settings.0.insert(k.into(), v);
    }
    let mut media = Media { rom, name, ..Default::default() };
    media.firmware = firmware(system)?;
    let mut core = (system.load)(media, &settings)?;
    let mut f = Frame::default();
    let (mut problems, mut shots) = (vec![], vec![]);
    let (mut sound, mut last, mut changed, mut seen) = (false, 0, 0, false);
    let mut guide = std::env::var_os("CARTE").map(|_| companion::detect(core.as_ref(), "", &[]));
    for n in 0..frames {
        core.run_frame(&adapt(buttons(n), system.info.id, n), &mut f);
        if let Some(g) = guide.as_mut().filter(|_| n % 4 == 0) {
            g.update(core.as_ref(), &f);
        }
        let h = hash(&f);
        if h != last {
            (last, changed) = (h, n);
        }
        seen |= f.pixels.iter().any(|p| *p != f.pixels[0]);
        sound |= f.audio.iter().any(|s| (s[0] - f.audio[0][0]).abs() > 0.01);
        let every = (frames / film).max(1);
        if n > 0 && n % every == 0 && n / every < film {
            shots.push(Frame { width: f.width, height: f.height, pixels: f.pixels.clone(), ..Default::default() });
        }
        if n == frames / 2 {
            // Un état rechargé doit rejouer exactement la même suite.
            let state = core.save_state();
            let run = |core: &mut Box<dyn emu_core::Core>| {
                let mut g = Frame::default();
                (0..60).map(|k| {
                    core.run_frame(&adapt(buttons(n + k), system.info.id, n + k), &mut g);
                    (hash(&g), g.audio.iter().map(|s| (s[0].to_bits(), s[1].to_bits())).collect::<Vec<_>>())
                }).collect::<Vec<_>>()
            };
            let a = run(&mut core);
            core.load_state(&state)?;
            let b = run(&mut core);
            if let Some(k) = (0..60).find(|k| a[*k] != b[*k]) {
                problems.push(format!("état infidèle après {k} images ({})", if a[k].0 != b[k].0 { "image" } else { "son" }));
            }
            core.load_state(&state)?;
        }
    }
    if !seen {
        problems.push("écran vide".into());
    } else if frames - changed > 900 {
        problems.push(format!("figé depuis l'image {changed}"));
    }
    if !sound {
        problems.push("muet".into());
    }
    if let Some(g) = &guide {
        // La carte entière, réduite à la taille de l'image.
        let mut small = Frame { width: f.width, height: f.height, pixels: vec![[60, 0, 60, 255]; f.width * f.height], ..Default::default() };
        if let Some(m) = g.status().map.as_ref().map(|m| &m.image) {
            let step = (m.width.div_ceil(f.width)).max(m.height.div_ceil(f.height)).max(1);
            for y in 0..m.height / step {
                for x in 0..m.width / step {
                    let c = &m.rgba[(y * m.width + x) * step * 4..][..4];
                    if c[3] != 0 {
                        small.pixels[y * f.width + x] = [c[0], c[1], c[2], 255];
                    }
                }
            }
        }
        shots = vec![small];
        shots.insert(0, f);
        return Ok(Report { problems, shots });
    }
    shots.push(f);
    Ok(Report { problems, shots })
}

fn walk(d: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() { walk(&p, out) } else { out.push(p) }
    }
}

fn paste(img: &mut image::RgbImage, f: &Frame, x: usize, y: usize) {
    for (p, c) in f.pixels.iter().enumerate() {
        img.put_pixel((x + p % f.width) as u32, (y + p / f.width) as u32, image::Rgb([c[0], c[1], c[2]]));
    }
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let [dir, out, rest @ ..] = a.as_slice() else {
        eprintln!("gallery DOSSIER SORTIE.png [images] [filtre]");
        std::process::exit(2);
    };
    let frames = rest.first().map_or(2400, |s| s.parse().expect("nombre d'images"));
    let film = std::env::var("FILM").ok().and_then(|f| f.parse().ok()).unwrap_or(2usize).max(2);
    let mut games = vec![];
    walk(Path::new(dir), &mut games);
    games.retain(|g| rest.get(1).is_none_or(|f| g.to_string_lossy().contains(f.as_str())));
    games.sort();
    // Retient où a eu lieu le plantage, pour le rapport.
    std::panic::set_hook(Box::new(|i| {
        LAST_PANIC.set(i.location().map(|l| format!("{}:{} ", l.file(), l.line())).unwrap_or_default());
    }));
    let seed: Option<u64> = std::env::var("EPREUVE").ok().map(|v| v.parse().expect("EPREUVE=nombre"));
    let next = AtomicUsize::new(0);
    let results = Mutex::new(vec![]);
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get() * 2 / 3).max(1);
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                let Some(g) = games.get(i) else { break };
                let r = catch_unwind(AssertUnwindSafe(|| match seed {
                    Some(x) => soak::run(g, frames, x).map(|()| Report { problems: vec![], shots: vec![] }),
                    None => play(g, frames, film),
                })).unwrap_or_else(|p| {
                    let m = p.downcast_ref::<String>().cloned()
                        .or(p.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default();
                    Err(format!("PLANTAGE {}{m}", LAST_PANIC.take()))
                });
                results.lock().unwrap().push((i, r));
            });
        }
    });
    let mut results = results.into_inner().unwrap();
    results.sort_by_key(|r| r.0);
    let mut good = 0;
    for (i, r) in &results {
        let name = games[*i].file_stem().unwrap_or_default().to_string_lossy();
        let text = match r {
            Ok(r) if r.problems.is_empty() => {
                good += 1;
                continue;
            }
            Ok(r) => r.problems.join(", "),
            Err(e) => e.clone(),
        };
        println!("{:3} (planche {}, ligne {}, colonne {}) {name} : {text}", i, i / (COLUMNS * ROWS), i % (COLUMNS * ROWS) / COLUMNS + 1, i % COLUMNS + 1);
    }
    println!("{good}/{} sans anomalie", results.len());
    if seed.is_some() {
        return;
    }

    let shots = || results.iter().filter_map(|r| r.1.as_ref().ok()).flat_map(|r| &r.shots);
    let w = shots().map(|f| f.width).max().unwrap_or(1) + 4;
    let h = shots().map(|f| f.height).max().unwrap_or(1) + 2;
    if film > 2 {
        let all: Vec<&Frame> = shots().collect();
        let mut img = image::RgbImage::new((w * COLUMNS) as u32, (h * all.len().div_ceil(COLUMNS)) as u32);
        for (k, f) in all.iter().enumerate() {
            paste(&mut img, f, k % COLUMNS * w, k / COLUMNS * h);
        }
        return img.save(out).expect("écriture de la planche");
    }
    for (page, chunk) in results.chunks(COLUMNS * ROWS).enumerate() {
        let mut img = image::RgbImage::from_pixel((w * COLUMNS) as u32, (h * 2 * ROWS) as u32, image::Rgb([90, 0, 90]));
        for (k, (_, r)) in chunk.iter().enumerate() {
            for (s, f) in r.iter().flat_map(|r| &r.shots).enumerate() {
                paste(&mut img, f, k % COLUMNS * w, (k / COLUMNS * 2 + s) * h);
            }
        }
        let path = Path::new(out).with_extension(format!("{page}.png"));
        img.save(&path).expect("écriture de la planche");
    }
}
