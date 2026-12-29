//! Instructions isolées de SingleStepTests/65x02 (`nes6502`) : état et accès au bus, cycle par cycle.
//! `MULTI_RUST_6502` donne le dossier des fichiers `.json`, même tronqués ; sans lui, rien n'est vérifié.

use cpu_mos6502::{Bus, Mos6502};
use std::collections::HashMap;

#[derive(Default)]
struct Mem {
    ram: HashMap<u16, u8>,
    log: Vec<(u32, u32, bool)>,
}
impl Bus for Mem {
    fn read(&mut self, a: u16) -> u8 {
        let v = *self.ram.get(&a).unwrap_or(&0);
        self.log.push((a as u32, v as u32, false));
        v
    }
    fn write(&mut self, a: u16, v: u8) {
        self.ram.insert(a, v);
        self.log.push((a as u32, v as u32, true));
    }
    fn irq(&self) -> bool {
        false
    }
    fn nmi(&self) -> bool {
        false
    }
    fn take_nmi(&mut self) {}
}

fn numbers(s: &str) -> Vec<u32> {
    s.split(|c: char| !c.is_ascii_digit()).filter_map(|t| t.parse().ok()).collect()
}

fn check(line: &str) -> Option<bool> {
    let (_, rest) = line.split_once("\"initial\"")?;
    let (before, rest) = rest.split_once("\"final\"")?;
    let (after, cycles) = rest.split_once("\"cycles\"")?;
    if !cycles.contains('}') {
        return None;
    }
    let (i, f) = (numbers(before), numbers(after));
    let mut m = Mem { ram: i[6..].chunks(2).map(|c| (c[0] as u16, c[1] as u8)).collect(), log: vec![] };
    let mut c = Mos6502::default();
    (c.pc, c.s, c.a, c.x, c.y, c.p) = (i[0] as u16, i[1] as u8, i[2] as u8, i[3] as u8, i[4] as u8, i[5] as u8);
    c.step(&mut m);
    let log: Vec<_> = cycles.split(']').filter_map(|t| {
        let n = numbers(t);
        (n.len() == 2).then(|| (n[0], n[1], t.contains("write")))
    }).collect();
    let r = [c.pc as u32, c.s as u32, c.a as u32, c.x as u32, c.y as u32, c.p as u32 | 0x30];
    Some(r[..5] == f[..5] && r[5] == f[5] | 0x30 && m.log == log
        && f[6..].chunks(2).all(|c| m.ram.get(&(c[0] as u16)).is_some_and(|v| *v as u32 == c[1])))
}

#[test]
fn single_steps() {
    let Ok(dir) = std::env::var("MULTI_RUST_6502") else { return };
    let mut bad = vec![];
    let mut total = 0;
    for op in 0..256 {
        // Celles-ci figent le processeur ou dépendent de chaque puce.
        if op & 0x9F == 0x12 || op & 0x9F == 2 || matches!(op, 0x92 | 0xB2 | 0xD2 | 0xF2 | 0x8B | 0x93 | 0x9F) {
            continue;
        }
        let text = String::from_utf8_lossy(&std::fs::read(format!("{dir}/{op:02x}.json")).unwrap()).into_owned();
        let r: Vec<_> = text.lines().filter_map(check).collect();
        total += r.len();
        let n = r.iter().filter(|r| !**r).count();
        if n > 0 {
            bad.push(format!("{op:02X}:{n}/{}", r.len()));
        }
    }
    println!("{total} cas");
    assert!(bad.is_empty(), "{bad:?}");
}
