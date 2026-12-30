//! PlayStation Portable, écrite d'après la documentation publique de la console. Le système de Sony
//! est entièrement refait : il ne faut aucun fichier en plus du jeu.

mod cpu;
mod film;
mod font;
mod ge;
mod hle;
mod inflate;
mod io;
mod iso;
mod kernel;
mod mem;
mod music;
mod sound;
mod utility;
mod vfpu;

use emu_core::{Button, Core, Frame, Input, Kind, Media, Region, SettingDef, Settings, StateIo, System, SystemInfo, cheat::Patch};
use kernel::Psp;

static SETTINGS: [SettingDef; 1] = [
    SettingDef { key: "psp.lang", group: "Console", label: "Langue des jeux", help: "Beaucoup de jeux PSP parlent plusieurs langues et suivent ce choix.",
        kind: Kind::Choice(&[("fr", "Français"), ("en", "Anglais"), ("ja", "Japonais"), ("es", "Espagnol"), ("de", "Allemand"), ("it", "Italien")]), restart: true },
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

pub struct Portable { psp: Psp, codes: Vec<Patch> }

fn build(mut iso: iso::Iso, lang: u32) -> Result<Psp, String> {
    let sfo = iso.file("PSP_GAME/PARAM.SFO").ok_or("ce n'est pas un jeu PSP")?;
    let get = |k: &str| iso::sfo(&sfo, k).map(|v| String::from_utf8_lossy(&v).trim_end_matches('\0').to_string()).unwrap_or_default();
    let (id, title) = (get("DISC_ID"), get("TITLE"));
    let names = hle::table();
    let nids = names.iter().enumerate().map(|(i, n)| (kernel::nid(n.0), i as u32)).chain(hle::ALIASES.iter().filter_map(|(k, n)| Some((*k, names.iter().position(|x| x.0 == *n)? as u32)))).collect();
    let mut p = Psp {
        cpu: Default::default(), mem: std::sync::Arc::new(mem::Mem::new()), iso, now: 0, vblank: kernel::MHZ * 16_683, vcount: 0, frame: false,
        threads: vec![], cur: kernel::NONE, turns: 0, next_uid: 0x100, objs: vec![], blocks: vec![], exports: vec![], wanted: vec![], gp: 0, stack: 0x4_0000, intr: vec![],
        nested: 0, returned: false, ge: ge::Ge::new(), io: Default::default(), snd: Default::default(), ui: Default::default(), film: Default::default(), tunes: vec![],
        screen: [0x0400_0000, 512, 3, 0], keys: 0, stick: [128; 2], latch: [0; 2], read_at: 0, umd: false, id, title, names, nids, strange: vec![],
        loud: std::env::var("PSP_LOG").is_ok(), ended: false, lang,
    };
    p.io.cwd = "disc0:/PSP_GAME/USRDIR".into();
    p.io.born = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1_700_000_000_000_000, |d| d.as_micros() as u64);
    p.boot()?;
    Ok(p)
}

impl Portable {
    fn new(mut m: Media, s: &Settings) -> Result<Self, String> {
        let from: Box<dyn emu_core::Source> = if !m.disc.is_empty() { m.disc.remove(0).1 } else { Box::new(m.rom) };
        let lang = match s.text("psp.lang") { "ja" => 0, "en" => 1, "es" => 3, "de" => 4, "it" => 5, _ => 2 };
        Ok(Self { psp: build(iso::Iso::open(from)?, lang)?, codes: vec![] })
    }
}

/// Boutons, dans l'ordre des bits de la console.
const KEYS: [(u32, Button); 12] = [
    (0x1, Button::Select), (0x8, Button::Start), (0x10, Button::Up), (0x20, Button::Right), (0x40, Button::Down), (0x80, Button::Left),
    (0x100, Button::L), (0x200, Button::R), (0x1000, Button::X), (0x2000, Button::A), (0x4000, Button::B), (0x8000, Button::Y),
];

impl Core for Portable {
    fn info(&self) -> &'static SystemInfo { &INFO }

    fn run_frame(&mut self, input: &Input, out: &mut Frame) {
        let p = &mut self.psp;
        p.keys = KEYS.iter().fold(0, |k, (b, x)| k | if input.pads[0].pressed(*x) { *b } else { 0 });
        p.stick = input.stick.map(|v| (128.0 + v * 127.0).clamp(0.0, 255.0) as u8);
        p.run_frame();
        for c in &self.codes {
            let a = 0x0800_0000 + c.addr;
            if c.compare.is_some_and(|v| v != p.mem.r8(a) as u16) { continue }
            if c.wide { p.mem.w16(a, c.value) } else { p.mem.w8(a, c.value as u8) }
        }
        (out.width, out.height, out.pixel_aspect) = (480, 272, 1.0);
        out.pixels.clear();
        p.ge.ready(p.screen[0]);
        let [at, pitch, format, _] = p.screen;
        for y in 0..272 {
            for x in 0..480 {
                let i = y * pitch + x;
                let c = if at == 0 { 0 } else if format == 3 { p.mem.r32(at + i * 4) } else { ge::full(p.mem.r16(at + i * 2) as u32, format) };
                out.pixels.push((c | 0xFF00_0000).to_le_bytes());
            }
        }
        out.audio.clear();
        p.snd.listen(p.now, &mut out.audio);
    }

    fn reset(&mut self) {
        let p = &mut self.psp;
        let empty = iso::Iso::open(Box::new(vec![0u8; 32])).unwrap();
        let (iso, card) = (std::mem::replace(&mut p.iso, empty), std::mem::take(&mut p.io.card));
        if let Ok(mut n) = build(iso, p.lang) { n.io.card = card; *p = n }
    }
    fn configure(&mut self, _: &Settings) {}

    fn save_ram(&self) -> Option<Vec<u8>> { Some(self.psp.io.pack()) }
    fn load_save_ram(&mut self, d: &[u8]) { self.psp.io.unpack(d) }
    fn take_save_dirty(&mut self) -> bool { std::mem::take(&mut self.psp.io.dirty) }
    fn sticks(&self) -> bool { true }
    fn set_cheats(&mut self, list: &[Patch]) { self.codes = list.to_vec() }
    fn memory(&self, r: Region) -> &[u8] { if r == Region::Ram { self.psp.mem.ram() } else { &[] } }

    fn save_state(&mut self) -> Vec<u8> { self.psp.ge.finish(); StateIo::save(b"MPSP0001", &mut self.psp) }
    fn load_state(&mut self, d: &[u8]) -> Result<(), String> { self.psp.ge.finish(); StateIo::load(b"MPSP0001", d, &mut self.psp)?; self.psp.ge.forget(); Ok(()) }
}
