//! Le son : les voies que les jeux remplissent, et l'instrument à trente-deux voix.

use crate::hle::add;
use crate::kernel::*;
use crate::mem::Mem;
use emu_core::{Persist, StateIo, persist};

pub const RATE: u64 = 44_100;

#[derive(Clone, Copy, Default)]
pub struct Channel { used: bool, samples: u32, mono: bool, vol: [u32; 2], rate: u32, end: u64 }
persist!(Channel { used, samples, mono, vol, rate, end });

#[derive(Clone)]
pub struct Sound {
    /// 0 à 7 : voies ordinaires ; 8 : la voie de sortie unique.
    ch: [Channel; 9],
    /// Ce qui sera joué, à partir du son numéro `base`.
    line: Vec<[f32; 2]>, base: u64,
    voices: Vec<Voice>, grain: u32, ended: u32, paused: u32, noise: u32,
}
impl Default for Sound {
    fn default() -> Self { Self { ch: [Channel::default(); 9], line: vec![], base: 0, voices: vec![Voice::default(); 32], grain: 256, ended: !0, paused: 0, noise: 1 } }
}
impl Persist for Sound {
    fn persist(&mut self, s: &mut StateIo) {
        self.ch.persist(s); self.base.persist(s); self.voices.persist(s); self.grain.persist(s); self.ended.persist(s); self.paused.persist(s); self.noise.persist(s);
        list(&mut self.line, s);
    }
}

#[derive(Clone, Copy, Default)]
struct Voice {
    kind: u32, at: u32, size: u32, looped: bool, pitch: u32, vol: [i32; 2],
    on: bool, pos: u32, from: u32, frac: u32, buf: [i16; 30], left: u32, h1: i32, h2: i32, start: u32,
    phase: u32, height: i64, rate: [u32; 4], curve: [u32; 4], level: i64,
}
persist!(Voice { kind, at, size, looped, pitch, vol, on, pos, from, frac, buf, left, h1, h2, start, phase, height, rate, curve, level });
const TOP: i64 = 0x4000_0000;

impl Voice {
    fn key_on(&mut self) { (self.on, self.pos, self.start, self.frac, self.left, self.h1, self.h2, self.phase, self.height, self.from) = (true, 0, 0, 0, 0, 0, 0, 0, 0, 0) }
    /// Les 28 sons suivants, après les deux derniers de la fois d'avant. Faux à la fin.
    fn refill(&mut self, m: &Mem) -> bool {
        (self.buf[0], self.buf[1]) = (self.buf[28], self.buf[29]);
        if self.kind == 1 {
            for i in 0..28 {
                if self.pos * 2 >= self.size { if self.looped && self.size > 0 { self.pos = self.from } else { self.buf[2 + i as usize..].fill(0); if i == 0 { return false } break } }
                self.buf[2 + i as usize] = m.r16(self.at + self.pos * 2) as i16;
                self.pos += 1;
            }
            return true;
        }
        if self.pos + 16 > self.size { return false }
        let a = self.at + self.pos;
        let (h, flag) = (m.r8(a), m.r8(a + 1));
        if flag == 7 { return false }
        if flag & 4 != 0 { self.start = self.pos }
        const F: [[i32; 2]; 8] = [[0, 0], [60, 0], [115, -52], [98, -55], [122, -60], [0, 0], [0, 0], [0, 0]];
        let (shift, f) = (h as u32 & 15, F[(h >> 4 & 7) as usize]);
        for i in 0..28 {
            let n = m.r8(a + 2 + i / 2) >> (i % 2 * 4) & 15;
            let v = ((((n as i32) << 28 >> 16) >> shift) + (self.h1 * f[0] + self.h2 * f[1] >> 6)).clamp(-32768, 32767);
            (self.h2, self.h1) = (self.h1, v);
            self.buf[2 + i as usize] = v as i16;
        }
        self.pos += 16;
        if flag == 1 || flag == 3 && !self.looped { self.pos = self.size } else if flag == 3 { self.pos = self.start }
        true
    }
    fn envelope(&mut self) {
        let k = self.phase.min(3) as usize;
        let (r, h) = (self.rate[k] as i64, self.height);
        self.height = match self.curve[k] {
            0 => h + r,
            1 => h - r,
            2 => h + if h < TOP * 3 / 4 { r } else { r / 4 },
            3 => h - (h * r >> 32) - 1,
            4 => h + ((TOP - h) * r >> 32) + 1,
            _ => r,
        };
        match self.phase {
            0 => if self.height >= TOP || self.curve[0] == 5 { self.height = self.height.min(TOP); self.phase = 1 },
            1 => if self.height <= self.level { self.height = self.level.min(TOP); self.phase = 2 },
            _ => if self.height <= 0 { self.height = 0; self.on = false },
        }
        self.height = self.height.clamp(0, TOP);
    }
    fn simple(&mut self, a: u32, b: u32) {
        let rate = |n: u32| { let n = n & 127; if n == 127 { 0 } else { ((7 - (n & 3)) << 26 >> (n >> 2)).max(1) } };
        let steep = |n: u32| if n == 0 { 0x7FFF_FFFF } else { 0x8000_0000 >> n };
        self.rate = [rate(a >> 8), steep(a >> 4 & 15), rate(b >> 6), if b & 0x20 != 0 { steep(b & 31) } else if b & 31 == 31 { 0 } else { 0x4000_0000 >> (b & 31) }];
        self.curve = [if a & 0x8000 != 0 { 2 } else { 0 }, 3, match b >> 13 & 7 { 0 => 0, 2 | 3 => 1, 4 | 5 => 2, 6 | 7 => 3, _ => 0 }, if b & 0x20 != 0 { 3 } else { 1 }];
        self.level = (((a & 15) + 1) as i64) << 26;
    }
}

impl Sound {
    fn now(now: u64) -> u64 { now as u128 as u64 / 1000 * RATE / (MHZ * 1000) }
    /// Ajoute un tampon à la suite de la voie ; rend l'instant où le précédent finit.
    fn play(&mut self, m: &Mem, now: u64, c: usize, at: u32, vol: [u32; 2]) -> u64 {
        let t = Self::now(now);
        let ch = &mut self.ch[c];
        let (start, rate) = (ch.end.max(t).max(self.base), if ch.rate == 0 { RATE } else { ch.rate as u64 });
        let n = ch.samples as u64 * RATE / rate;
        ch.end = start + n;
        if at != 0 {
            let from = (start - self.base) as usize;
            if self.line.len() < from + n as usize { self.line.resize(from + n as usize, [0.0; 2]) }
            let v = vol.map(|v| v.min(0xFFFF) as f32 / (32768.0 * 32768.0));
            for i in 0..n {
                let k = (i * rate / RATE) as u32;
                let s = if ch.mono { [m.r16(at + k * 2) as i16; 2] } else { [m.r16(at + k * 4) as i16, m.r16(at + k * 4 + 2) as i16] };
                let o = &mut self.line[from + i as usize];
                (o[0], o[1]) = (o[0] + s[0] as f32 * v[0], o[1] + s[1] as f32 * v[1]);
            }
        }
        start
    }
    pub fn listen(&mut self, now: u64, out: &mut Vec<[f32; 2]>) {
        let n = Self::now(now).saturating_sub(self.base) as usize;
        let k = n.min(self.line.len());
        out.extend(self.line.drain(..k).map(|s| s.map(|v| v.clamp(-1.0, 1.0))));
        out.resize(out.len() + n - k, [0.0; 2]);
        self.base += n as u64;
    }
    fn mix(&mut self, m: &Mem) -> Vec<[i32; 2]> {
        let mut out = vec![[0i32; 2]; self.grain as usize];
        for (n, v) in self.voices.iter_mut().enumerate() {
            if !v.on || self.paused >> n & 1 != 0 { continue }
            for o in &mut out {
                if v.kind == 2 {
                    self.noise = self.noise.wrapping_mul(0x41C6_4E6D).wrapping_add(12345);
                    v.buf[2] = (self.noise >> 16) as i16;
                } else {
                    while v.left == 0 || v.frac >> 12 >= 28 {
                        if v.left != 0 { v.frac -= 28 << 12 }
                        if !v.refill(m) { v.on = false; break }
                        v.left = 1;
                    }
                    if !v.on { break }
                }
                let k = (v.frac >> 12) as usize;
                let (a, b, f) = (v.buf[k + 1] as i32, v.buf[k + 2] as i32, (v.frac & 0xFFF) as i32);
                let s = if v.kind == 2 { v.buf[2] as i32 } else { a + ((b - a) * f >> 12) };
                v.envelope();
                let s = s * (v.height >> 15) as i32 >> 15;
                (o[0], o[1]) = (o[0] + (s * v.vol[0] >> 12), o[1] + (s * v.vol[1] >> 12));
                v.frac += v.pitch;
                if !v.on { break }
            }
            if !v.on { self.ended |= 1 << n }
        }
        out
    }
}

/// Fait patienter la tâche jusqu'à ce que son tampon précédent soit fini.
fn output(p: &mut Psp, c: usize, at: u32, vol: [u32; 2], wait: bool) -> u32 {
    if c >= 9 || !p.snd.ch[c].used { return 0x8026_0003 }
    let t = Sound::now(p.now);
    if !wait && p.snd.ch[c].end > t { return 0x8026_0002 }
    let (n, start) = (p.snd.ch[c].samples, p.snd.play(&p.mem, p.now, c, at, vol));
    if wait && start > t { p.sleep((start - t) * 1_000_000 / RATE + 1, false); }
    n
}
fn voice(p: &mut Psp) -> Option<&mut Voice> { let i = p.a(1) as usize; p.snd.voices.get_mut(i) }

fn atrac(p: &mut Psp, at: u32, size: u32, id: Option<u32>) -> u32 {
    // a : total de sons, b : sons par bloc, c : position, d : tours ; data : octets par bloc, taille, débit, voies, début de boucle, fin.
    let (m, mut i) = (&p.mem, 12);
    let (mut total, mut size_data, mut frame, mut codec, mut chans, mut rate, mut lo) = (0, 0, 0x178, 0xFFFE, 2, 132, [0, 0]);
    if m.r32(at) == 0x4646_4952 {
        while i + 8 <= size.max(64) {
            let (k, n) = (m.r32(at + i), m.r32(at + i + 4));
            let b = at + i + 8;
            match k {
                0x2074_6D66 => { codec = m.r16(b) as u32; chans = m.r16(b + 2) as u32; rate = m.r32(b + 8) * 8 / 1000; frame = m.r16(b + 12) as u32 }
                0x7463_6166 => total = m.r32(b),
                0x6C70_6D73 => if m.r32(b + 28) > 0 { lo = [m.r32(b + 44), m.r32(b + 48)] },
                0x6174_6164 => { size_data = n; break }
                _ => {}
            }
            i += 8 + n + (n & 1);
        }
    }
    let step = if codec == 0x270 { 1024 } else { 2048 };
    if total == 0 { total = size_data / frame.max(1) * step }
    let data = vec![frame, size_data, rate, chans, lo[0], lo[1], size, i + 8];
    match id {
        Some(id) => match p.obj(id, Kind::Atrac) { Some(o) => { (o.a, o.b, o.c, o.data) = (total, step, 0, data); 0 } None => 0x8063_0005 },
        None => {
            let slot = (0..6).find(|n| !p.objs.iter().any(|o| o.kind == Kind::Atrac && o.uid == *n)).unwrap_or(5);
            p.objs.retain(|o| o.kind != Kind::Atrac || o.uid != slot);
            p.objs.push(Obj { uid: slot, kind: Kind::Atrac, a: total, b: step, data, ..Default::default() });
            slot
        }
    }
}
fn decode(p: &mut Psp) -> u32 {
    let (id, out, n, end, left) = (p.a(0), p.a(1), p.a(2), p.a(3), p.a(4));
    let Some(o) = p.obj(id, Kind::Atrac) else { return 0x8063_0005 };
    let k = o.b.min(o.a.saturating_sub(o.c));
    o.c += k;
    let mut done = o.c >= o.a;
    if done && o.d != 0 { if o.d as i32 > 0 { o.d -= 1 } o.c = o.data[4].min(o.a); done = false }
    // La musique compressée n'est pas encore décodée : elle avance, en silence.
    if out != 0 { p.mem.fill(out, 0, k as usize * 4) }
    if n != 0 { p.mem.w32(n, k) }
    if end != 0 { p.mem.w32(end, done as u32) }
    if left != 0 { p.mem.w32(left, !0) }
    if k == 0 { 0x8063_0024 } else { 0 }
}

pub fn table(v: &mut Vec<(&'static str, Call)>) {
    add!(v:
        "sceAudioChReserve" => |p| {
            let (c, n, f) = (p.a(0) as i32, p.a(1), p.a(2));
            let c = if c < 0 { match (0..8).rev().find(|i| !p.snd.ch[*i].used) { Some(c) => c, None => return 0x8026_0005 } } else { (c as usize).min(7) };
            p.snd.ch[c] = Channel { used: true, samples: n, mono: f == 0x10, vol: [0x8000; 2], ..Default::default() };
            c as u32
        },
        "sceAudioChRelease" => |p| { let c = (p.a(0) as usize).min(8); p.snd.ch[c].used = false; 0 },
        "sceAudioSetChannelDataLen" => |p| { let (c, n) = ((p.a(0) as usize).min(8), p.a(1)); p.snd.ch[c].samples = n; 0 },
        "sceAudioChangeChannelConfig" => |p| { let (c, f) = ((p.a(0) as usize).min(8), p.a(1)); p.snd.ch[c].mono = f == 0x10; 0 },
        "sceAudioChangeChannelVolume" => |p| { let (c, v) = ((p.a(0) as usize).min(8), [p.a(1), p.a(2)]); p.snd.ch[c].vol = v; 0 },
        "sceAudioGetChannelRestLength" => |p| { let (c, t) = ((p.a(0) as usize).min(8), Sound::now(p.now)); p.snd.ch[c].end.saturating_sub(t) as u32 },
        "sceAudioGetChannelRestLen" => |p| { let (c, t) = ((p.a(0) as usize).min(8), Sound::now(p.now)); p.snd.ch[c].end.saturating_sub(t) as u32 },
        "sceAudioOutput" => |p| output(p, p.a(0) as usize, p.a(2), [p.a(1); 2], false), "sceAudioOutputBlocking" => |p| output(p, p.a(0) as usize, p.a(2), [p.a(1); 2], true),
        "sceAudioOutputPanned" => |p| output(p, p.a(0) as usize, p.a(3), [p.a(1), p.a(2)], false), "sceAudioOutputPannedBlocking" => |p| output(p, p.a(0) as usize, p.a(3), [p.a(1), p.a(2)], true),
        "sceAudioOutput2Reserve" => |p| { p.snd.ch[8] = Channel { used: true, samples: p.a(0), ..Default::default() }; 0 },
        "sceAudioOutput2Release" => |p| { p.snd.ch[8].used = false; 0 }, "sceAudioOutput2ChangeLength" => |p| { p.snd.ch[8].samples = p.a(0); 0 },
        "sceAudioOutput2OutputBlocking" => |p| output(p, 8, p.a(1), [p.a(0); 2], true),
        "sceAudioOutput2GetRestSample" => |p| { let t = Sound::now(p.now); p.snd.ch[8].end.saturating_sub(t) as u32 },
        "sceAudioSRCChReserve" => |p| { p.snd.ch[8] = Channel { used: true, samples: p.a(0), rate: p.a(1), ..Default::default() }; 0 },
        "sceAudioSRCChRelease" => |p| { p.snd.ch[8].used = false; 0 }, "sceAudioSRCOutputBlocking" => |p| output(p, 8, p.a(1), [p.a(0); 2], true),
        "__sceSasInit" => |p| { let n = p.a(1); p.snd.grain = if n == 0 { 256 } else { n.min(2048) }; p.snd.voices.fill(Voice::default()); (p.snd.ended, p.snd.paused) = (!0, 0); 0 },
        "__sceSasSetGrain" => |p| { p.snd.grain = p.a(1).clamp(64, 2048); 0 }, "__sceSasGetGrain" => |p| p.snd.grain,
        "__sceSasSetOutputmode" => |_| 0, "__sceSasGetOutputmode" => |_| 0,
        "__sceSasSetVoice" => |p| { let (a, n, l) = (p.a(2), p.a(3), p.a(4)); voice(p).map(|v| { (v.kind, v.at, v.size, v.looped) = (0, a, n, l != 0) }); 0 },
        "__sceSasSetVoicePCM" => |p| { let (a, n, l) = (p.a(2), p.a(3), p.a(4)); voice(p).map(|v| { (v.kind, v.at, v.size, v.looped, v.from) = (1, a, n * 2, l as i32 >= 0, if l as i32 >= 0 { l } else { 0 }) }); 0 },
        "__sceSasSetPitch" => |p| { let n = p.a(2).min(0x4000); voice(p).map(|v| v.pitch = n); 0 },
        "__sceSasSetVolume" => |p| { let l = [p.a(2) as i32, p.a(3) as i32]; voice(p).map(|v| v.vol = l.map(|x| x.clamp(-0x1000, 0x1000))); 0 },
        "__sceSasSetKeyOn" => |p| { let i = p.a(1); voice(p).map(Voice::key_on); p.snd.ended &= !1u32.checked_shl(i).unwrap_or(0); 0 },
        "__sceSasSetKeyOff" => |p| { voice(p).map(|v| v.phase = 3); 0 },
        "__sceSasSetADSR" => |p| { let (f, r) = (p.a(2), [p.a(3), p.a(4), p.a(5), p.a(6)]); voice(p).map(|v| for i in 0..4 { if f >> i & 1 != 0 { v.rate[i] = r[i] } }); 0 },
        "__sceSasSetADSRmode" => |p| { let (f, r) = (p.a(2), [p.a(3), p.a(4), p.a(5), p.a(6)]); voice(p).map(|v| for i in 0..4 { if f >> i & 1 != 0 { v.curve[i] = r[i] } }); 0 },
        "__sceSasSetSL" => |p| { let n = p.a(2) as i64; voice(p).map(|v| v.level = n); 0 },
        "__sceSasSetSimpleADSR" => |p| { let (a, b) = (p.a(2), p.a(3)); voice(p).map(|v| v.simple(a & 0xFFFF, b & 0xFFFF)); 0 },
        "__sceSasSetNoise" => |p| { voice(p).map(|v| v.kind = 2); 0 },
        "__sceSasSetPause" => |p| { let (b, on) = (p.a(1), p.a(2)); if on != 0 { p.snd.paused |= b } else { p.snd.paused &= !b } 0 }, "__sceSasGetPauseFlag" => |p| p.snd.paused,
        "__sceSasGetEndFlag" => |p| p.snd.ended,
        "__sceSasGetEnvelopeHeight" => |p| voice(p).map_or(0, |v| v.height as u32),
        "__sceSasGetAllEnvelopeHeights" => |p| { for i in 0..32 { p.mem.w32(p.a(1) + i * 4, p.snd.voices[i as usize].height as u32) } 0 },
        "__sceSasRevType" => |_| 0, "__sceSasRevParam" => |_| 0, "__sceSasRevEVOL" => |_| 0, "__sceSasRevVON" => |_| 0,
        "__sceSasCore" => |p| { let at = p.a(1); let o = p.snd.mix(&p.mem); for (i, s) in o.iter().enumerate() { for k in 0..2 { p.mem.w16(at + i as u32 * 4 + k * 2, s[k as usize].clamp(-32768, 32767) as i16 as u16) } } p.sleep(180, false) },
        "__sceSasCoreWithMix" => |p| {
            let (at, vol) = (p.a(1), [p.a(2) as i32, p.a(3) as i32]);
            let o = p.snd.mix(&p.mem);
            for (i, s) in o.iter().enumerate() { for k in 0..2 { let a = at + i as u32 * 4 + k * 2; let v = (p.mem.r16(a) as i16 as i32 * vol[k as usize] >> 12) + s[k as usize]; p.mem.w16(a, v.clamp(-32768, 32767) as i16 as u16) } }
            // Laisse la main aux autres tâches, comme la vraie puce pendant qu'elle travaille.
            p.sleep(180, false)
        },
        "sceAtracSetDataAndGetID" => |p| atrac(p, p.a(0), p.a(1), None), "sceAtracSetHalfwayBufferAndGetID" => |p| atrac(p, p.a(0), p.a(1), None),
        "sceAtracSetData" => |p| atrac(p, p.a(1), p.a(2), Some(p.a(0))), "sceAtracSetHalfwayBuffer" => |p| atrac(p, p.a(1), p.a(2), Some(p.a(0))),
        "sceAtracGetAtracID" => |p| { let slot = (0..6).find(|n| !p.objs.iter().any(|o| o.kind == Kind::Atrac && o.uid == *n)); let Some(uid) = slot else { return 0x8063_0003 }; p.objs.push(Obj { uid, kind: Kind::Atrac, b: 2048, data: vec![0x178, 0, 132, 2, 0, 0, 0, 0], ..Default::default() }); uid },
        "sceAtracReleaseAtracID" => |p| { let u = p.a(0); p.objs.retain(|o| o.kind != Kind::Atrac || o.uid != u); 0 },
        "sceAtracDecodeData" => decode,
        "sceAtracGetRemainFrame" => |p| { p.mem.w32(p.a(1), !0); 0 },
        "sceAtracGetStreamDataInfo" => |p| { for i in 1..4 { p.mem.w32(p.a(i), 0) } 0 }, "sceAtracAddStreamData" => |_| 0,
        "sceAtracGetSecondBufferInfo" => |p| { p.mem.w32(p.a(1), 0); p.mem.w32(p.a(2), 0); 0x8063_0022 }, "sceAtracSetSecondBuffer" => |_| 0, "sceAtracIsSecondBufferNeeded" => |_| 0, "sceAtracReinit" => |_| 0,
        "sceAtracGetNextDecodePosition" => |p| { let v = p.obj(p.a(0), Kind::Atrac).map_or(0, |o| o.c); p.mem.w32(p.a(1), v); 0 },
        "sceAtracGetSoundSample" => |p| { let v = p.obj(p.a(0), Kind::Atrac).map_or([0, 0, 0], |o| [o.a.saturating_sub(1), o.data[4], o.data[5]]); p.mem.w32(p.a(1), v[0]); let l = v[2] > 0; if p.a(2) != 0 { p.mem.w32(p.a(2), if l { v[1] } else { !0 }) } if p.a(3) != 0 { p.mem.w32(p.a(3), if l { v[2] } else { !0 }) } 0 },
        "sceAtracGetNextSample" => |p| { let v = p.obj(p.a(0), Kind::Atrac).map_or(0, |o| o.b.min(o.a.saturating_sub(o.c))); p.mem.w32(p.a(1), v); 0 },
        "sceAtracGetMaxSample" => |p| { let v = p.obj(p.a(0), Kind::Atrac).map_or(2048, |o| o.b); p.mem.w32(p.a(1), v); 0 },
        "sceAtracGetChannel" => |p| { p.mem.w32(p.a(1), 2); 0 }, "sceAtracGetOutputChannel" => |p| { p.mem.w32(p.a(1), 2); 0 },
        "sceAtracGetBitrate" => |p| { let v = p.obj(p.a(0), Kind::Atrac).map_or(132, |o| o.data[2]); p.mem.w32(p.a(1), v); 0 },
        "sceAtracSetLoopNum" => |p| { let n = p.a(1); p.obj(p.a(0), Kind::Atrac).map(|o| o.d = n); 0 },
        "sceAtracGetLoopStatus" => |p| { let v = p.obj(p.a(0), Kind::Atrac).map_or(0, |o| o.d); if p.a(1) != 0 { p.mem.w32(p.a(1), v) } if p.a(2) != 0 { p.mem.w32(p.a(2), (v != 0) as u32) } 0 },
        "sceAtracGetInternalErrorInfo" => |p| { p.mem.w32(p.a(1), 0); 0 },
        "sceAtracResetPlayPosition" => |p| { let n = p.a(1); p.obj(p.a(0), Kind::Atrac).map(|o| o.c = n.min(o.a)); 0 },
        "sceAtracGetBufferInfoForResetting" => |p| { p.mem.fill(p.a(2), 0, 32); 0 }, "sceAtracGetBufferInfoForReseting" => |p| { p.mem.fill(p.a(2), 0, 32); 0 },
    );
}
