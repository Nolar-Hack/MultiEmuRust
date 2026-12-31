//! PlayStation, d'après ares et la documentation publique de la console.

mod cd;
mod cpu;
mod chip;
mod draw;
mod gpu;
mod gte;
mod hw;
#[cfg(all(target_arch = "aarch64", target_os = "android"))]
mod jit;
mod mdec;
mod sio;
mod spu;

use cpu::Cpu;
use disc::Disc;
use emu_core::{Button, Core, Files, Firmware, Frame, Input, Kind, Media, Region, SettingDef, Settings, StateIo, System, SystemInfo, cheat::Patch, pace::Pace, persist, trim::Trim};
use hw::Hw;

static SETTINGS: [SettingDef; 11] = [
    SettingDef { key: "ps1.scale", group: "Finesse", label: "Résolution de l'image", help: "Si le jeu ralentit, baissez.",
        kind: Kind::Choice(&[("auto", "Automatique"), ("1", "×1, comme la vraie console"), ("2", "×2"), ("3", "×3"), ("4", "×4")]), restart: false },
    SettingDef { key: "ps1.chip", group: "Finesse", label: "Dessiner avec la puce graphique", help: "À l'essai. Soulage le processeur en ×2 et plus. À désactiver si l'image saccade ou a un défaut.", kind: Kind::Bool(false), restart: false },
    SettingDef { key: "ps1.steady", group: "Finesse", label: "Empêcher le décor de trembler", help: "Les jeux 3D de cette console tremblaient un peu.", kind: Kind::Bool(true), restart: false },
    SettingDef { key: "ps1.straight", group: "Finesse", label: "Empêcher les sols et murs de se tordre", help: "Demande aussi « Empêcher le décor de trembler ».", kind: Kind::Bool(true), restart: false },
    SettingDef { key: "ps1.colors", group: "Finesse", label: "Dégradés de couleurs lisses", help: "", kind: Kind::Bool(true), restart: false },
    SettingDef { key: "ps1.smooth", group: "Finesse", label: "Lisser les textures", help: "Moins de gros carrés sur les objets en 3D, mais un peu plus flou.", kind: Kind::Bool(false), restart: false },
    SettingDef { key: "ps1.wide", group: "Finesse", label: "Image élargie (jeux 3D)", help: "Montre plus de décor sur les côtés. Les textes sont étirés.", kind: Kind::Bool(false), restart: false },
    SettingDef { key: "ps1.trim", group: "Finesse", label: "Enlever les bandes noires", help: "", kind: Kind::Bool(true), restart: false },
    SettingDef { key: "ps1.logo", group: "Console", label: "Logo au démarrage", help: "Désactivé : le jeu démarre plus vite.", kind: Kind::Bool(true), restart: true },
    SettingDef { key: "ps1.pad", group: "Console", label: "Modèle de manette", help: "",
        kind: Kind::Choice(&[("dual", "Avec sticks et vibrations"), ("digital", "D'origine, sans stick")]), restart: false },
    SettingDef { key: "ps1.sticks", group: "Console", label: "Sticks", help: "À activer si les sticks ne font rien dans un jeu.",
        kind: Kind::Choice(&[("auto", "Automatique"), ("on", "Toujours activés")]), restart: false },
];

const BIOS: usize = 0x8_0000;

static INFO: SystemInfo = SystemInfo {
    id: "psx",
    name: "PlayStation",
    extensions: &["chd", "cue"],
    fps: 53_693_175.0 / (3412.5 * 263.0),
    audio_rate: 44_100.0,
    buttons: &[
        Button::Up, Button::Down, Button::Left, Button::Right, Button::B, Button::A, Button::Y, Button::X,
        Button::L, Button::R, Button::L2, Button::R2, Button::Select, Button::Start, Button::L3, Button::R3,
    ],
    settings: &SETTINGS,
    // Un seul suffit : chacun fait tourner les jeux de tous les pays.
    firmware: &[
        Firmware { id: "us", names: &["scph5501.bin", "scph7001.bin", "scph7501.bin", "scph1001.bin", "scph101.bin"], size: BIOS, required: false },
        Firmware { id: "eu", names: &["scph5502.bin", "scph7502.bin", "scph5552.bin", "scph1002.bin", "scph102.bin"], size: BIOS, required: false },
        Firmware { id: "jp", names: &["scph5500.bin", "scph7000.bin", "scph7500.bin", "scph1000.bin", "scph100.bin"], size: BIOS, required: false },
    ],
};

pub static SYSTEMS: [System; 1] = [System { info: &INFO, load: |m, s| Ok(Box::new(Ps1::new(m, s)?)) }];

/// Boutons de la console, dans l'ordre où la manette les envoie.
static KEYS: [Button; 16] = [
    Button::Select, Button::L3, Button::R3, Button::Start, Button::Up, Button::Right, Button::Down, Button::Left,
    Button::L2, Button::R2, Button::L, Button::R, Button::X, Button::A, Button::B, Button::Y,
];

/// Adresse du menu de la console, atteinte une fois le logo prêt.
const SHELL: u32 = 0x8003_0000;

pub struct Ps1 {
    cpu: Cpu,
    hw: Hw,
    /// Il reste à guetter l'arrivée au menu : pour le passer, ou pour lancer un programme.
    watch: bool,
    logo: bool,
    program: Vec<u8>,
    pal: bool,
    dual: bool,
    always: bool,
    /// Parasite Eve n'écoute plus la croix dès que la manette a des sticks : elle fait aussi le stick.
    cross: bool,
    /// La finesse se règle toute seule.
    pace: Option<Pace>,
    /// La finesse choisie, si elle ne se règle pas toute seule.
    scale: u32,
    /// Le jeu affiche deux fois plus de lignes, et depuis combien d'images il a changé d'avis.
    tall: bool,
    /// Au cran 2, ces jeux redessinent toutes leurs lignes à chaque image ; au cran 1, une sur deux, comme la console.
    lines: Pace,
    turning: u32,
    trim: Trim,
    /// Formes stables demandées.
    steady: bool,
    codes: Vec<Patch>,
    #[cfg(all(target_arch = "aarch64", target_os = "android"))]
    jit: Option<Box<jit::Jit>>,
}
persist!(Ps1 { cpu, hw, watch });

impl Ps1 {
    fn new(m: Media, s: &Settings) -> Result<Self, String> {
        let program = if m.rom.starts_with(b"PS-X EXE") { m.rom } else { vec![] };
        let disc = if m.disc.is_empty() { None } else { Some(Disc::open(m.disc)?) };
        if disc.is_none() && program.is_empty() { return Err("ce n'est pas un disque de PlayStation".into()) }
        let cd = cd::Cd::new(disc);
        let region = cd.region as usize;
        let ids = [["us", "eu", "jp"], ["eu", "us", "jp"], ["jp", "us", "eu"]][region];
        let mut firmware = m.firmware;
        let bios = ids.iter().find_map(|id| firmware.remove(id)).filter(|b| b.len() == BIOS)
            .ok_or("il manque le bios de la PlayStation : un fichier comme scph5501.bin, de 512 Ko, à ouvrir avec « Ouvrir un jeu… »")?;
        let cross = cd.file("SYSTEM.CNF").is_some_and(|t| [&b"SLUS_006.62"[..], b"SLUS_006.68", b"SLPS_012.30", b"SLPS_012.31"].iter().any(|n| t.windows(n.len()).any(|w| w == *n)));
        let mut c = Self {
            cpu: Cpu::default(), hw: Hw::new(bios, cd, region == 1), watch: true, logo: s.bool("ps1.logo"), pal: region == 1, program,
            dual: true, always: false, cross, codes: vec![], pace: None, scale: 1, tall: false, lines: Pace::new(2, 2), turning: 0, steady: true, trim: Trim::default(),
            #[cfg(all(target_arch = "aarch64", target_os = "android"))]
            jit: jit::Jit::new(),
        };
        c.configure(s);
        Ok(c)
    }

    #[cold]
    fn at_shell(&mut self) {
        self.watch = false;
        if !self.program.is_empty() {
            let word = |at: usize| u32::from_le_bytes(self.program[at..at + 4].try_into().unwrap());
            let (pc, gp, to, sp) = (word(0x10), word(0x14), word(0x18), word(0x30));
            let to = (to & 0x1F_FFFF) as usize;
            let body = &self.program[0x800..];
            let n = body.len().min(0x20_0000 - to);
            self.hw.ram[to..to + n].copy_from_slice(&body[..n]);
            self.cpu.r[28] = gp;
            if sp != 0 { (self.cpu.r[29], self.cpu.r[30]) = (sp, sp) }
            self.cpu.jump(pc);
        } else if !self.logo {
            // Revenir aussitôt du menu : la console passe au disque.
            self.cpu.jump(self.cpu.r[31]);
        }
    }

    /// La finesse à suivre maintenant.
    fn level(&mut self) -> u32 {
        let most = if self.tall { 2 } else { 4 };
        if let Some(p) = &mut self.pace { p.cap(most); p.level } else { self.scale.min(most) }
    }
    fn refine(&mut self, look: draw::Look) {
        let steady = look.scale > 1 && self.steady;
        self.hw.gpu.art.restyle(look);
        (self.hw.gpu.exact.on, self.cpu.gte.precise) = (steady, steady);
    }

    /// Le programme traduit ; l'interprète ne fait que ce qui sort de l'ordinaire.
    #[cfg(all(target_arch = "aarch64", target_os = "android"))]
    fn translated(&mut self, j: &mut jit::Jit) {
        use jit::Stop;
        let (cpu, hw) = (&mut self.cpu, &mut self.hw);
        // Un programme changé sans prévenir est revu à chaque image.
        j.doubt();
        loop {
            if std::mem::take(&mut cpu.flushed) { j.doubt() }
            let why = if cpu.ordinary(hw.irq) { j.go(cpu, hw) } else { Stop::Step };
            match why {
                Stop::Seek => {}
                Stop::Step => cpu.step(hw),
                Stop::Late => while hw.now < hw.next { cpu.step(hw) },
            }
            if hw.now >= hw.next {
                hw.events();
                if std::mem::take(&mut hw.frame_done) { break }
            }
        }
    }

    fn run<const WATCH: bool>(&mut self) {
        #[cfg(all(target_arch = "aarch64", target_os = "android"))]
        if !self.watch && let Some(mut j) = self.jit.take() {
            self.translated(&mut j);
            self.jit = Some(j);
            return;
        }
        loop {
            if WATCH && self.watch && self.cpu.pc == SHELL { self.at_shell() }
            self.cpu.step(&mut self.hw);
            if self.hw.now >= self.hw.next {
                self.hw.events();
                if std::mem::take(&mut self.hw.frame_done) { break }
            }
        }
    }
}

impl Core for Ps1 {
    fn info(&self) -> &'static SystemInfo { &INFO }
    fn fps(&self) -> f64 { if self.hw.gpu.pal() { 53_203_425.0 / (3405.0 * 314.0) } else { INFO.fps } }
    fn change_disc(&mut self, files: Files) -> Result<(), String> {
        self.hw.cd.swap(Some(Disc::open(files)?));
        Ok(())
    }

    fn run_frame(&mut self, input: &Input, out: &mut Frame) {
        let since = std::time::Instant::now();
        for i in 0..2 {
            let keys = KEYS.iter().enumerate().fold(0, |k, (n, b)| k | (input.pads[i].pressed(*b) as u16) << n);
            let axis = |v: f32| (128.0 + v * 127.0).clamp(0.0, 255.0) as u8;
            let [x, y, u, v] = if i == 0 { [input.stick2[0], input.stick2[1], input.stick[0], input.stick[1]].map(axis) } else { [128; 4] };
            let (u, v) = if self.cross && i == 0 && u.abs_diff(128).max(v.abs_diff(128)) < 40 {
                let way = |less: Button, more: Button, rest: u8| match (input.pads[0].pressed(less), input.pads[0].pressed(more)) { (true, false) => 0, (false, true) => 255, _ => rest };
                (way(Button::Left, Button::Right, u), way(Button::Up, Button::Down, v))
            } else { (u, v) };
            self.hw.sio.hold(i, sio::Buttons { keys, sticks: [x, y, u, v] });
        }
        if self.always { self.hw.sio.analog(true) }
        if self.watch { self.run::<true>() } else { self.run::<false>() }
        for p in &self.codes {
            let a = p.addr & 0x1F_FFFF;
            if p.compare.is_some_and(|c| c != self.hw.ram[a as usize] as u16) { continue }
            self.hw.ram[a as usize] = p.value as u8;
            if p.wide { self.hw.ram[(a ^ 1) as usize] = (p.value >> 8) as u8 }
        }
        (out.width, out.height, out.pixel_aspect) = self.hw.gpu.show(since, &mut out.pixels);
        self.trim.apply(out, self.hw.gpu.art.look().scale as usize);
        out.audio.clear();
        out.audio.append(&mut self.hw.spu.out);
        let room = std::time::Duration::from_secs_f64(1.0 / self.fps());
        // Un jeu qui a déjà 480 lignes en montre 960 à ×2 : au-delà, l'écran n'a plus la place, et le jeu ralentit.
        self.turning = if self.hw.gpu.interlaced() != self.tall { self.turning + 1 } else { 0 };
        if self.turning > 20 {
            (self.tall, self.turning) = (!self.tall, 0);
            let scale = self.level() as i32;
            if scale != self.hw.gpu.art.look().scale { self.refine(draw::Look { scale, ..self.hw.gpu.art.look() }) }
        }
        // Les lignes d'abord : tant qu'elles sont toutes là, c'est sur elles qu'on gagne du temps.
        let all = self.tall && self.hw.gpu.art.look().scale > 1 && self.lines.level == 2;
        if self.tall && self.hw.gpu.art.look().scale > 1 && self.lines.told(since.elapsed(), room) {
            self.refine(draw::Look { half: self.lines.level == 1, ..self.hw.gpu.art.look() });
        }
        // Pas de changement pendant l'ouverture, lourde et sans rien à affiner.
        if !self.watch && !all && let Some(p) = &mut self.pace && p.told(since.elapsed(), room) {
            let look = draw::Look { scale: p.level as i32, ..self.hw.gpu.art.look() };
            self.refine(look);
        }
    }

    fn reset(&mut self) {
        let old = &mut self.hw;
        let mut disc = cd::Cd::new(None);
        std::mem::swap(&mut disc, &mut old.cd);
        let mut hw = Hw::new(std::mem::take(&mut old.bios), cd::Cd::new(disc.take_disc()), self.pal);
        hw.sio.card.data = std::mem::take(&mut old.sio.card.data);
        for i in 0..2 { hw.sio.plug(i, i == 0, self.dual) }
        hw.gpu.art.restyle(old.gpu.art.look());
        (hw.gpu.exact.on, hw.gpu.wide) = (old.gpu.exact.on, old.gpu.wide);
        let mut cpu = Cpu::default();
        (cpu.gte.precise, cpu.gte.wide) = (hw.gpu.exact.on, hw.gpu.wide);
        (self.hw, self.cpu, self.watch) = (hw, cpu, true);
    }

    fn configure(&mut self, s: &Settings) {
        self.dual = s.text("ps1.pad") != "digital";
        self.always = s.text("ps1.sticks") == "on";
        match s.text("ps1.scale").parse() {
            Ok(n) => (self.pace, self.scale) = (None, 4.min(n).max(1)),
            _ => { self.pace.get_or_insert_with(|| if self.watch && self.logo { Pace::rising(4) } else { Pace::new(2, 4) }); }
        }
        let scale = self.level();
        self.trim.on = s.bool("ps1.trim");
        self.steady = s.bool("ps1.steady");
        self.refine(draw::Look { scale: scale as i32, smooth_colors: s.bool("ps1.colors"), smooth_textures: s.bool("ps1.smooth"), straight: s.bool("ps1.straight"), half: self.lines.level == 1, chip: s.bool("ps1.chip") });
        (self.hw.gpu.wide, self.cpu.gte.wide) = (s.bool("ps1.wide"), s.bool("ps1.wide"));
        for i in 0..2 { self.hw.sio.plug(i, i == 0, self.dual) }
    }

    fn save_ram(&self) -> Option<Vec<u8>> { Some(self.hw.sio.card.data.clone()) }
    fn load_save_ram(&mut self, d: &[u8]) {
        if d.len() >= sio::CARD && d.starts_with(b"MC") { self.hw.sio.card.data.copy_from_slice(&d[..sio::CARD]) }
    }
    fn take_save_dirty(&mut self) -> bool { std::mem::take(&mut self.hw.sio.card.dirty) }
    fn sticks(&self) -> bool { self.hw.sio.sticks() }
    fn take_shake(&mut self) -> bool { self.hw.sio.shakes() }
    fn set_cheats(&mut self, list: &[Patch]) { self.codes = list.to_vec() }

    fn file(&self, path: &str) -> Option<Vec<u8>> { self.hw.cd.file(path) }

    fn memory(&self, r: Region) -> &[u8] {
        match r {
            Region::Ram => &self.hw.ram,
            Region::High => &self.hw.pad,
            _ => &[],
        }
    }

    // La fin dit quel disque tournait : le jeu ne retrouverait rien sur un autre.
    fn save_state(&mut self) -> Vec<u8> {
        self.hw.gpu.deliver();
        let mut d = StateIo::save(b"MRPS1001", self);
        d.extend(self.hw.cd.mark().to_le_bytes());
        d
    }
    fn load_state(&mut self, d: &[u8]) -> Result<(), String> {
        let (d, mark) = d.split_last_chunk::<4>().ok_or("état trop court")?;
        if *mark != self.hw.cd.mark().to_le_bytes() {
            return Err("cette sauvegarde vient d'un autre disque du jeu : changez de disque, puis reprenez-la".into());
        }
        StateIo::load(b"MRPS1001", d, self)
    }
}
