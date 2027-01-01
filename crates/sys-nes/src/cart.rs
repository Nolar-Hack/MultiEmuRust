//! Cartouches : une cinquantaine de circuits, repérés par le numéro de l'en-tête iNES.
//!
//! Adapté en Rust d'ares (voir `THIRD-PARTY.md`).

use crate::fds::Fds;
use crate::mmc5::Mmc5;
use crate::sound::Expansion;
use emu_core::i2c::I2c;
use emu_core::{Persist, StateIo, persist};

/// D'où vient une page de mémoire vidéo.
pub const CHR: u8 = 0;
pub const CIRAM: u8 = 1;
/// Mémoire vidéo de la cartouche, quand elle s'ajoute à une mémoire morte.
pub const EXTRA: u8 = 2;

pub const VERTICAL: u8 = 0;
pub const HORIZONTAL: u8 = 1;
const FIRST: u8 = 2;

/// Contenu de l'emplacement 6000-7FFF.
const OPEN: u8 = 0;
const RAM: u8 = 1;
const ROM: u8 = 2;

#[derive(Default, Clone, Copy)]
struct Irq {
    line: bool,
    enable: bool,
    /// Autorisation à reprendre après l'acquittement.
    again: bool,
    mode: u8,
    latch: u16,
    counter: u16,
    scaler: i32,
    /// Cycles pendant lesquels une nouvelle montée de l'adresse ne compte pas.
    quiet: u8,
    late: u8,
    a12: bool,
    toggle: bool,
}
persist!(Irq { line, enable, again, mode, latch, counter, scaler, quiet, late, a12, toggle });

pub struct Cart {
    pub mapper: u16,
    sub: u8,
    pub prg: Vec<u8>,
    pub chr: Vec<u8>,
    chr_ram: bool,
    pub extra: Vec<u8>,
    pub ram: Vec<u8>,
    pub battery: bool,
    pub dirty: bool,
    pub ciram: Vec<u8>,
    pub region_byte: Option<u8>,
    four: bool,
    conflicts: bool,

    prg_map: [u32; 4],
    low: (u8, u32, bool),
    chr_map: [u32; 8],
    chr_src: [u8; 8],
    nt_map: [u32; 4],
    nt_src: [u8; 4],
    r: [u16; 16],
    m: [u8; 8],
    irq: Irq,
    delay: u8,
    latch: [bool; 2],
    eeprom: I2c,
    pub sound: Expansion,
    pub mmc5: Mmc5,
    pub fds: Fds,
}
impl Persist for Cart {
    fn persist(&mut self, s: &mut StateIo) {
        if self.chr_ram {
            self.chr.persist(s);
        }
        self.extra.persist(s);
        self.ram.persist(s);
        self.ciram.persist(s);
        self.prg_map.persist(s);
        self.low.0.persist(s);
        self.low.1.persist(s);
        self.low.2.persist(s);
        self.chr_map.persist(s);
        self.chr_src.persist(s);
        self.nt_map.persist(s);
        self.nt_src.persist(s);
        self.r.persist(s);
        self.m.persist(s);
        self.irq.persist(s);
        self.delay.persist(s);
        self.latch.persist(s);
        self.eeprom.persist(s);
        self.sound.persist(s);
        self.mmc5.persist(s);
        if self.mapper == 20 {
            self.fds.persist(s);
        }
    }
}

/// Pour chaque réglage, où va chaque fil d'adresse : la même ligne de la colonne 0 donne sa place dans le fichier.
const PRG_JUMBLE: [&[u32]; 4] = [&[16, 17, 15, 14], &[17, 16, 14, 15], &[14, 15, 16, 17], &[15, 14, 17, 16]];
const CHR_JUMBLE: [&[u32]; 8] = [
    &[15, 12, 16, 17, 14, 13], &[14, 15, 13, 12, 17, 16], &[12, 13, 14, 15, 16, 17], &[16, 14, 12, 13, 17, 15],
    &[15, 13, 17, 16, 12, 14], &[14, 12, 15, 16, 17, 13], &[13, 16, 14, 15, 12, 17], &[12, 15, 16, 17, 13, 14],
];
fn jumble(bank: u32, table: &[&[u32]], how: u16, base: u32) -> u32 {
    let (from, to) = (table[how as usize % table.len()], table[0]);
    let moved = from.iter().zip(to).map(|(a, b)| (bank >> (a - base) & 1) << (b - base)).sum::<u32>();
    let mask = from.iter().map(|a| 1 << (a - base)).sum::<u32>();
    bank & !mask | moved
}

/// Variante sans numéro officiel.
const ODD: u8 = 99;

fn pad(mut v: Vec<u8>, unit: usize) -> Vec<u8> {
    v.resize(v.len().max(1).next_multiple_of(unit), 0xFF);
    v
}

impl Cart {
    pub fn new(rom: Vec<u8>, name: &str) -> Result<Self, String> {
        if rom.len() < 16 || &rom[..4] != b"NES\x1A" {
            return Err("ce fichier n'a pas l'en-tête d'un jeu NES".into());
        }
        let h: [u8; 16] = rom[..16].try_into().unwrap();
        let v2 = h[7] & 0x0C == 8;
        // Vieux fichiers signés dans l'en-tête : le quartet haut n'y vaut rien.
        let clean = v2 || h[12..].iter().all(|b| *b == 0);
        let number = (h[6] >> 4) as u16 | if clean { h[7] as u16 & 0xF0 } else { 0 } | if v2 { (h[8] as u16 & 15) << 8 } else { 0 };
        let mapper = match number {
            // Mêmes circuits sous un autre numéro.
            144 => 11,
            155 => 1,
            248 => 115,
            225 => 255,
            // Rangée comme la 150, malgré son en-tête.
            243 if name.contains("Tough Cop") => 150,
            n => n,
        };
        let mut sub = if v2 { h[8] >> 4 } else { 0 };
        let size = |low: u8, high: u8, unit: usize| {
            if v2 && high == 15 { (1usize << (low >> 2).min(28)) * ((low as usize & 3) * 2 + 1) } else { (low as usize | if v2 { (high as usize) << 8 } else { 0 }) * unit }
        };
        let (prg_size, chr_size) = (size(h[4], h[9] & 15, 0x4000), size(h[5], h[9] >> 4, 0x2000));
        let start = 16 + if h[6] & 4 != 0 { 512 } else { 0 };
        let rest = rom.get(start..).unwrap_or(&[]);
        if rest.is_empty() || prg_size == 0 {
            return Err("fichier NES incomplet".into());
        }
        let cut = prg_size.min(rest.len());
        let mut prg = pad(rest[..cut].to_vec(), 0x2000);
        if prg.len() < 0x4000 {
            prg.extend_from_within(..);
        }
        let mut chr = rest[cut..(cut + chr_size).min(rest.len())].to_vec();
        let ram_size = |b: u8| if b & 15 == 0 { 0 } else { 64usize << (b & 15) };
        let chr_ram = chr.is_empty();
        chr = if chr_ram {
            vec![0; if v2 { ram_size(h[11]).max(ram_size(h[11] >> 4)).max(0x2000) } else { match mapper { 30 | 28 | 29 | 111 => 0x8000, 13 => 0x4000, _ => 0x2000 } }]
        } else {
            pad(chr, 0x400)
        };
        let battery = h[6] & 2 != 0;
        let mut ram = if v2 { (ram_size(h[10]) + ram_size(h[10] >> 4)).max(if battery { 0x2000 } else { 0 }) } else {
            match mapper { 5 => 0x1_0000, 1 if prg.len() > 0x4_0000 => 0x8000, _ => 0x2000 }
        };
        let extra = match mapper { 119 => 0x2000, 74 => 0x800, 77 => 0x2000, 99 => 0x1000, _ => 0x1000 };
        let mut battery = battery;
        match mapper {
            // Sauvegardes dans une petite puce série.
            157 => (ram, battery) = (256, true),
            16 if battery || !v2 => (ram, battery) = (256, true),
            159 => (ram, battery) = (128, true),
            4 if sub == 1 => ram = 0x400,
            80 | 207 => ram = 0x80,
            78 if sub == 0 => sub = if h[6] & 8 != 0 || name.contains("Holy Diver") { 3 } else { 1 },
            // Deux variantes : bit 0 du jeu toujours gagnant, sauvegarde toujours ouverte.
            1 | 11 if number != mapper => sub = ODD,
            34 if sub == 0 => sub = if chr_ram || chr.len() <= 0x2000 { 2 } else { 1 },
            _ => {}
        }
        let four = h[6] & 8 != 0 && !matches!(mapper, 30 | 78 | 111);
        let mut c = Self {
            mapper, sub, prg, chr, chr_ram, extra: vec![0; extra], ram: vec![0; ram], battery, dirty: false,
            ciram: vec![0; 0x800], region_byte: v2.then_some(h[12] & 3), four,
            conflicts: matches!((mapper, sub), (2 | 3 | 7, 2) | (185, _)),
            prg_map: [0; 4], low: (if ram > 0 { RAM } else { OPEN }, 0, true), chr_map: [0; 8], chr_src: [CHR; 8],
            nt_map: [0; 4], nt_src: [CIRAM; 4], r: [0; 16], m: [0; 8], irq: Irq::default(), delay: 0, latch: [false; 2],
            eeprom: I2c::new(ram), sound: Expansion::new(mapper), mmc5: Mmc5::new(ram), fds: Fds::default(),
        };
        // Miroir de l'en-tête, retenu pour les circuits qui ne le changent pas.
        c.m[7] = if h[6] & 1 != 0 { VERTICAL } else { HORIZONTAL };
        if mapper == 30 && h[6] & 9 == 8 {
            c.m[7] = FIRST;
        }
        c.power()?;
        Ok(c)
    }

    /// Lecteur de disquettes : 32 Kio de mémoire vive et le bios.
    pub fn disk(sides: Vec<Vec<u8>>, bios: Vec<u8>) -> Self {
        let mut c = Self {
            mapper: 20, sub: 0, prg: pad(bios, 0x2000), chr: vec![0; 0x2000], chr_ram: true, extra: vec![], ram: vec![0; 0x8000],
            battery: false, dirty: false, ciram: vec![0; 0x800], region_byte: Some(0), four: false, conflicts: false,
            prg_map: [0; 4], low: (RAM, 0, true), chr_map: [0; 8], chr_src: [CHR; 8], nt_map: [0; 4], nt_src: [CIRAM; 4],
            r: [0; 16], m: [0; 8], irq: Irq::default(), delay: 0, latch: [false; 2], eeprom: I2c::new(256),
            sound: Expansion::new(20), mmc5: Mmc5::new(0), fds: Fds::new(sides),
        };
        c.power().expect("lecteur connu");
        c
    }

    // ---- Pages

    fn prg8(&mut self, slot: usize, bank: i32) {
        self.prg_map[slot] = bank.rem_euclid((self.prg.len() / 0x2000) as i32) as u32 * 0x2000;
    }
    fn prg16(&mut self, slot: usize, bank: i32) {
        self.prg8(slot, bank * 2);
        self.prg8(slot + 1, bank * 2 + 1);
    }
    fn prg32(&mut self, bank: i32) {
        self.prg16(0, bank * 2);
        self.prg16(2, bank * 2 + 1);
    }
    fn video(&mut self, src: u8) -> &mut Vec<u8> {
        match src { CHR => &mut self.chr, CIRAM => &mut self.ciram, _ => &mut self.extra }
    }
    fn chr1(&mut self, slot: usize, bank: u32) {
        self.chr_page(slot, CHR, bank);
    }
    fn chr_page(&mut self, slot: usize, src: u8, bank: u32) {
        let pages = (self.video(src).len() / 0x400).max(1) as u32;
        (self.chr_src[slot], self.chr_map[slot]) = (src, bank % pages * 0x400);
    }
    fn chr2(&mut self, slot: usize, bank: u32) {
        (0..2).for_each(|i| self.chr1(slot + i, bank * 2 + i as u32));
    }
    fn chr4(&mut self, slot: usize, bank: u32) {
        (0..4).for_each(|i| self.chr1(slot + i, bank * 4 + i as u32));
    }
    fn chr8(&mut self, bank: u32) {
        (0..8).for_each(|i| self.chr1(i, bank * 8 + i as u32));
    }
    fn table(&mut self, slot: usize, src: u8, bank: u32) {
        let pages = (self.video(src).len() / 0x400).max(1) as u32;
        (self.nt_src[slot], self.nt_map[slot]) = (src, bank % pages * 0x400);
    }
    fn mirror(&mut self, m: u8) {
        if self.four {
            return (0..4).for_each(|i| self.table(i, EXTRA, i as u32));
        }
        let t = match m & 3 { 0 => [0, 1, 0, 1], 1 => [0, 0, 1, 1], 2 => [0; 4], _ => [1; 4] };
        (0..4).for_each(|i| self.table(i, CIRAM, t[i]));
    }

    fn power(&mut self) -> Result<(), String> {
        (self.r, self.irq) = ([0; 16], Irq::default());
        self.m[..7].fill(0);
        self.prg16(0, 0);
        self.prg16(2, -1);
        self.chr8(0);
        self.mirror(self.m[7]);
        let all = [0, 2, 4, 5, 6, 7, 0, 1];
        match self.mapper {
            0 | 2 | 3 | 71 | 87 | 93 | 94 | 185 | 73 | 75 | 180 | 89 | 78 | 152 | 70 | 184 | 65 | 67 | 68 | 9 | 10 | 16 | 157 | 159 | 18 | 32 | 33 | 48 | 80
            | 207 | 82 | 24 | 26 | 85 | 21 | 22 | 23 | 25 | 69 | 19 | 210 | 97 | 72 | 92 | 232 | 77 | 13 | 20 | 29 | 112 | 143 | 149 => {}
            1 => {
                (self.m[1], self.m[2], self.r[1]) = (1, 1, 1);
                self.mmc1();
            }
            4 | 12 | 37 | 47 | 64 | 74 | 76 | 88 | 95 | 115 | 118 | 119 | 154 | 158 | 189 | 192 | 206 | 245 | 249 => {
                self.r[..8].copy_from_slice(&all);
                self.r[15] = !0;
                self.m[4] = 0x80;
                self.mmc3();
            }
            5 | 7 | 11 | 34 | 66 | 79 | 99 | 113 | 140 | 146 | 148 | 111 | 15 | 36 | 38 | 41 | 46 | 107 | 133 | 177 | 216 | 228 | 234 | 240 | 241 | 242 | 255
            | 132 | 136 | 147 | 172 | 173 | 137 | 138 | 139 | 141 | 150 | 243 => self.prg32(0),
            117 | 91 => {}
            90 | 209 | 211 => self.jingtai(),
            163 => self.nanjing(),
            164 => self.prg16(2, 31),
            156 => self.mirror(FIRST),
            40 => {
                (0..4).for_each(|i| self.prg8(i, [4, 5, 0, 7][i]));
                self.low = (ROM, 6 * 0x2000, false);
            }
            42 => {
                self.prg32(-1);
                self.low = (ROM, 0, false);
            }
            153 => self.jump2(),
            190 => self.prg16(2, 0),
            193 => (1..4).for_each(|i| self.prg8(i, i as i32 - 4)),
            246 => self.prg8(3, -1),
            28 => {
                self.r[3] = 0xFF;
                self.action53();
            }
            30 => self.prg16(2, -1),
            n => return Err(format!("cartouche NES de type {n} non prise en charge")),
        }
        match self.mapper {
            7 => self.prg32(-1),
            13 => self.prg32(0),
            65 => (0..3).for_each(|i| self.prg8(i, [0, 1, -2][i])),
            9 => (1..4).for_each(|i| self.prg8(i, i as i32 - 4)),
            97 => {
                self.prg16(0, -1);
                self.prg16(2, 0);
            }
            232 => self.prg16(2, 3),
            _ => {}
        }
        if matches!(self.mapper, 7 | 89) {
            self.mirror(FIRST);
        }
        if self.mapper == 77 {
            (2..8).for_each(|i| self.chr_page(i, EXTRA, i as u32));
        }
        Ok(())
    }
    pub fn reset(&mut self) {
        self.sound = Expansion::new(self.mapper);
        let ram = self.ram.len();
        self.mmc5 = Mmc5::new(ram);
        self.fds.power();
        self.low = (if ram > 0 { RAM } else { OPEN }, 0, true);
        self.power().expect("circuit déjà accepté");
    }

    // ---- Accès du processeur

    pub fn irq(&self) -> bool {
        self.irq.line || self.mmc5.irq || self.fds.irq
    }

    fn low_at(&self, a: u16) -> usize {
        self.low.1 as usize + (a as usize & 0x1FFF)
    }

    pub fn read(&mut self, a: u16, open: u8) -> u8 {
        match (self.mapper, a) {
            (5, _) => return self.mmc5_read(a, open),
            (20, 0x4020..=0x40FF) => return self.sound.fds.read(a, self.fds.read(a, open)),
            (20, 0x6000..=0xDFFF) => return self.ram[a as usize - 0x6000],
            (19, 0x4800..=0x4FFF) => return self.sound.n163.read(),
            (19, 0x5000..=0x57FF) => return self.irq.counter as u8,
            (19, 0x5800..=0x5FFF) => return (self.irq.counter >> 8) as u8 & 0x7F | (self.irq.enable as u8) << 7,
            (36, 0x4100..=0x4FFF) if a & 0x100 != 0 => return (self.r[0] as u8) << 4 | open & 0xCF,
            (143, 0x4100..=0x5FFF) if a & 0x100 != 0 => return !(a as u8) & 0x3F | open & 0xC0,
            (216, 0x5000..=0x5FFF) => return 0,
            (132 | 136 | 147 | 172 | 173, 0x4100..=0x5FFF) if a & 0xE100 == 0x4100 => return self.adder_read(open),
            (150 | 243, 0x4100..=0x5FFF) if a & 0xC101 == 0x4101 => return self.r[self.m[0] as usize] as u8 | open & 0xF8,
            (163, 0x5000..=0x5FFF) => return if a & 0x700 == 0x500 { !self.m[3] & 4 } else { 4 },
            (164, 0x5000..=0x5FFF) => return if a & 0xF00 == 0x500 { 4 } else { open },
            (90 | 209 | 211, 0x5000..=0x5FFF) => {
                let product = (self.m[4] as u16 * self.m[5] as u16).to_le_bytes();
                return match a & 0x803 { 0x800 => product[0], 0x801 => product[1], 0x803 => self.m[6], _ if a & 0x3FF == 0 => 0, _ => open };
            }
            (241, 0x5000..=0x5FFF) => return 0x50,
            // Cette cartouche change de jeu quand on lit certaines adresses.
            (234, 0xFF80..=0xFF9F | 0xFFE8..=0xFFF7) => {
                let v = self.prg[self.prg_map[3] as usize + (a as usize & 0x1FFF)];
                self.maxi15(a, v);
                return v;
            }
            (_, 0x8000..) => return self.prg[self.prg_map[(a >> 13) as usize & 3] as usize + (a as usize & 0x1FFF)],
            (_, ..0x6000) => return open,
            // Sauvegardes à part : 1 Kio de la puce MMC6, 128 octets de la X1-005, puces série.
            (4, _) if self.sub == 1 => {
                let half = a >> 9 & 1;
                let can = |h: u16| self.m[4] >> (5 + h * 2) & 1 != 0;
                return if a < 0x7000 || self.m[5] == 0 || !can(0) && !can(1) { open } else if can(half) { self.ram[a as usize & 0x3FF] } else { 0 };
            }
            (80 | 207, _) => return if a >= 0x7F00 && self.r[8] == 0xA3 { self.ram[a as usize & 0x7F] } else { open },
            (16 | 157 | 159, _) if self.ram.len() <= 256 => return open & !0x10 | (self.eeprom.read() as u8) << 4,
            _ => {}
        }
        match self.low.0 {
            RAM => self.ram[self.low_at(a) % self.ram.len()],
            ROM => self.prg[self.low_at(a) % self.prg.len()],
            _ => open,
        }
    }

    pub fn write(&mut self, a: u16, mut v: u8) {
        match (self.mapper, a) {
            (5, _) => return self.mmc5_write(a, v),
            (20, 0x4020..=0x40FF) => {
                if a == 0x4025 {
                    self.mirror(v >> 3 & 1);
                }
                self.sound.fds.write(a, v);
                return self.fds.write(a, v);
            }
            (20, 0x6000..=0xDFFF) => {
                self.ram[a as usize - 0x6000] = v;
                return;
            }
            (_, 0x6000..=0x7FFF) => {
                self.low_write(a, v);
            }
            _ => {}
        }
        if self.mapper == 11 && self.sub == ODD && a >= 0x8000 {
            v = self.read(a, v) & (v | 1);
        }
        if self.conflicts && a >= 0x8000 {
            v &= self.read(a, v);
        }
        self.registers(a, v);
    }

    fn low_write(&mut self, a: u16, v: u8) {
        let i = match self.mapper {
            4 if self.sub == 1 => {
                let half = a >> 9 & 1;
                if a < 0x7000 || self.m[5] == 0 || self.m[4] >> (4 + half * 2) & 1 == 0 {
                    return;
                }
                a as usize & 0x3FF
            }
            80 | 207 if a >= 0x7F00 && self.r[8] == 0xA3 => a as usize & 0x7F,
            80 | 207 | 16 | 157 | 159 if self.ram.len() <= 256 => return,
            19 if self.r[14] >> 4 != 4 || self.r[14] >> (a >> 11 & 3) & 1 != 0 => return,
            _ if self.low.0 == RAM && self.low.2 => self.low_at(a) % self.ram.len(),
            _ => return,
        };
        self.dirty |= self.ram[i] != v;
        self.ram[i] = v;
    }

    fn registers(&mut self, a: u16, v: u8) {
        let (b, w) = (v as i32, v as u32);
        let high = a >= 0x8000;
        match self.mapper {
            1 if high => {
                // Deux écritures de suite : la seconde est ignorée.
                if std::mem::replace(&mut self.delay, 2) > 0 {
                    return;
                }
                if v & 0x80 != 0 {
                    (self.m[6], self.m[1], self.m[2]) = (0, 1, 1);
                } else {
                    self.r[4] = self.r[4] >> 1 | (v as u16 & 1) << 4;
                    self.m[6] += 1;
                    if self.m[6] < 5 {
                        return;
                    }
                    self.m[6] = 0;
                    let r = self.r[4];
                    match a >> 13 & 3 {
                        0 => (self.m[0], self.m[1], self.m[2], self.m[3]) = (r as u8 & 3, r as u8 >> 2 & 1, r as u8 >> 3 & 1, r as u8 >> 4 & 1),
                        n => self.r[n as usize - 1] = r,
                    }
                }
                self.mmc1();
            }
            2 if high => self.prg16(0, b),
            // Cartouches à plusieurs jeux et petits circuits : l'adresse ou la donnée choisit tout.
            15 if high => {
                let bank = b & 63;
                match a & 3 {
                    0 => { self.prg16(0, bank); self.prg16(2, bank | 1) }
                    1 => { self.prg16(0, bank); self.prg16(2, bank | 7) }
                    2 => (0..4).for_each(|i| self.prg8(i, bank << 1 | b >> 7)),
                    _ => { self.prg16(0, bank); self.prg16(2, bank) }
                }
                self.mirror(v >> 6 & 1);
            }
            29 if high => {
                self.prg16(0, b >> 2 & 7);
                self.chr8(w & 3);
            }
            36 => match a {
                0x8000.. => self.prg32(self.r[0] as i32),
                _ if a & 0xE200 == 0x4200 => self.chr8(w & 15),
                _ if a & 0xE103 == 0x4100 => self.r[0] = if self.r[3] & 1 != 0 { self.r[0] + 1 & 3 } else { self.r[2] },
                _ if a & 0xE103 == 0x4102 => self.r[2] = v as u16 >> 4 & 3,
                _ if a & 0xE103 == 0x4103 => self.r[3] = v as u16 >> 4 & 1,
                _ => {}
            },
            38 if a >> 12 == 7 => {
                self.prg32(b & 3);
                self.chr8(w >> 2 & 3);
            }
            40 if high => match a >> 13 & 3 {
                0 => (self.irq.enable, self.irq.line, self.irq.counter) = (false, false, 0),
                1 => self.irq.enable = true,
                3 => self.prg8(2, b & 7),
                _ => {}
            },
            41 if a & 0xF800 == 0x6000 => {
                self.m[0] = a as u8;
                self.prg32(a as i32 & 7);
                self.mirror(a as u8 >> 5 & 1);
                self.chr8((a as u32 >> 3 & 3) << 2 | self.m[1] as u32);
            }
            41 if high && self.m[0] & 4 != 0 => {
                self.m[1] = v & 3;
                self.chr8((self.m[0] as u32 >> 3 & 3) << 2 | w & 3);
            }
            42 if high => match a & 0xE003 {
                0x8000 => self.chr8(w & 15),
                0xE000 => self.low.1 = (w & 15) * 0x2000,
                0xE001 => self.mirror(v >> 3 & 1),
                0xE002 => {
                    self.irq.enable = v & 2 != 0;
                    if !self.irq.enable { (self.irq.counter, self.irq.line) = (0, false) }
                }
                _ => {}
            },
            46 if a >= 0x6000 => {
                self.m[high as usize] = v;
                let (o, i) = (self.m[0] as u32, self.m[1] as u32);
                self.prg32(((o & 15) << 1 | i & 1) as i32);
                self.chr8((o >> 4) << 3 | i >> 4 & 7);
            }
            107 if high => {
                self.prg32(b >> 1);
                self.chr8(w);
            }
            112 if high => {
                match a & 0xE001 {
                    0x8000 => self.m[0] = v & 7,
                    0xA000 => self.r[self.m[0] as usize] = v as u16,
                    0xC000 => self.m[1] = v,
                    0xE000 => self.mirror(v & 1),
                    _ => {}
                }
                let r = self.r;
                (0..2).for_each(|i| self.prg8(i, r[i] as i32));
                (0..2).for_each(|i| self.chr2(i * 2, r[2 + i] as u32 >> 1));
                (0..4).for_each(|i| self.chr1(4 + i, r[4 + i] as u32 | (self.m[1] as u32 >> (4 + i) & 1) << 8));
            }
            133 if a & 0xE100 == 0x4100 => {
                self.prg32(b >> 2 & 1);
                self.chr8(w & 3);
            }
            149 if high => self.chr8(w >> 7),
            // Puce à additionneur de Sachen et TXC : le jeu la fait calculer pour se protéger.
            132 | 136 | 147 | 172 | 173 => self.adder_write(a, v),
            // Sachen : un numéro de registre, puis sa valeur.
            137 | 138 | 139 | 141 | 150 | 243 if a & 0xC101 == 0x4100 => self.m[0] = v & 7,
            137 | 138 | 139 | 141 | 150 | 243 if a & 0xC101 == 0x4101 => {
                self.r[self.m[0] as usize] = v as u16 & 7;
                self.sachen();
            }
            163 if a >> 12 == 5 => {
                let swap = |v: u8| if self.m[2] & 1 != 0 { v & !3 | v >> 1 & 1 | v << 1 & 2 } else { v };
                match a & 0xF01 {
                    0x100 => self.m[3] = swap(v) & 4,
                    0x101 => if swap(v) & 1 != 0 { self.m[3] ^= 4 },
                    n => match n >> 8 { 0 => self.m[0] = swap(v), 2 => self.m[1] = swap(v), 3 => self.m[2] = v, _ => {} },
                }
                self.nanjing();
            }
            164 if a >> 12 == 5 => {
                match a >> 8 & 15 { n @ 0..=1 => self.m[n as usize] = v, 3 => self.m[2] = v, _ => return }
                let (m, outer) = (self.m[0] as i32, (self.m[1] as i32 & 3) << 5);
                if m & 0x10 != 0 {
                    self.prg32((m & 15 | outer >> 1 & !15) & 63);
                    self.mirror((self.m[2] & 0x80 == 0) as u8);
                } else {
                    self.prg16(0, m & 15 | m >> 1 & 16 | outer);
                    self.prg16(2, if m & 0x40 != 0 { 28 | m << 1 & 2 } else { 31 } | outer);
                    self.mirror(VERTICAL);
                }
                if m & 0x80 == 0 { self.chr8(0) }
            }
            156 if a >> 13 == 6 => match a & 0x1F {
                n @ 0..=15 => {
                    let (i, shift) = ((n & 3 | n >> 1 & 4) as usize, (n & 4) * 2);
                    self.r[i] = self.r[i] & !(0xFF << shift) | (v as u16) << shift;
                    self.chr1(i, self.r[i] as u32);
                }
                0x10 => self.prg16(0, b),
                0x14 => self.mirror(v & 1),
                _ => {}
            },
            117 if high => match a & 0xF00F {
                n @ 0x8000..=0x8002 => self.prg8(n as usize & 3, b),
                n @ 0xA000..=0xA007 => self.chr1(n as usize & 7, w),
                0xC001 => self.irq.latch = v as u16,
                0xC002 => self.irq.line = false,
                0xC003 => self.irq.counter = self.irq.latch,
                0xD000 => self.mirror(v & 1),
                0xE000 => (self.irq.enable, self.irq.line) = (v & 1 != 0, false),
                _ => {}
            },
            91 if a >> 13 == 3 => match a & 0x7003 {
                n @ 0x6000..=0x6003 => self.chr2((n as usize & 3) * 2, w),
                n @ 0x7000..=0x7001 => self.prg8(n as usize & 1, b & 15),
                0x7002 => (self.irq.enable, self.irq.line) = (false, false),
                _ => (self.irq.enable, self.irq.counter) = (true, 64),
            },
            90 | 209 | 211 => {
                let i = a as usize & 7;
                match a >> 12 {
                    5 if a & 0x800 != 0 => match i & 3 {
                        0 => self.m[4] = v,
                        1 => self.m[5] = v,
                        3 => self.m[6] = v,
                        _ => {}
                    },
                    0xC => {
                        let q = &mut self.irq;
                        match i {
                            0 => q.enable = v & 1 != 0,
                            1 => q.mode = v,
                            2 => q.enable = false,
                            3 => q.enable = true,
                            4 => q.scaler = (v ^ q.latch as u8) as i32,
                            5 => q.counter = v as u16 ^ q.latch,
                            6 => q.latch = v as u16,
                            _ => {}
                        }
                        if !q.enable { (q.line, q.scaler) = (false, 0) }
                        return;
                    }
                    _ if a & 0x800 != 0 => return,
                    8 => self.r[12 + (i & 3)] = v as u16 & 0x7F,
                    9 => self.r[i] = self.r[i] & 0xFF00 | v as u16,
                    0xA => self.r[i] = self.r[i] & 0xFF | (v as u16) << 8,
                    0xB => {
                        let k = 8 + (i & 3);
                        self.r[k] = if i < 4 { self.r[k] & 0xFF00 | v as u16 } else { self.r[k] & 0xFF | (v as u16) << 8 };
                    }
                    0xD => self.m[i & 3] = v,
                    _ => return,
                }
                self.jingtai();
            }
            177 if high => {
                self.prg32(b & 31);
                self.mirror(v >> 5 & 1);
            }
            190 => match a >> 13 {
                4 => self.prg16(0, b & 7),
                5 => self.chr2((a as usize & 3) * 2, w),
                6 => self.prg16(0, b & 7 | 8),
                _ => {}
            },
            193 if a >> 13 == 3 => match a & 3 {
                0 => self.chr4(0, w >> 2),
                1 => self.chr2(4, w >> 1),
                2 => self.chr2(6, w >> 1),
                _ => self.prg8(0, b),
            },
            216 if high => {
                self.prg32(a as i32 & 1);
                self.chr8(a as u32 >> 1 & 7);
            }
            228 if high => {
                // La puce n° 2 n'a jamais été soudée.
                let chip = match a >> 11 & 3 { 3 => 2, n => n as i32 };
                let page = chip << 5 | a as i32 >> 6 & 31;
                if a & 0x20 == 0 { self.prg32(page >> 1) } else { self.prg16(0, page); self.prg16(2, page) }
                self.chr8((a as u32 & 15) << 2 | w & 3);
                self.mirror((a >> 13) as u8 & 1);
            }
            234 if (0xFF80..=0xFF9F).contains(&a) || (0xFFE8..=0xFFF7).contains(&a) => self.maxi15(a, v),
            240 if (0x4020..0x6000).contains(&a) => {
                self.prg32(b >> 4);
                self.chr8(w & 15);
            }
            241 if high => self.prg32(b),
            242 if high => {
                self.prg32(a as i32 >> 3 & 15);
                self.mirror(a as u8 >> 1 & 1);
            }
            246 if a & 0xF800 == 0x6000 => {
                let i = a as usize & 7;
                if i < 4 { self.prg8(i, b) } else { self.chr2((i - 4) * 2, w) }
            }
            255 if high => {
                let outer = a as u32 >> 14 & 1;
                let page = (outer << 6 | a as u32 >> 6 & 63) as i32;
                if a & 0x1000 == 0 { self.prg32(page >> 1) } else { self.prg16(0, page); self.prg16(2, page) }
                self.chr8(outer << 6 | a as u32 & 63);
                self.mirror((a >> 13) as u8 & 1);
            }
            94 if high => self.prg16(0, b >> 2 & 7),
            180 if high => self.prg16(2, b & 7),
            93 if high => self.prg16(0, b >> 4 & 7),
            3 if high => self.chr8(w),
            185 if high => {
                // Protection : sans la bonne valeur, les motifs ne se lisent pas.
                self.m[0] = !(if self.sub >= 4 { v & 3 == self.sub & 3 } else { v & 15 != 0 && v != 0x13 }) as u8;
            }
            87 if a >> 13 == 3 => self.chr8(w >> 1 & 1 | w << 1 & 2),
            7 if high => {
                self.prg32(b & 15);
                self.mirror(FIRST | v >> 4 & 1);
            }
            11 if high => {
                self.prg32(b & 3);
                self.chr8(w >> 4);
            }
            13 if high => self.chr4(4, w & 3),
            66 if high => {
                self.prg32(b >> 4 & 3);
                self.chr8(w & 3);
            }
            140 if a >> 13 == 3 => {
                self.prg32(b >> 4 & 3);
                self.chr8(w & 15);
            }
            34 if self.sub == 1 => match a {
                0x7FFD => self.prg32(b & 1),
                0x7FFE => self.chr4(0, w & 15),
                0x7FFF => self.chr4(4, w & 15),
                _ => {}
            },
            34 if high => self.prg32(b),
            79 | 146 if a & 0xE100 == 0x4100 => {
                self.prg32(b >> 3 & 1);
                self.chr8(w & 7);
            }
            113 if a & 0xE100 == 0x4100 => {
                self.prg32(b >> 3 & 7);
                self.chr8(w & 7 | w >> 3 & 8);
                self.mirror(!v >> 7);
            }
            148 if high => {
                self.prg32(b >> 3 & 1);
                self.chr8(w & 7);
            }
            99 if a == 0x4016 => {
                self.prg8(0, b & 4);
                self.chr8(w >> 2 & 1);
            }
            71 => match a >> 12 {
                9 if self.sub == 1 => self.mirror(FIRST | v >> 4 & 1),
                0xC..=0xF => self.prg16(0, b & 15),
                _ => {}
            },
            232 if high => {
                if a < 0xC000 { self.m[0] = v >> 3 & 3 } else { self.m[1] = v & 3 }
                let outer = self.m[0] as i32 * 4;
                self.prg16(0, outer | self.m[1] as i32);
                self.prg16(2, outer | 3);
            }
            70 | 152 if high => {
                self.prg16(0, b >> 4 & if self.mapper == 70 { 15 } else { 7 });
                self.chr8(w & 15);
                if self.mapper == 152 {
                    self.mirror(FIRST | v >> 7);
                }
            }
            72 | 92 if high => {
                // Un front montant sur chaque bit de validation.
                let up = v & !self.m[0];
                self.m[0] = v;
                if up & 0x80 != 0 {
                    self.prg16(if self.mapper == 72 { 0 } else { 2 }, b & 15);
                }
                if up & 0x40 != 0 {
                    self.chr8(w & 15);
                }
            }
            77 if high => {
                self.prg32(b & 15);
                self.chr2(0, w >> 4);
            }
            78 if high => {
                self.prg16(0, b & 7);
                self.chr8(w >> 4);
                self.mirror(if self.sub == 3 { (v & 8 == 0) as u8 } else { FIRST | v >> 3 & 1 });
            }
            89 if high => {
                self.prg16(0, b >> 4 & 7);
                self.chr8(w & 7 | w >> 4 & 8);
                self.mirror(FIRST | v >> 3 & 1);
            }
            184 if a >> 13 == 3 => {
                self.chr4(0, w & 7);
                self.chr4(4, w >> 4 & 7 | 4);
            }
            97 if high => {
                self.prg16(2, b & 15);
                self.mirror(match v >> 6 { 1 => HORIZONTAL, 2 => VERTICAL, n => FIRST | n >> 1 });
            }
            28 => match a >> 12 {
                5 => self.m[0] = v & 0x81,
                8.. => {
                    let i = (self.m[0] >> 6 | self.m[0] & 1) as usize;
                    self.r[i] = v as u16;
                    if i < 2 && self.m[1] & 2 == 0 {
                        self.m[1] = v >> 4 & 1;
                    } else if i == 2 {
                        self.m[1] = v;
                    }
                    self.action53();
                }
                _ => {}
            },
            30 if high && !(self.battery && a < 0xC000) => {
                self.prg16(0, b & 31);
                self.chr8(w >> 5 & 3);
                if self.m[7] == FIRST {
                    self.mirror(FIRST | v >> 7);
                }
            }
            111 if a & 0xD000 == 0x5000 => {
                self.prg32(b & 15);
                self.chr8(w >> 4 & 1);
                let t = (w >> 5 & 1) * 8 + 16;
                (0..4).for_each(|i| self.table(i, CHR, t + i as u32));
            }
            4 | 12 | 37 | 47 | 64 | 74 | 76 | 88 | 95 | 115 | 118 | 119 | 154 | 158 | 189 | 192 | 206 | 245 | 249 => self.mmc3_write(a, v),
            9 | 10 => {
                match a >> 12 {
                    0xA if self.mapper == 9 => self.prg8(0, b & 15),
                    0xA => self.prg16(0, b & 15),
                    n @ 0xB..=0xE => self.r[n as usize - 0xB] = v as u16 & 31,
                    0xF => self.mirror(v & 1),
                    _ => {}
                }
                self.latched();
            }
            // Même puce que la 16, avec une vraie sauvegarde et deux moitiés de jeu.
            153 if high => match a & 15 {
                n @ 0..=7 => {
                    self.r[n as usize] = v as u16 & 1;
                    self.jump2();
                }
                8 => {
                    self.m[0] = v & 15;
                    self.jump2();
                }
                9 => self.mirror(v & 3),
                10 => (self.irq.enable, self.irq.line, self.irq.counter) = (v & 1 != 0, false, self.irq.latch),
                11 => self.irq.latch = self.irq.latch & 0xFF00 | v as u16,
                12 => self.irq.latch = self.irq.latch & 0xFF | (v as u16) << 8,
                _ => {}
            },
            16 | 157 | 159 => {
                let low = self.mapper == 16 && self.sub != 5 && a >> 13 == 3;
                if !low && !(high && self.sub != 4) {
                    return;
                }
                match a & 15 {
                    n @ 0..=7 if self.mapper != 157 => self.chr1(n as usize, w),
                    8 => self.prg16(0, b & 15),
                    9 => self.mirror(v & 3),
                    10 => {
                        (self.irq.enable, self.irq.line) = (v & 1 != 0, false);
                        if !low {
                            self.irq.counter = self.irq.latch;
                        }
                    }
                    n @ 11..=12 => {
                        let shift = (n - 11) * 8;
                        let r = if low { &mut self.irq.counter } else { &mut self.irq.latch };
                        *r = *r & !(0xFF << shift) | (v as u16) << shift;
                    }
                    13 if self.ram.len() <= 256 => self.dirty |= self.eeprom.write(Some(v & 0x20 != 0), Some(v & 0x40 != 0), &mut self.ram),
                    _ => {}
                }
            }
            18 if high => {
                let (i, nibble) = (a as usize & 3, (v as u16 & 15) << ((a & 1) * 4));
                let mask = 15u16 << ((a & 1) * 4);
                let set = |r: &mut u16| {
                    *r = *r & !mask | nibble;
                    *r
                };
                match a >> 12 {
                    8 | 9 => {
                        let n = (a as usize >> 12 & 1) * 2 + i / 2;
                        if n < 3 {
                            let bank = set(&mut self.r[8 + n]);
                            self.prg8(n, bank as i32);
                        } else {
                            self.low.2 = v & 2 != 0;
                        }
                    }
                    n @ 0xA..=0xD => {
                        let n = (n as usize - 0xA) * 2 + i / 2;
                        let bank = set(&mut self.r[n]);
                        self.chr1(n, bank as u32);
                    }
                    0xE => self.irq.latch = self.irq.latch & !(15 << (i * 4)) | (v as u16 & 15) << (i * 4),
                    _ => match i {
                        0 => (self.irq.counter, self.irq.line) = (self.irq.latch, false),
                        1 => (self.irq.enable, self.irq.mode, self.irq.line) = (v & 1 != 0, v >> 1 & 7, false),
                        2 => self.mirror(match v & 3 { 0 => HORIZONTAL, 1 => VERTICAL, n => n }),
                        _ => {}
                    },
                }
            }
            19 | 210 => self.n163_write(a, v),
            21 | 22 | 23 | 25 if high => self.vrc4(a, v),
            24 | 26 if high => {
                let pin = if self.mapper == 26 { (a & 1) << 1 | a >> 1 & 1 } else { a & 3 };
                match a >> 12 {
                    8 => self.prg16(0, b),
                    0xC => self.prg8(2, b),
                    0xB if pin == 3 => self.mirror(v >> 2 & 3),
                    n @ 9..=0xB => self.sound.vrc6.write(n as usize - 9, pin, v),
                    n @ 0xD..=0xE => self.chr1((n as usize - 0xD) * 4 + pin as usize, w),
                    0xF => match pin {
                        0 => self.irq.latch = v as u16,
                        1 => self.vrc_control(v),
                        2 => self.vrc_acknowledge(),
                        _ => {}
                    },
                    _ => {}
                }
            }
            85 if high => {
                let second = a & 0x18 != 0;
                match (a >> 12, second) {
                    (8, s) => self.prg8(s as usize, b),
                    (9, false) => self.prg8(2, b),
                    (9, true) => if a & 0x20 == 0 { self.sound.vrc7.address(v) } else { self.sound.vrc7.write(v) },
                    (n @ 0xA..=0xD, s) => self.chr1((n as usize - 0xA) * 2 + s as usize, w),
                    (0xE, false) => {
                        self.mirror(v & 3);
                        self.sound.muted = v & 0x40 != 0;
                        self.low.0 = if v & 0x80 != 0 { RAM } else { OPEN };
                    }
                    (0xE, true) => self.irq.latch = v as u16,
                    (_, false) => self.vrc_control(v),
                    (_, true) => self.vrc_acknowledge(),
                }
            }
            73 if high => match a >> 12 {
                n @ 8..=0xB => {
                    let s = (n - 8) * 4;
                    self.irq.latch = self.irq.latch & !(15 << s) | (v as u16 & 15) << s;
                }
                0xC => {
                    (self.irq.again, self.irq.enable, self.irq.mode, self.irq.line) = (v & 1 != 0, v & 2 != 0, v >> 2 & 1, false);
                    if self.irq.enable {
                        self.irq.counter = self.irq.latch;
                    }
                }
                0xD => self.vrc_acknowledge(),
                0xF => self.prg16(0, b & 7),
                _ => {}
            },
            75 if high => match a >> 12 {
                n @ (8 | 0xA | 0xC) => self.prg8((n as usize - 8) / 2, b & 15),
                9 => {
                    self.mirror(v & 1);
                    self.m[0] = v;
                    self.vrc1();
                }
                n @ 0xE.. => {
                    self.r[n as usize - 0xE] = v as u16 & 15;
                    self.vrc1();
                }
                _ => {}
            },
            32 if high => match a >> 12 {
                8 => {
                    self.r[0] = v as u16 & 31;
                    self.g101();
                }
                9 => {
                    (self.m[0], self.m[1]) = (v >> 1 & 1, v & 1);
                    if self.sub != 1 {
                        self.mirror(v & 1);
                    }
                    self.g101();
                }
                0xA => self.prg8(1, b & 31),
                0xB => self.chr1(a as usize & 7, w),
                _ => {}
            },
            33 | 48 if high => match a & 0xE003 {
                0x8000 => {
                    self.prg8(0, b & 63);
                    if self.mapper == 33 {
                        self.mirror(v >> 6 & 1);
                    }
                }
                0x8001 => self.prg8(1, b & 63),
                0x8002 => self.chr2(0, w),
                0x8003 => self.chr2(2, w),
                n @ 0xA000..=0xA003 => self.chr1(4 + (n as usize & 3), w),
                0xC000 if self.mapper == 48 => self.irq.latch = !v as u16 & 0xFF,
                0xC001 if self.mapper == 48 => self.irq.counter = 0,
                0xC002 if self.mapper == 48 => self.irq.enable = true,
                0xC003 if self.mapper == 48 => (self.irq.enable, self.irq.line) = (false, false),
                0xE000 if self.mapper == 48 => self.mirror(v >> 6 & 1),
                _ => {}
            },
            65 if high => match a & 0xF007 {
                0x8000 => self.prg8(0, b),
                0x9001 => self.mirror(v >> 7),
                0x9003 => (self.irq.enable, self.irq.line) = (v & 0x80 != 0, false),
                0x9004 => (self.irq.counter, self.irq.line) = (self.irq.latch, false),
                0x9005 => self.irq.latch = self.irq.latch & 0xFF | (v as u16) << 8,
                0x9006 => self.irq.latch = self.irq.latch & 0xFF00 | v as u16,
                0xA000 => self.prg8(1, b),
                0xC000 => self.prg8(2, b),
                n if n & 0xF000 == 0xB000 => self.chr1(n as usize & 7, w),
                _ => {}
            },
            67 if high => match a & 0xF800 {
                n @ (0x8800 | 0x9800 | 0xA800 | 0xB800) => self.chr2((n as usize >> 12 & 3) * 2, w & 63),
                0xC800 => {
                    let c = self.irq.counter;
                    self.irq.counter = if self.irq.toggle { c & 0xFF00 | v as u16 } else { c & 0xFF | (v as u16) << 8 };
                    self.irq.toggle = !self.irq.toggle;
                }
                0xD800 => (self.irq.enable, self.irq.toggle) = (v & 0x10 != 0, false),
                0xE800 => self.mirror(v & 3),
                0xF800 => self.prg16(0, b & 15),
                _ => self.irq.line = false,
            },
            68 if high => match a >> 12 {
                n @ 8..=0xB => self.chr2((n as usize - 8) * 2, w),
                n @ 0xC..=0xD => {
                    self.r[n as usize - 0xC] = v as u16 | 0x80;
                    self.sunsoft4();
                }
                0xE => {
                    self.m[0] = v;
                    self.sunsoft4();
                }
                _ => {
                    self.prg16(0, b & 7);
                    self.low.0 = if v & 0x10 != 0 && !self.ram.is_empty() { RAM } else { OPEN };
                }
            },
            69 if high => match (a >> 13, self.m[0]) {
                (4, _) => self.m[0] = v & 15,
                (5, n @ 0..=7) => self.chr1(n as usize, w),
                (5, 8) => {
                    let kind = match v >> 6 { 1 => OPEN, 3 if !self.ram.is_empty() => RAM, 3 => OPEN, _ => ROM };
                    self.low = (kind, if kind == ROM { w & 63 } else { 0 } * 0x2000, true);
                }
                (5, n @ 9..=11) => self.prg8(n as usize - 9, b & 63),
                (5, 12) => self.mirror(v & 3),
                (5, 13) => (self.irq.mode, self.irq.enable, self.irq.line) = (v & 1, v & 0x80 != 0, false),
                (5, 14) => self.irq.counter = self.irq.counter & 0xFF00 | v as u16,
                (5, _) => self.irq.counter = self.irq.counter & 0xFF | (v as u16) << 8,
                (6, _) => self.sound.ay.select(v),
                _ => self.sound.ay.write(v),
            },
            80 | 207 => match a {
                0x7EF0 | 0x7EF1 => {
                    let i = a as usize & 1;
                    self.chr2(i * 2, w >> 1 & if self.mapper == 207 { 63 } else { 127 });
                    if self.mapper == 207 {
                        (0..2).for_each(|k| self.table(i * 2 + k, CIRAM, w >> 7));
                    }
                }
                0x7EF2..=0x7EF5 => self.chr1(a as usize - 0x7EF2 + 4, w),
                0x7EF6 | 0x7EF7 if self.mapper == 80 => self.mirror(!v & 1),
                0x7EF8 | 0x7EF9 => self.r[8] = v as u16,
                0x7EFA..=0x7EFF => self.prg8((a as usize - 0x7EFA) / 2, b),
                _ => {}
            },
            82 => match a {
                0x7EF0..=0x7EF5 => {
                    self.r[a as usize - 0x7EF0] = v as u16;
                    self.x1017();
                }
                0x7EF6 => {
                    self.m[0] = v;
                    self.mirror(!v & 1);
                    self.x1017();
                }
                0x7EFA..=0x7EFC => self.prg8(a as usize - 0x7EFA, b >> 2),
                _ => {}
            },
            _ => {}
        }
    }

    /// Registre de la puce à additionneur, et sa sortie vers les banques.
    fn adder_write(&mut self, a: u16, v: u8) {
        let txc = matches!(self.mapper, 132 | 173);
        // Le brochage change d'une carte à l'autre.
        let pins = match self.mapper { 147 => v >> 2, 172 => v.reverse_bits() >> 2, _ => v } & if txc { 15 } else { 63 };
        let (low, high) = if txc { (7, 0) } else { (15, 0x30) };
        let flag = pins & 1 != 0;
        match a & 0xE103 {
            0x4100 => {
                let (input, reg) = (self.r[0] as u8, self.r[1] as u8);
                self.r[1] = if self.m[2] != 0 {
                    reg & !low | reg.wrapping_add(1) & low
                } else {
                    (if self.m[1] != 0 { !input } else { input }) & low | input & high
                } as u16;
            }
            0x4101 => self.m[1] = flag as u8,
            0x4102 => self.r[0] = pins as u16,
            0x4103 => self.m[2] = flag as u8,
            0x8000.. => {
                self.r[2] = self.r[1];
                if self.mapper == 172 {
                    self.mirror(if self.m[1] != 0 { VERTICAL } else { HORIZONTAL });
                }
            }
            _ => return,
        }
        let out = self.r[2] as u32;
        match self.mapper {
            132 => { self.prg32(out as i32 >> 2 & 1); self.chr8(out & 3) }
            136 => { self.prg32(out as i32 >> 4 & 1); self.chr8(out & 7) }
            147 => { self.prg32((out & 1 | out >> 4 & 2) as i32); self.chr8(out >> 1 & 15) }
            172 => self.chr8(out & 3),
            _ => self.chr8(out & 1 | if self.m[1] == 0 { 2 } else { 0 }),
        }
    }
    fn adder_read(&self, open: u8) -> u8 {
        let (input, reg, flip) = (self.r[0] as u8, self.r[1] as u8, self.m[1] != 0);
        if matches!(self.mapper, 132 | 173) {
            return reg & 7 | (input ^ (flip as u8) << 3) & 8 | open & 0xF0;
        }
        let v = reg ^ if flip { 0x30 } else { 0 };
        match self.mapper { 147 => v << 2 | open & 3, 172 => (v << 2).reverse_bits() | open & 0xC0, _ => v | open & 0xC0 }
    }

    fn sachen(&mut self) {
        let r = self.r.map(|v| v as u32);
        self.prg32(r[5] as i32 & if matches!(self.mapper, 150 | 243) { 3 } else { 7 });

        const DOWN: [u32; 4] = [0, 1, 0, 1];
        const ACROSS: [u32; 4] = [0, 0, 1, 1];
        // Quatre écrans possibles, dans un ordre propre à chaque carte.
        let tables = match self.mapper {
            137 => [ACROSS, DOWN, [0, 1, 1, 1], [0; 4]],
            138 | 139 | 141 => [DOWN, ACROSS, [0, 1, 1, 1], [0; 4]],
            _ => [[0, 0, 0, 1], ACROSS, DOWN, [1; 4]],
        };
        let simple = r[7] & 1 != 0 && !matches!(self.mapper, 150 | 243);
        let t = tables[if simple { 0 } else { r[7] as usize >> 1 }];
        (0..4).for_each(|i| self.table(i, CIRAM, t[i]));
        match self.mapper {
            // Des copies mal rangées de Honey Peach passent par le bit du registre 2.
            150 => self.chr8(r[6] & 3 | (r[4] & 1) << 2 | (r[2] & 1) << 3),
            243 => self.chr8(r[2] & 1 | (r[4] & 1) << 1 | (r[6] & 3) << 2),
            137 => {
                for i in 0..4 {
                    let n = if simple { 0 } else { i };
                    let top = if i > 0 { (r[4] >> (i - 1) & 1) << 4 } else { 0 };
                    self.chr1(i, r[n] | top | if i == 3 { (r[6] & 1) << 3 } else { 0 });
                }
                let last = (self.chr.len() / 0x1000) as u32 - 1;
                self.chr4(4, last);
            }
            _ => {
                let shift = match self.mapper { 138 => 0, 141 => 1, _ => 2 };
                for i in 0..4 {
                    let bank = r[4] << 3 | r[if simple { 0 } else { i }];
                    // Les fils du bas viennent droit de la puce vidéo.
                    self.chr2(i * 2, bank << shift | i as u32 & ((1 << shift) - 1));
                }
            }
        }
    }

    fn nanjing(&mut self) {
        let low = if self.m[2] & 4 != 0 { self.m[0] & 15 } else { self.m[0] & 15 | 3 };
        self.prg32((self.m[1] as i32 & 3) << 4 | low as i32);
        if self.m[0] & 0x80 == 0 { self.chr8(0) }
    }

    /// Puce de J.Y. Company : tout se règle, taille des banques comprise.
    fn jingtai(&mut self) {
        let [mode, tables, side, outer] = [0, 1, 2, 3].map(|i| self.m[i]);
        let outer = (outer as i32 >> 1 & 3) << 6;
        let bank = |c: &Self, i: usize| {
            let v = c.r[12 + i] as u8;
            (if mode & 3 == 3 { (v << 1).reverse_bits() } else { v }) as i32
        };
        let last = if mode & 4 != 0 { bank(self, 3) } else { -1 };
        let low = match mode & 3 {
            0 => { self.prg32(last & 15 | outer >> 2); (bank(self, 3) << 2 | 3) & 63 }
            1 => {
                let first = bank(self, 1);
                self.prg16(0, first & 31 | outer >> 1);
                self.prg16(2, last & 31 | outer >> 1);
                (bank(self, 3) << 1 | 1) & 63
            }
            _ => {
                for i in 0..3 { let b = bank(self, i); self.prg8(i, b & 63 | outer) }
                self.prg8(3, last & 63 | outer);
                bank(self, 3) & 63
            }
        };
        self.low = if mode & 0x80 != 0 { (ROM, (low | outer) as u32 * 0x2000, false) } else if self.ram.is_empty() { (OPEN, 0, false) } else { (RAM, 0, true) };
        let c = std::array::from_fn::<u32, 8, _>(|i| self.r[i] as u32);
        match mode >> 3 & 3 {
            0 => self.chr8(c[0]),
            1 if self.m[3] & 0x80 != 0 => (0..2).for_each(|i| self.chr4(i * 4, c[i * 4 + self.latch[i] as usize * 2])),
            1 => (0..2).for_each(|i| self.chr4(i * 4, c[i * 4])),
            2 => (0..4).for_each(|i| self.chr2(i * 2, c[i * 2])),
            _ => (0..8).for_each(|i| self.chr1(i, c[i])),
        }
        if self.mapper == 90 || mode & 0x20 == 0 && tables & 8 == 0 {
            return self.mirror(tables & 3);
        }
        for i in 0..4 {
            let v = self.r[8 + i] as u32;
            let rom = mode & 0x20 != 0 && (mode & 0x40 != 0 || (v as u8 ^ side) & 0x80 != 0);
            if rom { self.table(i, CHR, v) } else { self.table(i, CIRAM, v & 1) }
        }
    }
    /// Son compteur a deux étages, et compte dans les deux sens.
    fn jingtai_count(i: &mut Irq) {
        let (up, down) = (i.mode & 0x40 != 0, i.mode & 0x80 != 0);
        if !i.enable || up == down {
            return;
        }
        let mask = if i.mode & 4 != 0 { 7 } else { 0xFF };
        let step = |v: i32, m: i32| { let n = if up { v + 1 } else { v - 1 } & m; (v & !m | n, n == if up { 0 } else { m }) };
        let (scaler, wrap) = step(i.scaler, mask);
        i.scaler = scaler & 0xFF;
        if wrap {
            let (counter, end) = step(i.counter as i32, 0xFF);
            i.counter = counter as u16 & 0xFF;
            i.line |= end;
        }
    }

    fn jump2(&mut self) {
        let outer = if self.r[..4].contains(&1) { 16 } else { 0 };
        self.prg16(0, outer | self.m[0] as i32);
        self.prg16(2, outer | 15);
    }
    fn maxi15(&mut self, a: u16, v: u8) {
        if a >= 0xFFE8 {
            self.m[1] = v;
        } else if self.m[0] & 0x3F == 0 {
            self.m[0] = v;
        }
        let (outer, inner) = (self.m[0] as u32, self.m[1] as u32);
        if outer & 0x40 == 0 {
            self.prg32(outer as i32 & 15);
            self.chr8((outer & 15) << 2 | inner >> 4 & 3);
        } else {
            self.prg32((outer & 14 | inner & 1) as i32);
            self.chr8((outer & 14) << 2 | inner >> 4 & 7);
        }
        self.mirror(self.m[0] >> 7);
    }

    fn mmc1(&mut self) {
        let (r0, r1, bank) = (self.r[0] as u32, self.r[1] as u32, self.r[2] as i32);
        let outer = if self.prg.len() > 0x4_0000 { r0 as i32 & 0x10 } else { 0 };
        let bank = bank & 15 | outer;
        if self.sub == 5 {
            self.prg32(0);
        } else if self.m[2] == 0 {
            self.prg32(bank >> 1);
        } else if self.m[1] == 0 {
            self.prg16(0, outer);
            self.prg16(2, bank);
        } else {
            self.prg16(0, bank);
            self.prg16(2, 15 | outer);
        }
        if self.m[3] == 0 {
            self.chr8(r0 >> 1);
        } else {
            self.chr4(0, r0);
            self.chr4(4, r1);
        }
        self.mirror([2, 3, VERTICAL, HORIZONTAL][self.m[0] as usize]);
        let ram = self.ram.len();
        // Le bit 4 du registre de motifs coupe aussi la sauvegarde quand il ne sert à rien d'autre.
        let off = ram == 0 || self.sub != ODD && self.r[2] & 0x10 != 0 || ram == 0x2000 && self.chr_ram && self.prg.len() <= 0x4_0000 && r0 & 0x10 != 0;
        let page = match ram { 0x4000 => r0 >> 3 & 1, 0x8000 => r0 >> 2 & 3, _ => 0 };
        self.low = (if off { OPEN } else { RAM }, page * 0x2000, true);
    }

    fn mmc3_write(&mut self, a: u16, v: u8) {
        match (self.mapper, a) {
            (115 | 189, 0x4100..=0x7FFF) => {
                self.r[14] = v as u16;
                return self.mmc3();
            }
            (37 | 47, 0x6000..=0x7FFF) => {
                self.r[14] = v as u16 & 7;
                return self.mmc3();
            }
            (249, 0x5000..=0x5FFF) => {
                self.r[14] = v as u16 & 7;
                return self.mmc3();
            }
            (_, 0x8000..) => {}
            _ => return,
        }
        // Le circuit de Namco n'a que les deux premiers registres.
        if matches!(self.mapper, 76 | 88 | 95 | 154 | 206) {
            if self.mapper == 154 {
                self.mirror(FIRST | v >> 6 & 1);
            }
            match a & 0xE001 {
                0x8000 => self.m[0] = v & 7,
                0x8001 => self.r[self.m[0] as usize] = v as u16 & 63,
                _ => {}
            }
            return self.mmc3();
        }
        match a & 0xE001 {
            0x8000 => (self.m[0], self.m[5]) = (v, v >> 5 & 1),
            0x8001 => {
                let i = self.m[0] as usize & if matches!(self.mapper, 64 | 158) { 15 } else { 7 };
                self.r[i] = v as u16;
            }
            0xA000 if !matches!(self.mapper, 118 | 158) => self.mirror(v & 1),
            0xA001 => {
                self.m[4] = v;
                if self.sub != 1 && self.mapper != 64 {
                    // Certains jeux oublient d'autoriser leur mémoire : on n'applique que la protection.
                    self.low.2 = v & 0x40 == 0;
                }
            }
            0xC000 => self.irq.latch = v as u16,
            0xC001 => {
                (self.irq.counter, self.irq.scaler) = (0, 0);
                self.irq.mode = if matches!(self.mapper, 64 | 158) { v & 1 } else { 0 };
            }
            0xE000 => (self.irq.enable, self.irq.line) = (false, false),
            0xE001 => self.irq.enable = true,
            _ => {}
        }
        self.mmc3();
    }

    fn mmc3(&mut self) {
        let (m, r) = (self.m[0], self.r);
        let rambo = matches!(self.mapper, 64 | 158);
        let namco = matches!(self.mapper, 76 | 88 | 95 | 154 | 206);
        let (prg, chr) = (m & 0x40 != 0 && !namco, m & 0x80 != 0 && !namco);
        // Cartouches à plusieurs jeux : un bloc extérieur s'ajoute.
        let (mask, outer) = match self.mapper {
            47 => (15, (r[14] as i32 & 1) << 4),
            245 => (63, (r[0] as i32 & 2) << 5),
            37 => match r[14] { 3 => (7, 8), 0..=2 => (7, 0), 7 => (7, 24), _ => (15, 16) },
            _ => (if rambo { 31 } else { 63 }, 0),
        };
        let banks = [r[6] as i32, r[7] as i32, if rambo { r[15] as i32 } else { -2 }, -1].map(|b| b & mask | outer);
        // Waixing mélange les fils d'adresse, d'une façon que le jeu choisit.
        let banks = if self.mapper == 249 { banks.map(|b| jumble(b as u32, &PRG_JUMBLE, r[14], 13) as i32) } else { banks };
        let swap = if prg { 2 } else { 0 };
        self.prg8(swap, banks[0]);
        self.prg8(1, banks[1]);
        self.prg8(2 - swap, banks[2]);
        self.prg8(3, banks[3]);
        match self.mapper {
            115 if r[14] & 0x80 != 0 => self.prg16(0, r[14] as i32 & 15),
            189 => self.prg32((r[14] >> 4 | r[14]) as i32 & 15),
            _ => {}
        }
        if self.mapper == 76 {
            return (0..4).for_each(|i| self.chr2(i * 2, r[2 + i] as u32));
        }
        if self.mapper == 245 && self.chr_ram {
            return self.chr8(0);
        }
        let mut page = [0u16; 8];
        for i in 0..2 {
            let fine = rambo && m & 0x20 != 0;
            page[i * 2] = if fine { r[i] } else { r[i] & !1 };
            page[i * 2 + 1] = if fine { r[8 + i] } else { r[i] | 1 };
        }
        page[4..].copy_from_slice(&r[2..6]);
        for (i, p) in page.into_iter().enumerate() {
            let slot = if chr { i ^ 4 } else { i };
            let mut p = p as u32;
            match self.mapper {
                88 | 154 => p = p & 63 | if i >= 4 { 64 } else { 0 },
                95 => p &= 31,
                47 => p = p & 127 | (r[14] as u32 & 1) << 7,
                37 => p = p & 127 | (r[14] as u32 >> 2 & 1) << 7,
                12 | 115 => {}
                249 if !self.chr_ram => p = jumble(p, &CHR_JUMBLE, r[14], 10),
                _ => {}
            }
            match self.mapper {
                119 if p & 0x40 != 0 => self.chr_page(slot, EXTRA, p & 7),
                74 if matches!(p, 8 | 9) => self.chr_page(slot, EXTRA, p & 1),
                192 if matches!(p, 8..=11) => self.chr_page(slot, EXTRA, p & 3),
                _ => self.chr1(slot, p),
            }
            // Le miroir de ces variantes sort du registre de motifs.
            if matches!(self.mapper, 118 | 158) && slot < 4 {
                self.table(slot, CIRAM, p >> 7 & 1);
            }
        }
        if self.mapper == 95 {
            (0..4).for_each(|i| self.table(i, CIRAM, r[i / 2] as u32 >> 5 & 1));
        }
    }

    fn latched(&mut self) {
        (0..2).for_each(|i| self.chr4(i * 4, self.r[i * 2 + self.latch[i] as usize] as u32));
    }
    fn vrc1(&mut self) {
        (0..2).for_each(|i| self.chr4(i * 4, self.r[i] as u32 | (self.m[0] as u32 >> (1 + i) & 1) << 4));
    }
    fn g101(&mut self) {
        let bank = self.r[0] as i32;
        let swap = if self.m[0] != 0 { 2 } else { 0 };
        self.prg8(swap, bank);
        self.prg8(2 - swap, -2);
    }
    fn x1017(&mut self) {
        let r = self.r;
        let flip = if self.m[0] & 2 != 0 { 4 } else { 0 };
        (0..2).for_each(|i| self.chr2(i * 2 ^ flip, r[i] as u32 >> 1));
        (0..4).for_each(|i| self.chr1((4 + i) ^ flip, r[2 + i] as u32));
    }
    fn sunsoft4(&mut self) {
        self.mirror(self.m[0] & 3);
        if self.m[0] & 0x10 != 0 {
            let which = self.nt_map.map(|m| m as usize / 0x400);
            (0..4).for_each(|i| self.table(i, CHR, self.r[which[i]] as u32));
        }
    }
    fn action53(&mut self) {
        let [chr, inner, mode, outer] = [0, 1, 2, 3].map(|i| self.r[i] as i32);
        self.chr8(chr as u32 & 3);
        self.mirror(match self.m[1] & 3 { n @ 0..=1 => FIRST | n, 2 => VERTICAL, _ => HORIZONTAL });
        let width = mode >> 4 & 3;
        let mask = (1 << width) - 1;
        if mode >> 2 & 3 < 2 {
            return self.prg32(outer & !mask | inner & mask);
        }
        let bank = (outer & !mask) << 1 | inner & ((2 << width) - 1);
        for half in 0..2 {
            self.prg16(half as usize * 2, if half == mode >> 2 & 1 { outer * 2 + half } else { bank });
        }
    }

    fn vrc4(&mut self, a: u16, v: u8) {
        // Les deux fils d'adresse varient d'une carte à l'autre ; sans précision, on accepte toutes.
        let bit = |list: &[u16]| list.iter().any(|b| a >> b & 1 != 0) as u16;
        let (p0, p1): (&[u16], &[u16]) = match (self.mapper, self.sub) {
            (21, 1) => (&[1], &[2]),
            (21, 2) => (&[6], &[7]),
            (21, _) => (&[1, 6], &[2, 7]),
            (22, _) | (25, 1 | 3) => (&[1], &[0]),
            (23, 1 | 3) => (&[0], &[1]),
            (23, 2) => (&[2], &[3]),
            (23, _) => (&[0, 2], &[1, 3]),
            (25, 2) => (&[3], &[2]),
            _ => (&[1, 3], &[0, 2]),
        };
        let pin = bit(p0) | bit(p1) << 1;
        let old = self.mapper == 22 || self.sub == 3;
        match a >> 12 {
            8 => {
                self.r[8] = v as u16 & 31;
                self.vrc4_prg();
            }
            9 if old || pin < 2 => self.mirror(if old || v > 3 { v & 1 } else { v & 3 }),
            9 => {
                self.m[0] = v >> 1 & 1;
                self.vrc4_prg();
            }
            0xA => self.prg8(1, v as i32 & 31),
            n @ 0xB..=0xE => {
                let i = (n as usize - 0xB) * 2 + (pin >> 1) as usize;
                let r = &mut self.r[i];
                *r = if pin & 1 == 0 { *r & !15 | v as u16 & 15 } else { *r & 15 | (v as u16 & 31) << 4 };
                let bank = *r as u32 >> (self.mapper == 22) as u32;
                self.chr1(i, bank);
            }
            0xF if !old => match pin {
                0 => self.irq.latch = self.irq.latch & 0xF0 | v as u16 & 15,
                1 => self.irq.latch = self.irq.latch & 15 | (v as u16 & 15) << 4,
                2 => self.vrc_control(v),
                _ => self.vrc_acknowledge(),
            },
            _ => {}
        }
    }
    fn vrc4_prg(&mut self) {
        let swap = if self.m[0] != 0 { 2 } else { 0 };
        self.prg8(swap, self.r[8] as i32);
        self.prg8(2 - swap, -2);
    }
    fn vrc_control(&mut self, v: u8) {
        let i = &mut self.irq;
        (i.again, i.enable, i.mode, i.line) = (v & 1 != 0, v & 2 != 0, v >> 2 & 1, false);
        if i.enable {
            (i.counter, i.scaler) = (i.latch, 341);
        }
    }
    fn vrc_acknowledge(&mut self) {
        (self.irq.enable, self.irq.line) = (self.irq.again, false);
    }

    fn n163_write(&mut self, a: u16, v: u8) {
        let w = v as u32;
        match a & 0xF800 {
            0x4800 => self.sound.n163.write(v),
            0x5000 => (self.irq.counter, self.irq.line) = (self.irq.counter & 0x7F00 | v as u16, false),
            0x5800 => (self.irq.counter, self.irq.enable, self.irq.line) = (self.irq.counter & 0xFF | (v as u16 & 0x7F) << 8, v & 0x80 != 0, false),
            n @ 0x8000..=0xD800 => {
                let i = (n as usize - 0x8000) >> 11;
                self.r[i] = v as u16;
                if self.mapper == 210 {
                    return if i < 8 { self.chr1(i, w) };
                }
                self.n163_video();
            }
            0xE000 => {
                self.prg8(0, v as i32 & 63);
                self.sound.muted = v & 0x40 != 0;
                if self.mapper == 210 && self.sub != 1 {
                    self.mirror([FIRST, VERTICAL, 3, HORIZONTAL][v as usize >> 6]);
                }
            }
            0xE800 => {
                self.prg8(1, v as i32 & 63);
                self.m[1] = v >> 6;
                if self.mapper == 19 {
                    self.n163_video();
                }
            }
            0xF000 => self.prg8(2, v as i32 & 63),
            0xF800 => {
                self.r[14] = v as u16;
                self.sound.n163.select(v);
            }
            _ => {}
        }
    }
    fn n163_video(&mut self) {
        for i in 0..12 {
            let bank = self.r[i] as u32;
            let own = bank >= 0xE0 && (i >= 8 || self.m[1] >> (i / 4) & 1 == 0);
            match (i, own) {
                (0..=7, true) => self.chr_page(i, CIRAM, bank & 1),
                (0..=7, false) => self.chr1(i, bank),
                (_, true) => self.table(i - 8, CIRAM, bank & 1),
                (_, false) => self.table(i - 8, CHR, bank),
            }
        }
    }

    // ---- Horloge : un cycle du processeur

    #[inline]
    pub fn clock(&mut self) {
        let i = &mut self.irq;
        i.quiet = i.quiet.saturating_sub(1);
        self.delay = self.delay.saturating_sub(1);
        if i.late > 0 {
            i.late -= 1;
            i.line |= i.late == 0;
        }
        // La plupart des cartouches ne comptent pas les cycles.
        if !matches!(self.mapper, 0..=4 | 7 | 9..=11 | 34 | 66 | 71 | 118 | 119) {
            self.count_cycle();
        }
    }
    #[inline(never)]
    fn count_cycle(&mut self) {
        let i = &mut self.irq;
        match self.mapper {
            90 | 209 | 211 if i.mode & 3 == 0 => Self::jingtai_count(i),
            5 => self.mmc5.clock(),
            40 if i.enable => {
                i.counter += 1;
                (i.line, i.enable) = (i.counter == 4096, i.counter != 4096);
            }
            42 if i.enable => {
                i.counter = i.counter + 1 & 0x7FFF;
                i.line = i.counter >= 0x6000;
            }
            16 | 153 | 157 | 159 if i.enable => {
                i.counter = i.counter.wrapping_sub(1);
                if i.counter == 0xFFFF {
                    (i.line, i.enable) = (true, false);
                }
            }
            18 if i.enable => {
                let mask = match i.mode { 0 => 0xFFFF, 1 => 0xFFF, 2 | 3 => 0xFF, _ => 0xF };
                let low = (i.counter & mask).wrapping_sub(1) & mask;
                i.line |= low == mask;
                i.counter = i.counter & !mask | low;
            }
            19 if i.enable && i.counter != 0x7FFF => {
                i.counter += 1;
                i.line |= i.counter == 0x7FFF;
            }
            20 => self.fds.clock(),
            21 | 23 | 25 | 24 | 26 | 85 if i.enable => {
                if i.mode == 0 {
                    i.scaler -= 3;
                    if i.scaler > 0 {
                        return;
                    }
                    i.scaler += 341;
                }
                if i.counter & 0xFF == 0xFF {
                    (i.counter, i.line) = (i.latch, true);
                } else {
                    i.counter += 1;
                }
            }
            64 | 158 => {
                i.scaler = (i.scaler + 1) & 3;
                if i.scaler == 0 && i.mode == 1 {
                    Self::count(i, 1);
                }
            }
            65 if i.enable && i.counter > 0 => {
                i.counter -= 1;
                i.line |= i.counter == 0;
            }
            67 if i.enable => {
                i.counter = i.counter.wrapping_sub(1);
                if i.counter == 0xFFFF {
                    (i.line, i.enable) = (true, false);
                }
            }
            69 if i.mode != 0 => {
                i.counter = i.counter.wrapping_sub(1);
                i.line |= i.counter == 0xFFFF && i.enable;
            }
            73 if i.enable => {
                let mask = if i.mode != 0 { 0xFF } else { 0xFFFF };
                if i.counter & mask == mask {
                    (i.counter, i.line) = (i.counter & !mask | i.latch & mask, true);
                } else {
                    i.counter += 1;
                }
            }
            _ => {}
        }
    }
    fn count(i: &mut Irq, delay: u8) {
        if i.counter == 0 {
            i.counter = i.latch + 1;
        }
        i.counter -= 1;
        if i.counter == 0 && i.enable {
            if delay == 0 { i.line = true } else { i.late = delay }
        }
    }

    // ---- Accès de la puce vidéo

    /// La puce vidéo pose une adresse : certains circuits comptent les lignes ainsi.
    pub fn bus(&mut self, a: u16) {
        match self.mapper {
            // L'image se dessine point par point : le haut de l'écran prend une moitié des motifs, le bas l'autre.
            163 | 164 => {
                let table = a & 0x2000 != 0;
                if table && !self.irq.a12 && self.m[0] & 0x80 != 0 {
                    let half = a as u32 >> 9 & 1;
                    (0..2).for_each(|i| self.chr4(i * 4, half));
                }
                return self.irq.a12 = table;
            }
            90 | 209 | 211 => {
                let high = a & 0x1000 != 0;
                let rise = high && !std::mem::replace(&mut self.irq.a12, high);
                if rise && self.irq.mode & 3 == 1 || self.irq.mode & 3 == 2 { Self::jingtai_count(&mut self.irq) }
                return self.irq.a12 = high;
            }
            91 | 117 => {
                let high = a & 0x1000 != 0;
                let i = &mut self.irq;
                if high && !std::mem::replace(&mut i.a12, high) {
                    // La 91 compte toutes les montées, la 117 une par ligne.
                    if (i.quiet == 0 || self.mapper == 91) && i.enable && i.counter > 0 {
                        i.counter -= 1;
                        i.line |= i.counter == 0;
                    }
                    i.quiet = 6;
                }
                return i.a12 = high;
            }
            _ => {}
        }
        let delay = match self.mapper { 4 | 12 | 37 | 47 | 74 | 115 | 118 | 119 | 189 | 192 | 245 | 249 => 0, 48 => 6, 64 | 158 => 3, _ => return };
        let i = &mut self.irq;
        let high = a & 0x1000 != 0;
        if high && !std::mem::replace(&mut i.a12, high) {
            if i.quiet == 0 && i.mode == 0 {
                Self::count(i, delay);
            }
            i.quiet = 6;
        }
        i.a12 = high;
    }

    fn page(&self, src: u8, at: usize) -> u8 {
        match src { CHR => self.chr[at], CIRAM => self.ciram[at], _ => self.extra[at] }
    }
    pub fn read_chr(&mut self, a: u16) -> u8 {
        if self.mapper == 5 {
            return self.mmc5_fetch(a);
        }
        let v = self.peek_chr(a);
        if matches!(self.mapper, 9 | 10 | 90 | 209 | 211) && a & 0x2FF0 >= 0xFD0 && a & 0x2000 == 0 {
            let side = (a >> 12 & 1) as usize;
            let new = match a & 0xFF8 { 0xFD8 => false, 0xFE8 => true, _ => return v };
            if self.latch[side] != new {
                self.latch[side] = new;
                if self.mapper < 90 { self.latched() } else if self.m[3] & 0x80 != 0 { self.jingtai() }
            }
        }
        v
    }
    /// Lecture sans conséquence.
    pub fn peek_chr(&self, a: u16) -> u8 {
        let low = a as usize & 0x3FF;
        if a & 0x2000 != 0 {
            let i = a as usize >> 10 & 3;
            return self.page(self.nt_src[i], self.nt_map[i] as usize + low);
        }
        if self.mapper == 185 && self.m[0] != 0 {
            return 0xFF;
        }
        let i = a as usize >> 10 & 7;
        self.page(self.chr_src[i], self.chr_map[i] as usize + low)
    }
    pub fn write_chr(&mut self, a: u16, v: u8) {
        if self.mapper == 5 && a & 0x2000 != 0 {
            return self.mmc5_table(a, v);
        }
        let i = a as usize >> 10;
        let (src, map) = if a & 0x2000 != 0 { (self.nt_src[i & 3], self.nt_map[i & 3]) } else { (self.chr_src[i & 7], self.chr_map[i & 7]) };
        if src != CHR || self.chr_ram {
            let at = map as usize + (a as usize & 0x3FF);
            self.video(src)[at] = v;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cart(mapper: u8, prg: u8, chr: u8) -> Cart {
        let mut rom = vec![0; 16 + prg as usize * 0x4000 + chr as usize * 0x2000];
        rom[..8].copy_from_slice(&[b'N', b'E', b'S', 0x1A, prg, chr, mapper << 4, mapper & 0xF0]);
        for (i, b) in rom[16..][..prg as usize * 0x4000].iter_mut().enumerate() {
            *b = (i / 0x2000) as u8;
        }
        Cart::new(rom, "").unwrap()
    }

    #[test]
    fn banks_follow_the_registers() {
        let mut c = cart(2, 8, 0);
        c.write(0x8000, 3);
        assert_eq!([c.read(0x8000, 0), c.read(0xA000, 0), c.read(0xE000, 0)], [6, 7, 15]);

        let mut c = cart(4, 8, 8);
        c.write(0x8000, 6);
        c.write(0x8001, 5);
        assert_eq!([c.read(0x8000, 0), c.read(0xC000, 0)], [5, 14]);
        c.write(0x8000, 0x46);
        assert_eq!([c.read(0x8000, 0), c.read(0xC000, 0)], [14, 5]);

        let mut c = cart(1, 8, 0);
        for i in 0..5 {
            c.write(0xE000, 2 >> i & 1);
            c.clock();
            c.clock();
        }
        assert_eq!([c.read(0x8000, 0), c.read(0xC000, 0)], [4, 14]);
    }

    #[test]
    fn compilations_choose_their_game() {
        // Banques vues par le processeur aux quatre fenêtres de 8 Kio.
        let see = |c: &mut Cart| [0x8000, 0xA000, 0xC000, 0xE000].map(|a| c.read(a, 0));
        let mut c = cart(15, 8, 0);
        c.write(0x8001, 2);
        assert_eq!(see(&mut c), [4, 5, 14, 15]);
        c.write(0x8002, 0x83);
        assert_eq!(see(&mut c), [7; 4]);
        // Action 52 : tout est dans l'adresse.
        let mut c = cart(228, 8, 8);
        c.write(0x8000 | 3 << 6 | 0x20, 0);
        assert_eq!(see(&mut c), [6, 7, 6, 7]);
        c.write(0x8000 | 2 << 6, 0);
        assert_eq!(see(&mut c), [4, 5, 6, 7]);
        // Puce à additionneur : le jeu vérifie ses calculs.
        let mut c = cart(136, 4, 8);
        for (a, v) in [(0x4101, 0), (0x4103, 0), (0x4102, 0x13), (0x4100, 0), (0x4103, 1), (0x4100, 0)] { c.write(a, v) }
        assert_eq!(c.read(0x4100, 0xC0), 0xD4);
        c.write(0x8000, 0);
        assert_eq!((see(&mut c), c.chr_map[0]), ([4, 5, 6, 7], 4 * 0x2000));
        // Waixing : au réglage 2, le fil 14 sort sur le 16.
        assert_eq!(jumble(2, &PRG_JUMBLE, 2, 13), 8);
        assert_eq!((0..4).map(|h| (0..64).map(|b| jumble(b, &PRG_JUMBLE, h, 13)).collect::<std::collections::BTreeSet<_>>().len()).collect::<Vec<_>>(), [64; 4]);
        assert_eq!((0..8).map(|h| (0..256).map(|b| jumble(b, &CHR_JUMBLE, h, 10)).collect::<std::collections::BTreeSet<_>>().len()).collect::<Vec<_>>(), [256; 8]);
        // Super Mario Bros. 2 japonais, copié sur cartouche.
        let mut c = cart(40, 4, 1);
        assert_eq!((c.read(0x6000, 0), see(&mut c)), (6, [4, 5, 0, 7]));
        c.write(0xA000, 0);
        (0..4095).for_each(|_| c.clock());
        assert!(!c.irq());
        c.clock();
        assert!(c.irq());
    }

    #[test]
    fn mmc3_counts_rises_of_a12() {
        let mut c = cart(4, 2, 1);
        c.write(0xC000, 2);
        c.write(0xC001, 0);
        c.write(0xE001, 0);
        let mut lines = 0;
        while !c.irq() {
            c.bus(0);
            (0..10).for_each(|_| c.clock());
            c.bus(0x1000);
            lines += 1;
        }
        assert_eq!(lines, 3);
    }
}
