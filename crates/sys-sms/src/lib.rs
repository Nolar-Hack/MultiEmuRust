//! Master System et Game Gear.
//!
//! Écrit en Rust d'après ares (voir `THIRD-PARTY.md`).

mod cart;
mod vdp;

use cart::{Cart, Mapper};
use cpu_z80::{Bus, Z80};
use emu_core::{Button, Core, Frame, Input, Kind, Media, Persist, Scenery, SettingDef, Settings, StateIo, System, SystemInfo, persist};
use snd_sn76489::{Sn76489, level};
use snd_ym2413::Ym2413;
use vdp::Vdp;

const fn def(key: &'static str, group: &'static str, label: &'static str, help: &'static str, kind: Kind) -> SettingDef {
    SettingDef { key, group, label, help, kind, restart: false }
}
const fn restart(d: SettingDef) -> SettingDef {
    SettingDef { restart: true, ..d }
}
const VOL: Kind = Kind::Int { default: 100, min: 0, max: 100 };

const REGION: SettingDef = restart(def("sms.region", "Console", "Pays de la console", "Automatique suit le jeu. En Europe, les jeux étaient un peu plus lents.",
    Kind::Choice(&[("auto", "Automatique"), ("us", "Export (60 Hz)"), ("japan", "Japon (60 Hz)"), ("pal", "Europe (50 Hz)")])));
const MAPPER: SettingDef = restart(def("sms.mapper", "Console", "Type de cartouche", "À changer seulement si un jeu ne démarre pas. Cela arrive surtout avec des jeux coréens.",
    Kind::Choice(&[("auto", "Automatique"), ("sega", "Sega"), ("codemasters", "Codemasters"), ("korea", "Coréen"), ("zemina", "Zemina"), ("janggun", "Janggun"), ("eeprom", "Sega avec EEPROM")])));
const CONTROL: SettingDef = def("sms.control", "Commandes", "Accessoire branché", "Automatique branche le pistolet ou la molette aux jeux qui en ont besoin.",
    Kind::Choice(&[("auto", "Automatique"), ("pad", "Manette"), ("phaser", "Pistolet Light Phaser"), ("paddle", "Molette")]));
const AIM_X: SettingDef = def("sms.aim_x", "Commandes", "Corriger la visée, gauche-droite", "Si vos tirs tombent trop à gauche ou trop à droite.", Kind::Int { default: 0, min: -32, max: 32 });
const AIM_Y: SettingDef = def("sms.aim_y", "Commandes", "Corriger la visée, haut-bas", "Si vos tirs tombent trop haut ou trop bas.", Kind::Int { default: 0, min: -32, max: 32 });
const CROSSHAIR: SettingDef = def("sms.crosshair", "Commandes", "Afficher un viseur", "Montre où l'on vise.", Kind::Bool(true));
const FM: SettingDef = restart(def("sms.fm", "Son", "Musique améliorée", "Un module vendu au Japon rendait la musique plus riche, dans les jeux prévus pour. Automatique : pour les jeux japonais.",
    Kind::Choice(&[("auto", "Automatique"), ("on", "Branché"), ("off", "Absent")])));
const FM_VOL: SettingDef = def("sms.vol_fm", "Volumes", "Musique améliorée", "Les instruments du module japonais.", VOL);
const DRUM_VOL: SettingDef = def("sms.vol_fm_drums", "Volumes", "Batterie améliorée", "La batterie du module japonais.", VOL);
const SPRITE_LIMIT: SettingDef = def("sms.sprite_limit", "Affichage", "Clignotement d'origine", "La console faisait clignoter les personnages quand il y en avait trop à l'écran. Coupez-le pour les voir tout le temps.", Kind::Bool(true));
const SHOW_BG: SettingDef = def("sms.show_bg", "Calques", "Décor", "Le paysage et les murs. Coupez-le pour ne voir que les personnages.", Kind::Bool(true));
const SHOW_SPRITES: SettingDef = def("sms.show_sprites", "Calques", "Personnages et objets", "Tout ce qui bouge. Coupez-les pour ne voir que le décor.", Kind::Bool(true));
const VOL1: SettingDef = def("sms.vol_square1", "Volumes", "Mélodie 1", "L'un des sons qui jouent l'air de la musique.", VOL);
const VOL2: SettingDef = def("sms.vol_square2", "Volumes", "Mélodie 2", "L'un des sons qui jouent l'air de la musique.", VOL);
const VOL3: SettingDef = def("sms.vol_square3", "Volumes", "Mélodie 3", "L'un des sons qui jouent l'air de la musique.", VOL);
const VOL4: SettingDef = def("sms.vol_noise", "Volumes", "Percussions et bruitages", "Le rythme, les explosions, le vent.", VOL);

static SMS_SETTINGS: &[SettingDef] = &[
    REGION, MAPPER,
    restart(def("sms.vdp", "Console", "Quelle Master System", "Le jeu Ys en japonais a besoin de la première.",
        Kind::Choice(&[("2", "Master System II"), ("1", "Première Master System")]))),
    def("sms.blue", "Couleurs", "Bleu d'origine", "Les bleus de la vraie console, un peu inégaux.", Kind::Bool(true)),
    def("sms.crop_left", "Affichage", "Cacher le bord gauche", "Beaucoup de jeux y laissent une bande vide.", Kind::Bool(false)),
    SPRITE_LIMIT, SHOW_BG, SHOW_SPRITES, CONTROL, AIM_X, AIM_Y, CROSSHAIR, FM, FM_VOL, DRUM_VOL, VOL1, VOL2, VOL3, VOL4,
];
static GG_SETTINGS: &[SettingDef] = &[
    REGION, MAPPER,
    def("sms.ghosting", "Couleurs", "Traînée derrière les mouvements (%)", "L'écran d'époque était lent : l'image précédente restait un instant. Vers 50, certains jeux y gagnent de vraies transparences.", Kind::Int { default: 0, min: 0, max: 90 }),
    SPRITE_LIMIT, SHOW_BG, SHOW_SPRITES, VOL1, VOL2, VOL3, VOL4,
];

const COLORBURST: f64 = 315e6 / 88.0;
const COLORBURST_PAL: f64 = 3_546_895.0;
/// Cycles du processeur par échantillon produit : deux pas de la puce sonore.
const SAMPLE: u32 = 32;
const BUTTONS: &[Button] = &[Button::Up, Button::Down, Button::Left, Button::Right, Button::B, Button::A, Button::Start];

static SMS: SystemInfo = SystemInfo {
    id: "sms", name: "Master System", extensions: &["sms", "ms"], fps: COLORBURST * 3.0 / (vdp::LINE * 262) as f64,
    audio_rate: COLORBURST / SAMPLE as f64, buttons: BUTTONS, settings: SMS_SETTINGS, firmware: &[],
};
static GG: SystemInfo = SystemInfo { id: "gg", name: "Game Gear", extensions: &["gg"], settings: GG_SETTINGS, ..SMS };

pub static SYSTEMS: [System; 2] = [
    System { info: &SMS, load: |m, s| Ok(Box::new(Sms::new(&SMS, m, s)?)) },
    System { info: &GG, load: |m, s| Ok(Box::new(Sms::new(&GG, m, s)?)) },
];

#[derive(Clone, Copy, PartialEq)]
enum Region { Export, Japan, Pal }

/// « (Europe) » seul désigne un jeu 50 Hz ; le Brésil et le reste sont en 60 Hz.
fn region(cart: &Cart, name: &str) -> Region {
    let n = name.to_lowercase();
    let has = |s: &str| n.contains(s);
    if has("(europe") && !["usa", "brazil", "japan", "world"].iter().any(|s| has(s)) {
        Region::Pal
    } else if matches!(cart.region(), Some(3 | 5)) || has("(japan)") {
        Region::Japan
    } else {
        Region::Export
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Control { Pad, Phaser, Paddle }

/// Jeux conçus pour un accessoire, repérés par leur nom de fichier.
fn control(name: &str) -> Control {
    let n = name.to_lowercase();
    let any = |list: &[&str]| list.iter().any(|s| n.contains(s));
    if any(&[
        "assault city", "gangster town", "laser ghost", "marksman shooting", "missile defense 3", "operation wolf",
        "rambo iii", "rescue mission", "safari hunt", "shooting gallery", "space gun", "wanted",
    ]) {
        Control::Phaser
    } else if any(&["alex kidd bmx", "galactic protector", "megumi rescue", "woody pop"]) && n.contains("japan") {
        Control::Paddle
    } else {
        Control::Pad
    }
}

struct Hw {
    /// Codes de triche en service.
    pub cheats: emu_core::cheat::Cheats,
    fm: Ym2413,
    fm_clock: u32,
    /// Sortie FM tenue entre deux pas de la puce.
    fm_out: f32,
    /// Port F2 : quelles puces sonores passent.
    audio_mode: u8,
    paddle_clock: u32,
    paddle_high: bool,
    lit: bool,
    aim: [i32; 2],

    has_fm: bool,
    fm_volumes: [f32; 2],
    control: Control,
    aim_offset: [i32; 2],
    cart: Cart,
    vdp: Vdp,
    psg: Sn76489,
    psg_clock: u32,
    half: bool,
    balance: u8,
    ram: Vec<u8>,
    mdr: u8,
    /// Port 3E : ce que le processeur voit, bits à 0 actifs.
    enable: u8,
    /// Port 3F : sens et niveaux des broches des manettes.
    io: u8,
    sio: [u8; 6],
    pads: [u8; 2],
    start: bool,
    nmi: bool,

    gg: bool,
    region: Region,
    volumes: [f32; 4],
    levels: [f32; 16],
    mix: [f32; 2],
    audio: Vec<[f32; 2]>,
}
persist!(Hw { fm, fm_clock, fm_out, audio_mode, paddle_clock, paddle_high, lit, aim, cart, vdp, psg, psg_clock, half, balance, ram, mdr, enable, io, sio, pads, start, nmi, mix });

impl Hw {
    fn sound(&mut self, clocks: u32) {
        self.psg_clock += clocks;
        while self.psg_clock >= 16 {
            self.psg_clock -= 16;
            let mut out = self.psg.clock();
            if self.has_fm && matches!(self.audio_mode, 1 | 2) {
                out = [15; 4];
            }
            for (i, a) in out.into_iter().enumerate() {
                let v = self.levels[a as usize] * self.volumes[i] / 8.0;
                for (side, shift) in [(0, 4), (1, 0)] {
                    if self.balance >> (shift + i) & 1 != 0 {
                        self.mix[side] += v;
                    }
                }
            }
            if self.has_fm {
                self.fm_clock += 16;
                if self.fm_clock >= 72 {
                    self.fm_clock -= 72;
                    let [m, d] = self.fm.clock();
                    self.fm_out = m * self.fm_volumes[0] + d * self.fm_volumes[1];
                }
                if self.audio_mode & 1 != 0 {
                    self.mix[0] += self.fm_out / 4.0;
                    self.mix[1] += self.fm_out / 4.0;
                }
            }
            // Un échantillon est la moyenne de deux pas.
            self.half = !self.half;
            if !self.half {
                self.audio.push(std::mem::take(&mut self.mix));
            }
        }
    }

    /// Broches du port 1 selon l'accessoire : bits 0-4 croix et TL, 5 TR.
    fn port1(&self) -> u8 {
        if self.control != Control::Paddle {
            return self.pads[0];
        }
        let v = (self.aim[0] as u8) >> if self.paddle_high { 4 } else { 0 } & 15;
        v | self.pads[0] & 0x10 | (self.paddle_high as u8) << 5
    }

    /// Niveau lu sur TR ou TH d'un port : la console peut les imposer.
    fn pin(&self, port: u8, th: bool, idle: bool) -> bool {
        let bit = port * 2 + th as u8;
        if self.io >> bit & 1 != 0 {
            idle
        } else if self.region == Region::Japan {
            false
        } else {
            self.io >> (bit + 4) & 1 != 0
        }
    }

    fn gg_link(&self) -> u8 {
        self.sio[1] & 0x80 | (self.sio[1] | self.sio[2]) & 0x7F
    }
}

impl Bus for Hw {
    fn step(&mut self, clocks: u32) {
        self.vdp.step(clocks * 3);
        self.sound(clocks);
        match self.control {
            Control::Pad => {}
            Control::Phaser => {
                let lit = self.aim[1] >= 0 && self.vdp.beam_near(self.aim[0], self.aim[1]);
                if lit && !self.lit {
                    self.vdp.latch_h();
                }
                self.lit = lit;
            }
            Control::Paddle => {
                // La molette alterne ses deux moitiés environ 18 000 fois par seconde.
                self.paddle_clock += clocks;
                if self.paddle_clock >= 199 {
                    self.paddle_clock -= 199;
                    self.paddle_high = !self.paddle_high;
                }
            }
        }
    }

    fn read(&mut self, a: u16) -> u8 {
        let mut v = 0xFF;
        if a >= 0xC000 && self.enable & 0x10 == 0 {
            v = self.ram[a as usize & 0x1FFF];
        }
        if (self.gg || self.enable & 0x40 == 0) && let Some(c) = self.cart.read(a) {
            v = if a < 0xC000 { self.cheats.byte(a as u32, c) } else { c };
        }
        self.mdr = v;
        v
    }
    fn write(&mut self, a: u16, v: u8) {
        self.mdr = v;
        if a >= 0xC000 && self.enable & 0x10 == 0 {
            self.ram[a as usize & 0x1FFF] = v;
        }
        if self.gg || self.enable & 0x40 == 0 {
            self.cart.write(a, v);
        }
    }

    fn input(&mut self, port: u16) -> u8 {
        let p = port as u8;
        if self.gg {
            match p {
                0 => {
                    return (!self.start as u8) << 7 | ((self.region != Region::Japan) as u8) << 6
                        | ((self.region == Region::Pal) as u8) << 5;
                }
                1 => return self.gg_link(),
                2..=5 => return self.sio[p as usize],
                6 => return 0xFF,
                _ => {}
            }
        }
        if self.has_fm && p == 0xF2 {
            return self.audio_mode;
        }
        match p & 0xC1 {
            0x40 => self.vdp.v_counter(),
            0x41 => self.vdp.h_counter(),
            0x80 => self.vdp.read_data(),
            0x81 => self.vdp.read_status(),
            0xC0 | 0xC1 if self.gg => match p {
                0xC0 | 0xDC => self.pads[0] & 0x3F | self.gg_link() << 6,
                0xC1 | 0xDD => self.gg_link() >> 2 & 0x0F | 0x70 | self.gg_link() << 1 & 0x80,
                _ => 0xFF,
            },
            0xC0 => {
                let port = self.port1();
                let tr = self.pin(0, false, port & 0x20 != 0);
                port & 0x1F | (tr as u8) << 5 | self.pads[1] << 6
            }
            0xC1 => {
                let tr = self.pin(1, false, self.pads[1] & 0x20 != 0);
                self.pads[1] >> 2 & 7 | (tr as u8) << 3 | 0x30
                    | (self.pin(0, true, !self.lit) as u8) << 6 | (self.pin(1, true, true) as u8) << 7
            }
            _ => 0xFF,
        }
    }

    fn output(&mut self, port: u16, v: u8) {
        let p = port as u8;
        if self.gg {
            match p {
                1 | 3 => self.sio[p as usize] = v,
                2 => self.sio[2] = v,
                5 => self.sio[5] = v & 0xF8,
                6 => self.balance = v,
                _ => {}
            }
        }
        if self.has_fm {
            match p {
                0xF0 => self.fm.address(v),
                0xF1 => self.fm.write(v),
                0xF2 => self.audio_mode = v & 3,
                _ => {}
            }
        }
        match p & 0xC1 {
            _ if p == 0x3E => self.enable = v,
            0x00 if !self.gg => self.enable = v,
            0x01 if !self.gg => {
                let before = [self.pin(0, true, true), self.pin(1, true, true)];
                self.io = v;
                if (0..2).any(|i| !before[i as usize] && self.pin(i, true, true)) {
                    self.vdp.latch_h();
                }
            }
            0x40 | 0x41 => self.psg.write(v),
            0x80 => self.vdp.write_data(v),
            0x81 => self.vdp.write_control(v),
            _ => {}
        }
    }
}

struct Sms {
    info: &'static SystemInfo,
    cpu: Z80,
    hw: Hw,
    high_pass: [[f32; 2]; 2],
    blue: bool,
    crop_left: bool,
    crosshair: bool,
    /// Part de l'image précédente, sur 256.
    ghosting: u16,
    last: Vec<[u8; 4]>,
    auto_control: Control,
}

struct Snapshot<'a>(&'a mut Z80, &'a mut Hw, &'a mut [[f32; 2]; 2]);
impl Persist for Snapshot<'_> {
    fn persist(&mut self, s: &mut StateIo) {
        self.0.persist(s);
        self.1.persist(s);
        self.2.persist(s);
    }
}
const TAG: &[u8; 8] = b"MRSMS\0\0\x02";

impl Sms {
    /// Partie de l'image montrée : gauche, haut, largeur, hauteur.
    fn window(&self) -> (usize, usize, usize, usize) {
        if self.hw.gg {
            return (48, 24, 160, 144);
        }
        let x = if self.crop_left { 8 } else { 0 };
        (x, 0, 256 - x, self.hw.vdp.height() as usize)
    }
    fn color(&self, c: u16) -> [u8; 4] {
        let c = c as usize;
        if self.hw.gg {
            return [(c & 15) as u8 * 17, (c >> 4 & 15) as u8 * 17, (c >> 8 & 15) as u8 * 17, 255];
        }
        let blue = if self.blue { [0, 104, 170, 255] } else { [0, 85, 170, 255] };
        [(c & 3) as u8 * 85, (c >> 2 & 3) as u8 * 85, blue[c >> 4 & 3], 255]
    }

    fn new(info: &'static SystemInfo, media: Media, s: &Settings) -> Result<Self, String> {
        let gg = info.id == "gg";
        let mapper = match s.text("sms.mapper") {
            "sega" => Some(Mapper::Sega),
            "codemasters" => Some(Mapper::Codemasters),
            "korea" => Some(Mapper::Korea),
            "zemina" => Some(Mapper::Zemina),
            "janggun" => Some(Mapper::Janggun),
            "eeprom" => Some(Mapper::Eeprom),
            _ => None,
        };
        let cart = Cart::new(media.rom, mapper, gg)?;
        let region = match s.text("sms.region") {
            "us" => Region::Export,
            "japan" => Region::Japan,
            "pal" => Region::Pal,
            _ => region(&cart, &media.name),
        };
        let has_fm = !gg && match s.text("sms.fm") { "on" => true, "off" => false, _ => region == Region::Japan };
        let hw = Hw {
            cheats: Default::default(),
            fm: Ym2413::default(), fm_clock: 0, fm_out: 0.0, audio_mode: 0, paddle_clock: 0, paddle_high: false,
            lit: false, aim: [-1; 2], has_fm, fm_volumes: [1.0; 2], control: Control::Pad, aim_offset: [0; 2],
            cart, vdp: Vdp::new(gg), psg: Sn76489::default(), psg_clock: 0, half: false, balance: 0xFF, ram: vec![0; 0x2000],
            mdr: 0, enable: 0, io: 0xFF, sio: [0; 6], pads: [0xFF; 2], start: false, nmi: false, gg, region,
            volumes: [1.0; 4], levels: std::array::from_fn(|i| level(i as u8)), mix: [0.0; 2], audio: vec![],
        };
        let mut c = Self {
            info, cpu: Z80::new(), hw, high_pass: [[0.0; 2]; 2], blue: true, crop_left: false, crosshair: true, ghosting: 0, last: vec![],
            auto_control: control(&media.name),
        };
        c.hw.vdp.pal = region == Region::Pal && !gg;
        c.hw.vdp.first_revision = !gg && s.text("sms.vdp") == "1";
        c.reset();
        c.configure(s);
        Ok(c)
    }

    /// Souris ou stick vers la position visée, en pixels de l'image.
    fn aim(&mut self, input: &Input) {
        let hw = &mut self.hw;
        let left = if self.crop_left { 8.0 } else { 0.0 };
        match (hw.control, input.pointer) {
            (Control::Pad, _) => {}
            (Control::Phaser, Some(p)) => {
                hw.aim = [(left + p.x * (256.0 - left)) as i32, (p.y * hw.vdp.height() as f32) as i32];
                for (a, o) in hw.aim.iter_mut().zip(hw.aim_offset) {
                    *a = (*a + o).max(0);
                }
            }
            (Control::Phaser, None) => hw.aim = [-1; 2],
            (Control::Paddle, _) if input.stick[0] != 0.0 => hw.aim[0] = (input.stick[0] * 127.5 + 127.5) as i32,
            (Control::Paddle, Some(p)) => hw.aim[0] = (p.x * 255.0) as i32,
            (Control::Paddle, None) => hw.aim[0] = hw.aim[0].max(0),
        }
        if hw.control != Control::Pad && input.pointer.is_some_and(|p| p.down) {
            hw.pads[0] &= !0x10;
        }
    }
}

impl Core for Sms {
    fn info(&self) -> &'static SystemInfo {
        self.info
    }
    fn fps(&self) -> f64 {
        if self.hw.vdp.pal { COLORBURST_PAL / (228.0 * 313.0) } else { self.info.fps }
    }
    fn audio_rate(&self) -> f64 {
        if self.hw.vdp.pal { COLORBURST_PAL / SAMPLE as f64 } else { self.info.audio_rate }
    }

    fn reset(&mut self) {
        let old = &self.hw.vdp;
        let mut v = Vdp::new(self.hw.gg);
        (v.pal, v.first_revision) = (old.pal, old.first_revision);
        std::mem::swap(&mut v.view, &mut self.hw.vdp.view);
        self.hw.vdp = v;
        self.hw.psg = Sn76489::default();
        self.hw.fm = Ym2413::default();
        (self.hw.audio_mode, self.hw.fm_out) = (0, 0.0);
        self.hw.cart.reset();
        // Ce que le bios laisse derrière lui.
        self.hw.ram.fill(0);
        (self.hw.ram[0], self.hw.ram[0x700]) = (0xAB, 0x9B);
        (self.hw.enable, self.hw.io, self.hw.balance) = (0, 0xFF, 0xFF);
        self.hw.sio = [0, 0x7F, 0xFF, 0, 0xFF, 0];
        self.cpu = Z80::new();
        self.cpu.sp = 0xDFF0;
    }

    fn run_frame(&mut self, input: &Input, out: &mut Frame) {
        for i in 0..self.hw.cheats.writes.len() {
            let p = self.hw.cheats.writes[i];
            self.hw.ram[p.addr as usize & 0x1FFF] = p.value as u8;
        }
        for (i, p) in self.hw.pads.iter_mut().enumerate() {
            let pad = input.pads[i];
            let mut v = 0xC0;
            for (bit, b) in BUTTONS[..6].iter().enumerate() {
                v |= (!pad.pressed(*b) as u8) << bit;
            }
            // Une vraie croix ne permet pas deux directions opposées.
            if v & 3 == 0 { v |= 3 }
            if v & 12 == 0 { v |= 12 }
            *p = v;
        }
        self.aim(input);
        let start = input.pads[..2].iter().any(|p| p.pressed(Button::Start));
        self.hw.nmi |= start && !self.hw.start && !self.hw.gg;
        self.hw.start = start;

        self.hw.vdp.frame_done = false;
        while !self.hw.vdp.frame_done {
            if std::mem::take(&mut self.hw.nmi) {
                self.cpu.nmi(&mut self.hw);
            }
            if self.hw.vdp.irq() {
                self.cpu.irq(&mut self.hw, 0xFF);
            }
            self.cpu.step(&mut self.hw);
        }

        out.audio.clear();
        for s in self.hw.audio.drain(..) {
            // Le condensateur de sortie retire la composante continue.
            out.audio.push(std::array::from_fn(|i| {
                let [x, y] = &mut self.high_pass[i];
                *y = s[i] - *x + *y * 0.9989;
                *x = s[i];
                *y
            }));
        }

        let vdp = &self.hw.vdp;
        let (x0, y0, w, h) = self.window();
        (out.width, out.height) = (w, h);
        out.pixel_aspect = match (self.hw.gg, vdp.pal) { (true, _) => 1.2 / (160.0 / 144.0), (_, true) => 1.3868, _ => 8.0 / 7.0 };
        out.pixels.clear();
        for y in y0..y0 + h {
            out.pixels.extend(vdp.pixels[y * 256 + x0..][..w].iter().map(|c| self.color(*c)));
        }
        if self.crosshair && self.hw.control == Control::Phaser && self.hw.aim[1] >= 0 {
            let [cx, cy] = [self.hw.aim[0] - x0 as i32, self.hw.aim[1]];
            for d in (-5..=5i32).filter(|d| d.abs() > 1) {
                for (x, y) in [(cx + d, cy), (cx, cy + d)] {
                    if (0..w as i32).contains(&x) && (0..h as i32).contains(&y) {
                        let p = &mut out.pixels[y as usize * w + x as usize];
                        // Couleur inversée : visible sur tous les fonds.
                        *p = [!p[0], !p[1], !p[2], 255];
                    }
                }
            }
        }
        if self.ghosting > 0 {
            for (p, old) in out.pixels.iter_mut().zip(&self.last) {
                *p = std::array::from_fn(|i| ((p[i] as u16 * (256 - self.ghosting) + old[i] as u16 * self.ghosting) / 256) as u8);
            }
            self.last.clone_from(&out.pixels);
        }
    }

    fn set_cheats(&mut self, list: &[emu_core::cheat::Patch]) {
        self.hw.cheats = emu_core::cheat::Cheats::new(list, |a| a >= 0xC000);
    }

    fn memory(&self, region: emu_core::Region) -> &[u8] {
        match region {
            emu_core::Region::Rom => &self.hw.cart.rom,
            emu_core::Region::Ram => &self.hw.ram,
            emu_core::Region::Vram => &self.hw.vdp.vram,
            emu_core::Region::SaveRam => &self.hw.cart.ram,
            emu_core::Region::High => &[],
        }
    }

    fn sprites(&self, out: &mut Vec<emu_core::Sprite>) {
        let (x, y, ..) = self.window();
        self.hw.vdp.list(out);
        out.iter_mut().for_each(|r| (r[0], r[1]) = (r[0] - x as i32, r[1] - y as i32));
    }
    fn scenery(&self, out: &mut Scenery) -> bool {
        let (x0, y0, w, h) = self.window();
        let v = &self.hw.vdp;
        let tall = v.height() as i32;
        (out.width, out.height, out.wrap) = (w, h, [256, if tall == 192 { 224 } else { 256 }]);
        let lines = &v.scrolls[y0..y0 + h];
        let main = emu_core::main_scroll(lines);
        // Rangées fixes partout : l'écran n'a pas de vrai décor.
        if main[0] < 0 {
            return false;
        }
        out.scroll = [main[0] + x0 as i32, main[1] + y0 as i32];
        out.pixels.clear();
        for (y, line) in lines.iter().enumerate() {
            let row = &v.scenery[(y0 + y) * 256 + x0..][..w];
            out.pixels.extend(row.iter().map(|c| if *line == main && *c != vdp::HIDDEN { self.color(*c) } else { [0; 4] }));
        }
        true
    }

    fn configure(&mut self, s: &Settings) {
        let v = &mut self.hw.vdp.view;
        (v.sprite_limit, v.background, v.sprites) = (s.bool("sms.sprite_limit"), s.bool("sms.show_bg"), s.bool("sms.show_sprites"));
        for (v, k) in self.hw.volumes.iter_mut().zip(["square1", "square2", "square3", "noise"]) {
            *v = s.int(&format!("sms.vol_{k}")) as f32 / 100.0;
        }
        if self.hw.gg {
            self.ghosting = s.int("sms.ghosting") as u16 * 256 / 100;
            self.last.clear();
        } else {
            self.hw.control = match s.text("sms.control") {
                "pad" => Control::Pad,
                "phaser" => Control::Phaser,
                "paddle" => Control::Paddle,
                _ => self.auto_control,
            };
            self.hw.lit = false;
            self.hw.aim_offset = [s.int("sms.aim_x") as i32, s.int("sms.aim_y") as i32];
            self.hw.fm_volumes = ["sms.vol_fm", "sms.vol_fm_drums"].map(|k| s.int(k) as f32 / 100.0);
            self.crosshair = s.bool("sms.crosshair");
            (self.blue, self.crop_left) = (s.bool("sms.blue"), s.bool("sms.crop_left"));
        }
    }

    fn save_ram(&self) -> Option<Vec<u8>> {
        self.hw.cart.ram_used.then(|| self.hw.cart.ram.clone())
    }
    fn load_save_ram(&mut self, data: &[u8]) {
        let n = data.len().min(self.hw.cart.ram.len());
        self.hw.cart.ram[..n].copy_from_slice(&data[..n]);
        self.hw.cart.ram_used = true;
    }
    fn take_save_dirty(&mut self) -> bool {
        std::mem::take(&mut self.hw.cart.dirty)
    }

    fn save_state(&mut self) -> Vec<u8> {
        StateIo::save(TAG, &mut Snapshot(&mut self.cpu, &mut self.hw, &mut self.high_pass))
    }
    fn load_state(&mut self, data: &[u8]) -> Result<(), String> {
        let backup = self.save_state();
        let r = StateIo::load(TAG, data, &mut Snapshot(&mut self.cpu, &mut self.hw, &mut self.high_pass));
        if r.is_err() {
            StateIo::load(TAG, &backup, &mut Snapshot(&mut self.cpu, &mut self.hw, &mut self.high_pass))?;
        }
        self.hw.cart.dirty = true;
        r
    }
}
