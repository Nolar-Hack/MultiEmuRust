//! Les services que les jeux demandent au système, rangés par nom.

use crate::kernel::*;

fn nil(_: &mut Psp) -> u32 { 0 }
fn one(_: &mut Psp) -> u32 { 1 }

const GONE: u32 = 0x8002_01B5;

/// Services dont le numéro ne vient pas du nom.
pub static ALIASES: [(u32, &str); 5] = [
    (0x8F2D_F740, "sceKernelStopUnloadSelfModule"), (0x3420_61E5, "sceKernelSetCompiledSdkVersion"), (0xEBD5_C3E6, "sceKernelSetCompiledSdkVersion"),
    (0xEBD1_77D6, "scePowerSetClockFrequency"), (0x737486F2, "scePowerSetClockFrequency"),
];

/// Tous les services connus.
pub fn table() -> Vec<(&'static str, Call)> {
    let mut v: Vec<(&'static str, Call)> = vec![];
    threads(&mut v);
    waits(&mut v);
    pools(&mut v);
    system(&mut v);
    crate::io::table(&mut v);
    crate::sound::table(&mut v);
    crate::music::table(&mut v);
    crate::utility::table(&mut v);
    v
}

macro_rules! add { ($v:ident: $($n:literal => $f:expr),* $(,)?) => { $( $v.push(($n, $f)); )* } }
pub(crate) use add;

fn threads(v: &mut Vec<(&'static str, Call)>) {
    add!(v:
        "sceKernelCreateThread" => |p| { let n = p.text(0); p.new_thread(n, p.a(1), p.a(2), p.a(3), p.a(4)).unwrap_or(NO_MEMORY) },
        "sceKernelStartThread" => |p| {
            let Some(t) = p.thread(p.a(0)) else { return 0x8002_0198 };
            if p.threads[t].status != DORMANT { return 0x8002_01A4 }
            p.start(t, p.a(1), p.a(2));
            0
        },
        "sceKernelExitThread" => |p| { if p.cur != NONE && p.nested == 0 { p.end_thread(p.cur, p.a(0), false) } 0 },
        "sceKernelExitDeleteThread" => |p| { if p.cur != NONE && p.nested == 0 { p.end_thread(p.cur, p.a(0), true) } 0 },
        "sceKernelDeleteThread" => |p| match p.thread(p.a(0)) { Some(t) if t != p.cur && p.threads[t].status == DORMANT => { p.remove_thread(t); 0 } Some(_) => 0x8002_01A4, _ => 0x8002_0198 },
        "sceKernelTerminateThread" => |p| match p.thread(p.a(0)) { Some(t) if t != p.cur => { p.end_thread(t, 0x8002_01AC, false); 0 } _ => 0x8002_0198 },
        "sceKernelTerminateDeleteThread" => |p| match p.thread(p.a(0)) { Some(t) if t != p.cur => { p.end_thread(t, 0x8002_01AC, true); 0 } _ => 0x8002_0198 },
        "sceKernelSleepThread" => |p| rest(p, false),
        "sceKernelSleepThreadCB" => |p| rest(p, true),
        "sceKernelWakeupThread" => |p| {
            let Some(t) = p.thread(p.a(0)) else { return 0x8002_0198 };
            if p.threads[t].status == WAITING && p.threads[t].wait.kind == why::SLEEP { p.wake(t, 0) } else { p.threads[t].wakeups += 1 }
            0
        },
        "sceKernelCancelWakeupThread" => |p| p.thread(p.a(0)).map_or(0x8002_0198, |t| std::mem::take(&mut p.threads[t].wakeups)),
        "sceKernelSuspendThread" => |p| p.thread(p.a(0)).map_or(0x8002_0198, |t| { p.threads[t].suspended = true; 0 }),
        "sceKernelResumeThread" => |p| p.thread(p.a(0)).map_or(0x8002_0198, |t| { p.threads[t].suspended = false; 0 }),
        "sceKernelReleaseWaitThread" => |p| match p.thread(p.a(0)) { Some(t) if p.threads[t].status == WAITING => { p.wake(t, 0x8002_01AA); 0 } Some(_) => 0x8002_01A6, _ => 0x8002_0198 },
        "sceKernelWaitThreadEnd" => |p| wait_end(p, false),
        "sceKernelWaitThreadEndCB" => |p| wait_end(p, true),
        "sceKernelDelayThread" => |p| p.sleep(p.a(0).max(1) as u64, false),
        "sceKernelDelayThreadCB" => |p| p.sleep(p.a(0).max(1) as u64, true),
        "sceKernelDelaySysClockThread" => |p| p.sleep(p.mem.r64(p.a(0)).max(1), false),
        "sceKernelDelaySysClockThreadCB" => |p| p.sleep(p.mem.r64(p.a(0)).max(1), true),
        "sceKernelChangeCurrentThreadAttr" => |p| { let (off, on) = (p.a(0), p.a(1)); if p.cur != NONE { let t = &mut p.threads[p.cur]; t.attr = t.attr & !off | on } 0 },
        "sceKernelChangeThreadPriority" => |p| { let v = p.a(1); p.thread(p.a(0)).map_or(0x8002_0198, |t| { p.threads[t].prio = if v == 0 { p.threads[t].prio0 } else { v }; 0 }) },
        "sceKernelRotateThreadReadyQueue" => |p| { if p.cur != NONE && (p.a(0) == 0 || p.a(0) == p.threads[p.cur].prio) { p.rotate() } 0 },
        "sceKernelGetThreadId" => |p| if p.cur == NONE { 0 } else { p.threads[p.cur].uid },
        "sceKernelGetThreadCurrentPriority" => |p| if p.cur == NONE { 0 } else { p.threads[p.cur].prio },
        "sceKernelGetThreadExitStatus" => |p| p.thread(p.a(0)).map_or(0x8002_0198, |t| if p.threads[t].status == DORMANT { p.threads[t].exit } else { 0x8002_01A4 }),
        "sceKernelCheckThreadStack" => |p| if p.cur == NONE { 0 } else { p.cpu.r[29].wrapping_sub(p.threads[p.cur].stack) },
        "sceKernelGetThreadStackFreeSize" => |p| p.thread(p.a(0)).map_or(0x8002_0198, |t| p.threads[t].size / 2),
        "sceKernelReferThreadStatus" => |p| {
            let Some(i) = p.thread(p.a(0)) else { return 0x8002_0198 };
            let (at, t) = (p.a(1), &p.threads[i]);
            p.mem.put_text(at + 4, &t.name, 32);
            for (k, v) in [t.attr, t.status, t.entry, t.stack, t.size, p.gp, t.prio0, t.prio, t.wait.kind, t.wait.id, t.wakeups, t.exit].into_iter().enumerate() { p.mem.w32(at + 0x24 + k as u32 * 4, v) }
            0
        },
        "sceKernelReferThreadRunStatus" => |p| {
            let Some(i) = p.thread(p.a(0)) else { return 0x8002_0198 };
            let t = &p.threads[i];
            for (k, v) in [t.status, t.prio, t.wait.kind, t.wait.id, t.wakeups].into_iter().enumerate() { p.mem.w32(p.a(1) + 4 + k as u32 * 4, v) }
            0
        },
        "sceKernelGetThreadmanIdList" => |p| {
            let (kind, at, most) = (p.a(0), p.a(1), p.a(2) as usize);
            let ids: Vec<u32> = if kind == 1 { p.threads.iter().map(|t| t.uid).collect() } else { vec![] };
            for (i, id) in ids.iter().take(most).enumerate() { p.mem.w32(at + i as u32 * 4, *id) }
            if p.a(3) != 0 { p.mem.w32(p.a(3), ids.len() as u32) }
            ids.len().min(most) as u32
        },
        "sceKernelReferThreadProfiler" => nil, "sceKernelReferGlobalProfiler" => nil, "sceKernelReferSystemStatus" => nil,
        "sceKernelSuspendDispatchThread" => one, "sceKernelResumeDispatchThread" => nil,
        "sceKernelRegisterThreadEventHandler" => |p| p.uid(), "sceKernelReleaseThreadEventHandler" => nil, "sceKernelReferThreadEventHandlerStatus" => nil,
        "sceKernelCreateCallback" => |p| { let d = if p.cur == NONE { 0 } else { p.threads[p.cur].uid }; p.add(Obj { kind: Kind::Call, name: p.text(0), a: p.a(1), b: p.a(2), d, ..Default::default() }) },
        "sceKernelDeleteCallback" => |p| { let u = p.a(0); p.objs.retain(|o| o.uid != u); 0 },
        "sceKernelNotifyCallback" => |p| { p.notify(p.a(0), p.a(1)); 0 },
        "sceKernelCancelCallback" => |p| { p.obj(p.a(0), Kind::Call).map(|o| o.c = 0); 0 },
        "sceKernelGetCallbackCount" => |p| p.obj(p.a(0), Kind::Call).map_or(0x8002_01A1, |o| o.c),
        "sceKernelCheckCallback" => |p| if p.cur == NONE { 0 } else { (p.callbacks(p.cur) > 0) as u32 },
        "sceKernelGetSystemTime" => |p| { let t = p.micros(); p.mem.w64(p.a(0), t); 0 },
        "sceKernelGetSystemTimeWide" => |p| { let t = p.micros(); p.long(t) },
        "sceKernelGetSystemTimeLow" => |p| p.micros() as u32,
        "sceKernelUSec2SysClock" => |p| { p.mem.w64(p.a(1), p.a(0) as u64); 0 },
        "sceKernelUSec2SysClockWide" => |p| { let v = p.a(0) as u64; p.long(v) },
        "sceKernelSysClock2USec" => |p| { let v = p.mem.r64(p.a(0)); if p.a(1) != 0 { p.mem.w32(p.a(1), (v / 1_000_000) as u32) } if p.a(2) != 0 { p.mem.w32(p.a(2), (v % 1_000_000) as u32) } 0 },
        "sceKernelSysClock2USecWide" => |p| { let v = p.a(0) as u64 | (p.a(1) as u64) << 32; if p.a(2) != 0 { p.mem.w32(p.a(2), (v / 1_000_000) as u32) } if p.a(3) != 0 { p.mem.w32(p.a(3), (v % 1_000_000) as u32) } 0 },
        "sceKernelSetAlarm" => |p| { let t = p.now + p.a(0) as u64 * MHZ; p.add(Obj { kind: Kind::Alarm, a: p.a(1), b: p.a(2), c: t as u32, d: (t >> 32) as u32, ..Default::default() }) },
        "sceKernelSetSysClockAlarm" => |p| { let t = p.now + p.mem.r64(p.a(0)) * MHZ; p.add(Obj { kind: Kind::Alarm, a: p.a(1), b: p.a(2), c: t as u32, d: (t >> 32) as u32, ..Default::default() }) },
        "sceKernelCancelAlarm" => |p| { let u = p.a(0); p.objs.retain(|o| o.uid != u); 0 },
        // data : instant du départ ; attr : en marche ; a, b : réponse ; c, d : échéance.
        "sceKernelCreateVTimer" => |p| p.add(Obj { kind: Kind::Timer, name: p.text(0), c: !0, d: !0, data: vec![0; 2], ..Default::default() }),
        "sceKernelDeleteVTimer" => |p| { let u = p.a(0); p.objs.retain(|o| o.uid != u); 0 },
        "sceKernelStartVTimer" => |p| { let t = p.micros(); p.obj(p.a(0), Kind::Timer).map_or(0x8002_01BD, |o| { let was = o.attr; o.attr = 1; if was == 0 { o.data = vec![t as u32, (t >> 32) as u32] } was }) },
        "sceKernelStopVTimer" => |p| p.obj(p.a(0), Kind::Timer).map_or(0x8002_01BD, |o| std::mem::take(&mut o.attr)),
        "sceKernelSetVTimerHandler" => |p| {
            let (now, after, f, arg) = (p.now, p.mem.r64(p.a(1)), p.a(2), p.a(3));
            let t = now + after * MHZ;
            p.obj(p.a(0), Kind::Timer).map_or(0x8002_01BD, |o| { (o.a, o.b, o.c, o.d) = (f, arg, t as u32, (t >> 32) as u32); 0 })
        },
        "sceKernelSetVTimerHandlerWide" => |p| {
            let t = p.now + (p.a(2) as u64 | (p.a(3) as u64) << 32) * MHZ;
            let (f, arg) = (p.a(4), p.a(5));
            p.obj(p.a(0), Kind::Timer).map_or(0x8002_01BD, |o| { (o.a, o.b, o.c, o.d) = (f, arg, t as u32, (t >> 32) as u32); 0 })
        },
        "sceKernelCancelVTimerHandler" => |p| p.obj(p.a(0), Kind::Timer).map_or(0x8002_01BD, |o| { o.a = 0; 0 }),
        "sceKernelGetVTimerTimeWide" => |p| { let t = p.micros(); let v = p.obj(p.a(0), Kind::Timer).filter(|o| o.attr != 0).map_or(0, |o| t - (o.data[0] as u64 | (o.data[1] as u64) << 32)); p.long(v) },
        "sceKernelGetVTimerTime" => |p| { let t = p.micros(); let v = p.obj(p.a(0), Kind::Timer).filter(|o| o.attr != 0).map_or(0, |o| t - (o.data[0] as u64 | (o.data[1] as u64) << 32)); p.mem.w64(p.a(1), v); 0 },
        "sceKernelExtendThreadStack" => |p| p.invoke(p.a(1), &[p.a(2)]),
    );
}
fn rest(p: &mut Psp, cb: bool) -> u32 {
    if p.cur == NONE { return 0 }
    if p.threads[p.cur].wakeups > 0 { p.threads[p.cur].wakeups -= 1; return 0 }
    p.block(Wait { kind: why::SLEEP, ..Default::default() }, 0, cb)
}
fn wait_end(p: &mut Psp, cb: bool) -> u32 {
    let Some(t) = p.thread(p.a(0)) else { return 0x8002_0198 };
    if p.threads[t].status == DORMANT { return p.threads[t].exit }
    p.block(Wait { kind: why::END, id: p.threads[t].uid, ..Default::default() }, p.a(1), cb)
}

/// Sert les tâches qui attendaient un feu, tant que c'est possible.
fn serve_sema(p: &mut Psp, uid: u32) {
    for w in p.waiting(why::SEMA, uid) {
        let need = p.threads[w].wait.a;
        let Some(o) = p.obj(uid, Kind::Sema) else { return };
        if (o.a as i32) < need as i32 { break }
        o.a -= need;
        p.wake(w, 0);
    }
}
fn sema(p: &mut Psp, cb: bool, poll: bool) -> u32 {
    let (uid, need) = (p.a(0), p.a(1));
    let Some(o) = p.obj(uid, Kind::Sema) else { return 0x8002_0199 };
    if need as i32 <= 0 || need > o.b { return 0x8002_01BD }
    if o.a as i32 >= need as i32 { o.a -= need; return 0 }
    if poll { return 0x8002_01AD }
    p.block(Wait { kind: why::SEMA, id: uid, a: need, ..Default::default() }, p.a(2), cb)
}
fn flag_ok(bits: u32, want: u32, how: u32) -> bool { if how & 1 != 0 { bits & want != 0 } else { bits & want == want } }
fn flag(p: &mut Psp, cb: bool, poll: bool) -> u32 {
    let (uid, want, how, out) = (p.a(0), p.a(1), p.a(2), p.a(3));
    let Some(o) = p.obj(uid, Kind::Flag) else { return 0x8002_019A };
    if want == 0 { return 0x8002_01B1 }
    let bits = o.a;
    if flag_ok(bits, want, how) {
        if how & 0x20 != 0 { o.a &= !want } else if how & 0x10 != 0 { o.a = 0 }
        if out != 0 { p.mem.w32(out, bits) }
        return 0;
    }
    if poll { if out != 0 { p.mem.w32(out, bits) } return 0x8002_01AF }
    p.block(Wait { kind: why::FLAG, id: uid, a: want, b: how, out }, p.a(4), cb)
}
fn serve_flag(p: &mut Psp, uid: u32) {
    for w in p.waiting(why::FLAG, uid) {
        let q = p.threads[w].wait;
        let Some(o) = p.obj(uid, Kind::Flag) else { return };
        let bits = o.a;
        if !flag_ok(bits, q.a, q.b) { continue }
        if q.b & 0x20 != 0 { o.a &= !q.a } else if q.b & 0x10 != 0 { o.a = 0 }
        if q.out != 0 { p.mem.w32(q.out, bits) }
        p.wake(w, 0);
    }
}
fn delete(p: &mut Psp, k: Kind, whys: &[u32], unknown: u32) -> u32 {
    let uid = p.a(0);
    if p.obj(uid, k).is_none() { return unknown }
    for y in whys { for w in p.waiting(*y, uid) { p.wake(w, GONE) } }
    p.objs.retain(|o| o.uid != uid);
    0
}
fn mailbox(p: &mut Psp, cb: bool, poll: bool) -> u32 {
    let (uid, out) = (p.a(0), p.a(1));
    let Some(o) = p.obj(uid, Kind::Mbx) else { return 0x8002_019B };
    if !o.data.is_empty() { let m = o.data.remove(0); p.mem.w32(out, m); return 0 }
    if poll { return 0x8002_01B2 }
    p.block(Wait { kind: why::MBX, id: uid, out, ..Default::default() }, p.a(2), cb)
}
/// a : tâche qui le tient, b : combien de fois.
fn mutex(p: &mut Psp, cb: bool, poll: bool) -> u32 {
    let (uid, n, me) = (p.a(0), p.a(1), if p.cur == NONE { 0 } else { p.threads[p.cur].uid });
    let Some(o) = p.obj(uid, Kind::Mutex) else { return 0x8002_01C3 };
    if o.b == 0 || o.a == me { if o.b > 0 && o.attr & 0x200 == 0 { return 0x8002_01C8 } o.a = me; o.b += n; return 0 }
    if poll { return 0x8002_01C4 }
    p.block(Wait { kind: why::MUTEX, id: uid, a: n, ..Default::default() }, p.a(2), cb)
}
fn unlock(p: &mut Psp) -> u32 {
    let (uid, n) = (p.a(0), p.a(1));
    let Some(o) = p.obj(uid, Kind::Mutex) else { return 0x8002_01C3 };
    if o.b < n { return 0x8002_01C7 }
    o.b -= n;
    if o.b == 0 { p.pass_on(uid) }
    0
}
/// Le verrou léger vit dans la mémoire du jeu : nombre, tâche, sorte, attentes, numéro.
fn light(p: &mut Psp, cb: bool, poll: bool) -> u32 {
    let (at, n, me) = (p.a(0), p.a(1), if p.cur == NONE { 0 } else { p.threads[p.cur].uid });
    let (held, by) = (p.mem.r32(at), p.mem.r32(at + 4));
    if held == 0 || by == me { if held > 0 && p.mem.r32(at + 8) & 0x200 == 0 { return 0x8002_01CF } p.mem.w32(at, held + n); p.mem.w32(at + 4, me); return 0 }
    if poll { return 0x8002_01C4 }
    p.mem.w32(at + 12, p.mem.r32(at + 12) + 1);
    p.block(Wait { kind: why::LIGHT, id: at, a: n, ..Default::default() }, p.a(2), cb)
}
fn unlight(p: &mut Psp) -> u32 {
    let (at, n) = (p.a(0), p.a(1));
    let held = p.mem.r32(at);
    if held < n { return 0x8002_01CE }
    p.mem.w32(at, held - n);
    if held == n {
        p.mem.w32(at + 4, 0);
        if let Some(w) = p.waiting(why::LIGHT, at).first().copied() {
            p.mem.w32(at, p.threads[w].wait.a);
            p.mem.w32(at + 4, p.threads[w].uid);
            p.mem.w32(at + 12, p.mem.r32(at + 12).saturating_sub(1));
            p.wake(w, 0);
        }
    }
    0
}

fn waits(v: &mut Vec<(&'static str, Call)>) {
    add!(v:
        "sceKernelCreateSema" => |p| p.add(Obj { kind: Kind::Sema, name: p.text(0), attr: p.a(1), a: p.a(2), c: p.a(2), b: p.a(3), ..Default::default() }),
        "sceKernelDeleteSema" => |p| delete(p, Kind::Sema, &[why::SEMA], 0x8002_0199),
        "sceKernelSignalSema" => |p| {
            let (uid, n) = (p.a(0), p.a(1));
            let Some(o) = p.obj(uid, Kind::Sema) else { return 0x8002_0199 };
            let (sum, most) = (o.a.wrapping_add(n), o.b);
            if sum as i32 > most as i32 && p.waiting(why::SEMA, uid).is_empty() { return 0x8002_01AE }
            p.obj(uid, Kind::Sema).unwrap().a = sum;
            serve_sema(p, uid);
            0
        },
        "sceKernelWaitSema" => |p| sema(p, false, false), "sceKernelWaitSemaCB" => |p| sema(p, true, false), "sceKernelPollSema" => |p| sema(p, false, true),
        "sceKernelCancelSema" => |p| {
            let (uid, n, out) = (p.a(0), p.a(1), p.a(2));
            let ws = p.waiting(why::SEMA, uid);
            if out != 0 { p.mem.w32(out, ws.len() as u32) }
            let Some(o) = p.obj(uid, Kind::Sema) else { return 0x8002_0199 };
            o.a = if n as i32 >= 0 { n } else { o.c };
            for w in ws { p.wake(w, 0x8002_01A9) }
            0
        },
        "sceKernelReferSemaStatus" => |p| {
            let (uid, at) = (p.a(0), p.a(1));
            let n = p.waiting(why::SEMA, uid).len() as u32;
            let Some(o) = p.obj(uid, Kind::Sema) else { return 0x8002_0199 };
            let (name, v) = (o.name.clone(), [o.attr, o.c, o.a, o.b, n]);
            p.mem.put_text(at + 4, &name, 32);
            for (i, x) in v.into_iter().enumerate() { p.mem.w32(at + 0x24 + i as u32 * 4, x) }
            0
        },
        "sceKernelCreateEventFlag" => |p| p.add(Obj { kind: Kind::Flag, name: p.text(0), attr: p.a(1), a: p.a(2), b: p.a(2), ..Default::default() }),
        "sceKernelDeleteEventFlag" => |p| delete(p, Kind::Flag, &[why::FLAG], 0x8002_019A),
        "sceKernelSetEventFlag" => |p| { let (uid, b) = (p.a(0), p.a(1)); let Some(o) = p.obj(uid, Kind::Flag) else { return 0x8002_019A }; o.a |= b; serve_flag(p, uid); 0 },
        "sceKernelClearEventFlag" => |p| { let b = p.a(1); p.obj(p.a(0), Kind::Flag).map_or(0x8002_019A, |o| { o.a &= b; 0 }) },
        "sceKernelWaitEventFlag" => |p| flag(p, false, false), "sceKernelWaitEventFlagCB" => |p| flag(p, true, false), "sceKernelPollEventFlag" => |p| flag(p, false, true),
        "sceKernelCancelEventFlag" => |p| { let (uid, b, out) = (p.a(0), p.a(1), p.a(2)); let ws = p.waiting(why::FLAG, uid); if out != 0 { p.mem.w32(out, ws.len() as u32) } p.obj(uid, Kind::Flag).map(|o| o.a = b); for w in ws { p.wake(w, 0x8002_01A9) } 0 },
        "sceKernelReferEventFlagStatus" => |p| {
            let (uid, at) = (p.a(0), p.a(1));
            let n = p.waiting(why::FLAG, uid).len() as u32;
            let Some(o) = p.obj(uid, Kind::Flag) else { return 0x8002_019A };
            let (name, v) = (o.name.clone(), [o.attr, o.b, o.a, n]);
            p.mem.put_text(at + 4, &name, 32);
            for (i, x) in v.into_iter().enumerate() { p.mem.w32(at + 0x24 + i as u32 * 4, x) }
            0
        },
        "sceKernelCreateMbx" => |p| p.add(Obj { kind: Kind::Mbx, name: p.text(0), attr: p.a(1), ..Default::default() }),
        "sceKernelDeleteMbx" => |p| delete(p, Kind::Mbx, &[why::MBX], 0x8002_019B),
        "sceKernelSendMbx" => |p| {
            let (uid, m) = (p.a(0), p.a(1));
            if p.obj(uid, Kind::Mbx).is_none() { return 0x8002_019B }
            if let Some(w) = p.waiting(why::MBX, uid).first().copied() { p.mem.w32(p.threads[w].wait.out, m); p.wake(w, 0); return 0 }
            let urgent = p.obj(uid, Kind::Mbx).unwrap().attr & 0x400 != 0;
            let list = std::mem::take(&mut p.obj(uid, Kind::Mbx).unwrap().data);
            let at = if urgent { list.iter().position(|x| p.mem.r8(*x + 4) > p.mem.r8(m + 4)).unwrap_or(list.len()) } else { list.len() };
            let mut list = list;
            list.insert(at, m);
            p.obj(uid, Kind::Mbx).unwrap().data = list;
            0
        },
        "sceKernelReceiveMbx" => |p| mailbox(p, false, false), "sceKernelReceiveMbxCB" => |p| mailbox(p, true, false), "sceKernelPollMbx" => |p| mailbox(p, false, true),
        "sceKernelCancelReceiveMbx" => |p| { for w in p.waiting(why::MBX, p.a(0)) { p.wake(w, 0x8002_01A9) } 0 },
        "sceKernelReferMbxStatus" => |p| { let n = p.obj(p.a(0), Kind::Mbx).map_or(0, |o| o.data.len() as u32); p.mem.w32(p.a(1) + 0x2C, n); 0 },
        "sceKernelCreateMutex" => |p| {
            let me = if p.cur == NONE { 0 } else { p.threads[p.cur].uid };
            // Tales of the World crée ce verrou déjà pris et ne le rend jamais : ses autres tâches l'attendraient toujours.
            let held = if p.text(0) == "MemoryMutex" { 0 } else { p.a(2) };
            p.add(Obj { kind: Kind::Mutex, name: p.text(0), attr: p.a(1), a: me, b: held, ..Default::default() })
        },
        "sceKernelDeleteMutex" => |p| delete(p, Kind::Mutex, &[why::MUTEX], 0x8002_01C3),
        "sceKernelLockMutex" => |p| mutex(p, false, false), "sceKernelLockMutexCB" => |p| mutex(p, true, false), "sceKernelTryLockMutex" => |p| mutex(p, false, true),
        "sceKernelUnlockMutex" => unlock,
        "sceKernelCreateLwMutex" => |p| {
            let (at, n, me) = (p.a(0), p.a(3), if p.cur == NONE { 0 } else { p.threads[p.cur].uid });
            let uid = p.add(Obj { kind: Kind::Light, name: p.text(1), attr: p.a(2), a: at, ..Default::default() });
            for (i, v) in [n, if n > 0 { me } else { 0 }, p.a(2), 0, uid].into_iter().enumerate() { p.mem.w32(at + i as u32 * 4, v) }
            0
        },
        "sceKernelDeleteLwMutex" => |p| { let at = p.a(0); for w in p.waiting(why::LIGHT, at) { p.wake(w, GONE) } let u = p.mem.r32(at + 16); p.objs.retain(|o| o.uid != u); 0 },
        "sceKernelLockLwMutex" => |p| light(p, false, false), "sceKernelLockLwMutexCB" => |p| light(p, true, false), "sceKernelTryLockLwMutex" => |p| light(p, false, true), "sceKernelTryLockLwMutex_600" => |p| light(p, false, true),
        "sceKernelUnlockLwMutex" => unlight,
        "sceKernelReferLwMutexStatus" => nil, "sceKernelReferMutexStatus" => nil, "sceKernelCancelMutex" => nil,
    );
}

/// Une case d'une réserve de cases égales : a adresse, b taille, c nombre, data occupation.
fn cell(p: &mut Psp, cb: bool, poll: bool) -> u32 {
    let (uid, out) = (p.a(0), p.a(1));
    let Some(o) = p.obj(uid, Kind::Fpl) else { return 0x8002_019D };
    if let Some(i) = o.data.iter().position(|x| *x == 0) { o.data[i] = 1; let at = o.a + o.b * i as u32; p.mem.w32(out, at); return 0 }
    if poll { return NO_MEMORY }
    p.block(Wait { kind: why::FPL, id: uid, out, ..Default::default() }, p.a(2), cb)
}
/// Un morceau d'une réserve : a adresse, b taille, data paires (début, taille).
fn piece(o: &mut Obj, size: u32) -> Option<u32> {
    let size = (size + 7 & !7) + 8;
    let (mut at, mut i) = (0x20, 0);
    while i < o.data.len() { if o.data[i] - at >= size { break } at = o.data[i] + o.data[i + 1]; i += 2 }
    if at + size > o.b { return None }
    o.data.splice(i..i, [at, size]);
    Some(o.a + at + 8)
}
fn carve(p: &mut Psp, cb: bool, poll: bool) -> u32 {
    let (uid, size, out) = (p.a(0), p.a(1), p.a(2));
    let Some(o) = p.obj(uid, Kind::Vpl) else { return 0x8002_019C };
    if let Some(a) = piece(o, size) { p.mem.w32(out, a); return 0 }
    if poll { return NO_MEMORY }
    p.block(Wait { kind: why::VPL, id: uid, a: size, out, ..Default::default() }, p.a(3), cb)
}
/// Un tuyau : a adresse de la réserve, b taille ; data : octets en attente.
fn pipe(p: &mut Psp, send: bool, cb: bool, poll: bool) -> u32 {
    let (uid, buf, size, how, out) = (p.a(0), p.a(1), p.a(2), p.a(3), p.a(4));
    let clock = p.a(5);
    let Some(o) = p.obj(uid, Kind::Pipe) else { return 0x8002_019E };
    let any = how & 1 != 0;
    let can = if send { if o.b == 0 { 1 << 20 } else { o.b - o.data.len() as u32 } } else { o.data.len() as u32 };
    if can >= size || any && can > 0 {
        let n = can.min(size);
        move_pipe(p, uid, buf, n, send);
        if out != 0 { p.mem.w32(out, n) }
        serve_pipe(p, uid);
        return 0;
    }
    if poll { return 0x8002_01B4 }
    p.block(Wait { kind: if send { why::PIPE_SEND } else { why::PIPE }, id: uid, a: buf, b: size | (any as u32) << 31, out }, clock, cb)
}
fn move_pipe(p: &mut Psp, uid: u32, buf: u32, n: u32, send: bool) {
    if send { let d = p.mem.take(buf, n as usize); if let Some(o) = p.obj(uid, Kind::Pipe) { o.data.extend(d.iter().map(|b| *b as u32)) } }
    else if let Some(o) = p.obj(uid, Kind::Pipe) { let d: Vec<u8> = o.data.drain(..n as usize).map(|b| b as u8).collect(); p.mem.put(buf, &d) }
}
fn serve_pipe(p: &mut Psp, uid: u32) {
    loop {
        let mut moved = false;
        for (kind, send) in [(why::PIPE, false), (why::PIPE_SEND, true)] {
            for w in p.waiting(kind, uid) {
                let q = p.threads[w].wait;
                let Some(o) = p.obj(uid, Kind::Pipe) else { return };
                let (size, any) = (q.b & 0x7FFF_FFFF, q.b >> 31 != 0);
                let can = if send { if o.b == 0 { 1 << 20 } else { o.b - o.data.len() as u32 } } else { o.data.len() as u32 };
                if can < size && !(any && can > 0) { break }
                let n = can.min(size);
                move_pipe(p, uid, q.a, n, send);
                if q.out != 0 { p.mem.w32(q.out, n) }
                p.wake(w, 0);
                moved = true;
            }
        }
        if !moved { return }
    }
}

fn pools(v: &mut Vec<(&'static str, Call)>) {
    add!(v:
        "sceKernelCreateFpl" => |p| {
            let (attr, size, n, opt) = (p.a(2), p.a(3), p.a(4), p.a(5));
            let align = if opt != 0 && p.mem.r32(opt) >= 8 { p.mem.r32(opt + 4).max(4) } else { 4 };
            let step = (size + align - 1) & !(align - 1);
            let Some(at) = p.give(step * n, if attr & 0x4000 != 0 { 1 } else { 0 }, 0) else { return NO_MEMORY };
            p.add(Obj { kind: Kind::Fpl, name: p.text(0), attr, a: at, b: step, c: n, data: vec![0; n as usize], ..Default::default() })
        },
        "sceKernelDeleteFpl" => |p| { if let Some(a) = p.obj(p.a(0), Kind::Fpl).map(|o| o.a) { p.free(a) } delete(p, Kind::Fpl, &[why::FPL], 0x8002_019D) },
        "sceKernelAllocateFpl" => |p| cell(p, false, false), "sceKernelAllocateFplCB" => |p| cell(p, true, false), "sceKernelTryAllocateFpl" => |p| cell(p, false, true),
        "sceKernelFreeFpl" => |p| {
            let (uid, at) = (p.a(0), p.a(1));
            let Some(o) = p.obj(uid, Kind::Fpl) else { return 0x8002_019D };
            let i = (at.wrapping_sub(o.a) / o.b.max(1)) as usize;
            if i >= o.data.len() { return 0x8002_01B6 }
            o.data[i] = 0;
            if let Some(w) = p.waiting(why::FPL, uid).first().copied() { p.obj(uid, Kind::Fpl).unwrap().data[i] = 1; p.mem.w32(p.threads[w].wait.out, at); p.wake(w, 0) }
            0
        },
        "sceKernelReferFplStatus" => |p| { let at = p.a(1); let Some(o) = p.obj(p.a(0), Kind::Fpl) else { return 0x8002_019D }; let v = [o.attr, o.b, o.c, o.data.iter().filter(|x| **x == 0).count() as u32, 0]; for (i, x) in v.into_iter().enumerate() { p.mem.w32(at + 0x24 + i as u32 * 4, x) } 0 },
        "sceKernelCreateVpl" => |p| {
            let (attr, size) = (p.a(2), p.a(3) + 7 & !7);
            let Some(at) = p.give(size, if attr & 0x4000 != 0 { 1 } else { 0 }, 0) else { return NO_MEMORY };
            p.add(Obj { kind: Kind::Vpl, name: p.text(0), attr, a: at, b: size, ..Default::default() })
        },
        "sceKernelDeleteVpl" => |p| { if let Some(a) = p.obj(p.a(0), Kind::Vpl).map(|o| o.a) { p.free(a) } delete(p, Kind::Vpl, &[why::VPL], 0x8002_019C) },
        "sceKernelAllocateVpl" => |p| carve(p, false, false), "sceKernelAllocateVplCB" => |p| carve(p, true, false), "sceKernelTryAllocateVpl" => |p| carve(p, false, true),
        "sceKernelFreeVpl" => |p| {
            let (uid, at) = (p.a(0), p.a(1));
            let Some(o) = p.obj(uid, Kind::Vpl) else { return 0x8002_019C };
            let k = at.wrapping_sub(o.a + 8);
            let Some(i) = (0..o.data.len() / 2).find(|i| o.data[i * 2] == k) else { return 0x8002_01B6 };
            o.data.drain(i * 2..i * 2 + 2);
            for w in p.waiting(why::VPL, uid) {
                let q = p.threads[w].wait;
                let Some(a) = p.obj(uid, Kind::Vpl).and_then(|o| piece(o, q.a)) else { break };
                p.mem.w32(q.out, a);
                p.wake(w, 0);
            }
            0
        },
        "sceKernelReferVplStatus" => |p| { let at = p.a(1); let Some(o) = p.obj(p.a(0), Kind::Vpl) else { return 0x8002_019C }; let used: u32 = o.data.as_chunks::<2>().0.iter().map(|c| c[1]).sum(); let v = [o.attr, o.b - 0x20, o.b - 0x20 - used, 0]; for (i, x) in v.into_iter().enumerate() { p.mem.w32(at + 0x24 + i as u32 * 4, x) } 0 },
        "sceKernelCreateMsgPipe" => |p| p.add(Obj { kind: Kind::Pipe, name: p.text(0), attr: p.a(2), b: p.a(3), ..Default::default() }),
        "sceKernelDeleteMsgPipe" => |p| delete(p, Kind::Pipe, &[why::PIPE, why::PIPE_SEND], 0x8002_019E),
        "sceKernelSendMsgPipe" => |p| pipe(p, true, false, false), "sceKernelSendMsgPipeCB" => |p| pipe(p, true, true, false), "sceKernelTrySendMsgPipe" => |p| pipe(p, true, false, true),
        "sceKernelReceiveMsgPipe" => |p| pipe(p, false, false, false), "sceKernelReceiveMsgPipeCB" => |p| pipe(p, false, true, false), "sceKernelTryReceiveMsgPipe" => |p| pipe(p, false, false, true),
        "sceKernelCancelMsgPipe" => |p| { let u = p.a(0); p.obj(u, Kind::Pipe).map(|o| o.data.clear()); for w in p.waiting(why::PIPE, u).into_iter().chain(p.waiting(why::PIPE_SEND, u)) { p.wake(w, 0x8002_01A9) } 0 },
        "sceKernelReferMsgPipeStatus" => |p| { let at = p.a(1); let (b, n) = p.obj(p.a(0), Kind::Pipe).map_or((0, 0), |o| (o.b, o.data.len() as u32)); p.mem.w32(at + 0x28, b); p.mem.w32(at + 0x2C, b - n); 0 },
        "sceKernelMaxFreeMemSize" => |p| p.room().0, "sceKernelTotalFreeMemSize" => |p| p.room().1,
        "sceKernelAllocPartitionMemory" => |p| { let Some(at) = p.give(p.a(3), p.a(2), p.a(4)) else { if p.loud { let mut b = p.blocks.clone(); b.sort(); eprintln!("plein {b:X?}") } return 0x8002_00D9 }; p.add(Obj { kind: Kind::Block, name: p.text(1), a: at, b: p.a(3), ..Default::default() }) },
        "sceKernelFreePartitionMemory" => |p| { let Some(a) = p.obj(p.a(0), Kind::Block).map(|o| o.a) else { return 0x8002_00CB }; p.free(a); let u = p.a(0); p.objs.retain(|o| o.uid != u); 0 },
        "sceKernelGetBlockHeadAddr" => |p| p.obj(p.a(0), Kind::Block).map_or(0, |o| o.a),
        "sceKernelAllocMemoryBlock" => |p| { let Some(at) = p.give(p.a(2), p.a(1), 0) else { return 0x8002_00D9 }; p.add(Obj { kind: Kind::Block, name: p.text(0), a: at, b: p.a(2), ..Default::default() }) },
        "sceKernelFreeMemoryBlock" => |p| { let Some(a) = p.obj(p.a(0), Kind::Block).map(|o| o.a) else { return 0x8002_00CB }; p.free(a); let u = p.a(0); p.objs.retain(|o| o.uid != u); 0 },
        "sceKernelGetMemoryBlockAddr" => |p| { let a = p.obj(p.a(0), Kind::Block).map_or(0, |o| o.a); p.mem.w32(p.a(1), a); 0 },
        "sceKernelGetMemoryBlockPtr" => |p| { let a = p.obj(p.a(0), Kind::Block).map_or(0, |o| o.a); p.mem.w32(p.a(1), a); 0 },
        "sceKernelDevkitVersion" => |_| 0x0603_0010,
    );
}

fn cache(v: &mut Vec<(&'static str, Call)>) {
    for n in ["sceKernelDcacheWritebackAll", "sceKernelDcacheWritebackInvalidateAll", "sceKernelDcacheWritebackRange", "sceKernelDcacheWritebackInvalidateRange", "sceKernelDcacheInvalidateRange", "sceKernelDcacheWBinvAll",
        "sceKernelIcacheInvalidateAll", "sceKernelIcacheInvalidateRange", "sceKernelSetCompiledSdkVersion", "sceKernelSetCompilerVersion", "sceKernelSetCompiledSdkVersion370", "sceKernelSetCompiledSdkVersion380_390",
        "sceKernelSetCompiledSdkVersion395", "sceKernelSetCompiledSdkVersion401_402", "sceKernelSetCompiledSdkVersion500_505", "sceKernelSetCompiledSdkVersion507", "sceKernelSetCompiledSdkVersion600_602", "sceKernelSetCompiledSdkVersion603_605",
        "sceKernelSetCompiledSdkVersion606", "sceKernelPowerTick", "sceKernelPowerLock", "sceKernelPowerUnlock", "sceKernelSetGPO", "sceKernelGetGPI", "sceKernelRegisterExitCallback", "sceKernelRegisterDefaultExceptionHandler",
        "sceKernelStdin", "sceKernelRegisterDebugPutchar", "sceKernelRegisterKprintfHandler", "sceKernelRegisterUserSpaceIntrStack", "sceKernelDcacheProbe", "sceKernelIcacheProbe", "sceKernelVolatileMemUnlock",
        "scePowerSetClockFrequency", "scePowerSetBusClockFrequency", "scePowerSetCpuClockFrequency", "scePowerUnregisterCallback", "scePowerUnregitserCallback", "scePowerTick", "scePowerLock", "scePowerUnlock", "scePowerIdleTimerEnable", "scePowerIdleTimerDisable",
        "scePowerIsLowBattery", "scePowerIsBatteryCharging", "scePowerIsSuspendRequired", "sceImposeSetLanguageMode", "sceImposeSetHomePopup", "sceImposeSetUMDPopup", "sceImposeSetStatus", "sceImposeSetBacklightOffTime",
        "sceWlanGetSwitchState", "sceWlanDevIsPowerOn", "sceHprmIsRemoteExist", "sceHprmIsMicrophoneExist", "sceHprmPeekCurrentKey", "sceHprmPeekLatch", "sceHprmReadLatch", "sceHprmRegisterCallback",
        "sceCtrlSetSamplingCycle", "sceCtrlSetSamplingMode", "sceCtrlSetIdleCancelThreshold", "sceDisplaySetHoldMode", "sceDisplaySetResumeMode", "sceDisplayIsVblank", "sceGeEdramSetAddrTranslation", "sceUmdReplacePermit", "sceUmdReplaceProhibit",
        "sceUmdGetErrorStat", "sceUmdCancelWaitDriveStat", "sceUmdDeactivate", "sceKernelReleaseSubIntrHandler", "sceKernelCancelVpl", "sceKernelCancelFpl"] { v.push((n, nil)) }
    for n in ["sceKernelIsCpuIntrEnable", "sceKernelStdout", "scePowerIsPowerOnline", "scePowerIsBatteryExist", "sceHprmIsHeadphoneExist", "sceUmdCheckMedium", "sceDisplayIsForeground"] { v.push((n, one)) }
}
fn clock(p: &Psp) -> u64 { p.io.born + p.micros() }
/// Année, mois, jour, heure, minute, seconde, d'un instant en secondes depuis 1970.
fn date(t: u64) -> [u32; 6] {
    let (days, s) = ((t / 86_400) as i64 + 719_468, t % 86_400);
    let era = days / 146_097;
    let doe = days - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    [(yoe + era * 400 + (m <= 2) as i64) as u32, m as u32, (doy - (153 * mp + 2) / 5 + 1) as u32, (s / 3600) as u32, (s / 60 % 60) as u32, (s % 60) as u32]
}
fn days(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let (era, yoe) = (y.div_euclid(400), y.rem_euclid(400));
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
}
pub fn put_date(p: &Psp, at: u32, micros: u64) {
    let d = date(micros / 1_000_000);
    for (i, v) in d.into_iter().enumerate() { p.mem.w16(at + i as u32 * 2, v as u16) }
    p.mem.w32(at + 12, (micros % 1_000_000) as u32);
}
fn read_date(p: &Psp, at: u32) -> u64 {
    let v: [i64; 6] = std::array::from_fn(|i| p.mem.r16(at + i as u32 * 2) as i64);
    ((days(v[0], v[1], v[2]) * 86_400 + v[3] * 3600 + v[4] * 60 + v[5]) * 1_000_000).max(0) as u64 + p.mem.r32(at + 12) as u64
}
/// Entre l'an 1 et 1970, en microsecondes.
const AGES: u64 = 62_135_596_800_000_000;

fn pad(p: &mut Psp, flip: bool, wait: bool) -> u32 {
    let (at, n) = (p.a(0), p.a(1).clamp(1, 64));
    for i in 0..n {
        let a = at + i * 16;
        p.mem.w32(a, p.micros() as u32);
        p.mem.w32(a + 4, if flip { !p.keys } else { p.keys });
        p.mem.w32(a + 8, p.stick[0] as u32 | (p.stick[1] as u32) << 8);
        p.mem.w32(a + 12, 0);
    }
    if wait {
        if p.read_at == p.vcount { let a = p.vcount + 1; p.read_at = a; p.block(Wait { kind: why::VBLANK, a, b: n, ..Default::default() }, 0, false); } else { p.read_at = p.vcount }
    }
    n
}
fn vblank(p: &mut Psp, n: u32, cb: bool) -> u32 { let a = p.vcount + n.max(1); p.block(Wait { kind: why::VBLANK, a, ..Default::default() }, 0, cb) }

fn system(v: &mut Vec<(&'static str, Call)>) {
    cache(v);
    add!(v:
        "sceKernelStderr" => |_| 2,
        "sceKernelCpuSuspendIntr" => one, "sceKernelCpuResumeIntr" => nil, "sceKernelCpuResumeIntrWithSync" => nil,
        "sceKernelRegisterSubIntrHandler" => |p| { let h = [p.a(0), p.a(1), p.a(2), p.a(3), 0]; p.intr.retain(|x| x[..2] != h[..2]); p.intr.push(h); 0 },
        "sceKernelEnableSubIntr" => |p| { let k = [p.a(0), p.a(1)]; for h in &mut p.intr { if h[..2] == k { h[4] = 1 } } 0 },
        "sceKernelDisableSubIntr" => |p| { let k = [p.a(0), p.a(1)]; for h in &mut p.intr { if h[..2] == k { h[4] = 0 } } 0 },
        "sceKernelMemset" => |p| { p.mem.fill(p.a(0), p.a(1) as u8, p.a(2) as usize); p.a(0) },
        "sceKernelMemcpy" => |p| { p.mem.copy(p.a(0), p.a(1), p.a(2) as usize); p.a(0) },
        "sceDmacMemcpy" => |p| { p.mem.copy(p.a(0), p.a(1), p.a(2) as usize); 0 }, "sceDmacTryMemcpy" => |p| { p.mem.copy(p.a(0), p.a(1), p.a(2) as usize); 0 },
        "sceKernelExitGame" => |p| { p.ended = true; p.block(Wait { kind: why::SLEEP, ..Default::default() }, 0, false) },
        "sceKernelLoadExec" => |p| { p.ended = true; p.block(Wait { kind: why::SLEEP, ..Default::default() }, 0, false) },
        "sceKernelPrintf" => |p| { if p.loud { eprintln!("jeu : {}", p.text(0)) } 0 },
        // Modules : ceux du jeu sont chargés, ceux de Sony remplacés par les nôtres.
        "sceKernelLoadModule" => |p| { let n = p.text(0); let d = p.io.whole(&mut p.iso, &n); module(p, n, d) },
        "sceKernelLoadModuleMs" => |p| { let n = p.text(0); let d = p.io.whole(&mut p.iso, &n); module(p, n, d) },
        "sceKernelLoadModuleByID" => |p| { let fd = p.a(0); let d = p.io.rest(&mut p.iso, fd); module(p, String::new(), d) },
        "sceKernelLoadModuleBufferUsbWlan" => |p| { let d = p.mem.take(p.a(1), p.a(0) as usize); module(p, String::new(), Some(d)) },
        "sceKernelStartModule" => |p| {
            let (uid, n, args, status) = (p.a(0), p.a(1), p.a(2), p.a(3));
            let Some((entry, name)) = p.obj(uid, Kind::Module).map(|o| (o.a, o.name.clone())) else { return 0x8002_012E };
            if status != 0 { p.mem.w32(status, 0) }
            if entry == 0 { return uid }
            let Some(t) = p.new_thread(name, entry, 0x20, 0x4_0000, crate::kernel::BRIEF) else { return NO_MEMORY };
            let i = p.thread(t).unwrap();
            p.start(i, n, args);
            p.block(Wait { kind: why::END, id: t, b: uid, ..Default::default() }, 0, false);
            uid
        },
        "sceKernelStopModule" => nil, "sceKernelUnloadModule" => |p| p.a(0), "sceKernelSelfStopUnloadModule" => |p| { if p.cur != NONE { p.end_thread(p.cur, 0, false) } 0 },
        "sceKernelStopUnloadSelfModule" => |p| { if p.cur != NONE { p.end_thread(p.cur, 0, false) } 0 },
        "sceKernelGetModuleId" => one, "sceKernelGetModuleIdByAddress" => one, "sceKernelGetModuleIdList" => nil, "sceKernelQueryModuleInfo" => nil,
        "sceKernelLibcTime" => |p| { let t = (clock(p) / 1_000_000) as u32; if p.a(0) != 0 { p.mem.w32(p.a(0), t) } t },
        "sceKernelLibcClock" => |p| p.micros() as u32,
        "sceKernelLibcGettimeofday" => |p| { let t = clock(p); if p.a(0) != 0 { p.mem.w32(p.a(0), (t / 1_000_000) as u32); p.mem.w32(p.a(0) + 4, (t % 1_000_000) as u32) } 0 },
        "sceKernelUtilsMt19937Init" => |p| { p.mem.w32(p.a(0), p.a(1) | 1); 0 },
        "sceKernelUtilsMt19937UInt" => |p| { let mut x = p.mem.r32(p.a(0)) | 1; x ^= x << 13; x ^= x >> 17; x ^= x << 5; p.mem.w32(p.a(0), x); x },
        "sceKernelVolatileMemLock" => |p| { if p.a(1) != 0 { p.mem.w32(p.a(1), 0x0840_0000) } if p.a(2) != 0 { p.mem.w32(p.a(2), 0x40_0000) } 0 },
        "sceKernelVolatileMemTryLock" => |p| { if p.a(1) != 0 { p.mem.w32(p.a(1), 0x0840_0000) } if p.a(2) != 0 { p.mem.w32(p.a(2), 0x40_0000) } 0 },
        // Manette.
        "sceCtrlReadBufferPositive" => |p| pad(p, false, true), "sceCtrlReadBufferNegative" => |p| pad(p, true, true),
        "sceCtrlPeekBufferPositive" => |p| pad(p, false, false), "sceCtrlPeekBufferNegative" => |p| pad(p, true, false),
        "sceCtrlReadLatch" => latch, "sceCtrlPeekLatch" => latch,
        "sceCtrlGetSamplingMode" => |p| { p.mem.w32(p.a(0), 1); 0 },
        // Écran.
        "sceDisplaySetMode" => nil, "sceDisplayGetMode" => |p| { for (i, v) in [0, 480, 272].into_iter().enumerate() { if p.a(i) != 0 { p.mem.w32(p.a(i), v) } } 0 },
        "sceDisplaySetFrameBuf" => |p| { p.screen = [p.a(0), p.a(1), p.a(2), 0]; p.ge.guess(p.screen); 0 },
        "sceDisplayGetFrameBuf" => |p| { for i in 0..3 { if p.a(i) != 0 { p.mem.w32(p.a(i), p.screen[i]) } } 0 },
        "sceDisplayGetFramePerSec" => |p| { p.cpu.f[0] = 59.940_06; 0 },
        "sceDisplayGetVcount" => |p| p.vcount,
        "sceDisplayGetCurrentHcount" => |p| (286 - (p.vblank.saturating_sub(p.now) * 286 / (MHZ * 16_683)).min(286)) as u32,
        "sceDisplayGetAccumulatedHcount" => |p| p.vcount * 286 + (286 - (p.vblank.saturating_sub(p.now) * 286 / (MHZ * 16_683)).min(286)) as u32,
        "sceDisplayWaitVblank" => |p| vblank(p, 1, false), "sceDisplayWaitVblankCB" => |p| vblank(p, 1, true), "sceDisplayWaitVblankStart" => |p| vblank(p, 1, false), "sceDisplayWaitVblankStartCB" => |p| vblank(p, 1, true),
        "sceDisplayWaitVblankStartMulti" => |p| vblank(p, p.a(0), false), "sceDisplayWaitVblankStartMultiCB" => |p| vblank(p, p.a(0), true),
        // Dessin.
        "sceGeEdramGetAddr" => |_| 0x0400_0000, "sceGeEdramGetSize" => |_| 0x20_0000,
        "sceGeSetCallback" => |p| { let (id, a) = (p.uid(), p.a(0)); let c = [id, p.mem.r32(a), p.mem.r32(a + 4), p.mem.r32(a + 8), p.mem.r32(a + 12)]; p.ge.calls.push(c); id },
        "sceGeUnsetCallback" => |p| { let u = p.a(0); p.ge.calls.retain(|c| c[0] != u); 0 },
        "sceGeListEnQueue" => |p| enqueue(p, false), "sceGeListEnQueueHead" => |p| enqueue(p, true),
        "sceGeListDeQueue" => |p| { let u = p.a(0); p.ge.lists.retain(|l| l.uid != u); 0 },
        "sceGeListUpdateStallAddr" => |p| { let (u, s) = (p.a(0), p.a(1)); if let Some(l) = p.ge.lists.iter_mut().find(|l| l.uid == u) { l.stall = s & 0x0FFF_FFFF } draw(p); 0 },
        "sceGeListSync" => |p| { let u = p.a(0); match p.ge.lists.iter().find(|l| l.uid == u) { None => 0, Some(_) if p.a(1) != 0 => 3, Some(_) => 0 } },
        "sceGeDrawSync" => |p| if p.a(0) != 0 && p.ge.lists.iter().any(|l| l.pc != l.stall) { 2 } else { 0 },
        "sceGeBreak" => nil, "sceGeContinue" => nil,
        "sceGeGetCmd" => |p| p.ge.reg[(p.a(0) & 255) as usize] & 0xFF_FFFF | (p.a(0) & 255) << 24, "sceGeGetMtx" => nil,
        "sceGeSaveContext" => |p| { for i in 0..256 { p.mem.w32(p.a(0) + i * 4, p.ge.reg[i as usize]) } 0 },
        "sceGeRestoreContext" => |p| { for i in 0..256 { p.ge.reg[i as usize] = p.mem.r32(p.a(0) + i * 4) } 0 },
        // Disque, batterie, réglages.
        "sceUmdActivate" => |p| { p.umd = true; let c = p.io.umd_call; p.notify(c, 0x32); 0 },
        "sceUmdGetDriveStat" => |_| 0x32, "sceUmdWaitDriveStat" => nil, "sceUmdWaitDriveStatWithTimer" => nil,
        "sceUmdWaitDriveStatCB" => |p| { if p.cur != NONE { p.callbacks(p.cur); } 0 },
        "sceUmdRegisterUMDCallBack" => |p| { let c = p.a(0); p.io.umd_call = c; if p.umd { p.notify(c, 0x32) } 0 }, "sceUmdUnRegisterUMDCallBack" => |p| { p.io.umd_call = 0; 0 },
        "sceUmdGetDiscInfo" => |p| { p.mem.w32(p.a(0) + 4, 0x10); 0 },
        "scePowerRegisterCallback" => |p| { p.notify(p.a(1), 0x1000 | 0x80 | 100); 0 },
        "scePowerGetCpuClockFrequency" => |_| 222, "scePowerGetCpuClockFrequencyInt" => |_| 222, "scePowerGetBusClockFrequency" => |_| 111, "scePowerGetBusClockFrequencyInt" => |_| 111, "scePowerGetPllClockFrequencyInt" => |_| 222,
        "scePowerGetCpuClockFrequencyFloat" => |p| { p.cpu.f[0] = 222.0; 0 }, "scePowerGetBusClockFrequencyFloat" => |p| { p.cpu.f[0] = 111.0; 0 }, "scePowerGetPllClockFrequencyFloat" => |p| { p.cpu.f[0] = 222.0; 0 },
        "scePowerGetBatteryLifePercent" => |_| 100, "scePowerGetBatteryLifeTime" => |_| 300, "scePowerGetBatteryTemp" => |_| 28, "scePowerGetBatteryVolt" => |_| 4000,
        "sceImposeGetLanguageMode" => |p| { p.mem.w32(p.a(0), p.lang); p.mem.w32(p.a(1), !p.circle as u32); 0 },
        "sceImposeGetBatteryIconStatus" => |p| { p.mem.w32(p.a(0), 0); p.mem.w32(p.a(1), 3); 0 },
        "sceWlanGetEtherAddr" => |p| { p.mem.put(p.a(0), &[2, 0, 0, 0, 0, 1, 0, 0]); 0 },
        "sceOpenPSIDGetOpenPSID" => |p| { p.mem.fill(p.a(0), 7, 16); 0 },
        // Date.
        "sceRtcGetTickResolution" => |_| 1_000_000,
        "sceRtcGetCurrentTick" => |p| { p.mem.w64(p.a(0), clock(p) + AGES); 0 },
        "sceRtcGetAccumulativeTime" => |p| { let t = clock(p) + AGES; p.long(t) },
        "sceRtcGetCurrentClock" => |p| { let t = clock(p) as i64 + p.a(1) as i32 as i64 * 60_000_000; put_date(p, p.a(0), t as u64); 0 },
        "sceRtcGetCurrentClockLocalTime" => |p| { put_date(p, p.a(0), clock(p)); 0 },
        "sceRtcConvertUtcToLocalTime" => |p| { p.mem.w64(p.a(1), p.mem.r64(p.a(0))); 0 }, "sceRtcConvertLocalTimeToUTC" => |p| { p.mem.w64(p.a(1), p.mem.r64(p.a(0))); 0 },
        "sceRtcSetTick" => |p| { put_date(p, p.a(0), p.mem.r64(p.a(1)).saturating_sub(AGES)); 0 },
        "sceRtcGetTick" => |p| { p.mem.w64(p.a(1), read_date(p, p.a(0)) + AGES); 0 },
        "sceRtcGetTime_t" => |p| { p.mem.w32(p.a(1), (read_date(p, p.a(0)) / 1_000_000) as u32); 0 },
        "sceRtcGetTime64_t" => |p| { p.mem.w64(p.a(1), read_date(p, p.a(0)) / 1_000_000); 0 },
        "sceRtcSetTime_t" => |p| { put_date(p, p.a(0), p.a(1) as u64 * 1_000_000); 0 },
        "sceRtcGetDayOfWeek" => |p| (days(p.a(0) as i64, p.a(1) as i64, p.a(2) as i64) + 4).rem_euclid(7) as u32,
        "sceRtcGetDaysInMonth" => |p| { let (y, m) = (p.a(0) as i64, p.a(1) as i64); (if m == 12 { 31 } else { days(y, m + 1, 1) - days(y, m, 1) }) as u32 },
        "sceRtcIsLeapYear" => |p| { let y = p.a(0); (y % 4 == 0 && y % 100 != 0 || y % 400 == 0) as u32 },
        "sceRtcCompareTick" => |p| { let (a, b) = (p.mem.r64(p.a(0)), p.mem.r64(p.a(1))); if a < b { !0 } else { (a > b) as u32 } },
        "sceRtcTickAddTicks" => |p| add_ticks(p, 1), "sceRtcTickAddMicroseconds" => |p| add_ticks(p, 1), "sceRtcTickAddSeconds" => |p| add_ticks(p, 1_000_000),
        "sceRtcTickAddMinutes" => |p| add_ticks(p, 60_000_000), "sceRtcCheckValid" => nil,
    );
}
fn add_ticks(p: &mut Psp, k: i64) -> u32 { let n = (p.a(2) as u64 | (p.a(3) as u64) << 32) as i64; p.mem.w64(p.a(0), p.mem.r64(p.a(1)).wrapping_add(n.wrapping_mul(k) as u64)); 0 }
fn latch(p: &mut Psp) -> u32 {
    let (now, was, at) = (p.keys, p.latch[0], p.a(0));
    for (i, v) in [now & !was, was & !now, now, !now].into_iter().enumerate() { p.mem.w32(at + i as u32 * 4, v) }
    p.latch[0] = now;
    1
}
fn module(p: &mut Psp, name: String, d: Option<Vec<u8>>) -> u32 {
    let Some(d) = d else { return 0x8001_0002 };
    let (entry, name) = match p.load(&d) { Ok((e, _, n)) => (e, n), Err(e) => { if p.loud { eprintln!("module {name} : {e}") } (0, name) } };
    p.add(Obj { kind: Kind::Module, name, a: entry, ..Default::default() })
}
fn enqueue(p: &mut Psp, first: bool) -> u32 {
    let uid = p.uid();
    let l = crate::ge::List { uid, pc: p.a(0) & 0x0FFF_FFFF, stall: p.a(1) & 0x0FFF_FFFF, call: p.a(2), ..Default::default() };
    if first { p.ge.lists.insert(0, l) } else { p.ge.lists.push(l) }
    draw(p);
    uid
}
fn draw(p: &mut Psp) {
    let cost = p.ge.run(&p.mem, p.now);
    p.now += cost;
}
