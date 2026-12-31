//! Les fenêtres du système (sauvegardes, messages, clavier) et les films.

use crate::{film, font};
use crate::hle::add;
use crate::kernel::*;
use emu_core::persist;

/// Sauvegarde, message, clavier, et les autres, qu'on referme aussitôt.
#[derive(Default)]
pub struct Dialogs { state: [u32; 4], param: [u32; 4], pub movie: [u32; 12], player: u32, last: u64 }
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
/// Films : la fiche de l'image dit où se trouve la liste des points de départ, dix octets chacun.
fn starts(p: &Psp) -> (u32, u32) { let h = p.ui.movie[6]; if h == 0 { (0, 0) } else { (h + big(p, h + 0x86), big(p, h + 0x8A)) } }
fn start(p: &mut Psp, n: u32, out: u32) -> u32 {
    let (at, len) = starts(p);
    if n >= len { return 0x8061_5025 }
    let e = at + n * 10;
    for (k, v) in [big(p, e + 2), big(p, e + 6), p.mem.r8(e) as u32, p.mem.r8(e + 1) as u32].into_iter().enumerate() { p.mem.w32(out + 4 * k as u32, v) }
    0
}
fn start_before(p: &Psp, time: u32) -> u32 { let (at, len) = starts(p); (0..len).take_while(|n| big(p, at + n * 10 + 2) <= time).last().unwrap_or(!0) }

pub fn table(v: &mut Vec<(&'static str, Call)>) {
    add!(v:
        "sceUtilitySavedataInitStart" => |p| begin(p, 0), "sceUtilitySavedataGetStatus" => |p| status(p, 0), "sceUtilitySavedataUpdate" => |p| update(p, 0), "sceUtilitySavedataShutdownStart" => |p| end(p, 0),
        "sceUtilityMsgDialogInitStart" => |p| begin(p, 1), "sceUtilityMsgDialogGetStatus" => |p| status(p, 1), "sceUtilityMsgDialogUpdate" => |p| update(p, 1), "sceUtilityMsgDialogShutdownStart" => |p| end(p, 1), "sceUtilityMsgDialogAbort" => |p| { p.ui.state[1] = 3; 0 },
        "sceUtilityOskInitStart" => |p| begin(p, 2), "sceUtilityOskGetStatus" => |p| status(p, 2), "sceUtilityOskUpdate" => |p| update(p, 2), "sceUtilityOskShutdownStart" => |p| end(p, 2),
        "sceUtilityNetconfInitStart" => |p| begin(p, 3), "sceUtilityNetconfGetStatus" => |p| status(p, 3), "sceUtilityNetconfUpdate" => |p| update(p, 3), "sceUtilityNetconfShutdownStart" => |p| end(p, 3),
        "sceUtilityGameSharingInitStart" => |p| begin(p, 3), "sceUtilityGameSharingGetStatus" => |p| status(p, 3), "sceUtilityGameSharingUpdate" => |p| update(p, 3), "sceUtilityGameSharingShutdownStart" => |p| end(p, 3),
        "sceUtilityHtmlViewerInitStart" => |p| begin(p, 3), "sceUtilityHtmlViewerGetStatus" => |p| status(p, 3), "sceUtilityHtmlViewerUpdate" => |p| update(p, 3), "sceUtilityHtmlViewerShutdownStart" => |p| end(p, 3),
        "sceUtilityLoadModule" => |_| 0, "sceUtilityUnloadModule" => |_| 0, "sceUtilityLoadAvModule" => |_| 0, "sceUtilityUnloadAvModule" => |_| 0, "sceUtilityLoadNetModule" => |_| 0, "sceUtilityUnloadNetModule" => |_| 0, "sceUtilityLoadUsbModule" => |_| 0,
        "sceUtilityGetSystemParamInt" => |p| { let v = match p.a(0) { 4 => 0, 3 => 2, 8 => p.lang, 9 => !p.circle as u32, 5 => 60, 6 => 0, _ => 0 }; p.mem.w32(p.a(1), v); 0 },
        "sceUtilityGetSystemParamString" => |p| { p.mem.put_text(p.a(1), "MultiEmu", p.a(2) as usize); 0 },
        "sceUtilitySetSystemParamInt" => |_| 0,
        "sceMpegInit" => |_| 0, "sceMpegFinish" => |_| 0, "sceMpegQueryMemSize" => |_| 0x1_0000, "sceMpegDelete" => |_| 0,
        "sceMpegCreate" => |p| { let (m, d, ring) = (p.a(0), p.a(1), p.a(3)); p.mem.w32(m, d + 0x30); p.mem.put(d + 0x30, b"LIBMPEG\x00001\0"); p.ui.movie = [0; 12]; p.ui.movie[0] = ring; (p.film.format, p.ui.last) = (3, 0); p.film.start(0); if ring != 0 { p.mem.w32(ring + 40, m) } 0 },
        "sceMpegRingbufferQueryMemSize" => |p| p.a(0) * (104 + 2048),
        "sceMpegRingbufferConstruct" => |p| { let r = p.a(0); for (i, v) in [p.a(1), 0, 0, 0, 2048, p.a(2), p.a(4), p.a(5), p.a(2) + p.a(1) * 2048, 0, 0].into_iter().enumerate() { p.mem.w32(r + i as u32 * 4, v) } 0 },
        "sceMpegRingbufferDestruct" => |_| 0,
        "sceMpegRingbufferAvailableSize" => |p| { let r = p.a(0); p.ui.movie[0] = r; p.mem.r32(r).saturating_sub(p.mem.r32(r + 12)) },
        "sceMpegRingbufferPut" => |p| {
            let (r, n) = (p.a(0), p.a(1).min(p.a(2)));
            let n = n.min(p.mem.r32(r).saturating_sub(p.mem.r32(r + 12)));
            if n == 0 { return 0 }
            let got = p.invoke(p.mem.r32(r + 24), &[p.mem.r32(r + 20), n, p.mem.r32(r + 28)]);
            if got as i32 > 0 { p.mem.w32(r + 12, p.mem.r32(r + 12) + got.min(n)); p.mem.w32(r + 8, p.mem.r32(r + 8) + got); let d = p.mem.take(p.mem.r32(r + 20), got.min(n) as usize * 2048); p.film.feed(&d) }
            got
        },
        "sceMpegQueryStreamOffset" => |p| {
            let (b, out) = (p.a(1), p.a(2));
            if p.mem.r32(b) != 0x464D_5350 { p.mem.w32(out, 0); return 0x806A_11FE }
            let size = big(p, b + 12);
            p.film.start(size);
            let v = big(p, b + 8);
            p.mem.w32(out, v);
            0
        },
        "sceMpegQueryStreamSize" => |p| { let v = big(p, p.a(0) + 12); p.mem.w32(p.a(1), v); 0 },
        "sceMpegRegistStream" => |p| 0x100 + p.a(1), "sceMpegUnRegistStream" => |_| 0, "sceMpegFlushAllStream" => |_| 0, "sceMpegMallocAvcEsBuf" => |_| 1, "sceMpegFreeAvcEsBuf" => |_| 0,
        "sceMpegInitAu" => |p| { let a = p.a(2); p.mem.fill(a, 0, 24); p.mem.w32(a + 16, p.a(1)); 0 },
        "sceMpegQueryAtracEsSize" => |p| { p.mem.w32(p.a(1), 2112); p.mem.w32(p.a(2), 8192); 0 },
        "sceMpegGetAvcAu" => |p| film::unit(p, false), "sceMpegGetAtracAu" => |p| film::unit(p, true),
        "sceMpegAvcDecode" => film::decode, "sceMpegAvcDecodeYCbCr" => film::decode_raw,
        "sceMpegAvcDecodeStop" => |p| { p.mem.w32(p.a(3), 0); 0 }, "sceMpegAvcDecodeStopYCbCr" => |p| { p.mem.w32(p.a(2), 0); 0 }, "sceMpegAvcDecodeFlush" => |_| 0, "sceMpegAvcDecodeMode" => |p| { let k = p.mem.r32(p.a(1) + 4); if k < 4 { p.film.format = k } 0 }, "sceMpegAvcCsc" => film::convert, "sceMpegAvcInitYCbCr" => |_| 0,
        "sceMpegAvcDecodeDetail" => film::detail,
        "sceMpegAvcQueryYCbCrSize" => |p| { p.mem.w32(p.a(4), p.a(2) * p.a(3) * 3 / 2 + 128); 0 },
        "sceMpegAtracDecode" => film::hear,
        "scePsmfSetPsmf" => |p| { p.ui.movie[6] = p.a(1); p.ui.movie[7] = 0; 0 }, "scePsmfVerifyPsmf" => |_| 0, "scePsmfGetNumberOfStreams" => |_| 2, "scePsmfGetNumberOfSpecificStreams" => |_| 1,
        "scePsmfSpecifyStream" => |p| { p.ui.movie[7] = p.a(1); 0 }, "scePsmfSpecifyStreamWithStreamType" => |p| { p.ui.movie[7] = p.a(1).min(1); 0 }, "scePsmfSpecifyStreamWithStreamTypeNumber" => |p| { p.ui.movie[7] = p.a(1).min(1); 0 },
        "scePsmfGetCurrentStreamType" => |p| { p.mem.w32(p.a(1), p.ui.movie[7]); p.mem.w32(p.a(2), 0); 0 }, "scePsmfGetCurrentStreamNumber" => |p| p.ui.movie[7],
        "scePsmfQueryStreamOffset" => |p| { let v = big(p, p.a(0) + 8); p.mem.w32(p.a(1), v); 0 }, "scePsmfQueryStreamSize" => |p| { let v = big(p, p.a(0) + 12); p.mem.w32(p.a(1), v); 0 },
        "scePsmfGetPresentationStartTime" => |p| { let v = big(p, p.ui.movie[6] + 0x56); p.mem.w32(p.a(1), v); 0 }, "scePsmfGetPresentationEndTime" => |p| { let v = big(p, p.ui.movie[6] + 0x5C); p.mem.w32(p.a(1), v); 0 },
        "scePsmfGetVideoInfo" => |p| {
            let h = p.ui.movie[6];
            let [w, t] = [0x8E, 0x8F].map(|k| p.mem.r8(h + k) as u32 * 16);
            p.mem.w32(p.a(1), if w == 0 { 480 } else { w }); p.mem.w32(p.a(1) + 4, if t == 0 { 272 } else { t }); 0
        }, "scePsmfGetAudioInfo" => |p| { p.mem.w32(p.a(1), 2); p.mem.w32(p.a(1) + 4, 2); 0 }, "scePsmfGetNumberOfEPentries" => |p| starts(p).1,
        "scePsmfCheckEPmap" => |p| if starts(p).1 == 0 { 0x8061_5025 } else { 0 }, "scePsmfGetEPWithId" => |p| start(p, p.a(1), p.a(2)),
        "scePsmfGetEPWithTimestamp" => |p| { let n = start_before(p, p.a(1)); start(p, n, p.a(2)) }, "scePsmfGetEPidWithTimestamp" => |p| start_before(p, p.a(1)),
        "scePsmfPlayerCreate" => |p| { p.ui.player = 1; p.mem.w32(p.a(0), 1); 0 }, "scePsmfPlayerDelete" => |p| { p.ui.player = 0; 0 }, "scePsmfPlayerSetPsmf" => |p| { p.ui.player = 2; 0 }, "scePsmfPlayerSetPsmfCB" => |p| { p.ui.player = 2; 0 },
        "scePsmfPlayerReleasePsmf" => |p| { p.ui.player = 1; 0 }, "scePsmfPlayerStart" => |p| { p.ui.player = 0x200; 0 }, "scePsmfPlayerStop" => |p| { p.ui.player = 2; 0 }, "scePsmfPlayerUpdate" => |_| 0, "scePsmfPlayerBreak" => |_| 0, "scePsmfPlayerConfigPlayer" => |_| 0,
        "scePsmfPlayerGetCurrentStatus" => |p| p.ui.player, "scePsmfPlayerGetVideoData" => |_| 0x8061_600C, "scePsmfPlayerGetAudioData" => |p| { p.mem.fill(p.a(1), 0, 8192); 0x8061_600C }, "scePsmfPlayerGetAudioOutSize" => |_| 2048, "scePsmfPlayerGetPsmfInfo" => |_| 0,
        "sceFontNewLib" => font::new_lib, "sceFontDoneLib" => |_| 0, "sceFontClose" => |_| 0, "sceFontSetResolution" => |_| 0, "sceFontSetAltCharacterCode" => |_| 0,
        "sceFontOpen" => font::open, "sceFontOpenUserMemory" => font::open_own, "sceFontOpenUserFile" => font::open_own,
        "sceFontFindOptimumFont" => font::best, "sceFontFindFont" => font::best, "sceFontGetNumFontList" => font::count, "sceFontGetFontList" => font::list,
        "sceFontGetFontInfo" => font::info, "sceFontGetCharInfo" => font::char_info, "sceFontGetCharImageRect" => font::rect,
        "sceFontGetCharGlyphImage" => font::image, "sceFontGetCharGlyphImage_Clip" => font::image_clip,
    );
}
