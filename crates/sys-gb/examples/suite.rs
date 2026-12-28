//! Banc de compatibilité : `cargo run --release -p sys-gb --example suite -- DOSSIER [dmg|cgb] [filtre]`
//! DOSSIER est l'archive décompressée de https://github.com/c-sp/game-boy-test-roms

use emu_core::{Core, Frame, Input, Media, Settings, Value};
use std::path::{Path, PathBuf};
use sys_gb::{Gb, SYSTEMS};

fn walk(d: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(d) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            walk(&p, out);
        } else if p.extension().is_some_and(|x| x == "gb" || x == "gbc") {
            out.push(p);
        }
    }
}

fn boot(rom: &Path, model: &str) -> Result<Gb, String> {
    let mut s = Settings::with_defaults(SYSTEMS[0].info.settings);
    for (k, v) in [("gb.model", model), ("gb.palette", "grey")] {
        s.0.insert(k.into(), Value::Text(v.into()));
    }
    s.0.insert("gb.lcd_colors".into(), Value::Int(0));
    let media = Media { rom: std::fs::read(rom).unwrap(), ..Default::default() };
    Gb::new(SYSTEMS[0].info, media, &s)
}

/// Compare à l'image de référence, au 5 bits près.
fn same_image(f: &Frame, png: &Path) -> bool {
    let mut d = png::Decoder::new(std::fs::File::open(png).unwrap());
    d.set_transformations(png::Transformations::normalize_to_color8());
    let mut r = d.read_info().unwrap();
    let mut buf = vec![0; r.output_buffer_size()];
    let i = r.next_frame(&mut buf).unwrap();
    let n = i.color_type.samples();
    f.pixels.iter().zip(buf.chunks(n)).all(|(a, b)| {
        (0..3).all(|c| a[c] >> 3 == b[if n < 3 { 0 } else { c }] >> 3)
    })
}

fn verdict(p: &Path, model: &str) -> Result<bool, String> {
    let mut gb = boot(p, model)?;
    let mut f = Frame::default();
    let blargg = p.to_string_lossy().contains("blargg");
    let name = p.file_stem().unwrap().to_string_lossy().to_string();
    let png = [format!("{name}.png"), format!("{name}-{model}.png"), format!("{name}-dmg-cgb.png")]
        .iter().map(|n| p.with_file_name(n)).find(|p| p.exists());
    let max = if blargg { 60 * 60 } else { 60 * 15 };
    for n in 0..max {
        gb.run_frame(&Input::default(), &mut f);
        if n % 30 != 29 {
            continue;
        }
        if blargg {
            let t = String::from_utf8_lossy(&gb.hw.serial_out).to_string();
            if t.contains("Passed") { return Ok(true) }
            if t.contains("Failed") { return Ok(false) }
            let r = &gb.hw.cart.ram;
            if r.len() > 4 && r[1..4] == [0xDE, 0xB0, 0x61] && r[0] != 0x80 {
                return Ok(r[0] == 0);
            }
        }
        if let Some(p) = &png {
            if same_image(&f, p) { return Ok(true) }
        } else if !blargg && gb.cpu.r[0] == 3 && gb.cpu.r[..6] == [3, 5, 8, 13, 21, 34] {
            return Ok(true);
        }
    }
    if std::env::var_os("V").is_some() {
        return Err(gb.hw.screen_text());
    }
    Ok(false)
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let model = a.get(1).map_or("dmg", |s| s);
    let mut roms = vec![];
    walk(Path::new(&a[0]), &mut roms);
    roms.sort();
    roms.retain(|r| a.get(2).is_none_or(|f| r.to_string_lossy().contains(f.as_str())));
    // On laisse quelques cœurs libres pour le reste de la machine.
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get() * 2 / 3).max(1);
    let next = std::sync::atomic::AtomicUsize::new(0);
    let results = std::sync::Mutex::new(vec![]);
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| {
                while let Some(r) = roms.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
                    let v = verdict(r, model);
                    results.lock().unwrap().push((r, v));
                }
            });
        }
    });
    let mut results = results.into_inner().unwrap();
    results.sort_by_key(|r| r.0);
    let ok = results.iter().filter(|r| r.1 == Ok(true)).count();
    for (r, v) in &results {
        println!("{} {}", match v { Ok(true) => "ok   ".into(), Ok(false) => "ÉCHEC".into(), Err(e) => format!("({e})") },
            r.strip_prefix(&a[0]).unwrap().display());
    }
    println!("{ok}/{}", results.len());
}
