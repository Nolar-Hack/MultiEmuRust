//! Vitesse des cœurs : `vitesse JEU.zip [images]`, sans affichage ni son.
//! Garde la meilleure de cinq mesures, la moins gênée par le reste de l'ordinateur.

use emu_core::{Button, Frame, Input, Media, Settings};
use std::io::Read;
use std::time::Instant;

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let n: u32 = a.get(1).map_or(600, |v| v.parse().unwrap());
    let mut zip = zip::ZipArchive::new(std::fs::File::open(&a[0]).unwrap()).unwrap();
    let mut f = zip.by_index(0).unwrap();
    let name = f.name().unwrap().to_string();
    let mut rom = vec![];
    f.read_to_end(&mut rom).unwrap();
    let ext = name.rsplit('.').next().unwrap().to_lowercase();
    let sys = systems::all().find(|s| s.info.extensions.contains(&ext.as_str())).unwrap();
    let firmware = std::env::var_os("BIOS").filter(|_| !sys.info.firmware.is_empty()).map(|p| (sys.info.firmware[0].id, std::fs::read(p).unwrap()));
    let mut core = (sys.load)(Media { rom, name, firmware: firmware.into_iter().collect(), ..Default::default() }, &Settings::with_defaults(sys.info.settings)).unwrap();
    let mut out = Frame::default();
    for i in 0..1500 {
        let mut p = Input::default();
        p.pads[0].set(Button::Start, i % 60 < 5);
        core.run_frame(&p, &mut out);
    }
    let s = core.save_state();
    let best = (0..5).map(|_| {
        core.load_state(&s).unwrap();
        let t = Instant::now();
        (0..n).for_each(|_| core.run_frame(&Input::default(), &mut out));
        t.elapsed().as_secs_f64()
    }).fold(f64::MAX, f64::min);
    println!("{:.0} images/s", n as f64 / best);
}
