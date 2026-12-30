//! Apprend des codes de triche publics où un jeu range ses valeurs.
//!
//! Un code qui écrit en mémoire donne l'adresse. Un code qui modifie la
//! cartouche neutralise en général l'instruction qui retire une vie ou une
//! balle : cette instruction, lue dans le jeu, donne la même adresse.

/// Ce que donne au départ un code du genre « Start with 9 lives ».
pub fn opening(name: &str) -> Option<String> {
    let name = name.to_lowercase();
    if ["player 2", "p2", "2p", "enemy", "after", "level", "stage", "instead"].iter().any(|t| name.contains(t)) || !name.contains("start") && !name.contains("begin") {
        return None;
    }
    let plain: String = name.split('(').next()?.chars().map(|c| if c.is_alphanumeric() { c } else { ' ' }).collect();
    let mut words = plain.split_whitespace().peekable();
    if !matches!(words.next()?, "start" | "begin" | "starts" | "player") {
        return None;
    }
    while words.next_if(|w| matches!(*w, "game" | "1" | "starts" | "start" | "with")).is_some() {}
    // « 9 lives », « 1 life », « max energy ».
    words.next_if(|w| w.bytes().all(|b| b.is_ascii_digit()) || matches!(*w, "max" | "full" | "no" | "more" | "only" | "extra" | "infinite" | "lots" | "half"));
    while words.next_if(|w| matches!(*w, "of" | "extra")).is_some() {}
    let rest: Vec<&str> = words.collect();
    Some(match rest[..] {
        [] => return None,
        ["life"] => "lives".into(),
        _ => rest.join(" "),
    })
}

/// Intitulé d'un code, réduit à ce qu'il désigne. Rien si ce n'est pas le joueur.
/// Le second membre dit si le code empêche une valeur de baisser.
pub fn topic(name: &str) -> Option<(String, bool)> {
    let name = name.to_lowercase().replace("&amp;", "&").replace("&quot;", "\"").replace(['[', '{'], "(").replace([']', '}'], ")");
    let has = |t: &str| name.contains(t);
    if ["p2", "p3", "p4", "2p", "player 2", "player two", "player 3", "player 4", "enemy", "enemies", "boss", "opponent", "cpu", "computer", "rival"].iter().any(|t| has(t)) && !has("p1") && !has("both") {
        return None;
    }
    // Les précisions entre parenthèses ne changent pas ce qui est désigné.
    let (mut out, mut deep) = (String::new(), 0);
    for c in name.chars() {
        match c {
            '(' => deep += 1,
            ')' => deep -= 1,
            c if deep <= 0 => out.push(if c.is_alphanumeric() || c == '.' { c } else { ' ' }),
            _ => {}
        }
    }
    let out = out.replace("inf.", "infinite ").replace("character's", "character");
    let mut words: Vec<&str> = out.split_whitespace().collect();
    // « Character 1 », « first character », « unit 1 » : le premier est le joueur ; les suivants gardent leur numéro.
    let count = words.len();
    let mut nth = 1;
    if let Some(i) = words.windows(2).position(|w| matches!(w[0], "character" | "char" | "char." | "unit" | "ally") && matches!(w[1], "1" | "2" | "3" | "4")) {
        nth = words[i + 1].parse().unwrap_or(1);
        words.drain(i..i + 2);
    } else if let Some(i) = words.windows(2).position(|w| matches!(w[0], "first" | "second" | "third" | "fourth") && w[1] == "character") {
        nth = ["first", "second", "third", "fourth"].iter().position(|n| *n == words[i]).map_or(1, |n| n + 1);
        words.drain(i..i + 2);
    }
    let cast = words.len() < count;
    let mut keeps = false;
    let mut told = false;
    while let Some(w) = words.first() {
        match *w {
            "infinite" | "inf" | "inf." | "unlimited" | "endless" => { (keeps, told) = (true, true) }
            // « Stop timer », « freeze lives ».
            "stop" | "freeze" | "frozen" | "stopped" if words.len() > 1 => { (keeps, told) = (true, true) }
            "max" | "maximum" | "full" | "lots" | "always" => told = true,
            "have" | "of" | "p1" | "1p" | "the" | "player" | "1" | "one" | "p1's" => {}
            w if told && w.bytes().all(|b| b.is_ascii_digit()) => {}
            // « 99 lives »
            w if words.len() > 1 && w.bytes().all(|b| b == b'9') => told = true,
            _ => break,
        }
        words.remove(0);
    }
    if words.last() == Some(&"modifier") {
        words.pop();
        told = true;
    }
    if let Some(n) = words.iter().position(|w| matches!(*w, "for" | "both" | "p1" | "p" | "player" | "1p" | "alternate" | "alt" | "left" | "in")) {
        words.truncate(n);
    }
    if words.first() == Some(&"supply") {
        words.drain(..words.len().min(2));
    }
    // Au-delà du premier, seule l'énergie se montre.
    let word = match (nth, words.join(" ")) {
        (1, w) if cast && w == "power" => "power character 1".into(),
        (1, w) => w,
        (n, w) if matches!(w.as_str(), "hp" | "health" | "energy" | "life" | "current hp") => format!("hp character {n}"),
        (n, w) => format!("{w} character {n}"),
    };
    (told && !words.is_empty()).then_some((word, keeps))
}

/// Accès à la cartouche, comme le processeur la voit autour d'un octet.
struct At<'a> { rom: &'a [u8], o: usize }
impl At<'_> {
    fn b(&self, i: isize) -> u8 {
        self.o.checked_add_signed(i).and_then(|o| self.rom.get(o)).copied().unwrap_or(0)
    }
    fn le(&self, i: isize) -> u32 {
        self.b(i) as u32 | (self.b(i + 1) as u32) << 8
    }
    fn be(&self, i: isize) -> u32 {
        (self.b(i) as u32) << 8 | self.b(i + 1) as u32
    }
}

/// Valeur trouvée : adresse, octets, décimal codé.
pub type Found = (u32, u32, bool);

/// Adresse que baisse l'instruction modifiée par ce code.
pub fn trace(system: &str, rom: &[u8], addr: u32, value: u16, compare: Option<u16>) -> Option<Found> {
    follow(system, rom, addr, compare, &|at| match system {
        "nes" => mos(at, value as u8, false),
        "snes" => mos(at, value as u8, true),
        "md" => motorola(at).or_else(|| motorola(&At { rom, o: at.o.wrapping_sub(2) })),
        _ => zilog(at, value as u8, system.starts_with("gb")),
    })
}

/// Adresse où est rangé, au départ, le nombre que ce code remplace.
pub fn source(system: &str, rom: &[u8], addr: u32, compare: Option<u16>) -> Option<Found> {
    follow(system, rom, addr, compare, &|at| match system {
        "nes" => first(at, false),
        "snes" => first(at, true),
        "md" => first_big(at),
        _ => first_small(at, system.starts_with("gb")),
    })
}

fn follow(system: &str, rom: &[u8], addr: u32, compare: Option<u16>, read: &dyn Fn(&At) -> Option<Found>) -> Option<Found> {
    let a = addr as usize;
    // Sans numéro de banque, l'octet attendu départage ; sinon toutes doivent s'accorder.
    let banks = |size: usize, low: usize| -> Vec<usize> { (0..rom.len() / size).map(|n| n * size + (a - low) % size).collect() };
    let places = match system {
        "nes" if a >= 0x8000 => banks(0x2000, 0x8000),
        "gb" | "gbc" | "sms" | "gg" if a < 0x4000 => vec![a],
        "gb" | "gbc" if a < 0x8000 => banks(0x4000, 0x4000),
        "sms" | "gg" if a < 0xC000 => banks(0x4000, 0x4000),
        "md" if a < rom.len() => vec![a & !1],
        "snes" => {
            let ok = |h: usize| rom.get(h + 0x1C..h + 0x20).is_some_and(|c| (c[0] ^ c[2]) & (c[1] ^ c[3]) == 0xFF);
            if ok(0xFFC0) && !ok(0x7FC0) { vec![a & 0x3F_FFFF] } else { vec![(a >> 16 & 0x7F) << 15 | a & 0x7FFF] }
        }
        _ => return None,
    };
    let mut found: Option<Found> = None;
    for o in places {
        if o >= rom.len() || compare.is_some_and(|c| system != "md" && c != rom[o] as u16) {
            continue;
        }
        let Some(f) = read(&At { rom, o }) else { continue };
        if found.is_some_and(|x| x != f) {
            return None;
        }
        found = Some(f);
    }
    found
}

/// Un nombre chargé tel quel, puis rangé : 6502 et 65816.
fn first(r: &At, wide: bool) -> Option<Found> {
    let kinds: &[u8] = match r.b(-1) { 0xA9 => &[0x8D, 0x85, 0x8F], 0xA2 => &[0x8E, 0x86], 0xA0 => &[0x8C, 0x84], _ => return None };
    if r.b(0) > 0x99 { return None }
    // Un nombre sur deux octets, quand le registre est large.
    for start in if wide && r.b(1) == 0 { [2, 1] } else { [1, 1] } {
        let op = r.b(start);
        if !kinds.contains(&op) { continue }
        let a = match op {
            0x8F => if r.b(start + 3) == 0x7E { 0x7E_0000 | r.le(start + 1) } else { continue },
            0x8D | 0x8E | 0x8C if wide => Some(r.le(start + 1)).filter(|a| *a < 0x2000).map(|a| 0x7E_0000 | a)?,
            0x8D | 0x8E | 0x8C => Some(r.le(start + 1)).filter(|a| *a < 0x800 || (0x6000..0x8000).contains(a))?,
            _ if wide => return None,
            _ => r.b(start + 1) as u32,
        };
        return Some((a, 1, false));
    }
    None
}

/// Le même, pour le Z80 et la Game Boy.
fn first_small(r: &At, gb: bool) -> Option<Found> {
    let ram = |a: u32| (if gb { (0xC000..0xE000).contains(&a) || (0xFF80..0xFFFF).contains(&a) } else { (0xC000..0xE000).contains(&a) }).then_some((a, 1, false));
    if r.b(0) > 0x99 { return None }
    match r.b(-1) {
        // LD A,n puis LD (nn),A
        0x3E => match r.b(1) {
            0xEA if gb => ram(r.le(2)),
            0xE0 if gb => ram(0xFF00 | r.b(2) as u32),
            0x32 if !gb => ram(r.le(2)),
            _ => None,
        },
        // LD HL,nn puis LD (HL),n
        0x36 if r.b(-4) == 0x21 => ram(r.le(-3)),
        _ => None,
    }
}

/// Le même, pour le 68000.
fn first_big(r: &At) -> Option<Found> {
    let place = |mode: u32, i: isize| match mode {
        0b000_111 if r.be(i) >= 0x8000 => Some(0xFF_0000 | r.be(i)),
        0b001_111 => Some((r.be(i) << 16 | r.be(i + 2)) & 0xFF_FFFF).filter(|a| *a >= 0xFF_0000),
        _ => None,
    };
    // MOVE #n,adresse : le code vise le nombre, juste après l'instruction.
    let op = r.be(-2);
    if op & 0x3F == 0x3C && matches!(op >> 12, 1 | 3) && r.be(0) <= 0x99 && let Some(a) = place(op >> 6 & 0x3F, 2) {
        return Some((a, if op >> 12 == 1 { 1 } else { 2 }, false));
    }
    // MOVEQ #n,Dx puis MOVE Dx,adresse.
    let w = r.be(0);
    if w & 0xF100 == 0x7000 && w & 0xFF <= 0x99 {
        let m = r.be(2);
        if m & 0x3F == w >> 9 & 7 && matches!(m >> 12, 1 | 3) && let Some(a) = place(m >> 6 & 0x3F, 4) {
            return Some((a, if m >> 12 == 1 { 1 } else { 2 }, false));
        }
    }
    None
}

/// 6502 et 65816.
fn mos(r: &At, value: u8, wide: bool) -> Option<Found> {
    let ram = |a: u32, direct: bool| if wide {
        // La page directe se déplace : son adresse ne dit rien.
        (!direct && (a < 0x2000 || a >= 0x6000)).then_some((0x7E_0000 | a, 1, false))
    } else {
        (a < 0x800 || (0x6000..0x8000).contains(&a)).then_some((a, 1, false))
    };
    // Rangement : DEC, STA, STX, STY, avec ou sans index sur NES.
    let store = |i: isize, kinds: &[u8]| -> Option<Found> {
        let op = r.b(i);
        if !kinds.contains(&op) { return None }
        match op {
            0x8F if wide => (r.b(i + 3) == 0x7E).then(|| (0x7E_0000 | r.le(i + 1), 1, false)),
            0xDE | 0x9D | 0x99 if wide => None,
            0xCE | 0x8D | 0x8E | 0x8C | 0xDE | 0x9D | 0x99 => ram(r.le(i + 1), false),
            0xC6 | 0x85 | 0x86 | 0x84 | 0xD6 | 0x95 => ram(r.b(i + 1) as u32, true),
            _ => None,
        }
    };
    const DEC: &[u8] = &[0xCE, 0xC6, 0xDE, 0xD6];
    const STA: &[u8] = &[0x8D, 0x85, 0x9D, 0x95, 0x99, 0x8F];
    // Après la soustraction, un test ou deux avant le rangement.
    let after = |mut i: isize, kinds: &[u8]| {
        for _ in 0..3 {
            if let Some(f) = store(i, kinds) { return Some(f) }
            i += match r.b(i) { 0x10 | 0x30 | 0x90 | 0xB0 | 0xD0 | 0xF0 | 0xC9 | 0x29 => 2, 0xEA | 0x48 | 0x38 | 0x18 => 1, _ => return None };
        }
        None
    };
    let past = if wide && r.b(1) == 0xE9 && r.b(3) == 0 { 4 } else { 2 };
    store(0, DEC)
        .or_else(|| if r.b(0) == 0xE9 { after(if wide && r.b(2) == 0 { 3 } else { past }, STA) } else { None })
        .or_else(|| if r.b(-1) == 0xE9 && r.b(0) == 1 { after(if wide && r.b(1) == 0 { 2 } else { 1 }, STA) } else { None })
        .or_else(|| match r.b(0) { 0xCA => after(1, &[0x8E, 0x86]), 0x88 => after(1, &[0x8C, 0x84]), _ => None })
        // Un rangement changé en lecture, ou qui suit une soustraction.
        .or_else(|| if value == r.b(0) | 0x20 || (r.b(-2) == 0xE9 && r.b(-1) == 1) { store(0, STA) } else { None })
        .or_else(|| if matches!(r.b(-1), 0xCA | 0x88) || value == r.b(0) | 0x20 { store(0, &[0x8E, 0x86, 0x8C, 0x84]) } else { None })
        .or_else(|| store(-1, DEC))
        .or_else(|| if r.b(-2) == 0xCE { store(-2, DEC) } else { None })
}

/// Z80 et processeur de la Game Boy.
fn zilog(r: &At, value: u8, gb: bool) -> Option<Found> {
    let ram = |a: u32| (if gb { (0xC000..0xE000).contains(&a) || (0xFF80..0xFFFF).contains(&a) } else { (0xC000..0xE000).contains(&a) }).then_some(a);
    let (load, store) = if gb { (0xFA, 0xEA) } else { (0x3A, 0x32) };
    let near = |i: isize, far: u8, short: u8| match r.b(i) {
        op if op == far => ram(r.le(i + 1)),
        op if gb && op == short => ram(0xFF00 | r.b(i + 1) as u32),
        _ => None,
    };
    // Suite de la soustraction jusqu'au rangement ; DAA révèle un nombre décimal.
    let after = |mut i: isize| {
        let mut bcd = false;
        for _ in 0..4 {
            if let Some(a) = near(i, store, 0xE0) { return Some((a, 1, bcd)) }
            i += match r.b(i) { 0x27 => { bcd = true; 1 } 0xA7 | 0xB7 | 0xF5 | 0xC5 | 0xE5 => 1, 0xFE | 0xE6 | 0x28 | 0x20 | 0x30 | 0x38 => 2, _ => return None };
        }
        None
    };
    let before = |i: isize| near(i - 3, load, 0).or_else(|| if gb { near(i - 2, 1, 0xF0) } else { None });
    match r.b(0) {
        0x3D => after(1).or_else(|| before(0).map(|a| (a, 1, false))),
        0xD6 => after(2).or_else(|| before(0).map(|a| (a, 1, r.b(2) == 0x27))),
        // DEC (HL), avec HL chargé juste avant.
        0x35 => (3..=8).find(|i| r.b(-i) == 0x21).and_then(|i| ram(r.le(1 - i))).map(|a| (a, 1, false)),
        _ if r.b(-1) == 0xD6 && r.b(0) == 1 => after(1),
        op if op == store || gb && op == 0xE0 => {
            let taken = r.b(-1) == 0x3D || r.b(-2) == 0xD6 || r.b(-1) == 0x27;
            let kept = value == load || gb && value == 0xF0;
            if taken || kept { near(0, store, 0xE0).map(|a| (a, 1, r.b(-1) == 0x27)) } else { None }
        }
        _ => None,
    }
}

/// 68000.
fn motorola(r: &At) -> Option<Found> {
    // Mémoire désignée par une adresse absolue, `i` étant sa place.
    let abs = |mode: u32, i: isize| match mode {
        0x38 if r.be(i) >= 0x8000 => Some(0xFF_0000 | r.be(i)),
        0x39 => Some((r.be(i) << 16 | r.be(i + 2)) & 0xFF_FFFF).filter(|a| *a >= 0xFF_0000),
        _ => None,
    };
    let w = r.be(0);
    let size = match w >> 6 & 3 { 0 => 1, 1 => 2, 2 => 4, _ => 0 };
    // Rangement d'un registre de données : MOVE Dn,adresse.
    let store = |i: isize, d: u32| {
        let m = r.be(i);
        let n = match m >> 12 { 1 => 1, 3 => 2, 2 => 4, _ => return None };
        if m & 0x3F != d { return None }
        abs(match m >> 6 & 0x3F { 0b000_111 => 0x38, 0b001_111 => 0x39, _ => return None }, i + 2).map(|a| (a, n, false))
    };
    if size != 0 {
        let sub = w & 0xF100 == 0x5100 || w & 0xF100 == 0x9100 && w & 0x30 == 0x30;
        if sub && let Some(a) = abs(w & 0x3F, 2) { return Some((a, size, false)) }
        if w & 0xFF00 == 0x0400 && let Some(a) = abs(w & 0x3F, if size == 4 { 6 } else { 4 }) { return Some((a, size, false)) }
        // SUBQ sur un registre, rangé un peu plus loin.
        if w & 0xF138 == 0x5100 {
            let mut i = 2;
            for _ in 0..3 {
                if let Some(f) = store(i, w & 7) { return Some(f) }
                let m = r.be(i);
                i += match m { m if m >> 12 == 6 => if m & 0xFF == 0 { 4 } else { 2 }, m if m & 0xFF00 == 0x4A00 && m & 0x38 == 0 => 2, _ => return None };
            }
        }
    }
    // Le rangement lui-même, juste après la soustraction.
    let p = r.be(-2);
    if p & 0xF138 == 0x5100 { store(0, p & 7) } else { None }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_code_titles() {
        let t = |s: &str| topic(s);
        assert_eq!(t("Infinite Lives (P1)"), Some(("lives".into(), true)));
        assert_eq!(t("Have Infinite Ammo For All Weapons"), Some(("ammo".into(), true)));
        assert_eq!(t("Max Gold"), Some(("gold".into(), false)));
        assert_eq!(t("Current HP Modifier"), Some(("current hp".into(), false)));
        assert_eq!(t("P1 Inf.Health"), Some(("health".into(), true)));
        assert_eq!(t("Freeze Timer"), Some(("timer".into(), true)));
        assert_eq!(t("Infinite HP - Character 1"), Some(("hp".into(), true)));
        assert_eq!(t("Second Character Infinite Health"), Some(("hp character 2".into(), true)));
        assert_eq!(t("Character 1 Power Modifier"), Some(("power character 1".into(), false)));
        assert_eq!(t("Infinite supply of balls"), Some(("balls".into(), true)));
        assert_eq!(t("Infinite Health P2"), None);
        assert_eq!(t("Start With 9 Lives"), None);
        assert_eq!(t("Infinite 99 Bombs"), Some(("bombs".into(), true)));
    }

    #[test]
    fn follows_what_the_game_starts_with() {
        let t = |s: &str| opening(s);
        assert_eq!(t("Start with 9 lives"), Some("lives".into()));
        assert_eq!(t("Start with 1 life"), Some("lives".into()));
        assert_eq!(t("Start With Max Energy (P1)"), Some("energy".into()));
        assert_eq!(t("Player 1 starts with 50 hearts"), Some("hearts".into()));
        assert_eq!(t("Start on level 3"), None);
        assert_eq!(t("Infinite Lives"), None);
        assert_eq!(t("Player 1 Infinite Health"), None);
        // LDA #3 / STA $57 ; LDX #2 / STX $0412
        let mut nes = vec![0u8; 0x4000];
        nes[0x100..0x104].copy_from_slice(&[0xA9, 0x03, 0x85, 0x57]);
        nes[0x200..0x205].copy_from_slice(&[0xA2, 0x02, 0x8E, 0x12, 0x04]);
        assert_eq!(source("nes", &nes, 0x8101, Some(3)), Some((0x57, 1, false)));
        assert_eq!(source("nes", &nes, 0x8201, Some(2)), Some((0x412, 1, false)));
        // LD A,3 / LD (C123),A ; LD HL,C200 / LD (HL),5
        let gb = [0x3E, 0x03, 0xEA, 0x23, 0xC1, 0x21, 0x00, 0xC2, 0x36, 0x05];
        assert_eq!(source("gb", &gb, 1, None), Some((0xC123, 1, false)));
        assert_eq!(source("gb", &gb, 9, None), Some((0xC200, 1, false)));
        // MOVE.B #3,$FFFE12.W ; MOVEQ #3,D0 / MOVE.W D0,$FF1234.L
        let md = [0x11, 0xFC, 0x00, 0x03, 0xFE, 0x12, 0x70, 0x03, 0x33, 0xC0, 0x00, 0xFF, 0x12, 0x34];
        assert_eq!(source("md", &md, 2, None), Some((0xFF_FE12, 1, false)));
        assert_eq!(source("md", &md, 6, None), Some((0xFF_1234, 2, false)));
    }

    #[test]
    fn follows_the_modified_instruction() {
        // DEC $075A, puis SEC / SBC #1 / STA $0040.
        let mut nes = vec![0u8; 0x4000];
        nes[0x100..0x103].copy_from_slice(&[0xCE, 0x5A, 0x07]);
        nes[0x200..0x205].copy_from_slice(&[0x38, 0xE9, 0x01, 0x85, 0x40]);
        assert_eq!(trace("nes", &nes, 0x8100, 0xAD, Some(0xCE)), Some((0x75A, 1, false)));
        assert_eq!(trace("nes", &nes, 0x8202, 0x00, Some(0x01)), Some((0x40, 1, false)));
        assert_eq!(trace("nes", &nes, 0x8300, 0x00, Some(0x55)), None);
        // LD A,(C123) / DEC A / LD (C123),A ; LD HL,C200 / DEC (HL).
        let gb = [0xFA, 0x23, 0xC1, 0x3D, 0xEA, 0x23, 0xC1, 0x21, 0x00, 0xC2, 0x35];
        assert_eq!(trace("gb", &gb, 3, 0, None), Some((0xC123, 1, false)));
        assert_eq!(trace("gb", &gb, 4, 0xFA, None), Some((0xC123, 1, false)));
        assert_eq!(trace("gb", &gb, 10, 0, None), Some((0xC200, 1, false)));
        // SUBQ.B #1,$FFFE12.W ; SUBQ.W #1,D0 puis MOVE.W D0,$FF1234.L
        let md = [0x53, 0x38, 0xFE, 0x12, 0x53, 0x40, 0x33, 0xC0, 0x00, 0xFF, 0x12, 0x34];
        assert_eq!(trace("md", &md, 0, 0x4E71, None), Some((0xFF_FE12, 1, false)));
        assert_eq!(trace("md", &md, 4, 0x4E71, None), Some((0xFF_1234, 2, false)));
    }
}
