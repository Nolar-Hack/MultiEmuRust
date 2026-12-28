//! Cartouches et leurs circuits de sélection de banques.

use emu_core::eeprom::{CLK, CS, Eeprom};
use emu_core::persist;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Mapper { Sega, Codemasters, Korea, Zemina, Janggun, Eeprom }

pub struct Cart {
    pub rom: Vec<u8>,
    pub ram: Vec<u8>,
    pub mapper: Mapper,
    /// Banques de 16 Ko (Sega, Codemasters, Korea) ou de 8 Ko (les autres).
    bank: [u8; 6],
    control: u8,
    upper: u8,
    eeprom: Eeprom,
    pub ram_used: bool,
    pub dirty: bool,
}
persist!(Cart { ram, bank, control, upper, eeprom, ram_used });

fn crc32(data: &[u8]) -> u32 {
    !data.iter().fold(!0u32, |c, b| (0..8).fold(c ^ *b as u32, |c, _| c >> 1 ^ (c & 1) * 0xEDB8_8320))
}

/// Jeux Game Gear à EEPROM : rien dans leur contenu ne la signale.
const EEPROM_GAMES: [u32; 6] = [0x056C_AE74, 0x2DA8_E943, 0x36EB_CD6D, 0x3D8D_0DD6, 0xBB38_CFD7, 0x578A_8A38];

fn detect(rom: &[u8], gg: bool) -> Mapper {
    if gg && EEPROM_GAMES.contains(&crc32(rom)) {
        return Mapper::Eeprom;
    }
    // L'en-tête Codemasters contient une somme et son complément.
    let w = |a: usize| rom.get(a..a + 2).map_or(0, |b| u16::from_le_bytes([b[0], b[1]]));
    if w(0x7FE6) != 0 && w(0x7FE6).wrapping_add(w(0x7FE8)) == 0 {
        return Mapper::Codemasters;
    }
    if gg || rom.len() <= 0xC000 {
        return Mapper::Sega;
    }
    // Les cartouches coréennes n'ont pas d'en-tête : on compte les adresses où
    // le code écrit ses banques, par l'instruction LD (nn),A.
    let mut n = [0u32; 4];
    for c in rom[..0x8000].windows(3).filter(|c| c[0] == 0x32) {
        match u16::from_le_bytes([c[1], c[2]]) {
            0xFFFD..=0xFFFF => n[0] += 1,
            0xA000 => n[1] += 1,
            0..=3 => n[2] += 1,
            0x4000 | 0x6000 | 0x8000 => n[3] += 1,
            _ => {}
        }
    }
    let [sega, korea, zemina, janggun] = n;
    if zemina > sega + 1 {
        Mapper::Zemina
    } else if janggun > sega + 1 && korea > 0 {
        Mapper::Janggun
    } else if korea > sega + 1 {
        Mapper::Korea
    } else {
        Mapper::Sega
    }
}

impl Cart {
    pub fn new(mut rom: Vec<u8>, mapper: Option<Mapper>, gg: bool) -> Result<Self, String> {
        // Ancien en-tête de copieur.
        if rom.len() % 0x4000 == 512 {
            rom.drain(..512);
        }
        if rom.len() < 0x400 || rom.len() > 4 << 20 {
            return Err("taille de jeu invalide".into());
        }
        let mapper = mapper.unwrap_or_else(|| detect(&rom, gg));
        rom.resize(rom.len().next_power_of_two(), 0xFF);
        let mut c = Self { rom, ram: if mapper == Mapper::Eeprom { vec![0xFF; 128] } else { vec![0; 0x8000] }, mapper, bank: [0; 6], control: 0, upper: 0, eeprom: Eeprom::new(6), ram_used: false, dirty: false };
        c.reset();
        Ok(c)
    }

    pub fn reset(&mut self) {
        (self.control, self.upper) = (0, 0);
        self.bank = match self.mapper {
            Mapper::Sega | Mapper::Eeprom => [0, 1, 2, 0, 0, 0],
            Mapper::Codemasters => [0, 1, 0, 0, 0, 0],
            Mapper::Korea => [0, 1, 0, 0, 0, 0],
            Mapper::Zemina | Mapper::Janggun => [0, 1, 2, 3, 4, 5],
        };
        if self.mapper == Mapper::Zemina {
            self.bank = [0, 1, 0, 1, 2, 3];
        }
    }

    /// Octet 0x7FFF : région et taille, après la marque « TMR SEGA ».
    pub fn region(&self) -> Option<u8> {
        [0x7FF0, 0x3FF0, 0x1FF0].into_iter()
            .find(|a| self.rom.get(*a..a + 8) == Some(b"TMR SEGA"))
            .map(|a| self.rom[a + 15] >> 4)
    }

    /// Emplacement de la mémoire de sauvegarde vue à cette adresse.
    fn ram_at(&self, a: u16) -> Option<usize> {
        let (a, c) = (a as usize, self.control);
        match self.mapper {
            Mapper::Sega => match a >> 14 {
                2 if c & 8 != 0 => Some((c as usize >> 2 & 1) << 14 | a & 0x3FFF),
                3 if c & 16 != 0 => Some(a & 0x3FFF),
                _ => None,
            },
            Mapper::Codemasters => (a >> 13 == 5 && self.bank[1] & 0x80 != 0).then_some(a & 0x1FFF),
            _ => None,
        }
    }

    fn eeprom_at(&self, a: u16) -> bool {
        self.mapper == Mapper::Eeprom && self.control & 8 != 0 && a == 0x8000
    }

    pub fn read(&self, a: u16) -> Option<u8> {
        if let Some(i) = self.ram_at(a) {
            return Some(self.ram[i]);
        }
        let i = a as usize;
        if self.eeprom_at(a) {
            // L'horloge se lit toujours à 1 : c'est ainsi que les jeux reconnaissent la puce.
            return Some(self.eeprom.lines() & CS | CLK | self.eeprom.data_out() as u8);
        }
        if i >= 0xC000 {
            return None;
        }
        let at = match self.mapper {
            Mapper::Sega | Mapper::Eeprom if i < 0x400 => i,
            Mapper::Sega | Mapper::Eeprom => (self.upper as usize) << 17 | (self.bank[i >> 14] as usize) << 14 | i & 0x3FFF,
            Mapper::Codemasters | Mapper::Korea => (self.bank[i >> 14] as usize) << 14 | i & 0x3FFF,
            Mapper::Zemina | Mapper::Janggun => (self.bank[i >> 13] as usize) << 13 | i & 0x1FFF,
        };
        Some(self.rom[at & (self.rom.len() - 1)])
    }

    pub fn write(&mut self, a: u16, v: u8) {
        if self.eeprom_at(a) {
            self.ram_used = true;
            self.dirty |= self.eeprom.write(v, &mut self.ram);
            return;
        }
        if matches!(self.mapper, Mapper::Sega | Mapper::Eeprom) && a >= 0xFFFC {
            if a == 0xFFFC {
                self.control = v;
            } else {
                self.upper = [0, 3, 2, 1][(self.control & 3) as usize];
                self.bank[(a - 0xFFFD) as usize] = v;
            }
        }
        if let Some(i) = self.ram_at(a) {
            self.dirty |= self.ram[i] != v;
            self.ram_used = true;
            self.ram[i] = v;
            return;
        }
        match (self.mapper, a) {
            (Mapper::Codemasters, 0..0xC000) => self.bank[(a >> 14) as usize] = v,
            (Mapper::Korea, 0xA000..0xC000) => self.bank[2] = v,
            (Mapper::Zemina, 0..4) => self.bank[[4, 5, 2, 3][a as usize]] = v,
            (Mapper::Janggun, 0x4000 | 0x6000 | 0x8000 | 0xA000) => self.bank[(a >> 13) as usize] = v,
            (Mapper::Janggun, 0xFFFE | 0xFFFF) => {
                let i = if a == 0xFFFE { 2 } else { 4 };
                (self.bank[i], self.bank[i + 1]) = (v << 1, v << 1 | 1);
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Une cartouche de 128 Ko dont le code écrit plusieurs fois à ces adresses.
    fn rom(targets: &[u16]) -> Vec<u8> {
        let mut r = vec![0; 0x20000];
        for (i, a) in targets.iter().cycle().take(12).enumerate() {
            r[0x100 + i * 3..][..3].copy_from_slice(&[0x32, *a as u8, (a >> 8) as u8]);
        }
        r
    }

    #[test]
    fn mappers_are_recognised_by_their_writes() {
        for (targets, want) in [
            (&[0xFFFE, 0xFFFF][..], Mapper::Sega),
            (&[0xA000], Mapper::Korea),
            (&[0, 1, 2, 3], Mapper::Zemina),
            (&[0x4000, 0x6000, 0x8000, 0xA000], Mapper::Janggun),
        ] {
            assert_eq!(detect(&rom(targets), false), want);
            assert_eq!(detect(&rom(targets), true), Mapper::Sega);
        }
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    }
}
