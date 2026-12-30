//! Codes de triche : Game Genie, Action Replay, GameShark, ou `adresse:valeur`.
//! Chaque code devient une ou plusieurs retouches de la mémoire.

/// Une valeur imposée à une adresse, telle que la voit le processeur.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Patch {
    pub addr: u32,
    pub value: u16,
    /// Le code n'agit que si la mémoire contient cette valeur.
    pub compare: Option<u16>,
    /// Deux octets au lieu d'un.
    pub wide: bool,
}

/// Retouches en service, réparties selon la façon de les appliquer.
#[derive(Default, Clone)]
pub struct Cheats {
    /// Remplacées à la lecture : la cartouche.
    reads: Vec<Patch>,
    /// Réécrites à chaque image : la mémoire de travail.
    pub writes: Vec<Patch>,
}

impl Cheats {
    pub fn new(list: &[Patch], is_ram: impl Fn(u32) -> bool) -> Self {
        let (writes, reads) = list.iter().partition(|p| is_ram(p.addr));
        Self { reads, writes }
    }

    /// Octet que le processeur doit lire.
    #[inline(always)]
    pub fn byte(&self, a: u32, v: u8) -> u8 {
        if self.reads.is_empty() { v } else { self.find_byte(a, v) }
    }
    #[cold]
    fn find_byte(&self, a: u32, v: u8) -> u8 {
        self.reads.iter().find(|p| p.addr == a && p.compare.is_none_or(|c| c == v as u16)).map_or(v, |p| p.value as u8)
    }

    /// Mot d'un processeur à bus de 16 bits, `big` si l'octet fort vient d'abord.
    #[inline(always)]
    pub fn word(&self, a: u32, v: u16, big: bool) -> u16 {
        if self.reads.is_empty() { v } else { self.find_word(a, v, big) }
    }
    #[cold]
    fn find_word(&self, a: u32, v: u16, big: bool) -> u16 {
        self.reads.iter().filter(|p| p.addr & !1 == a & !1).fold(v, |v, p| {
            if p.compare.is_some_and(|c| c != v) {
                v
            } else if p.wide {
                p.value
            } else if (p.addr & 1 == 0) == big {
                v & 0xFF | p.value << 8
            } else {
                v & 0xFF00 | p.value & 0xFF
            }
        })
    }
}

fn hex(t: &str) -> Option<u32> {
    if !t.is_empty() && t.bytes().all(|b| b.is_ascii_hexdigit()) { u32::from_str_radix(t, 16).ok() } else { None }
}

fn letters(t: &str, table: &str) -> Option<Vec<u32>> {
    t.chars().map(|c| table.find(c.to_ascii_uppercase()).map(|i| i as u32)).collect()
}

const fn byte(addr: u32, value: u32, compare: Option<u32>) -> Patch {
    Patch { addr, value: value as u16 & 0xFF, compare: match compare { Some(c) => Some(c as u16), None => None }, wide: false }
}
const fn word(addr: u32, value: u32) -> Patch {
    Patch { addr: addr & !1, value: value as u16, compare: None, wide: true }
}

/// Lit un code. Plusieurs codes peuvent se suivre, séparés par `+` ou des espaces.
pub fn parse(system: &str, text: &str) -> Result<Vec<Patch>, String> {
    let parts: Vec<&str> = text.split(|c: char| c == '+' || c == ';' || c == ',' || c == '$' || c.is_whitespace()).filter(|p| !p.is_empty()).collect();
    let mut out = vec![];
    let mut i = 0;
    while i < parts.len() {
        // Codes en deux moitiés de la Game Boy Advance et de la Mega Drive.
        let two = parts.get(i + 1).map(|b| format!("{}{b}", parts[i]));
        if let Some(p) = two.filter(|_| matches!(system, "gba" | "md" | "psx" | "n64")).and_then(|t| one(system, &t)) {
            out.extend(p);
            i += 2;
            continue;
        }
        // Les bases publiques écrivent parfois `ABC+DEF+GHI` ou `ABCD+EFGH` pour un seul code.
        let short = |n: usize, k: usize| parts.get(i..i + k).filter(|p| p.iter().all(|p| p.len() == n)).map(|p| p.join("-"));
        let whole = match system {
            "gb" | "gbc" | "sms" | "gg" => short(3, 3).or_else(|| short(3, 2)),
            "snes" | "sfc" => short(4, 2),
            _ => None,
        };
        if let Some(t) = whole && let Some(p) = one(system, &t) {
            i += t.split('-').count();
            out.extend(p);
            continue;
        }
        out.extend(one(system, parts[i]).ok_or_else(|| format!("Code non reconnu : {}", parts[i]))?);
        i += 1;
    }
    if out.is_empty() { Err("Code vide".into()) } else { Ok(out) }
}

fn one(system: &str, text: &str) -> Option<Vec<Patch>> {
    // `adresse:valeur` ou `adresse?comparaison:valeur`, en hexadécimal.
    if let Some((a, v)) = text.split_once([':', '=']) {
        let (a, c) = match a.split_once('?') {
            Some((a, c)) => (a, Some(hex(c)?)),
            None => (a, None),
        };
        let digits = a.len();
        let a = match (hex(a)?, system) {
            // La mémoire de la Mega Drive s'écrit souvent sans son préfixe.
            (a, "md") if digits <= 4 => a | 0xFF_0000,
            (a, "md") => a & 0xFF_FFFF,
            (a, _) => a,
        };
        let big = system == "md";
        let x = hex(v)?;
        return Some(match v.len() {
            1 | 2 => vec![byte(a, x, c)],
            3 | 4 if matches!(system, "md" | "gba") && a & 1 == 0 => vec![Patch { compare: c.map(|c| c as u16), ..word(a, x) }],
            // Octet fort d'abord, comme il est écrit, sur les autres consoles : petit bout en premier.
            3 | 4 => vec![byte(a, x, None), byte(a + 1, x >> 8, None)],
            5..=8 if big => vec![word(a, x >> 16), word(a + 2, x)],
            5..=8 => (0..4).map(|i| byte(a + i, x >> (8 * i), None)).collect(),
            _ => return None,
        });
    }
    let t: String = text.chars().filter(|c| *c != '-').collect();
    if matches!(system, "psx" | "n64") {
        // GameShark : la sorte, l'adresse, la valeur. Les codes à condition ne sont pas gérés.
        if t.len() != 12 { return None }
        let (kind, a, v) = (hex(t.get(..2)?)?, hex(t.get(2..8)?)?, hex(t.get(8..)?)?);
        return match (system, kind) {
            ("psx", 0x80) | ("n64", 0x81 | 0xA1) => Some(vec![word(a, v)]),
            ("psx", 0x30) | ("n64", 0x80 | 0xA0) => Some(vec![byte(a, v, None)]),
            _ => None,
        };
    }
    if !t.is_ascii() {
        return None;
    }
    let cut = |a: usize, b: usize| t.get(a..b).and_then(hex);
    match (system, t.len()) {
        ("nes" | "fds", 6 | 8) => {
            let n = letters(&t, "APZLGITYEOXUKSVN")?;
            let a = 0x8000 | (n[3] & 7) << 12 | (n[5] & 7) << 8 | (n[4] & 8) << 8 | (n[2] & 7) << 4 | (n[1] & 8) << 4 | n[4] & 7 | n[3] & 8;
            let v = (n[1] & 7) << 4 | (n[0] & 8) << 4 | n[0] & 7;
            Some(vec![if n.len() == 6 {
                byte(a, v | n[5] & 8, None)
            } else {
                byte(a, v | n[7] & 8, Some((n[7] & 7) << 4 | (n[6] & 8) << 4 | n[6] & 7 | n[5] & 8))
            }])
        }
        ("gb" | "gbc" | "sms" | "gg", 6 | 9) => {
            let (v, x) = (cut(0, 2)?, cut(2, 6)?);
            let a = ((x & 15) ^ 15) << 12 | x >> 4;
            let c = if t.len() == 9 {
                let k = (cut(6, 7)? << 4 | cut(8, 9)?) as u8;
                Some((k.rotate_right(2) ^ 0xBA) as u32)
            } else {
                None
            };
            Some(vec![byte(a, v, c)])
        }
        // GameShark : banque, valeur, puis adresse à l'envers.
        ("gb" | "gbc", 8) => {
            let x = cut(0, 8)?;
            let a = (x & 0xFF) << 8 | x >> 8 & 0xFF;
            if !(0xA000..0xE000).contains(&a) && !(0xFF80..0xFFFF).contains(&a) { return None; }
            // 9x : banque x de la mémoire de la Game Boy Color, gardée au-dessus de l'adresse.
            let bank = if x >> 28 == 9 && a >= 0xD000 { x >> 24 & 7 } else { 0 };
            Some(vec![byte(a | bank << 16, x >> 16, None)])
        }
        ("sms" | "gg", 8) => {
            let x = cut(0, 8)?;
            if x >> 24 != 0 { return None; }
            Some(vec![byte(x >> 8 & 0xFFFF, x, None)])
        }
        ("snes" | "sfc", 8) => {
            if text.contains('-') {
                let n = letters(&t, "DF4709156BC8A23E")?;
                let r = n[2..].iter().fold(0, |r, d| r << 4 | d);
                const FROM: [u8; 24] = [13, 12, 11, 10, 5, 4, 3, 2, 23, 22, 21, 20, 1, 0, 15, 14, 19, 18, 17, 16, 9, 8, 7, 6];
                let a = FROM.iter().fold(0, |a, b| a << 1 | r >> b & 1);
                Some(vec![byte(a, n[0] << 4 | n[1], None)])
            } else {
                let x = cut(0, 8)?;
                Some(vec![byte(x >> 8, x, None)])
            }
        }
        ("md", 8) if text.contains('-') || hex(&t).is_none() => {
            let n = letters(&t, "ABCDEFGHJKLMNPRSTVWXYZ0123456789")?;
            let v = n[0] << 3 | n[1] >> 2 | (n[4] & 1) << 12 | (n[5] & 1) << 15 | (n[5] >> 1) << 8 | (n[6] >> 3) << 13;
            let a = (n[1] & 3) << 14 | n[2] << 9 | (n[3] & 15) << 20 | (n[3] >> 4) << 8 | (n[4] >> 1) << 16 | (n[6] & 7) << 5 | n[7];
            Some(vec![word(a, v)])
        }
        ("md", 10) => Some(vec![word(cut(0, 6)?, cut(6, 10)?)]),
        ("gba", 12) => {
            // CodeBreaker : un chiffre dit la taille, le reste est l'adresse.
            let (a, v) = (cut(0, 8)?, cut(8, 12)?);
            let at = a & 0x0FFF_FFFF;
            match a >> 28 {
                3 if gba_ram(at) => Some(vec![byte(at, v, None)]),
                8 if gba_ram(at) => Some(vec![word(at, v)]),
                // Codes maîtres : ils ne servaient qu'à installer l'appareil.
                0 | 1 => Some(vec![]),
                _ => None,
            }
        }
        ("gba", 16) => {
            let (a, v) = (cut(0, 8)?, cut(8, 16)?);
            let (x, y) = unlock(a, v);
            shark(x, y).or_else(|| shark(a, v))
        }
        _ => None,
    }
}

fn gba_ram(a: u32) -> bool {
    (0x0200_0000..0x0204_0000).contains(&a) || (0x0300_0000..0x0300_8000).contains(&a)
}

/// GameShark et Action Replay, première version, une fois déchiffrés.
fn shark(a: u32, v: u32) -> Option<Vec<Patch>> {
    let at = a & 0x0FFF_FFFF;
    match a >> 28 {
        0 if gba_ram(at) && v < 0x100 => Some(vec![byte(at, v, None)]),
        1 if gba_ram(at) && v < 0x1_0000 => Some(vec![word(at, v)]),
        2 if gba_ram(at) => Some(vec![word(at, v), word(at + 2, v >> 16)]),
        6 if v < 0x1_0000 && at < 0x100_0000 => Some(vec![word(0x0800_0000 | at << 1, v)]),
        _ => None,
    }
}

/// Chiffrement TEA de ces cartouches, avec leur clé fixe.
fn unlock(mut a: u32, mut v: u32) -> (u32, u32) {
    const KEY: [u32; 4] = [0x09F4_FBBD, 0x9681_884A, 0x3520_27E9, 0xF3DE_E5A7];
    let mix = |x: u32, sum: u32, k: usize| (x << 4).wrapping_add(KEY[k]) ^ x.wrapping_add(sum) ^ (x >> 5).wrapping_add(KEY[k + 1]);
    let mut sum = 0xC6EF_3720u32;
    for _ in 0..32 {
        v = v.wrapping_sub(mix(a, sum, 2));
        a = a.wrapping_sub(mix(v, sum, 0));
        sum = sum.wrapping_sub(0x9E37_79B9);
    }
    (a, v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_codes() {
        // Super Mario Bros., vies infinies.
        assert_eq!(parse("nes", "SXIOPO").unwrap(), [byte(0x91D9, 0xAD, None)]);
        assert_eq!(parse("gb", "01320040").unwrap_err(), "Code non reconnu : 01320040");
        assert_eq!(parse("gbc", "01FF56D3").unwrap(), [byte(0xD356, 0xFF, None)]);
        assert_eq!(parse("snes", "7E0DBE63").unwrap(), [byte(0x7E0DBE, 0x63, None)]);
        assert_eq!(parse("md", "FFFE12:0009").unwrap(), [word(0xFFFE12, 9)]);
        assert_eq!(parse("gba", "82025BC4+03E7").unwrap(), [word(0x2025BC4, 0x3E7)]);
        assert_eq!(parse("snes", "7E0DBE:63 7E0DBF:01").unwrap().len(), 2);
        assert_eq!(parse("psx", "8009ABCC 03E7").unwrap(), [word(0x9ABCC, 0x3E7)]);
        assert_eq!(parse("n64", "8033B21E 0008+8133B176 0008").unwrap(), [byte(0x33B21E, 8, None), word(0x33B176, 8)]);
        assert!(parse("n64", "D033B21E 0008").is_err());
        assert!(parse("nes", "é").is_err() && parse("gba", "").is_err());
    }

    #[test]
    fn substitutes_only_what_matches() {
        let c = Cheats::new(&[byte(0x8000, 5, Some(1)), byte(0xC000, 9, None)], |a| a >= 0xC000);
        assert_eq!((c.byte(0x8000, 1), c.byte(0x8000, 2), c.byte(0x8001, 1), c.writes.len()), (5, 2, 1, 1));
        let c = Cheats::new(&[byte(0x101, 0xAB, None)], |_| false);
        assert_eq!((c.word(0x100, 0x1234, true), c.word(0x100, 0x1234, false)), (0x12AB, 0xAB34));
    }
}
