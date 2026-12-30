//! Clavier et manettes, ramenés à des noms (`key:KeyX`, `pad:South`) que les
//! réglages associent aux boutons des consoles.

use crate::options::button_name;
use emu_core::{Button, Input, Settings};
#[cfg(not(target_os = "android"))]
use gilrs::{Axis, EventType, Gilrs};
use std::collections::{HashMap, HashSet};
use winit::keyboard::KeyCode;

const STICK: f32 = 0.5;
const TURBO: [Button; 4] = [Button::A, Button::B, Button::X, Button::Y];

/// Une commande peut être une combinaison : `pad:Select+pad:Start`.
fn all_held(set: &HashSet<String>, combo: &str) -> bool {
    !combo.is_empty() && combo.split('+').all(|n| set.contains(n))
}

pub struct Inputs {
    #[cfg(not(target_os = "android"))]
    gilrs: Option<Gilrs>,
    /// Vibration en cours : la lâcher l'arrête.
    #[cfg(not(target_os = "android"))]
    buzz: Option<gilrs::ff::Effect>,
    /// Fin prévue de la vibration en cours.
    buzz_end: Option<std::time::Instant>,
    keys: HashSet<String>,
    /// Manette -> boutons enfoncés. L'ordre de branchement donne le joueur.
    pads: HashMap<usize, HashSet<String>>,
    order: Vec<usize>,
    /// Appuis depuis la dernière image, pour les raccourcis et la capture.
    pressed: Vec<String>,
    stick: HashMap<usize, [f32; 2]>,
    /// Le stick droit.
    stick2: HashMap<usize, [f32; 2]>,
    /// Dernières valeurs d'une manette Android : sa croix peut arriver par deux voies.
    axes: HashMap<usize, [f32; 8]>,
    /// Appuis qu'aucune image n'a encore vus, et ceux déjà relâchés entre-temps :
    /// plus courts qu'une image, ils seraient perdus. Clavier : `None`.
    unseen: HashSet<(Option<usize>, String)>,
    late: Vec<(Option<usize>, String)>,
}

impl Inputs {
    pub fn new() -> Self {
        #[cfg(not(target_os = "android"))]
        {
            // Sans pilote de manette, le clavier suffit.
            let gilrs = Gilrs::new().ok();
            let order = gilrs.iter().flat_map(|g| g.gamepads().map(|(id, _)| id.into())).collect();
            Self { gilrs, order, ..Self::empty() }
        }
        #[cfg(target_os = "android")]
        Self::empty()
    }

    fn empty() -> Self {
        Self {
            #[cfg(not(target_os = "android"))]
            gilrs: None,
            #[cfg(not(target_os = "android"))]
            buzz: None,
            buzz_end: None,
            keys: HashSet::new(), pads: HashMap::new(), order: vec![], pressed: vec![], stick: HashMap::new(), stick2: HashMap::new(), axes: HashMap::new(),
            unseen: HashSet::new(), late: vec![],
        }
    }

    /// Fait vibrer la première manette, ou la console portable. `force` : de 0 à 1.
    pub fn rumble(&mut self, ms: u32, force: f32) {
        use std::time::{Duration, Instant};
        let end = Instant::now() + Duration::from_millis(ms as u64);
        // Un moteur qui tourne longtemps : on prolonge de temps en temps, pas à chaque image.
        if self.buzz_end.is_some_and(|e| end < e + Duration::from_millis(ms as u64 / 2)) {
            return;
        }
        self.buzz_end = Some(end);
        #[cfg(target_os = "android")]
        crate::android::ask("buzz", &format!("{ms} {}", (force * 255.0) as u32));
        #[cfg(not(target_os = "android"))]
        {
            use gilrs::ff::{BaseEffect, BaseEffectType, EffectBuilder, Repeat, Replay, Ticks};
            let Some(g) = &mut self.gilrs else { return };
            let Some(id) = self.order.iter().find_map(|p| g.gamepads().find(|(id, pad)| usize::from(*id) == *p && pad.is_ff_supported()).map(|x| x.0)) else { return };
            let time = Ticks::from_ms(ms);
            let part = |kind| BaseEffect { kind, scheduling: Replay { play_for: time, ..Default::default() }, envelope: Default::default() };
            let magnitude = (force * 65535.0) as u16;
            let e = EffectBuilder::new()
                .add_effect(part(BaseEffectType::Strong { magnitude }))
                .add_effect(part(BaseEffectType::Weak { magnitude }))
                .repeat(Repeat::For(time)).gamepads(&[id]).finish(g);
            // Une manette qui refuse de vibrer ne gêne pas le jeu.
            self.buzz = e.ok().filter(|e| e.play().is_ok());
        }
    }

    pub fn key(&mut self, code: KeyCode, down: bool) {
        let name = format!("key:{code:?}");
        self.change(None, name, down);
    }

    /// Fenêtre inactive : les relâchements ne nous parviendront pas.
    pub fn release_all(&mut self) {
        self.keys.clear();
        self.pads.clear();
        self.stick.clear();
        self.stick2.clear();
        self.axes.clear();
        self.unseen.clear();
        self.late.clear();
    }

    /// `name` sans son préfixe : `South`, `DPadUp`...
    pub fn button(&mut self, pad: usize, name: &str, down: bool) {
        if !self.order.contains(&pad) {
            self.order.push(pad);
        }
        self.change(Some(pad), format!("pad:{name}"), down);
    }

    fn change(&mut self, from: Option<usize>, name: String, down: bool) {
        let held = match from {
            Some(pad) => self.pads.entry(pad).or_default(),
            None => &mut self.keys,
        };
        let id = (from, name);
        if !down {
            if self.unseen.contains(&id) {
                self.late.push(id);
            } else {
                held.remove(&id.1);
            }
        } else {
            self.late.retain(|l| *l != id);
            if held.insert(id.1.clone()) {
                self.pressed.push(id.1.clone());
                self.unseen.insert(id);
            }
        }
    }

    /// Une image du jeu (ou du menu) a vu les commandes : les appuis brefs peuvent finir.
    pub fn seen(&mut self) {
        self.unseen.clear();
        for (from, name) in std::mem::take(&mut self.late) {
            self.change(from, name, false);
        }
    }

    /// Stick `L` ou `R` ; `y` va vers le bas.
    fn stick(&mut self, pad: usize, right: bool, [x, y]: [f32; 2]) {
        let p = if right { "RStick" } else { "Stick" };
        for (side, on) in [("Left", x < -STICK), ("Right", x > STICK), ("Up", y < -STICK), ("Down", y > STICK)] {
            self.button(pad, &format!("{p}{side}"), on);
        }
        if right { &mut self.stick2 } else { &mut self.stick }.insert(pad, [x, y]);
    }

    pub fn unplug(&mut self, pad: usize) {
        self.pads.remove(&pad);
        self.stick.remove(&pad);
        self.stick2.remove(&pad);
        self.axes.remove(&pad);
        self.order.retain(|o| *o != pad);
    }

    /// Manettes branchées en ce moment : les autres rendent leur place de joueur.
    #[cfg(any(target_os = "android", test))]
    pub fn present(&mut self, here: &[usize]) {
        for pad in self.order.clone() {
            if !here.contains(&pad) {
                self.unplug(pad);
            }
        }
    }

    /// Manette Android : stick gauche, stick droit, croix, gâchettes.
    #[cfg(any(target_os = "android", test))]
    pub fn axes(&mut self, pad: usize, v: [f32; 8]) {
        let old = self.axes.insert(pad, v).unwrap_or_default();
        self.stick(pad, false, [v[0], v[1]]);
        self.stick(pad, true, [v[2], v[3]]);
        // Seulement ce qui bouge : la même croix peut aussi envoyer des touches.
        let mut edge = |name: &str, was: bool, on: bool| {
            if was != on {
                self.button(pad, name, on);
            }
        };
        for (name, i, sign) in [("DPadLeft", 4, -1.0), ("DPadRight", 4, 1.0), ("DPadUp", 5, -1.0), ("DPadDown", 5, 1.0), ("LeftTrigger2", 6, 1.0), ("RightTrigger2", 7, 1.0)] {
            edge(name, old[i] * sign > STICK, v[i] * sign > STICK);
        }
    }

    #[cfg(target_os = "android")]
    pub fn poll(&mut self) {}

    #[cfg(not(target_os = "android"))]
    pub fn poll(&mut self) {
        while let Some(e) = self.gilrs.as_mut().and_then(|g| g.next_event()) {
            let id: usize = e.id.into();
            match e.event {
                EventType::ButtonPressed(b, _) => self.button(id, &format!("{b:?}"), true),
                EventType::ButtonReleased(b, _) => self.button(id, &format!("{b:?}"), false),
                EventType::AxisChanged(a, v, _) => {
                    let axes = self.axes.entry(id).or_default();
                    // gilrs compte vers le haut, nous vers le bas.
                    match a {
                        Axis::LeftStickX => axes[0] = v,
                        Axis::LeftStickY => axes[1] = -v,
                        Axis::RightStickX => axes[2] = v,
                        Axis::RightStickY => axes[3] = -v,
                        _ => continue,
                    }
                    let a = *axes;
                    self.stick(id, false, [a[0], a[1]]);
                    self.stick(id, true, [a[2], a[3]]);
                }
                EventType::Disconnected => self.unplug(id),
                _ => {}
            }
        }
    }

    pub fn take_pressed(&mut self) -> Vec<String> {
        std::mem::take(&mut self.pressed)
    }

    pub fn held(&self, name: &str) -> bool {
        all_held(&self.keys, name) || self.pads.values().any(|p| all_held(p, name))
    }

    /// Vrai si `p`, qui vient d'être enfoncé, complète cette commande.
    pub fn completes(&self, p: &str, combo: &str) -> bool {
        combo == p || combo.contains('+') && combo.split('+').any(|n| n == p) && self.held(combo)
    }

    /// Tout ce qui est enfoncé sur le même appareil que `p`, pour enregistrer une combinaison.
    pub fn combination(&self, p: &str) -> String {
        let set = std::iter::once(&self.keys).chain(self.pads.values()).find(|s| s.contains(p));
        let mut v: Vec<_> = set.into_iter().flatten().map(String::as_str).collect();
        v.sort();
        v.join("+")
    }

    /// `frame` : numéro de l'image émulée. Le turbo la suit, il reste donc régulier
    /// et n'est pas dépassé par l'avance rapide.
    /// `sticks` : le jeu lit lui-même le stick, qui ne remplace donc plus la croix.
    pub fn state(&self, s: &Settings, frame: u32, sticks: bool) -> Input {
        let mut input = Input::default();
        let period = (60.0 / s.int("input.turbo_rate").max(1) as f64).round().max(2.0) as u32;
        let turbo = frame % period < period.div_ceil(2);
        let use_stick = !sticks && s.bool("input.stick_dpad");
        for b in Button::ALL {
            let n = button_name(b);
            let get = |device: &str| s.text(&format!("{device}.{n}"));
            // Le stick gauche peut doubler la croix.
            let stick = match b {
                Button::Up => "pad:StickUp",
                Button::Down => "pad:StickDown",
                Button::Left => "pad:StickLeft",
                Button::Right => "pad:StickRight",
                _ => "",
            };
            let rapid = turbo && TURBO.contains(&b);
            for (player, id) in self.order.iter().take(4).enumerate() {
                let Some(p) = self.pads.get(id) else { continue };
                let down = all_held(p, get("pad")) || use_stick && all_held(p, stick)
                    || rapid && all_held(p, s.text(&format!("pad.turbo_{n}")));
                input.pads[player].set(b, down);
            }
            if all_held(&self.keys, get("key")) || rapid && all_held(&self.keys, s.text(&format!("key.turbo_{n}"))) {
                input.pads[0].set(b, true);
            }
            if all_held(&self.keys, get("key2")) {
                input.pads[1].set(b, true);
            }
        }
        let dead = s.int("input.deadzone") as f32 / 100.0;
        for (from, to) in [(&self.stick, &mut input.stick), (&self.stick2, &mut input.stick2)] {
            let Some(v) = self.order.first().and_then(|id| from.get(id)) else { continue };
            let len = v[0].hypot(v[1]);
            if len > dead {
                // Le mouvement repart de zéro au bord de la zone morte.
                let k = (len.min(1.0) - dead) / (1.0 - dead) / len;
                *to = v.map(|a| a * k);
            }
        }
        input
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use emu_core::Value;

    fn settings(list: &[(&str, &str)]) -> Settings {
        let mut s = Settings(crate::options::OPTIONS.iter().map(|d| (d.key.to_string(), d.default())).collect());
        for (k, v) in list {
            s.0.insert(k.to_string(), v.parse().map(Value::Int).unwrap_or(Value::Text(v.to_string())));
        }
        s
    }
    fn inputs() -> Inputs {
        Inputs::empty()
    }

    #[test]
    fn turbo_presses_evenly() {
        let s = settings(&[("key.turbo_a", "key:KeyV"), ("input.turbo_rate", "30")]);
        let mut i = inputs();
        i.key(KeyCode::KeyV, true);
        let a: Vec<bool> = (0..6).map(|n| i.state(&s, n, false).pads[0].pressed(Button::A)).collect();
        assert_eq!(a, [true, false, true, false, true, false]);
        let s = settings(&[("key.turbo_a", "key:KeyV"), ("input.turbo_rate", "12")]);
        let count = (0..60).filter(|n| {
            let on = |n| i.state(&s, n, false).pads[0].pressed(Button::A);
            on(*n) && (*n == 0 || !on(n - 1))
        }).count();
        assert_eq!(count, 12);
        i.seen();
        i.key(KeyCode::KeyV, false);
        assert!((0..60).all(|n| !i.state(&s, n, false).pads[0].pressed(Button::A)));
    }

    #[test]
    fn combinations_need_every_button() {
        let s = settings(&[("hot.quit_pad", "pad:Select+pad:Start")]);
        let combo = s.text("hot.quit_pad");
        let mut i = inputs();
        let press = |i: &mut Inputs, id: usize, n: &str| {
            i.pads.entry(id).or_default().insert(n.into());
        };
        press(&mut i, 0, "pad:Start");
        assert!(!i.held(combo) && !i.completes("pad:Start", combo));
        // L'autre joueur ne peut pas compléter la combinaison.
        press(&mut i, 1, "pad:Select");
        assert!(!i.held(combo));
        press(&mut i, 0, "pad:Select");
        assert!(i.completes("pad:Select", combo) && !i.completes("pad:South", combo));
        assert_eq!(i.combination("pad:South"), "");
        assert_eq!(i.combination("pad:Start"), "pad:Select+pad:Start");
    }

    #[test]
    fn players_stay_apart() {
        let s = settings(&[("key2.a", "key:KeyJ"), ("key2.start", "key:KeyK")]);
        let mut i = inputs();
        i.key(KeyCode::KeyJ, true);
        i.order = vec![5, 3];
        i.pads.insert(3, HashSet::from(["pad:DPadUp".to_string()]));
        i.pads.insert(5, HashSet::from(["pad:StickLeft".to_string()]));
        let p = i.state(&s, 0, false).pads;
        assert!(p[1].pressed(Button::A) && !p[0].pressed(Button::A));
        assert!(p[1].pressed(Button::Up) && p[0].pressed(Button::Left) && !p[0].pressed(Button::Up));
        // Un jeu qui lit le stick ne reçoit pas la croix en double.
        assert!(!i.state(&s, 0, true).pads[0].pressed(Button::Left));
    }

    #[test]
    fn stick_starts_at_the_edge_of_the_dead_zone() {
        let s = settings(&[("input.deadzone", "20")]);
        let mut i = inputs();
        i.order = vec![0];
        let mut at = |x: f32, y: f32| {
            i.stick.insert(0, [x, y]);
            i.state(&s, 0, false).stick
        };
        assert_eq!(at(0.15, 0.1), [0.0, 0.0]);
        assert!((at(1.0, 0.0)[0] - 1.0).abs() < 1e-5 && (at(0.6, 0.0)[0] - 0.5).abs() < 1e-5);
        assert!(at(-1.0, -1.0).iter().all(|v| (-1.0..-0.7).contains(v)));
    }

    #[test]
    fn a_gone_pad_gives_its_place_back() {
        let s = settings(&[]);
        let mut i = inputs();
        i.button(0xFFFF, "South", true);
        i.button(0xFFFF, "South", false);
        i.button(2, "DPadUp", true);
        assert!(!i.state(&s, 0, false).pads[0].pressed(Button::Up));
        i.present(&[2]);
        assert!(i.state(&s, 0, false).pads[0].pressed(Button::Up));
        i.present(&[]);
        assert!(!i.state(&s, 0, false).pads[0].pressed(Button::Up));
    }

    #[test]
    fn android_cross_may_come_twice() {
        let s = settings(&[]);
        let mut i = inputs();
        let up = |i: &Inputs| i.state(&s, 0, false).pads[0].pressed(Button::Up);
        i.button(7, "DPadUp", true);
        i.seen();
        // Un mouvement du stick ne doit pas relâcher la croix.
        i.axes(7, [0.0, 0.1, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
        assert!(up(&i));
        i.button(7, "DPadUp", false);
        assert!(!up(&i));
        i.axes(7, [0.0, 0.0, 0.0, 0.0, 0.0, -1.0, 0.0, 1.0]);
        assert!(up(&i) && i.held("pad:RightTrigger2"));
        i.unplug(7);
        assert!(!up(&i));
    }

    #[test]
    fn very_short_presses_last_one_frame() {
        let s = settings(&[]);
        let mut i = inputs();
        let a = |i: &Inputs| i.state(&s, 0, false).pads[0].pressed(Button::A);
        i.button(0, "East", true);
        i.button(0, "East", false);
        assert!(a(&i));
        i.seen();
        assert!(!a(&i));
        // Relâché puis repris aussitôt : le bouton reste tenu.
        i.key(KeyCode::KeyX, true);
        i.key(KeyCode::KeyX, false);
        i.key(KeyCode::KeyX, true);
        i.seen();
        assert!(a(&i));
        i.key(KeyCode::KeyX, false);
        assert!(!a(&i));
    }
}
