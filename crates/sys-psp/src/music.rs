//! La musique comprimée : lue d'un bloc, ou petit à petit depuis le disque, avec ses boucles.

use crate::hle::add;
use crate::kernel::*;
use emu_core::{Persist, StateIo};
use libatrac::{Atrac3Decoder, Atrac3PlusDecoder};

const BAD_ID: u32 = 0x8063_0005;
const NO_ROOM: u32 = 0x8063_0003;
const EMPTY: u32 = 0x8063_0023;
const OVER: u32 = 0x8063_0024;
/// Tout est en mémoire ; toute la fin est arrivée ; de même, avec une boucle.
const ALL: u32 = !0;
const TAIL: u32 = !1;
const LOOPED: u32 = !2;

enum Decoder { Old(Box<Atrac3Decoder>), Plus(Box<Atrac3PlusDecoder>) }
impl Decoder {
    fn new(plus: bool, voices: u32, size: u32, joint: bool) -> Option<Self> {
        Some(if plus { Decoder::Plus(Box::new(Atrac3PlusDecoder::new(voices as u16, size as usize).ok()?)) }
        else { Decoder::Old(Box::new(Atrac3Decoder::new_with_options(voices as u16, size as usize, joint).ok()?)) })
    }
    fn run(&mut self, d: &[u8], out: &mut [i16]) {
        let done = match self { Decoder::Old(x) => x.decode_i16(d, out), Decoder::Plus(x) => x.decode_i16(d, out) };
        if done.is_err() { out.fill(0) }
    }
}

/// Une musique ouverte par le jeu. Les sons se comptent depuis le premier qui s'entend, `skip` après le vrai début.
#[derive(Default)]
pub struct Tune {
    open: bool, plus: bool, joint: bool, mono: bool,
    voices: u32, frame: u32, step: u32, rate: u32, total: u32, skip: u32, looped: [u32; 2],
    /// Dans le fichier : où commence et finit la musique. En mémoire : le tampon du jeu et sa taille.
    data: [u32; 2], buf: u32, room: u32, whole: bool,
    /// Lecture petit à petit : ce qui est reçu, à partir du bloc `front` ; `fetch` : la suite à lire dans le fichier.
    queue: Vec<u8>, front: u32, fetch: u32,
    /// Où en est la lecture, et les tours qui restent, à l'écoute et à la réception.
    pos: u32, turns: [u32; 2],
    /// Le bloc que le décodeur attend.
    next: u32, decoder: Option<Decoder>,
}
impl Persist for Tune {
    fn persist(&mut self, s: &mut StateIo) {
        self.open.persist(s); self.plus.persist(s); self.joint.persist(s); self.mono.persist(s); self.whole.persist(s);
        for v in [&mut self.voices, &mut self.frame, &mut self.step, &mut self.rate, &mut self.total, &mut self.skip, &mut self.buf, &mut self.room, &mut self.front, &mut self.fetch, &mut self.pos] { v.persist(s) }
        self.looped.persist(s); self.data.persist(s); self.turns.persist(s);
        list(&mut self.queue, s);
        if s.loading() { (self.decoder, self.next) = (None, !0) }
    }
}

impl Tune {
    /// Lit l'en-tête du fichier.
    fn read(&mut self, m: &crate::mem::Mem, at: u32, have: u32, room: u32) {
        *self = Tune { open: true, plus: true, voices: 2, frame: 0x178, step: 2048, rate: 44_100, buf: at, room, next: !0, mono: self.mono, ..Default::default() };
        if m.r32(at) != 0x4646_4952 { return }
        let mut i = 12;
        while i + 8 <= have.max(64) {
            let (k, n, b) = (m.r32(at + i), m.r32(at + i + 4), at + i + 8);
            match k {
                0x2074_6D66 => {
                    self.plus = m.r16(b) != 0x270;
                    (self.voices, self.rate, self.frame) = (m.r16(b + 2).clamp(1, 2) as u32, m.r32(b + 4), m.r16(b + 12).max(1) as u32);
                    self.joint = !self.plus && m.r16(b + 24) != 0;
                    self.step = if self.plus { 2048 } else { 1024 };
                }
                // Le décodeur lui-même a un peu de retard.
                0x7463_6166 => { self.total = m.r32(b); self.skip = if n < 8 { 0 } else { m.r32(b + if n >= 12 { 8 } else { 4 }) } }
                0x6C70_6D73 => if m.r32(b + 28) > 0 { self.looped = [m.r32(b + 44), m.r32(b + 48)] },
                0x6174_6164 => { self.data = [i + 8, i + 8 + n]; break }
                _ => {}
            }
            let Some(j) = i.checked_add(8).and_then(|i| i.checked_add(n + (n & 1))) else { break };
            i = j;
        }
        for l in &mut self.looped { *l = l.saturating_sub(self.skip) }
        self.skip += if self.plus { 368 } else { 69 };
        let most = ((self.data[1] - self.data[0]) / self.frame * self.step).saturating_sub(self.skip);
        self.total = if self.total == 0 { most } else { self.total.min(most.max(1)) };
        self.looped[1] = self.looped[1].min(self.total.saturating_sub(1));
        self.whole = have >= self.data[1];
        self.fetch = self.data[0];
        if !self.whole { self.receive(&m.take(at + self.data[0], have.saturating_sub(self.data[0]) as usize)) }
    }
    fn loops(&self) -> bool { self.looped[1] > self.looped[0] }
    fn block(&self, pos: u32) -> u32 { (pos + self.skip) / self.step }
    /// Jusqu'où lire le fichier avant de revenir en arrière, ou la fin.
    fn limit(&self) -> u32 {
        if self.loops() && self.turns[1] != 0 { (self.data[0] + (self.block(self.looped[1]) + 1) * self.frame).min(self.data[1]) } else { self.data[1] }
    }
    fn receive(&mut self, d: &[u8]) {
        self.queue.extend_from_slice(d);
        self.fetch += d.len() as u32;
        self.wrap();
    }
    fn wrap(&mut self) {
        if self.fetch >= self.limit() && self.loops() && self.turns[1] != 0 {
            if self.turns[1] as i32 > 0 { self.turns[1] -= 1 }
            self.fetch = self.data[0] + self.block(self.looped[0]) * self.frame;
        }
    }
    /// Combien d'octets le jeu peut apporter, par blocs entiers, sauf les derniers.
    fn wants(&self) -> u32 {
        if self.whole { return 0 }
        let left = self.limit().saturating_sub(self.fetch);
        let free = self.room.saturating_sub(self.queue.len() as u32);
        if left <= free { left } else { free / self.frame * self.frame }
    }
    /// Blocs en réserve, tel que les jeux le lisent.
    fn stock(&self) -> u32 {
        if self.whole { ALL }
        else if self.fetch >= self.data[1] { if self.loops() { LOOPED } else { TAIL } }
        else { self.queue.len() as u32 / self.frame }
    }
    /// Sons rendus par la prochaine demande.
    fn coming(&self) -> u32 { (self.step - (self.pos + self.skip) % self.step).min(self.total.saturating_sub(self.pos)) }

    fn block_at(&mut self, m: &crate::mem::Mem, n: u32) -> Option<Vec<u8>> {
        let size = self.frame as usize;
        if self.whole { return Some(m.take(self.buf + self.data[0] + n * self.frame, size)) }
        if self.queue.len() < size { return None }
        self.front = n + 1;
        Some(self.queue.drain(..size).collect())
    }
    /// Donne la suite : ses sons, une ou deux voies.
    fn play(&mut self, m: &crate::mem::Mem) -> Result<Vec<i16>, u32> {
        if self.pos >= self.total { return Err(OVER) }
        let (n, want) = (self.coming(), self.block(self.pos));
        if self.decoder.is_none() { self.decoder = Decoder::new(self.plus, self.voices, self.frame, self.joint) }
        let mut out = vec![0; (self.step * self.voices) as usize];
        // Un bloc s'appuie sur celui d'avant : on le décode aussi après un saut.
        let mut k = if self.whole { if self.next == want { want } else { want.saturating_sub(1) } } else { self.front.min(want) };
        while k <= want {
            let d = self.block_at(m, k).ok_or(EMPTY)?;
            if let Some(x) = &mut self.decoder { x.run(&d, &mut out) }
            k += 1;
        }
        self.next = k;
        let from = (self.pos + self.skip) % self.step;
        let v = self.voices as usize;
        let mut heard = out[from as usize * v..][..n as usize * v].to_vec();
        self.pos += n;
        if self.loops() && self.turns[0] != 0 && self.pos > self.looped[1] {
            let extra = self.pos - self.looped[1] - 1;
            heard.truncate((n - extra.min(n)) as usize * v);
            if self.turns[0] as i32 > 0 { self.turns[0] -= 1 }
            self.pos = self.looped[0];
            self.front = self.block(self.pos);
        }
        Ok(heard)
    }
}

fn tune(p: &mut Psp) -> Option<&mut Tune> { let i = p.a(0) as usize; p.tunes.get_mut(i).filter(|t| t.open) }
fn give(p: &Psp, i: usize, v: u32) { let at = p.a(i); if at != 0 { p.mem.w32(at, v) } }

/// Réserve une place ; six musiques au plus.
fn reserve(p: &mut Psp) -> Option<usize> {
    if p.tunes.is_empty() { p.tunes.resize_with(6, Tune::default) }
    let i = p.tunes.iter().position(|t| !t.open)?;
    p.tunes[i] = Tune { open: true, next: !0, frame: 1, step: 2048, ..Default::default() };
    Some(i)
}
/// Ouvre une musique : `have` octets déjà là, dans un tampon de `room`.
fn load(p: &mut Psp, i: usize, at: u32, have: u32, room: u32, mono: bool) -> u32 {
    let mem = p.mem.clone();
    let Some(t) = p.tunes.get_mut(i).filter(|t| t.open) else { return BAD_ID };
    t.mono = mono;
    t.read(&mem, at, have, room);
    0
}
fn fresh(p: &mut Psp, room: u32, mono: bool) -> u32 {
    let (at, have) = (p.a(0), p.a(1));
    let Some(i) = reserve(p) else { return NO_ROOM };
    load(p, i, at, have, room, mono);
    i as u32
}

fn decode(p: &mut Psp) -> u32 {
    let mem = p.mem.clone();
    let Some(t) = tune(p) else { return BAD_ID };
    let done = t.play(&mem);
    let (voices, mono, left, end) = (t.voices, t.mono, t.stock(), t.pos >= t.total);
    let (heard, code) = match done { Ok(v) => (v, 0), Err(e) => (vec![], e) };
    let n = heard.len() as u32 / voices;
    let out: Vec<u8> = if voices == 1 && !mono { heard.iter().flat_map(|s| [*s, *s]).flat_map(i16::to_le_bytes).collect() } else { heard.iter().flat_map(|s| s.to_le_bytes()).collect() };
    if p.a(1) != 0 { p.mem.put(p.a(1), &out) }
    give(p, 2, n); give(p, 3, end as u32); give(p, 4, left);
    if code == 0 { p.sleep(300, false); }
    code
}

/// Où reprendre dans le fichier pour entendre un son donné.
fn resume(p: &mut Psp) -> u32 {
    let (n, at) = (p.a(1), p.a(2));
    let Some(t) = tune(p) else { return BAD_ID };
    let block = t.block(n.min(t.total)).saturating_sub(1);
    let from = t.data[0] + block * t.frame;
    let v = if t.whole { [t.buf, 0, 0, 0] } else { [t.buf, t.room.min(t.data[1].saturating_sub(from)), t.frame * 2, from] };
    for (i, v) in v.into_iter().chain([t.buf, 0, 0, 0]).enumerate() { p.mem.w32(at + i as u32 * 4, v) }
    0
}
fn seek(p: &mut Psp) -> u32 {
    let (n, bytes, mem) = (p.a(1), p.a(2), p.mem.clone());
    let Some(t) = tune(p) else { return BAD_ID };
    t.pos = n.min(t.total);
    if !t.whole {
        t.front = t.block(t.pos).saturating_sub(1);
        t.fetch = t.data[0] + t.front * t.frame;
        t.queue.clear();
        let d = mem.take(t.buf, bytes.min(t.room) as usize);
        t.receive(&d);
    }
    0
}

pub fn table(v: &mut Vec<(&'static str, Call)>) {
    add!(v:
        "sceAtracSetDataAndGetID" => |p| fresh(p, p.a(1), false), "sceAtracSetHalfwayBufferAndGetID" => |p| fresh(p, p.a(2), false),
        "sceAtracSetMOutDataAndGetID" => |p| fresh(p, p.a(1), true), "sceAtracSetMOutHalfwayBufferAndGetID" => |p| fresh(p, p.a(2), true),
        "sceAtracSetData" => |p| load(p, p.a(0) as usize, p.a(1), p.a(2), p.a(2), false), "sceAtracSetHalfwayBuffer" => |p| load(p, p.a(0) as usize, p.a(1), p.a(2), p.a(3), false),
        "sceAtracSetMOutData" => |p| load(p, p.a(0) as usize, p.a(1), p.a(2), p.a(2), true), "sceAtracSetMOutHalfwayBuffer" => |p| load(p, p.a(0) as usize, p.a(1), p.a(2), p.a(3), true),
        "sceAtracGetAtracID" => |p| reserve(p).map_or(NO_ROOM, |i| i as u32),
        "sceAtracReleaseAtracID" => |p| match tune(p) { Some(t) => { *t = Tune::default(); 0 } None => BAD_ID },
        "sceAtracDecodeData" => decode,
        "sceAtracGetRemainFrame" => |p| { let Some(v) = tune(p).map(|t| t.stock()) else { return BAD_ID }; give(p, 1, v); 0 },
        "sceAtracGetStreamDataInfo" => |p| { let Some(v) = tune(p).map(|t| [t.buf, t.wants(), if t.wants() > 0 { t.fetch } else { 0 }]) else { return BAD_ID }; for (i, v) in v.into_iter().enumerate() { give(p, i + 1, v) } 0 },
        "sceAtracAddStreamData" => |p| { let (n, mem) = (p.a(1), p.mem.clone()); let Some(t) = tune(p) else { return BAD_ID }; let d = mem.take(t.buf, n.min(t.wants()) as usize); t.receive(&d); 0 },
        "sceAtracGetSecondBufferInfo" => |p| { give(p, 1, 0); give(p, 2, 0); 0x8063_0022 }, "sceAtracSetSecondBuffer" => |_| 0, "sceAtracIsSecondBufferNeeded" => |_| 0, "sceAtracReinit" => |_| 0,
        "sceAtracGetNextDecodePosition" => |p| { let Some(v) = tune(p).map(|t| [t.pos, t.total]) else { return BAD_ID }; if v[0] >= v[1] { return OVER } give(p, 1, v[0]); 0 },
        "sceAtracGetSoundSample" => |p| { let Some(v) = tune(p).map(|t| if t.loops() { [t.total - 1, t.looped[0], t.looped[1]] } else { [t.total.saturating_sub(1), !0, !0] }) else { return BAD_ID }; for (i, v) in v.into_iter().enumerate() { give(p, i + 1, v) } 0 },
        "sceAtracGetNextSample" => |p| { let Some(v) = tune(p).map(|t| t.coming()) else { return BAD_ID }; give(p, 1, v); 0 },
        "sceAtracGetMaxSample" => |p| { let Some(v) = tune(p).map(|t| t.step) else { return BAD_ID }; give(p, 1, v); 0 },
        "sceAtracGetChannel" => |p| { let Some(v) = tune(p).map(|t| t.voices) else { return BAD_ID }; give(p, 1, v); 0 },
        "sceAtracGetOutputChannel" => |p| { let Some(v) = tune(p).map(|t| if t.mono { 1 } else { 2 }) else { return BAD_ID }; give(p, 1, v); 0 },
        "sceAtracGetBitrate" => |p| { let Some(v) = tune(p).map(|t| t.frame * 8 * t.rate / t.step / 1000) else { return BAD_ID }; give(p, 1, v); 0 },
        "sceAtracSetLoopNum" => |p| { let n = p.a(1); let Some(t) = tune(p) else { return BAD_ID }; t.turns = [n; 2]; t.wrap(); 0 },
        "sceAtracGetLoopStatus" => |p| { let Some(v) = tune(p).map(|t| [t.turns[0], t.loops() as u32]) else { return BAD_ID }; give(p, 1, v[0]); give(p, 2, v[1]); 0 },
        "sceAtracGetInternalErrorInfo" => |p| { give(p, 1, 0); 0 },
        "sceAtracResetPlayPosition" => seek, "sceAtracGetBufferInfoForResetting" => resume, "sceAtracGetBufferInfoForReseting" => resume,
    );
}

/// Le son d'un film : des blocs qui se suivent.
#[derive(Default)]
pub struct Track { decoder: Option<(u32, usize, Decoder)> }
impl Track {
    /// Un bloc avec son en-tête, vers des sons à deux voies.
    pub fn play(&mut self, d: &[u8]) -> Vec<u8> {
        let (voices, d) = (if d[2] >> 2 & 7 == 1 { 1 } else { 2 }, &d[8..]);
        if self.decoder.as_ref().is_none_or(|x| (x.0, x.1) != (voices, d.len())) {
            self.decoder = Decoder::new(true, voices, d.len() as u32, false).map(|x| (voices, d.len(), x));
        }
        let mut out = vec![0; 2048 * voices as usize];
        if let Some(x) = &mut self.decoder { x.2.run(d, &mut out) }
        if voices == 1 { out = out.iter().flat_map(|s| [*s, *s]).collect() }
        out.iter().flat_map(|s| s.to_le_bytes()).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mem::Mem;

    /// Un fichier de vingt blocs vides, avec une boucle du son 3 000 au son 30 000.
    fn file() -> Vec<u8> {
        let mut d = b"RIFF\0\0\0\0WAVEfmt ".to_vec();
        d.extend([32, 0, 0, 0, 0xFE, 0xFF, 2, 0, 0x44, 0xAC, 0, 0, 0, 0, 0, 0, 0x78, 1]);
        d.extend([0; 18]);
        d.extend(b"fact");
        for v in [12u32, 36_000, 0, 1000] { d.extend(v.to_le_bytes()) }
        d.extend(b"smpl");
        d.extend(60u32.to_le_bytes());
        for i in 0..15 { d.extend([0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 4000, 31_000, 0, 0u32][i].to_le_bytes()) }
        d.extend(b"data");
        d.extend((20 * 0x178u32).to_le_bytes());
        for i in 0..20 { d.extend([i as u8; 0x178]) }
        d
    }

    #[test]
    fn streams_as_it_plays_whole() {
        const AT: u32 = 0x0880_0000;
        let (m, f) = (Mem::new(), file());
        m.put(AT, &f);
        let (mut a, mut b) = (Tune::default(), Tune::default());
        a.read(&m, AT, f.len() as u32, f.len() as u32);
        assert!(a.whole && a.loops());
        assert_eq!((a.total, a.skip, a.looped), (36_000, 1368, [3000, 30_000]));
        let (buf, room) = (AT + 0x10_0000, 0x800);
        m.put(buf, &f[..room as usize]);
        b.read(&m, buf, room, room);
        assert!(!b.whole);
        (a.turns, b.turns) = ([2; 2], [2; 2]);
        let mut heard = 0;
        loop {
            let n = b.wants();
            if n > 0 { m.put(buf, &f[b.fetch as usize..][..n as usize]); let d = m.take(buf, n as usize); b.receive(&d) }
            let (x, y) = (a.play(&m), b.play(&m));
            assert_eq!((x.as_ref().map(|v| v.len()), a.pos), (y.as_ref().map(|v| v.len()), b.pos));
            match x { Ok(v) => heard += v.len() / 2, Err(e) => { assert_eq!(e, OVER); break } }
        }
        assert_eq!(heard, 36_000 + 2 * 27_001);
    }
}
