//! Exerciseur public ZEXALL : `cargo run --release -p cpu-z80 --example zex -- zexall.cim [n° de test]`
//! Sans numéro, les 67 tests sont répartis sur plusieurs cœurs.

use cpu_z80::{Bus, Z80};

struct Cpm(Vec<u8>, u64);
impl Bus for Cpm {
    fn step(&mut self, n: u32) { self.1 += n as u64 }
    fn read(&mut self, a: u16) -> u8 { self.0[a as usize] }
    fn write(&mut self, a: u16, v: u8) { self.0[a as usize] = v }
    fn input(&mut self, _: u16) -> u8 { 0xFF }
    fn output(&mut self, _: u16, _: u8) {}
}

/// Ne garde qu'une entrée de la table de tests, terminée par un zéro.
fn run(rom: &[u8], test: Option<usize>) -> Option<String> {
    let mut m = Cpm(vec![0; 0x10000], 0);
    m.0[0x100..0x100 + rom.len()].copy_from_slice(rom);
    if let Some(t) = test {
        // La table des tests suit `ld hl,tests` au début du programme.
        let at = rom.windows(2).position(|w| w[0] == 0x21).map(|i| u16::from_le_bytes([rom[i + 1], rom[i + 2]]) as usize)?;
        let entry = [m.0[at + t * 2], m.0[at + t * 2 + 1]];
        // Au-delà du zéro final, ce ne sont plus des tests.
        if m.0[at..=at + t * 2 + 1].chunks(2).any(|e| e == [0, 0]) {
            return None;
        }
        m.0[at..at + 4].copy_from_slice(&[entry[0], entry[1], 0, 0]);
    }
    (m.0[5], m.0[6], m.0[7]) = (0xC9, 0x00, 0xF0);
    let mut c = Z80::new();
    (c.pc, c.sp) = (0x100, 0xF000);
    let mut out = String::new();
    while c.pc != 0 {
        if c.pc == 5 {
            match c.r[1] {
                2 => out.push(c.r[3] as char),
                9 => {
                    let at = u16::from_be_bytes([c.r[2], c.r[3]]) as usize;
                    out.extend(m.0[at..].iter().take_while(|b| **b != b'$').map(|b| *b as char));
                }
                _ => {}
            }
        }
        c.step(&mut m);
    }
    Some(out)
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let rom = std::fs::read(&a[0]).unwrap();
    if a[0].ends_with(".com") {
        return println!("{}", run(&rom, None).unwrap());
    }
    let one = a.get(1).map(|n| n.parse().unwrap());
    let next = std::sync::atomic::AtomicUsize::new(one.unwrap_or(0));
    std::thread::scope(|s| {
        for _ in 0..if one.is_some() { 1 } else { 8 } {
            s.spawn(|| while let Some(o) = run(&rom, Some(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed))) {
                o.lines().filter(|l| l.contains("OK") || l.contains("ERROR")).for_each(|l| println!("{l}"));
                if one.is_some() { break }
            });
        }
    });
}
