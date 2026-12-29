//! Instructions isolées de SingleStepTests/m68000 : état complet avant et après.
//! `MULTI_RUST_M68K` donne le dossier des fichiers `.json.bin` ; sans lui, rien n'est vérifié.

use cpu_m68000::{Bus, M68000};
use std::collections::HashMap;

#[derive(Default)]
struct Mem {
    ram: HashMap<u32, u16>,
    clocks: u32,
}
impl Bus for Mem {
    fn idle(&mut self, c: u32) {
        self.clocks += c;
    }
    fn wait(&mut self, c: u32) {
        self.clocks += c;
    }
    fn read(&mut self, _: bool, _: bool, a: u32) -> u16 {
        *self.ram.get(&a).unwrap_or(&0)
    }
    fn write(&mut self, upper: bool, lower: bool, a: u32, v: u16) {
        let m = (if upper { 0xFF00 } else { 0 }) | if lower { 0xFF } else { 0 };
        let w = self.ram.entry(a).or_default();
        *w = *w & !m | v & m;
    }
}

struct Reader<'a>(&'a [u8]);
impl Reader<'_> {
    fn u8(&mut self) -> u8 {
        let v = self.0[0];
        self.0 = &self.0[1..];
        v
    }
    fn u16(&mut self) -> u16 {
        self.u8() as u16 | (self.u8() as u16) << 8
    }
    fn u32(&mut self) -> u32 {
        self.u16() as u32 | (self.u16() as u32) << 16
    }
}

#[derive(Default, PartialEq, Clone)]
struct State {
    /// d0-7, a0-6, usp, ssp, sr, pc, puis les deux mots préchargés.
    r: Vec<u32>,
    ram: Vec<(u32, u16)>,
}
fn state(f: &mut Reader) -> State {
    f.u32();
    assert_eq!(f.u32(), 0x01234567);
    let r = (0..21).map(|_| f.u32()).collect();
    let n = f.u32();
    State { r, ram: (0..n).map(|_| (f.u32(), f.u16())).collect() }
}

fn run(data: &[u8]) -> (u32, u32, u32, Option<String>) {
    let mut f = Reader(data);
    assert_eq!(f.u32(), 0x1A3F5D71);
    let (mut good, mut slow, mut skipped, mut first) = (0, 0, 0, None);
    for _ in 0..f.u32() {
        (f.u32(), f.u32());
        f.u32();
        f.u32();
        let len = f.u32();
        let name: String = (0..len).map(|_| f.u8() as char).collect();
        let (before, after) = (state(&mut f), state(&mut f));
        f.u32();
        f.u32();
        let (cycles, n) = (f.u32(), f.u32());
        let mut fault = false;
        for _ in 0..n {
            let kind = f.u8();
            f.u32();
            if kind != 0 {
                (0..5).for_each(|_| { f.u32(); });
                fault |= kind >= 4;
            }
        }
        // Les erreurs d'adresse impaire ne sont pas émulées.
        if fault {
            skipped += 1;
            continue;
        }
        let mut m = Mem { ram: before.ram.iter().copied().collect(), clocks: 0 };
        let mut c = M68000::new();
        c.set_sr(before.r[17] as u16);
        c.d.copy_from_slice(&before.r[..8]);
        c.a[..7].copy_from_slice(&before.r[8..15]);
        (c.a[7], c.sp) = if c.s { (before.r[16], before.r[15]) } else { (before.r[15], before.r[16]) };
        c.pc = before.r[18];
        c.set_queue([before.r[19] as u16, before.r[20] as u16]);
        c.step(&mut m);
        let mut got: Vec<u32> = c.d.iter().chain(&c.a[..7]).copied().collect();
        got.extend(if c.s { [c.sp, c.a[7]] } else { [c.a[7], c.sp] });
        got.extend([c.sr() as u32, c.pc]);
        got.extend(c.queue().map(|v| v as u32));
        if c.stopped {
            // Adresse et file ne se voient pas pendant l'arrêt.
            got.truncate(18);
            got.extend(&after.r[18..]);
        }
        let ram = after.ram.iter().all(|(a, v)| m.ram.get(a).unwrap_or(&0) == v);
        if got == after.r && ram {
            good += 1;
            slow += (m.clocks != cycles) as u32;
        } else if first.is_none() {
            let diff: Vec<_> = (0..21).filter(|i| got[*i] != after.r[*i]).map(|i| format!("r{i} {:X}≠{:X}", got[i], after.r[i])).collect();
            first = Some(format!("{name} : {} mémoire {ram}, avant {:X?}", diff.join(" "), before.r));
        }
    }
    (good, slow, skipped, first)
}

#[test]
fn every_instruction_matches() {
    let Ok(dir) = std::env::var("MULTI_RUST_M68K") else {
        eprintln!("MULTI_RUST_M68K absent : test sauté");
        return;
    };
    let mut files: Vec<_> = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path()).collect();
    files.sort();
    let results: Vec<_> = std::thread::scope(|s| {
        let threads: Vec<_> = files.chunks(files.len().div_ceil(8)).map(|c| s.spawn(|| c.iter().map(|p| run(&std::fs::read(p).unwrap())).collect::<Vec<_>>())).collect();
        threads.into_iter().flat_map(|t| t.join().unwrap()).collect()
    });
    let mut bad = 0;
    for (p, (good, slow, skipped, first)) in files.iter().zip(&results) {
        let name = p.file_name().unwrap().to_string_lossy();
        if let Some(f) = first {
            bad += 1;
            println!("{name} : {good} justes, {skipped} sautés ; {f}");
        } else if *slow > 0 {
            println!("{name} : durée différente {slow} fois sur {good}");
        }
    }
    println!("{} cas justes", results.iter().map(|r| r.0).sum::<u32>());
    assert_eq!(bad, 0);
}
