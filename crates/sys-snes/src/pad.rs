//! Prises des manettes et accessoires.

use emu_core::persist;

#[derive(Clone, Copy, PartialEq, Default)]
pub enum Device { #[default] Pad, Mouse, Scope, Multitap, None }

#[derive(Default)]
pub struct Port {
    pub device: Device,
    /// Boutons de la manette, et des trois suivantes sur un adaptateur : B en bit 15.
    pub pads: [u16; 4],
    /// Déplacement de la souris depuis la dernière lecture, puis ses boutons.
    pub motion: [i32; 2],
    pub buttons: [bool; 2],
    /// Pistolet : gâchette, curseur, pause, et hors de l'écran.
    pub scope: [bool; 4],
    pub turbo: bool,
    shift: [u32; 4],
    latched: bool,
    speed: u8,
    fired: bool,
    paused: bool,
}
persist!(Port { shift, latched, speed, fired, paused });

impl Port {
    pub fn latch(&mut self, on: bool) {
        if self.latched == on {
            return;
        }
        self.latched = on;
        match self.device {
            Device::Mouse => {
                let scale = [2, 3, 4][self.speed as usize % 3];
                let axis = |d: i32| ((d < 0) as u32) << 7 | (d.abs() * scale / 2).min(127) as u32;
                let v = (self.buttons[1] as u32) << 23 | (self.buttons[0] as u32) << 22 | (self.speed as u32) << 20 | 1 << 16
                    | axis(self.motion[1]) << 8 | axis(self.motion[0]);
                self.shift[0] = v;
                if !on {
                    self.motion = [0; 2];
                }
            }
            Device::Scope => {
                let [trigger, cursor, pause, out] = self.scope;
                let fire = trigger && (self.turbo || !self.fired) && !out;
                let stop = pause && !self.paused;
                if !on {
                    (self.fired, self.paused) = (trigger, pause);
                }
                let v = (fire as u32) << 7 | (cursor as u32) << 6 | (self.turbo as u32) << 5 | (stop as u32) << 4 | (out as u32) << 1;
                self.shift[0] = v << 24 | 0xFF_FFFF;
            }
            _ => self.shift = self.pads.map(|p| (p as u32) << 16 | 0xFFFF),
        }
    }
    fn bit(&mut self, i: usize) -> u8 {
        if self.latched && self.device != Device::Mouse && self.device != Device::Scope {
            return (self.pads[i] >> 15) as u8;
        }
        let v = self.shift[i] >> 31;
        self.shift[i] = self.shift[i] << 1 | 1;
        v as u8
    }
    /// Deux fils par prise ; `select` est la patte qui choisit la moitié de l'adaptateur.
    pub fn data(&mut self, select: bool) -> u8 {
        match self.device {
            Device::None => 0,
            Device::Mouse if self.latched => {
                self.speed = (self.speed + 1) % 3;
                0
            }
            Device::Multitap if self.latched => 2,
            Device::Multitap => {
                let i = if select { 0 } else { 2 };
                self.bit(i) | self.bit(i + 1) << 1
            }
            _ => self.bit(0),
        }
    }
}
