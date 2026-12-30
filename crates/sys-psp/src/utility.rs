//! Les fenêtres du système (sauvegardes, messages, clavier) et les films.

use crate::hle::add;
use crate::kernel::*;
use emu_core::persist;

/// Sauvegarde, message, clavier, et les autres, qu'on referme aussitôt.
#[derive(Default)]
pub struct Dialogs { state: [u32; 4], param: [u32; 4], movie: [u32; 12], player: u32, last: u64 }
persist!(Dialogs { state, param, movie, player, last });
impl Dialogs { pub fn tick(&mut self) {} }

fn begin(p: &mut Psp, k: usize) -> u32 { (p.ui.state[k], p.ui.param[k]) = (1, p.a(0)); 0 }
fn status(p: &mut Psp, k: usize) -> u32 {
    let v = p.ui.state[k];
    p.ui.state[k] = match v { 1 => 2, 4 => 0, v => v };
    v
}
fn end(p: &mut Psp, k: usize) -> u32 { if p.ui.state[k] == 3 { p.ui.state[k] = 4 } 0 }
fn update(p: &mut Psp, k: usize) -> u32 {
    if p.ui.state[k] != 2 { return 0 }
    let at = p.ui.param[k];
    match k {
        0 => { let r = savedata(p, at); if p.loud { eprintln!("sauvegarde, sorte {} : {r:X}", p.mem.r32(at + 0x30)) } p.mem.w32(at + 0x1C, r) }
        // Une question reçoit « oui ».
        1 => { if p.loud { eprintln!("message : {}", p.mem.text(at + 0x3C)) } p.mem.w32(at + 0x1C, 0); p.mem.w32(at + 0x240, 1) }
        2 => {
            let d = p.mem.r32(at + 0x34);
            let (from, to, most) = (p.mem.r32(d + 0x20), p.mem.r32(d + 0x28), p.mem.r32(d + 0x24).clamp(1, 128));
            let mut n = 0;
            while from != 0 && n < most - 1 { let c = p.mem.r16(from + n * 2); if c == 0 { break } p.mem.w16(to + n * 2, c); n += 1 }
            if n == 0 { for c in "Hero".encode_utf16().take(most as usize - 1) { p.mem.w16(to + n * 2, c); n += 1 } }
            p.mem.w16(to + n * 2, 0);
            p.mem.w32(d + 0x2C, 2);
            p.mem.w32(at + 0x1C, 0);
        }
        _ => p.mem.w32(at + 0x1C, 1),
    }
    p.ui.state[k] = 3;
    0
}

fn savedata(p: &mut Psp, at: u32) -> u32 {
    let (mode, game, mut name, file) = (p.mem.r32(at + 0x30), p.mem.text(at + 0x3C), p.mem.text(at + 0x4C), p.mem.text(at + 0x64).to_ascii_uppercase());
    let (buf, room, size) = (p.mem.r32(at + 0x74), p.mem.r32(at + 0x78), p.mem.r32(at + 0x7C));
    let head = format!("PSP/SAVEDATA/{game}").to_ascii_uppercase();
    let has = |p: &Psp, n: &str| { let k = format!("{head}{}/", n.to_ascii_uppercase()); p.io.card.keys().any(|x| x.starts_with(&k)) };
    // Une liste d'emplacements : le premier occupé pour lire, le premier libre pour écrire.
    let names = p.mem.r32(at + 0x60);
    if matches!(mode, 4..=6) && names != 0 {
        let all: Vec<String> = (0..64).map(|i| p.mem.text(names + i * 20)).take_while(|n| !n.is_empty()).collect();
        let pick = if mode == 5 { all.iter().find(|n| !has(p, n)).or(all.first()) } else { all.iter().find(|n| has(p, n)) };
        if let Some(n) = pick { name = n.clone(); p.mem.put_text(at + 0x4C, &name, 20) }
    }
    let dir = format!("{head}{}", name.to_ascii_uppercase());
    let path = format!("{dir}/{file}");
    let sizes = |p: &Psp, a: u32, kb: u32| { p.mem.w32(a, kb); p.mem.put_text(a + 4, &format!("{kb} KB"), 8) };
    match mode {
        0 | 2 | 4 | 15 | 16 => {
            if !has(p, &name) { return if mode < 5 { 0x8011_0307 } else { 0x8011_0327 } }
            let Some(d) = p.io.card.get(&path).cloned() else { return if mode < 5 { 0x8011_0307 } else { 0x8011_0329 } };
            let n = d.len().min(room as usize);
            p.mem.put(buf, &d[..n]);
            p.mem.w32(at + 0x7C, n as u32);
            if let Some(s) = p.io.card.get(&format!("{dir}/PARAM.SFO")) { p.mem.put(at + 0x80, &s[..s.len().min(0x504)]) }
        }
        1 | 3 | 5 | 13 | 14 | 17 | 18 => {
            if matches!(mode, 17 | 18) && !has(p, &name) { return 0x8011_0327 }
            let d = p.mem.take(buf, size.min(if room == 0 { size } else { room }) as usize);
            if !file.is_empty() { p.io.card.insert(path, d); }
            let s = p.mem.take(at + 0x80, 0x504);
            p.io.card.insert(format!("{dir}/PARAM.SFO"), s);
            p.io.dirty = true;
        }
        6 | 7 | 9 | 10 => { if !has(p, &name) { return 0x8011_0347 } let k = format!("{dir}/"); p.io.card.retain(|x, _| !x.starts_with(&k)); p.io.dirty = true }
        19..=21 => { if p.io.card.remove(&path).is_none() { return 0x8011_0327 } p.io.dirty = true }
        8 => {
            let (free, data, util) = (p.mem.r32(at + 0x5D0), p.mem.r32(at + 0x5D4), p.mem.r32(at + 0x5D8));
            if free != 0 { p.mem.w32(free, 0x8000); p.mem.w32(free + 4, 0x4000); sizes(p, free + 8, 0x8_0000) }
            if util != 0 { p.mem.w32(util, size.div_ceil(0x8000)); sizes(p, util + 4, size.div_ceil(1024)); sizes(p, util + 16, size.div_ceil(0x8000) * 32) }
            if data != 0 {
                let n = p.mem.text(data + 16);
                if !has(p, &n) { return 0x8011_03C7 }
                p.mem.w32(data + 36, 1); sizes(p, data + 40, 32); sizes(p, data + 52, 32);
            }
        }
        11 => {
            let l = p.mem.r32(at + 0x5F4);
            let (most, to) = (p.mem.r32(l), p.mem.r32(l + 8));
            let mut found: Vec<String> = p.io.card.keys().filter_map(|k| k.strip_prefix(&head)?.split_once('/').map(|x| x.0.to_string())).collect();
            found.dedup();
            // Le nom demandé peut contenir des jokers.
            let star = name.contains(['<', '>', '*', '?']) || name.is_empty();
            found.retain(|n| star || n.eq_ignore_ascii_case(&name));
            for (i, n) in found.iter().take(most as usize).enumerate() { let e = to + i as u32 * 0x48; p.mem.fill(e, 0, 0x48); p.mem.w32(e, 0x11FF); p.mem.put_text(e + 0x34, n, 20) }
            p.mem.w32(l + 4, found.len().min(most as usize) as u32);
        }
        12 => {
            if !has(p, &name) { return 0x8011_0327 }
            let l = p.mem.r32(at + 0x5F8);
            let k = format!("{dir}/");
            let files: Vec<(String, u32)> = p.io.card.iter().filter_map(|(x, d)| Some((x.strip_prefix(&k)?.to_string(), d.len() as u32))).collect();
            let (mut a, mut b) = (0, 0);
            for (n, size) in files {
                let system = n == "PARAM.SFO" || n.ends_with(".PNG");
                let (i, most, to) = if system { (&mut b, p.mem.r32(l + 8), p.mem.r32(l + 32)) } else { (&mut a, p.mem.r32(l), p.mem.r32(l + 24)) };
                if *i < most && to != 0 { let e = to + *i * 0x50; p.mem.fill(e, 0, 0x50); p.mem.w32(e, 0x21FF); p.mem.w32(e + 8, size); p.mem.put_text(e + 0x40, &n, 16) }
                *i += 1;
            }
            for (i, v) in [a, 0, b].into_iter().enumerate() { p.mem.w32(l + 12 + i as u32 * 4, v) }
        }
        22 => {
            let l = p.mem.r32(at + 0x5FC);
            if l != 0 { p.mem.w32(l + 16, 512); p.mem.w32(l + 20, 0x10_0000); sizes(p, l + 24, 0x8_0000); sizes(p, l + 36, 0); sizes(p, l + 48, 0) }
            if !has(p, &name) { return 0x8011_0327 }
        }
        _ => {}
    }
    0
}

fn big(p: &Psp, a: u32) -> u32 { p.mem.r32(a).swap_bytes() }
const NO_DATA: u32 = 0x8061_8001;
/// Films : on ne sait pas encore les montrer. Dix secondes de noir au plus, puis la fin : certains titres de jeu en dépendent.
/// movie : 0 tampon, 1 image en cours, 2 total d'images, 3 son en cours, 4 paquets par image x 256, 5 reste.
fn m_last(p: &Psp) -> bool { p.ui.movie[1] >= p.ui.movie[2] }
fn unit(p: &mut Psp, sound: bool) -> u32 {
    let (au, m) = (p.a(2), &mut p.ui.movie);
    let (k, step) = if sound { (3, 4180) } else { (1, 3003) };
    let ring = m[0];
    let pts = m[k] as u64 * step;
    if pts >= m[2] as u64 * 3003 { if ring != 0 { p.mem.w32(ring + 12, 0) } return NO_DATA }
    if ring != 0 && p.mem.r32(ring + 12) == 0 { return NO_DATA }
    m[k] += 1;
    if !sound {
        m[5] += m[4];
        let n = m[5] >> 8;
        m[5] &= 255;
        if ring != 0 { p.mem.w32(ring + 12, p.mem.r32(ring + 12).saturating_sub(n)) }
    }
    let pts = if !sound && m_last(p) { p.ui.last } else { pts + 90_000 };
    for i in 0..2 { p.mem.w32(au + i * 8, (pts >> 32) as u32); p.mem.w32(au + i * 8 + 4, pts as u32) }
    0
}

pub fn table(v: &mut Vec<(&'static str, Call)>) {
    add!(v:
        "sceUtilitySavedataInitStart" => |p| begin(p, 0), "sceUtilitySavedataGetStatus" => |p| status(p, 0), "sceUtilitySavedataUpdate" => |p| update(p, 0), "sceUtilitySavedataShutdownStart" => |p| end(p, 0),
        "sceUtilityMsgDialogInitStart" => |p| begin(p, 1), "sceUtilityMsgDialogGetStatus" => |p| status(p, 1), "sceUtilityMsgDialogUpdate" => |p| update(p, 1), "sceUtilityMsgDialogShutdownStart" => |p| end(p, 1), "sceUtilityMsgDialogAbort" => |p| { p.ui.state[1] = 3; 0 },
        "sceUtilityOskInitStart" => |p| begin(p, 2), "sceUtilityOskGetStatus" => |p| status(p, 2), "sceUtilityOskUpdate" => |p| update(p, 2), "sceUtilityOskShutdownStart" => |p| end(p, 2),
        "sceUtilityNetconfInitStart" => |p| begin(p, 3), "sceUtilityNetconfGetStatus" => |p| status(p, 3), "sceUtilityNetconfUpdate" => |p| update(p, 3), "sceUtilityNetconfShutdownStart" => |p| end(p, 3),
        "sceUtilityGameSharingInitStart" => |p| begin(p, 3), "sceUtilityGameSharingGetStatus" => |p| status(p, 3), "sceUtilityGameSharingUpdate" => |p| update(p, 3), "sceUtilityGameSharingShutdownStart" => |p| end(p, 3),
        "sceUtilityHtmlViewerInitStart" => |p| begin(p, 3), "sceUtilityHtmlViewerGetStatus" => |p| status(p, 3), "sceUtilityHtmlViewerUpdate" => |p| update(p, 3), "sceUtilityHtmlViewerShutdownStart" => |p| end(p, 3),
        "sceUtilityLoadModule" => |_| 0, "sceUtilityUnloadModule" => |_| 0, "sceUtilityLoadAvModule" => |_| 0, "sceUtilityUnloadAvModule" => |_| 0, "sceUtilityLoadNetModule" => |_| 0, "sceUtilityUnloadNetModule" => |_| 0, "sceUtilityLoadUsbModule" => |_| 0,
        "sceUtilityGetSystemParamInt" => |p| { let v = match p.a(0) { 4 => 0, 3 => 2, 8 => p.lang, 9 => 1, 5 => 60, 6 => 0, _ => 0 }; p.mem.w32(p.a(1), v); 0 },
        "sceUtilityGetSystemParamString" => |p| { p.mem.put_text(p.a(1), "MultiEmu", p.a(2) as usize); 0 },
        "sceUtilitySetSystemParamInt" => |_| 0,
        "sceMpegInit" => |_| 0, "sceMpegFinish" => |_| 0, "sceMpegQueryMemSize" => |_| 0x1_0000, "sceMpegDelete" => |_| 0,
        "sceMpegCreate" => |p| { let (m, d, ring) = (p.a(0), p.a(1), p.a(3)); p.mem.w32(m, d + 0x30); p.mem.put(d + 0x30, b"LIBMPEG\x00001\0"); p.ui.movie = [0; 12]; p.ui.movie[0] = ring; if ring != 0 { p.mem.w32(ring + 40, m) } 0 },
        "sceMpegRingbufferQueryMemSize" => |p| p.a(0) * (104 + 2048),
        "sceMpegRingbufferConstruct" => |p| { let r = p.a(0); for (i, v) in [p.a(1), 0, 0, 0, 2048, p.a(2), p.a(4), p.a(5), p.a(2) + p.a(1) * 2048, 0, 0].into_iter().enumerate() { p.mem.w32(r + i as u32 * 4, v) } 0 },
        "sceMpegRingbufferDestruct" => |_| 0,
        "sceMpegRingbufferAvailableSize" => |p| { let r = p.a(0); p.ui.movie[0] = r; p.mem.r32(r).saturating_sub(p.mem.r32(r + 12)) },
        "sceMpegRingbufferPut" => |p| {
            let (r, n) = (p.a(0), p.a(1).min(p.a(2)));
            let n = n.min(p.mem.r32(r).saturating_sub(p.mem.r32(r + 12)));
            if n == 0 { return 0 }
            let got = p.invoke(p.mem.r32(r + 24), &[p.mem.r32(r + 20), n, p.mem.r32(r + 28)]);
            if got as i32 > 0 { p.mem.w32(r + 12, p.mem.r32(r + 12) + got.min(n)); p.mem.w32(r + 8, p.mem.r32(r + 8) + got) }
            got
        },
        "sceMpegQueryStreamOffset" => |p| {
            let (b, out) = (p.a(1), p.a(2));
            if p.mem.r32(b) != 0x464D_5350 { p.mem.w32(out, 0); return 0x806A_11FE }
            let (size, end, start) = (big(p, b + 12), big(p, b + 0x5C), big(p, b + 0x56));
            let frames = (end.saturating_sub(start) / 3003).clamp(1, 100_000);
            p.ui.last = end as u64;
            let m = &mut p.ui.movie;
            (m[1], m[2], m[3], m[4], m[5]) = (0, frames, 0, ((size as u64 / 2048 * 256) / frames as u64) as u32, 0);
            let v = big(p, b + 8);
            p.mem.w32(out, v);
            0
        },
        "sceMpegQueryStreamSize" => |p| { let v = big(p, p.a(0) + 12); p.mem.w32(p.a(1), v); 0 },
        "sceMpegRegistStream" => |p| 0x100 + p.a(1), "sceMpegUnRegistStream" => |_| 0, "sceMpegFlushAllStream" => |_| 0, "sceMpegMallocAvcEsBuf" => |_| 1, "sceMpegFreeAvcEsBuf" => |_| 0,
        "sceMpegInitAu" => |p| { let a = p.a(2); p.mem.fill(a, 0, 24); p.mem.w32(a + 16, p.a(1)); 0 },
        "sceMpegQueryAtracEsSize" => |p| { p.mem.w32(p.a(1), 2112); p.mem.w32(p.a(2), 8192); 0 },
        "sceMpegGetAvcAu" => |p| unit(p, false), "sceMpegGetAtracAu" => |p| unit(p, true),
        "sceMpegAvcDecode" => |p| { p.mem.w32(p.a(4), 1); p.sleep(3000, false) }, "sceMpegAvcDecodeYCbCr" => |p| { p.mem.w32(p.a(3), 1); 0 },
        "sceMpegAvcDecodeStop" => |p| { p.mem.w32(p.a(3), 0); 0 }, "sceMpegAvcDecodeStopYCbCr" => |p| { p.mem.w32(p.a(2), 0); 0 }, "sceMpegAvcDecodeFlush" => |_| 0, "sceMpegAvcDecodeMode" => |_| 0, "sceMpegAvcCsc" => |_| 0, "sceMpegAvcInitYCbCr" => |_| 0,
        "sceMpegAvcDecodeDetail" => |p| { p.mem.fill(p.a(1), 0, 48); 0 },
        "sceMpegAvcQueryYCbCrSize" => |p| { p.mem.w32(p.a(4), p.a(2) * p.a(3) * 3 / 2 + 128); 0 },
        "sceMpegAtracDecode" => |p| { p.mem.fill(p.a(2), 0, 8192); 0 },
        "scePsmfSetPsmf" => |p| { p.ui.movie[6] = p.a(1); p.ui.movie[7] = 0; 0 }, "scePsmfVerifyPsmf" => |_| 0, "scePsmfGetNumberOfStreams" => |_| 2, "scePsmfGetNumberOfSpecificStreams" => |_| 1,
        "scePsmfSpecifyStream" => |p| { p.ui.movie[7] = p.a(1); 0 }, "scePsmfSpecifyStreamWithStreamType" => |p| { p.ui.movie[7] = p.a(1).min(1); 0 }, "scePsmfSpecifyStreamWithStreamTypeNumber" => |p| { p.ui.movie[7] = p.a(1).min(1); 0 },
        "scePsmfGetCurrentStreamType" => |p| { p.mem.w32(p.a(1), p.ui.movie[7]); p.mem.w32(p.a(2), 0); 0 }, "scePsmfGetCurrentStreamNumber" => |p| p.ui.movie[7],
        "scePsmfQueryStreamOffset" => |p| { let v = big(p, p.a(0) + 8); p.mem.w32(p.a(1), v); 0 }, "scePsmfQueryStreamSize" => |p| { let v = big(p, p.a(0) + 12); p.mem.w32(p.a(1), v); 0 },
        "scePsmfGetPresentationStartTime" => |p| { let v = big(p, p.ui.movie[6] + 0x56); p.mem.w32(p.a(1), v); 0 }, "scePsmfGetPresentationEndTime" => |p| { let v = big(p, p.ui.movie[6] + 0x5C); p.mem.w32(p.a(1), v); 0 },
        "scePsmfGetVideoInfo" => |p| { p.mem.w32(p.a(1), 480); p.mem.w32(p.a(1) + 4, 272); 0 }, "scePsmfGetAudioInfo" => |p| { p.mem.w32(p.a(1), 2); p.mem.w32(p.a(1) + 4, 2); 0 }, "scePsmfGetNumberOfEPentries" => |_| 0,
        "scePsmfPlayerCreate" => |p| { p.ui.player = 1; p.mem.w32(p.a(0), 1); 0 }, "scePsmfPlayerDelete" => |p| { p.ui.player = 0; 0 }, "scePsmfPlayerSetPsmf" => |p| { p.ui.player = 2; 0 }, "scePsmfPlayerSetPsmfCB" => |p| { p.ui.player = 2; 0 },
        "scePsmfPlayerReleasePsmf" => |p| { p.ui.player = 1; 0 }, "scePsmfPlayerStart" => |p| { p.ui.player = 0x200; 0 }, "scePsmfPlayerStop" => |p| { p.ui.player = 2; 0 }, "scePsmfPlayerUpdate" => |_| 0, "scePsmfPlayerBreak" => |_| 0, "scePsmfPlayerConfigPlayer" => |_| 0,
        "scePsmfPlayerGetCurrentStatus" => |p| p.ui.player, "scePsmfPlayerGetVideoData" => |_| 0x8061_600C, "scePsmfPlayerGetAudioData" => |p| { p.mem.fill(p.a(1), 0, 8192); 0x8061_600C }, "scePsmfPlayerGetAudioOutSize" => |_| 2048, "scePsmfPlayerGetPsmfInfo" => |_| 0,
        "sceFontNewLib" => |p| { if p.a(1) != 0 { p.mem.w32(p.a(1), 0) } 0x1000 }, "sceFontDoneLib" => |_| 0, "sceFontClose" => |_| 0,
        "sceFontOpen" => |p| { if p.a(3) != 0 { p.mem.w32(p.a(3), 0) } 0x2000 }, "sceFontOpenUserMemory" => |p| { if p.a(3) != 0 { p.mem.w32(p.a(3), 0) } 0x2000 },
        "sceFontFindOptimumFont" => |p| { if p.a(2) != 0 { p.mem.w32(p.a(2), 0) } 0 }, "sceFontGetNumFontList" => |p| { if p.a(1) != 0 { p.mem.w32(p.a(1), 0) } 1 }, "sceFontGetFontList" => |p| { p.mem.fill(p.a(1), 0, 0xA8); 0 },
        "sceFontGetFontInfo" => |p| { p.mem.fill(p.a(1), 0, 0x108); 0 }, "sceFontGetCharInfo" => |p| { p.mem.fill(p.a(2), 0, 0x3C); 0 }, "sceFontGetCharGlyphImage" => |_| 0, "sceFontGetCharGlyphImage_Clip" => |_| 0, "sceFontSetAltCharacterCode" => |_| 0,
    );
}
