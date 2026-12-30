//! Contrôle de ce que l'accueil annonce d'un jeu avant de l'ouvrir.
//! `CODES=dossier des .txt annonce <liste>` : une ligne « console<tab>jeu<tab>fichier » par jeu ;
//! écrit ceux dont l'annonce diffère de ce que le compagnon reconnaît une fois le jeu ouvert.

use std::collections::BTreeMap;
use std::io::Read;
use std::sync::{Mutex, atomic::{AtomicUsize, Ordering::Relaxed}};

fn rom(sys: &str, path: &str) -> Option<(Vec<u8>, String)> {
    let info = systems::all().find(|s| s.info.id == sys)?.info;
    let good = |n: &str| info.extensions.contains(&n.rsplit('.').next().unwrap_or("").to_lowercase().as_str());
    if !path.ends_with(".zip") { return Some((std::fs::read(path).ok()?, path.into())) }
    let mut z = zip::ZipArchive::new(std::fs::File::open(path).ok()?).ok()?;
    for i in 0..z.len() {
        let mut f = z.by_index(i).ok()?;
        let name = f.name().ok()?.to_string();
        if good(&name) {
            let mut v = vec![];
            f.read_to_end(&mut v).ok()?;
            return Some((v, name));
        }
    }
    None
}

fn main() {
    let list = std::fs::read_to_string(std::env::args().nth(1).expect("une liste de jeux")).unwrap();
    let dir = std::env::var("CODES").expect("CODES");
    let mut codes: BTreeMap<(&str, String), Vec<(String, String)>> = BTreeMap::new();
    for sys in ["gb", "gbc", "gba", "nes", "snes", "sms", "gg", "md"] {
        let mut at = String::new();
        for l in std::fs::read_to_string(format!("{dir}/{sys}.txt")).unwrap_or_default().lines() {
            if let Some(g) = companion::heading(l) { at = companion::key(g) }
            else if let Some((n, c)) = l.split_once('\t') { codes.entry((sys, at.clone())).or_default().push((n.into(), c.into())) }
        }
    }
    let lines: Vec<&str> = list.lines().collect();
    let (next, count) = (AtomicUsize::new(0), Mutex::new(BTreeMap::<String, [usize; 4]>::new()));
    std::thread::scope(|s| for _ in 0..12 {
        s.spawn(|| while let Some(l) = lines.get(next.fetch_add(1, Relaxed)) {
            let [sys, name, path] = l.split('\t').collect::<Vec<_>>()[..] else { continue };
            let want = companion::names(sys, name);
            let from = match sys { "gb" => vec!["gb", "gbc"], "gbc" => vec!["gbc", "gb"], s => vec![s] };
            let hints: Vec<_> = from.iter().flat_map(|s| codes.iter().filter(|(k, _)| k.0 == *s && want.contains(&k.1)).flat_map(|k| k.1))
                .filter_map(|(n, c)| Some(companion::Hint { name: n.clone(), patches: emu_core::cheat::parse(sys, c).ok()? })).collect();
            let said: Vec<_> = companion::foresee(sys, name, &hints).into_iter().map(|o| o.0).collect();
            let r = std::panic::catch_unwind(|| {
                let system = systems::all().find(|s| s.info.id == sys)?;
                let (data, file) = rom(sys, path)?;
                let firmware = system.info.firmware.iter().map(|w| (w.id, vec![0; w.size])).collect();
                let set = emu_core::Settings(system.info.settings.iter().map(|d| (d.key.to_string(), d.default())).collect());
                let core = (system.load)(emu_core::Media { rom: data, name: file, firmware, ..Default::default() }, &set).ok()?;
                Some(companion::offered(&*core, name, &hints).into_iter().map(|o| o.0).collect::<Vec<_>>())
            }).ok().flatten();
            let Some(real) = r else { println!("{sys}\t{name}\tILLISIBLE"); continue };
            let (more, less): (Vec<_>, Vec<_>) = (said.iter().filter(|x| !real.contains(x)).collect(), real.iter().filter(|x| !said.contains(x)).collect());
            let mut all = count.lock().unwrap();
            let c = all.entry(sys.into()).or_default();
            // Jeux ; annoncés ; promis à tort ; plus riches que promis.
            c[0] += 1; c[1] += !said.is_empty() as usize; c[2] += !more.is_empty() as usize; c[3] += !less.is_empty() as usize;
            if !more.is_empty() || !less.is_empty() { println!("{sys}\t{name}\ten trop {more:?}\ten moins {less:?}") }
        });
    });
    for (s, c) in count.into_inner().unwrap() { println!("== {s} : {} jeux, {} annoncés, {} promis à tort, {} plus riches que promis", c[0], c[1], c[2], c[3]) }
}
