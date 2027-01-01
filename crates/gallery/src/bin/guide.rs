//! Essai du compagnon : `guide JEU DOSSIER étape étape…`, un petit robot joue
//! et montre ce que le compagnon a compris.
//!
//! Étapes : `mash=N` (A répété), `b=N` (B répété), `wait=N`, `press=up`, `hold=up,N`,
//! `go=x,y` (Pokémon : marche en apprenant les obstacles), `shot=nom`, `attack=0`, `run`,
//! `explore=N,graine` (se promène au hasard), `wild=N` (va-et-vient jusqu'à un combat), `load=fichier`, `save=fichier`, `dump=fichier`, `print`.

use companion::{Guide, MarkKind, Order};
use emu_core::{Button, Core, Frame, Input, Media, Region, Settings};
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
            if let Some(h) = &m.hero { println!("     magie {:?}  porte {:?}", h.mp, h.worn) }
            m.moves.iter().for_each(|a| println!("     {} {} p{} {}% {}/{}", a.name, a.kind.name, a.power, a.accuracy, a.pp, a.pp_max));
        }
        if let Some(m) = &s.map { println!("carte {} : {:?}", m.title, m.marks.iter().map(|k| (k.kind, k.x as i32, k.y as i32)).collect::<Vec<_>>()) }
        s.stock.iter().filter(|s| s.title != "Équipement").for_each(|r| println!("  {} : {}", r.title, r.things.iter().map(|t| format!("{} x{}", t.name, t.count)).collect::<Vec<_>>().join(", ")));
        s.stock.iter().filter(|s| s.title == "Équipement").flat_map(|s| &s.things).for_each(|t| println!("  {} {} [{}]", if t.have { "+" } else { "-" }, t.name, t.note));
        for z in s.zones.iter().filter(|z| z.here || z.things.iter().any(|t| t.have)) {
            println!("  coffres {}{} : {}", if z.here { "(ici) " } else { "" }, z.name, z.things.iter().map(|t| format!("{}{}", if t.have { "+" } else { "-" }, t.name)).collect::<Vec<_>>().join(", "));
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
    let core = (sys.load)(Media { rom, name, firmware: std::env::var_os("BIOS").map(|p| (sys.info.firmware[0].id, std::fs::read(p).unwrap())).into_iter().collect(), ..Default::default() }, &Settings::with_defaults(sys.info.settings)).unwrap();
    // CODES : dossier des bases de codes, pour les relevés déduits.
    let title = PathBuf::from(&a[0]).file_stem().unwrap().to_string_lossy().into_owned();
    let mut hints = vec![];
    if let Some(d) = std::env::var_os("CODES") {
        let mut keep = false;
        for l in std::fs::read_to_string(PathBuf::from(d).join(format!("{}.txt", sys.info.id))).unwrap().lines() {
            if let Some(g) = companion::heading(l) {
                keep = companion::names(sys.info.id, &title).contains(&companion::key(g));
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
            // Marche au hasard, et compte les points où la vue dessinée diffère de celle du jeu : images, graine.
            "raccord" => {
                let (n, mut r) = (two().0.parse::<usize>().unwrap(), two().1.parse::<u32>().unwrap());
                let (mut kept, mut seen, mut none, mut bad, mut worst) = (0, 0, 0, 0, (0, 0));
                let mut way = Button::Up;
                for i in 0..n {
                    if i % 24 == 0 { r = r.wrapping_mul(1103515245).wrapping_add(12345); way = WAYS[(r >> 16) as usize % 4].0 }
                    b.run(Some(way), 1);
                    let Some(s) = b.guide.widen(b.core.as_ref(), &b.frame, (b.frame.width, b.frame.height), false) else { none += 1; if none % 12 == 1 { b.shot(&format!("sans{}", none / 12)) } continue };
                    if s.width == 0 { kept += 1; continue }
                    let wrong = s.rgba.chunks_exact(4).zip(&b.frame.pixels).filter(|(a, b)| a != &&b[..]).count();
                    seen += 1;
                    if i % 8 == 0 { b.guide.widen(b.core.as_ref(), &b.frame, (640, 360), true); }
                    if wrong * 19 > b.frame.pixels.len() { bad += 1 }
                    if wrong > worst.0 { worst = (wrong, b.tick); b.shot("pire"); b.png("pire-large.png", s.width, s.height, &s.rgba) }
                }
                println!("raccord : {seen} vues, {kept} gardées, {none} sans vue, {bad} mal placées, pire {} points à {} ; {:?}", worst.0, worst.1, b.at());
            }
            // Vue élargie : nom, largeur, hauteur.
            "wide" => {
                let p: Vec<&str> = v.split(',').collect();
                let start = std::time::Instant::now();
                let seen = b.guide.widen(b.core.as_ref(), &b.frame, (p[1].parse().unwrap(), p[2].parse().unwrap()), p.len() > 3);
                println!("vue {} : {:?}, {:?}", p[0], seen.as_ref().map(|s| (s.width, s.height)), start.elapsed());
                if let Some(s) = seen { b.png(&format!("{}-large.png", p[0]), s.width, s.height, &s.rgba) }
            }
            // Comme l'application, une vue par image, en passant les textes avec B, ou A, ou sans rien presser, ou en marchant : nom, images, pas entre deux photos.
            "film" => {
                let p: Vec<&str> = v.split(',').collect();
                let (n, step) = (p[1].parse::<usize>().unwrap(), p[2].parse::<usize>().unwrap());
                let (mut last, mut none, mut slow, mut sum) = (None, 0, std::time::Duration::ZERO, std::time::Duration::ZERO);
                for i in 0..n {
                    b.run(match p.get(3) { Some(&"m") => Some(if i / 20 % 2 == 0 { Button::Left } else { Button::Right }), _ if i % 20 > 3 => None, None => Some(Button::B), Some(&"a") => Some(Button::A), _ => None }, 1);
                    let start = std::time::Instant::now();
                    match b.guide.widen(b.core.as_ref(), &b.frame, (640, 360), true) { Some(s) if s.width == 0 => {} s => { none += s.is_none() as u32; last = s } }
                    slow = slow.max(start.elapsed());
                    sum += start.elapsed();
                    if i % step == 0 && let Some(s) = &last { b.png(&format!("{}{:02}-large.png", p[0], i / step), s.width, s.height, &s.rgba) }
                }
                println!("film {} : {none} images sans vue sur {n}, en moyenne {:?}, la plus lente {slow:?}", p[0], sum / n as u32);
            }
            // Toute la mémoire vive, puis la sauvegarde.
            "dump" => { std::fs::write(b.out.join(v), [Region::Ram, Region::SaveRam, Region::High, Region::Vram].map(|r| b.core.memory(r).to_vec()).concat()).unwrap() }
            "print" => b.print(),
            "attack" => { b.guide.order(Order::Attack(v.parse().unwrap())); b.run(None, 90) }
            "run" => { b.guide.order(Order::Run); b.run(None, 90) }
            // Passe les textes jusqu'au menu de combat.
            "ready" => for _ in 0..80 {
                if b.guide.status().battle.as_ref().is_some_and(|b| b.ready || b.choose) { break }
                b.run(None, 30);
                if b.guide.status().battle.as_ref().is_none_or(|b| !b.ready) { b.run(Some(Button::A), 4) }
            },
            "switch" => { b.guide.order(Order::Switch(v.parse().unwrap())); b.run(None, 420) }
            "item" => {
                let i = b.guide.status().bag.iter().position(|x| x.0.trim() == v).expect("objet absent");
                b.guide.order(Order::Item(i));
                b.run(None, 700);
            }
            // Case relative au joueur, comme si on touchait la carte.
            "walk" => {
                let s = b.guide.status();
                let m = s.map.as_ref().unwrap().marks.iter().find(|m| m.kind == MarkKind::Player).unwrap();
                let (x, y): (i32, i32) = (two().0.parse().unwrap(), two().1.parse().unwrap());
                let to = (m.x as i32 + x * 16, m.y as i32 + y * 16);
                b.guide.order(Order::Go(to.0, to.1));
                b.run(None, 1200);
            }
            "pick" => {
                let (i, on) = (two().0.parse().unwrap(), button(two().1));
                b.guide.order(Order::Pick(i, on));
                b.run(None, 400);
                println!("{:?}", b.guide.status().picks);
            }
            // `poke=adresse:octets` : écrit en mémoire pendant une image.
            // `force` garde la valeur au lieu de l'écrire une seule fois.
            "poke" | "force" => {
                let (at, bytes) = v.split_once(':').unwrap();
                let at = u32::from_str_radix(at, 16).unwrap();
                let list: Vec<_> = (0..bytes.len() / 2).map(|i| emu_core::cheat::Patch {
                    addr: at + i as u32, value: u16::from_str_radix(&bytes[i * 2..i * 2 + 2], 16).unwrap(), compare: None, wide: false,
                }).collect();
                b.core.set_cheats(&list);
                b.run(None, 1);
                if k != "force" { b.core.set_cheats(&[]) }
                b.run(None, 8);
            }
            // `peek=adresse,octets` : montre la mémoire. `give=objet,nombre,poche` : garnit un sac de GBA, poche en décalage.
            "peek" => {
                let (at, n) = (u32::from_str_radix(two().0, 16).unwrap(), two().1.parse::<usize>().unwrap());
                let m = b.core.memory(if at >> 24 == 3 { emu_core::Region::High } else { emu_core::Region::Ram });
                println!("[{}] {at:X} : {:02x?}", b.tick, &m[at as usize & (m.len() - 1)..][..n]);
            }
            "give" => {
                let n: Vec<u32> = v.split(',').map(|x| u32::from_str_radix(x, 16).unwrap()).collect();
                let [item, count, pocket, pointer, key] = n[..] else { panic!("objet,nombre,poche,pointeur,clé") };
                let word = |r, a: u32| { let m = b.core.memory(r); u32::from_le_bytes(m[a as usize & (m.len() - 1)..][..4].try_into().unwrap()) };
                let (one, two) = (word(emu_core::Region::High, pointer), word(emu_core::Region::High, pointer + 4));
                let code = word(emu_core::Region::Ram, two + key) as u16;
                let list: Vec<_> = [(0, item as u16), (2, count as u16 ^ code)].map(|(o, v)| emu_core::cheat::Patch { addr: one + pocket + o, value: v, compare: None, wide: true }).into();
                b.core.set_cheats(&list);
                b.run(None, 1);
                b.core.set_cheats(&[]);
                b.run(None, 8);
            }
            // GBA : double le premier Pokémon de l'équipe, sous un autre numéro.
            "clone" => {
                let at = u32::from_str_radix(v, 16).unwrap();
                let mut d = b.core.memory(emu_core::Region::Ram)[at as usize & 0x3FFFF..][..100].to_vec();
                let word = |d: &[u8], i: usize| u32::from_le_bytes(d[i..i + 4].try_into().unwrap());
                let (id, owner) = (word(&d, 0), word(&d, 4));
                let new = id.wrapping_add(24);
                d[..4].copy_from_slice(&new.to_le_bytes());
                d[4..8].copy_from_slice(&(owner ^ id ^ new).to_le_bytes());
                d[8] = 0xBC;
                let list: Vec<_> = d.iter().enumerate().map(|(i, v)| emu_core::cheat::Patch { addr: at + 100 + i as u32, value: *v as u16, compare: None, wide: false }).collect();
                b.core.set_cheats(&list);
                b.run(None, 1);
                b.core.set_cheats(&[]);
            }
            "srm" => { let d = std::fs::read(v).unwrap(); b.core.load_save_ram(&d) }
            "dex" => {
                let s = b.guide.status();
                println!("pris {} vus {} sur {}", s.dex.iter().filter(|e| e.caught).count(), s.dex.iter().filter(|e| e.seen).count(), s.dex.len());
                println!("pris : {}", s.dex.iter().filter(|e| e.caught).map(|e| e.name.as_str()).collect::<Vec<_>>().join(", "));
                println!("ici : {:?}", s.wild.iter().map(|w| format!("{} {} {} {}-{} {}%", s.dex[w.number as usize - 1].name, w.how, w.when, w.low, w.high, w.chance)).collect::<Vec<_>>());
                for n in v.split(',').filter_map(|n| n.parse().ok()) {
                    let x = b.guide.species(b.core.as_ref(), n).unwrap();
                    println!("{} {:?} de {:?} vers {:?} {:?}", s.dex[n as usize - 1].name, x.types.iter().map(|t| t.name).collect::<Vec<_>>(), x.from, x.evolves, x.stats);
                    x.places.iter().take(6).for_each(|p| println!("    {} : {} {} {}-{} {}%", p.0, p.1.how, p.1.when, p.1.low, p.1.high, p.1.chance));
                    let p = b.guide.portrait(b.core.as_ref(), n);
                    println!("    dessin {:?}", p.map(|p| (p.width, p.height)));
                }
            }
            "wild" => for i in 0..v.parse::<usize>().unwrap() {
                if b.guide.status().battle.is_some() { break }
                b.run(Some([Button::Left, Button::Right][i / 2 % 2]), 20);
                b.run(None, 6);
            }
            // Se promène au hasard et parle à tout le monde : `explore=images,graine`.
            "explore" => {
                let (end, mut seed) = (b.tick + two().0.parse::<usize>().unwrap(), two().1.parse::<u32>().unwrap() | 1);
                while b.tick < end {
                    seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                    let r = seed >> 16;
                    // Garde le même cap la moitié du temps : un couloir se traverse.
                    b.run(Some(WAYS[(if r & 1 == 0 { b.tick / 900 } else { r as usize >> 1 }) % 4].0), 20 + (r as usize >> 4) % 70);
                    b.mash(if r & 0x700 == 0 { Button::B } else { Button::A }, 60);
                }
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
