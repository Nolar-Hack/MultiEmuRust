//! Épreuve de solidité : `EPREUVE=graine gallery DOSSIER x IMAGES`
//!
//! Appuis et réglages au hasard, états et sauvegardes abîmés, jeux tronqués.
//! Rien ne doit planter, se bloquer, ni donner un état infidèle.

use crate::{hash, read};
use emu_core::{Button, Core, Frame, Input, Kind, Media, Pointer, SettingDef, Settings, Value};
use std::path::Path;
use std::time::{Duration, Instant};

pub struct Rng(pub u64);

impl Rng {
    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() >> 16) as usize % n.max(1)
    }
    fn unit(&mut self) -> f32 {
        self.below(10001) as f32 / 10000.0
    }
}

fn random_input(r: &mut Rng, old: &Input) -> Input {
    let mut i = *old;
    for p in 0..2 {
        for b in Button::ALL {
            // Les touches restent enfoncées un moment, comme sous un vrai doigt.
            if r.below(if b == Button::Start { 150 } else { 25 }) == 0 {
                i.pads[p].set(b, !old.pads[p].pressed(b));
            }
        }
    }
    if r.below(30) == 0 {
        i.stick = [r.unit() * 2.0 - 1.0, r.unit() * 2.0 - 1.0];
        i.pointer = (r.below(4) > 0).then(|| Pointer { x: r.unit(), y: r.unit(), down: r.below(2) == 0 });
    }
    i
}

fn random_value(r: &mut Rng, d: &SettingDef) -> Value {
    match d.kind {
        Kind::Bool(_) => Value::Bool(r.below(2) == 0),
        Kind::Int { min, max, .. } => Value::Int(min + r.below((max - min + 1) as usize) as i64),
        Kind::Float { min, max, .. } => Value::Float(min + (max - min) * r.unit() as f64),
        Kind::Choice(c) => Value::Text(c[r.below(c.len())].0.into()),
        Kind::Color(_) => Value::Text(format!("#{:06x}", r.next() & 0xFF_FFFF)),
        Kind::Path(_) | Kind::Bind(_) => d.default(),
    }
}

/// Fait tourner le cœur en refusant une image vide ou interminable.
fn step(core: &mut dyn Core, i: &Input, f: &mut Frame) -> Result<(), String> {
    let t = Instant::now();
    core.run_frame(i, f);
    if t.elapsed() > Duration::from_secs(2) {
        return Err("image interminable".into());
    }
    if f.pixels.len() != f.width * f.height || f.pixels.is_empty() {
        return Err(format!("image de {}x{} avec {} pixels", f.width, f.height, f.pixels.len()));
    }
    if f.audio.is_empty() || f.audio.iter().flatten().any(|s| !s.is_finite() || s.abs() > 8.0) {
        return Err(format!("son anormal, {} échantillons", f.audio.len()));
    }
    Ok(())
}

pub fn run(path: &Path, frames: usize, seed: u64) -> Result<(), String> {
    let (rom, system, name) = read(path)?;
    let mut r = Rng(seed ^ hash_name(&name) | 1);
    let defaults = Settings::with_defaults(system.info.settings);
    let firmware = crate::firmware(system)?;
    let load = |rom: Vec<u8>, s: &Settings| (system.load)(Media { rom, name: name.clone(), firmware: firmware.clone(), ..Default::default() }, s);
    let mut f = Frame::default();

    // Longue partie, réglages changés en route.
    let mut core = load(rom.clone(), &defaults)?;
    let (mut input, mut s) = (Input::default(), defaults.clone());
    for n in 0..frames {
        input = random_input(&mut r, &input);
        if n % 97 == 96 {
            let d = &system.info.settings[r.below(system.info.settings.len())];
            s.0.insert(d.key.into(), random_value(&mut r, d));
            core.configure(&s);
        }
        if n % 1500 == 1499 {
            core.reset();
        }
        step(core.as_mut(), &input, &mut f).map_err(|e| format!("image {n} : {e}"))?;
        if n % 500 == 250 {
            // La rémanence garde l'image précédente, qui ne fait pas partie de la console.
            let mut plain = s.clone();
            plain.0.iter_mut().filter(|(k, _)| k.ends_with(".ghosting")).for_each(|(_, v)| *v = Value::Int(0));
            core.configure(&plain);
            let state = core.save_state();
            let mut after = vec![];
            for _ in 0..2 {
                let mut g = Frame::default();
                for _ in 0..20 {
                    step(core.as_mut(), &input, &mut g)?;
                }
                after.push((hash(&g), g.audio.iter().flatten().map(|v| v.to_bits()).collect::<Vec<_>>()));
                core.load_state(&state).map_err(|e| format!("état refusé : {e}"))?;
            }
            if after[0] != after[1] {
                return Err(format!("état infidèle à l'image {n}"));
            }
            core.configure(&s);
        }
    }

    // États abîmés : refusés ou non, la console doit continuer de tourner.
    let good = core.save_state();
    for k in 0..40 {
        let mut bad = good.clone();
        match k % 4 {
            0 => bad.truncate(r.below(bad.len())),
            1 => bad.extend([0; 7]),
            _ => for _ in 0..1 << r.below(12) {
                let i = 8 + r.below(bad.len() - 8);
                bad[i] = r.next() as u8;
            },
        }
        let ok = core.load_state(&bad).is_ok();
        if ok && k % 4 < 2 {
            return Err("état tronqué accepté".into());
        }
        for _ in 0..4 {
            step(core.as_mut(), &input, &mut f).map_err(|e| format!("après un état abîmé : {e}"))?;
        }
        core.load_state(&good).map_err(|e| format!("ne se remet pas d'un état abîmé : {e}"))?;
    }

    // Sauvegardes et jeux abîmés, réglages au hasard dès le départ.
    for k in 0..6 {
        let s = Settings(system.info.settings.iter().map(|d| (d.key.to_string(), random_value(&mut r, d))).collect());
        let mut bad = rom.clone();
        if k % 2 == 0 {
            bad.truncate(r.below(bad.len()));
        } else {
            for _ in 0..200 {
                let i = r.below(bad.len());
                bad[i] = r.next() as u8;
            }
        }
        let Ok(mut core) = load(bad, &s) else { continue };
        let save: Vec<u8> = (0..[0, 1, 47, 512, 8192, 40000][r.below(6)]).map(|_| r.next() as u8).collect();
        core.load_save_ram(&save);
        for _ in 0..40 {
            input = random_input(&mut r, &input);
            step(core.as_mut(), &input, &mut f).map_err(|e| format!("jeu abîmé : {e}"))?;
        }
        core.save_ram();
    }
    Ok(())
}

fn hash_name(n: &str) -> u64 {
    n.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3))
}
