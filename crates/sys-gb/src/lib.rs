//! Game Boy et Game Boy Color.
//!
//! Écrit en Rust d'après ares (voir `THIRD-PARTY.md`).

mod apu;
mod cart;
mod ppu;

use apu::Apu;
use cart::Cart;
use cpu_sm83::{Bus, Sm83};
use emu_core::{
    Button, Core, Firmware, Frame, Input, Kind, Media, Pad, Region, Scenery, SettingDef, Settings, StateIo, System,
    SystemInfo, persist,
};
use ppu::{DOTS_PER_FRAME, H, Layers, Ppu, W};

const fn def(key: &'static str, group: &'static str, label: &'static str, help: &'static str, kind: Kind) -> SettingDef {
    SettingDef { key, group, label, help, kind, restart: false }
}
const VOL: Kind = Kind::Int { default: 100, min: 0, max: 100 };

static SETTINGS: &[SettingDef] = &[
    SettingDef {
        restart: true,
        ..def("gb.model", "Console", "Quelle Game Boy", "Automatique choisit selon le jeu. Game Boy Color met aussi des couleurs aux anciens jeux.",
            Kind::Choice(&[("auto", "Automatique"), ("dmg", "Game Boy"), ("cgb", "Game Boy Color")]))
    },
    SettingDef {
        restart: true,
        ..def("gb.boot", "Console", "Logo au démarrage", "Montre le logo Nintendo avant le jeu. Il faut le bios dans le dossier des bios.", Kind::Bool(false))
    },
    def("gb.palette", "Couleurs", "Couleurs de l'écran", "Pour les jeux de la première Game Boy.",
        Kind::Choice(&[("dmg", "Game Boy (vert)"), ("pocket", "Game Boy Pocket"), ("light", "Game Boy Light"), ("grey", "Niveaux de gris"), ("custom", "Mes couleurs")])),
    def("gb.color0", "Couleurs", "Couleur la plus claire", "L'une de vos quatre couleurs.", Kind::Color("#f4f1de")),
    def("gb.color1", "Couleurs", "Couleur claire", "L'une de vos quatre couleurs.", Kind::Color("#e07a5f")),
    def("gb.color2", "Couleurs", "Couleur sombre", "L'une de vos quatre couleurs.", Kind::Color("#81536a")),
    def("gb.color3", "Couleurs", "Couleur la plus sombre", "L'une de vos quatre couleurs.", Kind::Color("#2b2d42")),
    def("gb.sprite_colors", "Couleurs des sprites", "Personnages d'une autre couleur", "Pour qu'ils ressortent du décor, dans les jeux de la première Game Boy.", Kind::Bool(false)),
    def("gb.obj0_color0", "Couleurs des sprites", "Personnages 1 : couleur la plus claire", "Le jeu range ses personnages en deux groupes, chacun avec ses couleurs.", Kind::Color("#f4f1de")),
    def("gb.obj0_color1", "Couleurs des sprites", "Personnages 1 : couleur claire", "Le jeu range ses personnages en deux groupes, chacun avec ses couleurs.", Kind::Color("#e07a5f")),
    def("gb.obj0_color2", "Couleurs des sprites", "Personnages 1 : couleur sombre", "Le jeu range ses personnages en deux groupes, chacun avec ses couleurs.", Kind::Color("#81536a")),
    def("gb.obj0_color3", "Couleurs des sprites", "Personnages 1 : couleur la plus sombre", "Le jeu range ses personnages en deux groupes, chacun avec ses couleurs.", Kind::Color("#2b2d42")),
    def("gb.obj1_color0", "Couleurs des sprites", "Personnages 2 : couleur la plus claire", "Le jeu range ses personnages en deux groupes, chacun avec ses couleurs.", Kind::Color("#f4f1de")),
    def("gb.obj1_color1", "Couleurs des sprites", "Personnages 2 : couleur claire", "Le jeu range ses personnages en deux groupes, chacun avec ses couleurs.", Kind::Color("#e07a5f")),
    def("gb.obj1_color2", "Couleurs des sprites", "Personnages 2 : couleur sombre", "Le jeu range ses personnages en deux groupes, chacun avec ses couleurs.", Kind::Color("#81536a")),
    def("gb.obj1_color3", "Couleurs des sprites", "Personnages 2 : couleur la plus sombre", "Le jeu range ses personnages en deux groupes, chacun avec ses couleurs.", Kind::Color("#2b2d42")),
    def("gb.lcd_colors", "Couleurs", "Couleurs d'époque (%)", "À 100, les couleurs un peu ternes de la vraie console. À 0, des couleurs vives.", Kind::Int { default: 100, min: 0, max: 100 }),
    def("gb.ghosting", "Couleurs", "Traînée derrière les mouvements (%)", "L'écran d'époque était lent : l'image précédente restait un instant. Vers 50, certains jeux y gagnent de vraies transparences.", Kind::Int { default: 0, min: 0, max: 90 }),
    def("gb.tilt", "Commandes", "Pencher la console", "Pour les jeux qui se jouaient en penchant la Game Boy.",
        Kind::Choice(&[("auto", "Stick, sinon souris"), ("stick", "Stick"), ("mouse", "Souris"), ("off", "À plat")])),
    def("gb.tilt_force", "Commandes", "Sensibilité (%)", "Plus haut, il suffit de pencher un peu.", Kind::Int { default: 100, min: 25, max: 300 }),
    def("gb.sprite_limit", "Affichage", "Clignotement d'origine", "La console faisait clignoter les personnages quand il y en avait trop à l'écran. Coupez-le pour les voir tout le temps.", Kind::Bool(true)),
    def("gb.show_bg", "Calques", "Décor", "Le paysage et les murs. Coupez-le pour ne voir que les personnages.", Kind::Bool(true)),
    def("gb.show_window", "Calques", "Score et menus", "La barre avec les vies, le score ou les textes.", Kind::Bool(true)),
    def("gb.show_sprites", "Calques", "Personnages et objets", "Tout ce qui bouge. Coupez-les pour ne voir que le décor.", Kind::Bool(true)),
    def("gb.vol_square1", "Volumes", "Mélodie 1", "L'un des sons qui jouent l'air de la musique.", VOL),
    def("gb.vol_square2", "Volumes", "Mélodie 2", "L'un des sons qui jouent l'air de la musique.", VOL),
    def("gb.vol_wave", "Volumes", "Basse et voix", "Le son grave de la musique ; certains jeux s'en servent pour parler.", VOL),
    def("gb.vol_noise", "Volumes", "Percussions et bruitages", "Le rythme, les explosions, le vent.", VOL),
];

static FIRMWARE: &[Firmware] = &[
    Firmware { id: "dmg", names: &["gb_bios.bin", "dmg_boot.bin"], size: 0x100, required: false },
    Firmware { id: "cgb", names: &["gbc_bios.bin", "cgb_boot.bin"], size: 0x900, required: false },
];

const FPS: f64 = 4_194_304.0 / DOTS_PER_FRAME as f64;
const BUTTONS: &[Button] = &[
    Button::Right, Button::Left, Button::Up, Button::Down,
    Button::A, Button::B, Button::Select, Button::Start,
];

static GB: SystemInfo = SystemInfo {
    id: "gb", name: "Game Boy", extensions: &["gb", "dmg", "sgb"], fps: FPS,
    audio_rate: apu::OUTPUT_RATE, buttons: BUTTONS, settings: SETTINGS, firmware: FIRMWARE,
};
static GBC: SystemInfo = SystemInfo { id: "gbc", name: "Game Boy Color", extensions: &["gbc", "cgb"], ..GB };

fn load(info: &'static SystemInfo, media: Media, s: &Settings) -> Result<Box<dyn Core>, String> {
    Ok(Box::new(Gb::new(info, media, s)?))
}
pub static SYSTEMS: [System; 2] = [
    System { info: &GB, load: |m, s| load(&GB, m, s) },
    System { info: &GBC, load: |m, s| load(&GBC, m, s) },
];

/// Tout sauf le processeur : c'est le bus qui fait avancer la console.
pub struct Hw {
    /// Codes de triche en service.
    pub cheats: emu_core::cheat::Cheats,
    pub cart: Cart,
    ppu: Ppu,
    apu: Apu,
    boot: Vec<u8>,
    boot_on: bool,
    wram: Vec<u8>,
    hram: Vec<u8>,
    svbk: u8,
    pad: u8,
    p1: u8,
    iflag: u8,
    ie: u8,
    div: u16,
    tima: u8, tma: u8, tac: u8,
    timer_line: bool,
    /// Cycles machine avant le rechargement de TIMA.
    timer_reload: u8,
    timer_reloading: bool,
    sb: u8, sc: u8, serial_bits: u8,
    dma_page: u8,
    /// Octets restants à copier.
    dma_left: u8,
    /// Demandé, commence au cycle suivant.
    dma_start: bool,
    dma_busy: bool,
    key1: u8,
    hdma_src: u16, hdma_dst: u16, hdma_len: u8,
    hdma_on: bool,
    hdma_pending: bool,
    misc: [u8; 4],
    /// Octets envoyés sur le port série, lus par les ROM de test.
    pub serial_out: Vec<u8>,
}
persist!(Hw {
    cart, ppu, apu, boot_on, wram, hram, svbk, pad, p1, iflag, ie, div, tima, tma, tac,
    timer_line, timer_reload, timer_reloading, sb, sc, serial_bits, dma_page, dma_left, dma_start, dma_busy, key1,
    hdma_src, hdma_dst, hdma_len, hdma_on, hdma_pending, misc,
});

impl Hw {
    fn new(cart: Cart, cgb: bool, boot: Vec<u8>) -> Self {
        let mode = cgb && cart.cgb_flag & 0x80 != 0;
        let mut hw = Self {
            cheats: Default::default(),
            cart, ppu: Ppu::new(cgb, mode), apu: Apu::new(cgb),
            boot_on: !boot.is_empty(), boot,
            wram: vec![0; 0x8000], hram: vec![0; 0x80], svbk: 0, pad: 0, p1: 0x30, iflag: 0, ie: 0,
            div: 8, tima: 0, tma: 0, tac: 0, timer_line: false, timer_reload: 0,
            timer_reloading: false, sb: 0, sc: 0, serial_bits: 0, dma_page: 0xFF, dma_left: 0, dma_start: false, dma_busy: false,
            key1: 0, hdma_src: 0, hdma_dst: 0, hdma_len: 0x7F, hdma_on: false, hdma_pending: false,
            misc: [0; 4], serial_out: vec![],
        };
        if hw.boot_on {
            // Le bios couleur choisit lui-même le mode, par le registre KEY0.
            (hw.ppu.cgb_mode, hw.ppu.opri) = (cgb, !cgb);
        } else {
            for (a, v) in [(0x26, 0x80), (0x11, 0x80), (0x12, 0xF3), (0x14, 0x80), (0x25, 0xF3), (0x24, 0x77)] {
                hw.apu.write(a, v);
            }
            hw.div = if cgb { if mode { 0x1EA0 } else { 0x2674 } } else { 0xABC8 };
            hw.iflag = 1;
            hw.p1 = if cgb { 0x30 } else { 0 };
            hw.ppu.skip_boot();
        }
        hw
    }

    /// Un demi-cycle machine à vitesse simple : 2 points d'écran, 1 cycle audio.
    fn video_audio(&mut self) {
        self.ppu.tick2();
        self.apu.run();
        self.cart.tick(2);
        self.take_video_irq();
        if self.ppu.hblank_edge {
            self.ppu.hblank_edge = false;
            self.hdma_pending |= self.hdma_on;
        }
    }

    fn take_video_irq(&mut self) {
        self.iflag |= std::mem::take(&mut self.ppu.irq);
    }

    fn set_div(&mut self, div: u16) {
        let fell = |bit: u16| self.div & !div & 1 << bit != 0;
        if fell(if self.ppu.double { 13 } else { 12 }) {
            self.apu.sequencer();
        }
        let serial = fell(if self.ppu.cgb_mode && self.sc & 2 != 0 { 3 } else { 8 });
        self.div = div;
        if serial && self.sc & 0x81 == 0x81 {
            self.sb = self.sb << 1 | 1;
            self.serial_bits -= 1;
            if self.serial_bits == 0 {
                self.sc &= 0x7F;
                self.iflag |= 8;
            }
        }
        self.timer_edge();
    }

    fn timer_edge(&mut self) {
        let bit = [9, 3, 5, 7][self.tac as usize & 3];
        let line = self.tac & 4 != 0 && self.div >> bit & 1 != 0;
        if self.timer_line && !line {
            self.tima = self.tima.wrapping_add(1);
            self.timer_reload = (self.tima == 0) as u8;
        }
        self.timer_line = line;
    }

    /// Un cycle machine.
    fn cycle(&mut self) {
        self.timer_reloading = self.timer_reload == 1;
        self.timer_reload = self.timer_reload.saturating_sub(1);
        if self.timer_reloading {
            self.tima = self.tma;
            self.iflag |= 4;
        }
        self.set_div(self.div.wrapping_add(4));
        self.video_audio();
        if !self.ppu.double {
            self.video_audio();
        }
        self.dma_busy = self.dma_left > 0;
        if self.dma_busy {
            let i = 160 - self.dma_left;
            self.dma_left -= 1;
            // La puce ne voit pas les registres : 0xE0-0xFF retombe en mémoire vive.
            let page = if self.dma_page >= 0xE0 { self.dma_page - 0x20 } else { self.dma_page };
            self.ppu.oam[i as usize] = self.peek((page as u16) << 8 | i as u16);
        }
        if self.dma_start {
            self.dma_start = false;
            self.dma_left = 160;
        }
    }

    /// Transfert de 16 octets vers la mémoire vidéo.
    fn hdma_block(&mut self) {
        for _ in 0..16 {
            let s = self.hdma_src;
            let v = if (0x8000..0xA000).contains(&s) || s >= 0xE000 { 0xFF } else { self.peek(s) };
            let at = (self.ppu.vbk as usize & 1) << 13 | self.hdma_dst as usize & 0x1FFF;
            self.ppu.vram[at] = v;
            self.hdma_src = s.wrapping_add(1);
            self.hdma_dst = self.hdma_dst.wrapping_add(1);
        }
        for _ in 0..if self.ppu.double { 16 } else { 8 } {
            self.cycle();
        }
        self.hdma_len = self.hdma_len.wrapping_sub(1);
        if self.hdma_len == 0xFF {
            self.hdma_on = false;
        }
    }

    fn wram_at(&self, a: u16) -> usize {
        let a = a as usize & 0x1FFF;
        if a < 0x1000 { a } else { (self.svbk as usize & 7).max(1) << 12 | a & 0xFFF }
    }

    fn joypad(&self) -> u8 {
        let mut v = 0x0F;
        if self.p1 & 0x10 == 0 {
            v &= !self.pad & 15;
        }
        if self.p1 & 0x20 == 0 {
            v &= !self.pad >> 4;
        }
        v
    }
    fn change_joypad(&mut self, f: impl FnOnce(&mut Self)) {
        let before = self.joypad();
        f(self);
        if before & !self.joypad() != 0 {
            self.iflag |= 16;
        }
    }

    /// Lecture mémoire (hors registres) sans faire avancer la console.
    fn peek(&self, a: u16) -> u8 {
        match a {
            0..=0xFF if self.boot_on => self.boot[a as usize],
            0x200..=0x8FF if self.boot_on && self.boot.len() > 0x100 => self.boot[a as usize],
            0..=0x7FFF | 0xA000..=0xBFFF => self.cheats.byte(a as u32, self.cart.read(a)),
            0x8000..=0x9FFF if self.ppu.vram_readable() => {
                self.ppu.vram[(self.ppu.vbk as usize & 1) << 13 | a as usize & 0x1FFF]
            }
            0xC000..=0xFDFF => self.wram[self.wram_at(a)],
            _ => 0xFF,
        }
    }

    fn read_reg(&mut self, r: u8) -> u8 {
        let (p, color) = (&self.ppu, self.ppu.cgb_mode);
        match r {
            0x00 => 0xC0 | self.p1 | self.joypad(),
            0x01 => self.sb,
            0x02 => self.sc | if color { 0x7C } else { 0x7E },
            0x04 => (self.div >> 8) as u8,
            0x05 => self.tima,
            0x06 => self.tma,
            0x07 => self.tac | 0xF8,
            0x0F => self.iflag | 0xE0,
            0x10..=0x3F | 0x76 | 0x77 => self.apu.read(r),
            0x40 => p.lcdc,
            0x41 => p.read_stat(),
            0x42 => p.scy,
            0x43 => p.scx,
            0x44 => p.read_ly(),
            0x45 => p.lyc,
            0x46 => self.dma_page,
            0x47 => p.bgp,
            0x48 => p.obp[0],
            0x49 => p.obp[1],
            0x4A => p.wy,
            0x4B => p.wx,
            0x4D if color => self.key1 & 1 | (p.double as u8) << 7 | 0x7E,
            0x4F if p.cgb => p.vbk | 0xFE,
            0x55 if color => self.hdma_len & 0x7F | (!self.hdma_on as u8) << 7,
            0x56 if color => 0x3E,
            0x68 if p.cgb => p.bgpi | 0x40,
            0x69 if color && p.vram_readable() => p.pal[p.bgpi as usize & 63],
            0x6A if p.cgb => p.obpi | 0x40,
            0x6B if color && p.vram_readable() => p.pal[64 + (p.obpi as usize & 63)],
            0x6C if p.cgb => p.opri as u8 | 0xFE,
            0x70 if color => self.svbk | 0xF8,
            0x74 if !color => 0xFF,
            0x72..=0x74 if p.cgb => self.misc[r as usize - 0x72],
            0x75 if p.cgb => self.misc[3] | 0x8F,
            0x80..=0xFE => self.hram[r as usize & 0x7F],
            0xFF => self.ie,
            _ => 0xFF,
        }
    }

    fn write_reg(&mut self, r: u8, v: u8) {
        let color = self.ppu.cgb_mode;
        match r {
            0x00 => self.change_joypad(|s| s.p1 = v & 0x30),
            0x01 => self.sb = v,
            0x02 => {
                self.sc = v & if color { 0x83 } else { 0x81 };
                if v & 0x80 != 0 {
                    self.serial_bits = 8;
                    if v & 1 != 0 && self.serial_out.len() < 1 << 16 {
                        self.serial_out.push(self.sb);
                    }
                }
            }
            0x04 => self.set_div(0),
            0x05 if !self.timer_reloading => {
                self.tima = v;
                self.timer_reload = 0;
            }
            0x06 => {
                self.tma = v;
                if self.timer_reloading {
                    self.tima = v;
                }
            }
            0x07 => {
                self.tac = v & 7;
                self.timer_edge();
                if self.timer_reload > 0 {
                    // L'écriture tombe en fin de cycle : le rechargement est immédiat.
                    self.timer_reload = 0;
                    self.tima = self.tma;
                    self.iflag |= 4;
                }
            }
            0x0F => self.iflag = v & 0x1F,
            0x10..=0x3F => self.apu.write(r, v),
            0x40 => {
                self.ppu.write_lcdc(v);
                self.take_video_irq();
            }
            0x41 => {
                self.ppu.write_stat(v);
                self.take_video_irq();
            }
            0x42 => self.ppu.scy = v,
            0x43 => self.ppu.scx = v,
            0x45 => (self.ppu.lyc, self.ppu.stale) = (v, true),
            0x46 => {
                self.dma_page = v;
                self.dma_start = true;
            }
            0x47 => self.ppu.bgp = v,
            0x48 => self.ppu.obp[0] = v,
            0x49 => self.ppu.obp[1] = v,
            0x4A => self.ppu.wy = v,
            0x4B => self.ppu.wx = v,
            0x4C if self.ppu.cgb && self.boot_on => (self.ppu.cgb_mode, self.ppu.stale) = (v & 0x0C == 0, true),
            0x4D if color => self.key1 = v & 1,
            0x4F if color => self.ppu.vbk = v & 1,
            0x50 if v & 1 != 0 => self.boot_on = false,
            0x51 if color => self.hdma_src = self.hdma_src & 0xFF | (v as u16) << 8,
            0x52 if color => self.hdma_src = self.hdma_src & 0xFF00 | v as u16 & 0xF0,
            0x53 if color => self.hdma_dst = self.hdma_dst & 0xFF | (v as u16) << 8,
            0x54 if color => self.hdma_dst = self.hdma_dst & 0xFF00 | v as u16 & 0xF0,
            0x55 if color => {
                self.hdma_len = v & 0x7F;
                if v & 0x80 != 0 {
                    self.hdma_on = true;
                    self.hdma_pending = self.ppu.read_stat() & 3 == 0;
                } else if self.hdma_on {
                    // Couper un transfert en cours n'en lance pas un autre.
                    self.hdma_on = false;
                } else {
                    self.cycle();
                    while self.hdma_len != 0xFF {
                        self.hdma_block();
                    }
                }
            }
            0x68 if self.ppu.cgb => self.ppu.bgpi = v & 0xBF,
            // Le bios colorise les jeux Game Boy après avoir quitté le mode couleur.
            0x69 if color || self.boot_on => self.ppu.write_pal(false, v),
            0x6A if self.ppu.cgb => self.ppu.obpi = v & 0xBF,
            0x6B if color || self.boot_on => self.ppu.write_pal(true, v),
            0x6C if self.boot_on => self.ppu.opri = v & 1 != 0,
            0x70 if color => self.svbk = v & 7,
            0x72..=0x75 if self.ppu.cgb => self.misc[r as usize - 0x72] = v,
            0x80..=0xFE => self.hram[r as usize & 0x7F] = v,
            0xFF => self.ie = v,
            _ => {}
        }
    }

    /// Contenu brut de la carte de fond, en texte : diagnostic des ROM de test.
    pub fn screen_text(&self) -> String {
        let row = |y: usize| (0..20).map(move |x| (self.ppu.vram[0x1800 + y * 32 + x] as char).to_ascii_lowercase());
        (0..18).map(|y| row(y).map(|c| if c.is_ascii_graphic() { c } else { ' ' }).collect::<String>())
            .map(|l| l.trim_end().to_string()).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" | ")
    }
}

impl Bus for Hw {
    fn read(&mut self, a: u16) -> u8 {
        self.cycle();
        match a {
            0xFE00..=0xFE9F if self.ppu.oam_readable() && !self.dma_busy => self.ppu.oam[a as usize & 0xFF],
            0xFEA0..=0xFEFF => 0,
            0xFF00.. => self.read_reg(a as u8),
            _ => self.peek(a),
        }
    }

    fn write(&mut self, a: u16, v: u8) {
        self.cycle();
        match a {
            0..=0x7FFF | 0xA000..=0xBFFF => self.cart.write(a, v),
            0x8000..=0x9FFF => {
                if self.ppu.vram_writable() {
                    self.ppu.vram[(self.ppu.vbk as usize & 1) << 13 | a as usize & 0x1FFF] = v;
                }
            }
            0xC000..=0xFDFF => {
                let i = self.wram_at(a);
                self.wram[i] = v;
            }
            0xFE00..=0xFE9F => {
                if self.ppu.oam_writable() && !self.dma_busy {
                    self.ppu.oam[a as usize & 0xFF] = v;
                }
            }
            0xFEA0..=0xFEFF => {}
            _ => self.write_reg(a as u8, v),
        }
    }

    fn idle(&mut self) {
        self.cycle();
    }
    fn pending(&self) -> u8 {
        self.ie & self.iflag & 0x1F
    }
    fn ack(&mut self, bit: u8) {
        self.iflag &= !(1 << bit);
    }

    fn stop(&mut self) {
        self.set_div(0);
        if self.key1 & 1 != 0 {
            self.key1 = 0;
            for _ in 0..2050 {
                self.cycle();
            }
            (self.ppu.double, self.ppu.stale) = (!self.ppu.double, true);
            self.set_div(0);
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Tilt { Auto, Stick, Mouse, Off }

pub struct Gb {
    info: &'static SystemInfo,
    pub cpu: Sm83,
    pub hw: Hw,
    /// Couleur interne vers RGBA.
    lut: Vec<[u8; 4]>,
    /// Part de l'image précédente, sur 256.
    ghosting: u16,
    tilt: (Tilt, f32),
    last: Vec<[u8; 4]>,
}

struct Snapshot<'a>(&'a mut Sm83, &'a mut Hw);
impl emu_core::Persist for Snapshot<'_> {
    fn persist(&mut self, s: &mut StateIo) {
        self.0.persist(s);
        self.1.persist(s);
    }
}
const STATE_TAG: &[u8; 8] = b"MRGB0002";

impl Gb {
    pub fn new(info: &'static SystemInfo, mut media: Media, s: &Settings) -> Result<Self, String> {
        let cart = Cart::new(media.rom)?;
        let cgb = match s.text("gb.model") {
            "dmg" => false,
            "cgb" => true,
            _ => cart.cgb_flag & 0x80 != 0,
        };
        let boot = if s.bool("gb.boot") {
            let (id, size) = if cgb { ("cgb", 0x900) } else { ("dmg", 0x100) };
            media.firmware.remove(id).filter(|b| b.len() == size).unwrap_or_default()
        } else {
            vec![]
        };
        let mut gb = Self {
            info, cpu: Sm83::default(), hw: Hw::new(cart, cgb, boot),
            lut: vec![], ghosting: 0, tilt: (Tilt::Auto, 1.0), last: vec![],
        };
        gb.power();
        gb.configure(s);
        Ok(gb)
    }

    fn power(&mut self) {
        self.cpu = Sm83::default();
        if self.hw.boot_on {
            return;
        }
        let (af, bc, de, hl) = if self.hw.ppu.cgb {
            if self.hw.ppu.cgb_mode { (0x1180, 0, 0xFF56, 0x000D) } else { (0x1180, 0, 0x0008, 0x007C) }
        } else {
            (0x01B0, 0x0013, 0x00D8, 0x014D)
        };
        self.cpu.set_af(af);
        for (i, v) in [bc, de, hl, 0xFFFE].into_iter().enumerate() {
            self.cpu.set_rp(i, v);
        }
        self.cpu.pc = 0x100;
    }

    fn build_lut(&mut self, s: &Settings) {
        self.lut = if self.hw.ppu.cgb {
            let fix = s.int("gb.lcd_colors") as u32;
            (0..0x8000u32)
                .map(|c| {
                    let (r, g, b) = (c & 31, c >> 5 & 31, c >> 10 & 31);
                    let raw = [r, g, b].map(|v| v << 3 | v >> 2);
                    let lcd = [r * 26 + g * 4 + b * 2, g * 24 + b * 8, r * 6 + g * 4 + b * 22].map(|v| v.min(960) * 255 / 960);
                    let mix = |i: usize| ((raw[i] * (100 - fix) + lcd[i] * fix) / 100) as u8;
                    [mix(0), mix(1), mix(2), 255]
                })
                .collect()
        } else {
            let custom = |p: &str| [0, 1, 2, 3].map(|i| s.color(&format!("gb.{p}{i}")));
            let p = match s.text("gb.palette") {
                "light" => [[0x00, 0xB5, 0x81], [0x00, 0x9A, 0x71], [0x00, 0x69, 0x4A], [0x00, 0x4F, 0x3B]],
                "pocket" => [[0xE0, 0xDB, 0xCD], [0xA8, 0x9F, 0x94], [0x70, 0x6B, 0x66], [0x2B, 0x2B, 0x26]],
                "grey" => [[0xFF; 3], [0xAA; 3], [0x55; 3], [0; 3]],
                "custom" => custom("color"),
                _ => [[0xAE, 0xD9, 0x27], [0x58, 0xA0, 0x28], [0x20, 0x62, 0x29], [0x1A, 0x45, 0x2A]],
            };
            // Teintes du fond, puis de chacune des deux palettes de sprites.
            let all = if s.bool("gb.sprite_colors") { [p, custom("obj0_color"), custom("obj1_color")] } else { [p; 3] };
            all.iter().flatten().map(|c| [c[0], c[1], c[2], 255]).collect()
        };
    }

    pub fn title(&self) -> String {
        self.hw.cart.title()
    }
}

impl Core for Gb {
    fn info(&self) -> &'static SystemInfo {
        self.info
    }

    fn run_frame(&mut self, input: &Input, out: &mut Frame) {
        for i in 0..self.hw.cheats.writes.len() {
            let p = self.hw.cheats.writes[i];
            if (0xFF80..0xFFFF).contains(&p.addr) {
                self.hw.hram[p.addr as usize & 0x7F] = p.value as u8;
                continue;
            }
            let at = match p.addr >> 16 {
                0 => self.hw.wram_at(p.addr as u16),
                bank => (bank as usize & 7) << 12 | p.addr as usize & 0xFFF,
            };
            if let Some(b) = self.hw.wram.get_mut(at) {
                *b = p.value as u8;
            }
        }
        let pad: Pad = input.pads[0];
        let bits = BUTTONS.iter().enumerate().fold(0, |v, (i, b)| v | (pad.pressed(*b) as u8) << i);
        // Une croix réelle ne peut pas presser deux directions opposées.
        let bits = if bits & 3 == 3 { bits & !3 } else { bits };
        let bits = if bits & 12 == 12 { bits & !12 } else { bits };
        self.hw.change_joypad(|s| s.pad = bits);

        let stick = Some(input.stick).filter(|s| *s != [0.0; 2]);
        let mouse = input.pointer.map(|p| [p.x * 2.0 - 1.0, p.y * 2.0 - 1.0]);
        let tilt = match self.tilt.0 { Tilt::Auto => stick.or(mouse), Tilt::Stick => stick, Tilt::Mouse => mouse, Tilt::Off => None };
        self.hw.cart.tilt = tilt.unwrap_or_default().map(|v| v * self.tilt.1);

        self.hw.ppu.frame_done = false;
        while !self.hw.ppu.frame_done {
            if self.hw.hdma_pending && !self.cpu.halted {
                self.hw.hdma_pending = false;
                self.hw.hdma_block();
            }
            self.cpu.step(&mut self.hw);
        }

        (out.width, out.height) = (W, H);
        out.audio.clear();
        out.audio.append(&mut self.hw.apu.out);
        out.pixels.clear();
        out.pixels.extend(self.hw.ppu.fb.iter().map(|c| self.lut[*c as usize]));
        if self.ghosting > 0 {
            for (p, old) in out.pixels.iter_mut().zip(&self.last) {
                *p = std::array::from_fn(|i| ((p[i] as u16 * (256 - self.ghosting) + old[i] as u16 * self.ghosting) / 256) as u8);
            }
            self.last.clone_from(&out.pixels);
        }
    }

    fn reset(&mut self) {
        let (cgb, gains, layers) = (self.hw.ppu.cgb, self.hw.apu.gains, self.hw.ppu.layers);
        let boot = std::mem::take(&mut self.hw.boot);
        // Une cartouche minimale tient la place le temps du remplacement.
        let blank = Cart::new(vec![0; 0x8000]).expect("cartouche vide valide");
        let mut cart = std::mem::replace(&mut self.hw.cart, blank);
        cart.reset();
        let cheats = std::mem::take(&mut self.hw.cheats);
        self.hw = Hw { cheats, ..Hw::new(cart, cgb, boot) };
        (self.hw.apu.gains, self.hw.ppu.layers) = (gains, layers);
        self.power();
    }

    fn configure(&mut self, s: &Settings) {
        self.build_lut(s);
        self.ghosting = s.int("gb.ghosting") as u16 * 256 / 100;
        let tilt = match s.text("gb.tilt") { "stick" => Tilt::Stick, "mouse" => Tilt::Mouse, "off" => Tilt::Off, _ => Tilt::Auto };
        self.tilt = (tilt, s.int("gb.tilt_force") as f32 / 100.0);
        self.last.clear();
        self.hw.ppu.layers = Layers {
            bg: s.bool("gb.show_bg"),
            window: s.bool("gb.show_window"),
            sprites: s.bool("gb.show_sprites"),
            sprite_limit: s.bool("gb.sprite_limit"),
        };
        self.hw.apu.settle();
        self.hw.apu.gains = ["gb.vol_square1", "gb.vol_square2", "gb.vol_wave", "gb.vol_noise"]
            .map(|k| s.int(k) as f32 / 100.0);
    }

    fn save_ram(&self) -> Option<Vec<u8>> {
        self.hw.cart.save()
    }
    fn load_save_ram(&mut self, data: &[u8]) {
        self.hw.cart.load(data);
    }
    fn take_shake(&mut self) -> bool {
        self.hw.cart.take_shake()
    }
    fn take_save_dirty(&mut self) -> bool {
        std::mem::take(&mut self.hw.cart.dirty)
    }

    fn set_cheats(&mut self, list: &[emu_core::cheat::Patch]) {
        self.hw.cheats = emu_core::cheat::Cheats::new(list, |a| (0xC000..0xE000).contains(&(a & 0xFFFF)) || a >= 0xFF80);
    }

    fn memory(&self, region: Region) -> &[u8] {
        match region {
            Region::Rom => &self.hw.cart.rom,
            Region::Ram => &self.hw.wram,
            Region::Vram => &self.hw.ppu.vram,
            Region::High => &self.hw.hram,
            Region::SaveRam => &self.hw.cart.ram,
        }
    }
    fn scenery(&self, out: &mut Scenery) -> bool {
        let p = &self.hw.ppu;
        (out.width, out.height, out.wrap) = (W, H, [256; 2]);
        out.scroll = emu_core::main_scroll(&p.scrolls);
        out.pixels.clear();
        for (line, row) in p.scrolls.iter().zip(p.scenery.chunks_exact(W)) {
            let same = *line == out.scroll;
            out.pixels.extend(row.iter().map(|c| if same && *c != ppu::HIDDEN { self.lut[*c as usize] } else { [0; 4] }));
        }
        true
    }
    fn sprites(&self, out: &mut Vec<emu_core::Sprite>) {
        let p = &self.hw.ppu;
        let lines = |mask: u8| p.controls.iter().filter(|c| **c & mask == mask).count();
        if p.lcdc & 0x80 != 0 && lines(2) >= 16 {
            let h = if lines(6) * 2 > lines(2) { 16 } else { 8 };
            out.extend(p.oam.chunks_exact(4).map(|o| {
                let tile = if h == 16 { o[2] & 0xFE } else { o[2] } as usize;
                let a = tile * 16 + if p.cgb_mode { (o[3] as usize >> 3 & 1) * 0x2000 } else { 0 };
                [o[1] as i32 - 8, o[0] as i32 - 16, 8, h, emu_core::look(p.vram[a..a + h as usize * 2].iter().copied())]
            }));
        }
    }
    fn colors(&self) -> &[[u8; 4]] {
        &self.lut
    }

    fn save_state(&mut self) -> Vec<u8> {
        self.hw.apu.settle();
        StateIo::save(STATE_TAG, &mut Snapshot(&mut self.cpu, &mut self.hw))
    }
    fn load_state(&mut self, data: &[u8]) -> Result<(), String> {
        let backup = self.save_state();
        // Le modèle de console fait partie de l'état : la table de couleurs doit suivre.
        let cgb = self.hw.ppu.cgb;
        let mut r = StateIo::load(STATE_TAG, data, &mut Snapshot(&mut self.cpu, &mut self.hw));
        if r.is_ok() && self.hw.ppu.cgb != cgb {
            r = Err("cette sauvegarde d'état vient d'un autre modèle de console".into());
        }
        if r.is_err() {
            StateIo::load(STATE_TAG, &backup, &mut Snapshot(&mut self.cpu, &mut self.hw))?;
        }
        self.hw.ppu.restored();
        self.hw.cart.dirty = true;
        r
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Petit programme qui fait bouger l'écran et la mémoire de sauvegarde.
    fn rom() -> Vec<u8> {
        let mut r = vec![0; 0x8000];
        (r[0x147], r[0x149]) = (0x03, 0x02);
        // ld a,0A ; ld (0000),a ; boucle: inc b ; ld a,b ; ldh (47),a ; ld (A000),a ; ldh (13),a ; jr boucle
        let code = [0x3E, 0x0A, 0xEA, 0, 0, 0x04, 0x78, 0xE0, 0x47, 0xEA, 0, 0xA0, 0xE0, 0x13, 0x18, 0xF5];
        r[0x100..0x100 + code.len()].copy_from_slice(&code);
        r
    }

    fn boot() -> Gb {
        let s = Settings::with_defaults(SETTINGS);
        Gb::new(&GB, Media { rom: rom(), ..Default::default() }, &s).unwrap()
    }

    #[test]
    fn state_restores_exact_run() {
        let (mut gb, mut a, mut b, i) = (boot(), Frame::default(), Frame::default(), Input::default());
        (0..5).for_each(|_| gb.run_frame(&i, &mut a));
        let state = gb.save_state();
        (0..5).for_each(|_| gb.run_frame(&i, &mut a));
        let end = gb.save_state();
        let mut other = boot();
        other.load_state(&state).unwrap();
        (0..5).for_each(|_| other.run_frame(&i, &mut b));
        assert!(a.pixels == b.pixels && end == other.save_state());
    }

    #[test]
    fn bad_state_leaves_game_untouched() {
        let mut gb = boot();
        let before = gb.save_state();
        assert!(gb.load_state(&before[..before.len() / 2]).is_err());
        assert!(gb.load_state(b"autre chose").is_err());
        assert!(gb.save_state() == before);
    }

    #[test]
    fn save_ram_round_trips() {
        let (mut gb, mut f) = (boot(), Frame::default());
        gb.run_frame(&Input::default(), &mut f);
        assert!(gb.take_save_dirty() && !gb.take_save_dirty());
        let ram = gb.save_ram().unwrap();
        let mut other = boot();
        other.load_save_ram(&ram);
        assert_eq!(other.save_ram().unwrap(), ram);
    }
}
