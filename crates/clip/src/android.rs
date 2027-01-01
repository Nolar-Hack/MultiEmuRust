//! Les encodeurs d'Android (MediaCodec), par leur interface native.

use crate::Packet;
use std::ffi::{CStr, c_char, c_void};

#[cfg(test)]
pub const PRESENT: bool = false;
/// Échantillons que l'encodeur de son ajoute au début.
pub const AHEAD: usize = 1600;

#[repr(C)]
#[derive(Default)]
struct Info { offset: i32, size: i32, time: i64, flags: u32 }
const KEY: u32 = 1;
const HEAD: u32 = 2;
const END: u32 = 4;
/// NV12.
const SEMI_PLANAR: i32 = 21;

#[link(name = "mediandk")]
unsafe extern "C" {
    fn AMediaCodec_createEncoderByType(mime: *const c_char) -> *mut c_void;
    fn AMediaCodec_configure(c: *mut c_void, f: *const c_void, surface: *mut c_void, crypto: *mut c_void, flags: u32) -> i32;
    fn AMediaCodec_start(c: *mut c_void) -> i32;
    fn AMediaCodec_stop(c: *mut c_void) -> i32;
    fn AMediaCodec_delete(c: *mut c_void) -> i32;
    fn AMediaCodec_getInputBuffer(c: *mut c_void, i: usize, size: *mut usize) -> *mut u8;
    fn AMediaCodec_getOutputBuffer(c: *mut c_void, i: usize, size: *mut usize) -> *mut u8;
    fn AMediaCodec_dequeueInputBuffer(c: *mut c_void, wait: i64) -> isize;
    fn AMediaCodec_queueInputBuffer(c: *mut c_void, i: usize, offset: i64, size: usize, time: u64, flags: u32) -> i32;
    fn AMediaCodec_dequeueOutputBuffer(c: *mut c_void, info: *mut Info, wait: i64) -> isize;
    fn AMediaCodec_releaseOutputBuffer(c: *mut c_void, i: usize, render: bool) -> i32;
    fn AMediaCodec_getInputFormat(c: *mut c_void) -> *mut c_void;
    fn AMediaCodec_setParameters(c: *mut c_void, f: *const c_void) -> i32;
    fn AMediaFormat_new() -> *mut c_void;
    fn AMediaFormat_delete(f: *mut c_void) -> i32;
    fn AMediaFormat_setInt32(f: *mut c_void, name: *const c_char, v: i32);
    fn AMediaFormat_setString(f: *mut c_void, name: *const c_char, v: *const c_char);
    fn AMediaFormat_getInt32(f: *mut c_void, name: *const c_char, v: *mut i32) -> bool;
}

/// Ce fil peut attendre : il passe après le jeu, et sur les petits cœurs, qui consomment le moins.
pub fn settle() {
    unsafe extern "C" {
        fn setpriority(which: i32, who: u32, nice: i32) -> i32;
        fn sched_setaffinity(who: i32, size: usize, set: *const u64) -> i32;
    }
    let speed = |n: usize| std::fs::read_to_string(format!("/sys/devices/system/cpu/cpu{n}/cpufreq/cpuinfo_max_freq")).ok()?.trim().parse::<u64>().ok();
    let all: Vec<(usize, u64)> = (0..64).map_while(|n| Some((n, speed(n)?))).collect();
    let least = all.iter().map(|c| c.1).min().unwrap_or(0);
    let small = all.iter().filter(|c| c.1 == least).fold(0u64, |m, c| m | 1 << c.0);
    // SAFETY : zéro désigne ce fil ; l'ensemble est lu avant le retour. Un refus ne change rien.
    unsafe {
        setpriority(0, 0, 5);
        // Un seul petit cœur ne suffirait pas.
        if small.count_ones() >= 2 { sched_setaffinity(0, 8, &small); }
    }
}

struct Format(*mut c_void);
impl Format {
    fn new(list: &[(&CStr, i32)]) -> Self {
        // SAFETY : un objet neuf ; les noms sont copiés.
        unsafe {
            let f = AMediaFormat_new();
            for (k, v) in list { AMediaFormat_setInt32(f, k.as_ptr(), *v) }
            Self(f)
        }
    }
    fn get(&self, name: &CStr) -> Option<i32> {
        let mut v = 0;
        // SAFETY : l'objet est vivant, `v` reçoit un nombre.
        (!self.0.is_null() && unsafe { AMediaFormat_getInt32(self.0, name.as_ptr(), &mut v) }).then_some(v)
    }
}
impl Drop for Format {
    // SAFETY : à nous, rendu une seule fois.
    fn drop(&mut self) { if !self.0.is_null() { unsafe { AMediaFormat_delete(self.0); } } }
}

struct Machine(*mut c_void);
impl Drop for Machine {
    // SAFETY : à nous, rendu une seule fois ; plus aucun tampon n'est tenu.
    fn drop(&mut self) { unsafe { AMediaCodec_stop(self.0); AMediaCodec_delete(self.0); } }
}

impl Machine {
    fn new(mime: &CStr, list: &[(&CStr, i32)]) -> Result<Self, i32> {
        // SAFETY : chaque objet est vérifié avant de servir ; `Drop` les rend.
        unsafe {
            let c = AMediaCodec_createEncoderByType(mime.as_ptr());
            if c.is_null() { return Err(0) }
            let m = Self(c);
            let f = Format::new(list);
            AMediaFormat_setString(f.0, c"mime".as_ptr(), mime.as_ptr());
            // 1 : on encode.
            for r in [AMediaCodec_configure(c, f.0, std::ptr::null_mut(), std::ptr::null_mut(), 1), AMediaCodec_start(c)] { if r != 0 { return Err(r) } }
            Ok(m)
        }
    }
    /// Faux si aucun tampon ne s'est libéré à temps. `fill` rend le nombre d'octets écrits.
    fn give(&self, time: i64, wait: i64, end: bool, fill: &mut dyn FnMut(&mut [u8]) -> usize) -> Result<bool, i32> {
        // SAFETY : le tampon reste à nous entre sa prise et son envoi.
        unsafe {
            let i = AMediaCodec_dequeueInputBuffer(self.0, wait);
            if i < 0 { return if i == -1 { Ok(false) } else { Err(i as i32) } }
            let mut size = 0;
            let p = AMediaCodec_getInputBuffer(self.0, i as usize, &mut size);
            let n = if p.is_null() { 0 } else { fill(std::slice::from_raw_parts_mut(p, size)) };
            match AMediaCodec_queueInputBuffer(self.0, i as usize, 0, n, time as u64, if end { END } else { 0 }) { 0 => Ok(true), e => Err(e) }
        }
    }
    /// Ce qui est prêt. Le deuxième retour dit si c'est la fin.
    fn take(&self, wait: i64, out: &mut Vec<Packet>) -> Result<bool, i32> {
        loop {
            let mut info = Info::default();
            // SAFETY : idem ; les octets sont copiés avant de rendre le tampon.
            unsafe {
                let i = AMediaCodec_dequeueOutputBuffer(self.0, &mut info, wait);
                match i {
                    // Un nouveau format ou de nouveaux tampons : rien à faire.
                    -2 | -3 => continue,
                    -1 => return Ok(false),
                    i if i < 0 => return Err(i as i32),
                    _ => {}
                }
                let mut size = 0;
                let p = AMediaCodec_getOutputBuffer(self.0, i as usize, &mut size);
                if !p.is_null() && info.size > 0 && info.offset as usize + info.size as usize <= size {
                    let data = std::slice::from_raw_parts(p.add(info.offset as usize), info.size as usize).to_vec();
                    // L'en-tête arrive seul : une taille vide de temps le dit.
                    out.push(Packet { time: if info.flags & HEAD != 0 { -1 } else { info.time }, key: info.flags & KEY != 0, data });
                }
                AMediaCodec_releaseOutputBuffer(self.0, i as usize, false);
                if info.flags & END != 0 { return Ok(true) }
            }
        }
    }
}

fn say(what: &str) -> impl Fn(i32) -> String { move |e| format!("L'appareil n'a pas pu encoder {what} ({e})") }

pub struct Video { m: Machine, stride: usize, rows: usize }

impl Video {
    pub fn new(w: usize, h: usize, fps: f64, rate: u32) -> Result<Self, String> {
        let m = Machine::new(c"video/avc", &[(c"width", w as i32), (c"height", h as i32), (c"color-format", SEMI_PLANAR), (c"bitrate", rate as i32), (c"frame-rate", fps.round() as i32), (c"i-frame-interval", 2),
            // BT.601 réduit, comme les couleurs calculées ; débit variable ; priorité au jeu.
            (c"color-standard", 4), (c"color-range", 2), (c"color-transfer", 3), (c"bitrate-mode", 1), (c"priority", 1)]).map_err(say("l'image"))?;
        // SAFETY : l'encodeur est démarré ; le format rendu est à nous.
        let f = Format(unsafe { AMediaCodec_getInputFormat(m.0) });
        let get = |k: &CStr, least: usize| f.get(k).map_or(least, |v| (v as usize).max(least));
        Ok(Self { stride: get(c"stride", w), rows: get(c"slice-height", h), m })
    }
    pub fn feed(&mut self, time: i64, key: bool, fill: &mut dyn FnMut(&mut [u8], usize, usize), out: &mut Vec<Packet>) -> Result<bool, String> {
        if key {
            let f = Format::new(&[(c"request-sync", 0)]);
            // SAFETY : les deux objets sont vivants.
            unsafe { AMediaCodec_setParameters(self.m.0, f.0); }
        }
        let (stride, rows) = (self.stride, self.rows);
        let taken = self.m.give(time, 8_000, false, &mut |d| { fill(d, stride, rows); (stride * rows * 3 / 2).min(d.len()) }).map_err(say("l'image"))?;
        self.m.take(0, out).map_err(say("l'image"))?;
        Ok(taken)
    }
}

pub fn aac(pcm: &[[i16; 2]], hz: u32, rate: u32) -> Result<Vec<Vec<u8>>, String> {
    let err = say("le son");
    // 2 : AAC-LC.
    let m = Machine::new(c"audio/mp4a-latm", &[(c"sample-rate", hz as i32), (c"channel-count", 2), (c"bitrate", rate as i32), (c"aac-profile", 2), (c"max-input-size", 8192)]).map_err(&err)?;
    let (mut at, mut out, mut late) = (0, vec![], 0);
    loop {
        let end = at >= pcm.len();
        let given = m.give(at as i64 * 1_000_000 / hz as i64, 10_000, end, &mut |d| {
            let part = &pcm[at..(at + (d.len() / 4).min(2048)).min(pcm.len())];
            for (o, s) in d.chunks_exact_mut(2).zip(part.iter().flatten()) { o.copy_from_slice(&s.to_le_bytes()) }
            at += part.len();
            part.len() * 4
        }).map_err(&err)?;
        m.take(0, &mut out).map_err(&err)?;
        late = if given { 0 } else { late + 1 };
        if late > 300 { return Err(err(-1)) }
        if end && given { break }
    }
    while !m.take(1_000_000, &mut out).map_err(&err)? { late += 1; if late > 5 { return Err(err(-1)) } }
    Ok(out.into_iter().filter(|p| p.time >= 0).map(|p| p.data).collect())
}
