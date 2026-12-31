//! PlayStation Portable, écrite d'après la documentation publique de la console. Le système de Sony
//! est entièrement refait : il ne faut aucun fichier en plus du jeu.

mod chip;
mod cpu;
mod film;
mod fine;
mod font;
mod four;
mod ge;
mod hle;
mod inflate;
mod io;
pub mod iso;
#[cfg(all(target_arch = "aarch64", target_os = "android"))]
mod jit;
mod kernel;
mod mem;
mod music;
mod sound;
mod utility;
mod vfpu;

use emu_core::{Button, Core, Frame, Input, Kind, Media, Region, SettingDef, Settings, StateIo, System, SystemInfo, cheat::Patch, pace::Pace};
use kernel::Psp;

static SETTINGS: [SettingDef; 7] = [
    SettingDef { key: "psp.scale", group: "Finesse", label: "Résolution de l'image", help: "Si le jeu ralentit, baissez.",
        kind: Kind::Choice(&[("auto", "Automatique"), ("1", "×1, comme la vraie console"), ("2", "×2"), ("3", "×3"), ("4", "×4")]), restart: false },
    SettingDef { key: "psp.chip", group: "Finesse", label: "Dessiner avec la puce graphique", help: "Soulage le processeur en ×2 et plus. À désactiver si l'image saccade ou a un défaut.", kind: Kind::Bool(true), restart: false },
    SettingDef { key: "psp.surface", group: "Finesse", label: "Textures vues de près", help: "",
        kind: Kind::Choice(&[("origin", "D'origine"), ("blocky", "Gros pixels nets")]), restart: false },
    SettingDef { key: "psp.cross", group: "Console", label: "Rôle de la croix", help: "",
        kind: Kind::Choice(&[("cross", "Croix"), ("stick", "Remplace le stick")]), restart: false },
    SettingDef { key: "psp.stick", group: "Console", label: "Sensibilité du stick (%)", help: "À baisser si le personnage part trop vite.", kind: Kind::Int { default: 100, min: 60, max: 140 }, restart: false },
    SettingDef { key: "psp.confirm", group: "Console", label: "Bouton pour valider", help: "",
        kind: Kind::Choice(&[("cross", "Croix"), ("circle", "Rond")]), restart: true },
    SettingDef { key: "psp.lang", group: "Console", label: "Langue des jeux", help: "Seulement si le jeu contient cette langue.",
        kind: Kind::Choice(&[("auto", "Celle des menus"), ("fr", "Français"), ("en", "Anglais"), ("ja", "Japonais"), ("es", "Espagnol"), ("de", "Allemand"), ("it", "Italien")]), restart: true },
];

static INFO: SystemInfo = SystemInfo {
    id: "psp",
    name: "PSP",
    extensions: &["iso", "cso"],
    fps: 60.0 / 1.001,
    audio_rate: 44_100.0,
    buttons: &[
        Button::Up, Button::Down, Button::Left, Button::Right, Button::B, Button::A, Button::Y, Button::X,
        Button::L, Button::R, Button::Select, Button::Start,
    ],
    settings: &SETTINGS,
    firmware: &[],
};
pub static SYSTEMS: [System; 1] = [System { info: &INFO, load: |m, s| Ok(Box::new(Portable::new(m, s)?)) }];

pub struct Portable { psp: Psp, codes: Vec<Patch>, /** La résolution se règle toute seule. */ pace: Option<Pace>, /** La croix remplace le stick. */ cross: bool, range: f32 }

fn build(mut iso: iso::Iso, lang: u32) -> Result<Psp, String> {
    let sfo = iso.file("PSP_GAME/PARAM.SFO").ok_or("ce n'est pas un jeu PSP")?;
    let get = |k: &str| iso::sfo(&sfo, k).map(|v| String::from_utf8_lossy(&v).trim_end_matches('\0').to_string()).unwrap_or_default();
    let (id, title) = (get("DISC_ID"), get("TITLE"));
    let names = hle::table();
    let nids = names.iter().enumerate().map(|(i, n)| (kernel::nid(n.0), i as u32)).chain(hle::ALIASES.iter().filter_map(|(k, n)| Some((*k, names.iter().position(|x| x.0 == *n)? as u32)))).collect();
    let mut p = Psp {
        #[cfg(all(target_arch = "aarch64", target_os = "android"))]
        jit: jit::Jit::new(),
        cpu: Default::default(), mem: std::sync::Arc::new(mem::Mem::new()), iso, now: 0, vblank: kernel::MHZ * 16_683, vcount: 0, frame: false,
        threads: vec![], cur: kernel::NONE, turns: 0, next_uid: 0x100, objs: vec![], blocks: vec![], exports: vec![], wanted: vec![], gp: 0, stack: 0x4_0000, intr: vec![],
        nested: 0, returned: false, ge: ge::Ge::new(), io: Default::default(), snd: Default::default(), ui: Default::default(), film: Default::default(), tunes: vec![],
        screen: [0x0400_0000, 512, 3, 0], keys: 0, stick: [128; 2], latch: [0; 2], read_at: 0, umd: false, id, title, names, nids, strange: vec![],
        loud: std::env::var("PSP_LOG").is_ok(), ended: false, lang, circle: false,
    };
    p.io.cwd = "disc0:/PSP_GAME/USRDIR".into();
    p.io.born = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1_700_000_000_000_000, |d| d.as_micros() as u64);
    p.boot()?;
    Ok(p)
}

impl Portable {
    fn new(mut m: Media, s: &Settings) -> Result<Self, String> {
        let from: Box<dyn emu_core::Source> = if !m.disc.is_empty() { m.disc.remove(0).1 } else { Box::new(m.rom) };
        let lang = match s.text("psp.lang") { "ja" => 0, "fr" => 2, "es" => 3, "de" => 4, "it" => 5, _ => 1 };
        let mut c = Self { psp: build(iso::Iso::open(from)?, lang)?, codes: vec![], pace: None, cross: false, range: 1.0 };
        c.psp.circle = s.text("psp.confirm") == "circle";
        c.configure(s);
        Ok(c)
    }
}

/// Boutons, dans l'ordre des bits de la console.
const KEYS: [(u32, Button); 12] = [
    (0x1, Button::Select), (0x8, Button::Start), (0x10, Button::Up), (0x20, Button::Right), (0x40, Button::Down), (0x80, Button::Left),
    (0x100, Button::L), (0x200, Button::R), (0x1000, Button::X), (0x2000, Button::A), (0x4000, Button::B), (0x8000, Button::Y),
];

/// Range côte à côte les points de chaque colonne ajoutée.
fn weave(to: &mut [[u8; 4]], from: &[[u32; 32]]) {
    fn go<const N: usize>(to: &mut [[u8; 4]], from: &[[u32; 32]]) {
        let from: &[[u32; 32]; N] = from.try_into().unwrap();
        for (x, d) in to.as_chunks_mut::<N>().0.iter_mut().enumerate().take(32) { for i in 0..N { d[i] = from[i][x].to_le_bytes() } }
    }
    match from.len() { 1 => go::<1>(to, from), 2 => go::<2>(to, from), 3 => go::<3>(to, from), _ => go::<4>(to, from) }
}

impl Core for Portable {
    fn info(&self) -> &'static SystemInfo { &INFO }

    fn run_frame(&mut self, input: &Input, out: &mut Frame) {
        let since = std::time::Instant::now();
        let p = &mut self.psp;
        p.keys = KEYS.iter().fold(0, |k, (b, x)| k | if input.pads[0].pressed(*x) { *b } else { 0 });
        let mut stick = input.stick;
        if self.cross {
            let way = |a: u32, b: u32| (p.keys & b != 0) as i32 as f32 - (p.keys & a != 0) as i32 as f32;
            stick = [stick[0] + way(0x80, 0x20), stick[1] + way(0x10, 0x40)];
            p.keys &= !0xF0;
        }
        p.stick = stick.map(|v| (128.0 + v.clamp(-1.0, 1.0) * self.range * 127.0).clamp(0.0, 255.0) as u8);
        p.run_frame();
        for c in &self.codes {
            let a = 0x0800_0000 + c.addr;
            if c.compare.is_some_and(|v| v != p.mem.r8(a) as u16) { continue }
            if c.wide { p.mem.w16(a, c.value) } else { p.mem.w8(a, c.value as u8) }
        }
        p.ge.ready(p.screen[0], p.screen[1] * 272 * if p.screen[2] == 3 { 4 } else { 2 });
        let [at, pitch, format, _] = p.screen;
        let size = if format == 3 { 4 } else { 2 };
        let shown = p.ge.show(&p.mem, p.screen, since, &mut out.pixels);
        let n = p.ge.scale();
        let fine = p.ge.fine.clone().filter(|f| f.scale == n);
        (out.width, out.height, out.pixel_aspect) = (480 * n, 272 * n, 1.0);
        let vram = at & 0x0F80_0000 == 0x0400_0000;
        if let Some(f) = fine.as_ref().filter(|_| vram) { f.catch_up(&p.mem, (at & 0x1F_FFFF) as usize, (pitch * size * 272) as usize) }
        out.pixels.resize(480 * n * 272 * n, [0, 0, 0, 255]);
        // Par morceaux de 64 octets : là où tous les exemplaires se valent, un seul est lu.
        let fine = fine.as_ref().filter(|_| vram).map(|f| (f, (0..n * n).map(|k| f.sheet(k, &p.mem)).collect::<Vec<_>>()));
        if at == 0 { out.pixels.fill([0, 0, 0, 255]) } else if !shown {
            let step = (64 / size) as usize;
            for (y, rows) in out.pixels.chunks_exact_mut(480 * n * n).enumerate() {
                for x0 in (0..480).step_by(step) {
                    let from = at + y as u32 * pitch * size + x0 as u32 * size;
                    let len = step.min(480 - x0);
                    let alone = [ge::opened(&p.mem.block(from), format); 1];
                    for (l, row) in rows.chunks_exact_mut(480 * n).enumerate() {
                        let to = &mut row[x0 * n..(x0 + len) * n];
                        match &fine {
                            Some((f, sheets)) if !f.same((from & 0x1F_FFFF) as usize, len * size as usize) => {
                                let mut c = [[0; 32]; 4];
                                for (c, s) in c.iter_mut().zip(&sheets[l * n..][..n]) { *c = ge::opened(&s.block(from), format) }
                                weave(to, &c[..n]);
                            }
                            _ => match n { 1 => weave(to, &alone), 2 => weave(to, &[alone[0]; 2]), 3 => weave(to, &[alone[0]; 3]), _ => weave(to, &[alone[0]; 4]) },
                        }
                    }
                }
            }
        }
        out.audio.clear();
        p.snd.listen(p.now, &mut out.audio);
        let room = std::time::Duration::from_micros(16_683);
        if let Some(q) = &mut self.pace && q.told(since.elapsed(), room) { let n = q.level as usize; p.ge.refine(n, p.ge.chip(), &p.mem) }
    }

    fn reset(&mut self) {
        let p = &mut self.psp;
        let empty = iso::Iso::open(Box::new(vec![0u8; 32])).unwrap();
        let (iso, card) = (std::mem::replace(&mut p.iso, empty), std::mem::take(&mut p.io.card));
        let (scale, chip, circle, blocky) = (p.ge.scale(), p.ge.chip(), p.circle, p.ge.blocky);
        if let Ok(mut n) = build(iso, p.lang) { n.io.card = card; n.circle = circle; n.ge.blocky = blocky; n.ge.refine(scale, chip, &n.mem); *p = n }
    }
    fn configure(&mut self, s: &Settings) {
        (self.cross, self.range) = (s.text("psp.cross") == "stick", s.int("psp.stick") as f32 / 100.0);
        self.psp.ge.finish();
        self.psp.ge.blocky = s.text("psp.surface") == "blocky";
        let scale = match s.text("psp.scale").parse::<u32>() {
            Ok(n) => { self.pace = None; n.clamp(1, 4) }
            _ => self.pace.get_or_insert_with(|| Pace::rising(4)).level,
        };
        self.psp.ge.refine(scale as usize, s.bool("psp.chip"), &self.psp.mem);
    }

    fn save_ram(&self) -> Option<Vec<u8>> { Some(self.psp.io.pack()) }
    fn load_save_ram(&mut self, d: &[u8]) { self.psp.io.unpack(d) }
    fn take_save_dirty(&mut self) -> bool { std::mem::take(&mut self.psp.io.dirty) }
    fn sticks(&self) -> bool { true }
    fn set_cheats(&mut self, list: &[Patch]) { self.codes = list.to_vec() }
    fn memory(&self, r: Region) -> &[u8] { if r == Region::Ram { self.psp.mem.ram() } else { &[] } }

    fn save_state(&mut self) -> Vec<u8> { self.psp.ge.finish(); StateIo::save(b"MPSP0001", &mut self.psp) }
    fn load_state(&mut self, d: &[u8]) -> Result<(), String> { self.psp.ge.finish(); StateIo::load(b"MPSP0001", d, &mut self.psp)?; self.psp.ge.forget(&self.psp.mem); Ok(()) }
}
