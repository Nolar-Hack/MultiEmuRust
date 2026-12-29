//! Game Boy Advance.
//!
//! Écrit en Rust d'après ares (voir `THIRD-PARTY.md`).

mod apu;
mod cart;
mod hw;
mod ppu;

use cart::Cart;
use cpu_arm7tdmi::Cpu;
use emu_core::{Button, Core, Firmware, Frame, Input, Kind, Media, Region, Scenery, SettingDef, Settings, StateIo, System, SystemInfo, persist};
use hw::{Hw, LINE, LINES};
use ppu::{H, HIDDEN, View, W};

const fn def(key: &'static str, group: &'static str, label: &'static str, help: &'static str, kind: Kind) -> SettingDef {
    SettingDef { key, group, label, help, kind, restart: false }
}
const VOL: Kind = Kind::Int { default: 100, min: 0, max: 100 };

static SETTINGS: &[SettingDef] = &[
    SettingDef { restart: true, ..def("gba.boot", "Console", "Logo au démarrage", "Montre le logo de la console avant le jeu.", Kind::Bool(false)) },
    SettingDef { restart: true, ..def("gba.save", "Console", "Type de sauvegarde", "À changer seulement si un jeu modifié n'arrive pas à sauvegarder.",
        Kind::Choice(&[("auto", "Automatique"), ("sram", "SRAM (32 Ko)"), ("eeprom", "EEPROM"), ("flash64", "Flash 64 Ko"), ("flash128", "Flash 128 Ko"), ("none", "Aucune")])) },
    SettingDef { restart: true, ..def("gba.rtc", "Console", "Horloge du jeu", "Pour les jeux où le jour et la nuit suivent l'heure. À forcer seulement pour certains jeux modifiés.",
        Kind::Choice(&[("auto", "Automatique"), ("on", "Présente"), ("off", "Absente")])) },
    def("gba.fast_rom", "Console", "Moins de ralentissements", "Le jeu tourne plus vite que sur la vraie console dans les scènes chargées. À couper si un jeu se comporte mal.", Kind::Bool(false)),
    def("gba.lcd_colors", "Couleurs", "Couleurs d'époque (%)", "À 100, les couleurs un peu ternes de la vraie console. À 0, des couleurs vives.", Kind::Int { default: 50, min: 0, max: 100 }),
    def("gba.saturation", "Couleurs", "Force des couleurs (%)", "À 0, l'image est en noir et blanc.", Kind::Int { default: 100, min: 0, max: 200 }),
    def("gba.ghosting", "Couleurs", "Traînée derrière les mouvements (%)", "L'écran d'époque était lent : l'image précédente restait un instant. Vers 50, certains jeux y gagnent de vraies transparences.", Kind::Int { default: 0, min: 0, max: 90 }),
    def("gba.lean", "Commandes", "Pencher la console", "Pour les jeux qui se jouaient en penchant ou en tournant la console.",
        Kind::Choice(&[("stick", "Stick"), ("mouse", "Souris ou doigt"), ("both", "Les deux")])),
    def("gba.lean_force", "Commandes", "Sensibilité (%)", "Plus haut, il suffit de pencher un peu.", Kind::Int { default: 100, min: 25, max: 300 }),
    def("gba.sun", "Commandes", "Lumière du soleil", "Pour les jeux Boktai, qui mesuraient le soleil : 0 pour la nuit, 10 pour le plein soleil.", Kind::Int { default: 5, min: 0, max: 10 }),
    def("gba.sprite_limit", "Affichage", "Clignotement d'origine", "La console faisait clignoter les personnages quand il y en avait trop à l'écran. Coupez-le pour les voir tout le temps.", Kind::Bool(true)),
    def("gba.map", "Carte automatique", "Décor de la carte", "Le jeu superpose plusieurs images : le sol, le fond au loin, les textes. La carte n'en dessine qu'une. Si ce n'est pas la bonne, essayez-en une autre.",
        Kind::Choice(&[("auto", "Automatique"), ("1", "Premier"), ("2", "Deuxième"), ("3", "Troisième"), ("4", "Quatrième")])),
    def("gba.show_bg0", "Calques", "Décor 1", "L'un des quatre décors superposés. Souvent les textes et les menus.", Kind::Bool(true)),
    def("gba.show_bg1", "Calques", "Décor 2", "L'un des quatre décors superposés.", Kind::Bool(true)),
    def("gba.show_bg2", "Calques", "Décor 3", "L'un des quatre décors superposés.", Kind::Bool(true)),
    def("gba.show_bg3", "Calques", "Décor 4", "L'un des quatre décors superposés. Souvent ce qu'on voit au loin.", Kind::Bool(true)),
    def("gba.show_sprites", "Calques", "Personnages et objets", "Tout ce qui bouge. Coupez-les pour ne voir que le décor.", Kind::Bool(true)),
    def("gba.blending", "Calques", "Transparences", "L'eau, les ombres et les fondus.", Kind::Bool(true)),
    def("gba.windows", "Calques", "Faisceaux et transitions", "La lumière d'une lampe, le rond qui se ferme en fin de niveau.", Kind::Bool(true)),
    def("gba.mosaic", "Calques", "Effet de gros pixels", "L'image qui se brouille en gros carrés, dans certaines transitions.", Kind::Bool(true)),
    def("gba.sound", "Son", "Qualité du son", "La vraie console grésillait un peu.",
        Kind::Choice(&[("console", "Comme la console"), ("smooth", "Adouci")])),
    def("gba.vol_square1", "Volumes", "Mélodie 1", "L'un des sons qui jouent l'air de la musique.", VOL),
    def("gba.vol_square2", "Volumes", "Mélodie 2", "L'un des sons qui jouent l'air de la musique.", VOL),
    def("gba.vol_wave", "Volumes", "Basse", "Le son grave de la musique.", VOL),
    def("gba.vol_noise", "Volumes", "Percussions et bruitages", "Le rythme, les explosions, le vent.", VOL),
    def("gba.vol_a", "Volumes", "Sons enregistrés 1", "Le plus souvent, la musique et les voix.", VOL),
    def("gba.vol_b", "Volumes", "Sons enregistrés 2", "Le plus souvent, le reste de la musique et les bruitages.", VOL),
];

const CLOCK: f64 = 16_777_216.0;

static INFO: SystemInfo = SystemInfo {
    id: "gba", name: "Game Boy Advance", extensions: &["gba", "agb"], fps: CLOCK / (LINE * LINES as u64) as f64, audio_rate: CLOCK / apu::SAMPLE as f64,
    buttons: &[Button::Up, Button::Down, Button::Left, Button::Right, Button::A, Button::B, Button::L, Button::R, Button::Start, Button::Select],
    settings: SETTINGS, firmware: &[Firmware { id: "gba", names: &["gba_bios.bin", "gba_bios.rom", "gba.bin"], size: 0x4000, required: true }],
};
pub static SYSTEMS: [System; 1] = [System { info: &INFO, load: |m, s| Ok(Box::new(Gba::new(m, s)?)) }];

struct Gba {
    cpu: Cpu,
    hw: Hw,
    boot: bool,
    colors: Vec<[u8; 4]>,
    ghosting: u16,
    last: Vec<[u8; 4]>,
    lean: (bool, bool, f32),

    /// Pour deviner le fond où l'on marche : chemin parcouru par chacun, écart entre eux.
    travel: [f32; 4],
    apart: [[f32; 4]; 4],
    last_scroll: [[i32; 2]; 4],
    /// Fond imposé par le joueur pour la carte.
    layer: Option<usize>,
}
persist!(Gba { cpu, hw });

impl Gba {
    fn new(mut m: Media, s: &Settings) -> Result<Self, String> {
        if m.rom.len() < 0xC0 {
            return Err("fichier trop court pour un jeu Game Boy Advance".into());
        }
        let bios = m.firmware.remove("gba").filter(|b| b.len() >= 0x4000).ok_or("il faut le bios gba_bios.bin pour la Game Boy Advance")?;
        let cart = Cart::new(m.rom, s.text("gba.save"), s.text("gba.rtc"));
        let mut g = Self {
            cpu: Cpu::default(), hw: Hw::new(cart, bios), boot: s.bool("gba.boot"), colors: vec![], ghosting: 0, last: vec![], lean: (true, false, 1.0),
            travel: [0.0; 4], apart: [[0.0; 4]; 4], last_scroll: [[0; 2]; 4], layer: None,
        };
        g.start();
        g.configure(s);
        Ok(g)
    }
    fn start(&mut self) {
        let h = &mut self.hw;
        // Advance Wars change ses réglages en pleine ligne.
        h.draw_at = if matches!(&h.cart.rom()[0xAC..0xB0], b"AWRE" | b"AWRP") { 516 } else { 46 };
        self.cpu = Cpu::default();
        if !self.boot {
            h.after_boot();
            let c = &mut self.cpu;
            c.set_cpsr(9, 0x1F);
            c.r[13] = 0x0300_7F00;
            (c.banked[2][0], c.banked[3][0]) = (0x0300_7FA0, 0x0300_7FE0);
            c.jump(0x0800_0000);
        }
    }

    fn step(&mut self) {
        let h = &mut self.hw;
        if h.stopped {
            if h.key_met { h.stopped = false } else { h.step(h.quiet()) }
        } else if h.halted {
            h.run_dma();
            if !h.wanted() {
                h.step(h.quiet());
                return;
            }
            h.step(2);
            h.halted = false;
        } else {
            self.cpu.step(h);
        }
    }

    fn ground(&self) -> Option<usize> {
        let p = &self.hw.ppu;
        if self.layer.is_some_and(|i| p.scrolls[i][H / 2][0] >= 0) {
            return self.layer;
        }
        // Sans mouvement, le fond le plus en arrière-plan n'est pas le bon : préfère le milieu.
        (0..4).filter(|i| p.scrolls[*i][H / 2][0] >= 0).max_by(|a, b| (self.travel[*a] + p.priority(*a) as f32 * 0.1).total_cmp(&(self.travel[*b] + p.priority(*b) as f32 * 0.1)))
    }
    fn follow_scroll(&mut self) {
        let p = &self.hw.ppu;
        if p.scrolls.iter().flatten().all(|l| l[0] < 0) {
            (self.travel, self.apart) = ([0.0; 4], [[0.0; 4]; 4]);
            return;
        }
        let mut moves = [None; 4];
        for i in 0..4 {
            let now = emu_core::main_scroll(&p.scrolls[i]);
            if now[0] < 0 {
                continue;
            }
            let wrap = p.text_size(i);
            let share = p.scrolls[i].iter().filter(|l| **l == now).count() as f32 / H as f32;
            let m: [i32; 2] = std::array::from_fn(|k| {
                let d = (now[k] - self.last_scroll[i][k]).rem_euclid(wrap[k]);
                if d > wrap[k] / 2 { d - wrap[k] } else { d }
            });
            let d = m[0].abs() + m[1].abs();
            // Un plan presque vide n'est qu'un effet ou une barre d'état.
            let used = p.planes[i].iter().step_by(97).filter(|c| **c != HIDDEN).count();
            if d < 40 {
                self.travel[i] = self.travel[i] * 0.9998 + if used > 60 { d as f32 * if p.is_turned(i) { 1.0 } else { share * share } } else { 0.0 };
            }
            self.last_scroll[i] = now;
            moves[i] = Some(m);
        }
        for i in 0..4 {
            for j in 0..4 {
                if let (Some(a), Some(b)) = (moves[i], moves[j]) {
                    let gap = (a[0] - b[0]).abs() + (a[1] - b[1]).abs();
                    self.apart[i][j] = self.apart[i][j] * 0.999 + if gap < 40 { gap as f32 } else { 0.0 };
                }
            }
        }
    }
}

impl Core for Gba {
    fn info(&self) -> &'static SystemInfo {
        &INFO
    }
    fn reset(&mut self) {
        let old = &mut self.hw;
        let none = Cart::new(vec![0; 0xC0], "none", "off");
        let mut cart = std::mem::replace(&mut old.cart, none);
        cart.burst = false;
        let mut h = Hw::new(cart, std::mem::take(&mut old.bios));
        h.cheats = std::mem::take(&mut old.cheats);
        h.ppu.view = old.ppu.view;
        (h.apu.volumes, h.apu.smooth, h.fast_rom) = (old.apu.volumes, old.apu.smooth, old.fast_rom);
        h.set_waits();
        self.hw = h;
        self.start();
    }

    fn run_frame(&mut self, input: &Input, out: &mut Frame) {
        for i in 0..self.hw.cheats.writes.len() {
            let p = self.hw.cheats.writes[i];
            self.hw.poke(p);
        }
        use Button::*;
        let pad = input.pads[0];
        let mut keys = [A, B, Select, Start, Right, Left, Up, Down, R, L].iter().enumerate().fold(0, |k, (i, b)| k | (pad.pressed(*b) as u16) << i);
        // Deux directions opposées bloquent certains jeux.
        for both in [0x30, 0xC0] {
            if keys & both == both {
                keys &= !both;
            }
        }
        self.hw.set_keys(keys);
        let (stick, mouse, force) = self.lean;
        let pointer = input.pointer.filter(|_| mouse).map_or([0.0; 2], |p| [p.x * 2.0 - 1.0, p.y * 2.0 - 1.0]);
        self.hw.cart.lean = std::array::from_fn(|i| ((if stick { input.stick[i] } else { 0.0 } + pointer[i]) * force).clamp(-1.0, 1.0));

        self.hw.apu.out.clear();
        self.hw.frame_done = false;
        let limit = self.hw.now + LINE * LINES as u64 * 2;
        while !self.hw.frame_done && self.hw.now < limit {
            self.step();
        }
        self.hw.apu.run(self.hw.now);

        (out.width, out.height, out.pixel_aspect) = (W, H, 1.0);
        out.pixels.clear();
        out.pixels.extend(self.hw.ppu.image.iter().map(|c| self.colors[*c as usize & 0x7FFF]));
        if self.ghosting > 0 {
            if self.last.len() == out.pixels.len() {
                for (p, old) in out.pixels.iter_mut().zip(&self.last) {
                    *p = std::array::from_fn(|i| ((p[i] as u16 * (256 - self.ghosting) + old[i] as u16 * self.ghosting) / 256) as u8);
                }
            }
            self.last.clone_from(&out.pixels);
        }
        out.audio.clear();
        out.audio.extend_from_slice(&self.hw.apu.out);
        self.follow_scroll();
    }

    fn configure(&mut self, s: &Settings) {
        self.layer = s.text("gba.map").parse().ok().map(|n: usize| n - 1);
        let lcd = s.int("gba.lcd_colors") as f32 / 100.0;
        let saturation = s.int("gba.saturation") as f32 / 100.0;
        self.colors = (0..0x8000u32).map(|c| {
            let raw = [0, 5, 10].map(|k| (c >> k & 31) as f32 / 31.0);
            let [r, g, b] = raw.map(|v| v.powi(4));
            // Mélange des teintes de l'écran, d'après ares.
            let real = [(50.0 * g + 240.0 * r) / 255.0, (30.0 * b + 230.0 * g + 10.0 * r) / 255.0, (220.0 * b + 10.0 * g + 50.0 * r) / 255.0];
            let v: [f32; 3] = std::array::from_fn(|i| raw[i] + (real[i].powf(1.0 / 2.2) * 255.0 / 280.0 - raw[i]) * lcd);
            let grey = v[0] * 0.299 + v[1] * 0.587 + v[2] * 0.114;
            let [r, g, b] = v.map(|v| ((grey + (v - grey) * saturation) * 255.0 + 0.5).clamp(0.0, 255.0) as u8);
            [r, g, b, 255]
        }).collect();
        self.ghosting = s.int("gba.ghosting") as u16 * 256 / 100;
        let how = s.text("gba.lean");
        self.lean = (how != "mouse", how != "stick", s.int("gba.lean_force") as f32 / 100.0);
        self.boot = s.bool("gba.boot");
        let h = &mut self.hw;
        h.cart.sun = s.int("gba.sun") as u8;
        h.fast_rom = s.bool("gba.fast_rom");
        h.set_waits();
        h.ppu.view = View {
            layers: ["gba.show_bg0", "gba.show_bg1", "gba.show_bg2", "gba.show_bg3", "gba.show_sprites"].map(|k| s.bool(k)),
            sprite_limit: s.bool("gba.sprite_limit"), blending: s.bool("gba.blending"), windows: s.bool("gba.windows"), mosaic: s.bool("gba.mosaic"),
        };
        h.apu.smooth = s.text("gba.sound") == "smooth";
        h.apu.volumes = ["gba.vol_square1", "gba.vol_square2", "gba.vol_wave", "gba.vol_noise", "gba.vol_a", "gba.vol_b"].map(|k| s.int(k) as f32 / 100.0);
    }

    fn save_ram(&self) -> Option<Vec<u8>> {
        self.hw.cart.save_ram()
    }
    fn load_save_ram(&mut self, d: &[u8]) {
        self.hw.cart.load_save(d);
    }
    fn take_shake(&mut self) -> bool {
        self.hw.cart.take_shake()
    }
    fn take_save_dirty(&mut self) -> bool {
        std::mem::take(&mut self.hw.cart.dirty)
    }

    fn set_cheats(&mut self, list: &[emu_core::cheat::Patch]) {
        self.hw.cheats = emu_core::cheat::Cheats::new(&list.iter().map(|p| if p.addr >> 27 == 1 { emu_core::cheat::Patch { addr: p.addr & 0x1FF_FFFF | 0x800_0000, ..*p } } else { *p }).collect::<Vec<_>>(), |a| matches!(a >> 24, 2 | 3));
    }

    fn memory(&self, r: Region) -> &[u8] {
        match r {
            Region::Rom => self.hw.cart.rom(),
            Region::Ram => self.hw.ewram(),
            Region::High => self.hw.iwram(),
            Region::Vram => &self.hw.ppu.vram,
            Region::SaveRam => &self.hw.cart.data,
        }
    }
    fn colors(&self) -> &[[u8; 4]] {
        &self.colors
    }
    fn scenery(&self, out: &mut Scenery) -> bool {
        let p = &self.hw.ppu;
        let Some(i) = self.ground() else { return false };
        out.pixels.clear();
        (out.width, out.height, out.wrap) = (W, H, p.text_size(i));
        let paint = |c: u16| if c == HIDDEN { [0; 4] } else { self.colors[c as usize & 0x7FFF] };
        if p.is_turned(i) && p.turned[i - 2] {
            // Terrain incliné : vu de dessus, autour du joueur.
            let [x, y] = p.focus[i - 2];
            let (x, y) = (x - W as i32 / 2, y - H as i32 / 2);
            out.scroll = [x, y];
            out.pixels.extend((0..H as i32).flat_map(|b| (0..W as i32).map(move |a| (x + a, y + b))).map(|(x, y)| {
                let c = p.floor(i, x, y);
                paint(if c == HIDDEN { c } else { p.pram[c as usize] & 0x7FFF })
            }));
            return true;
        }
        let main = emu_core::main_scroll(&p.scrolls[i]);
        if main[0] < 0 {
            return false;
        }
        out.scroll = main;
        // Le décor est souvent réparti sur plusieurs fonds qui bougent ensemble.
        let mut layers: Vec<usize> = (0..4).filter(|j| {
            *j == i || self.layer.is_none() && self.travel[i] > 24.0 && self.apart[i][*j] < 2.0 && self.travel[*j] > self.travel[i] * 0.8 && p.scrolls[*j][H / 2][0] >= 0
        }).collect();
        layers.sort_by_key(|j| (p.priority(*j), *j));
        for (y, line) in p.scrolls[i].iter().enumerate() {
            for x in 0..W {
                let c = layers.iter().map(|j| p.planes[*j][y * W + x]).find(|c| *c != HIDDEN).unwrap_or(HIDDEN);
                out.pixels.push(if *line == main || p.is_turned(i) { paint(c) } else { [0; 4] });
            }
        }
        true
    }

    fn sprites(&self, out: &mut Vec<emu_core::Sprite>) {
        let p = &self.hw.ppu;
        if self.ground().is_some_and(|i| !(p.is_turned(i) && p.turned[i - 2])) {
            p.list(out);
        }
    }

    fn save_state(&mut self) -> Vec<u8> {
        StateIo::save(b"MRGBA001", self)
    }
    fn load_state(&mut self, d: &[u8]) -> Result<(), String> {
        StateIo::load(b"MRGBA001", d, self)
    }
}
