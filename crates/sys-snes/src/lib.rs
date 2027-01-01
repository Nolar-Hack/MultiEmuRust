//! Super Nintendo et Super Famicom.
//!
//! Écrit en Rust d'après ares (voir `THIRD-PARTY.md`).

mod apu;
mod bus;
mod cart;
mod chip;
/// Programmes des puces d'origine : ceux du dossier des bios, sinon ceux présents à la compilation (voir `build.rs`).
mod firmware {
    use emu_core::Firmware;
    use std::{collections::BTreeMap, sync::OnceLock};
    include!(concat!(env!("OUT_DIR"), "/firmware.rs"));

    const fn chip(id: &'static str, names: &'static [&'static str], size: usize) -> Firmware { Firmware { id, names, size, required: false } }
    pub const FILES: &[Firmware] = &[
        chip("ipl", &["ipl.rom", "spc700.rom"], 64), chip("cx4", &["cx4.rom"], 3072),
        chip("dsp1", &["dsp1.rom"], 8192), chip("dsp1b", &["dsp1b.rom"], 8192), chip("dsp2", &["dsp2.rom"], 8192),
        chip("dsp3", &["dsp3.rom"], 8192), chip("dsp4", &["dsp4.rom"], 8192),
        chip("st010", &["st010.rom"], 53248), chip("st011", &["st011.rom"], 53248),
    ];
    static GIVEN: [OnceLock<Vec<u8>>; 9] = [const { OnceLock::new() }; 9];

    pub fn give(files: BTreeMap<&'static str, Vec<u8>>) {
        for (id, data) in files {
            if let Some(i) = FILES.iter().position(|f| f.id == id && f.size == data.len()) { let _ = GIVEN[i].set(data); }
        }
    }
    fn at(i: usize) -> &'static [u8] { GIVEN[i].get().map_or(BUILT[i], |d| d) }
    pub fn ipl() -> &'static [u8] { at(0) }
    pub fn cx4() -> &'static [u8] { at(1) }
    pub fn need(name: &str) -> Result<&'static [u8], String> {
        FILES.iter().position(|f| f.id == name).map(at).filter(|d| !d.is_empty())
            .ok_or_else(|| format!("il manque le programme de puce « {name}.rom » de la Super Nintendo : placez-le dans le dossier des bios"))
    }
}
mod pad;
mod ppu;

use apu::Smooth;
use bus::Hw;
use cart::Cart;
use cpu_65816::Cpu;
use emu_core::{BEHIND, Button, Core, Frame, Input, Kind, Media, Persist, Region, Scenery, SettingDef, Settings, StateIo, System, SystemInfo};
use pad::Device;
use ppu::{HIDDEN, View};

const fn def(key: &'static str, group: &'static str, label: &'static str, help: &'static str, kind: Kind) -> SettingDef {
    SettingDef { key, group, label, help, kind, restart: false }
}
const fn restart(d: SettingDef) -> SettingDef {
    SettingDef { restart: true, ..d }
}
const VOL: Kind = Kind::Int { default: 100, min: 0, max: 100 };
const ON: Kind = Kind::Bool(true);

static SETTINGS: &[SettingDef] = &[
    restart(def("snes.region", "Console", "Pays de la console", "À changer seulement si un jeu refuse de démarrer ou va trop vite.",
        Kind::Choice(&[("auto", "Automatique"), ("ntsc", "Amérique et Japon (60 Hz)"), ("pal", "Europe (50 Hz)")]))),
    def("snes.overclock", "Console", "Accélérer les jeux à puce 3D (%)", "Star Fox, Yoshi's Island… Trop haut, ils vont trop vite.",
        Kind::Int { default: 100, min: 100, max: 800 }),
    def("snes.saturation", "Couleurs", "Intensité des couleurs (%)", "0 = noir et blanc.", Kind::Int { default: 100, min: 0, max: 200 }),
    def("snes.colors", "Couleurs", "Rendu des couleurs", "", Kind::Choice(&[("linear", "D'origine"), ("tv", "Télévision")])),
    def("snes.crop_v", "Affichage", "Couper le haut et le bas", "", Kind::Int { default: 0, min: 0, max: 16 }),
    def("snes.crop_h", "Affichage", "Couper les côtés", "", Kind::Int { default: 0, min: 0, max: 16 }),
    def("snes.sprite_limit", "Affichage", "Clignotement d'origine", "Désactivé : les personnages ne clignotent plus quand il y en a beaucoup.", ON),
    def("snes.show_bg1", "Calques", "Décor principal", "", ON),
    def("snes.show_bg2", "Calques", "Décor au loin", "", ON),
    def("snes.show_bg3", "Calques", "Score et menus", "", ON),
    def("snes.show_bg4", "Calques", "Décor en plus", "", ON),
    def("snes.show_sprites", "Calques", "Personnages et objets", "", ON),
    def("snes.color_math", "Calques", "Transparences", "", ON),
    def("snes.windows", "Calques", "Transitions et faisceaux de lumière", "", ON),
    def("snes.mosaic", "Calques", "Effet de gros pixels", "", ON),
    def("snes.map", "Carte automatique", "Décor montré sur la carte", "Si la carte montre le ciel ou du texte, essayez un autre décor.",
        Kind::Choice(&[("auto", "Automatique"), ("1", "Premier"), ("2", "Deuxième"), ("3", "Troisième")])),
    def("snes.port1", "Commandes", "Accessoire du joueur 1", "",
        Kind::Choice(&[("auto", "Automatique"), ("pad", "Manette"), ("mouse", "Souris"), ("none", "Rien")])),
    def("snes.port2", "Commandes", "Accessoire du joueur 2", "",
        Kind::Choice(&[("auto", "Automatique"), ("pad", "Manette"), ("mouse", "Souris"), ("scope", "Super Scope"), ("multitap", "Adaptateur 4 manettes"), ("none", "Rien")])),
    def("snes.turbo", "Commandes", "Tir continu du Super Scope", "", Kind::Bool(false)),
    def("snes.crosshair", "Commandes", "Afficher un viseur", "", ON),
    def("snes.smooth", "Son", "Son étouffé ou clair", "",
        Kind::Choice(&[("gauss", "Comme la console"), ("linear", "Plus clair"), ("off", "Brut")])),
    def("snes.vol_1", "Volumes", "Piste 1", "", VOL),
    def("snes.vol_2", "Volumes", "Piste 2", "", VOL),
    def("snes.vol_3", "Volumes", "Piste 3", "", VOL),
    def("snes.vol_4", "Volumes", "Piste 4", "", VOL),
    def("snes.vol_5", "Volumes", "Piste 5", "", VOL),
    def("snes.vol_6", "Volumes", "Piste 6", "", VOL),
    def("snes.vol_7", "Volumes", "Piste 7", "", VOL),
    def("snes.vol_8", "Volumes", "Piste 8", "", VOL),
    def("snes.vol_echo", "Volumes", "Écho", "", Kind::Int { default: 100, min: 0, max: 200 }),
];

const NTSC: f64 = 236.25e6 / 11.0;
const PAL: f64 = 21_281_370.0;
const BUTTONS: &[Button] = &[
    Button::B, Button::Y, Button::Select, Button::Start, Button::Up, Button::Down, Button::Left, Button::Right,
    Button::A, Button::X, Button::L, Button::R,
];

static INFO: SystemInfo = SystemInfo {
    id: "snes", name: "Super Nintendo", extensions: &["sfc", "smc", "swc", "fig"], fps: NTSC / (1364.0 * 262.0 - 2.0), audio_rate: apu::RATE,
    buttons: BUTTONS, settings: SETTINGS, firmware: firmware::FILES,
};
pub static SYSTEMS: [System; 1] = [System { info: &INFO, load: |m, s| Ok(Box::new(Snes::new(m, s)?)) }];

fn accessory(name: &str) -> [Device; 2] {
    let n = name.to_lowercase();
    let any = |l: &[&str]| l.iter().any(|g| n.contains(g));
    let scope = [
        "super scope", "yoshi's safari", "battle clash", "metal combat", "bazooka blitzkrieg", "operation thunderbolt",
        "tin star", "x-zone", "t2 - the arcade", "terminator 2 - the arcade", "lamborghini american", "hunt for red october",
    ];
    let mouse = ["mario paint", "jurassic park", "might and magic iii", "sim ant", "simant", "civilization", "wolfenstein", "lemmings 2",
        "eye of the beholder", "cannon fodder", "mario & wario", "mario to wario", "arkanoid - doh"];
    if any(&scope) { [Device::Pad, Device::Scope] } else if any(&mouse[..1]) || any(&mouse[10..]) { [Device::Mouse, Device::Pad] } else { [Device::Pad, Device::Pad] }
}

struct Snes {
    cpu: Cpu,
    hw: Hw,
    clock: f64,
    colors: Vec<[u8; 4]>,
    crop: [usize; 2],
    crosshair: bool,
    auto: [Device; 2],
    pointer: Option<[f32; 2]>,

    travel: [f32; 3],
    apart: f32,
    last_scroll: [[i32; 2]; 3],
    /// Plan imposé par le joueur pour la carte.
    layer: Option<usize>,
}

struct Snapshot<'a>(&'a mut Cpu, &'a mut Hw);
impl Persist for Snapshot<'_> {
    fn persist(&mut self, s: &mut StateIo) {
        self.0.persist(s);
        self.1.persist(s);
    }
}
const TAG: &[u8; 8] = b"MRSNES\0\x03";

impl Snes {
    fn new(media: Media, s: &Settings) -> Result<Self, String> {
        firmware::give(media.firmware);
        firmware::need("ipl")?;
        let cart = Cart::new(media.rom, &media.name)?;
        let pal = match s.text("snes.region") { "ntsc" => false, "pal" => true, _ => cart.pal };
        let clock = if pal { PAL } else { NTSC };
        let mut c = Self {
            cpu: Cpu::default(), hw: Hw::new(cart, pal, clock), clock, colors: vec![], crop: [0; 2], crosshair: true,
            auto: accessory(&media.name), pointer: None, travel: [0.0; 3], apart: 0.0, last_scroll: [[0; 2]; 3], layer: None,
        };
        c.configure(s);
        c.start();
        Ok(c)
    }
    fn start(&mut self) {
        self.cpu = Cpu::default();
        self.hw.step(186);
        self.cpu.pc = u16::from_le_bytes([self.hw.get(0xFFFC), self.hw.get(0xFFFD)]);
    }

    fn step(&mut self) {
        let hw = &mut self.hw;
        if hw.pending {
            let native = if self.cpu.e { 0x10 } else { 0 };
            if std::mem::take(&mut hw.nmi) {
                return self.cpu.interrupt(hw, 0xFFEA + native);
            }
            if std::mem::take(&mut hw.irq) {
                return self.cpu.interrupt(hw, if self.cpu.e { 0xFFFE } else { 0xFFEE });
            }
            hw.pending = false;
        }
        self.cpu.step(hw);
    }

    fn height(&self) -> usize {
        if self.hw.ppu.overscan { 239 } else { 224 }
    }

    fn inputs(&mut self, input: &Input) {
        let pads = input.pads.map(|pad| {
            let mut v = BUTTONS.iter().enumerate().fold(0u16, |v, (i, b)| v | (pad.pressed(*b) as u16) << (15 - i));
            // Une vraie croix ne permet pas deux directions opposées.
            if v & 0x0C00 == 0x0C00 { v &= !0x0C00 }
            if v & 0x0300 == 0x0300 { v &= !0x0300 }
            v
        });
        let (w, h) = (256 - self.crop[1] * 2, self.height() - self.crop[0] * 2);
        let at = input.pointer.map(|p| [self.crop[1] as f32 + p.x * w as f32, self.crop[0] as f32 + p.y * h as f32]);
        let down = input.pointer.is_some_and(|p| p.down);
        let first = input.pads[0];
        for (i, port) in self.hw.ports.iter_mut().enumerate() {
            port.pads = if i == 0 { [pads[0], 0, 0, 0] } else { [pads[1], pads[2], pads[3], 0] };
            match port.device {
                Device::Mouse => {
                    if let (Some(a), Some(b)) = (self.pointer, at) {
                        (0..2).for_each(|k| port.motion[k] += b[k] as i32 - a[k] as i32);
                    }
                    // Le stick déplace aussi la souris.
                    (0..2).for_each(|k| port.motion[k] += (input.stick[k] * 6.0) as i32);
                    port.buttons = [down || first.pressed(Button::A), first.pressed(Button::B)];
                }
                Device::Scope => {
                    let out = at.is_none_or(|[x, y]| !(0.0..256.0).contains(&x) || !(0.0..self.hw.ppu.bottom() as f32).contains(&y));
                    port.scope = [down || first.pressed(Button::A), first.pressed(Button::B), first.pressed(Button::Start), out];
                    self.hw.aim = if out { None } else { at.map(|p| p.map(|v| v as u32)) };
                }
                _ => {}
            }
        }
        self.pointer = at;
    }

    /// Plan qui porte le niveau : celui qui a le plus défilé.
    fn ground(&self) -> usize {
        if let Some(i) = self.layer {
            return i;
        }
        (0..3).max_by(|a, b| (self.travel[*a] + (*a == 0) as u8 as f32).total_cmp(&(self.travel[*b] + (*b == 0) as u8 as f32))).unwrap()
    }
    fn follow_scroll(&mut self) {
        let (p, h) = (&self.hw.ppu, self.height());
        if p.modes[..h].iter().all(|m| *m == 255) {
            // Écran éteint : un autre lieu va s'afficher.
            (self.travel, self.apart) = ([0.0; 3], 0.0);
            return;
        }
        let mut moves = [[0; 2]; 3];
        for i in 0..3 {
            let lines = &p.scrolls[i][..h];
            let now = emu_core::main_scroll(lines);
            if now[0] < 0 {
                continue;
            }
            let wrap = p.wrap(i);
            let share = lines.iter().filter(|l| **l == now).count() as f32 / h as f32;
            moves[i] = [0, 1].map(|k| {
                let d = (now[k] - self.last_scroll[i][k]).rem_euclid(wrap[k]);
                if d > wrap[k] / 2 { d - wrap[k] } else { d }
            });
            let d = moves[i][0].abs() + moves[i][1].abs();
            // Un plan presque vide ou presque uni n'est qu'un effet : halo, ombre.
            let seen = (0..h).step_by(9).flat_map(|y| (0..252).step_by(11).map(move |x| y * 256 + x)).filter(|a| p.planes[i][*a] != HIDDEN);
            let (used, detail) = seen.fold((0, 0), |(n, k), a| (n + 1, k + (p.planes[i][a] != p.planes[i][a + 3]) as usize));
            // Celui qui ne fait que teinter les autres l'est souvent aussi : brume, nuages.
            let worth = if used <= 60 || detail * 11 < used { 0.0 } else if p.is_tint(i) { 0.02 } else { 1.0 };
            if d < 40 {
                self.travel[i] = self.travel[i] * 0.9998 + d as f32 * share * share * worth;
            }
            self.last_scroll[i] = now;
        }
        let gap = (moves[0][0] - moves[1][0]).abs() + (moves[0][1] - moves[1][1]).abs();
        if gap < 40 {
            self.apart = self.apart * 0.9998 + gap as f32;
        }
    }
}

impl Core for Snes {
    fn info(&self) -> &'static SystemInfo {
        &INFO
    }
    fn fps(&self) -> f64 {
        if self.hw.ppu.pal { PAL / (1364.0 * 312.0) } else { INFO.fps }
    }
    fn reset(&mut self) {
        let h = &mut self.hw;
        let view = h.ppu.view;
        let (volumes, echo, smooth) = (h.apu.smp.dsp.volumes, h.apu.smp.dsp.echo_gain, h.apu.smp.dsp.smooth);
        h.restart(self.clock);
        h.ppu.view = view;
        (h.apu.smp.dsp.volumes, h.apu.smp.dsp.echo_gain, h.apu.smp.dsp.smooth) = (volumes, echo, smooth);
        self.start();
    }

    fn run_frame(&mut self, input: &Input, out: &mut Frame) {
        for i in 0..self.hw.cheats.writes.len() {
            let p = self.hw.cheats.writes[i];
            if let Some(b) = self.hw.cart.cell(p.addr) {
                *b = p.value as u8;
                continue;
            }
            let at = if p.addr >> 17 == 0x3F { p.addr & 0x1_FFFF } else { p.addr & 0x1FFF };
            self.hw.wram[at as usize] = p.value as u8;
        }
        self.inputs(input);
        self.hw.frame_done = false;
        while !self.hw.frame_done {
            self.step();
        }
        self.hw.sync_sound();
        self.hw.sync_cart();
        out.audio.clear();
        out.audio.append(&mut self.hw.apu.smp.dsp.audio);

        let p = &self.hw.ppu;
        let [top, side] = self.crop;
        let height = self.height();
        let hires = p.hires[..height].iter().any(|h| *h);
        let (sx, sy) = (hires as usize, p.interlace as usize);
        (out.width, out.height) = ((256 - side * 2) << sx, (height - top * 2) << sy);
        let aspect = if p.pal { 1.3868 } else { 8.0 / 7.0 };
        out.pixel_aspect = aspect * (1 << sy) as f64 / (1 << sx) as f64;
        out.pixels.clear();
        for y in top << sy..(height - top) << sy {
            // Sans entrelacement, une seule des deux trames sert.
            let row = &p.pixels[(if sy == 1 { y } else { y * 2 }) * 512..][..512];
            if hires {
                out.pixels.extend(row[side * 2..512 - side * 2].iter().map(|c| self.colors[*c as usize]));
            } else {
                out.pixels.extend(row[side * 2..512 - side * 2].iter().skip(1).step_by(2).map(|c| self.colors[*c as usize]));
            }
        }
        if self.crosshair && let (Some(aim), true) = (self.hw.aim, self.hw.ports.iter().any(|p| p.device == Device::Scope)) {
            let (cx, cy) = ((aim[0] as i32 - side as i32) << sx, (aim[1] as i32 - top as i32) << sy);
            for d in (-6..=6i32).filter(|d| d.abs() > 1) {
                for (x, y) in [(cx + d, cy), (cx, cy + d)] {
                    if (0..out.width as i32).contains(&x) && (0..out.height as i32).contains(&y) {
                        let p = &mut out.pixels[y as usize * out.width + x as usize];
                        *p = [!p[0], !p[1], !p[2], 255];
                    }
                }
            }
        }
        self.follow_scroll();
    }

    fn set_cheats(&mut self, list: &[emu_core::cheat::Patch]) {
        let shared = self.hw.cart.shared();
        self.hw.cheats = emu_core::cheat::Cheats::new(list, |a| a >> 17 == 0x3F || a & 0x40_E000 == 0 || shared(a));
    }

    fn memory(&self, region: Region) -> &[u8] {
        match region {
            Region::Rom => &self.hw.cart.rom,
            Region::Ram => &self.hw.wram,
            // La petite mémoire rapide de la puce SA-1, sur les cartouches qui en ont une.
            Region::Vram => self.hw.cart.chip.quick(),
            Region::High => &self.hw.ppu.oam,
            Region::SaveRam => &self.hw.cart.ram,
        }
    }

    fn sprites(&self, out: &mut Vec<emu_core::Sprite>) {
        let p = &self.hw.ppu;
        let [top, side] = self.crop.map(|v| v as i32);
        if p.modes[..224].iter().filter(|m| **m == 7).count() * 2 <= 224 {
            p.list(out);
            out.iter_mut().for_each(|r| (r[0], r[1]) = (r[0] - side, r[1] - top));
        }
    }
    fn scenery(&self, out: &mut Scenery) -> bool {
        let p = &self.hw.ppu;
        let [top, side] = self.crop;
        let (w, h) = (256 - side * 2, self.height() - top * 2);
        let full = &self.colors[15 << 15..];
        out.pixels.clear();
        if p.modes[top..top + h].iter().filter(|m| **m == 7).count() * 2 > h {
            // Mode 7 : le terrain autour du joueur, vu de dessus.
            let [x, y] = [p.focus[0] - w as i32 / 2, p.focus[1] - h as i32 / 2];
            (out.width, out.height, out.wrap, out.scroll) = (w, h, [1024; 2], [x & 1023, y & 1023]);
            out.pixels.extend((0..h as i32).flat_map(|b| (0..w as i32).map(move |a| (x + a, y + b))).map(|(x, y)| {
                let c = p.floor(x, y);
                if c == HIDDEN { [0; 4] } else { full[c as usize & 0x7FFF] }
            }));
            return true;
        }
        let i = self.ground();
        let lines = &p.scrolls[i][top..top + h];
        let main = emu_core::main_scroll(lines);
        if main[0] < 0 {
            return false;
        }
        // Zelda et d'autres répartissent le décor sur deux plans qui bougent ensemble.
        let together = self.layer.is_none() && i < 2 && self.travel[i] > 24.0 && self.apart < self.travel[i] * 0.05;
        let still = self.layer.is_none() && i < 2 && self.travel[i] <= 24.0;
        (out.width, out.height, out.wrap) = (w, h, p.wrap(i));
        out.scroll = [main[0] + side as i32, main[1] + top as i32];
        for (y, line) in lines.iter().enumerate() {
            let row = |i: usize| &p.planes[i][(top + y) * 256 + side..][..w];
            let other = if i < 2 { 1 - i } else { i };
            out.pixels.extend(row(i).iter().zip(row(other)).map(|(c, o)| {
                let behind = *c == HIDDEN || *o != HIDDEN && other == 0 && c >> 15 <= o >> 15;
                let c = if together && behind { *o } else { *c };
                if *line == main && c != HIDDEN {
                    full[c as usize & 0x7FFF]
                } else if still && *o != HIDDEN {
                    let [r, g, b, _] = full[*o as usize & 0x7FFF];
                    [r, g, b, BEHIND]
                } else {
                    [0; 4]
                }
            }));
        }
        true
    }

    fn colors(&self) -> &[[u8; 4]] {
        &self.colors[15 << 15..]
    }

    fn configure(&mut self, s: &Settings) {
        self.layer = s.text("snes.map").parse().ok().map(|n: usize| n - 1);
        let tv = s.text("snes.colors") == "tv";
        let ramp: [u32; 32] = std::array::from_fn(|i| {
            let i = i as u32;
            if !tv { i << 3 | i >> 2 } else if i < 16 { i * (i + 1) / 2 } else { (0x78 + (i - 15) * 8 + 8).min(255) }
        });
        let saturation = s.int("snes.saturation") as f32 / 100.0;
        self.colors = (0..16u32 << 15).map(|c| {
            let light = c >> 15;
            let rgb = [0, 5, 10].map(|k| ramp[(c >> k & 31) as usize] as f32);
            // La luminosité nulle laisse un très léger reste.
            let l = if light == 0 { 1.0 / 64.0 } else { (light + 1) as f32 / 16.0 };
            let grey = rgb[0] * 0.299 + rgb[1] * 0.587 + rgb[2] * 0.114;
            let [r, g, b] = rgb.map(|v| ((grey + (v - grey) * saturation) * l).clamp(0.0, 255.0) as u8);
            [r, g, b, 255]
        }).collect();
        self.crop = [s.int("snes.crop_v") as usize, s.int("snes.crop_h") as usize];
        self.crosshair = s.bool("snes.crosshair");
        self.hw.ppu.view = View {
            backgrounds: ["1", "2", "3", "4"].map(|n| s.bool(&format!("snes.show_bg{n}"))), sprites: s.bool("snes.show_sprites"),
            sprite_limit: s.bool("snes.sprite_limit"), color_math: s.bool("snes.color_math"), windows: s.bool("snes.windows"), mosaic: s.bool("snes.mosaic"),
        };
        self.hw.cart.speed = (s.int("snes.overclock") * 0x10000 / 100) as u32;
        let dsp = &mut self.hw.apu.smp.dsp;
        dsp.volumes = std::array::from_fn(|i| s.int(&format!("snes.vol_{}", i + 1)) as f32 / 100.0);
        dsp.echo_gain = s.int("snes.vol_echo") as f32 / 100.0;
        dsp.smooth = match s.text("snes.smooth") { "linear" => Smooth::Linear, "off" => Smooth::Off, _ => Smooth::Gauss };
        for (i, key) in ["snes.port1", "snes.port2"].into_iter().enumerate() {
            let port = &mut self.hw.ports[i];
            port.device = match s.text(key) {
                "pad" => Device::Pad,
                "mouse" => Device::Mouse,
                "scope" => Device::Scope,
                "multitap" => Device::Multitap,
                "none" => Device::None,
                _ => self.auto[i],
            };
            port.turbo = s.bool("snes.turbo");
        }
    }

    fn save_ram(&self) -> Option<Vec<u8>> {
        let c = &self.hw.cart;
        c.battery.then(|| c.saved())
    }
    fn load_save_ram(&mut self, data: &[u8]) {
        self.hw.cart.restore(data);
    }
    fn take_save_dirty(&mut self) -> bool {
        std::mem::take(&mut self.hw.cart.dirty) && self.hw.cart.battery
    }

    fn save_state(&mut self) -> Vec<u8> {
        StateIo::save(TAG, &mut Snapshot(&mut self.cpu, &mut self.hw))
    }
    fn load_state(&mut self, data: &[u8]) -> Result<(), String> {
        let backup = self.save_state();
        let r = StateIo::load(TAG, data, &mut Snapshot(&mut self.cpu, &mut self.hw));
        if r.is_err() {
            StateIo::load(TAG, &backup, &mut Snapshot(&mut self.cpu, &mut self.hw))?;
        }
        self.hw.cart.dirty = true;
        r
    }
}
