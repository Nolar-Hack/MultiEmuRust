//! Le passé proche, pour remonter le temps. Seul le dernier état est entier ;
//! les autres ne gardent que leurs différences avec le suivant.

use std::collections::VecDeque;
use std::sync::Arc;
use std::thread::JoinHandle;

#[derive(Default)]
pub struct Past {
    last: Option<Arc<Vec<u8>>>,
    /// Le dernier rangement, quand un autre processeur s'en charge.
    work: Option<JoinHandle<Vec<u8>>>,
    old: VecDeque<Vec<u8>>,
    bytes: usize,
    /// Images entre deux états.
    pub step: i64,
}

/// À partir de cette taille, le rangement se fait ailleurs.
const HEAVY: usize = 1 << 20;
/// La PSP : 34 Mo par état.
pub const HUGE: usize = 16 << 20;

impl Past {
    pub fn push(&mut self, state: Vec<u8>, room: usize) {
        self.settle();
        self.bytes += state.len();
        let state = Arc::new(state);
        if let Some(l) = self.last.replace(state.clone()) {
            self.bytes -= l.len();
            if l.len() < HEAVY {
                self.store(shrink(&l, &state));
            } else {
                self.work = Some(std::thread::spawn(move || shrink(&l, &state)));
            }
        }
        while self.bytes > room {
            let Some(d) = self.old.pop_front() else { break };
            self.bytes -= d.len();
        }
    }

    fn store(&mut self, d: Vec<u8>) {
        self.bytes += d.len();
        self.old.push_back(d);
    }
    fn settle(&mut self) {
        match self.work.take().map(|w| w.join()) {
            Some(Ok(d)) => self.store(d),
            // Sans ce maillon, ce qui précède ne se relit plus.
            Some(Err(_)) => { self.bytes -= self.old.drain(..).map(|d| d.len()).sum::<usize>(); }
            None => {}
        }
    }

    pub fn pop(&mut self) -> Option<Vec<u8>> {
        self.settle();
        let l = self.last.take()?;
        self.bytes -= l.len();
        if let Some(d) = self.old.pop_back() {
            self.bytes -= d.len();
            let p = grow(&d, &l);
            self.bytes += p.len();
            self.last = Some(Arc::new(p));
        }
        Some(Arc::unwrap_or_clone(l))
    }

    pub fn len(&self) -> usize {
        self.old.len() + self.last.is_some() as usize + self.work.is_some() as usize
    }
    pub fn clear(&mut self) {
        *self = Self::default();
    }
    /// Les états des consoles en 3D pèsent des mégaoctets : on en garde moins souvent.
    pub fn every(&self, asked: i64) -> i64 {
        asked.max(1) * match self.last.as_ref().map_or(0, |l| l.len()) { HUGE.. => 40, HEAVY.. => 8, _ => 1 }
    }
}

/// `a` décrit à partir de `b` : longueur, puis des couples (octets égaux, octets différents) et ces derniers.
fn shrink(a: &[u8], b: &[u8]) -> Vec<u8> {
    let mut out = (a.len() as u32).to_le_bytes().to_vec();
    let same = |i: usize| a.get(i..i + 8).is_some_and(|x| b.get(i..i + 8) == Some(x));
    let mut i = 0;
    while i < a.len() {
        let from = i;
        while same(i) { i += 8 }
        let start = i;
        while i < a.len() && !same(i) { i += 8 }
        i = i.min(a.len());
        out.extend(((start - from) as u32).to_le_bytes());
        out.extend(((i - start) as u32).to_le_bytes());
        out.extend(&a[start..i]);
    }
    out
}

fn grow(d: &[u8], b: &[u8]) -> Vec<u8> {
    let word = |i: usize| u32::from_le_bytes([d[i], d[i + 1], d[i + 2], d[i + 3]]) as usize;
    let mut out = Vec::with_capacity(word(0));
    let mut i = 4;
    while i < d.len() {
        let (same, new) = (word(i), word(i + 4));
        out.extend(&b[out.len()..out.len() + same]);
        out.extend(&d[i + 8..i + 8 + new]);
        i += 8 + new;
    }
    out
}

#[test]
fn gives_back_every_state_in_a_small_room() {
    let mut seed = 7u32;
    let mut dice = |n: u32| { seed = seed.wrapping_mul(1664525).wrapping_add(1013904223); (seed >> 8) % n };
    let (mut p, mut s, mut all) = (Past::default(), vec![0u8; 40_003], vec![]);
    for n in 0..200 {
        for _ in 0..dice(60) { let i = dice(s.len() as u32) as usize; s[i] = dice(256) as u8 }
        // La taille d'un état peut changer.
        if n % 50 == 49 { let l = s.len() + dice(40) as usize - 20; s.resize(l, 9) }
        all.push(s.clone());
        p.push(s.clone(), 1 << 20);
    }
    assert!(p.len() == 200 && p.bytes < 1 << 19, "{} {}", p.len(), p.bytes);
    while let Some(x) = all.pop() { assert!(p.pop() == Some(x)) }
    assert!(p.pop().is_none() && p.bytes == 0);
    // Les gros états sont rangés par un autre processeur, dans le même ordre.
    (0..6u8).for_each(|n| p.push([vec![n; 100], vec![7; HEAVY]].concat(), 9 << 20));
    assert_eq!((p.len(), p.every(3)), (6, 24));
    for n in (0..6u8).rev() { assert!(p.pop().unwrap()[..101] == [vec![n; 100], vec![7]].concat()) }
    assert_eq!((p.len(), p.bytes, p.every(3)), (0, 0, 3));
    (0..50u8).for_each(|n| p.push(vec![n; 1000], 5000));
    assert!(p.len() < 6 && p.pop() == Some(vec![49; 1000]));
}
