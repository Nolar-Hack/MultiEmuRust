//! Ouvrir un jeu de la liste, et les codes connus pour lui.

use emu_core::cheat::parse;
use emu_core::{Core, Media, Settings};
use std::io::Read;

pub fn load(sys: &str, path: &str, bios: &str) -> Option<Box<dyn Core>> {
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

pub fn hints(codes: &str, sys: &str, name: &str) -> Vec<companion::Hint> {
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
