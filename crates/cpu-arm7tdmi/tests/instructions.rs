//! Instructions isolées de SingleStepTests/ARM7TDMI : état et accès au bus.
//! `MULTI_RUST_ARM` donne le dossier des fichiers `.json.bin`, même tronqués ; sans lui, rien n'est vérifié.

use cpu_arm7tdmi::{BYTE, Bus, Cpu, FETCH, HALF, Psr};

struct Mem<'a> {
    list: &'a [[u32; 6]],
    at: usize,
    good: bool,
}
impl Mem<'_> {
    fn take(&mut self, kind: u32, mode: u8, a: u32) -> u32 {
        let size = if mode & BYTE != 0 { 1 } else if mode & HALF != 0 { 2 } else { 4 };
        let Some(t) = self.list.get(self.at) else {
            self.good = false;
            return 0;
        };
        self.at += 1;
        // L'alignement est l'affaire du bus.
        self.good &= t[0] == kind && t[1] == size && t[2] & !(size - 1) == a & !(size - 1);
        t[3]
    }
}
impl Bus for Mem<'_> {
    fn get(&mut self, mode: u8, a: u32, _: bool) -> u32 {
        self.take(if mode & FETCH != 0 { 0 } else { 1 }, mode, a)
    }
    fn set(&mut self, mode: u8, a: u32, v: u32, _: bool) {
        let want = self.take(2, mode, a);
        let mask = if mode & BYTE != 0 { 0xFF } else if mode & HALF != 0 { 0xFFFF } else { !0 };
        self.good &= (want ^ v) & mask == 0;
    }
    fn idle(&mut self) {}
    fn irq(&self) -> bool {
        false
    }
}

/// Dans les fichiers : FIQ, SVC, ABT, IRQ, UND. Chez nous : utilisateur, FIQ, IRQ, SVC, ABT, UND.
const ORDER: [usize; 5] = [1, 3, 4, 2, 5];

fn build(s: &[u32]) -> Cpu {
    let mut c = Cpu::default();
    c.cpsr = Psr { mode: 0x1F, ..Psr::from_bits(0x1F) };
    c.r.copy_from_slice(&s[..16]);
    c.high[1].copy_from_slice(&s[16..21]);
    c.banked[1] = [s[21], s[22]];
    for (i, b) in [3, 4, 2, 5].into_iter().enumerate() {
        c.banked[b] = [s[23 + i * 2], s[24 + i * 2]];
    }
    for (i, b) in ORDER.into_iter().enumerate() {
        c.saved[b] = Psr::from_bits(s[32 + i]);
    }
    c.set_cpsr(9, s[31]);
    c
}
fn view(c: &Cpu) -> Vec<u32> {
    let mut c = c.clone();
    let p = c.cpsr.bits();
    c.set_cpsr(1, 0xDF);
    let mut v = c.r.to_vec();
    v.extend(c.high[1]);
    for b in [1, 3, 4, 2, 5] {
        v.extend(c.banked[b]);
    }
    v.push(p);
    v.extend(ORDER.map(|b| c.saved[b].bits()));
    v
}

#[test]
fn single_steps() {
    let Ok(dir) = std::env::var("MULTI_RUST_ARM") else { return };
    let mut files: Vec<_> = std::fs::read_dir(dir).unwrap().map(|f| f.unwrap().path()).filter(|p| p.extension().is_some_and(|e| e == "bin")).collect();
    files.sort();
    let (mut total, mut bad) = (0, 0);
    for f in files {
        let d: Vec<u32> = std::fs::read(&f).unwrap().chunks_exact(4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
        let (mut at, mut n, mut failed) = (2, 0, 0);
        while at < d.len() && at + d[at] as usize / 4 <= d.len() {
            let t = &d[at..at + d[at] as usize / 4];
            at += t.len();
            let (before, rest) = t[1..].split_at(t[1] as usize / 4);
            let (after, rest) = rest.split_at(rest[0] as usize / 4);
            let (moves, rest) = rest.split_at(rest[0] as usize / 4);
            let (moves, _) = moves[3..].as_chunks::<6>();
            let mut c = build(&before[2..]);
            let thumb = c.cpsr.t;
            let size = if thumb { 2 } else { 4 };
            // Le compteur pointe déjà l'instruction que `step` va lire.
            let pc = c.r[15];
            c.r[15] = pc.wrapping_sub(size);
            c.prime(before[39], before[40], rest[3]);
            c.decode_thumb(thumb);
            let mut m = Mem { list: moves, at: 0, good: true };
            c.step(&mut m);
            // Le vrai remplit la file tout de suite, nous au prochain pas.
            let jumped = c.refill(&mut m);
            let (mut got, mut want) = (view(&c), after[2..39].to_vec());
            if !jumped {
                got[15] = got[15].wrapping_add(if c.cpsr.t { 2 } else { 4 });
            }
            // Les fichiers viennent d'un émulateur. On suit ares là où il s'en écarte :
            // bits sans effet, retenue d'une multiplication, coprocesseurs, r15 en destination inhabituelle.
            let op = before[39];
            let (rn, rd) = (op >> 16 & 15, op >> 12 & 15);
            let odd = if thumb {
                op & 0xFF00 == 0xDE00
            } else {
                let (single, half) = (op >> 26 & 3 == 1, op & 0x0E00_0090 == 0x90);
                op & 0x0F00_0010 == 0x0E00_0000 || op & 0x0F00_0010 == 0x0E00_0010 && matches!(op >> 8 & 15, 14)
                    || op & 0x0FBF_0FFF == 0x010F_0000 && rd == 15 || half && op & 0x60 == 0 && op >> 24 & 1 == 0 && [rd, rn, op & 15, op >> 8 & 15].contains(&15)
                    || (single || half || op >> 25 & 7 == 4) && rn == 15
            };
            if odd {
                continue;
            }
            let mul = if thumb { op & 0xFFC0 == 0x4340 } else { op & 0x0F00_00F0 == 0x90 };
            for v in [&mut got, &mut want] {
                v[15] &= !3;
                for i in 31..37 {
                    v[i] = v[i] & 0xF000_00FF | 16;
                }
                if mul {
                    v[31] &= !(1 << 29);
                }
            }
            n += 1;
            if got != want || !m.good || m.at != moves.len() {
                failed += 1;
                if failed <= 2 && std::env::var("MONTRE").is_ok() {
                    let diff: Vec<_> = (0..37).filter(|i| got[*i] != want[*i]).map(|i| format!("{i}: {:x} voulu {:x}", got[i], want[i])).collect();
                    println!("{:08x} cpsr {:x} bus {} {}/{} {diff:?} {:x?}", before[39], before[33], m.good, m.at, moves.len(), moves);
                }
            }
        }
        if failed > 0 {
            println!("[\"{}\" {failed}/{n}", f.file_name().unwrap().to_string_lossy());
        }
        total += n;
        bad += failed;
    }
    println!("{bad} échecs sur {total} cas");
    assert_eq!(bad, 0);
}
