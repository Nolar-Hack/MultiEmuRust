//! Instructions isolées de SingleStepTests/spc700 : état et accès au bus, cycle par cycle.
//! `MULTI_RUST_SPC700` donne le dossier des fichiers `.json`, même tronqués ; sans lui, rien n'est vérifié.

use cpu_spc700::{Bus, Spc700};
use std::collections::HashMap;

#[derive(Default)]
struct Mem {
    ram: HashMap<u32, u8>,
    log: Vec<Option<(u32, u8, bool)>>,
}
impl Bus for Mem {
    fn read(&mut self, a: u16) -> u8 {
        let a = a as u32;
        let v = *self.ram.get(&a).unwrap_or(&0);
        self.log.push(Some((a, v, false)));
        v
    }
    fn write(&mut self, a: u16, v: u8) {
        let a = a as u32;
        self.ram.insert(a, v);
        self.log.push(Some((a, v, true)));
    }
    fn idle(&mut self) {
        self.log.push(None);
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
fn state(s: &str) -> [u32; 6] {
    ["pc", "sp", "psw", "a", "x", "y"].map(|k| key(s, k))
}

fn check(line: &str) -> Option<bool> {
    let (_, rest) = line.split_once("\"initial\"")?;
    let (before, rest) = rest.split_once("\"final\"")?;
    let (after, cycles) = rest.split_once("\"cycles\"")?;
    if !cycles.contains('}') {
        return None;
    }
    let i = state(before);
    let mut m = Mem { ram: ram(before).into_iter().collect(), log: vec![] };
    let mut c = Spc700 { pc: i[0] as u16, s: i[1] as u8, p: i[2] as u8, a: i[3] as u8, x: i[4] as u8, y: i[5] as u8, stopped: false };
    c.step(&mut m);
    let want: Vec<_> = cycles.split(']').filter(|t| t.matches(',').count() >= 2).map(|t| {
        let f: Vec<&str> = t.trim_start_matches([',', '[', ':', ' ']).split(',').collect();
        (!f[2].contains("wait")).then(|| (f[0].parse().unwrap(), f[1].parse().unwrap_or(0), f[2].contains("write")))
    }).collect();
    let r = [c.pc as u32, c.s as u32, c.p as u32, c.a as u32, c.x as u32, c.y as u32];
    // Une valeur absente du fichier (« null ») n'engage à rien.
    for (mine, line) in m.log.iter_mut().zip(cycles.split(']').filter(|t| t.matches(',').count() >= 2)) {
        if let (Some(m), true) = (mine, line.contains("null")) {
            m.1 = 0;
        }
    }
    let good = r == state(after) && m.log == want && ram(after).iter().all(|(a, v)| m.ram.get(a) == Some(v));
    if !good && std::env::var("MONTRE").is_ok() {
        println!("{}\nobtenu {r:?}\n{:?}\nvoulu {want:?}\n", line, m.log);
    }
    Some(good)
}

#[test]
fn single_steps() {
    let Ok(dir) = std::env::var("MULTI_RUST_SPC700") else { return };
    let only = std::env::var("CODE").ok();
    let mut bad = vec![];
    let mut total = 0;
    for op in 0..256 {
        if matches!(op, 0xEF | 0xFF) || only.as_ref().is_some_and(|c| *c != format!("{op:02x}")) {
            continue;
        }
        let text = String::from_utf8_lossy(&std::fs::read(format!("{dir}/{op:02x}.json")).unwrap()).into_owned();
        // Tout tient sur une ligne.
        let r: Vec<_> = text.split("{\"name\"").skip(1).take(if only.is_some() { 9999 } else { usize::MAX }).filter_map(check).collect();
        total += r.len();
        let n = r.iter().filter(|r| !**r).count();
        if n > 0 || r.is_empty() {
            bad.push(format!("{op:02X}:{n}/{}", r.len()));
        }
    }
    println!("{total} cas");
    assert!(bad.is_empty(), "{bad:?}");
}
