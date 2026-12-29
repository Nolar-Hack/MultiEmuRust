//! Essai du compagnon : `guide JEU DOSSIER étape étape…`, un petit robot joue
//! et montre ce que le compagnon a compris.
//!
//! Étapes : `mash=N` (A répété), `b=N` (B répété), `wait=N`, `press=up`, `hold=up,N`,
//! `go=x,y` (Pokémon : marche en apprenant les obstacles), `shot=nom`, `attack=0`, `run`,
//! `wild=N` (va-et-vient jusqu'à un combat), `load=fichier`, `save=fichier`, `print`.

use companion::{Guide, MarkKind, Order};
use emu_core::{Button, Core, Frame, Input, Media, Settings};
use std::collections::{HashSet, VecDeque};
use std::io::Read;
use std::path::PathBuf;

struct Bot { core: Box<dyn Core>, guide: Box<dyn Guide>, frame: Frame, tick: usize, out: PathBuf, walls: HashSet<(String, i32, i32, usize)> }

const WAYS: [(Button, i32, i32); 4] = [(Button::Up, 0, -1), (Button::Down, 0, 1), (Button::Left, -1, 0), (Button::Right, 1, 0)];

impl Bot {
    fn run(&mut self, b: Option<Button>, n: usize) {
        for _ in 0..n {
            let mut i = Input::default();
            b.iter().for_each(|b| i.pads[0].set(*b, true));
            self.guide.drive(self.core.as_ref(), &mut i.pads[0]);
            self.core.run_frame(&i, &mut self.frame);
            self.tick += 1;
            if self.core.take_shake() && self.tick % 10 == 0 {
                println!("[{}] moteur", self.tick);
            }
            if self.tick % 4 == 0 {
                if self.guide.hit(self.core.as_ref()) {
                    println!("[{}] touché", self.tick);
                }
                self.guide.update(self.core.as_ref(), &self.frame);
            }
        }
    }
    fn mash(&mut self, b: Button, n: usize) {
        for _ in 0..n / 20 {
            self.run(Some(b), 4);
            self.run(None, 16);
        }
    }
    fn at(&self) -> Option<(String, i32, i32)> {
        let m = self.guide.status().map.as_ref()?;
        let p = m.marks.iter().find(|m| m.kind == MarkKind::Player)?;
        let off = if self.core.info().id == "gba" { 16 } else { 96 };
        Some((format!("{} {:x}", m.title, m.image.rgba.iter().fold(7u32, |h, b| h.wrapping_mul(31).wrapping_add(*b as u32))), (p.x as i32 - off) >> 4, (p.y as i32 - off) >> 4))
    }
    fn go(&mut self, to: (i32, i32)) {
        let mut last: Option<(i32, i32)> = None;
        for _ in 0..400 {
            let Some((map, x, y)) = self.at() else { return self.mash(Button::A, 60) };
            // Un saut de position : une porte a mené ailleurs.
            let jump = last.replace((x, y)).is_some_and(|l| (l.0 - x).abs() + (l.1 - y).abs() > 2);
            if jump || (x, y) == to || self.guide.status().battle.is_some() {
                return;
            }
            // Plus court chemin connu ; ce qui n'a pas été essayé est supposé libre.
            let mut queue = VecDeque::from([(to.0, to.1)]);
            let mut dist = std::collections::HashMap::from([(to, 0)]);
            while let Some(p) = queue.pop_front() {
                for (w, (_, dx, dy)) in WAYS.iter().enumerate() {
                    let q = (p.0 - dx, p.1 - dy);
                    if (-1..80).contains(&q.0) && (-1..80).contains(&q.1) && !dist.contains_key(&q) && !self.walls.contains(&(map.clone(), q.0, q.1, w)) {
                        dist.insert(q, dist[&p] + 1);
                        queue.push_back(q);
                    }
                }
            }
            let Some(w) = (0..4).filter(|w| !self.walls.contains(&(map.clone(), x, y, *w)))
                .filter_map(|w| Some((dist.get(&(x + WAYS[w].1, y + WAYS[w].2))?, w))).min().map(|p| p.1) else {
                println!("bloqué en {x},{y}");
                return;
            };
            self.run(Some(WAYS[w].0), 14);
            self.run(None, 14);
            if self.at() == Some((map.clone(), x, y)) {
                // Un texte bloque peut-être : on le passe avant de croire à un mur.
                self.mash(Button::B, 60);
                self.run(Some(WAYS[w].0), 20);
                self.run(None, 20);
                if self.at() == Some((map.clone(), x, y)) {
                    self.walls.insert((map, x, y, w));
                }
            }
        }
    }
    fn png(&self, name: &str, w: usize, h: usize, rgba: &[u8]) {
        image::save_buffer(self.out.join(name), rgba, w as u32, h as u32, image::ColorType::Rgba8).unwrap();
    }
    fn shot(&self, name: &str) {
        let px: Vec<u8> = self.frame.pixels.iter().flatten().copied().collect();
        self.png(&format!("{name}-ecran.png"), self.frame.width, self.frame.height, &px);
        let s = self.guide.status();
        if let Some(m) = &s.map {
            self.png(&format!("{name}-carte.png"), m.image.width, m.image.height, &m.image.rgba);
        }
        for (i, p) in s.team.iter().chain(s.battle.iter().map(|b| &b.enemy)).enumerate() {
            if let Some(p) = &p.picture {
                self.png(&format!("{name}-{i}.png"), p.width, p.height, &p.rgba);
            }
        }
    }
    fn print(&self) {
        let s = self.guide.status();
        println!("[{}] position {:?}", self.tick, self.at());
        s.facts.iter().for_each(|f| print!("{} : {}  ", f.label, f.value));
        println!("\nsac : {:?}", s.bag);
        for m in &s.team {
            println!("  {} ({}) N.{} {}/{} {:?} {:?}", m.name, m.species, m.level, m.hp, m.hp_max, m.status, m.types.iter().map(|t| t.name).collect::<Vec<_>>());
            m.moves.iter().for_each(|a| println!("     {} {} p{} {}% {}/{}", a.name, a.kind.name, a.power, a.accuracy, a.pp, a.pp_max));
        }
        if let Some(b) = &s.battle {
            println!("  combat (prêt : {}, dresseur : {}) contre {} N.{} {}/{}, faible : {:?}", b.ready, b.trainer, b.enemy.name, b.enemy.level, b.enemy.hp, b.enemy.hp_max, b.enemy.weak.iter().map(|w| (w.0.name, w.1)).collect::<Vec<_>>());
            b.mine.moves.iter().for_each(|a| println!("     {} effet {:?}", a.name, a.effect));
        }
    }
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let mut zip = zip::ZipArchive::new(std::fs::File::open(&a[0]).unwrap()).unwrap();
    let mut f = zip.by_index(0).unwrap();
    let name = f.name().unwrap().to_string();
    let mut rom = vec![];
    f.read_to_end(&mut rom).unwrap();
    let ext = name.rsplit('.').next().unwrap().to_lowercase();
    let sys = systems::all().find(|s| s.info.extensions.contains(&ext.as_str())).unwrap();
    let core = (sys.load)(Media { rom, name, firmware: std::env::var_os("BIOS").map(|p| (sys.info.firmware[0].id, std::fs::read(p).unwrap())).into_iter().collect() }, &Settings::with_defaults(sys.info.settings)).unwrap();
    // CODES : dossier des bases de codes, pour les relevés déduits.
    let title = PathBuf::from(&a[0]).file_stem().unwrap().to_string_lossy().into_owned();
    let mut hints = vec![];
    if let Some(d) = std::env::var_os("CODES") {
        let mut keep = false;
        for l in std::fs::read_to_string(PathBuf::from(d).join(format!("{}.txt", sys.info.id))).unwrap().lines() {
            if let Some(g) = l.strip_prefix('#') {
                keep = companion::key(g) == companion::key(&title);
            } else if keep && let Some((n, c)) = l.split_once('\t') && let Ok(patches) = emu_core::cheat::parse(sys.info.id, c) {
                hints.push(companion::Hint { name: n.into(), patches });
            }
        }
    }
    let guide = companion::detect(core.as_ref(), &title, &hints);
    let out = PathBuf::from(&a[1]);
    std::fs::create_dir_all(&out).unwrap();
    let mut b = Bot { core, guide, frame: Frame::default(), tick: 0, out, walls: HashSet::new() };
    let button = |n: &str| Button::ALL.into_iter().find(|b| format!("{b:?}").eq_ignore_ascii_case(n)).expect("bouton");
    for step in &a[2..] {
        if std::env::var_os("TRACE").is_some() { println!("[{}] {step} : {:?}", b.tick, b.at()) }
        let (k, v) = step.split_once('=').unwrap_or((step, ""));
        let two = || v.split_once(',').expect("deux valeurs");
        match k {
            "mash" => b.mash(Button::A, v.parse().unwrap()),
            "b" => b.mash(Button::B, v.parse().unwrap()),
            "wait" => b.run(None, v.parse().unwrap()),
            "press" => { b.run(Some(button(v)), 8); b.run(None, 24) }
            "hold" => b.run(Some(button(two().0)), two().1.parse().unwrap()),
            "go" => b.go((two().0.parse().unwrap(), two().1.parse().unwrap())),
            "shot" => b.shot(v),
            "print" => b.print(),
            "attack" => { b.guide.order(Order::Attack(v.parse().unwrap())); b.run(None, 90) }
            "run" => { b.guide.order(Order::Run); b.run(None, 90) }
            "wild" => for i in 0..v.parse::<usize>().unwrap() {
                if b.guide.status().battle.is_some() { break }
                b.run(Some([Button::Left, Button::Right][i / 2 % 2]), 20);
                b.run(None, 6);
            }
            // Course vers la droite avec des sauts.
            "play" => for i in 0..v.parse::<usize>().unwrap() {
                let mut p = Input::default();
                p.pads[0].set(Button::Right, i % 400 < 370);
                p.pads[0].set(Button::Left, i % 400 >= 370);
                p.pads[0].set(Button::A, i % 50 < 28);
                b.core.run_frame(&p, &mut b.frame);
                b.tick += 1;
                if b.tick % 4 == 0 { b.guide.update(b.core.as_ref(), &b.frame) }
            },
            "save" => { let s = b.core.save_state(); std::fs::write(b.out.join(v), s).unwrap() }
            "load" => { let s = std::fs::read(b.out.join(v)).unwrap(); b.core.load_state(&s).unwrap(); b.run(None, 30) }
            _ => panic!("étape inconnue : {step}"),
        }
    }
}
