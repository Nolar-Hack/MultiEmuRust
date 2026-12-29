//! Instructions isolées de SingleStepTests/65816 : état et accès au bus, cycle par cycle.
//! `MULTI_RUST_65816` donne le dossier des fichiers `.json`, même tronqués ; sans lui, rien n'est vérifié.

use cpu_65816::{Bus, Cpu};
use std::collections::HashMap;

#[derive(Default)]
struct Mem {
    ram: HashMap<u32, u8>,
    log: Vec<Option<(u32, u8, bool)>>,
}
impl Bus for Mem {
    fn read(&mut self, a: u32) -> u8 {
        let v = *self.ram.get(&a).unwrap_or(&0);
        self.log.push(Some((a, v, false)));
        v
    }
    fn write(&mut self, a: u32, v: u8) {
        self.ram.insert(a, v);
        self.log.push(Some((a, v, true)));
    }
    fn idle(&mut self) {
        self.log.push(None);
    }
    fn last(&mut self, _p: u8) {}
    fn pending(&self) -> bool {
        false
    }
    fn woken(&mut self) -> bool {
        false
    }
}

fn key(s: &str, k: &str) -> u32 {
    let at = s.find(&format!("\"{k}\":")).unwrap() + k.len() + 3;
    s[at..].trim_start().chars().take_while(char::is_ascii_digit).fold(0, |n, c| n * 10 + c as u32 - 48)
}
fn ram(s: &str) -> Vec<(u32, u8)> {
    let list = s.split_once("\"ram\":").unwrap().1;
    let n: Vec<u32> = list.split(|c: char| !c.is_ascii_digit()).filter_map(|t| t.parse().ok()).collect();
    n.chunks(2).map(|c| (c[0], c[1] as u8)).collect()
}
fn state(s: &str) -> [u32; 10] {
    ["pc", "s", "p", "a", "x", "y", "dbr", "d", "pbr", "e"].map(|k| key(s, k))
}

fn check(line: &str) -> Option<bool> {
    let (_, rest) = line.split_once("\"initial\"")?;
    let (before, rest) = rest.split_once("\"final\"")?;
    let (after, cycles) = rest.split_once("\"cycles\"")?;
    if !cycles.contains('}') {
        return None;
    }
    let i = state(before);
    // « (dp,X) » en émulation, pointeur à cheval sur une page : ares suit la vraie puce, qui reste dans la page ; ces fichiers non.
    let code: Vec<_> = line.split('"').nth(3).unwrap_or("").split(' ').collect();
    if i[9] != 0 && matches!(code.first(), Some(&("01" | "21" | "41" | "61" | "81" | "a1" | "c1" | "e1"))) && i[7] & 0xFF != 0 {
        let u = ram(before).iter().find(|(a, _)| *a == i[8] << 16 | (i[0] + 1) & 0xFFFF).map_or(0, |v| v.1 as u32);
        if (i[7] + u + i[4]) & 0xFF == 0xFF {
            return None;
        }
    }
    let mut m = Mem { ram: ram(before).into_iter().collect(), log: vec![] };
    let w = |n: usize| i[n] as u16;
    let mut c = Cpu {
        pc: w(0), s: if i[9] != 0 { 0x100 | w(1) & 0xFF } else { w(1) }, p: i[2] as u8, a: w(3), x: w(4), y: w(5), b: i[6] as u8, d: w(7), pb: i[8] as u8, e: i[9] != 0,
        ..Cpu::default()
    };
    c.step(&mut m);
    let want: Vec<_> = cycles.split(']').filter(|t| t.matches(',').count() >= 2).map(|t| {
        let f: Vec<&str> = t.trim_start_matches([',', '[', ':', ' ']).split(',').collect();
        let v = f[1].trim().parse::<u8>().ok()?;
        // « dp » vide : cycle interne dont l'adresse n'a pas de sens.
        let kind = f[2];
        (kind.contains('d') || kind.contains('p')).then(|| (f[0].trim().parse().unwrap(), v, kind.contains('w')))
    }).collect();
    let r = [c.pc as u32, c.s as u32, c.p as u32, c.a as u32, c.x as u32, c.y as u32, c.b as u32, c.d as u32, c.pb as u32, c.e as u32];
    let good = r == state(after) && m.log == want && ram(after).iter().all(|(a, v)| m.ram.get(a) == Some(v));
    if !good && std::env::var("MONTRE").is_ok() {
        println!("{}\nobtenu {r:?}\n{:?}\nvoulu {want:?}\n", line, m.log);
    }
    Some(good)
}

#[test]
fn single_steps() {
    let Ok(dir) = std::env::var("MULTI_RUST_65816") else { return };
    let only = std::env::var("CODE").ok();
    let mut bad = vec![];
    let mut total = 0;
    for op in 0..256 {
        for mode in ["n", "e"] {
            // Attente, arrêt, WDM (lecture ou cycle interne, sans effet), et copies de blocs que les fichiers enchaînent sur cent cycles.
            if matches!(op, 0x42 | 0xCB | 0xDB | 0x44 | 0x54) || only.as_ref().is_some_and(|c| *c != format!("{op:02x}.{mode}")) {
                continue;
            }
            let text = String::from_utf8_lossy(&std::fs::read(format!("{dir}/{op:02x}.{mode}.json")).unwrap()).into_owned();
            let mut r: Vec<_> = text.lines().take(if only.is_some() { 9999 } else { usize::MAX }).filter_map(check).collect();
            if r.is_empty() {
                r.push(false);
            }
            total += r.len();
            let n = r.iter().filter(|r| !**r).count();
            if n > 0 {
                bad.push(format!("{op:02X}{mode}:{n}/{}", r.len()));
            }
        }
    }
    println!("{total} cas");
    assert!(bad.is_empty(), "{bad:?}");
}
