//! Cartouche : en-tête, plan mémoire et puces supplémentaires.

use crate::{chip::{self, Chip, Mem}, firmware};
use emu_core::{Persist, StateIo};

// Une page de 8 Kio du plan mémoire : sa nature (0 : rien), et sa place dans la mémoire visée.
pub const ROM: u32 = 1;
pub const RAM: u32 = 2;
pub const WRAM: u32 = 3;
pub const IO: u32 = 4;
pub const CHIP: u32 = 5;
/// Page de ROM dont les vecteurs d'interruption peuvent être détournés.
pub const VECTOR: u32 = 6;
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
    /// Cycles de Super FX et de SA-1 par cycle de la console, en 1/65536.
    pub speed: u32,
    /// Dernière adresse demandée par le processeur.
    pub mar: u32,
    /// Fil d'adresse qui choisit l'état ou les données du DSP.
    select: u32,
}
impl Persist for Cart {
    fn persist(&mut self, s: &mut StateIo) {
        self.ram.persist(s);
        self.irq.persist(s);
        self.chip.persist(s);
        self.banks();
    }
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
        let best = |rom: &[u8]| [0x7FB0, 0xFFB0, 0x407FB0, 0x40FFB0].map(|a| score(rom, a)).into_iter().max();
        if rom.len() & 0x7FFF == 512 && best(&rom[512..]) >= best(&rom) {
            rom.drain(..512);
        }
        if rom.len() < 0x8000 {
            return Err("ce fichier est trop petit pour un jeu Super Nintendo".into());
        }
        // Une copie incomplète se complète jusqu'à la page suivante.
        rom.resize(rom.len().next_multiple_of(0x8000), 0);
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
        // Des Super FX d'avant l'en-tête étendu ne déclarent pas leur mémoire de travail.
        if chip == 1 { size = size.max(0x8000) }
        if chip == 2 { size = size.max(0x2000) }
        let ram = if size > 0 { "-RAM" } else { "" };
        let board = match (chip, h[0x0F]) {
            (0, _) => format!("NEC-{mode}{ram}"),
            (1, _) => "GSU".into(),
            (2, _) => "OBC1".into(),
            (3, _) => "SA1".into(),
            (4, _) => "SDD1".into(),
            (5, _) if kind == 0x55 => format!("{mode}{ram}-SHARPRTC"),
            (15, 0) if kind & 15 != 3 => "SPC7110".into(),
            (15, 1) => format!("EXNEC{ram}"),
            (15, 2) => "ST018".into(),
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
            rom, ram: vec![0x00; size], ram_mask: 0, pages: vec![0; 2048], board, title, pal,
            battery: size > 0 && !matches!(kind & 15, 0 | 1 | 3 | 4), dirty: false, irq: false, patience: u32::MAX, chip: Chip::None, speed: 0x10000, mar: 0, select: 0,
        };
        c.wire()?;
        Ok(c)
    }

    /// Prise vide, le temps d'une réinitialisation.
    pub fn empty() -> Self {
        Self {
            rom: vec![], ram: vec![], ram_mask: 0, pages: vec![], board: String::new(), title: String::new(), pal: false, battery: false,
            dirty: false, irq: false, patience: u32::MAX, chip: Chip::None, speed: 0x10000, mar: 0, select: 0,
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
        self.ram.resize(self.ram.len().max(1).next_power_of_two(), 0);
        self.ram_mask = self.ram.len() - 1;
        let base = b.trim_end_matches("-SHARPRTC").trim_end_matches("-RAM");
        if !matches!(base, "LOROM" | "HIROM" | "EXHIROM" | "EXLOROM" | "NEC-LOROM" | "NEC-HIROM" | "EXNEC" | "SPC7110") {
            // Les puces lisent la ROM avec un simple masque.
            let n = self.rom.len() as u32;
            self.rom = (0..n.next_power_of_two()).map(|a| self.rom[mirror(a, n) as usize]).collect();
        }
        let dsp = match self.title.as_str() {
            "PILOTWINGS" => (firmware::DSP1, "dsp1"),
            "DUNGEON MASTER" => (firmware::DSP2, "dsp2"),
            "TOP GEAR 3000" | "PLANETS CHAMP TG3000" => (firmware::DSP4, "dsp4"),
            t if t.starts_with("SD") && t.contains("GX") => (firmware::DSP3, "dsp3"),
            _ => (firmware::DSP1B, "dsp1b"),
        };
        match base {
            "LOROM" => {
                self.map(ROM, if small && has_ram { "00-6f,80-ef:8000-ffff" } else { "00-7d,80-ff:8000-ffff" }, 0x8000, 0, 0);
                // Le fil A15 n'est pas relié : la moitié basse répète la haute. Des traductions s'en servent.
                self.map(ROM, if has_ram { "40-6f,c0-ef:0000-7fff" } else { "40-7d,c0-ff:0000-7fff" }, 0x8000, 0, 0);
                if has_ram {
                    self.map(RAM, if small { "70-7d,f0-ff:0000-ffff" } else { "70-7d,f0-ff:0000-7fff" }, 0x8000, 0, 0);
                }
            }
            "HIROM" | "NEC-HIROM" => {
                self.map(ROM, "00-3f,80-bf:8000-ffff", 0, 0, 0);
                self.map(ROM, "40-7d,c0-ff:0000-ffff", 0, 0, 0);
                if has_ram { self.map(RAM, "20-3f,a0-bf:6000-7fff", 0xE000, 0, 0) }
                if base == "NEC-HIROM" {
                    self.map(CHIP, "00-1f,80-9f:6000-7fff", 0, 0, 0);
                    self.nec(dsp, 7.6e6, 1 << 12)?;
                }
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
                self.map(ROM, "40-6f:0000-7fff", 0x808000, 0x400000, 0);
                self.map(ROM, "c0-ef:0000-7fff", 0x808000, 0, 0);
                if has_ram { self.map(RAM, "70-7d,f0-ff:0000-7fff", 0x8000, 0, 0) }
            }
            "NEC-LOROM" => {
                self.map(ROM, "00-3f,80-bf:8000-ffff", 0x8000, 0, 0);
                if has_ram { self.map(RAM, if small { "70-7d,f0-ff:0000-ffff" } else { "70-7d,f0-ff:0000-7fff" }, 0x8000, 0, 0) }
                self.map(CHIP, match (has_ram, small) {
                    (false, _) => "30-3f,b0-bf:8000-ffff",
                    (true, true) => "20-3f,a0-bf:8000-ffff",
                    (true, false) => "60-6f,e0-ef:0000-7fff",
                }, 0, 0, 0);
                self.nec(dsp, 7.6e6, 1 << 14)?;
            }
            "EXNEC" => {
                self.map(ROM, "00-7d,80-ff:8000-ffff", 0x8000, 0, 0);
                self.map(CHIP, "60-6f,e0-ef:0000-7fff", 0, 0, 0);
                let two = self.title.starts_with("2DAN");
                let chip = if two { (firmware::ST011, "st011") } else { (firmware::ST010, "st010") };
                self.nec(chip, if two { 15.0e6 } else { 11.0e6 }, 1)?;
                (self.battery, self.ram) = (true, vec![0; 1]);
            }
            "GSU" => {
                self.map(ROM, "00-3f,80-bf:8000-ffff", 0x8000, 0, 0);
                self.map(ROM, "40-5f,c0-df:0000-ffff", 0, 0, 0);
                self.map(RAM, "00-3f,80-bf:6000-7fff", 0xFFE000, 0, 0);
                self.map(RAM, "70-71,f0-f1:0000-ffff", 0xFE0000, 0, 0);
                self.chip = Chip::Gsu(Box::new(chip::gsu::Gsu::new()));
                self.patience = 200;
            }
            "OBC1-LOROM" | "OBC1-HIROM" | "OBC1" => {
                self.map(ROM, "00-3f,80-bf:8000-ffff", 0x8000, 0, 0);
                self.map(CHIP, "00-3f,80-bf:6000-7fff", 0, 0, 0);
                self.map(CHIP, "70-71,f0-f1:6000-7fff,e000-ffff", 0, 0, 0);
                self.chip = Chip::Obc1;
            }
            "SA1" => {
                self.map(CHIP, "00-3f,80-bf:6000-7fff", 0, 0, 0);
                self.map(CHIP, "40-4f:0000-ffff", 0, 0, 0);
                self.chip = Chip::Sa1(Box::new(chip::sa1::Sa1::new(self.pal)));
                self.patience = 24;
            }
            "SDD1" => {
                if has_ram {
                    self.map(RAM, "00-3f,80-bf:6000-7fff", 0xE000, 0, 0);
                    self.map(RAM, "70-73:0000-ffff", 0x8000, 0, 0);
                }
                self.chip = Chip::Sdd1(Box::new(chip::sdd1::Sdd1::new()));
            }
            "CX4" => {
                firmware::need(firmware::CX4, "cx4")?;
                self.map(ROM, "00-3f,80-bf:8000-ffff", 0x8000, 0, 0);
                self.map(CHIP, "00-3f,80-bf:6000-7fff", 0, 0, 0);
                if has_ram { self.map(RAM, "70-77:0000-7fff", 0x8000, 0, 0) }
                self.chip = Chip::Cx4(Box::new(chip::cx4::Cx4::new()));
                self.patience = 200;
            }
            "SPC7110" => {
                self.map(CHIP, "50,58:0000-ffff", 0, 0, 0);
                self.chip = Chip::Spc7110(Box::new(chip::spc7110::Spc7110::new()));
            }
            _ => return Err(format!("la puce de cette cartouche ({b}) n'est pas encore émulée")),
        }
        self.banks();
        if matches!(self.chip, Chip::Sa1(_) | Chip::Gsu(_) | Chip::Cx4(_)) {
            for page in [0x007, 0x407] {
                self.pages[page] = self.pages[page] & OFFSET | VECTOR << 28;
            }
        }
        // La mémoire et les registres de la console passent devant.
        self.map(WRAM, "00-3f,80-bf:0000-1fff", 0, 0, 0x2000);
        self.map(WRAM, "7e-7f:0000-ffff", 0, 0, 0x20000);
        self.map(IO, "00-3f,80-bf:2000-5fff", 0, 0, 0);
        Ok(())
    }
    fn nec(&mut self, (program, name): (&[u8], &str), hz: f64, select: u32) -> Result<(), String> {
        firmware::need(program, name)?;
        self.chip = Chip::Nec(Box::new(chip::nec::Nec::new(program, hz)));
        (self.select, self.patience) = (select, 2000);
        Ok(())
    }

    /// Refait les pages de ROM que la puce déplace.
    fn banks(&mut self) {
        let len = self.rom.len();
        let page = |at: Option<usize>, kind: u32| at.map_or(0, |at| kind << 28 | at as u32);
        match &self.chip {
            Chip::Sa1(c) => {
                for bank in 0..256u32 {
                    for p in 0..8 {
                        if let Some(at) = c.rom_page(bank, p >= 4) {
                            let kind = if bank & 0x7F == 0 && p == 7 { VECTOR } else { ROM };
                            self.pages[(bank << 3 | p) as usize] = kind << 28 | ((at & (len - 1)) as u32 + (p & 3) * 0x2000);
                        }
                    }
                }
            }
            Chip::Sdd1(c) => {
                let kind = if c.active() { CHIP } else { ROM };
                for p in 0..0x200u32 {
                    self.pages[0x600 + p as usize] = kind << 28 | (c.rom_at(p << 13) & (len - 1)) as u32;
                }
                for bank in (0..0x40u32).chain(0x80..0xC0) {
                    for p in 4..8 {
                        self.pages[(bank << 3 | p) as usize] = ROM << 28 | ((c.low_bank(bank) as usize * 0x8000) & (len - 1)) as u32 + (p & 3) * 0x2000;
                    }
                }
            }
            Chip::Spc7110(c) => {
                for p in 0..0x200u32 {
                    let at = page(c.window(p << 13, len), ROM);
                    self.pages[0x600 + p as usize] = at;
                    if p & 4 != 0 {
                        self.pages[p as usize] = at;
                        self.pages[0x400 + p as usize] = at;
                    }
                }
                let ram = if c.ram_on() { RAM } else { 0 };
                self.map(ram, "00-3f,80-bf:6000-7fff", 0x80E000, 0, 0);
            }
            _ => {}
        }
    }

    pub fn reset(&mut self) {
        self.irq = false;
        let saved = self.nec_ram();
        // La puce repart de zéro, la mémoire sauvegardée reste.
        let (ram, battery) = (self.ram.clone(), self.battery);
        _ = self.wire();
        (self.ram, self.battery) = (ram, battery);
        if let (Chip::Nec(c), Some(d)) = (&mut self.chip, saved) {
            c.restore(&d);
        }
    }
    fn nec_ram(&self) -> Option<Vec<u8>> {
        match &self.chip { Chip::Nec(c) if self.select == 1 => Some(c.saved()), _ => None }
    }
    pub fn saved(&self) -> Vec<u8> {
        self.nec_ram().unwrap_or_else(|| self.ram.clone())
    }
    pub fn restore(&mut self, data: &[u8]) {
        if self.select == 1 {
            if let Chip::Nec(c) = &mut self.chip {
                c.restore(data);
            }
            return;
        }
        let n = data.len().min(self.ram.len());
        self.ram[..n].copy_from_slice(&data[..n]);
    }

    /// Fait avancer les puces.
    pub fn run(&mut self, clocks: u32) {
        let mut m = Mem { rom: &self.rom, ram: &mut self.ram, dirty: &mut self.dirty };
        match &mut self.chip {
            Chip::Sa1(c) => {
                c.run(&mut m, self.mar, clocks, self.speed);
                self.irq = c.irq();
            }
            Chip::Gsu(c) => {
                c.run(&mut m, clocks, self.speed);
                self.irq = c.irq;
            }
            Chip::Cx4(c) => {
                c.run(&mut m, clocks);
                self.irq = c.irq;
            }
            Chip::Nec(c) => c.run(clocks),
            _ => {}
        }
    }
    /// Page de ROM où les vecteurs peuvent venir de la puce.
    pub fn vector(&mut self, a: u32, at: usize) -> u8 {
        let other = match &mut self.chip {
            Chip::Sa1(c) => c.vector(a),
            Chip::Gsu(c) if a & 0xFFE0 == 0xFFE0 && c.owns_rom() => Some([0, 1, 0, 1, 4, 1, 0, 1, 0, 1, 8, 1, 0, 1, 12, 1][a as usize & 15]),
            Chip::Cx4(c) if a & 0xFFE0 == 0xFFE0 => c.stolen(a),
            _ => None,
        };
        other.unwrap_or(self.rom[at])
    }
    /// Mémoires que la puce SA-1 lit sans passer par le processeur : un code de triche doit y écrire.
    pub fn shared(&self) -> impl Fn(u32) -> bool + use<> {
        let sa1 = matches!(self.chip, Chip::Sa1(_));
        move |a| sa1 && (a >> 20 == 4 || a & 0x40_F800 == 0x3000)
    }
    pub fn cell(&mut self, a: u32) -> Option<&mut u8> {
        if !self.shared()(a) { return None; }
        let len = self.ram.len().max(1);
        match &mut self.chip {
            Chip::Sa1(c) if a >> 20 != 4 => Some(c.cell(a)),
            _ => self.ram.get_mut((a & 0xF_FFFF) as usize % len),
        }
    }
    pub fn chip_read(&mut self, a: u32, open: u8) -> u8 {
        let mut m = Mem { rom: &self.rom, ram: &mut self.ram, dirty: &mut self.dirty };
        match &mut self.chip {
            Chip::Sa1(c) => c.ram_read(&mut m, a),
            Chip::Cx4(c) => c.get(a, open),
            Chip::Nec(c) if self.select == 1 => match a & 0x7FFF {
                n if a & 0x80000 != 0 => c.ram_read(n & 0xFFF),
                n @ 0..0x4000 => c.read(n & 1 != 0),
                _ => open,
            },
            Chip::Nec(c) => c.read(a & self.select != 0),
            Chip::Obc1 => m.ram(chip::obc1(&m, a).0),
            Chip::Spc7110(c) => c.read(&m, a, open),
            Chip::Sdd1(c) => {
                let v = c.stream(&m, a);
                if !c.active() {
                    self.banks();
                }
                v
            }
            _ => open,
        }
    }
    pub fn chip_write(&mut self, a: u32, v: u8) {
        let mut m = Mem { rom: &self.rom, ram: &mut self.ram, dirty: &mut self.dirty };
        match &mut self.chip {
            Chip::Sa1(c) => c.ram_write(&mut m, a, v),
            Chip::Cx4(c) => {
                c.set(a, v);
                self.irq = c.irq;
            }
            Chip::Nec(c) if self.select == 1 => match a & 0x7FFF {
                n if a & 0x80000 != 0 => {
                    c.ram_write(n & 0xFFF, v);
                    self.dirty = true;
                }
                n @ 0..0x4000 => c.write(n & 1 != 0, v),
                _ => {}
            },
            Chip::Nec(c) => c.write(a & self.select != 0, v),
            Chip::Obc1 => chip::obc1_write(&mut m, a, v),
            _ => {}
        }
    }
    pub fn io_read(&mut self, a: u32, open: u8) -> u8 {
        let m = Mem { rom: &self.rom, ram: &mut self.ram, dirty: &mut self.dirty };
        match (&mut self.chip, a & 0xFFFF) {
            (Chip::Sa1(c), 0x2200..=0x23FF | 0x3000..=0x37FF) => c.read(a, open),
            (Chip::Gsu(c), 0x3000..=0x34FF) => {
                let v = c.get(a);
                self.irq = c.irq;
                v
            }
            (Chip::Sdd1(c), 0x4800..=0x480F) => c.read(a, &m),
            (Chip::Spc7110(c), 0x4800..=0x483F) => c.read(&m, a, open),
            _ => open,
        }
    }
    pub fn io_write(&mut self, a: u32, v: u8) {
        let mut m = Mem { rom: &self.rom, ram: &mut self.ram, dirty: &mut self.dirty };
        let moved = match (&mut self.chip, a & 0xFFFF) {
            (Chip::Sa1(c), 0x2200..=0x23FF | 0x3000..=0x37FF) => {
                let moved = c.write(&mut m, a, v);
                self.irq = c.irq();
                moved
            }
            (Chip::Gsu(c), 0x3000..=0x34FF) => {
                c.put(a, v);
                self.irq = c.irq;
                false
            }
            (Chip::Sdd1(c), 0x4800..=0x480F) => {
                c.write(a, v);
                true
            }
            (Chip::Spc7110(c), 0x4800..=0x483F) => c.write(&m, a, v),
            _ => false,
        };
        if moved {
            self.banks();
        }
    }
    pub fn dma_register(&mut self, r: u32, v: u8) {
        if let Chip::Sdd1(c) = &mut self.chip {
            c.dma_register(r, v);
        }
    }
}
