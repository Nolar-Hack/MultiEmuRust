//! Cartouches : banques, mémoire de sauvegarde et leurs exceptions.
//!
//! Adapté en Rust d'ares et de sa base de cartouches (voir `THIRD-PARTY.md`).

use emu_core::i2c::I2c;
use crate::svp::Svp;
use emu_core::state::{Persist, StateIo};

#[derive(Clone, Copy, PartialEq, Debug)]
enum Save {
    None,
    /// Une puce de 8 bits sur les octets impairs ou pairs.
    Odd(usize),
    Even(usize),
    Word(usize),
    /// Mémoire série, et les bits du bus où sont lus, écrits et cadencés ses fils.
    Serial(usize, [u8; 3]),
}

/// Jeux dont l'en-tête ne dit pas la vérité, par début d'empreinte SHA-256.
const KNOWN: &[(u64, Save)] = &[
    (0x997c_bd68_2bc7_c063, Save::Odd(8192)), // Buck Rogers: Countdown to Doomsday (USA, Europe)
    (0xb6b1_f966_6adc_ccbe, Save::Odd(8192)), // FIFA Soccer 95 (Korea)
    (0xbba8_186e_38d0_d093, Save::Odd(32768)), // Hardball III (USA)
    (0x27bd_bb05_279c_5262, Save::Odd(16384)), // Madden NFL '98 (USA)
    (0xd86b_6d73_81ef_67ec, Save::Odd(32768)), // Might and Magic: Gates to Another World (USA, Europe)
    (0xac08_551e_cd4c_0372, Save::Odd(32768)), // Might and Magic III: Isles of Terra (USA) (Proto)
    (0xe67d_9983_7dc8_861d, Save::Odd(8192)), // NBA Live 95 (Korea)
    (0x9de3_8bd9_5d7a_e891, Save::Odd(8192)), // NBA Live '98 (USA)
    (0xdce2_8c85_8bb3_68d8, Save::Odd(8192)), // NHL '96 (USA, Europe)
    (0xed68_ec25_c676_f7b9, Save::Odd(32768)), // NHL '98 (USA)
    (0x2670_6ead_54c4_50a9, Save::Odd(32768)), // Psy-O-Blade (Japan)
    (0x3074_9097_0968_07ab, Save::Odd(8192)), // Super Hydlide (Japan)
    (0x637b_400f_e798_3036, Save::Odd(2048)), // Barkley Shut Up and Jam 2 (USA)
    (0x3b94_a16d_93f8_d665, Save::Odd(2048)), // Barkley Shut Up and Jam 2 (USA) (Beta)
    (0x7d99_fe9d_d35d_c5c9, Save::Odd(2048)), // Unnecessary Roughness '95
    (0xb90e_9d7e_cd74_980c, Save::Serial(128, [7, 7, 6])), // Bill Walsh College Football (USA, Europe)
    (0xb13f_1e31_bf6b_a739, Save::Serial(128, [0, 0, 1])), // Evander Holyfield's 'Real Deal' Boxing (World)
    (0x81a3_0f88_7132_7928, Save::Serial(128, [0, 0, 1])), // Game Toshokan (Japan) (1.1)
    (0xc2da_ef4b_b84f_6d4e, Save::Serial(128, [0, 0, 1])), // Greatest Heavyweights (Japan)
    (0x2007_029b_0fb2_27fe, Save::Serial(128, [0, 0, 1])), // Greatest Heavyweights (USA)
    (0x1892_0dea_1147_e1cc, Save::Serial(128, [0, 0, 1])), // Greatest Heavyweights (Europe)
    (0x0d47_6b9f_1c72_45d4, Save::Serial(128, [0, 0, 1])), // Honoo no Toukyuuji: Dodge Danpei (Japan)
    (0x8958_d7d3_82aa_99d9, Save::Serial(128, [7, 7, 6])), // John Madden Football '93 (USA, Europe)
    (0xcfb4_5fad_6dad_a893, Save::Serial(128, [7, 7, 6])), // John Madden Football '93: Championship Edition (USA)
    (0x98f3_6274_e4d7_3fee, Save::Serial(128, [0, 0, 1])), // Mega Man: The Wily Wars (Europe)
    (0x524e_7e61_c609_6e92, Save::Serial(128, [7, 7, 6])), // NHLPA Hockey '93 (USA, Europe) (1.0)
    (0x69a0_5a0f_73bc_6b3f, Save::Serial(128, [7, 7, 6])), // NHLPA Hockey '93 (USA, Europe) (1.1)
    (0x212c_70be_20c8_a29f, Save::Serial(128, [0, 0, 1])), // Ninja Burai Densetsu (Japan)
    (0x3630_3fc4_47c4_33eb, Save::Serial(128, [7, 7, 6])), // Rings of Power (USA, Europe)
    (0x390d_cd13_bbde_5e5a, Save::Serial(128, [0, 0, 1])), // Rockman: Mega World (Japan) (1.1)
    (0x553e_b977_41c5_2e2c, Save::Serial(128, [0, 0, 1])), // Sports Talk Baseball (USA)
    (0x8d90_5c86_3b73_a152, Save::Serial(128, [0, 0, 1])), // Wonder Boy in Monster World (USA, Europe)
    (0x6b2a_c36f_624f_914a, Save::Serial(128, [0, 0, 1])), // Wonder Boy in Monster World (USA, Europe)
    (0xd758_864e_fa18_da7a, Save::Serial(128, [0, 0, 1])), // Wonder Boy V - Monster World III (Japan)
    (0x5aa7_e5cc_b193_1c68, Save::Serial(256, [1, 0, 1])), // NBA Jam (Japan)
    (0x9ee7_7c14_4505_a109, Save::Serial(256, [1, 0, 1])), // NBA Jam (USA, Europe) (1.0)
    (0xd90d_4ca8_d00b_4dad, Save::Serial(256, [1, 0, 1])), // NBA Jam (USA, Europe) (1.1)
    (0xa241_74cd_be18_8efa, Save::Serial(256, [0, 0, 8])), // NFL Quarterback Club (World)
    (0x8bdd_2fa6_8e70_f727, Save::Serial(512, [0, 0, 8])), // Blockbuster World Video Game Championship II (USA)
    (0x5b73_5b44_3102_f771, Save::Serial(512, [0, 0, 8])), // NBA Jam: Tournament Edition (World)
    (0xd522_23c4_5d0c_29a0, Save::Serial(1024, [7, 0, 1])), // Brian Lara Cricket (Europe) (1.0)
    (0x1b28_d7f1_a8eb_4c43, Save::Serial(1024, [7, 0, 1])), // Brian Lara Cricket (Europe) (1.1)
    (0x43e6_8f99_620b_b3dd, Save::Serial(1024, [7, 0, 1])), // Micro Machines: Military (Europe)
    (0xec3b_97ad_f166_b2e4, Save::Serial(2048, [7, 0, 1])), // Micro Machines: Turbo Tournament '96 (Europe) (1.0)
    (0x77ff_023a_a9f8_8aeb, Save::Serial(2048, [7, 0, 1])), // Micro Machines: Turbo Tournament '96 (Europe) (1.1)
    (0x57fa_3662_f589_929d, Save::Serial(2048, [7, 0, 1])), // Micro Machines 2: Turbo Tournament (Europe) (1.0)
    (0x9209_2414_72f0_e78f, Save::Serial(2048, [7, 0, 1])), // Micro Machines 2: Turbo Tournament (Europe) (1.1)
    (0x162e_daaa_f77a_3ccd, Save::Serial(2048, [0, 0, 8])), // NFL Quarterback Club '96 (USA, Europe)
    (0x2de0_62b5_9934_a4dc, Save::Serial(8192, [7, 0, 1])), // Brian Lara Cricket '96 (Europe) (1.0)
    (0x1d36_e581_171c_29ca, Save::Serial(8192, [7, 0, 1])), // Brian Lara Cricket '96 (Europe) (1.1)
    (0x52cc_1c3e_7abe_d5bb, Save::Serial(8192, [0, 0, 8])), // College Slam (USA)
    (0x8aa5_b0aa_8f55_0a42, Save::Serial(8192, [0, 0, 8])), // Frank Thomas' Big Hurt Baseball (USA, Europe)
];
/// QuackShot, dont la mémoire est câblée d'une façon unique.
const QUACKSHOT: u64 = 0x44C9_6F10_6B96_6D55;

pub struct Cart {
    pub rom: Vec<u8>,
    pub ram: Vec<u8>,
    pub dirty: bool,
    save: Save,
    base: u32,
    banks: [u8; 8],
    ram_on: bool,
    ram_writable: bool,
    serial: I2c,
    serial_on: bool,
    pub svp: Option<Box<Svp>>,
}
impl Persist for Cart {
    fn persist(&mut self, s: &mut StateIo) {
        self.ram.persist(s);
        self.banks.persist(s);
        self.ram_on.persist(s);
        self.ram_writable.persist(s);
        self.serial.persist(s);
        self.serial_on.persist(s);
        if let Some(p) = &mut self.svp {
            p.persist(s);
        }
    }
}

impl Cart {
    pub fn new(mut rom: Vec<u8>) -> Result<Self, String> {
        // Copie d'époque : blocs de 16 Kio entrelacés après 512 octets.
        if rom.len() % 0x4000 == 0x200 && rom.get(8..10) == Some(&[0xAA, 0xBB]) {
            rom = rom[0x200..].chunks_exact(0x4000).flat_map(|b| (0..0x4000).map(|i| b[i / 2 + if i % 2 == 0 { 0x2000 } else { 0 }])).collect();
        }
        if rom.len() < 0x200 {
            return Err("ce fichier est trop petit pour un jeu Mega Drive".into());
        }
        if rom.len() % 2 != 0 {
            rom.push(0xFF);
        }
        let hash = u64::from_be_bytes(sha256(&rom)[..8].try_into().unwrap());
        // Sonic 3 posé sur Sonic & Knuckles : la sauvegarde est celle du premier.
        let head = if rom.len() == 0x40_0000 && rom[0x180..].starts_with(b"GM MK-1563 -00") { 0x20_0000 } else { 0 };
        let (mut save, mut base) = (Save::None, 0x20_0000);
        let h = &rom[head + 0x1B0..head + 0x1BC];
        if h.starts_with(b"RA") {
            let at = |i: usize| u32::from_be_bytes([h[i], h[i + 1], h[i + 2], h[i + 3]]);
            let (from, to) = (at(4), at(8));
            let len = to.wrapping_sub(from) as usize;
            if from < 0x40_0000 && len < 0x10_0000 {
                base = from & !1;
                save = match (from & 1, to & 1) {
                    (0, 0) => Save::Even((len + 2) / 2),
                    (1, 1) => Save::Odd((len + 2) / 2),
                    (0, 1) => Save::Word(len + 1),
                    _ => Save::None,
                };
            }
        }
        if let Some((_, s)) = KNOWN.iter().find(|k| k.0 == hash) {
            (save, base) = (*s, 0x20_0000);
        }
        if hash == QUACKSHOT {
            rom = (0..8).flat_map(|i| &rom[if i < 4 { 0 } else { 0x4_0000 }..][..0x4_0000]).copied().collect();
        }
        let size = match save {
            Save::None => 0,
            Save::Odd(n) | Save::Even(n) | Save::Word(n) | Save::Serial(n, _) => n.max(2).next_power_of_two(),
        };
        let svp = (rom[0x150..].starts_with(b"Virtua Racing") && rom[0x1C8..].starts_with(b"SV")).then(|| Box::new(Svp::new()));
        let mut c = Self {
            svp,
            rom, ram: vec![0xFF; size], dirty: false, save, base, banks: [0; 8], ram_on: false, ram_writable: true,
            serial: I2c::new(size), serial_on: true,
        };
        c.reset();
        Ok(c)
    }

    pub fn reset(&mut self) {
        // Une banque au-delà du jeu ne répond pas.
        self.banks = std::array::from_fn(|i| if self.rom.len() > i << 19 { i as u8 } else { 0x7F });
        self.svp = self.svp.take().map(|_| Box::new(Svp::new()));
        (self.ram_on, self.ram_writable) = (false, true);
        self.serial = I2c::new(self.ram.len());
        // Sur les cartouches Acclaim de 32 Mbit, un interrupteur choisit entre jeu et mémoire.
        self.serial_on = !matches!(self.save, Save::Serial(_, [_, _, 8]));
    }

    pub fn has_save(&self) -> bool {
        self.save != Save::None
    }
    pub fn region(&self) -> &[u8] {
        let head = if self.rom.len() == 0x40_0000 && self.rom[0x180..].starts_with(b"GM MK-1563 -00") { 0x20_0000 } else { 0 };
        self.rom.get(head + 0x1F0..head + 0x200).unwrap_or(&[])
    }
    /// Jeux d'Electronic Arts vérifiés avec la 4 Way Play : l'en-tête n'en dit rien.
    pub fn four_way(&self) -> bool {
        [&b"T-50936 "[..], b"T-50656 ", b"T-50916 ", b"T-50926 ", b"T-106253"].contains(&&self.rom[0x183..0x18B])
    }
    pub fn devices(&self) -> &[u8] {
        // Certains jeux n'ont pas d'en-tête : du code s'y trouve.
        let list = &self.rom[0x190..0x1A0];
        if list.is_ascii() && !list.iter().any(u8::is_ascii_control) { list } else { &[] }
    }

    /// Octet de la mémoire de sauvegarde visé par une adresse, sur le bus 8 bits.
    fn place(&self, a: u32) -> Option<usize> {
        let span = match self.save { Save::None => 0, Save::Serial(..) => 1, _ => self.ram.len() * 2 };
        let at = a.wrapping_sub(self.base) as usize;
        (at < span).then_some(at)
    }

    pub fn read(&self, a: u32, open: u16) -> u16 {
        let word = |o: usize| self.rom.get(o..o + 2).map_or(open, |w| u16::from_be_bytes([w[0], w[1]]));
        if a >= 0x40_0000 {
            return word(a as usize);
        }
        if let Some(s) = self.svp.as_ref().filter(|_| a >= 0x30_0000) {
            return s.read(a);
        }
        let bank = self.banks[a as usize >> 19];
        if let Some(i) = self.place(a) {
            let on = self.ram_on || bank > 0x3F;
            match self.save {
                Save::Word(_) if on => {
                    let i = i & (self.ram.len() - 1);
                    return u16::from_be_bytes([self.ram[i], self.ram[i + 1]]);
                }
                Save::Odd(_) | Save::Even(_) if on => return self.ram[i / 2] as u16 * 0x101,
                Save::Serial(_, [bit, ..]) if self.serial_on || bank > 0x3F => {
                    return open & !(1 << bit) | (self.serial.read() as u16) << bit;
                }
                _ => {}
            }
        }
        if bank > 0x3F { open } else { word((bank as usize) << 19 | a as usize & 0x7_FFFF) }
    }

    pub fn write(&mut self, upper: bool, lower: bool, a: u32, v: u16) {
        if let Some(s) = self.svp.as_mut().filter(|_| (0x30_0000..0x40_0000).contains(&a)) {
            return s.write(upper, lower, a, v);
        }
        let Some(i) = self.place(a) else { return };
        match self.save {
            Save::Serial(_, [_, _, 8]) if upper && lower => self.serial_on = v & 1 == 0,
            Save::Serial(_, [_, data, clock]) => {
                let line = |bit: u8| (if bit >= 8 { upper } else { lower }).then_some(v >> bit & 1 != 0);
                self.dirty |= self.serial.write(line(clock), line(data), &mut self.ram);
            }
            _ if !self.ram_writable => {}
            Save::Word(_) => {
                let i = i & (self.ram.len() - 1);
                let b = v.to_be_bytes();
                for (on, at, b) in [(upper, i, b[0]), (lower, i + 1, b[1])] {
                    if on && self.ram[at] != b {
                        (self.ram[at], self.dirty) = (b, true);
                    }
                }
            }
            Save::Odd(_) if lower => self.byte(i / 2, v as u8),
            Save::Even(_) if upper => self.byte(i / 2, v as u8),
            _ => {}
        }
    }
    fn byte(&mut self, i: usize, v: u8) {
        self.dirty |= self.ram[i] != v;
        self.ram[i] = v;
    }

    /// Registres de la cartouche, en A130F0.
    pub fn control(&mut self, a: u32, v: u16) {
        match a {
            0xA1_30F0 => (self.ram_on, self.ram_writable) = (v & 1 != 0, v & 2 == 0),
            0xA1_30F2..=0xA1_30FE => self.banks[(a as usize >> 1 & 7).max(1)] = v as u8 & 0x3F,
            _ => {}
        }
    }
}

fn sha256(data: &[u8]) -> [u8; 32] {
    // Racines des premiers nombres premiers : les constantes se calculent.
    let primes = || (2u64..).filter(|n| (2..*n).take_while(|d| d * d <= *n).all(|d| n % d != 0));
    let root = |p: u64, cube: bool| {
        // Partie fractionnaire sur 32 bits, exacte par recherche entière.
        let (mut lo, mut hi) = (0u128, 1u128 << 36);
        while hi - lo > 1 {
            let m = (lo + hi) / 2;
            let ok = if cube { m * m * m <= (p as u128) << 96 } else { m * m <= (p as u128) << 64 };
            if ok { lo = m } else { hi = m }
        }
        lo as u32
    };
    let k: Vec<u32> = primes().take(64).map(|p| root(p, true)).collect();
    let mut h: Vec<u32> = primes().take(8).map(|p| root(p, false)).collect();
    let mut tail = data[data.len() / 64 * 64..].to_vec();
    tail.push(0x80);
    while tail.len() % 64 != 56 {
        tail.push(0);
    }
    tail.extend((data.len() as u64 * 8).to_be_bytes());
    for block in data.chunks_exact(64).chain(tail.chunks_exact(64)) {
        let mut w = [0u32; 64];
        for (w, b) in w.iter_mut().zip(block.chunks_exact(4)) {
            *w = u32::from_be_bytes([b[0], b[1], b[2], b[3]]);
        }
        for i in 16..64 {
            let (a, b) = (w[i - 15], w[i - 2]);
            let s0 = a.rotate_right(7) ^ a.rotate_right(18) ^ a >> 3;
            let s1 = b.rotate_right(17) ^ b.rotate_right(19) ^ b >> 10;
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let mut s: [u32; 8] = h[..].try_into().unwrap();
        for i in 0..64 {
            let [a, b, c, d, e, f, g, x] = s;
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let t1 = x.wrapping_add(s1).wrapping_add(e & f ^ !e & g).wrapping_add(k[i]).wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let t2 = s0.wrapping_add(a & b ^ a & c ^ b & c);
            s = [t1.wrapping_add(t2), a, b, c, d.wrapping_add(t1), e, f, g];
        }
        h.iter_mut().zip(s).for_each(|(h, s)| *h = h.wrapping_add(s));
    }
    let mut out = [0; 32];
    out.chunks_exact_mut(4).zip(h).for_each(|(o, h)| o.copy_from_slice(&h.to_be_bytes()));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_of_abc() {
        assert_eq!(sha256(b"abc")[..8], [0xBA, 0x78, 0x16, 0xBF, 0x8F, 0x01, 0xCF, 0xEA]);
    }

    #[test]
    fn header_save_ram_and_banks() {
        let mut rom = vec![0; 0x30_0000];
        rom[0x1B0..0x1BC].copy_from_slice(&[b'R', b'A', 0xF8, 0x20, 0, 0x20, 0, 1, 0, 0x20, 0x3F, 0xFF]);
        rom[0x20_0000] = 7;
        rom[0x28_0000] = 9;
        let mut c = Cart::new(rom).unwrap();
        assert_eq!(c.ram.len(), 0x2000);
        // Le jeu couvre cette zone tant que la mémoire n'est pas demandée.
        assert_eq!(c.read(0x20_0000, 0), 0x700);
        c.control(0xA1_30F0, 1);
        c.write(false, true, 0x20_0002, 0x5A5A);
        assert_eq!((c.read(0x20_0002, 0), c.ram[1], c.dirty), (0x5A5A, 0x5A, true));
        c.control(0xA1_30F2, 5);
        assert_eq!(c.read(0x8_0000, 0), 0x900);
    }
}
