//! Mega Drive.
//!
//! Écrit en Rust d'après ares (voir `THIRD-PARTY.md`).

mod cart;
mod pad;
mod svp;
mod vdp;

use cart::Cart;
use cpu_m68000::M68000;
use cpu_z80::Z80;
use emu_core::{BEHIND, Button, Core, Frame, Input, Kind, Media, Persist, Region as Memory, Scenery, SettingDef, Settings, StateIo, System, SystemInfo, persist};
use pad::{Port, Tap, TapKind};
use snd_sn76489::{Sn76489, level};
use snd_ym2612::Ym2612;
use vdp::{Source, Vdp, View};

const fn def(key: &'static str, group: &'static str, label: &'static str, help: &'static str, kind: Kind) -> SettingDef {
    SettingDef { key, group, label, help, kind, restart: false }
}
const VOL: Kind = Kind::Int { default: 100, min: 0, max: 100 };
const PADS: Kind = Kind::Choice(&[("auto", "Automatique"), ("3", "3 boutons"), ("6", "6 boutons")]);

static SETTINGS: &[SettingDef] = &[
    SettingDef { restart: true, ..def("md.region", "Console", "Pays de la console", "Automatique suit le jeu. En Europe, les jeux étaient un peu plus lents.",
        Kind::Choice(&[("auto", "Automatique"), ("us", "États-Unis (60 Hz)"), ("japan", "Japon (60 Hz)"), ("pal", "Europe (50 Hz)")])) },
    def("md.pad1", "Commandes", "Manette du joueur 1", "À changer si un ancien jeu réagit mal à la manette à 6 boutons.", PADS),
    def("md.pad2", "Commandes", "Manette du joueur 2", "Le modèle branché pour le joueur 2.", PADS),
    SettingDef { restart: true, ..def("md.tap", "Commandes", "Jouer à trois ou quatre", "L'adaptateur qui ajoutait des manettes. Electronic Arts avait le sien, pour ses propres jeux.",
        Kind::Choice(&[("auto", "Automatique"), ("none", "Débranchée"), ("team", "Team Player (Sega)"), ("team2", "Team Player, deuxième port"), ("four", "4 Way Play (Electronic Arts)")])) },
    def("md.swap", "Commandes", "Échanger A et C", "Pour sauter avec le premier bouton.", Kind::Bool(false)),
    def("md.colors", "Couleurs", "Rendu des couleurs", "La vraie console éclaircissait les couleurs sombres.",
        Kind::Choice(&[("console", "Comme la console"), ("linear", "Plus contrasté")])),
    def("md.sprite_limit", "Affichage", "Clignotement d'origine", "La console faisait clignoter les personnages quand il y en avait trop à l'écran. Coupez-le pour les voir tout le temps.", Kind::Bool(true)),
    def("md.stretch", "Affichage", "Même largeur pour tous les jeux", "Certains jeux ont une image plus étroite. Elle est élargie, comme sur un téléviseur.", Kind::Bool(true)),
    def("md.show_a", "Calques", "Décor principal", "Le plus souvent, là où l'on marche.", Kind::Bool(true)),
    def("md.show_b", "Calques", "Décor au loin", "Le plus souvent, le ciel et les montagnes.", Kind::Bool(true)),
    def("md.show_window", "Calques", "Score et menus", "La barre avec les vies, le score ou les textes.", Kind::Bool(true)),
    def("md.show_sprites", "Calques", "Personnages et objets", "Tout ce qui bouge. Coupez-les pour ne voir que le décor.", Kind::Bool(true)),
    def("md.map", "Carte automatique", "Décor de la carte", "Le jeu superpose plusieurs images : le sol, le fond au loin, les textes. La carte n'en dessine qu'une. Si ce n'est pas la bonne, essayez-en une autre.",
        Kind::Choice(&[("auto", "Automatique"), ("1", "Premier"), ("2", "Deuxième")])),
    def("md.filter", "Son", "Douceur du son", "Le son plus ou moins étouffé, selon le modèle de console.",
        Kind::Choice(&[("model1", "Première Mega Drive"), ("model2", "Mega Drive 2"), ("off", "Aucune")])),
    def("md.ladder", "Son", "Grésillement d'origine", "La première console grésillait dans les sons faibles. Coupez-le pour un son plus propre.", Kind::Bool(true)),
    def("md.vol_fm", "Volumes", "Tous les instruments", "Presque toute la musique d'un coup.", VOL),
    def("md.vol_psg", "Volumes", "Tous les petits sons", "Les bips, les mélodies simples et les bruitages, d'un coup.", VOL),
    def("md.vol_fm1", "Volumes", "Instrument 1", "L'un des six instruments de la musique : chaque jeu les choisit.", VOL),
    def("md.vol_fm2", "Volumes", "Instrument 2", "L'un des six instruments de la musique : chaque jeu les choisit.", VOL),
    def("md.vol_fm3", "Volumes", "Instrument 3", "L'un des six instruments de la musique : chaque jeu les choisit.", VOL),
    def("md.vol_fm4", "Volumes", "Instrument 4", "L'un des six instruments de la musique : chaque jeu les choisit.", VOL),
    def("md.vol_fm5", "Volumes", "Instrument 5", "L'un des six instruments de la musique : chaque jeu les choisit.", VOL),
    def("md.vol_fm6", "Volumes", "Instrument 6", "L'un des six instruments de la musique : chaque jeu les choisit.", VOL),
    def("md.vol_pcm", "Volumes", "Voix et batterie", "Les sons enregistrés : paroles, cris, tambours.", VOL),
    def("md.vol_square1", "Volumes", "Mélodie 1", "L'un des sons qui jouent l'air de la musique.", VOL),
    def("md.vol_square2", "Volumes", "Mélodie 2", "L'un des sons qui jouent l'air de la musique.", VOL),
    def("md.vol_square3", "Volumes", "Mélodie 3", "L'un des sons qui jouent l'air de la musique.", VOL),
    def("md.vol_noise", "Volumes", "Percussions et bruitages", "Le rythme, les explosions, le vent.", VOL),
];

const CLOCK: f64 = 315e6 / 88.0 * 15.0;
const CLOCK_PAL: f64 = 53_203_424.0;
/// Durée d'un échantillon de la puce FM, en cycles de l'horloge maîtresse.
const SAMPLE: u64 = 7 * 144;
const PSG: u64 = 15 * 16;

static INFO: SystemInfo = SystemInfo {
    id: "md", name: "Mega Drive", extensions: &["md", "gen", "smd", "68k", "bin"], fps: CLOCK / (3420 * 262) as f64,
    audio_rate: CLOCK / SAMPLE as f64,
    buttons: &[
        Button::Up, Button::Down, Button::Left, Button::Right, Button::A, Button::B, Button::C, Button::X, Button::Y,
        Button::Z, Button::Start, Button::Select,
    ],
    settings: SETTINGS, firmware: &[],
};
pub static SYSTEMS: [System; 1] = [System { info: &INFO, load: |m, s| Ok(Box::new(Md::new(m, s)?)) }];

#[derive(Clone, Copy, PartialEq, Debug)]
enum Region { Japan, Usa, Europe }

fn region(cart: &Cart, name: &str) -> Region {
    let n = name.to_lowercase();
    let has = |list: &[&str]| list.iter().any(|s| n.contains(s));
    if has(&["(usa", "(world", ", usa"]) {
        return Region::Usa;
    }
    if has(&["(europe", "(pal", "(e)"]) {
        return Region::Europe;
    }
    if has(&["(japan", "(j)"]) {
        return Region::Japan;
    }
    let code = String::from_utf8_lossy(cart.region()).trim().to_string();
    // Nouveau codage : un chiffre hexadécimal, un bit par région.
    let bits = match code.as_str() {
        "EUROPE" => 8,
        "JAPAN" => 1,
        c if c.len() == 1 && !matches!(c, "E") => c.chars().next().and_then(|c| c.to_digit(16)).unwrap_or(4),
        c => (c.contains('J') || c.contains('K')) as u32 | (c.contains('U') as u32) << 2 | (c.contains('E') as u32) << 3,
    };
    if bits & 4 != 0 || bits & 9 == 0 {
        Region::Usa
    } else if bits & 1 != 0 {
        Region::Japan
    } else {
        Region::Europe
    }
}

/// Ce que la puce vidéo peut lire pendant ses transferts.
struct Mem {
    cart: Cart,
    /// 64 Kio, dans l'ordre du 68000.
    ram: Vec<u8>,
}
impl Source for Mem {
    fn fetch(&self, a: u32) -> u16 {
        if a >= 0xE0_0000 {
            return word(&self.ram, a);
        }
        let v = self.cart.read(a, 0);
        self.cart.svp.as_ref().map_or(v, |s| s.delay(v))
    }
}
fn word(ram: &[u8], a: u32) -> u16 {
    let i = a as usize & 0xFFFE;
    u16::from_be_bytes([ram[i], ram[i + 1]])
}

struct Hw {
    /// Codes de triche en service.
    pub cheats: emu_core::cheat::Cheats,
    /// Horloge maîtresse, et où en est chaque puce.
    now: u64,
    vdp_next: u64,
    z80_time: u64,
    fm_time: u64,
    psg_time: u64,
    /// Cycles que le Z80 a volés au 68000 en passant par son bus.
    stolen: u32,
    refresh: [u32; 2],

    mem: Mem,
    vdp: Vdp,
    z80_ram: Vec<u8>,
    z80_bank: u32,
    z80_running: bool,
    bus_request: bool,
    bus_granted: bool,
    fm: Ym2612,
    psg: Sn76489,
    ports: [Port; 3],
    tap: Tap,
    region: Region,

    volumes: [f32; 4],
    fm_volume: f32,
    levels: [f32; 16],
    psg_sum: f32,
    psg_count: u32,
    audio: Vec<[f32; 2]>,
}
impl Persist for Hw {
    fn persist(&mut self, s: &mut StateIo) {
        for v in [&mut self.now, &mut self.vdp_next, &mut self.z80_time, &mut self.fm_time, &mut self.psg_time] {
            v.persist(s);
        }
        self.stolen.persist(s);
        self.refresh.persist(s);
        self.mem.cart.persist(s);
        self.mem.ram.persist(s);
        self.vdp.persist(s);
        self.z80_ram.persist(s);
        self.z80_bank.persist(s);
        for v in [&mut self.z80_running, &mut self.bus_request, &mut self.bus_granted] {
            v.persist(s);
        }
        self.fm.persist(s);
        self.psg.persist(s);
        self.ports.persist(s);
        self.psg_sum.persist(s);
        self.psg_count.persist(s);
    }
}

impl Hw {
    fn video(&mut self) {
        while self.vdp_next <= self.now {
            self.vdp_next += self.vdp.run(&self.mem) as u64;
        }
    }

    fn psg_until(&mut self, t: u64) {
        while self.psg_time + PSG <= t {
            self.psg_time += PSG;
            let out = self.psg.clock();
            self.psg_sum += out.iter().zip(self.volumes).map(|(a, v)| self.levels[*a as usize] * v).sum::<f32>();
            self.psg_count += 1;
        }
    }
    /// Rattrape le son : à appeler avant tout accès aux deux puces.
    fn sound(&mut self, t: u64) {
        while self.fm_time + SAMPLE <= t {
            self.fm_time += SAMPLE;
            self.psg_until(self.fm_time);
            let psg = std::mem::take(&mut self.psg_sum) / std::mem::take(&mut self.psg_count).max(1) as f32 * 0.15625;
            let fm = self.fm.clock();
            self.audio.push(fm.map(|v| v * self.fm_volume + psg));
        }
        self.psg_until(t);
    }

    fn z80_byte(&mut self, a: u32, t: u64) -> u8 {
        match a & 0x7FFF {
            a @ 0..=0x3FFF => self.z80_ram[a as usize & 0x1FFF],
            0x4000..=0x5FFF => {
                self.sound(t);
                self.fm.status()
            }
            _ => 0xFF,
        }
    }
    fn set_z80_byte(&mut self, a: u32, v: u8, t: u64) {
        match a & 0x7FFF {
            a @ 0..=0x3FFF => self.z80_ram[a as usize & 0x1FFF] = v,
            a @ 0x4000..=0x5FFF => {
                self.sound(t);
                if a & 1 == 0 { self.fm.set_address(a & 2 != 0, v) } else { self.fm.write(v) }
            }
            0x6000..=0x60FF => self.z80_bank = (v as u32 & 1) << 23 | self.z80_bank >> 1 & 0x7F_8000,
            0x7F00..=0x7FFF => {}
            _ => {}
        }
    }

    /// Le Z80 passe par le bus du 68000 : il attend la fin d'un transfert vidéo et le ralentit.
    fn borrow_bus(&mut self) {
        self.z80_time += 45;
        if self.vdp.dma_active {
            self.now = self.now.max(self.z80_time);
            self.video();
            while self.vdp.dma_active {
                self.now = self.vdp_next;
                self.video();
            }
            self.z80_time = self.z80_time.max(self.now);
        }
        self.stolen += 68;
    }

    fn io_read(&mut self, a: u32, open: u16) -> u16 {
        match a {
            0xA1_0000..=0xA1_00FF => {
                let v = match a >> 1 & 15 {
                    0 => {
                        let export = self.region != Region::Japan;
                        0x20 | (self.region == Region::Europe) as u8 * 0x40 | export as u8 * 0x80
                    }
                    r @ 1..=2 if self.tap.kind.holds(r as usize - 1, self.tap.on) => self.tap.read(r as usize - 1, self.now),
                    r @ 1..=3 => self.ports[r as usize - 1].read(self.now),
                    r @ 4..=6 => self.ports[r as usize - 4].control,
                    r => if r % 3 == 1 { 0xFF } else { 0 },
                };
                v as u16 * 0x101
            }
            0xA1_1100..=0xA1_11FF => open & !0x100 | (!(self.bus_granted && self.z80_running) as u16) << 8,
            0xA1_5000..=0xA1_50FF => self.mem.cart.svp.as_mut().map_or(open, |s| s.read_io(a, open)),
            _ => open,
        }
    }
    fn io_write(&mut self, upper: bool, lower: bool, a: u32, v: u16) {
        match a {
            0xA1_0000..=0xA1_00FF if lower => match a >> 1 & 15 {
                // Les ports suivent même sous une prise : eux sont dans les sauvegardes d'état.
                r @ 1..=3 => {
                    let port = r as usize - 1;
                    self.ports[port].write(v as u8, self.now);
                    if self.tap.kind.holds(port, self.tap.on) {
                        self.tap.write(port, v as u8, self.now);
                    }
                }
                r @ 4..=6 => {
                    let port = r as usize - 4;
                    self.ports[port].set_control(v as u8, self.now);
                    if self.tap.kind.holds(port, self.tap.on) {
                        self.tap.set_control(port, v as u8, self.now);
                    }
                }
                _ => {}
            },
            0xA1_5000..=0xA1_50FF => if let Some(s) = &mut self.mem.cart.svp { s.write_io(a, v) },
            0xA1_3000..=0xA1_30FF if lower => self.mem.cart.control(a, v),
            0xA1_1100..=0xA1_11FF if upper => self.bus_request = v & 0x100 != 0,
            _ => {}
        }
    }
}

impl cpu_z80::Bus for Hw {
    fn step(&mut self, clocks: u32) {
        self.z80_time += clocks as u64 * 15;
    }
    fn read(&mut self, a: u16) -> u8 {
        if a < 0x7F00 {
            return self.z80_byte(a as u32, self.z80_time);
        }
        self.borrow_bus();
        if a < 0x8000 {
            // Seuls les compteurs vidéo ont un sens ici.
            let v = if matches!(a as u8, 8..=15) { self.vdp.counters() } else if matches!(a as u8, 4..=7) { self.vdp.status(0) } else { 0xFFFF };
            return (v >> if a & 1 == 0 { 8 } else { 0 }) as u8;
        }
        let at = self.z80_bank | a as u32 & 0x7FFF;
        // Le Z80 ne sait pas relire la mémoire du 68000.
        let v = if at < 0xA0_0000 { self.mem.cart.read(at & !1, 0xFFFF) } else { 0xFFFF };
        (v >> if at & 1 == 0 { 8 } else { 0 }) as u8
    }
    fn write(&mut self, a: u16, v: u8) {
        if a < 0x7F00 {
            return self.set_z80_byte(a as u32, v, self.z80_time);
        }
        self.borrow_bus();
        if a < 0x8000 {
            match a as u8 {
                0x11 | 0x13 | 0x15 | 0x17 => {
                    self.sound(self.z80_time);
                    self.psg.write(v);
                }
                0..=3 if !self.vdp.fifo_full() => self.vdp.write_data(v as u16 * 0x101),
                4..=7 => self.vdp.write_control(v as u16 * 0x101),
                _ => {}
            }
            return;
        }
        let at = self.z80_bank | a as u32 & 0x7FFF;
        let (upper, w) = (at & 1 == 0, v as u16 * 0x101);
        match at {
            0..=0x9F_FFFF => self.mem.cart.write(upper, !upper, at & !1, w),
            0xA1_0000..=0xA1_FFFF => self.io_write(upper, !upper, at & !1, w),
            0xE0_0000..=0xFF_FFFF => self.mem.ram[at as usize & 0xFFFF] = v,
            _ => {}
        }
    }
    fn input(&mut self, _: u16) -> u8 {
        0xFF
    }
    fn output(&mut self, _: u16, _: u8) {}
}

/// Tout ce que voit le 68000.
struct Board {
    hw: Hw,
    z80: Z80,
    open: u16,
}
persist!(Board { hw, z80 });

impl Board {
    fn advance(&mut self, clocks: u32) {
        let h = &mut self.hw;
        let clocks = clocks + h.stolen / 7;
        h.stolen %= 7;
        h.refresh.iter_mut().for_each(|r| *r += clocks);
        h.now += clocks as u64 * 7;
        let Cart { svp, rom, .. } = &mut h.mem.cart;
        if let Some(s) = svp {
            s.run(h.now, h.vdp.hblank, rom);
        }
        h.video();
        if !h.z80_running || h.bus_granted {
            h.z80_time = h.z80_time.max(h.now);
            h.bus_granted = h.bus_request;
            return;
        }
        while h.z80_time < h.now {
            if h.bus_request {
                h.bus_granted = true;
                return;
            }
            if h.vdp.z80_int {
                self.z80.irq(h, 0xFF);
            }
            self.z80.step(h);
        }
    }

    /// Attente due au rafraîchissement des mémoires : `ram` pour celle de la console.
    fn refresh(&mut self, ram: bool) {
        let (low, high, len) = if ram { (113, 132, 3) } else { (121, 128, 2) };
        let r = &mut self.hw.refresh[ram as usize];
        *r %= high;
        if *r < low {
            return;
        }
        let wait = len.min(high - *r);
        self.advance(wait);
        let r = &mut self.hw.refresh[ram as usize];
        *r = if ram { 0 } else { r.saturating_sub(high) };
    }

    /// Un transfert vidéo ou un accès du Z80 tient le bus.
    fn wait_bus(&mut self) {
        while self.hw.vdp.dma_active {
            self.advance(2);
        }
    }

    fn set_z80_reset(&mut self, running: bool) {
        if running && !self.hw.z80_running {
            self.z80.reset();
            self.hw.sound(self.hw.now);
            self.hw.fm.reset();
            self.hw.bus_granted = self.hw.bus_request;
        }
        self.hw.z80_running = running;
    }
}

impl cpu_m68000::Bus for Board {
    fn idle(&mut self, clocks: u32) {
        self.advance(clocks);
    }
    fn wait(&mut self, clocks: u32) {
        self.advance(clocks);
    }
    fn lockable(&self) -> bool {
        // Le bus de la console ne sait pas garder la main : l'écriture de TAS se perd.
        false
    }

    fn read(&mut self, upper: bool, _: bool, a: u32) -> u16 {
        self.wait_bus();
        let open = self.open;
        let v = match a >> 20 {
            0..=7 => {
                self.refresh(false);
                self.hw.cheats.word(a, self.hw.mem.cart.read(a, open), true)
            }
            8 | 9 => self.hw.cheats.word(a, self.hw.mem.cart.read(a, open), true),
            0xA if a < 0xA1_0000 => {
                if !(self.hw.bus_granted && self.hw.z80_running) {
                    open
                } else {
                    self.advance(1);
                    self.hw.z80_byte(a | !upper as u32, self.hw.now) as u16 * 0x101
                }
            }
            0xA | 0xB => self.hw.io_read(a, open),
            0xC | 0xD => {
                if a & 0x07_00E0 != 0 {
                    open
                } else {
                    match a & 0x1C {
                        0 => {
                            let mut patience = 4000;
                            while !self.hw.vdp.prefetch_ready() && patience > 0 {
                                self.advance(1);
                                patience -= 1;
                            }
                            self.hw.vdp.read_data()
                        }
                        4 => self.hw.vdp.status(open),
                        8 | 12 => self.hw.vdp.counters(),
                        _ => open,
                    }
                }
            }
            _ => {
                self.refresh(true);
                word(&self.hw.mem.ram, a)
            }
        };
        self.open = v;
        v
    }

    fn write(&mut self, upper: bool, lower: bool, a: u32, v: u16) {
        self.wait_bus();
        match a >> 20 {
            0..=7 => {
                self.refresh(false);
                self.hw.mem.cart.write(upper, lower, a, v);
            }
            8 | 9 => self.hw.mem.cart.write(upper, lower, a, v),
            0xA if a < 0xA1_0000 => {
                if self.hw.bus_granted && self.hw.z80_running {
                    self.advance(1);
                    // Un mot n'écrit que son octet de poids fort.
                    let b = if upper { v >> 8 } else { v } as u8;
                    self.hw.set_z80_byte(a | !upper as u32, b, self.hw.now);
                }
            }
            0xA if a & 0xFF_FF00 == 0xA1_1200 => if upper { self.set_z80_reset(v & 0x100 != 0) },
            0xA | 0xB => self.hw.io_write(upper, lower, a, v),
            0xC | 0xD => {
                if a & 0x07_00E0 != 0 {
                    return;
                }
                match a & 0x1C {
                    0 => {
                        while self.hw.vdp.fifo_full() {
                            self.advance(1);
                        }
                        self.hw.vdp.write_data(v);
                    }
                    4 => self.hw.vdp.write_control(v),
                    0x10 | 0x14 if lower => {
                        self.hw.sound(self.hw.now);
                        self.hw.psg.write(v as u8);
                    }
                    _ => {}
                }
            }
            _ => {
                self.refresh(true);
                let i = a as usize & 0xFFFE;
                if upper {
                    self.hw.mem.ram[i] = (v >> 8) as u8;
                }
                if lower {
                    self.hw.mem.ram[i + 1] = v as u8;
                }
            }
        }
    }
}

struct Md {
    cpu: M68000,
    board: Board,
    high_pass: [[f32; 2]; 2],
    low_pass: [f32; 2],
    smooth: f32,
    colors: Vec<[u8; 4]>,
    auto_six: bool,
    swap: bool,
    stretch: bool,
    /// Chemin parcouru par chaque plan : le décor du jeu est celui qui défile le plus.
    travel: [f32; 2],
    /// Chemin de l'un par rapport à l'autre : nul quand ils forment un seul décor.
    apart: f32,
    last_scroll: [[i32; 2]; 2],
    /// Plan imposé par le joueur pour la carte.
    layer: Option<usize>,
}

struct Snapshot<'a>(&'a mut M68000, &'a mut Board, &'a mut [[f32; 2]; 2], &'a mut [f32; 2]);
impl Persist for Snapshot<'_> {
    fn persist(&mut self, s: &mut StateIo) {
        self.0.persist(s);
        self.1.persist(s);
        self.2.persist(s);
        self.3.persist(s);
    }
}
const TAG: &[u8; 8] = b"MRMD\0\0\0\x01";
macro_rules! snapshot {
    ($s:expr) => {
        &mut Snapshot(&mut $s.cpu, &mut $s.board, &mut $s.high_pass, &mut $s.low_pass)
    };
}

impl Md {
    fn new(media: Media, s: &Settings) -> Result<Self, String> {
        let cart = Cart::new(media.rom)?;
        let region = match s.text("md.region") {
            "us" => Region::Usa,
            "japan" => Region::Japan,
            "pal" => Region::Europe,
            _ => region(&cart, &media.name),
        };
        let auto_six = cart.devices().contains(&b'6');
        let view = View { sprite_limit: true, plane_a: true, plane_b: true, window: true, sprites: true };
        let hw = Hw {
            cheats: Default::default(),
            now: 0, vdp_next: 16, z80_time: 0, fm_time: 0, psg_time: 0, stolen: 0, refresh: [0; 2],
            mem: Mem { cart, ram: vec![0; 0x1_0000] }, vdp: Vdp::new(region == Region::Europe, view),
            z80_ram: vec![0; 0x2000], z80_bank: 0, z80_running: false, bus_request: false, bus_granted: false,
            fm: Ym2612::default(), psg: Sn76489::default(), ports: Default::default(), tap: Tap::default(), region, volumes: [1.0; 4],
            fm_volume: 1.0, levels: std::array::from_fn(|i| level(i as u8)), psg_sum: 0.0, psg_count: 0, audio: vec![],
        };
        let mut c = Self {
            cpu: M68000::new(), board: Board { hw, z80: Z80::new(), open: 0 }, high_pass: [[0.0; 2]; 2],
            low_pass: [0.0; 2], smooth: 1.0, colors: vec![], auto_six, swap: false, stretch: true, travel: [0.0; 2], apart: 0.0,
            last_scroll: [[0; 2]; 2], layer: None,
        };
        c.configure(s);
        c.reset();
        Ok(c)
    }

    /// Plan qui porte le décor : le plus mobile, le plan A à égalité.
    fn ground(&self) -> usize {
        self.layer.unwrap_or((self.travel[1] > self.travel[0] * 1.5 + 200.0) as usize)
    }
    fn follow_scroll(&mut self) {
        let v = &self.board.hw.vdp;
        let (wrap, height) = (v.wrap(), v.height());
        // Écran éteint : un autre lieu va s'afficher.
        if v.planes.iter().all(|p| p[..height * vdp::WIDTH].iter().step_by(61).all(|c| *c == vdp::HIDDEN)) {
            (self.travel, self.apart) = ([0.0; 2], 0.0);
        }
        let mut moves = [[0; 2]; 2];
        for i in 0..2 {
            let lines = &v.scrolls[i][..height];
            let now = emu_core::main_scroll(lines);
            // Un arrière-plan défile souvent par bandes, à des vitesses différentes.
            let share = lines.iter().filter(|l| **l == now).count() as f32 / height as f32;
            moves[i] = [0, 1].map(|k| {
                let d = (now[k] - self.last_scroll[i][k]).rem_euclid(wrap[k]);
                if d > wrap[k] / 2 { d - wrap[k] } else { d }
            });
            let d = moves[i][0].abs() + moves[i][1].abs();
            // Un saut est un changement d'écran, pas un mouvement.
            if d < 40 {
                self.travel[i] = self.travel[i] * 0.9998 + d as f32 * share * share;
            }
            self.last_scroll[i] = now;
        }
        let gap = (moves[0][0] - moves[1][0]).abs() + (moves[0][1] - moves[1][1]).abs();
        if gap < 40 {
            self.apart = self.apart * 0.9998 + gap as f32;
        }
    }
}

impl Core for Md {
    fn info(&self) -> &'static SystemInfo {
        &INFO
    }
    fn fps(&self) -> f64 {
        if self.board.hw.vdp.pal { CLOCK_PAL / (3420.0 * 313.0) } else { INFO.fps }
    }
    fn audio_rate(&self) -> f64 {
        if self.board.hw.vdp.pal { CLOCK_PAL / SAMPLE as f64 } else { INFO.audio_rate }
    }

    fn reset(&mut self) {
        let h = &mut self.board.hw;
        h.vdp = Vdp::new(h.vdp.pal, h.vdp.view);
        h.vdp_next = h.now + 16;
        h.mem.cart.reset();
        h.fm.reset();
        h.psg = Sn76489::default();
        (h.z80_running, h.bus_request, h.bus_granted, h.z80_bank) = (false, false, false, 0);
        h.ports.iter_mut().chain(&mut h.tap.pads).for_each(Port::reset);
        self.board.z80 = Z80::new();
        self.cpu.reset(&mut self.board);
    }

    fn run_frame(&mut self, input: &Input, out: &mut Frame) {
        for i in 0..self.board.hw.cheats.writes.len() {
            let p = self.board.hw.cheats.writes[i];
            let (a, ram) = (p.addr as usize & 0xFFFF, &mut self.board.hw.mem.ram);
            if p.wide {
                ram[a & !1..][..2].copy_from_slice(&p.value.to_be_bytes());
            } else {
                ram[a] = p.value as u8;
            }
        }
        for (port, pad) in self.board.hw.ports.iter_mut().zip(input.pads) {
            port.set_pad(pad, self.swap);
        }
        // Sur le deuxième port, la prise porte les joueurs 2 et suivants.
        let Hw { tap, ports, now, .. } = &mut self.board.hw;
        for i in 0..2 {
            if tap.kind.holds(i, tap.on) {
                tap.set_control(i, ports[i].control, *now);
            }
        }
        for (port, pad) in tap.pads.iter_mut().zip(input.pads.into_iter().skip(tap.on)) {
            port.set_pad(pad, self.swap);
        }
        self.board.hw.vdp.frame_done = false;
        while !self.board.hw.vdp.frame_done {
            let irq = self.board.hw.vdp.irq;
            if irq != 0 {
                let level = if irq & 2 != 0 && self.cpu.i < 6 { 6 } else if irq & 1 != 0 && self.cpu.i < 4 { 4 } else { 0 };
                if level > 0 {
                    self.board.hw.vdp.acknowledge(level);
                    self.cpu.interrupt(&mut self.board, level);
                    continue;
                }
            }
            self.cpu.step(&mut self.board);
        }
        let h = &mut self.board.hw;
        h.sound(h.now);
        out.audio.clear();
        for s in h.audio.drain(..) {
            out.audio.push(std::array::from_fn(|i| {
                let low = &mut self.low_pass[i];
                *low += (s[i] - *low) * self.smooth;
                let [x, y] = &mut self.high_pass[i];
                *y = *low - *x + *y * 0.99765;
                *x = *low;
                *y
            }));
        }

        let v = &self.board.hw.vdp;
        let height = v.height() << v.doubled() as usize;
        // Une image peut mêler les deux largeurs : on prend alors la plus grande.
        let wide = v.widths[..height].iter().any(|w| *w == 320);
        let full = v.pal as u8 as f64 * (41.0 / 37.0 - 32.0 / 35.0) + 32.0 / 35.0;
        (out.width, out.height) = (if wide { 320 } else { 256 }, height);
        out.pixel_aspect = if wide || !self.stretch { full } else { full * 1.25 } * if v.doubled() { 2.0 } else { 1.0 };
        out.pixels.clear();
        for y in 0..height {
            let row = &v.pixels[y * vdp::WIDTH..][..vdp::WIDTH];
            if wide && v.widths[y] == 256 {
                out.pixels.extend((0..320).map(|x| self.colors[row[x * 256 / 320] as usize & 0x7FF]));
            } else {
                out.pixels.extend(row[..out.width].iter().map(|c| self.colors[*c as usize & 0x7FF]));
            }
        }
        self.follow_scroll();
    }

    fn set_cheats(&mut self, list: &[emu_core::cheat::Patch]) {
        self.board.hw.cheats = emu_core::cheat::Cheats::new(list, |a| a >= 0xE0_0000);
    }

    fn memory(&self, region: Memory) -> &[u8] {
        let h = &self.board.hw;
        match region {
            Memory::Rom => &h.mem.cart.rom,
            Memory::Ram => &h.mem.ram,
            Memory::Vram => &h.vdp.vram,
            Memory::SaveRam => &h.mem.cart.ram,
            Memory::High => &h.z80_ram,
        }
    }

    fn sprites(&self, out: &mut Vec<emu_core::Sprite>) {
        self.board.hw.vdp.list(out);
    }
    fn scenery(&self, out: &mut Scenery) -> bool {
        let v = &self.board.hw.vdp;
        let (i, height) = (self.ground(), v.height());
        let width = v.widths[height / 2] as usize;
        let lines = &v.scrolls[i][..height];
        let main = emu_core::main_scroll(lines);
        let together = self.layer.is_none() && self.travel[0] > 24.0 && self.apart < self.travel[0] * 0.05;
        let still = self.layer.is_none() && self.travel[i] <= 24.0;
        (out.width, out.height, out.wrap, out.scroll) = (width, height, v.wrap(), main);
        out.pixels.clear();
        for (y, line) in lines.iter().enumerate() {
            let row = |i: usize| &v.planes[i][y * vdp::WIDTH..][..width];
            out.pixels.extend(row(i).iter().zip(row(1 - i)).map(|(c, other)| {
                let hidden = |c: u8| c == vdp::HIDDEN;
                let behind = hidden(*c) || !hidden(*other) && i == 0 && c & vdp::PRIORITY < other & vdp::PRIORITY;
                let c = if together && behind { *other } else { *c };
                let color = |c: u8| self.colors[(1 << 9 | v.cram[c as usize & 63]) as usize];
                if *line == main && !hidden(c) {
                    color(c)
                } else if still && !hidden(*other) {
                    let [r, g, b, _] = color(*other);
                    [r, g, b, BEHIND]
                } else {
                    [0; 4]
                }
            }));
        }
        true
    }

    fn configure(&mut self, s: &Settings) {
        self.layer = s.text("md.map").parse().ok().map(|n: usize| n - 1);
        let h = &mut self.board.hw;
        h.vdp.view = View {
            sprite_limit: s.bool("md.sprite_limit"), plane_a: s.bool("md.show_a"), plane_b: s.bool("md.show_b"),
            window: s.bool("md.show_window"), sprites: s.bool("md.show_sprites"),
        };
        for (p, k) in h.ports.iter_mut().zip(["md.pad1", "md.pad2"]) {
            p.six = match s.text(k) { "3" => false, "6" => true, _ => self.auto_six };
        }
        let tap = match s.text("md.tap") {
            "auto" if h.mem.cart.devices().contains(&b'4') => "team2",
            "auto" if h.mem.cart.four_way() => "four",
            v => v,
        };
        h.tap.on = (tap == "team2") as usize;
        h.tap.kind = match tap { "team" | "team2" => TapKind::TeamPlayer, "four" => TapKind::FourWay, _ => TapKind::None };
        for (i, p) in h.tap.pads.iter_mut().enumerate() {
            p.six = match s.text(if i + h.tap.on == 0 { "md.pad1" } else { "md.pad2" }) { "3" => false, "6" => true, _ => self.auto_six };
        }
        let vol = |k: &str| s.int(k) as f32 / 100.0;
        h.fm.volumes = ["1", "2", "3", "4", "5", "6"].map(|n| vol(&format!("md.vol_fm{n}"))).into_iter().chain([vol("md.vol_pcm")]).collect::<Vec<_>>().try_into().unwrap();
        h.fm.ladder = s.bool("md.ladder");
        h.fm_volume = vol("md.vol_fm");
        h.volumes = ["square1", "square2", "square3", "noise"].map(|k| vol(&format!("md.vol_{k}")) * vol("md.vol_psg"));
        (self.swap, self.stretch) = (s.bool("md.swap"), s.bool("md.stretch"));
        // Filtre passe-bas du premier ordre, coupure en hertz.
        let cut = match s.text("md.filter") { "off" => 0.0, "model2" => 5700.0, _ => 2840.0 };
        self.smooth = if cut == 0.0 { 1.0 } else { 1.0 - (-2.0 * std::f64::consts::PI * cut / self.audio_rate()).exp() as f32 };
        let measured = [
            [0, 29, 52, 70, 87, 101, 116, 130],
            [0, 52, 87, 116, 144, 172, 206, 255],
            [130, 144, 158, 172, 187, 206, 228, 255],
        ];
        let linear = s.text("md.colors") == "linear";
        self.colors = (0..0x800usize).map(|c| {
            let mode = (c >> 9).min(2);
            let f = |v: usize| {
                let v = v & 7;
                if !linear { measured[mode][v] } else { ([v, v * 2, v + 7][mode] * 255 / 14) as u8 }
            };
            [f(c), f(c >> 3), f(c >> 6), 255]
        }).collect();
    }

    fn save_ram(&self) -> Option<Vec<u8>> {
        let c = &self.board.hw.mem.cart;
        c.has_save().then(|| c.ram.clone())
    }
    fn load_save_ram(&mut self, data: &[u8]) {
        let ram = &mut self.board.hw.mem.cart.ram;
        let n = data.len().min(ram.len());
        ram[..n].copy_from_slice(&data[..n]);
    }
    fn take_save_dirty(&mut self) -> bool {
        std::mem::take(&mut self.board.hw.mem.cart.dirty)
    }

    fn save_state(&mut self) -> Vec<u8> {
        StateIo::save(TAG, snapshot!(self))
    }
    fn load_state(&mut self, data: &[u8]) -> Result<(), String> {
        let backup = self.save_state();
        let r = StateIo::load(TAG, data, snapshot!(self));
        if r.is_err() {
            StateIo::load(TAG, &backup, snapshot!(self))?;
        }
        self.board.hw.mem.cart.dirty = true;
        r
    }
}
