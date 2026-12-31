//! Ce que la cartouche garde quand on éteint : trois sortes de mémoires, selon le jeu.

use emu_core::persist;

/// Pour chaque jeu (trois lettres de son numéro) : sa mémoire (E petite, F moyenne, S ou T à pile,
/// L flash), puis `r` s'il fait vibrer et `c` s'il se sert de la carte mémoire. D'après ares.
const GAMES: &str = "\
CDZTr CFZSr CLBEr CP2L CPSS CZLSr N22-rc N2M-rc N2P-rc N2V-rc N32-rc N3DFr N3P-rc N4W-rc N64-rc N7I-c N8I-c N8M-rc N8W-c N9B-rc N9C-rc N9F-c N9H-rc N9M-rc NA2Src NABErc \
NAC-rc NADE NAFLc NAGEc NAH-rc NAI-c NALSr NAM-rc NAR-rc NAS-rc NAY-c NB2-rc NB3-rc NB4-rc NB5Sr NB6Ec NB7Fr NB8-rc NB9-c NBA-rc NBCEc NBDEr NBE-rc NBF-rc NBHEr NBI-rc \
NBJ-c NBKEr NBL-rc NBMEc NBNEc NBO-c NBP-rc NBQ-rc NBR-rc NBS-rc NBU-c NBVErc NBW-rc NBX-rc NBY-rc NBZ-rc NCB-r NCCLr NCD-rc NCE-rc NCGErc NCHEr NCKLr NCL-rc NCO-rc NCREc \
NCS-rc NCTEr NCUEc NCVL NCWFr NCXE NCZFr ND2Fr ND6Fr NDALc NDC-rc NDE-rc NDF-r NDH-c NDM-c NDN-rc NDOFr NDPL NDQ-c NDQEc NDRE NDS-c NDT-rc NDUEr NDW-rc NDYErc \
NDZ-rc NEAE NEG-rc NEPFr NEREr NET-c NEVFr NF2Er NF9-c NFB-rc NFD-rc NFF-rc NFGErc NFHEr NFL-rc NFO-rc NFQ-rc NFR-rc NFS-c NFUFr NFWEr NFXEr NFYErc NFZSr NG2-rc NG5-rc \
NG6Sr NGA-rc NGB-rc NGCFrc NGD-rc NGEEr NGLErc NGM-rc NGN-c NGPSc NGR-rc NGS-c NGTFrc NGUEr NGVE NGX-rc NH5-c NH9-rc NHAEc NHC-rc NHFE NHG-c NHK-rc NHL-rc NHM-rc NHN-c \
NHO-rc NHPE NHS-c NHT-rc NHV-rc NHW-rc NHX-c NHYSrc NIBSr NICEr NIJEr NIMF NIREr NIS-rc NIV-rc NJ2-c NJ3-c NJ5Sc NJA-rc NJE-c NJFLr NJGSr NJKEr NJL-c NJME NJP-c \
NJQ-r NK2Er NKAErc NKE-r NKGSrc NKIEc NKJLr NKK-rc NKM-c NKR-c NKTEc NL2-rc NLBEr NLC-rc NLG-rc NLLEr NLREr NM3-r NM4-rc NM6Lr NM8Fr NM9-c NMA-c NMB-rc NMD-rc NMFSr \
NMGErc NMIEr NMJ-c NMLEr NMM-c NMOE NMQLr NMRErc NMSEc NMT-r NMUErc NMVFr NMWEr NMXFrc NMY-rc NMZE NN2-rc NN6E NNAEr NNBFrc NNC-rc NNL-rc NNM-c NNR-c NNS-rc NO7-rc \
NOBS NOF-rc NOH-r NOM-c NOSErc NOW-c NP2Erc NP3L NP4Sc NP6Sc NP9-rc NPASc NPB-rc NPC-c NPDFrc NPESc NPFL NPGEr NPK-c NPL-c NPMSc NPNL NPOL NPPFc NPR-rc NPSSrc \
NPTEr NPU-c NPWE NPX-rc NPYEr NPZ-rc NQ2-rc NQ8-rc NQ9-rc NQB-rc NQC-rc NQK-rc NR2-rc NR3-rc NR6-rc NR7F NRAErc NRCEr NRD-rc NRESr NRG-r NRHLr NRISc NRK-c NRO-rc NRP-rc \
NRR-rc NRSEr NRT-c NRU-rc NRV-rc NRW-rc NRZFr NS2-c NS3Ec NS4Sc NS6Er NSAEr NSB-rc NSCE NSD-rc NSF-rc NSG-c NSH-c NSISc NSK-rc NSL-rc NSNErc NSO-c NSP-rc NSQLr NSSEr \
NST-c NSUEr NSVEr NSWE NSX-rc NSY-c NSZ-rc NT2-rc NT3-rc NT3Sc NT4-rc NT6E NT9L NTA-rc NTBEr NTCEr NTD-rc NTESr NTF-rc NTH-rc NTI-rc NTJEr NTK-rc NTME NTNE NTO-c \
NTPE NTQ-rc NTRErc NTS-c NTT-c NTU-c NTWEc NTXEr NUBFc NUMSr NUTSrc NV2-rc NV3-rc NV8-rc NVBSr NVC-c NVG-rc NVLEr NVPSrc NVR-c NVYEr NW2Sr NW3-rc NW4Lrc NW8-c NWB-rc \
NWCEr NWD-rc NWF-r NWG-c NWI-rc NWK-rc NWLSr NWM-rc NWN-rc NWO-rc NWP-rc NWQErc NWS-c NWUE NWV-rc NWW-rc NWXSrc NWZ-rc NX2-c NX3-rc NXC-rc NXF-rc NXG-c NXOEr NY2-c NYKEr \
NYP-rc NYSFr NYW-c NYWS NZLSr NZO-rc NZSLr";

/// `code` : les trois lettres, le pays, puis le numéro de la version.
pub fn traits(code: &[u8]) -> &'static str {
    let (japan, version) = (code[3] == b'J', code[4]);
    let code = std::str::from_utf8(&code[..3]).unwrap_or("???");
    // Ces jeux ne sauvegardent pas de la même façon dans chaque pays ou chaque version.
    match code {
        "N3H" => return if japan { "Sr" } else { "-rc" },
        "ND3" | "ND4" => return if japan { "Fr" } else { "-c" },
        "NSM" => return if japan && version == 3 { "Er" } else { "E" },
        "NWR" => return if japan && version == 2 { "Erc" } else { "Ec" },
        "NK4" => return if japan && version < 2 { "Sr" } else { "Fr" },
        "NDK" => return if japan { "E" } else { "-" },
        "NWT" => return if japan { "E" } else { "-c" },
        _ => {}
    }
    GAMES.split_whitespace().find_map(|g| g.strip_prefix(code)).unwrap_or("-r")
}

#[derive(Default)]
pub struct Save {
    pub eeprom: Vec<u8>,
    pub sram: Vec<u8>,
    pub flash: bool,
    /// Les cartes mémoire des quatre manettes.
    pub card: Vec<u8>,
    pub busy: bool,
    pub dirty: bool,
}
persist!(Save { eeprom, sram, flash, card, busy });

impl Save {
    pub fn new(traits: &str) -> Self {
        let mut s = Self { card: (0..4).flat_map(|_| blank_card()).collect(), ..Default::default() };
        match traits.as_bytes()[0] {
            b'E' => s.eeprom = vec![0xFF; 512],
            b'F' => s.eeprom = vec![0xFF; 2048],
            b'S' => s.sram = vec![0xFF; 0x8000],
            b'T' => s.sram = vec![0xFF; 0x18000],
            b'L' => { s.sram = vec![0xFF; 0x20000]; s.flash = true }
            _ => {}
        }
        s
    }
    pub fn pack(&self) -> Vec<u8> { [&self.eeprom[..], &self.sram, &self.card].concat() }
    pub fn unpack(&mut self, d: &[u8]) {
        // Une sauvegarde d'avant, où il n'y avait que les cartes mémoire.
        if d.len() == self.card.len() && d[0] == 0x81 { self.card.copy_from_slice(d); return }
        if self.foreign(d) { return }
        let mut at = 0;
        for part in [&mut self.eeprom, &mut self.sram, &mut self.card] {
            let n = part.len();
            if let Some(v) = d.get(at..at + n) { part.copy_from_slice(v) }
            at += n;
        }
    }

    /// Celle d'un autre émulateur : un fichier par sorte de mémoire (.eep, .sra, .fla), ou tout
    /// à la suite (.srm de RetroArch) : 2 Ko, quatre cartes, 32 Ko, 128 Ko.
    fn foreign(&mut self, d: &[u8]) -> bool {
        // Ces programmes rangent les octets quatre par quatre à l'envers.
        fn turned(to: &mut [u8], d: &[u8]) { for (t, d) in to.as_chunks_mut::<4>().0.iter_mut().zip(d.as_chunks::<4>().0) { *t = [d[3], d[2], d[1], d[0]] } }
        let own = self.eeprom.len() + self.sram.len() + self.card.len();
        match d.len() {
            n if n == own => return false,
            0x4_8800 => {
                let n = self.eeprom.len();
                self.eeprom.copy_from_slice(&d[..n]);
                self.card.copy_from_slice(&d[0x800..0x2_0800]);
                turned(&mut self.sram, &d[if self.flash { 0x2_8800 } else { 0x2_0800 }..]);
            }
            0x200 | 0x800 if !self.eeprom.is_empty() => { let n = self.eeprom.len().min(d.len()); self.eeprom[..n].copy_from_slice(&d[..n]) }
            0x8000 | 0x1_8000 if !self.sram.is_empty() && !self.flash => turned(&mut self.sram, d),
            n if self.flash && n <= 0x2_0000 && n % 4 == 0 => turned(&mut self.sram, d),
            _ => return false,
        }
        true
    }

    /// Les morceaux de 32 Ko sont espacés de 256 Ko dans les adresses.
    fn at(&self, a: u32) -> Option<usize> {
        let i = ((a >> 18 & 3) * 0x8000 + (a & 0x7FFF)) as usize;
        (i < self.sram.len()).then_some(i)
    }
    pub fn byte(&self, a: u32) -> u8 { self.at(a).map_or(0, |i| self.sram[i]) }
    pub fn put(&mut self, a: u32, v: u8) { if let Some(i) = self.at(a) { self.sram[i] = v; self.dirty = true } }
    pub fn word(&self, a: u32) -> u32 { if self.sram.is_empty() { return (a & 0xFFFF) * 0x10001 } (0..4).fold(0, |v, k| v << 8 | self.byte((a & !3) + k) as u32) }
    pub fn store(&mut self, a: u32, v: u32, mask: u32) { for k in 0..4 { let s = (3 - k) * 8; if mask >> s & 255 != 0 { self.put((a & !3) + k, (v >> s) as u8) } } }
}

/// Une carte mémoire neuve, déjà préparée comme le font les jeux.
fn blank_card() -> Vec<u8> {
    let mut m = vec![0u8; 0x8000];
    let mut id = [0u8; 32];
    id[0] = 0xFF; id[1] = 0xFF; id[2] = 0xFF; id[3] = 0xFF;
    id[4..12].copy_from_slice(&[0x05, 0x1A, 0x5F, 0x13, 0, 0, 0, 0]);
    for k in 12..24 { id[k] = 0xFF }
    (id[24], id[25], id[26], id[27]) = (0, 1, 1, 0);
    let sum = (0..14).fold(0u16, |s, k| s.wrapping_add(u16::from_be_bytes([id[k * 2], id[k * 2 + 1]])));
    id[28..30].copy_from_slice(&sum.to_be_bytes());
    id[30..32].copy_from_slice(&0xFFF2u16.wrapping_sub(sum).to_be_bytes());
    for at in [0x20, 0x60, 0x80, 0xC0] { m[at..at + 32].copy_from_slice(&id) }
    // Table des pages : 123 libres, et sa somme de contrôle.
    for page in [0x100, 0x200] {
        for k in 5..128 { m[page + k * 2 + 1] = 3 }
        m[page + 1] = (10..256).fold(0u8, |s, k| s.wrapping_add(m[page + k]));
    }
    m
}

/// La grande mémoire de certaines cartouches : elle s'efface par blocs et s'écrit par pages.
/// `mode` : lecture simple, état, identité, ou page en préparation.
pub struct Flash { mode: u8, pub page: [u8; 128], erase: u32, state: u32 }
persist!(Flash { mode, page, erase, state });
impl Default for Flash {
    fn default() -> Self { Self { mode: 0, page: [0xFF; 128], erase: 0, state: 0 } }
}

const ID: u64 = 0x1111_8001_00C2_001D;

impl Flash {
    pub fn finish(&mut self) {}
    pub fn word(&self, s: &Save, a: u32) -> u32 {
        match self.mode { 1 => self.state << 16 | self.state, 2 => (ID >> (32 - (a & 4) * 8)) as u32, _ => (0..4).fold(0, |v, k| v << 8 | self.byte(s, a & !3, k) as u32) }
    }
    pub fn byte(&self, s: &Save, a: u32, i: u32) -> u8 {
        match self.mode {
            1 => (self.state >> (8 - (i & 1) * 8)) as u8,
            2 => (ID >> (56 - (i & 7) * 8)) as u8,
            _ => s.sram.get((a + i) as usize & 0x1_FFFF).copied().unwrap_or(0xFF),
        }
    }
    /// Rend le temps que prend l'ordre, s'il en prend.
    pub fn command(&mut self, s: &mut Save, a: u32, v: u32) -> u64 {
        if a & 0x1_0000 == 0 { return 0 }
        match v >> 24 {
            0x3C => self.erase = 0x1000,
            0x4B => self.erase = 0x2000 | v & 0x3FF,
            0x78 => {
                match self.erase >> 12 { 1 => s.sram.fill(0xFF), 2 => { let at = ((self.erase & 0x3FF) >> 7 << 14) as usize; s.sram[at..at + 0x4000].fill(0xFF) } _ => {} }
                (self.erase, self.mode, self.state, s.dirty) = (0, 1, 8, true);
            }
            0xA5 => {
                let at = ((v & 0x3FF) << 7) as usize;
                for k in 0..128 { s.sram[at + k] &= self.page[k] }
                self.page = [0xFF; 128];
                (self.mode, self.state, s.dirty) = (1, 4, true);
            }
            0xB4 => self.mode = 3,
            0xD2 => { self.mode = 1; self.state |= 0x80 }
            0xE1 => { self.mode = 2; self.state |= 1 }
            0xF0 => self.mode = 0,
            _ => {}
        }
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_card_passes_its_own_checks() {
        let m = blank_card();
        for at in [0x20, 0x60, 0x80, 0xC0] {
            let w = |k: usize| u16::from_be_bytes([m[at + k * 2], m[at + k * 2 + 1]]);
            let sum = (0..14).fold(0u16, |s, k| s.wrapping_add(w(k)));
            assert_eq!((w(14), w(15)), (sum, 0xFFF2 - sum));
        }
        let free = (5..128).filter(|k| m[0x100 + k * 2..][..2] == [0, 3]).count();
        assert_eq!((free, m[0x101], &m[0x100..0x200] == &m[0x200..0x300]), (123, 0x71, true));
    }

    #[test]
    fn games_know_how_to_save() {
        for (code, want) in [(b"NSME\0", "E"), (b"NSMP\0", "E"), (b"NK4P\0", "Fr"), (b"NK4J\0", "Sr"), (b"ND3P\0", "-c"), (b"NWRE\0", "Ec"), (b"CZLE\0", "Sr"), (b"NMQP\0", "Lr"), (b"NXXE\0", "-r")] {
            assert_eq!(traits(code), want, "{}", String::from_utf8_lossy(code));
        }
    }

    #[test]
    fn what_is_packed_comes_back() {
        for kind in ["-", "E", "F", "S", "T", "L"] {
            let mut a = Save::new(kind);
            a.eeprom.iter_mut().chain(&mut a.sram).chain(&mut a.card).enumerate().for_each(|(i, b)| *b = (i * 7) as u8);
            let mut b = Save::new(kind);
            b.unpack(&a.pack());
            assert!(a.eeprom == b.eeprom && a.sram == b.sram && a.card == b.card, "{kind}");
        }
    }

    #[test]
    fn saves_from_other_programs() {
        let mut all = vec![0u8; 0x4_8800];
        (all[0], all[0x800], all[0x2_0803], all[0x2_8803]) = (1, 2, 3, 4);
        let take = |kind: &str, d: &[u8]| { let mut s = Save::new(kind); s.unpack(d); (s.eeprom.first().copied(), s.sram.first().copied(), s.card[0]) };
        assert_eq!((take("E", &all), take("S", &all), take("L", &all)), ((Some(1), None, 2), (None, Some(3), 2), (None, Some(4), 2)));
        assert_eq!((take("F", &all[..512]).0, take("S", &all[0x2_0800..0x2_8800]).1, take("L", &all[0x2_8800..]).1), (Some(1), Some(3), Some(4)));
    }

    #[test]
    fn flash_erases_then_writes() {
        let (mut s, mut f) = (Save::new("L"), Flash::default());
        s.sram.fill(0);
        for v in [0x4B00_0080, 0x7800_0000] { f.command(&mut s, 0x1_0000, v); }
        assert_eq!((s.sram[0x3FFF], s.sram[0x4000], s.sram[0x7FFF], s.sram[0x8000]), (0, 0xFF, 0xFF, 0));
        f.page = [0x5A; 128];
        f.command(&mut s, 0x1_0000, 0xA500_0081);
        assert_eq!((s.sram[0x407F], s.sram[0x4080], s.sram[0x40FF], s.sram[0x4100]), (0xFF, 0x5A, 0x5A, 0xFF));
        f.command(&mut s, 0x1_0000, 0xF000_0000);
        assert_eq!(f.word(&s, 0x4080), 0x5A5A_5A5A);
    }
}
