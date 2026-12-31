//! Cartouches Game Boy. Adapté d'ares (`ares/gb/cartridge`, `mia/medium/game-boy.cpp`).

use emu_core::eeprom::{CLK, CS, DI, Eeprom};
use emu_core::persist;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy, PartialEq, Debug)]
enum Board { Linear, Mbc1, Mbc1m, Mbc2, Mbc3, Mbc30, Mbc5, Mbc7, Mmm01, HuC1, HuC3, Sachen, Rocket, Tree }

const DOTS_PER_SECOND: u32 = 4_194_304;

#[derive(Default)]
struct Rtc {
    /// secondes, minutes, heures, jour (bas), drapeaux (jour haut, arrêt, retenue)
    now: [u8; 5],
    latched: [u8; 5],
    latch: u8,
    dots: u32,
}
persist!(Rtc { now, latched, latch, dots });

impl Rtc {
    fn tick_second(&mut self) {
        // Une valeur hors bornes écrite par le jeu continue jusqu'à la limite du registre.
        let wrap = |v: &mut u8, limit: u8, mask: u8| {
            *v = (*v + 1) & mask;
            if *v == limit {
                *v = 0;
                return true;
            }
            false
        };
        if wrap(&mut self.now[0], 60, 63) && wrap(&mut self.now[1], 60, 63) && wrap(&mut self.now[2], 24, 31) {
            self.add_days(1);
        }
    }
    fn add_days(&mut self, n: u64) {
        let day = (self.now[3] as u64 | (self.now[4] as u64 & 1) << 8) + n;
        self.now[3] = day as u8;
        self.now[4] = self.now[4] & 0xFE | (day >> 8 & 1) as u8;
        if day > 511 {
            self.now[4] |= 0x80;
        }
    }
    fn advance(&mut self, seconds: u64) {
        if self.now[4] & 0x40 != 0 {
            return;
        }
        self.add_days(seconds / 86400);
        for _ in 0..seconds % 86400 {
            self.tick_second();
        }
    }
}

pub struct Cart {
    pub rom: Vec<u8>,
    pub ram: Vec<u8>,
    board: Board,
    pub battery: bool,
    has_rtc: bool,
    rumble: bool,
    /// Moteur alimenté, et alimenté au moins une fois depuis la dernière question.
    motor: [bool; 2],
    /// 0x80 : compatible couleur, 0xC0 : couleur obligatoire.
    pub cgb_flag: u8,
    pub dirty: bool,
    mode: bool,
    rom_bank: usize,
    rom_base: usize,
    ram_bank: usize,
    ram_enable: bool,
    rtc: Rtc,
    eeprom: Eeprom,
    /// Deuxième verrou du MBC7.
    unlocked: bool,
    /// Inclinaison retenue par le jeu, puis valeur courante du capteur.
    accel: [u16; 2],
    pub tilt: [f32; 2],
}
persist!(Cart { ram, mode, rom_bank, rom_base, ram_bank, ram_enable, rtc, eeprom, unlocked, accel });

/// Valeur du capteur du MBC7 à plat, et écart produit par la gravité terrestre.
const LEVEL: f32 = 33232.0;
const GRAVITY: f32 = 112.0;

/// Les cartouches de Sachen croisent quatre fils d'adresse dans la page 01xx, où se trouve l'en-tête.
fn crossed(a: u16) -> u16 {
    if a >> 8 == 1 { a & 0xFFAC | (a & 0x40) >> 6 | (a & 0x10) >> 3 | (a & 2) << 3 | (a & 1) << 6 } else { a }
}

impl Cart {
    pub fn new(mut rom: Vec<u8>) -> Result<Self, String> {
        if rom.len() < 0x4000 {
            return Err("fichier trop petit pour un jeu Game Boy".into());
        }
        // Le MMM01 place son en-tête dans les 32 derniers Ko.
        let tail = rom.len().saturating_sub(0x8000);
        let logo = [0xCE, 0xED, 0x66, 0x66, 0xCC, 0x0D];
        let mmm01 = rom.len() >= 0x8000
            && rom[tail + 0x104..].starts_with(&logo)
            && (0x0B..=0x0D).contains(&rom[tail + 0x147]);
        let h = if mmm01 { tail } else { 0 };
        let (mut kind, mut cgb_flag, size) = (rom[h + 0x147], rom[h + 0x143] & 0xC0, rom[h + 0x149]);
        let sachen = [0x104, 0x105, 0x106, 0x107].map(|a| rom[crossed(a) as usize]) == [0x7C, 0xE7, 0xC0, 0x00];
        if sachen {
            (kind, cgb_flag) = (0, rom[crossed(0x143) as usize] & 0xC0);
        }

        use Board::*;
        // (puce, mémoire, pile, horloge, vibration)
        let (mut board, has_ram, battery, has_rtc, rumble) = match kind {
            // Trop gros pour se passer de puce : Wisdom Tree a la sienne, les autres ont oublié de le dire.
            0x00 if !sachen && rom.len() > 0x8000 => {
                let named = |w: &[u8]| rom.windows(w.len()).any(|p| p == w);
                (if named(b"WISDOM") && named(b"TREE") { Tree } else { Mbc3 }, false, false, false, false)
            }
            0x00 => (Linear, false, false, false, false),
            0x01 => (Mbc1, false, false, false, false),
            0x02 => (Mbc1, true, false, false, false),
            0x03 => (Mbc1, true, true, false, false),
            0x05 | 0x06 => (Mbc2, true, kind == 6, false, false),
            0x08 | 0x09 => (Linear, true, kind == 9, false, false),
            0x0B..=0x0D => (Mmm01, kind > 0x0B, kind == 0x0D, false, false),
            0x0F => (Mbc3, false, true, true, false),
            0x10 => (Mbc3, true, true, true, false),
            0x11..=0x13 => (Mbc3, kind > 0x11, kind == 0x13, false, false),
            0x19..=0x1B => (Mbc5, kind > 0x19, kind == 0x1B, false, false),
            0x1C..=0x1E => (Mbc5, kind > 0x1C, kind == 0x1E, false, true),
            0xFE => (HuC3, true, true, false, false),
            0xFF => (HuC1, true, true, false, false),
            // Jeux non officiels : la première compte sur 5 bits, la seconde ajoute un choix de jeu.
            0xEA => (Mbc5, false, false, false, false),
            0x97 | 0x99 => (Rocket, false, false, false, false),
            0x20 => return Err("puce de cartouche MBC6 pas encore prise en charge".into()),
            0x22 => (Mbc7, true, true, false, true),
            0xFC => return Err("Game Boy Camera pas encore prise en charge".into()),
            0xFD => return Err("puce de cartouche TAMA5 pas encore prise en charge".into()),
            k => return Err(format!("type de cartouche inconnu : {k:#04x}")),
        };
        let mut ram = match size {
            1 => 0x800, 2 => 0x2000, 3 => 0x8000, 4 => 0x20000, 5 => 0x10000, _ => 0,
        };
        if !has_ram {
            ram = 0;
        }
        if sachen {
            board = Sachen;
        }
        if board == Mbc2 {
            ram = 512;
        }
        if board == Mbc7 {
            ram = 256;
        }
        if board == Mbc3 && (rom.len() > 0x200000 || ram > 0x8000) {
            board = Mbc30;
        }
        // Compilations MBC1 : un second logo se trouve au début du deuxième jeu.
        if board == Mbc1 && rom.len() == 0x100000 && rom[0x40104..].starts_with(&logo) {
            board = Mbc1m;
        }
        rom.resize(rom.len().next_power_of_two(), 0xFF);
        Ok(Self {
            rom, ram: vec![0xFF; ram], board, battery, has_rtc, rumble, motor: [false; 2], cgb_flag, dirty: false,
            mode: false, rom_bank: 1, rom_base: 0, ram_bank: 0, ram_enable: false, rtc: Rtc::default(),
            eeprom: Eeprom::new(8), unlocked: false, accel: [0x8000; 2], tilt: [0.0; 2],
        })
    }

    pub fn reset(&mut self) {
        (self.mode, self.rom_bank, self.rom_base, self.ram_bank, self.ram_enable) = (false, 1, 0, 0, false);
        (self.eeprom, self.unlocked, self.accel) = (Eeprom::new(8), false, [0x8000; 2]);
    }

    pub fn title(&self) -> String {
        self.rom[0x134..0x143].iter().take_while(|c| c.is_ascii_graphic() || **c == b' ').map(|c| *c as char).collect()
    }

    fn rom_at(&self, bank: usize, a: u16) -> u8 {
        self.rom[(bank << 14 | a as usize & 0x3FFF) & (self.rom.len() - 1)]
    }

    pub fn take_shake(&mut self) -> bool {
        let on = self.motor[0];
        std::mem::replace(&mut self.motor[1], on)
    }

    fn ram_index(&self, a: u16) -> Option<usize> {
        if self.ram.is_empty() {
            return None;
        }
        let bank = match self.board {
            Board::Linear | Board::Mbc1m => 0,
            Board::Mbc1 if !self.mode => 0,
            Board::Mbc5 if self.rumble => self.ram_bank & 7,
            _ => self.ram_bank,
        };
        Some((bank << 13 | a as usize & 0x1FFF) & (self.ram.len() - 1))
    }

    fn ram_open(&self) -> bool {
        self.ram_enable || matches!(self.board, Board::Linear | Board::Mbc1m)
    }

    pub fn read(&self, a: u16) -> u8 {
        use Board::*;
        let a = if self.board == Sachen { crossed(a) } else { a };
        match a {
            0..=0x3FFF => match self.board {
                Sachen => self.rom_at(self.rom_base & self.ram_bank, a),
                Rocket | Tree => self.rom_at(self.rom_base, a),
                Mbc1 if self.mode => self.rom_at(self.ram_bank << 5, a),
                Mbc1m if self.mode => self.rom_at(self.rom_bank & 0x30, a),
                Mmm01 if !self.mode => self.rom_at(usize::MAX >> 15 & !1, a),
                Mmm01 => self.rom_at(self.rom_base, a),
                _ => self.rom_at(0, a),
            },
            0x4000..=0x7FFF => match self.board {
                Linear => self.rom_at(1, a),
                Sachen => self.rom_at(self.rom_base & self.ram_bank | self.rom_bank & !self.ram_bank, a),
                Rocket | Tree => self.rom_at(self.rom_base + self.rom_bank, a),
                Mbc1 => self.rom_at(self.ram_bank << 5 | self.rom_bank, a),
                Mmm01 if !self.mode => self.rom_at(usize::MAX >> 15, a),
                Mmm01 => self.rom_at(self.rom_base + self.rom_bank, a),
                _ => self.rom_at(self.rom_bank, a),
            },
            0xA000..=0xBFFF => {
                // Le HuC1 laisse toujours lire sa mémoire ; le HuC3 fermé répond 1.
                if !self.ram_open() && self.board != HuC1 {
                    return if self.board == HuC3 { 1 } else { 0xFF };
                }
                match self.board {
                    Mbc7 => self.mbc7_read(a),
                    Mbc2 => 0xF0 | self.ram[a as usize & 0x1FF],
                    Mbc3 if self.ram_bank > 3 => self.rtc_read(),
                    Mbc30 if self.ram_bank > 7 => self.rtc_read(),
                    _ => self.ram_index(a).map_or(0xFF, |i| self.ram[i]),
                }
            }
            _ => 0xFF,
        }
    }

    fn mbc7_read(&self, a: u16) -> u8 {
        if !self.unlocked || a >= 0xB000 {
            return 0xFF;
        }
        let [x, y] = self.accel;
        match a >> 4 & 15 {
            2 => x as u8,
            3 => (x >> 8) as u8,
            4 => y as u8,
            5 => (y >> 8) as u8,
            6 => 0,
            8 => {
                let l = self.eeprom.lines();
                (l & CS) << 5 | (l & CLK) << 5 | (l & DI) << 1 | 0x3C | self.eeprom.data_out() as u8
            }
            _ => 0xFF,
        }
    }

    fn mbc7_write(&mut self, a: u16, v: u8) {
        if !self.unlocked || a >= 0xB000 {
            return;
        }
        match (a >> 4 & 15, v) {
            (0, 0x55) => self.accel = [0x8000; 2],
            // Le jeu doit effacer la mesure avant d'en prendre une nouvelle.
            (1, 0xAA) if self.accel == [0x8000; 2] => {
                self.accel = self.tilt.map(|t| (LEVEL - t * GRAVITY) as u16);
            }
            (8, _) => {
                let on = |bit: u8, line: u8| if v & bit != 0 { line } else { 0 };
                self.dirty |= self.eeprom.write(on(0x80, CS) | on(0x40, CLK) | on(2, DI), &mut self.ram);
            }
            _ => {}
        }
    }

    fn rtc_read(&self) -> u8 {
        match self.ram_bank {
            8..=12 if self.has_rtc => self.rtc.latched[self.ram_bank - 8],
            _ => 0xFF,
        }
    }

    pub fn write(&mut self, a: u16, v: u8) {
        use Board::*;
        let b = v as usize;
        if a >= 0xA000 {
            if !self.ram_open() {
                return;
            }
            if self.board == Mbc7 {
                return self.mbc7_write(a, v);
            }
            let limit = if self.board == Mbc30 { 7 } else { 3 };
            if matches!(self.board, Mbc3 | Mbc30) && self.ram_bank > limit {
                if let (8..=12, true) = (self.ram_bank, self.has_rtc) {
                    let r = self.ram_bank - 8;
                    self.rtc.now[r] = v & [0x3F, 0x3F, 0x1F, 0xFF, 0xC1][r];
                    if r == 0 {
                        self.rtc.dots = 0;
                    }
                    self.dirty = true;
                }
            } else if self.board == Mbc2 {
                self.ram[a as usize & 0x1FF] = v & 15;
                self.dirty = true;
            } else if let Some(i) = self.ram_index(a) {
                self.ram[i] = v;
                self.dirty = true;
            }
            return;
        }
        let region = a >> 13;
        match (self.board, region) {
            (Linear, _) => {}
            // Le numéro de la page de 32 Kio est l'adresse où l'on écrit.
            (Tree, _) => if a < 0x4000 { (self.rom_base, self.rom_bank) = ((a as usize & 0xFF) * 2, 1) },
            // Le bloc et son masque (rangé dans `ram_bank`) ne s'ouvrent que depuis les banques hautes.
            (Sachen, 1) => self.rom_bank = b.max(1),
            (Sachen, 0) if self.rom_bank & 0x30 == 0x30 => self.rom_base = b,
            (Sachen, 2) if self.rom_bank & 0x30 == 0x30 => self.ram_bank = b,
            (Sachen, _) => {}
            (Rocket, _) => match a {
                0x3F00 => self.rom_bank = b.max(1),
                0x3FC0 => self.rom_base = (b & 3) << 4,
                _ => {}
            },
            (Mbc2, 0 | 1) => {
                if a & 0x100 == 0 {
                    self.ram_enable = v & 15 == 10;
                } else {
                    self.rom_bank = (b & 15).max(1);
                }
            }
            (Mmm01, 0) if !self.mode => self.mode = true,
            (Mmm01, 1) if !self.mode => self.rom_base = b & 0x3F,
            (Mmm01, _) if !self.mode => {}
            (Mbc7, 0) => {
                self.ram_enable = v & 15 == 10;
                self.unlocked &= self.ram_enable;
            }
            (Mbc7, 1) => self.rom_bank = b & 0x7F,
            (Mbc7, 2) => self.unlocked = self.ram_enable && v == 0x40,
            (Mbc7, _) => {}
            (_, 0) => self.ram_enable = v & 15 == 10,
            (Mbc1, 1) => self.rom_bank = (b & 31).max(1),
            (Mbc1, 2) => self.ram_bank = b & 3,
            (Mbc1m, 1) => self.rom_bank = self.rom_bank & 0x30 | if b & 31 == 0 { 1 } else { b & 15 },
            (Mbc1m, 2) => self.rom_bank = self.rom_bank & 15 | (b & 3) << 4,
            (Mbc1 | Mbc1m, 3) => self.mode = v & 1 != 0,
            (Mbc3, 1) => self.rom_bank = (b & 0x7F).max(1),
            (Mbc30, 1) => self.rom_bank = b.max(1),
            (Mbc3 | Mbc30, 2) => self.ram_bank = b & 15,
            (Mbc3 | Mbc30, 3) => {
                if self.rtc.latch == 0 && v == 1 {
                    self.rtc.latched = self.rtc.now;
                }
                self.rtc.latch = v;
            }
            (Mbc5, 1) if a < 0x3000 => self.rom_bank = self.rom_bank & 0x100 | b,
            (Mbc5, 1) => self.rom_bank = self.rom_bank & 0xFF | (b & 1) << 8,
            (Mbc5, 2) => {
                self.ram_bank = b & 15;
                if self.rumble {
                    self.motor[0] = b & 8 != 0;
                    self.motor[1] |= self.motor[0];
                }
            }
            (HuC1, 1) => self.rom_bank = b.max(1),
            (HuC1 | HuC3 | Mmm01, 2) => self.ram_bank = b & 15,
            (HuC3 | Mmm01, 1) => self.rom_bank = b,
            _ => {}
        }
    }

    pub fn tick(&mut self, dots: u32) {
        if self.has_rtc && self.rtc.now[4] & 0x40 == 0 {
            self.rtc.dots += dots;
            if self.rtc.dots >= DOTS_PER_SECOND {
                self.rtc.dots -= DOTS_PER_SECOND;
                self.rtc.tick_second();
            }
        }
    }

    /// Mémoire, suivie de l'horloge dans le format répandu (48 octets, comme VBA et BGB).
    pub fn save(&self) -> Option<Vec<u8>> {
        if !self.battery || (self.ram.is_empty() && !self.has_rtc) {
            return None;
        }
        let mut out = self.ram.clone();
        if self.has_rtc {
            for r in self.rtc.now.iter().chain(&self.rtc.latched) {
                out.extend((*r as u32).to_le_bytes());
            }
            out.extend(unix_time().to_le_bytes());
        }
        Some(out)
    }

    pub fn load(&mut self, data: &[u8]) {
        let n = self.ram.len().min(data.len());
        self.ram[..n].copy_from_slice(&data[..n]);
        let Some(t) = data.get(self.ram.len()..) else { return };
        if self.has_rtc && t.len() >= 44 {
            for i in 0..5 {
                self.rtc.now[i] = t[i * 4];
                self.rtc.latched[i] = t[20 + i * 4];
            }
            let mut stamp = [0; 8];
            let n = (t.len() - 40).min(8);
            stamp[..n].copy_from_slice(&t[40..40 + n]);
            self.rtc.advance(unix_time().saturating_sub(u64::from_le_bytes(stamp)));
        }
    }
}

fn unix_time() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rtc_rolls_over_and_catches_up() {
        let mut r = Rtc { now: [59, 59, 23, 255, 1], ..Default::default() };
        r.tick_second();
        assert_eq!(r.now, [0, 0, 0, 0, 0x80]);
        r.advance(86400 + 3661);
        assert_eq!(r.now, [1, 1, 1, 1, 0x80]);
    }

    /// Banques de 16 Kio numérotées par leur premier octet.
    #[test]
    fn unofficial_boards_select_banks() {
        let mut rom: Vec<u8> = (0..32).flat_map(|b| vec![b; 0x4000]).collect();
        rom[0x147] = 0x99;
        let mut c = Cart::new(rom.clone()).unwrap();
        c.write(0x3F00, 5);
        c.write(0x3FC0, 1);
        assert_eq!((c.read(0), c.read(0x4000)), (16, 21));
        rom[0x147] = 0;
        rom[0x200..0x20B].copy_from_slice(b"WISDOM TREE");
        let mut c = Cart::new(rom.clone()).unwrap();
        c.write(0x0003, 0);
        assert_eq!((c.read(0), c.read(0x4000)), (6, 7));
        // Sachen : le bloc ne se choisit que depuis une banque haute.
        for (i, v) in [0x7C, 0xE7, 0xC0, 0x00].into_iter().enumerate() { rom[crossed(0x104 + i as u16) as usize] = v }
        let mut c = Cart::new(rom).unwrap();
        assert_eq!([0x104, 0x105, 0x106, 0x107].map(|a| c.read(a)), [0x7C, 0xE7, 0xC0, 0x00]);
        c.write(0x0000, 8);
        assert_eq!(c.read(0), 0);
        c.write(0x2000, 0x33);
        c.write(0x0000, 8);
        c.write(0x4000, 0x18);
        c.write(0x2000, 3);
        assert_eq!((c.read(0), c.read(0x4000)), (8, 11));
    }

    /// Les échanges que fait un jeu à capteur : déverrouiller, mesurer, sauvegarder.
    #[test]
    fn mbc7_measures_tilt_and_saves() {
        let mut rom = vec![0; 0x8000];
        rom[0x147] = 0x22;
        let mut c = Cart::new(rom).unwrap();
        c.write(0x0000, 0x0A);
        assert_eq!(c.read(0xA020), 0xFF, "encore verrouillé");
        c.write(0x4000, 0x40);
        c.tilt = [1.0, -0.5];
        c.write(0xA000, 0x55);
        c.write(0xA010, 0xAA);
        let word = |c: &Cart, a: u16| c.read(a) as u16 | (c.read(a + 0x10) as u16) << 8;
        assert_eq!((word(&c, 0xA020), word(&c, 0xA040)), (0x81D0 - 112, 0x81D0 + 56));
        let send = |c: &mut Cart, bits: &str| {
            let mut out = 0u32;
            for b in bits.bytes() {
                let d = 0x80 | (b - b'0') << 1;
                c.write(0xA080, d);
                c.write(0xA080, d | 0x40);
                out = out << 1 | c.read(0xA080) as u32 & 1;
            }
            out
        };
        // Autoriser l'écriture, écrire 0xBEEF à l'adresse 5, relire.
        send(&mut c, "10011000000");
        c.write(0xA080, 0);
        send(&mut c, &format!("10100000101{:016b}", 0xBEEFu16));
        c.write(0xA080, 0);
        assert_eq!(c.save().unwrap()[10..12], [0xEF, 0xBE]);
        send(&mut c, "11000000101");
        assert_eq!(send(&mut c, &"0".repeat(16)), 0xBEEF);
    }
}
