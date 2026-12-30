//! Nintendo 64, d'après ares et la documentation publique de la console.

mod cpu;
mod duo;
mod fpu;
mod hw;
mod pixel;
mod ram;
mod rdp;
mod rsp;
mod save;

use cpu::Cpu;
use emu_core::{Button, Core, Frame, Input, Kind, Media, Region, SettingDef, Settings, StateIo, System, SystemInfo, cheat::Patch, pace::Pace, persist, trim::Trim};
use hw::Hw;
use rdp::Look;
use save::Save;

static SETTINGS: [SettingDef; 8] = [
    SettingDef { key: "n64.scale", group: "Finesse", label: "Finesse de l'image", help: "Dessine les jeux avec beaucoup plus de points : les bords deviennent nets. « Automatique » choisit la plus belle image qui ne ralentit pas le jeu.",
        kind: Kind::Choice(&[("auto", "Automatique"), ("1", "D'origine"), ("2", "2 fois plus fine"), ("3", "3 fois plus fine"), ("4", "4 fois plus fine")]), restart: false },
    SettingDef { key: "n64.surface", group: "Finesse", label: "Surfaces", help: "Comment les dessins posés sur les objets sont agrandis quand on s'en approche.",
        kind: Kind::Choice(&[("origin", "Comme la vraie console"), ("smooth", "Plus douces"), ("blocky", "En carrés nets")]), restart: false },
    SettingDef { key: "n64.trim", group: "Finesse", label: "Enlever les bandes noires", help: "Beaucoup de jeux laissent du noir autour de l'image, que les vieux téléviseurs cachaient. Ceci le retire et agrandit l'image.", kind: Kind::Bool(true), restart: false },
    SettingDef { key: "n64.power", group: "Console", label: "Puissance de la console", help: "« Plus puissante » réduit les ralentissements qu'avait la vraie console, mais demande plus à votre appareil. « Allégée » l'aide si un jeu n'arrive pas à garder sa vitesse. Si un jeu se comporte mal, revenez à « D'origine ».",
        kind: Kind::Choice(&[("origin", "D'origine"), ("strong", "Plus puissante"), ("light", "Allégée")]), restart: false },
    SettingDef { key: "n64.memory", group: "Console", label: "Mémoire en plus", help: "La console acceptait une extension de mémoire. Quelques jeux en profitent pour une image plus détaillée, parfois plus lente ; Donkey Kong 64, Majora's Mask et Perfect Dark en ont besoin.", kind: Kind::Bool(true), restart: true },
    SettingDef { key: "n64.plug", group: "Console", label: "Au dos de la manette", help: "La vraie manette n'accepte qu'un accessoire à la fois. « Automatique » choisit la carte mémoire si le jeu en a besoin pour sauvegarder, sinon les vibrations.",
        kind: Kind::Choice(&[("auto", "Automatique"), ("shake", "Vibrations"), ("card", "Carte mémoire"), ("none", "Rien")]), restart: false },
    SettingDef { key: "n64.cross", group: "Console", label: "Croix", help: "Presque tous les jeux se jouent au stick. « Automatique » : la croix le remplace tant qu'aucun stick n'a bougé.",
        kind: Kind::Choice(&[("auto", "Automatique"), ("stick", "Remplace le stick"), ("cross", "Croix d'origine")]), restart: false },
    SettingDef { key: "n64.stick", group: "Console", label: "Force du stick", help: "100 % : la course de la vraie manette. Baissez si le personnage part trop vite.", kind: Kind::Int { default: 100, min: 60, max: 120 }, restart: false },
];

static INFO: SystemInfo = SystemInfo {
    id: "n64",
    name: "Nintendo 64",
    extensions: &["z64", "n64", "v64"],
    fps: 60_000.0 / 1001.0,
    audio_rate: 44_100.0,
    buttons: &[
        Button::Up, Button::Down, Button::Left, Button::Right, Button::A, Button::B, Button::L, Button::R, Button::Start,
        Button::L2, Button::X, Button::Y, Button::R2, Button::R3,
    ],
    settings: &SETTINGS,
    firmware: &[],
};

pub static SYSTEMS: [System; 1] = [System { info: &INFO, load: |m, s| Ok(Box::new(N64::new(m, s)?)) }];

/// Remet les octets dans l'ordre de la console : les copies de cartouches en connaissent trois.
fn straighten(rom: &mut [u8]) -> Result<(), String> {
    match rom.get(..4) {
        Some([0x80, 0x37, ..]) => {}
        Some([0x37, 0x80, ..]) => rom.chunks_exact_mut(2).for_each(|b| b.swap(0, 1)),
        Some([_, _, 0x37, 0x80]) => rom.chunks_exact_mut(4).for_each(|b| b.reverse()),
        _ => return Err("ce n'est pas un jeu de Nintendo 64".into()),
    }
    if rom.len() < 0x1000 { return Err("ce jeu est incomplet".into()) }
    Ok(())
}

fn turn(v: u32, by: u32) -> u32 { v.rotate_left(by & 31) }

/// Somme de contrôle du programme de démarrage : elle dit quelle puce la cartouche attend.
fn boot_sum(seed: u32, b: &[u8]) -> u64 {
    let mix = |a: u32, b: u32, c: u32| {
        let p = a as u64 * if b == 0 { c } else { b } as u64;
        let d = ((p >> 32) as u32).wrapping_sub(p as u32);
        if d == 0 { a } else { d }
    };
    let word = |i: usize| u32::from_be_bytes(b[i * 4..i * 4 + 4].try_into().unwrap());
    let right = |v: u32, by: u32| v.rotate_right(by & 31);
    let first = word(0);
    let mut s = [(0x6C07_8965u32.wrapping_mul(seed)).wrapping_add(1) ^ first; 16];
    let (mut data, mut next) = (first, first);
    let mut n = 0u32;
    loop {
        n += 1;
        let last = data;
        data = next;
        s[0] = s[0].wrapping_add(mix(1007u32.wrapping_sub(n), data, n));
        s[1] = mix(s[1], data, n);
        s[2] ^= data;
        s[3] = s[3].wrapping_add(mix(data.wrapping_add(5), 0x6C07_8965, n));
        s[9] = if last < data { mix(s[9], data, n) } else { s[9].wrapping_add(data) };
        s[4] = s[4].wrapping_add(right(data, last));
        s[7] = mix(s[7], turn(data, last), n);
        s[6] = if data < s[6] { s[3].wrapping_add(s[6]) ^ data.wrapping_add(n) } else { s[4].wrapping_add(data) ^ s[6] };
        s[5] = s[5].wrapping_add(turn(data, last >> 27));
        s[8] = mix(s[8], right(data, last >> 27), n);
        if n == 1008 { break }
        next = word(n as usize);
        s[15] = mix(mix(s[15], turn(data, last >> 27), n), turn(next, data >> 27), n);
        s[14] = mix(mix(s[14], right(data, last), n), right(next, data), n);
        s[13] = s[13].wrapping_add(right(data, data)).wrapping_add(right(next, next));
        s[10] = mix(s[10].wrapping_add(data), next, n);
        s[11] = mix(s[11] ^ data, next, n);
        s[12] = s[12].wrapping_add(s[8] ^ data);
    }
    let mut o = [s[0]; 4];
    for (n, d) in s.into_iter().enumerate() {
        let n = n as u32;
        o[0] = o[0].wrapping_add(right(d, d));
        o[1] = if d < o[0] { o[1].wrapping_add(d) } else { mix(o[1], d, n) };
        o[2] = if d >> 1 & 1 == d & 1 { o[2].wrapping_add(d) } else { mix(o[2], d, n) };
        o[3] = if d & 1 == 1 { o[3] ^ d } else { mix(o[3], d, n) };
    }
    ((mix(o[0], o[1], 16) as u64) << 32 | (o[3] ^ o[2]) as u64) & 0xFFFF_FFFF_FFFF
}

/// La graine que la puce de la cartouche donne au démarrage.
fn seed(rom: &[u8]) -> u32 {
    let b = &rom[0x40..0x1000];
    for (seed, sums) in [(0x3F, &[0x45CC_73EE_317A, 0x4416_0EC5_D9AF, 0xA536_C0F1_D859][..]), (0x78, &[0x586F_D470_9867]), (0x91, &[0x8618_A45B_C2D3]), (0x85, &[0x2BBA_D4E6_EB74]), (0xAC, &[0x93E9_83A8_F152])] {
        if sums.contains(&boot_sum(seed, b)) { return seed }
    }
    0x3F
}

pub struct N64 {
    cpu: Cpu,
    hw: Hw,
    pal: bool,
    traits: &'static str,
    range: f32,
    /// La finesse se règle toute seule.
    pace: Option<Pace>,
    trim: Trim,
    more: bool,
    /// La croix joue le rôle du stick : toujours, jamais, ou tant qu'il n'a pas bougé.
    cross: Option<bool>,
    moved: bool,
    codes: Vec<Patch>,
    /// Points de son dus, en fractions.
    owed: f64,
}
persist!(N64 { cpu, hw, owed });

impl N64 {
    fn new(m: Media, s: &Settings) -> Result<Self, String> {
        let mut rom = m.rom;
        straighten(&mut rom)?;
        // Quelques essais jamais vendus n'ont pas de région : le nom du fichier la dit.
        let pal = match rom[0x3E] { 0 => m.name.contains("(Europe"), r => b"DFHILPSUWXYZ".contains(&r) };
        let traits = save::traits(&rom[0x3B..0x40]);
        let (cpu, hw) = Self::start(rom, Save::new(traits), pal, s.bool("n64.memory"), Look { scale: 1, smooth: false, blocky: false });
        let mut c = Self { cpu, hw, pal, traits, range: 1.0, pace: None, trim: Trim::default(), more: s.bool("n64.memory"), cross: None, moved: false, codes: vec![], owed: 0.0 };
        c.configure(s);
        Ok(c)
    }

    /// Fait ce que la console fait avant de donner la main à la cartouche.
    fn start(rom: Vec<u8>, save: Save, pal: bool, more: bool, look: Look) -> (Cpu, Hw) {
        let seed = seed(&rom);
        let mut hw = Hw::new(rom, save, pal, look);
        // La taille de la mémoire, que le démarrage aurait mesurée.
        hw.top = if more { 0x80_0000 } else { 0x40_0000 };
        for a in [0x318, 0x3F0] { hw.ram.w32(a, hw.top) }
        let rsp = &mut hw.duo.get().rsp;
        rsp.dmem.copy_from_slice(&hw.rom[..0x1000]);
        // Une des puces vérifie ce reste du programme de démarrage.
        for (i, w) in [0x3C0D_BFC0u32, 0x8DA8_07FC, 0x25AD_07C0, 0x3108_0080, 0x5500_FFFC, 0x3C0D_BFC0, 0x8DA8_0024, 0x3C0B_B000].into_iter().enumerate() {
            rsp.teach(i, w);
        }
        (Cpu::new(seed, pal), hw)
    }

    fn hold(&mut self, input: &Input) {
        self.moved |= input.stick.iter().any(|v| v.abs() > 0.4);
        let swap = self.cross.unwrap_or(!self.moved);
        for i in 0..4 {
            // Toujours une manette ; les autres apparaissent dès qu'on touche un bouton.
            let p = input.pads[i];
            if i > 0 && self.hw.pif.pads[i].is_none() && p.0 == 0 { continue }
            let on = |b: Button| p.pressed(b);
            let (c, mut st) = if i == 0 { (input.stick2, input.stick) } else { ([0.0; 2], [0.0; 2]) };
            // Les autres joueurs n'ont pas de stick à eux : leur croix en tient lieu.
            let swap = if i == 0 { swap } else { self.cross != Some(false) };
            if swap {
                let axis = |a: Button, b: Button| on(b) as i32 as f32 - on(a) as i32 as f32;
                st = [(st[0] + axis(Button::Left, Button::Right)).clamp(-1.0, 1.0), (st[1] + axis(Button::Up, Button::Down)).clamp(-1.0, 1.0)];
            }
            let arrow = |b: Button| !swap && on(b);
            let bits = [
                (31, on(Button::A)), (30, on(Button::B)), (29, on(Button::L2)), (28, on(Button::Start)),
                (27, arrow(Button::Up)), (26, arrow(Button::Down)), (25, arrow(Button::Left)), (24, arrow(Button::Right)), (21, on(Button::L)), (20, on(Button::R)),
                (19, c[1] < -0.5 || on(Button::R3)), (18, c[1] > 0.5 || on(Button::X)), (17, c[0] < -0.5 || on(Button::Y)), (16, c[0] > 0.5 || on(Button::R2)),
            ];
            let keys = bits.iter().fold(0u32, |k, (n, b)| k | (*b as u32) << n);
            // Le stick d'origine s'arrête sur un octogone : 85 dans les axes, 69 en diagonale.
            let (x, y) = (st[0] * self.range, -st[1] * self.range);
            let far = x.abs().max(y.abs()) + 0.232 * x.abs().min(y.abs());
            let k = if far > 1.0 { 85.0 / far } else { 85.0 };
            let axis = |v: f32| if v.abs() < 0.08 { 0 } else { (v * k) as i32 as i8 as u8 as u32 };
            self.hw.pif.pads[i] = Some(keys | axis(x) << 8 | axis(y));
        }
    }

    fn picture(&mut self, out: &mut Frame) {
        let vi = self.hw.vi;
        let bytes = match vi[0] & 3 { 2 => 2, 3 => 4, _ => 0 };
        let pitch = vi[2] & 0xFFF;
        let (h0, h1) = (vi[9] >> 16 & 0x3FF, vi[9] & 0x3FF);
        let (v0, v1) = (vi[10] >> 16 & 0x3FF, vi[10] & 0x3FF);
        let w = (h1.saturating_sub(h0) * (vi[12] & 0xFFF) + 512) >> 10;
        let mut h = (v1.saturating_sub(v0) / 2 * (vi[13] & 0xFFF) + 512) >> 10;
        if bytes == 0 || pitch == 0 || w < 8 || h < 8 {
            (out.width, out.height, out.pixel_aspect) = (320, 240, 1.0);
            out.pixels.clear();
            out.pixels.resize(320 * 240, [0, 0, 0, 255]);
            return;
        }
        let mut addr = (vi[1] & 0xFF_FFFF).wrapping_add((vi[13] >> 16 & 0xFFF) / 1024 * pitch * bytes);
        let mut w = w.min(pitch).min(640);
        // La console masque les huit premiers points de chaque ligne et les sept derniers : certains jeux y laissent des saletés.
        let first = if self.pal { 128 } else { 108 };
        let hidden = |n: u32, yes: bool| if yes && w > 200 { (n * (vi[12] & 0xFFF)).div_ceil(1024) } else { 0 };
        let (left, right) = (hidden(8, h0 >= first), hidden(7, h1 <= first + 640));
        let wide = (h1 - h0) * w.saturating_sub(left + right) / w;
        // Entrelacé : une image sur deux commence une ligne plus bas ; on montre toujours la même.
        if vi[0] & 0x40 != 0 && h <= 300 && w > 320 && pitch >= w * 2 { h *= 2; if addr % (pitch * bytes) >= pitch * bytes / 2 { addr -= pitch * bytes / 2 } h = h.min(480 + 96 * self.pal as u32); w = w.min(pitch / 2);
            let s = self.hw.duo.get().rdp.show(addr + left * bytes, pitch / 2, bytes, w - left - right, h, &mut out.pixels);
            return self.sized(out, w - left - right, h, s, wide, v1 - v0);
        }
        let s = self.hw.duo.get().rdp.show(addr + left * bytes, pitch, bytes, w - left - right, h, &mut out.pixels);
        self.sized(out, w - left - right, h, s, wide, v1 - v0);
    }
    fn sized(&mut self, out: &mut Frame, w: u32, h: u32, s: u32, wide: u32, tall: u32) {
        (out.width, out.height) = ((w * s) as usize, (h * s) as usize);
        // L'écran entier fait 640 x 474 demi-lignes en 4/3 ; les jeux n'en remplissent parfois qu'une partie.
        let full = if self.pal { 576.0 } else { 480.0 };
        out.pixel_aspect = (wide as f64 / 640.0 * 4.0 / 3.0) / (tall as f64 / full) * h as f64 / w as f64;
        self.trim.apply(out, s as usize);
    }
}

impl Core for N64 {
    fn info(&self) -> &'static SystemInfo { &INFO }
    fn fps(&self) -> f64 { if self.pal { 50.0 } else { INFO.fps } }

    fn run_frame(&mut self, input: &Input, out: &mut Frame) {
        let since = std::time::Instant::now();
        self.hold(input);
        let from = self.hw.now;
        self.hw.frame = false;
        while !self.hw.frame {
            self.cpu.run(&mut self.hw);
            if self.hw.tick() { self.cpu.c[cpu::CAUSE] |= 0x8000; self.hw.check = true }
            if std::mem::take(&mut self.hw.check) { self.cpu.check(&self.hw) }
        }
        for p in &self.codes {
            let a = p.addr & 0x7F_FFFF;
            if p.compare.is_some_and(|c| c != self.hw.ram.r8(a) as u16) { continue }
            if p.wide { self.hw.ram.w16(a, p.value) } else { self.hw.ram.w8(a, p.value as u8) }
        }
        self.picture(out);
        out.audio.clear();
        self.owed += (self.hw.now - from) as f64 * 44_100.0 / hw::CLOCK as f64;
        let n = self.owed as usize;
        self.owed -= n as f64;
        self.hw.listen(n, &mut out.audio);
        let room = std::time::Duration::from_secs_f64(1.0 / self.fps());
        if let Some(p) = &mut self.pace && p.told(since.elapsed(), room) {
            let rdp = &mut self.hw.duo.get().rdp;
            rdp.restyle(Look { scale: p.level, ..rdp.look() });
        }
    }

    fn reset(&mut self) {
        let old = &mut self.hw;
        let look = old.duo.get().rdp.look();
        let (mut cpu, mut hw) = Self::start(std::mem::take(&mut old.rom), std::mem::take(&mut old.save), self.pal, self.more, look);
        cpu.pace = self.cpu.pace;
        hw.pif.plug = old.pif.plug;
        (self.cpu, self.hw) = (cpu, hw);
    }

    fn configure(&mut self, s: &Settings) {
        let scale = match s.text("n64.scale").parse() {
            Ok(n) => { self.pace = None; 4.min(n).max(1) }
            _ => self.pace.get_or_insert_with(|| Pace::new(2, 4)).level,
        };
        self.trim.on = s.bool("n64.trim");
        self.cpu.pace = match s.text("n64.power") { "strong" => 1, "light" => 3, _ => cpu::PACE };
        let kind = s.text("n64.surface");
        self.hw.duo.get().rdp.restyle(Look { scale, smooth: kind == "smooth", blocky: kind == "blocky" });
        self.range = s.int("n64.stick") as f32 / 100.0;
        self.cross = match s.text("n64.cross") { "stick" => Some(true), "cross" => Some(false), _ => None };
        // Un jeu qui garde ses parties dans la cartouche n'a pas besoin de la carte.
        let plug = match s.text("n64.plug") { "shake" => 2, "card" => 1, "none" => 0, _ => if self.traits.contains('c') && (self.traits.starts_with('-') || !self.traits.contains('r')) { 1 } else { 2 } };
        self.hw.pif.plug = [plug; 4];
    }

    fn save_ram(&self) -> Option<Vec<u8>> { Some(self.hw.save.pack()) }
    fn load_save_ram(&mut self, d: &[u8]) { self.hw.save.unpack(d) }
    fn take_save_dirty(&mut self) -> bool { std::mem::take(&mut self.hw.save.dirty) }
    fn sticks(&self) -> bool { true }
    fn take_shake(&mut self) -> bool { std::mem::take(&mut self.hw.pif.shook) | self.hw.pif.shaking[0] }
    fn set_cheats(&mut self, list: &[Patch]) { self.codes = list.to_vec() }

    fn memory(&self, r: Region) -> &[u8] {
        match r { Region::Ram => self.hw.ram.0.bytes(), Region::Rom => &self.hw.rom, _ => &[] }
    }

    fn save_state(&mut self) -> Vec<u8> { StateIo::save(b"MRN64002", self) }
    fn load_state(&mut self, d: &[u8]) -> Result<(), String> {
        StateIo::load(b"MRN64002", d, self)?;
        self.cpu.flush();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Une cartouche minuscule : elle compte sans fin dans la mémoire.
    fn cartridge() -> Vec<u8> {
        let mut rom = vec![0u8; 0x2000];
        rom[..4].copy_from_slice(&[0x80, 0x37, 0x12, 0x40]);
        rom[0x3B..0x3F].copy_from_slice(b"NXXE");
        // lui t0,0xA010 ; addiu t1,t1,1 ; sw t1,0(t0) ; b -3 ; nop
        for (i, w) in [0x3C08_A010u32, 0x2529_0001, 0xAD09_0000, 0x1000_FFFD, 0].into_iter().enumerate() {
            rom[0x40 + i * 4..][..4].copy_from_slice(&w.to_be_bytes());
        }
        rom
    }
    fn console(rom: Vec<u8>, name: &str) -> N64 {
        N64::new(Media { rom, name: name.into(), ..Default::default() }, &Settings::default()).unwrap()
    }

    #[test]
    fn three_copies_of_one_cartridge_agree() {
        let good = cartridge();
        let (mut pairs, mut words) = (good.clone(), good.clone());
        pairs.chunks_exact_mut(2).for_each(|b| b.reverse());
        words.chunks_exact_mut(4).for_each(|b| b.reverse());
        for mut r in [good.clone(), pairs, words] { straighten(&mut r).unwrap(); assert!(r == good) }
        assert!(straighten(&mut vec![0; 0x2000]).is_err());
    }

    #[test]
    fn the_country_comes_from_the_cartridge_or_its_name() {
        let with = |c: u8, name: &str| { let mut r = cartridge(); r[0x3E] = c; console(r, name).pal };
        assert_eq!([with(b'E', "a"), with(b'P', "a"), with(b'J', "a"), with(0, "a (Europe)"), with(0, "a (USA)")], [false, true, false, true, false]);
    }

    #[test]
    fn a_saved_game_goes_on_the_same() {
        let mut c = console(cartridge(), "a");
        let (i, mut f) = (Input::default(), Frame::default());
        for _ in 0..3 { c.run_frame(&i, &mut f) }
        let counted = c.hw.ram.r32(0x10_0000);
        assert!(counted > 10_000, "{counted}");
        let saved = c.save_state();
        for _ in 0..3 { c.run_frame(&i, &mut f) }
        let after = c.hw.ram.r32(0x10_0000);
        c.load_state(&saved).unwrap();
        assert_eq!(c.hw.ram.r32(0x10_0000), counted);
        for _ in 0..3 { c.run_frame(&i, &mut f) }
        assert_eq!(c.hw.ram.r32(0x10_0000), after);
    }
}
