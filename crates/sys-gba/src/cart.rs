//! Cartouches : mémoires de sauvegarde, horloge et capteurs.

use emu_core::{Persist, StateIo, clock, persist};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Save { None, Sram, Eeprom, Flash }

#[derive(Default)]
struct Eeprom {
    /// Nombre de bits d'une adresse, zéro tant qu'on l'ignore.
    bits: u32,
    mode: u8,
    offset: u32,
    address: u32,
    count: u32,
}
persist!(Eeprom { bits, mode, offset, address, count });

#[derive(Default)]
struct Flash {
    id: u16,
    unlock: [bool; 2],
    id_mode: bool,
    erase: bool,
    choose: bool,
    write: bool,
    bank: u32,
}
persist!(Flash { id, unlock, id_mode, erase, choose, write, bank });

/// S-3511A, l'horloge de Pokémon et de Boktai.
#[derive(Default)]
struct Rtc {
    cs: bool,
    sio: bool,
    sck: bool,
    input: u8,
    output: u8,
    shift: u8,
    index: u8,
    read: bool,
    reg: u8,
    ready: bool,
    status: u8,
    alarm: [u8; 2],
    /// Réglage de l'heure fait dans le jeu, en secondes d'écart avec la vraie.
    offset: i64,
    set: [u8; 7],
}
persist!(Rtc { cs, sio, sck, input, output, shift, index, read, reg, ready, status, alarm, offset, set });

fn bcd(v: i64) -> u8 {
    (v / 10 * 16 + v % 10) as u8
}
fn unbcd(v: u8) -> i64 {
    (v >> 4) as i64 * 10 + (v & 15) as i64
}

impl Rtc {
    fn time(&self) -> [u8; 7] {
        let t = clock::local_seconds() + self.offset;
        let (days, s) = (t.div_euclid(86_400), t.rem_euclid(86_400));
        let [y, m, d] = clock::date(days);
        let h = s / 3600;
        let hour = if self.status & 0x40 != 0 { bcd(h) } else { bcd(h % 12) | (h >= 12) as u8 * 0x80 };
        [bcd(y.rem_euclid(100)), bcd(m), bcd(d), (days + 4).rem_euclid(7) as u8, hour, bcd(s / 60 % 60), bcd(s % 60)]
    }
    fn write_time(&mut self) {
        let t = self.set;
        let mut h = unbcd(t[4] & 0x3F);
        if self.status & 0x40 == 0 && t[4] & 0x80 != 0 {
            h += 12;
        }
        let days = clock::days(2000 + unbcd(t[0]), unbcd(t[1]).clamp(1, 12), unbcd(t[2]).clamp(1, 31));
        self.offset = days * 86_400 + h * 3600 + unbcd(t[5] & 0x7F) * 60 + unbcd(t[6] & 0x7F) - clock::local_seconds();
    }
    fn set_cs(&mut self, on: bool) {
        if self.cs && !on {
            (self.input, self.shift, self.index, self.read, self.ready) = (0, 0, 0, false, false);
        }
        self.cs = on;
    }
    fn set_sck(&mut self, on: bool) {
        let before = self.sck || !self.cs;
        self.sck = on;
        if !self.cs {
            return;
        }
        if before && !on {
            if !self.ready && self.shift == 0 {
                self.command();
            }
            if self.ready && self.read && self.shift == 0 {
                self.output = self.next();
            }
            self.sio = self.output >> self.shift & 1 != 0;
        }
        if !before && on {
            self.input = self.input & !(1 << self.shift) | (self.sio as u8) << self.shift;
            self.shift = self.shift + 1 & 7;
            if self.ready && !self.read && self.shift == 0 {
                self.store();
            }
        }
    }
    fn command(&mut self) {
        let c = if self.input >> 4 == 6 { self.input } else { self.input.reverse_bits() };
        if c >> 4 != 6 {
            return;
        }
        (self.read, self.reg, self.ready) = (c & 1 != 0, c >> 1 & 7, true);
        if !self.read && self.reg == 0 {
            self.status = 0;
        }
    }
    fn next(&mut self) -> u8 {
        let i = self.index as usize;
        self.index = self.index.saturating_add(1);
        match self.reg {
            1 => self.status,
            2 => self.time()[i.min(6)],
            3 => self.time()[(i + 4).min(6)],
            _ => 0xFF,
        }
    }
    fn store(&mut self) {
        let i = self.index as usize;
        self.index = self.index.saturating_add(1);
        match self.reg {
            1 => self.status = self.input & 0x6A | self.status & self.input & 0x80,
            2 | 3 => {
                let from = if self.reg == 3 { 4 } else { 0 };
                if i == 0 {
                    self.set = self.time();
                }
                if from + i < 7 {
                    self.set[from + i] = self.input;
                    if from + i == 6 {
                        self.write_time();
                    }
                }
            }
            4 => self.alarm[i.min(1)] = self.input,
            _ => {}
        }
    }
}

#[derive(Default)]
struct Gpio {
    latch: u8,
    direction: u8,
    readable: bool,
    /// Capteur solaire : compteur, échantillon, front.
    light: [u8; 2],
    light_edge: bool,
    gyro: u16,
    gyro_edge: bool,
    gyro_bit: bool,
}
persist!(Gpio { latch, direction, readable, light, light_edge, gyro, gyro_edge, gyro_bit });

pub struct Cart {
    rom: Vec<u8>,
    mirror: bool,
    /// Adresse retenue par la cartouche au début d'une rafale.
    pub page: u16,
    pub burst: bool,
    pub save: Save,
    pub data: Vec<u8>,
    pub dirty: bool,
    eeprom: Eeprom,
    eeprom_at: [u32; 2],
    flash: Flash,
    has_rtc: bool,
    has_solar: bool,
    has_gyro: bool,
    has_tilt: bool,
    gpio: Gpio,
    /// Drill Dozer et WarioWare Twisted ont un moteur ; [en marche, a tourné].
    has_motor: bool,
    motor: [bool; 2],
    rtc: Rtc,
    tilt: [u16; 3],
    /// Inclinaison de -1 à 1, rotation de -1 à 1, lumière de 0 à 10.
    pub lean: [f32; 2],
    pub sun: u8,
}
impl Persist for Cart {
    fn persist(&mut self, s: &mut StateIo) {
        self.page.persist(s);
        self.burst.persist(s);
        self.data.persist(s);
        self.eeprom.persist(s);
        self.flash.persist(s);
        self.gpio.persist(s);
        self.rtc.persist(s);
        self.tilt.persist(s);
    }
}

fn contains(rom: &[u8], what: &[u8]) -> bool {
    // Les bibliothèques de Nintendo sont alignées sur quatre octets.
    rom.chunks_exact(4).enumerate().any(|(i, c)| c == &what[..4] && rom[i * 4..].starts_with(what))
}

impl Cart {
    pub fn new(mut rom: Vec<u8>, kind: &str, rtc: &str) -> Self {
        rom.truncate(32 << 20);
        while rom.len() % 4 != 0 {
            rom.push(0);
        }
        let code: [u8; 4] = rom[0xAC..0xB0].try_into().unwrap_or_default();
        let game = &code[..3];
        // « Classic NES Series » : piège les copies avec une fausse sauvegarde et la répétition de la mémoire.
        let classic = code[0] == b'F' && rom.len() <= 4 << 20;
        let big = contains(&rom, b"FLASH1M_V");
        let (save, size) = match kind {
            "sram" => (Save::Sram, 0x8000),
            "eeprom" => (Save::Eeprom, 0x2000),
            "flash64" => (Save::Flash, 0x1_0000),
            "flash128" => (Save::Flash, 0x2_0000),
            "none" => (Save::None, 0),
            _ if classic || contains(&rom, b"EEPROM_V") => (Save::Eeprom, 0x2000),
            _ if big => (Save::Flash, 0x2_0000),
            _ if contains(&rom, b"FLASH_V") || contains(&rom, b"FLASH512_V") => (Save::Flash, 0x1_0000),
            // Sans indice, une mémoire simple convient aux jeux amateurs.
            _ => (Save::Sram, 0x8000),
        };
        let has_solar = [b"U3I", b"U32", b"U33"].iter().any(|c| *c == game);
        let has_rtc = match rtc {
            "on" => true,
            "off" => false,
            _ => has_solar || contains(&rom, b"SIIRTC_V") || [b"AXV", b"AXP", b"BPE"].iter().any(|c| *c == game),
        };
        let large = rom.len() > 16 << 20;
        Self {
            mirror: classic, page: 0, burst: false, save, data: vec![0xFF; size], dirty: false,
            eeprom: Eeprom::default(), eeprom_at: if large { [0x0FFF_FF00, 0x0DFF_FF00] } else { [0x0F00_0000, 0x0D00_0000] },
            // Sanyo pour la grande, Panasonic pour la petite.
            flash: Flash { id: if size == 0x2_0000 { 0x1362 } else { 0x1B32 }, ..Flash::default() },
            has_rtc, has_solar, has_gyro: game == b"RZW", has_tilt: [b"KYG", b"KHP"].iter().any(|c| *c == game),
            has_motor: [b"V49", b"RZW"].iter().any(|c| *c == game), motor: [false; 2],
            gpio: Gpio::default(), rtc: Rtc { status: 0x40, ..Rtc::default() }, tilt: [0, 0x3A0, 0x3A0], lean: [0.0; 2], sun: 5, rom,
        }
    }
    pub fn rom(&self) -> &[u8] {
        &self.rom
    }

    pub fn save_ram(&self) -> Option<Vec<u8>> {
        match self.save {
            Save::None => None,
            Save::Eeprom if self.eeprom.bits == 6 => Some(self.data[..512].to_vec()),
            _ => Some(self.data.clone()),
        }
    }
    pub fn load_save(&mut self, d: &[u8]) {
        if self.save == Save::Eeprom && !d.is_empty() {
            self.eeprom.bits = if d.len() <= 512 { 6 } else { 14 };
        }
        let n = d.len().min(self.data.len());
        self.data[..n].copy_from_slice(&d[..n]);
    }

    pub fn start(&mut self, a: u32) {
        self.page = (a >> 1) as u16;
        self.burst = true;
    }
    /// Adresse vraiment lue : la cartouche compte toute seule pendant une rafale.
    #[inline(always)]
    fn at(&mut self, a: u32) -> u32 {
        if a & 0x1_FFFE == 0x1_FFFE {
            self.burst = false;
        }
        let v = a & 0x01FE_0000 | (self.page as u32) << 1;
        self.page = self.page.wrapping_add(1);
        v
    }
    #[inline(always)]
    pub fn peek(&self, a: u32) -> u16 {
        let mut i = a as usize & 0x1FF_FFFE;
        if i >= self.rom.len() {
            if !self.mirror {
                return (a >> 1) as u16;
            }
            i &= self.rom.len().next_power_of_two() - 1;
            if i >= self.rom.len() {
                return (a >> 1) as u16;
            }
        }
        u16::from_le_bytes([self.rom[i], self.rom[i + 1]])
    }
    #[inline]
    pub fn read(&mut self, a: u32) -> u16 {
        let at = self.at(a);
        if self.save == Save::Eeprom && a & self.eeprom_at[0] == self.eeprom_at[1] {
            return self.eeprom_read() as u16;
        }
        if a & 0x1FF_FFF0 == 0xC0 && self.gpio.readable && (self.has_rtc || self.has_gyro || self.has_solar) {
            return match a & 14 {
                4 => self.pins() as u16,
                6 => self.gpio.direction as u16,
                8 => 1,
                _ => self.peek(at),
            };
        }
        self.peek(at)
    }
    pub fn write(&mut self, a: u32, v: u16) {
        self.at(a);
        if self.save == Save::Eeprom && a & self.eeprom_at[0] == self.eeprom_at[1] {
            return self.eeprom_write(v & 1 != 0);
        }
        match a & 0x1FF_FFFE {
            0xC4 => self.set_pins(v as u8 & 15),
            0xC6 => self.gpio.direction = v as u8 & 15,
            0xC8 => self.gpio.readable = v & 1 != 0,
            _ => {}
        }
    }

    pub fn take_shake(&mut self) -> bool {
        let on = self.motor[0];
        std::mem::replace(&mut self.motor[1], on)
    }
    fn pins(&self) -> u8 {
        let g = &self.gpio;
        let mut v = g.latch & g.direction;
        if self.has_rtc && g.direction & 2 == 0 {
            v |= ((self.rtc.sio || !self.rtc.read || !self.rtc.cs) as u8) << 1;
        }
        if self.has_solar && g.latch & 4 == 0 && g.direction & 8 == 0 {
            v |= ((g.light[0] >= g.light[1]) as u8) << 3;
        }
        if self.has_gyro && g.direction & 4 == 0 {
            v |= (g.gyro_bit as u8) << 2;
        }
        v
    }
    fn set_pins(&mut self, v: u8) {
        let g = &mut self.gpio;
        g.latch = v;
        self.motor[0] = self.has_motor && v & g.direction & 8 != 0;
        self.motor[1] |= self.motor[0];
        if self.has_rtc {
            if g.direction & 1 != 0 {
                self.rtc.set_sck(v & 1 != 0);
            }
            if g.direction & 4 != 0 {
                self.rtc.set_cs(v & 4 != 0);
            }
            if g.direction & 2 != 0 {
                self.rtc.sio = v & 2 != 0;
            }
        }
        if self.has_solar && v & 4 == 0 {
            const LUX: [u8; 11] = [0, 5, 11, 18, 27, 42, 62, 84, 109, 139, 183];
            if v & 2 != 0 {
                g.light = [0, 0xE9 - LUX[self.sun.min(10) as usize]];
            }
            if v & 1 != 0 && g.light_edge {
                g.light[0] = g.light[0].saturating_add(1);
            }
            g.light_edge = v & 1 == 0;
        }
        if self.has_gyro {
            if v & 1 != 0 {
                g.gyro = (0x6C0 as f32 + self.lean[0] * 700.0) as u16;
            }
            if g.gyro_edge && v & 2 == 0 {
                g.gyro_bit = g.gyro >> 15 != 0;
                g.gyro <<= 1;
            }
            g.gyro_edge = v & 2 != 0;
        }
    }

    /// La longueur du premier transfert trahit la taille de la mémoire.
    pub fn transfer_hint(&mut self, target: u32, length: u32) {
        if self.save == Save::Eeprom && self.eeprom.bits == 0 && target & self.eeprom_at[0] == self.eeprom_at[1] {
            self.eeprom.bits = match length { 9 | 73 => 6, 17 | 81 => 14, _ => 0 };
        }
    }

    fn eeprom_read(&mut self) -> bool {
        let e = &mut self.eeprom;
        if e.bits == 0 && e.mode == 2 {
            // Le dernier bit reçu terminait la commande.
            e.bits = if e.count.saturating_sub(1) == 6 { 6 } else { 14 };
            e.address >>= 1;
            (e.mode, e.offset) = (4, 0);
        }
        let mut v = true;
        if e.mode == 4 {
            if e.offset >= 4 {
                let at = ((e.address & 0x3FF) * 64 + e.offset - 4) as usize;
                v = self.data[at >> 3] & 0x80 >> (at & 7) != 0;
            }
            e.offset += 1;
            if e.offset == 68 {
                e.mode = 0;
            }
        }
        v
    }
    fn eeprom_write(&mut self, bit: bool) {
        let e = &mut self.eeprom;
        match e.mode {
            0 if bit => e.mode = 1,
            1 => (e.mode, e.offset, e.address, e.count) = (if bit { 2 } else { 5 }, 0, 0, 0),
            2 | 5 => {
                e.address = e.address << 1 | bit as u32;
                e.count += 1;
                e.offset += 1;
                if e.offset == e.bits {
                    (e.mode, e.offset) = (e.mode + 1, 0);
                }
            }
            3 => e.mode = 4,
            6 => {
                let at = ((e.address & 0x3FF) * 64 + e.offset) as usize;
                let mask = 0x80 >> (at & 7);
                let old = self.data[at >> 3];
                self.data[at >> 3] = if bit { old | mask } else { old & !mask };
                self.dirty |= self.data[at >> 3] != old;
                e.offset += 1;
                if e.offset == 64 {
                    e.mode = 7;
                }
            }
            7 => e.mode = 0,
            _ => {}
        }
    }

    pub fn read_backup(&self, a: u32) -> u8 {
        if self.has_tilt && a & 0x8000 != 0 {
            let [_, x, y] = self.tilt;
            return match a >> 8 & 15 {
                2 => x as u8,
                3 => (x >> 8) as u8 & 15 | 0x80,
                4 => y as u8,
                5 => (y >> 8) as u8 & 15,
                _ => 0xFF,
            };
        }
        match self.save {
            Save::Sram => self.data[a as usize & 0x7FFF],
            Save::Flash if self.flash.id_mode => match a & 0xFFFF {
                0 => self.flash.id as u8,
                1 => (self.flash.id >> 8) as u8,
                _ => 0,
            },
            Save::Flash => self.data[(self.flash.bank << 16 | a & 0xFFFF) as usize],
            _ => 0xFF,
        }
    }
    pub fn write_backup(&mut self, a: u32, v: u8) {
        if self.has_tilt && a & 0x8000 != 0 {
            match (a >> 8 & 15, v) {
                (0, 0x55) => self.tilt[0] = 1,
                (1, 0xAA) if self.tilt[0] == 1 => {
                    let f = |v: f32| (0x3A0 as f32 - v * 224.0) as u16;
                    self.tilt = [0, f(self.lean[0]), f(self.lean[1])];
                }
                _ => {}
            }
            return;
        }
        match self.save {
            Save::Sram => {
                let p = &mut self.data[a as usize & 0x7FFF];
                self.dirty |= *p != v;
                *p = v;
            }
            Save::Flash => self.flash_write(a & 0xFFFF, v),
            _ => {}
        }
    }
    fn flash_write(&mut self, a: u32, v: u8) {
        let f = &mut self.flash;
        let bank = (f.bank << 16) as usize;
        if std::mem::take(&mut f.choose) {
            if a == 0 {
                f.bank = v as u32 & (self.data.len() > 0x1_0000) as u32;
            }
            return;
        }
        if std::mem::take(&mut f.write) {
            self.data[bank | a as usize] = v;
            self.dirty = true;
            return;
        }
        match (a, v) {
            (0x5555, 0xAA) => return f.unlock[0] = true,
            (0x2AAA, 0x55) => return f.unlock[1] = true,
            _ => {}
        }
        if f.unlock != [true; 2] {
            return;
        }
        f.unlock = [false; 2];
        match (a, v) {
            (0x5555, 0x10) if f.erase => {
                f.erase = false;
                self.data.fill(0xFF);
                self.dirty = true;
            }
            (_, 0x30) if f.erase && a & 0xFFF == 0 => {
                f.erase = false;
                self.data[bank | a as usize..][..0x1000].fill(0xFF);
                self.dirty = true;
            }
            (0x5555, 0x80) => f.erase = true,
            (0x5555, 0x90) => f.id_mode = true,
            (0x5555, 0xA0) => f.write = true,
            (0x5555, 0xB0) => f.choose = true,
            (0x5555, 0xF0) => f.id_mode = false,
            _ => {}
        }
    }
}
