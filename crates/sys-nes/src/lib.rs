//! NES, Famicom et Famicom Disk System.
//!
//! Écrit en Rust d'après ares (voir `THIRD-PARTY.md`).

mod apu;
mod cart;
mod fds;
mod mmc5;
mod ppu;
mod sound;

use apu::Apu;
use cart::Cart;
use cpu_mos6502::{Bus, Mos6502};
use emu_core::{Button, Core, Firmware, Frame, Input, Kind, Media, Persist, Scenery, SettingDef, Settings, StateIo, System, SystemInfo, persist};
use ppu::{Ppu, Region};

const fn def(key: &'static str, group: &'static str, label: &'static str, help: &'static str, kind: Kind) -> SettingDef {
    SettingDef { key, group, label, help, kind, restart: false }
}
const fn restart(d: SettingDef) -> SettingDef {
    SettingDef { restart: true, ..d }
}
const VOL: Kind = Kind::Int { default: 100, min: 0, max: 100 };
const EDGE: Kind = Kind::Int { default: 0, min: 0, max: 16 };

const PALETTE: SettingDef = def("nes.palette", "Couleurs", "Couleurs", "La console n'avait pas de couleurs exactes : elles dépendaient du téléviseur.",
    Kind::Choice(&[("composite", "Téléviseur"), ("rgb", "Borne d'arcade")]));
const SATURATION: SettingDef = def("nes.saturation", "Couleurs", "Force des couleurs (%)", "À 0, l'image est en noir et blanc.", Kind::Int { default: 150, min: 0, max: 250 });
const HUE: SettingDef = def("nes.hue", "Couleurs", "Nuance (degrés)", "Décale toutes les couleurs, comme le bouton des vieux téléviseurs.", Kind::Int { default: 0, min: -30, max: 30 });
const CROP_V: SettingDef = def("nes.crop_v", "Affichage", "Cacher le haut et le bas", "Beaucoup de jeux y laissent des saletés que les téléviseurs cachaient.", Kind::Int { default: 8, min: 0, max: 16 });
const CROP_LEFT: SettingDef = def("nes.crop_left", "Affichage", "Cacher le bord gauche", "8 efface la bande vide ou tremblante de nombreux jeux.", EDGE);
const CROP_RIGHT: SettingDef = def("nes.crop_right", "Affichage", "Cacher le bord droit", "À monter si le bord tremble.", EDGE);
const LIMIT: SettingDef = def("nes.sprite_limit", "Affichage", "Clignotement d'origine", "La console faisait clignoter les personnages quand il y en avait trop à l'écran. Coupez-le pour les voir tout le temps.", Kind::Bool(true));
const SHOW_BG: SettingDef = def("nes.show_bg", "Calques", "Décor", "Le paysage et les murs. Coupez-le pour ne voir que les personnages.", Kind::Bool(true));
const SHOW_SPRITES: SettingDef = def("nes.show_sprites", "Calques", "Personnages et objets", "Tout ce qui bouge. Coupez-les pour ne voir que le décor.", Kind::Bool(true));
const FILTER: SettingDef = def("nes.filter", "Son", "Douceur du son", "Le son plus ou moins étouffé, selon la console.", Kind::Choice(&[("nes", "NES"), ("famicom", "Famicom, plus de graves"), ("off", "Aucune")]));
const VOLS: [SettingDef; 6] = [
    def("nes.vol_square1", "Volumes", "Mélodie 1", "L'un des sons qui jouent l'air de la musique.", VOL),
    def("nes.vol_square2", "Volumes", "Mélodie 2", "L'un des sons qui jouent l'air de la musique.", VOL),
    def("nes.vol_triangle", "Volumes", "Basse", "Le son grave de la musique.", VOL),
    def("nes.vol_noise", "Volumes", "Percussions et bruitages", "Le rythme, les explosions, le vent.", VOL),
    def("nes.vol_dmc", "Volumes", "Voix et batterie", "Les sons enregistrés : paroles, cris, tambours.", VOL),
    def("nes.vol_extra", "Volumes", "Sons en plus des jeux japonais", "Certaines cartouches et le lecteur de disquettes ajoutaient leurs propres instruments.", VOL),
];

static NES_SETTINGS: &[SettingDef] = &[
    restart(def("nes.region", "Console", "Pays de la console", "Automatique suit le jeu. En Europe, les jeux étaient un peu plus lents.",
        Kind::Choice(&[("auto", "Automatique"), ("ntsc", "Amérique et Japon (60 Hz)"), ("pal", "Europe (50 Hz)"), ("dendy", "Dendy (50 Hz)")]))),
    PALETTE, SATURATION, HUE, CROP_V, CROP_LEFT, CROP_RIGHT, LIMIT, SHOW_BG, SHOW_SPRITES,
    def("nes.control", "Commandes", "Accessoire branché", "Automatique branche le pistolet aux jeux qui en ont besoin. On vise et on tire à la souris ou au doigt.",
        Kind::Choice(&[("auto", "Automatique"), ("pad", "Manette"), ("zapper", "Pistolet Zapper"), ("paddle", "Molette Arkanoid")])),
    def("nes.multi", "Commandes", "Jouer à trois ou quatre", "L'adaptateur qui ajoutait des manettes.",
        Kind::Choice(&[("off", "Débranché"), ("four", "Four Score (NES)"), ("famicom", "Port d'extension (Famicom)")])),
    def("nes.aim_x", "Commandes", "Corriger la visée, gauche-droite", "Si vos tirs tombent trop à gauche ou trop à droite.", Kind::Int { default: 0, min: -32, max: 32 }),
    def("nes.aim_y", "Commandes", "Corriger la visée, haut-bas", "Si vos tirs tombent trop haut ou trop bas.", Kind::Int { default: 0, min: -32, max: 32 }),
    def("nes.crosshair", "Commandes", "Afficher un viseur", "Montre où l'on vise.", Kind::Bool(true)),
    FILTER, VOLS[0], VOLS[1], VOLS[2], VOLS[3], VOLS[4], VOLS[5],
];
static FDS_SETTINGS: &[SettingDef] = &[
    def("nes.disk", "Console", "Face de la disquette", "Automatique met la face que le jeu demande.",
        Kind::Choice(&[("auto", "Automatique"), ("0", "Disque 1, face A"), ("1", "Disque 1, face B"), ("2", "Disque 2, face A"), ("3", "Disque 2, face B")])),
    PALETTE, SATURATION, HUE, CROP_V, CROP_LEFT, CROP_RIGHT, LIMIT, SHOW_BG, SHOW_SPRITES,
    FILTER, VOLS[0], VOLS[1], VOLS[2], VOLS[3], VOLS[4], VOLS[5],
];

const CLOCK: f64 = 236.25e6 / 11.0;
/// Cycles du processeur par échantillon produit.
const SAMPLE: u32 = 20;
const BUTTONS: &[Button] = &[Button::A, Button::B, Button::Select, Button::Start, Button::Up, Button::Down, Button::Left, Button::Right];

static NES: SystemInfo = SystemInfo {
    id: "nes", name: "NES / Famicom", extensions: &["nes", "fc"], fps: CLOCK / 4.0 / (341.0 * 262.0 - 0.5),
    audio_rate: CLOCK / 12.0 / SAMPLE as f64, buttons: BUTTONS, settings: NES_SETTINGS, firmware: &[],
};
static FDS: SystemInfo = SystemInfo {
    id: "fds", name: "Famicom Disk System", extensions: &["fds"], settings: FDS_SETTINGS,
    firmware: &[Firmware { id: "fds", names: &["disksys.rom", "fds_bios.bin"], size: 0x2000, required: true }], ..NES
};
pub static SYSTEMS: [System; 2] = [
    System { info: &NES, load: |m, s| Ok(Box::new(Nes::new(&NES, m, s)?)) },
    System { info: &FDS, load: |m, s| Ok(Box::new(Nes::new(&FDS, m, s)?)) },
];

fn region(cart: &Cart, name: &str) -> Region {
    match cart.region_byte {
        Some(1) => return Region::Pal,
        Some(3) => return Region::Dendy,
        Some(_) => return Region::Ntsc,
        None => {}
    }
    let n = name.to_lowercase();
    let any = |l: &[&str]| l.iter().any(|s| n.contains(s));
    if any(&["(europe", "(france", "(germany", "(spain", "(italy", "(australia", "(sweden", "(scandinavia", "(e)"]) && !any(&["usa", "world", "japan"]) {
        Region::Pal
    } else {
        Region::Ntsc
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Control { Pad, Zapper, Paddle }

/// Jeux de tir au pistolet, repérés par leur nom de fichier.
fn control(name: &str) -> Control {
    let n = name.to_lowercase();
    let guns = [
        "duck hunt", "hogan's alley", "wild gunman", "gumshoe", "freedom force", "operation wolf", "to the earth",
        "mechanized attack", "bayou billy", "barker bill", "baby boomer", "chiller", "day dreamin", "laser invasion", "gotcha",
        "shooting range", "track & field ii", "lone ranger", "mad city", "gun sight", "crime busters", "asder", "zap ruder",
    ];
    if guns.iter().any(|g| n.contains(g)) { Control::Zapper } else { Control::Pad }
}

struct Hw {
    /// Codes de triche en service.
    pub cheats: emu_core::cheat::Cheats,
    cart: Cart,
    ppu: Ppu,
    apu: Apu,
    ram: Vec<u8>,
    open: u8,
    odd: bool,
    oam_dma: bool,
    dmc_dma: bool,
    dmc_ready: bool,
    page: u8,
    ppu_clock: u32,
    strobe: bool,
    /// Registres à décalage des manettes et de l'accessoire.
    shift: [u32; 2],
    extra: [u8; 3],
    mix: f32,
    count: u32,

    pads: [u8; 4],
    control: Control,
    multi: u8,
    aim: [i32; 2],
    trigger: bool,
    paddle: u8,
    aim_offset: [i32; 2],
    bright: Vec<bool>,
    extra_volume: f32,
    audio: Vec<f32>,
}
persist!(Hw { cart, ppu, apu, ram, open, odd, oam_dma, dmc_dma, dmc_ready, page, ppu_clock, strobe, shift, extra, mix, count, aim });

impl Hw {
    fn step(&mut self) {
        self.odd = !self.odd;
        self.cart.clock();
        self.mix += self.apu.clock() + self.cart.sound.clock() * self.extra_volume;
        if self.cart.mapper == 5 {
            let (pulses, dac) = self.cart.mmc5.sound();
            self.mix += (apu::pulse_level(pulses as f32) + dac as f32 / 510.0) * self.extra_volume;
        }
        if self.apu.dmc.request {
            (self.apu.dmc.request, self.dmc_dma, self.dmc_ready) = (false, true, false);
        }
        self.count += 1;
        if self.count == SAMPLE {
            self.audio.push(std::mem::take(&mut self.mix) / SAMPLE as f32);
            self.count = 0;
        }
        let (gain, cost) = match self.ppu.region { Region::Ntsc => (12, 4), Region::Pal => (16, 5), Region::Dendy => (15, 5) };
        self.ppu_clock += gain;
        while self.ppu_clock >= cost {
            self.ppu_clock -= cost;
            self.ppu.dot(&mut self.cart);
        }
    }

    fn peek(&mut self, a: u16) -> u8 {
        match a {
            ..0x2000 => self.ram[a as usize & 0x7FF],
            0x2000..=0x3FFF => self.ppu.read(a, &mut self.cart),
            0x4015 => self.apu.status(self.open),
            0x4016 | 0x4017 => self.port(a as usize & 1),
            0x4000..=0x401F => self.open,
            _ => {
                let v = self.cart.read(a, self.open);
                self.cheats.byte(a as u32, v)
            }
        }
    }

    fn latch(&mut self) {
        let p = self.pads.map(|p| p as u32);
        self.shift = match self.multi {
            1 => [p[0] | p[2] << 8 | 0x08 << 16 | !0 << 24, p[1] | p[3] << 8 | 0x04 << 16 | !0 << 24],
            _ => [p[0] | !0 << 8, p[1] | !0 << 8],
        };
        self.extra = [self.pads[2], self.pads[3], (!self.paddle).reverse_bits()];
    }
    fn port(&mut self, i: usize) -> u8 {
        if self.strobe {
            self.latch();
        }
        let mut v = self.open & 0xE0;
        if i == 0 || self.control == Control::Pad {
            v |= self.shift[i] as u8 & 1;
            self.shift[i] = self.shift[i] >> 1 | 1 << 31;
        }
        if self.multi == 2 {
            v |= (self.extra[i] & 1) << 1;
            self.extra[i] = self.extra[i] >> 1 | 0x80;
        }
        if i == 1 {
            match self.control {
                Control::Pad => {}
                Control::Zapper => {
                    self.ppu.sync();
                    let light = self.aim[1] >= 0 && self.ppu.light(self.aim, &self.bright);
                    v |= (!light as u8) << 3 | (self.trigger as u8) << 4;
                }
                Control::Paddle => {
                    v |= (self.trigger as u8) << 3 | (self.extra[2] & 1) << 4;
                    self.extra[2] = self.extra[2] >> 1 | 0x80;
                }
            }
        }
        v
    }

    fn poke(&mut self, a: u16, v: u8) {
        match a {
            ..0x2000 => self.ram[a as usize & 0x7FF] = v,
            0x2000..=0x3FFF => {
                // La MMC5 espionne ces registres.
                if self.cart.mapper == 5 && a < 0x2002 {
                    self.cart.write(a, v);
                }
                self.ppu.write(a, v, self.open, &mut self.cart);
            }
            0x4014 => (self.page, self.oam_dma) = (v, true),
            0x4016 => {
                if self.strobe && v & 1 == 0 {
                    self.latch();
                }
                self.strobe = v & 1 != 0;
                self.cart.write(a, v);
            }
            0x4000..=0x4017 => self.apu.write(a, v),
            _ => self.cart.write(a, v),
        }
    }

    /// Le processeur attend pendant que la liste des sprites ou un échantillon se copie.
    fn dma(&mut self, a: u16) {
        let quiet = matches!(a, 0x4016 | 0x4017);
        let (mut ready, mut count) = (false, 0u8);
        self.open = self.peek(a);
        self.step();
        while self.dmc_dma || self.oam_dma {
            if self.odd && self.oam_dma && ready {
                self.poke(0x2004, self.open);
                ready = false;
                count = count.wrapping_add(1);
                self.oam_dma = count != 0;
            } else if !self.odd && self.dmc_dma && self.dmc_ready {
                self.open = self.peek(self.apu.dmc.address());
                self.step();
                self.apu.dmc.fill(self.open);
                self.dmc_dma = false;
                continue;
            } else if !self.odd && self.oam_dma {
                self.dmc_ready |= self.dmc_dma;
                self.open = self.peek((self.page as u16) << 8 | count as u16);
                ready = true;
            } else {
                self.dmc_ready = true;
                if !quiet {
                    self.open = self.peek(a);
                }
            }
            self.step();
        }
    }
}

impl Bus for Hw {
    fn read(&mut self, a: u16) -> u8 {
        if self.oam_dma || self.dmc_dma {
            self.dma(a);
        }
        let v = self.peek(a);
        if a != 0x4015 {
            self.open = v;
        }
        self.step();
        v
    }
    fn write(&mut self, a: u16, v: u8) {
        self.poke(a, v);
        self.open = v;
        self.step();
    }
    fn irq(&self) -> bool {
        self.cart.irq() || self.apu.irq()
    }
    fn nmi(&self) -> bool {
        self.ppu.nmi
    }
    fn take_nmi(&mut self) {
        self.ppu.nmi = false;
    }
}

/// Filtres analogiques de sortie : deux passe-haut, un passe-bas.
#[derive(Default)]
struct Filter {
    last: [f32; 2],
    out: [f32; 3],
    high: [f32; 2],
    low: f32,
}
persist!(Filter { last, out });
impl Filter {
    fn set(&mut self, rate: f64, high: [f64; 2], low: f64) {
        let w = |f: f64| std::f64::consts::TAU * f / rate;
        self.high = high.map(|f| (1.0 / (1.0 + w(f))) as f32);
        self.low = (w(low) / (1.0 + w(low))) as f32;
    }
    fn run(&mut self, mut v: f32) -> f32 {
        for i in 0..2 {
            self.out[i] = self.high[i] * (self.out[i] + v - self.last[i]);
            self.last[i] = v;
            v = self.out[i];
        }
        self.out[2] += (v - self.out[2]) * self.low;
        self.out[2]
    }
}

struct Nes {
    info: &'static SystemInfo,
    cpu: Mos6502,
    hw: Hw,
    filter: Filter,
    colors: Vec<[u8; 4]>,
    /// Points cachés : gauche, droite, haut et bas.
    crop: [usize; 3],
    crosshair: bool,
    auto_control: Control,
    auto_disk: bool,
    /// Cycles depuis que le jeu attend une autre disquette.
    waiting: u32,
    /// Images passées sans regarder la disquette.
    idle: u32,
}

struct Snapshot<'a>(&'a mut Mos6502, &'a mut Hw, &'a mut Filter);
impl Persist for Snapshot<'_> {
    fn persist(&mut self, s: &mut StateIo) {
        self.0.persist(s);
        self.1.persist(s);
        self.2.persist(s);
    }
}
const TAG: &[u8; 8] = b"MRNES\0\0\x01";

impl Nes {
    fn new(info: &'static SystemInfo, mut media: Media, s: &Settings) -> Result<Self, String> {
        let cart = if info.id == "fds" {
            let bios = media.firmware.remove("fds").ok_or("il faut le bios disksys.rom pour les disquettes")?;
            Cart::disk(fds::sides(&media.rom)?, bios)
        } else {
            Cart::new(media.rom, &media.name)?
        };
        let region = match s.text("nes.region") {
            "ntsc" => Region::Ntsc,
            "pal" => Region::Pal,
            "dendy" => Region::Dendy,
            _ => region(&cart, &media.name),
        };
        let hw = Hw {
            cheats: Default::default(),
            cart, ppu: Ppu::new(region), apu: Apu::new(region == Region::Pal), ram: vec![0xFF; 0x800], open: 0, odd: false,
            oam_dma: false, dmc_dma: false, dmc_ready: false, page: 0, ppu_clock: 0, strobe: false, shift: [0; 2], extra: [0; 3],
            mix: 0.0, count: 0, pads: [0; 4], control: Control::Pad, multi: 0, aim: [-1; 2], trigger: false, paddle: 0,
            aim_offset: [0; 2], bright: vec![], extra_volume: 1.0, audio: vec![],
        };
        let mut c = Self {
            info, cpu: Mos6502::default(), hw, filter: Filter::default(), colors: vec![], crop: [0, 0, 8], crosshair: true,
            auto_control: control(&media.name), auto_disk: true, waiting: 0, idle: 0,
        };
        c.cpu.power();
        c.configure(s);
        c.cpu.reset(&mut c.hw);
        Ok(c)
    }

    fn aim(&mut self, input: &Input) {
        let hw = &mut self.hw;
        let [left, right, top] = self.crop;
        hw.trigger = input.pointer.is_some_and(|p| p.down);
        match (hw.control, input.pointer) {
            (Control::Zapper, Some(p)) => {
                let (w, h) = ((256 - left - right) as f32, (240 - top * 2) as f32);
                hw.aim = [(left as f32 + p.x * w) as i32 + hw.aim_offset[0], (top as f32 + p.y * h) as i32 + hw.aim_offset[1]];
            }
            (Control::Zapper, None) => hw.aim = [-1; 2],
            (Control::Paddle, p) => {
                hw.trigger |= input.pads[0].pressed(Button::A);
                if input.stick[0] != 0.0 {
                    hw.paddle = (0x54 as f32 + (input.stick[0] + 1.0) * 80.0) as u8;
                } else if let Some(p) = p {
                    hw.paddle = (0x54 as f32 + p.x.clamp(0.0, 1.0) * 160.0) as u8;
                }
            }
            _ => {}
        }
    }

    /// Le bios compare l'en-tête de la face insérée à celui qu'attend le jeu : on glisse la bonne.
    fn disk(&mut self) {
        let hw = &mut self.hw;
        if self.cpu.pc != 0xE445 {
            return;
        }
        let at = u16::from_le_bytes([hw.ram[0], hw.ram[1]]);
        let wanted: [u8; 10] = std::array::from_fn(|i| match at.wrapping_add(i as u16) {
            a @ ..0x2000 => hw.ram[a as usize & 0x7FF],
            a @ 0x6000..=0xDFFF => hw.cart.ram[a as usize - 0x6000],
            _ => 0xFF,
        });
        let d = &mut hw.cart.fds;
        let fits = |side: &Vec<u8>| {
            // L'en-tête suit le silence de départ, sa marque et l'octet de type.
            let head = &side[28300 / 8 + 1 + 15..][..10];
            wanted.iter().zip(head).all(|(w, h)| *w == 0xFF || w == h)
        };
        if !fits(&d.sides[d.inserted as usize]) && let Some(i) = d.sides.iter().position(fits) {
            d.inserted = i as u8;
        }
        self.waiting = 0;
    }
}

impl Core for Nes {
    fn info(&self) -> &'static SystemInfo {
        self.info
    }
    fn fps(&self) -> f64 {
        if self.hw.ppu.region == Region::Ntsc { self.info.fps } else { 26_601_712.0 / 5.0 / (341.0 * 312.0) }
    }
    fn audio_rate(&self) -> f64 {
        match self.hw.ppu.region {
            Region::Ntsc => self.info.audio_rate,
            Region::Pal => 26_601_712.0 / 16.0 / SAMPLE as f64,
            Region::Dendy => 26_601_712.0 / 15.0 / SAMPLE as f64,
        }
    }

    fn reset(&mut self) {
        let hw = &mut self.hw;
        let mut p = Ppu::new(hw.ppu.region);
        std::mem::swap(&mut p.view, &mut hw.ppu.view);
        hw.ppu = p;
        let volumes = hw.apu.volumes;
        hw.apu = Apu::new(hw.apu.pal);
        hw.apu.volumes = volumes;
        hw.cart.reset();
        (hw.oam_dma, hw.dmc_dma) = (false, false);
        self.cpu.reset(hw);
    }

    fn run_frame(&mut self, input: &Input, out: &mut Frame) {
        for i in 0..self.hw.cheats.writes.len() {
            let p = self.hw.cheats.writes[i];
            self.hw.ram[p.addr as usize & 0x7FF] = p.value as u8;
        }
        for (p, pad) in self.hw.pads.iter_mut().zip(&input.pads) {
            let mut v = BUTTONS.iter().enumerate().fold(0, |v, (i, b)| v | (pad.pressed(*b) as u8) << i);
            // Une vraie croix ne permet pas deux directions opposées.
            if v & 0x30 == 0x30 { v &= !0x30 }
            if v & 0xC0 == 0xC0 { v &= !0xC0 }
            *p = v;
        }
        self.aim(input);
        let drive = self.hw.cart.mapper == 20 && self.auto_disk;
        self.hw.ppu.frame_done = false;
        while !self.hw.ppu.frame_done {
            if drive {
                self.disk();
            }
            self.cpu.step(&mut self.hw);
        }
        if drive {
            // Le jeu guette le retrait de la disquette : on la sort un instant.
            // Certains jeux ne regardent qu'une image sur deux.
            if std::mem::take(&mut self.hw.cart.fds.polled) {
                (self.waiting, self.idle) = (self.waiting + 1, 0);
            } else {
                self.idle += 1;
                if self.idle > 8 { (self.waiting, self.idle) = (0, 0) }
            }
            if self.waiting > 60 {
                self.waiting = 0;
                self.hw.cart.fds.eject();
            }
        }

        out.audio.clear();
        out.audio.extend(self.hw.audio.drain(..).map(|v| [self.filter.run(v); 2]));
        let [left, right, top] = self.crop;
        let (w, h) = (256 - left - right, 240 - top * 2);
        (out.width, out.height) = (w, h);
        out.pixel_aspect = if self.hw.ppu.region == Region::Ntsc { 8.0 / 7.0 } else { 1.3868 };
        out.pixels.clear();
        for y in top..top + h {
            out.pixels.extend(self.hw.ppu.pixels[y * 256 + left..][..w].iter().map(|c| self.colors[*c as usize]));
        }
        if self.crosshair && self.hw.control == Control::Zapper && self.hw.aim[1] >= 0 {
            let [cx, cy] = [self.hw.aim[0] - left as i32, self.hw.aim[1] - top as i32];
            for d in (-5..=5i32).filter(|d| d.abs() > 1) {
                for (x, y) in [(cx + d, cy), (cx, cy + d)] {
                    if (0..w as i32).contains(&x) && (0..h as i32).contains(&y) {
                        let p = &mut out.pixels[y as usize * w + x as usize];
                        *p = [!p[0], !p[1], !p[2], 255];
                    }
                }
            }
        }
    }

    fn set_cheats(&mut self, list: &[emu_core::cheat::Patch]) {
        self.hw.cheats = emu_core::cheat::Cheats::new(list, |a| a < 0x2000);
    }

    fn memory(&self, region: emu_core::Region) -> &[u8] {
        let c = &self.hw.cart;
        match region {
            emu_core::Region::Rom => &c.prg,
            emu_core::Region::Ram => &self.hw.ram,
            emu_core::Region::Vram => &c.ciram,
            emu_core::Region::High => &self.hw.ppu.oam,
            emu_core::Region::SaveRam => &c.ram,
        }
    }

    fn scenery(&self, out: &mut Scenery) -> bool {
        let [left, right, top] = self.crop;
        let (w, h) = (256 - left - right, 240 - top * 2);
        let p = &self.hw.ppu;
        let lines = &p.scrolls[top..top + h];
        let main = emu_core::main_scroll(lines);
        if main[0] < 0 {
            return false;
        }
        (out.width, out.height, out.wrap) = (w, h, [512, 480]);
        out.scroll = [main[0] + left as i32, main[1] + top as i32];
        out.pixels.clear();
        for (y, line) in lines.iter().enumerate() {
            let row = &p.scenery[(top + y) * 256 + left..][..w];
            out.pixels.extend(row.iter().map(|c| if *line == main && *c != ppu::HIDDEN { self.colors[*c as usize] } else { [0; 4] }));
        }
        true
    }

    fn sprites(&self, out: &mut Vec<emu_core::Sprite>) {
        self.hw.ppu.list(&self.hw.cart, out);
        out.iter_mut().for_each(|r| (r[0], r[1]) = (r[0] - self.crop[0] as i32, r[1] - self.crop[2] as i32));
    }

    fn colors(&self) -> &[[u8; 4]] {
        &self.colors
    }

    fn configure(&mut self, s: &Settings) {
        let region = self.hw.ppu.region;
        self.colors = ppu::palette(region, s.text("nes.palette") == "rgb", s.int("nes.saturation") as f64 / 100.0, s.int("nes.hue") as f64);
        self.hw.bright = self.colors.iter().map(|c| c[0] as u32 * 3 + c[1] as u32 * 6 + c[2] as u32 > 1400).collect();
        self.crop = ["nes.crop_left", "nes.crop_right", "nes.crop_v"].map(|k| s.int(k) as usize);
        let v = &mut self.hw.ppu.view;
        (v.sprite_limit, v.background, v.sprites) = (s.bool("nes.sprite_limit"), s.bool("nes.show_bg"), s.bool("nes.show_sprites"));
        for (v, k) in self.hw.apu.volumes.iter_mut().zip(["square1", "square2", "triangle", "noise", "dmc"]) {
            *v = s.int(&format!("nes.vol_{k}")) as f32 / 100.0;
        }
        self.hw.apu.remix();
        self.hw.extra_volume = s.int("nes.vol_extra") as f32 / 100.0;
        let (high, low) = match s.text("nes.filter") {
            "famicom" => ([37.0, 1.0], 14000.0),
            "off" => ([5.0, 1.0], 40000.0),
            _ => ([90.0, 440.0], 14000.0),
        };
        self.filter.set(self.audio_rate(), high, low);
        if self.info.id == "fds" {
            let side = s.text("nes.disk").parse();
            self.auto_disk = side.is_err();
            if let Ok(n) = side {
                self.hw.cart.fds.insert(n);
            }
            return;
        }
        self.hw.control = match s.text("nes.control") {
            "pad" => Control::Pad,
            "zapper" => Control::Zapper,
            "paddle" => Control::Paddle,
            _ => self.auto_control,
        };
        self.hw.multi = match s.text("nes.multi") { "four" => 1, "famicom" => 2, _ => 0 };
        self.hw.aim_offset = [s.int("nes.aim_x") as i32, s.int("nes.aim_y") as i32];
        self.crosshair = s.bool("nes.crosshair");
    }

    fn save_ram(&self) -> Option<Vec<u8>> {
        let c = &self.hw.cart;
        if self.info.id == "fds" { Some(c.fds.sides.concat()) } else { c.battery.then(|| c.ram.clone()) }
    }
    fn load_save_ram(&mut self, data: &[u8]) {
        let c = &mut self.hw.cart;
        if self.info.id != "fds" {
            let n = data.len().min(c.ram.len());
            return c.ram[..n].copy_from_slice(&data[..n]);
        }
        if data.len() == c.fds.sides.iter().map(Vec::len).sum::<usize>() {
            let mut at = 0;
            for side in &mut c.fds.sides {
                let n = side.len();
                side.copy_from_slice(&data[at..at + n]);
                at += n;
            }
        }
    }
    fn take_save_dirty(&mut self) -> bool {
        let c = &mut self.hw.cart;
        let disk = std::mem::take(&mut c.fds.dirty);
        std::mem::take(&mut c.dirty) && c.battery || disk
    }

    fn save_state(&mut self) -> Vec<u8> {
        self.hw.ppu.sync();
        self.hw.apu.settle();
        StateIo::save(TAG, &mut Snapshot(&mut self.cpu, &mut self.hw, &mut self.filter))
    }
    fn load_state(&mut self, data: &[u8]) -> Result<(), String> {
        let backup = self.save_state();
        let r = StateIo::load(TAG, data, &mut Snapshot(&mut self.cpu, &mut self.hw, &mut self.filter));
        if r.is_err() {
            StateIo::load(TAG, &backup, &mut Snapshot(&mut self.cpu, &mut self.hw, &mut self.filter))?;
        }
        self.hw.cart.dirty = true;
        self.hw.ppu.synced();
        self.hw.apu.remix();
        r
    }
}
