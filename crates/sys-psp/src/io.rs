//! Les fichiers : ceux du disque, et une carte mémoire gardée avec la partie.

use crate::hle::{add, put_date};
use crate::iso::{Entry, Iso};
use crate::kernel::*;
use emu_core::{Persist, StateIo};

#[derive(Default)]
pub struct File { pub fd: u32, pub path: String, pub kind: u32, pub lba: u32, pub size: u64, pub pos: u64, pub done: bool, pub result: u64, pub call: [u32; 2], pub list: Vec<Item>, pub write: bool, /// Quand la réponse gardée arrive.
    pub ready: u64 }
#[derive(Default, Clone)]
pub struct Item { pub name: String, pub lba: u32, pub size: u32, pub dir: bool }
impl Persist for Item { fn persist(&mut self, s: &mut StateIo) { word(&mut self.name, s); self.lba.persist(s); self.size.persist(s); self.dir.persist(s) } }
impl Persist for File {
    fn persist(&mut self, s: &mut StateIo) {
        word(&mut self.path, s);
        self.fd.persist(s); self.kind.persist(s); self.lba.persist(s); self.size.persist(s); self.pos.persist(s); self.done.persist(s); self.result.persist(s); self.call.persist(s); self.write.persist(s);
        list(&mut self.list, s);
    }
}
const DISC: u32 = 0;
const CARD: u32 = 1;
const DIR: u32 = 2;
/// Le disque lu par secteurs, et non par octets.
const RAW: u32 = 3;
const NOT_FOUND: u32 = 0x8001_0002;
const BAD: u32 = 0x8001_0009;

#[derive(Default)]
pub struct Io {
    pub files: Vec<File>, pub cwd: String,
    /// La carte mémoire : chemin en majuscules, contenu.
    pub card: std::collections::BTreeMap<String, Vec<u8>>,
    pub dirty: bool, pub umd_call: u32, pub born: u64,
}
impl Persist for Io {
    fn persist(&mut self, s: &mut StateIo) { list(&mut self.files, s); word(&mut self.cwd, s); self.umd_call.persist(s); self.born.persist(s) }
}
impl Io {
    /// Sorte de support, et chemin sans son nom.
    fn split(&self, path: &str) -> (u32, String) {
        let full = if path.contains(':') { path.to_string() } else { format!("{}/{path}", self.cwd) };
        let (dev, rest) = full.split_once(':').unwrap_or(("disc0", &full));
        let mut parts: Vec<&str> = vec![];
        for p in rest.split(['/', '\\']) { match p { "" | "." => {} ".." => { parts.pop(); } p => parts.push(p) } }
        let clean = parts.join("/");
        match dev.trim_end_matches(char::is_numeric).to_ascii_lowercase().as_str() {
            "umd" if clean.is_empty() => (RAW, clean),
            "ms" | "fatms" | "host" => (CARD, clean.to_ascii_uppercase()),
            "flash" => (9, clean),
            _ => (DISC, clean),
        }
    }
    /// « sce_lbn0x123_size0x456 » : un endroit du disque, sans nom.
    fn place(path: &str) -> Option<(u32, u32)> {
        let t = path.to_ascii_lowercase();
        let hex = |t: &str| { let t = t.trim_start_matches("0x"); u32::from_str_radix(&t[..t.find(|c: char| !c.is_ascii_hexdigit()).unwrap_or(t.len())], 16).ok() };
        let (a, b) = t.strip_prefix("sce_lbn")?.split_once("_size")?;
        Some((hex(a)?, hex(b)?))
    }
    pub fn open(&mut self, iso: &mut Iso, path: &str, how: u32) -> Result<File, u32> {
        let (dev, clean) = self.split(path);
        let mut f = File { path: clean.clone(), kind: dev, write: how & 2 != 0, ..Default::default() };
        match dev {
            RAW => f.size = iso.size() / 2048,
            DISC => {
                if let Some((lba, size)) = Self::place(&clean) { (f.lba, f.size) = (lba, size as u64) }
                else { let e = iso.find(&clean).filter(|e| !e.dir).ok_or(NOT_FOUND)?; (f.lba, f.size) = (e.lba, e.size as u64) }
            }
            CARD => {
                if how & 0x200 == 0 && !self.card.contains_key(&clean) { return Err(NOT_FOUND) }
                if how & 0x800 != 0 && self.card.contains_key(&clean) { return Err(0x8001_0011) }
                let d = self.card.entry(clean).or_default();
                if how & 0x400 != 0 { d.clear() }
                f.size = d.len() as u64;
                if how & 0x100 != 0 { f.pos = f.size }
                self.dirty |= f.write;
            }
            _ => return Err(NOT_FOUND),
        }
        Ok(f)
    }
    fn insert(&mut self, mut f: File) -> u32 {
        f.fd = (3..).find(|n| self.files.iter().all(|x| x.fd != *n)).unwrap();
        self.files.push(f);
        self.files.last().unwrap().fd
    }
    fn read(&mut self, iso: &mut Iso, fd: u32, n: usize) -> Option<Vec<u8>> {
        let f = self.files.iter_mut().find(|f| f.fd == fd)?;
        let n = (n as u64).min(f.size.saturating_sub(f.pos)) as usize;
        let at = f.pos;
        f.pos += n as u64;
        Some(match f.kind {
            DISC => { let mut d = vec![0; n]; iso.read(f.lba as u64 * 2048 + at, &mut d); d }
            RAW => { let mut d = vec![0; n * 2048]; iso.read(at * 2048, &mut d); d }
            _ => self.card.get(&f.path).and_then(|d| d.get(at as usize..at as usize + n)).map(<[u8]>::to_vec).unwrap_or_default(),
        })
    }
    pub fn whole(&mut self, iso: &mut Iso, path: &str) -> Option<Vec<u8>> {
        let f = self.open(iso, path, 1).ok()?;
        let n = f.size as usize;
        let fd = self.insert(f);
        let d = self.read(iso, fd, n);
        self.files.retain(|f| f.fd != fd);
        d
    }
    pub fn rest(&mut self, iso: &mut Iso, fd: u32) -> Option<Vec<u8>> { self.read(iso, fd, 32 << 20) }
    fn stat(&mut self, iso: &mut Iso, path: &str) -> Option<Item> {
        let (dev, clean) = self.split(path);
        let item = |e: Entry| Item { name: e.name, lba: e.lba, size: e.size, dir: e.dir };
        match dev {
            DISC => Self::place(&clean).map(|(lba, size)| Item { name: clean.clone(), lba, size, dir: false }).or_else(|| iso.find(&clean).map(item)),
            CARD => self.card.get(&clean).map(|d| Item { name: clean.clone(), size: d.len() as u32, ..Default::default() }).or_else(|| {
                (clean.is_empty() || self.card.keys().any(|k| k.starts_with(&format!("{clean}/")))).then(|| Item { name: clean.clone(), dir: true, ..Default::default() })
            }),
            _ => None,
        }
    }
    fn folder(&mut self, iso: &mut Iso, path: &str) -> Option<Vec<Item>> {
        let (dev, clean) = self.split(path);
        let dot = |n: &str| Item { name: n.into(), dir: true, ..Default::default() };
        match dev {
            DISC | RAW => { let e = iso.find(&clean).filter(|e| e.dir)?; Some(iso.list(&e).into_iter().map(|e| Item { name: e.name, lba: e.lba, size: e.size, dir: e.dir }).collect()) }
            CARD => {
                let head = if clean.is_empty() { String::new() } else { format!("{clean}/") };
                let mut out = vec![dot("."), dot("..")];
                for (k, d) in &self.card {
                    let Some(r) = k.strip_prefix(&head) else { continue };
                    match r.split_once('/') { Some((n, _)) => if !out.iter().any(|x| x.name == n) { out.push(dot(n)) }, None => if !r.is_empty() { out.push(Item { name: r.into(), size: d.len() as u32, ..Default::default() }) } }
                }
                (out.len() > 2 || clean.is_empty()).then_some(out)
            }
            _ => None,
        }
    }

    pub fn pack(&self) -> Vec<u8> {
        let mut o = b"PSPCARD1".to_vec();
        for (k, d) in &self.card {
            o.extend((k.len() as u32).to_le_bytes()); o.extend(k.as_bytes());
            o.extend((d.len() as u32).to_le_bytes()); o.extend(d);
        }
        o
    }
    pub fn unpack(&mut self, d: &[u8]) {
        let Some(mut d) = d.strip_prefix(b"PSPCARD1") else { return };
        self.card.clear();
        let mut part = || -> Option<Vec<u8>> {
            let (n, r) = d.split_first_chunk::<4>()?;
            let n = u32::from_le_bytes(*n) as usize;
            let v = r.get(..n)?.to_vec();
            d = &r[n..];
            Some(v)
        };
        while let (Some(k), Some(v)) = (part(), part()) { self.card.insert(String::from_utf8_lossy(&k).into_owned(), v); }
    }
}

fn put_stat(p: &Psp, at: u32, i: &Item) {
    p.mem.fill(at, 0, 0x58);
    p.mem.w32(at, if i.dir { 0x11FF } else { 0x21FF });
    p.mem.w32(at + 4, if i.dir { 0x10 } else { 0x20 });
    p.mem.w32(at + 8, i.size);
    for k in 0..3 { put_date(p, at + 16 + k * 16, 1_200_000_000_000_000) }
    p.mem.w32(at + 64, i.lba);
}
fn open(p: &mut Psp) -> Result<u32, u32> {
    let (n, how) = (p.text(0), p.a(1));
    let f = p.io.open(&mut p.iso, &n, how);
    if p.loud { eprintln!("ouvre {n} : {}", f.is_ok()) }
    f.map(|f| p.io.insert(f))
}
fn read(p: &mut Psp) -> u32 {
    let (fd, at, n) = (p.a(0), p.a(1), p.a(2));
    if n as i32 <= 0 { return 0 }
    let Some(d) = p.io.read(&mut p.iso, fd, n as usize) else { return BAD };
    p.mem.put(at, &d);
    let raw = p.io.files.iter().any(|f| f.fd == fd && f.kind == RAW);
    if raw { d.len() as u32 / 2048 } else { d.len() as u32 }
}
fn write(p: &mut Psp) -> u32 {
    let (fd, d) = (p.a(0), p.mem.take(p.a(1), p.a(2) as usize));
    if fd == 1 || fd == 2 { if p.loud { eprint!("jeu : {}", String::from_utf8_lossy(&d)) } return d.len() as u32 }
    let Some(f) = p.io.files.iter_mut().find(|f| f.fd == fd && f.kind == CARD) else { return BAD };
    let v = p.io.card.entry(f.path.clone()).or_default();
    let end = f.pos as usize + d.len();
    if v.len() < end { v.resize(end, 0) }
    v[f.pos as usize..end].copy_from_slice(&d);
    (f.pos, f.size) = (end as u64, v.len() as u64);
    p.io.dirty = true;
    d.len() as u32
}
fn seek(p: &mut Psp, wide: bool) -> u64 {
    let (to, from) = if wide { ((p.a(2) as u64 | (p.a(3) as u64) << 32) as i64, p.a(4)) } else { (p.a(1) as i32 as i64, p.a(2)) };
    let fd = p.a(0);
    let Some(f) = p.io.files.iter_mut().find(|f| f.fd == fd) else { return BAD as i32 as i64 as u64 };
    let base = match from { 0 => 0, 1 => f.pos as i64, _ => f.size as i64 };
    f.pos = (base + to).max(0) as u64;
    f.pos
}
/// Une demande « pour plus tard » : elle est faite tout de suite, et sa réponse gardée un petit instant :
/// certains jeux prennent une réponse immédiate pour un échec.
fn later(p: &mut Psp, fd: u32, v: u64) -> u32 {
    let ready = p.now + 150 * MHZ;
    let Some(f) = p.io.files.iter_mut().find(|f| f.fd == fd) else { return BAD };
    (f.done, f.result, f.ready) = (true, v, ready);
    let c = f.call;
    if c[0] != 0 { p.notify_at(ready, c[0], c[1]) }
    0
}
fn collect(p: &mut Psp, at: u32, wait: bool, cb: bool) -> u32 {
    let (fd, now) = (p.a(0), p.now);
    if cb && p.cur != NONE { p.callbacks(p.cur); }
    let Some(f) = p.io.files.iter_mut().find(|f| f.fd == fd) else { return BAD };
    if !f.done { return 0x8002_032A }
    let left = f.ready.saturating_sub(now);
    if left > 0 && !wait { return 1 }
    f.done = false;
    let (v, close) = (f.result, f.kind == 99);
    p.mem.w64(at, v);
    if close { p.io.files.retain(|f| f.fd != fd) }
    if left > 0 { p.sleep(left / MHZ + 1, cb) } else { 0 }
}
fn long(v: u32) -> u64 { v as i32 as i64 as u64 }

pub fn table(v: &mut Vec<(&'static str, Call)>) {
    add!(v:
        "sceIoOpen" => |p| open(p).unwrap_or_else(|e| e),
        "sceIoOpenAsync" => |p| {
            let r = open(p);
            let fd = r.unwrap_or_else(|_| p.io.insert(File { kind: 99, ..Default::default() }));
            later(p, fd, r.map_or_else(long, |f| f as u64));
            fd
        },
        "sceIoClose" => |p| { let fd = p.a(0); let n = p.io.files.len(); p.io.files.retain(|f| f.fd != fd); if n == p.io.files.len() { BAD } else { 0 } },
        "sceIoCloseAsync" => |p| { let fd = p.a(0); if let Some(f) = p.io.files.iter_mut().find(|f| f.fd == fd) { f.kind = 99 } later(p, fd, 0) },
        "sceIoRead" => read, "sceIoReadAsync" => |p| { let v = read(p); later(p, p.a(0), long(v)) },
        "sceIoWrite" => write, "sceIoWriteAsync" => |p| { let v = write(p); later(p, p.a(0), long(v)) },
        "sceIoLseek" => |p| { let v = seek(p, true); p.long(v) }, "sceIoLseek32" => |p| seek(p, false) as u32,
        "sceIoLseekAsync" => |p| { let v = seek(p, true); later(p, p.a(0), v) }, "sceIoLseek32Async" => |p| { let v = seek(p, false); later(p, p.a(0), v) },
        "sceIoWaitAsync" => |p| collect(p, p.a(1), true, false), "sceIoWaitAsyncCB" => |p| collect(p, p.a(1), true, true), "sceIoPollAsync" => |p| collect(p, p.a(1), false, false), "sceIoGetAsyncStat" => |p| collect(p, p.a(2), p.a(1) == 0, false),
        "sceIoSetAsyncCallback" => |p| {
            let (fd, c) = (p.a(0), [p.a(1), p.a(2)]);
            let Some(f) = p.io.files.iter_mut().find(|f| f.fd == fd) else { return BAD };
            f.call = c;
            // Le travail peut être déjà fini.
            let ready = f.ready;
            if f.done && c[0] != 0 { p.notify_at(ready.max(p.now), c[0], c[1]) }
            0
        },
        "sceIoChangeAsyncPriority" => |_| 0, "sceIoCancel" => |_| 0, "sceIoSync" => |_| 0, "sceIoChstat" => |_| 0, "sceIoAssign" => |_| 0, "sceIoUnassign" => |_| 0, "sceIoMkdir" => |_| 0, "sceIoRmdir" => |_| 0,
        "sceIoChdir" => |p| { p.io.cwd = p.text(0).trim_end_matches('/').to_string(); 0 },
        "sceIoGetstat" => |p| { let n = p.text(0); match p.io.stat(&mut p.iso, &n) { Some(i) => { put_stat(p, p.a(1), &i); 0 } None => NOT_FOUND } },
        "sceIoDopen" => |p| { let n = p.text(0); match p.io.folder(&mut p.iso, &n) { Some(list) => p.io.insert(File { kind: DIR, list, ..Default::default() }), None => NOT_FOUND } },
        "sceIoDread" => |p| {
            let (fd, at) = (p.a(0), p.a(1));
            let Some(f) = p.io.files.iter_mut().find(|f| f.fd == fd && f.kind == DIR) else { return BAD };
            let i = f.pos as usize;
            f.pos += 1;
            let Some(e) = f.list.get(i).cloned() else { return 0 };
            put_stat(p, at, &e);
            p.mem.put_text(at + 0x58, &e.name, 256);
            1
        },
        "sceIoDclose" => |p| { let fd = p.a(0); p.io.files.retain(|f| f.fd != fd); 0 },
        "sceIoRemove" => |p| { let n = p.text(0); let (d, k) = p.io.split(&n); if d == CARD && p.io.card.remove(&k).is_some() { p.io.dirty = true; 0 } else { NOT_FOUND } },
        "sceIoRename" => |p| { let ((d, a), (_, b)) = (p.io.split(&p.text(0)), p.io.split(&p.text(1))); if d != CARD { return NOT_FOUND } match p.io.card.remove(&a) { Some(v) => { p.io.card.insert(b, v); p.io.dirty = true; 0 } None => NOT_FOUND } },
        "sceIoGetDevType" => |_| 0x10,
        "sceIoIoctl" => ioctl, "sceIoIoctlAsync" => |p| { let v = ioctl(p); later(p, p.a(0), long(v)) },
        "sceIoDevctl" => |p| {
            let (dev, cmd, inp, out) = (p.text(0), p.a(1), p.a(2), p.a(4));
            match cmd {
                0x0202_5801 | 0x0202_5806 | 0x0242_5823 => { if out != 0 { p.mem.w32(out, if cmd == 0x0202_5801 { 4 } else { 1 }) } 0 }
                0x0241_5821 | 0x0201_5804 => { let c = p.mem.r32(inp); p.notify(c, 1); 0 }
                0x0242_5818 => { let a = p.mem.r32(inp); for (i, v) in [0x1_0000, 0xC000, 0xC000, 512, 64].into_iter().enumerate() { p.mem.w32(a + i as u32 * 4, v) } 0 }
                0x01F2_0001 => { p.mem.w32(out + 4, 0x10); 0 }
                0x01F2_0002 | 0x01F2_0003 => { let n = (p.iso.size() / 2048) as u32; p.mem.w32(out, n); 0 }
                0x01F0_0003 | 0x01F1_00A3..=0x01F1_00A6 => 0,
                _ => { if p.loud { eprintln!("devctl {dev} {cmd:X}") } 0 }
            }
        },
    );
}
fn ioctl(p: &mut Psp) -> u32 {
    let (fd, cmd, inp, out) = (p.a(0), p.a(1), p.a(2), p.a(4));
    let Some(f) = p.io.files.iter_mut().find(|f| f.fd == fd) else { return BAD };
    match cmd {
        0x0102_0004 => { let v = f.pos as u32; p.mem.w32(out, v) }
        0x0102_0006 => { let v = f.lba; p.mem.w32(out, v) }
        0x0102_0007 => { let v = f.size; p.mem.w64(out, v) }
        0x0101_0005 => { let (o, w) = (p.mem.r64(inp), p.mem.r32(inp + 12)); let base = match w { 0 => 0, 1 => f.pos, _ => f.size }; f.pos = base.wrapping_add(o) }
        0x0102_0003 => p.mem.w32(out, 2048),
        0x0103_0008 => { let n = p.mem.r32(inp) as usize; let d = p.io.read(&mut p.iso, fd, n).unwrap_or_default(); p.mem.put(out, &d); return d.len() as u32 }
        _ => {}
    }
    0
}
