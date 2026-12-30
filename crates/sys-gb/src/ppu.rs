//! Vidéo de la Game Boy (Color). Les tests d'accès et de comparaison de ligne
//! viennent d'ares (`ares/gb/ppu`) ; la durée variable du mode 3 est propre à
//! ce projet : chaque pixel est produit à son cycle, avec les retards dus au
//! défilement, à la fenêtre et aux sprites.

use emu_core::persist;

pub const W: usize = 160;
pub const H: usize = 144;
pub const DOTS_PER_FRAME: u32 = 456 * 154;

#[derive(Clone, Copy, Default)]
struct Sprite { x: u8, attr: u8, lo: u8, hi: u8, y: u8, tile: u8, ready: bool }
persist!(Sprite { x, attr, lo, hi, y, tile, ready });

#[derive(Clone, Copy, Default)]
struct Tile { lo: u8, hi: u8, attr: u8 }
persist!(Tile { lo, hi, attr });

impl Tile {
    fn pixel(&self, x: u8) -> u8 {
        let b = 7 - (x & 7);
        self.lo >> b & 1 | (self.hi >> b & 1) << 1
    }
}

/// Choix d'affichage de l'utilisateur, hors sauvegarde d'état.
#[derive(Clone, Copy)]
pub struct Layers { pub bg: bool, pub window: bool, pub sprites: bool, pub sprite_limit: bool }

pub struct Ppu {
    pub vram: Vec<u8>,
    pub oam: Vec<u8>,
    pub lcdc: u8,
    stat_en: u8,
    pub scy: u8, pub scx: u8,
    pub lyc: u8, pub wy: u8, pub wx: u8,
    pub bgp: u8, pub obp: [u8; 2],
    pub vbk: u8,
    pub bgpi: u8, pub obpi: u8,
    /// Palettes couleur : 64 octets de fond puis 64 octets de sprites.
    pub pal: Vec<u8>,
    /// Priorité des sprites par position (Game Boy) et non par rang (Color).
    pub opri: bool,

    lx: u16,
    ly: u8,
    mode: u8,
    mode_history: u32,
    irq_line: bool,
    /// Résultat LY=LYC, figé quand l'écran est éteint.
    lyc_flag: bool,
    stall: u8,
    px: u8,
    tile: Tile,
    refetch: bool,
    window_on: bool,
    window_line: u8,
    window_x: u8,
    wy_hit: bool,
    sprites: Vec<Sprite>,
    sprite_count: u8,
    sprite_tile: u8,
    /// L'écran reste vide pendant la première image après son allumage.
    warming: bool,
    off_dots: u32,
    /// À revoir au prochain point, même si rien n'a l'air d'avoir changé. Non sauvegardé, comme les deux suivants.
    pub stale: bool,
    /// Position du prochain sprite à charger, et fin du dernier chargé.
    next_sprite: u8,
    sprites_end: u8,

    pub cgb: bool,
    /// Faux pour un jeu Game Boy lancé sur une Game Boy Color.
    pub cgb_mode: bool,
    pub double: bool,
    pub irq: u8,
    pub hblank_edge: bool,
    pub frame_done: bool,
    /// Couleur 15 bits ; sur Game Boy, teinte du fond (0-3) ou d'une palette de sprites (4-7, 8-11).
    pub fb: Vec<u16>,
    /// Décor seul, au même format ; `HIDDEN` sous la fenêtre. Puis défilement de chaque ligne.
    pub scenery: Vec<u16>,
    pub scrolls: [[i32; 2]; H],
    /// Réglages de l'écran à chaque ligne. Bien des jeux coupent les sprites
    /// avant leur barre d'état, en bas : la fin de l'image ne dit rien.
    pub controls: [u8; H],
    pub layers: Layers,
}
pub const HIDDEN: u16 = 0xFFFF;
persist!(Ppu {
    vram, oam, lcdc, stat_en, scy, scx, lyc, wy, wx, bgp, obp, vbk, bgpi, obpi, pal, opri,
    lx, ly, mode, mode_history, irq_line, lyc_flag, stall, px, tile, refetch, window_on, window_line,
    window_x, wy_hit, sprites, sprite_count, sprite_tile, warming, off_dots,
    cgb, cgb_mode, double, irq, hblank_edge, frame_done, fb,
});

impl Ppu {
    pub fn new(cgb: bool, cgb_mode: bool) -> Self {
        Self {
            vram: vec![0; 0x4000], oam: vec![0; 160], lcdc: 0, stat_en: 0, scy: 0, scx: 0,
            lyc: 0, wy: 0, wx: 0, bgp: 0, obp: [0xFF; 2], vbk: 0, bgpi: 0, obpi: 0,
            pal: vec![0xFF; 128], opri: !cgb_mode, lx: 0, ly: 0, mode: 0, mode_history: 0,
            irq_line: false, lyc_flag: false, stall: 0, px: 0, tile: Tile::default(), refetch: true,
            window_on: false, window_line: 0, window_x: 0, wy_hit: false,
            sprites: vec![Sprite::default(); 40], sprite_count: 0, sprite_tile: 0xFF,
            warming: false, off_dots: 0, stale: true, next_sprite: 0, sprites_end: 255, cgb, cgb_mode, double: false, irq: 0,
            hblank_edge: false, frame_done: false,
            fb: vec![if cgb { 0x7FFF } else { 0 }; W * H],
            scenery: vec![HIDDEN; W * H], scrolls: [[0; 2]; H], controls: [0; H],
            layers: Layers { bg: true, window: true, sprites: true, sprite_limit: true },
        }
    }

    /// État laissé par le démarrage, quand aucun bios n'est exécuté.
    pub fn skip_boot(&mut self) {
        self.write_lcdc(0x91);
        self.warming = false;
        self.bgp = 0xFC;
        (self.ly, self.lx) = (0x99, if self.cgb { 100 } else { 396 });
        (self.mode, self.mode_history) = (1, 0x5555_5555);
        if !self.cgb_mode {
            (self.bgpi, self.obpi) = (0x88, 0x90);
            for (o, c) in [
                (0, [0x7FFF, 0x1BEF, 0x6180, 0x0000]),
                (64, [0x7FFF, 0x421F, 0x1CF2, 0x0000]),
                (72, [0x7FFF, 0x421F, 0x1CF2, 0x0000u16]),
            ] {
                for (i, c) in c.iter().enumerate() {
                    self.pal[o + i * 2..][..2].copy_from_slice(&c.to_le_bytes());
                }
            }
        }
    }

    fn on(&self) -> bool {
        self.lcdc & 0x80 != 0
    }
    fn mode_ago(&self, dots: u32) -> u8 {
        (self.mode_history >> (dots * 2) & 3) as u8
    }
    /// Mode vu par le processeur, un cycle machine après l'état interne.
    fn seen_mode(&self) -> u8 {
        if self.on() { self.mode_ago(if self.double { 2 } else { 4 }) } else { 0 }
    }
    /// Passage de la recherche des sprites au dessin.
    fn turning(&self) -> bool {
        self.on() && self.lx >> 2 == 20 && self.seen_mode() == 2
    }
    pub fn vram_readable(&self) -> bool {
        self.seen_mode() != 3 && !self.turning()
    }
    pub fn vram_writable(&self) -> bool {
        self.seen_mode() != 3
    }
    pub fn oam_readable(&self) -> bool {
        self.seen_mode() < 2 && !(self.on() && (1..144).contains(&self.ly) && self.lx < 4)
    }
    pub fn oam_writable(&self) -> bool {
        self.seen_mode() < 2 || self.turning()
    }

    fn lyc_match(&self) -> bool {
        let (ly, lyc) = (self.ly, self.lyc);
        let m = self.lx >> if self.double { 1 } else { 2 };
        if !self.cgb_mode {
            return match (ly, m) {
                (1.., 0) => false,
                (153, 2) => false,
                (153, 3..) => lyc == 0,
                _ => lyc == ly,
            };
        }
        match (ly, m) {
            (1.., 0) if self.double => lyc == ly - 1,
            (153, 8..) => lyc == 0,
            (153, 1..) if !self.double => lyc == 0,
            _ => lyc == ly,
        }
    }

    pub fn read_ly(&self) -> u8 {
        let zero_from = if self.double { 12 } else { 4 };
        if self.ly == 153 && self.lx >= zero_from { 0 } else { self.ly }
    }
    pub fn read_stat(&self) -> u8 {
        0x80 | self.stat_en | (self.lyc_flag as u8) << 2 | self.seen_mode()
    }
    pub fn write_stat(&mut self, v: u8) {
        if !self.cgb && self.on() {
            // Défaut de la Game Boy d'origine : toutes les sources actives un instant.
            self.stat_en = 0x78;
            self.update_stat();
        }
        self.stat_en = v & 0x78;
        self.update_stat();
    }

    fn update_stat(&mut self) {
        if self.on() {
            self.lyc_flag = self.lyc_match();
        }
        let e = self.stat_en;
        let oam_dot = if self.ly == 0 || self.ly == 144 && !self.cgb { 4 } else { 0 };
        let oam = self.lx >= oam_dot && self.lx < oam_dot + 4 && (self.mode == 2 || self.ly == 144);
        let line = e & 0x40 != 0 && self.lyc_flag
            || self.on()
                && (e & 0x08 != 0 && self.mode == 0
                    || e & 0x10 != 0 && self.mode == 1
                    || e & 0x20 != 0 && oam);
        if line && !self.irq_line {
            self.irq |= 2;
        }
        self.irq_line = line;
    }

    pub fn write_lcdc(&mut self, v: u8) {
        let was = self.on();
        self.lcdc = v;
        if was != self.on() {
            (self.ly, self.mode, self.mode_history, self.off_dots) = (0, 0, 0, 0);
            // La première ligne est plus courte et n'a pas de mode 2.
            self.lx = 4;
            self.warming = true;
            (self.window_line, self.wy_hit, self.sprite_count) = (0, self.wy == 0, 0);
            self.update_stat();
            if !self.on() {
                self.fb.fill(if self.cgb { 0x7FFF } else { 0 });
                self.scenery.fill(HIDDEN);
            }
        }
    }

    pub fn write_pal(&mut self, sprites: bool, v: u8) {
        if !self.cgb {
            return;
        }
        let i = if sprites { &mut self.obpi } else { &mut self.bgpi };
        let at = (*i & 63) as usize + if sprites { 64 } else { 0 };
        if *i & 0x80 != 0 {
            *i = 0x80 | (*i + 1) & 63;
        }
        if self.vram_writable() {
            self.pal[at] = v;
        }
    }

    fn color(&self, index: usize) -> u16 {
        u16::from_le_bytes([self.pal[index * 2], self.pal[index * 2 + 1]]) & 0x7FFF
    }

    /// Après la reprise d'une sauvegarde : ce qui n'y figure pas est à retrouver.
    pub fn restored(&mut self) {
        (self.stale, self.next_sprite, self.sprites_end) = (true, 0, 255);
    }

    /// Deux cycles à 4 MHz. Hors du dessin, rien ne change au milieu d'une ligne.
    pub fn tick2(&mut self) {
        if self.mode != 3 && !self.stale && matches!(self.lx, 16..=76 | 80..=452) && self.on() {
            self.lx += 2;
            self.mode_history = self.mode_history << 4 | self.mode as u32 * 5;
            return;
        }
        self.tick();
        self.tick();
    }

    /// Un cycle à 4 MHz.
    fn tick(&mut self) {
        if !self.on() {
            self.off_dots += 1;
            if self.off_dots == DOTS_PER_FRAME {
                self.off_dots = 0;
                self.frame_done = true;
            }
            return;
        }
        self.lx += 1;
        if self.lx == 456 {
            self.lx = 0;
            self.ly = if self.ly == 153 { 0 } else { self.ly + 1 };
        }
        if self.lx == 0 || self.lx == 4 {
            self.start_line();
        }
        let mode = self.mode;
        if self.ly < 144 {
            if self.lx == 80 {
                self.start_drawing();
            }
            if self.mode == 3 {
                self.draw();
            }
        }
        self.mode_history = self.mode_history << 2 | self.mode as u32;
        // Passé le début de la ligne, seul un changement de mode ou de registre compte.
        if self.lx < 17 || self.mode != mode || self.stale {
            self.stale = false;
            self.update_stat();
        }
    }

    fn start_line(&mut self) {
        match self.ly {
            0..144 if self.lx == 0 => {
                if self.ly == 0 {
                    (self.window_line, self.wy_hit) = (0, false);
                }
                self.mode = 2;
            }
            144 if self.lx == 4 => {
                self.mode = 1;
                self.irq |= 1;
                self.frame_done = true;
                self.warming = false;
            }
            _ => {}
        }
    }

    fn start_drawing(&mut self) {
        self.wy_hit |= self.ly >= self.wy && self.lcdc & 0x20 != 0;
        self.sprite_count = 0;
        (self.next_sprite, self.sprites_end) = (0, 0);
        if self.mode == 2 {
            self.scan_sprites();
        }
        self.mode = 3;
        self.px = 0;
        self.scrolls[self.ly as usize] = [self.scx as i32, self.scy as i32];
        self.controls[self.ly as usize] = self.lcdc;
        self.stall = 12 + (self.scx & 7);
        self.window_on = false;
        self.refetch = true;
        self.sprite_tile = 0xFF;
    }

    fn scan_sprites(&mut self) {
        let h = if self.lcdc & 4 != 0 { 16 } else { 8 };
        let max = if self.layers.sprite_limit { 10 } else { 40 };
        let mut n = 0;
        for o in self.oam.chunks_exact(4) {
            let row = (self.ly + 16).wrapping_sub(o[0]);
            if row < h && n < max {
                self.sprites[n] = Sprite { y: o[0], x: o[1], tile: o[2], attr: o[3], ..Default::default() };
                n += 1;
            }
        }
        if self.opri {
            self.sprites[..n].sort_by_key(|s| s.x);
        }
        self.sprite_count = n as u8;
    }

    fn fetch_tile(&self, map_bit: u8, x: u8, y: u8) -> Tile {
        let map = 0x1800 | (self.lcdc as usize & map_bit as usize != 0) as usize * 0x400;
        let at = map + (y as usize >> 3) * 32 + (x as usize >> 3);
        let id = self.vram[at];
        let attr = if self.cgb_mode { self.vram[0x2000 + at] } else { 0 };
        let base = if self.lcdc & 0x10 != 0 { id as usize * 16 } else { (0x1000 + id as i8 as isize * 16) as usize };
        let row = if attr & 0x40 != 0 { 7 - (y & 7) } else { y & 7 } as usize;
        let a = base + row * 2 + (attr as usize >> 3 & 1) * 0x2000;
        let (mut lo, mut hi) = (self.vram[a], self.vram[a + 1]);
        if attr & 0x20 != 0 {
            (lo, hi) = (lo.reverse_bits(), hi.reverse_bits());
        }
        Tile { lo, hi, attr }
    }

    fn fetch_sprite(&mut self, n: usize) {
        let s = self.sprites[n];
        let tall = self.lcdc & 4 != 0;
        let h = if tall { 16 } else { 8 };
        let mut row = (self.ly + 16).wrapping_sub(s.y) & (h - 1);
        if s.attr & 0x40 != 0 {
            row = h - 1 - row;
        }
        let tile = if tall { s.tile & 0xFE } else { s.tile } as usize;
        let bank = if self.cgb_mode { s.attr as usize >> 3 & 1 } else { 0 };
        let a = tile * 16 + row as usize * 2 + bank * 0x2000;
        let (mut lo, mut hi) = (self.vram[a], self.vram[a + 1]);
        if s.attr & 0x20 != 0 {
            (lo, hi) = (lo.reverse_bits(), hi.reverse_bits());
        }
        let s = &mut self.sprites[n];
        (s.lo, s.hi, s.ready) = (lo, hi, true);
        self.sprites_end = self.sprites_end.max(s.x);
    }

    fn draw(&mut self) {
        if self.stall > 0 {
            self.stall -= 1;
            return;
        }
        if self.px as usize == W {
            self.mode = 0;
            self.hblank_edge = true;
            return;
        }
        let px = self.px;
        let window = self.lcdc & 0x20 != 0 && self.wy_hit;
        if !self.window_on && window && (px + 7 == self.wx || px == 0 && self.wx < 7) {
            self.window_on = true;
            self.window_x = 7u8.saturating_sub(self.wx);
            self.window_line = self.window_line.wrapping_add(1);
            self.refetch = true;
            self.stall = 5;
            return;
        }
        if px + 8 >= self.next_sprite && (self.lcdc & 2 != 0 || self.cgb) {
            let mut next = 255;
            for n in 0..self.sprite_count as usize {
                let s = self.sprites[n];
                if s.ready {
                    continue;
                }
                if s.x > px + 8 {
                    next = next.min(s.x);
                    continue;
                }
                self.fetch_sprite(n);
                // Seuls les dix premiers retardent l'affichage, même sans limite de sprites.
                if n < 10 {
                    let pos = s.x.wrapping_add(self.scx);
                    self.stall += 6;
                    if n == 0 {
                        // Mesuré : le premier sprite d'une ligne coûte trois points de moins.
                        self.stall -= 3;
                    }
                    if self.sprite_tile != pos >> 3 {
                        self.stall += if s.x == 0 { 5 } else { 5 - (pos & 7).min(5) };
                        self.sprite_tile = pos >> 3;
                    }
                }
            }
            self.next_sprite = next;
            if self.stall > 0 {
                self.stall -= 1;
                return;
            }
        }
        let c = self.pixel(px);
        if !self.warming {
            self.fb[self.ly as usize * W + px as usize] = c;
        }
        self.px += 1;
    }

    fn pixel(&mut self, px: u8) -> u16 {
        // Sur Game Boy, le bit 0 éteint le fond ; sur Color, il lui retire sa priorité.
        let bg_on = self.cgb_mode || self.lcdc & 1 != 0;
        let in_window = self.window_on && self.lcdc & 0x20 != 0;
        let (x, y, map) = if in_window {
            (self.window_x, self.window_line - 1, 0x40)
        } else {
            (px.wrapping_add(self.scx), self.ly.wrapping_add(self.scy), 8)
        };
        if x & 7 == 0 || self.refetch {
            self.tile = self.fetch_tile(map, x, y);
            self.refetch = false;
        }
        if in_window {
            self.window_x = self.window_x.wrapping_add(1);
        }
        let visible = if in_window { self.layers.window } else { self.layers.bg };
        let bg = if bg_on && visible { self.tile.pixel(x) } else { 0 };

        let shade = if bg_on { self.bgp >> (bg * 2) & 3 } else { 0 };
        let scene = if self.cgb_mode { self.color((self.tile.attr as usize & 7) * 4 + bg as usize) }
            else if self.cgb { self.color(shade as usize) } else { shade as u16 };
        self.scenery[self.ly as usize * W + px as usize] = if in_window || !bg_on { HIDDEN } else { scene };

        let mut sprite = None;
        if px < self.sprites_end && self.lcdc & 2 != 0 && self.layers.sprites {
            for s in &self.sprites[..self.sprite_count as usize] {
                let sx = (px + 8).wrapping_sub(s.x);
                if s.ready && sx < 8 {
                    let c = Tile { lo: s.lo, hi: s.hi, attr: 0 }.pixel(sx);
                    if c != 0 {
                        sprite = Some((c, s.attr));
                        break;
                    }
                }
            }
        }
        if let Some((c, attr)) = sprite {
            let above = bg == 0
                || self.cgb_mode && self.lcdc & 1 == 0
                || attr & 0x80 == 0 && !(self.cgb_mode && self.tile.attr & 0x80 != 0);
            if above {
                if self.cgb_mode {
                    return self.color(32 + (attr as usize & 7) * 4 + c as usize);
                }
                let p = attr as usize >> 4 & 1;
                let shade = self.obp[p] >> (c * 2) & 3;
                // Sur Game Boy, chaque palette de sprites garde sa propre série de teintes.
                return if self.cgb { self.color(32 + p * 4 + shade as usize) } else { (4 + p * 4) as u16 + shade as u16 };
            }
        }
        scene
    }
}
