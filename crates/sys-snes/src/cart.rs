//! Cartouche : en-tête, plan mémoire et puces supplémentaires.

use emu_core::{Persist, StateIo};

// Une page de 8 Kio du plan mémoire : sa nature (0 : rien), et sa place dans la mémoire visée.
pub const ROM: u32 = 1;
pub const RAM: u32 = 2;
pub const WRAM: u32 = 3;
pub const IO: u32 = 4;
pub const CHIP: u32 = 5;
pub const OFFSET: u32 = 0x0FFF_FFFF;

pub struct Cart {
    pub rom: Vec<u8>,
    pub ram: Vec<u8>,
    pub ram_mask: usize,
    pub pages: Vec<u32>,
    pub board: String,
    pub title: String,
    pub pal: bool,
    pub battery: bool,
    pub dirty: bool,
    pub irq: bool,
    /// Cycles que les puces peuvent laisser passer avant de rattraper le processeur.
    pub patience: u32,
    pub chip: Chip,
}
impl Persist for Cart {
    fn persist(&mut self, s: &mut StateIo) {
        self.ram.persist(s);
        self.irq.persist(s);
        self.chip.persist(s);
    }
}

pub enum Chip { None }
impl Persist for Chip {
    fn persist(&mut self, _s: &mut StateIo) {}
}

/// Vraisemblance d'un en-tête à cette adresse.
fn score(rom: &[u8], at: usize) -> i32 {
    if rom.len() < at + 0x50 {
        return 0;
    }
    let w = |i: usize| u16::from_le_bytes([rom[at + i], rom[at + i + 1]]);
    let reset = w(0x4C);
    if reset < 0x8000 {
        return 0;
    }
    let mut s = match rom[at & !0x7FFF | reset as usize & 0x7FFF] {
        0x78 | 0x18 | 0x38 | 0x9C | 0x4C | 0x5C => 8,
        0xC2 | 0xE2 | 0xAD | 0xAE | 0xAC | 0xAF | 0xA9 | 0xA2 | 0xA0 | 0x20 | 0x22 => 4,
        0x40 | 0x60 | 0x6B | 0xCD | 0xEC | 0xCC => -4,
        0x00 | 0x02 | 0xDB | 0x42 | 0xFF => -8,
        _ => 0,
    };
    if w(0x2C) as u32 + w(0x2E) as u32 == 0xFFFF { s += 4 }
    let mode = rom[at + 0x25] & !0x10;
    if at == 0x7FB0 && mode == 0x20 || at == 0xFFB0 && mode == 0x21 { s += 2 }
    let s = s.max(0);
    if s > 0 && at > 0x400000 { s + 4 } else { s }
}

/// Replie une adresse dans une mémoire dont la taille n'est pas une puissance de deux.
fn mirror(mut a: u32, mut size: u32) -> u32 {
    if size == 0 {
        return 0;
    }
    let (mut base, mut mask) = (0, 1 << 23);
    while a >= size {
        while a & mask == 0 {
            mask >>= 1;
        }
        a -= mask;
        if size > mask {
            size -= mask;
            base += mask;
        }
        mask >>= 1;
    }
    base + a
}
/// Retire de l'adresse les fils que la cartouche ne relie pas.
fn reduce(mut a: u32, mut mask: u32) -> u32 {
    while mask != 0 {
        let low = (mask & mask.wrapping_neg()) - 1;
        a = a >> 1 & !low | a & low;
        mask = (mask & (mask - 1)) >> 1;
    }
    a
}

impl Cart {
    pub fn new(mut rom: Vec<u8>, name: &str) -> Result<Self, String> {
        // Certaines copies commencent par 512 octets ajoutés par l'appareil qui les a faites.
        if rom.len() & 0x7FFF == 512 {
            rom.drain(..512);
        }
        if rom.len() < 0x8000 {
            return Err("ce fichier est trop petit pour un jeu Super Nintendo".into());
        }
        let at = [0x7FB0, 0xFFB0, 0x407FB0, 0x40FFB0].into_iter().rev().max_by_key(|a| score(&rom, *a)).unwrap();
        let h: Vec<u8> = (0..0x50).map(|i| rom.get(at + i).copied().unwrap_or(0)).collect();
        let title: String = h[0x10..0x25].iter().map(|c| if (0x20..0x7F).contains(c) { *c as char } else { ' ' }).collect::<String>().trim().into();
        let kind = h[0x26];
        let chip = if kind & 15 >= 3 { kind >> 4 } else { 0xFF };
        let extended = h[0x2A] == 0x33;
        let shift = if extended && h[0x0D] & 7 != 0 { h[0x0D] & 7 } else if kind >> 4 == 1 { 5 } else { 0 };
        let mut size = if h[0x28] != 0 { 1024usize << ((h[0x28] - 1 & 7) + 1) } else { 0 };
        if shift != 0 {
            size = size.max(1024 << shift);
        }

        let mut mode = match h[0x25] & !0x10 {
            0x20 | 0x22 | 0x23 => "LOROM",
            0x21 | 0x2A => "HIROM",
            0x25 => "EXHIROM",
            _ => match at { 0x7FB0 => "LOROM", 0xFFB0 => "HIROM", 0x407FB0 => "EXLOROM", _ => "EXHIROM" },
        };
        if at == 0x407FB0 { mode = "EXLOROM" }
        if title == "YUYU NO QUIZ DE GO!GO" { mode = "LOROM" }
        let ram = if size > 0 { "-RAM" } else { "" };
        let board = match (chip, h[0x0F]) {
            (0, _) => format!("NEC-{mode}{ram}"),
            (1, _) => "GSU".into(),
            (2, _) => "OBC1".into(),
            (3, _) => "SA1".into(),
            (4, _) => "SDD1".into(),
            (5, _) => format!("{mode}{ram}-SHARPRTC"),
            (15, 0) => "SPC7110".into(),
            (15, 1) => "EXNEC".into(),
            (15, 2) => "ARM".into(),
            (15, 0x10) => "CX4".into(),
            _ => format!("{mode}{ram}"),
        };
        let region = h[0x29];
        let lower = name.to_lowercase();
        let any = |l: &[&str]| l.iter().any(|s| lower.contains(s));
        let pal = if any(&["(usa", "(japan", "(world", "(korea", "(brazil"]) { false }
            else if any(&["(europe", "(france", "(germany", "(spain", "(italy", "(australia", "(sweden", "(scandinavia"]) { true }
            else { !matches!(region, 0 | 1 | 0x0B | 0x0D | 0x0F | 0x10) };
        let mut c = Self {
            rom, ram: vec![0xFF; size], ram_mask: 0, pages: vec![0; 2048], board, title, pal,
            battery: size > 0, dirty: false, irq: false, patience: u32::MAX, chip: Chip::None,
        };
        c.wire()?;
        Ok(c)
    }

    /// Prise vide, le temps d'une réinitialisation.
    pub fn empty() -> Self {
        Self {
            rom: vec![], ram: vec![], ram_mask: 0, pages: vec![], board: String::new(), title: String::new(), pal: false, battery: false,
            dirty: false, irq: false, patience: u32::MAX, chip: Chip::None,
        }
    }

    /// Associe des plages comme `00-3f,80-bf:8000-ffff` à une mémoire.
    fn map(&mut self, kind: u32, place: &str, mask: u32, base: u32, size: u32) {
        let range = |s: &str| {
            let (a, b) = s.split_once('-').unwrap_or((s, s));
            [a, b].map(|v| u32::from_str_radix(v, 16).unwrap())
        };
        let total = match (kind, size) {
            (_, 1..) => size,
            (ROM, _) => self.rom.len() as u32,
            (RAM, _) => self.ram.len() as u32,
            _ => 0,
        };
        let (banks, places) = place.split_once(':').unwrap();
        for [b0, b1] in banks.split(',').map(range) {
            for [a0, a1] in places.split(',').map(range) {
                for bank in b0..=b1 {
                    for page in a0 >> 13..=a1 >> 13 {
                        let mut at = reduce(bank << 16 | page << 13, mask);
                        if total != 0 {
                            let base = mirror(base, total);
                            at = base + mirror(at, total - base);
                        }
                        self.pages[(bank << 3 | page) as usize] = kind << 28 | at;
                    }
                }
            }
        }
    }

    fn wire(&mut self) -> Result<(), String> {
        let b = self.board.clone();
        let small = self.rom.len() <= if b.starts_with("NEC") { 0x100000 } else { 0x200000 };
        let has_ram = !self.ram.is_empty();
        self.ram_mask = self.ram.len().max(1).next_power_of_two() - 1;
        if self.ram.is_empty() {
            self.ram = vec![0; 1];
        }
        let base = b.trim_end_matches("-SHARPRTC").trim_end_matches("-RAM");
        match base {
            "LOROM" => {
                self.map(ROM, if small && has_ram { "00-6f,80-ef:8000-ffff" } else { "00-7d,80-ff:8000-ffff" }, 0x8000, 0, 0);
                if !has_ram {
                    self.map(ROM, "40-7d,c0-ff:0000-7fff", 0x8000, 0, 0);
                }
                if has_ram {
                    self.map(RAM, if small { "70-7d,f0-ff:0000-ffff" } else { "70-7d,f0-ff:0000-7fff" }, 0x8000, 0, 0);
                }
            }
            "HIROM" => {
                self.map(ROM, "00-3f,80-bf:8000-ffff", 0, 0, 0);
                self.map(ROM, "40-7d,c0-ff:0000-ffff", 0, 0, 0);
                if has_ram { self.map(RAM, "20-3f,a0-bf:6000-7fff", 0xE000, 0, 0) }
            }
            "EXHIROM" => {
                self.map(ROM, "00-3f:8000-ffff", 0, 0x400000, 0);
                self.map(ROM, "40-7d:0000-ffff", 0, 0x400000, 0);
                self.map(ROM, "80-bf:8000-ffff", 0xC00000, 0, 0);
                self.map(ROM, "c0-ff:0000-ffff", 0xC00000, 0, 0);
                if has_ram { self.map(RAM, "20-3f,80-bf:6000-7fff", 0xE000, 0, 0) }
            }
            "EXLOROM" => {
                self.map(ROM, "00-7d:8000-ffff", 0x808000, 0x400000, 0);
                self.map(ROM, "80-ff:8000-ffff", 0x808000, 0, 0);
                if has_ram { self.map(RAM, "70-7d,f0-ff:0000-7fff", 0x8000, 0, 0) }
            }
            _ => return Err(format!("la puce de cette cartouche ({b}) n'est pas encore émulée")),
        }
        // La mémoire et les registres de la console passent devant.
        self.map(WRAM, "00-3f,80-bf:0000-1fff", 0, 0, 0x2000);
        self.map(WRAM, "7e-7f:0000-ffff", 0, 0, 0x20000);
        self.map(IO, "00-3f,80-bf:2000-5fff", 0, 0, 0);
        Ok(())
    }

    pub fn reset(&mut self) {
        self.irq = false;
    }
    /// Fait avancer les puces.
    pub fn run(&mut self, _clocks: u32) {}
    pub fn chip_read(&mut self, _a: u32, open: u8) -> u8 {
        open
    }
    pub fn chip_write(&mut self, _a: u32, _v: u8) {}
    pub fn io_read(&mut self, _a: u32, open: u8) -> u8 {
        open
    }
    pub fn io_write(&mut self, _a: u32, _v: u8) {}
    /// Une copie va lire à cette adresse.
    pub fn dma(&mut self, _channel: usize, _a: u32) {}
    pub fn dma_register(&mut self, _r: u32, _v: u8) {}
}
