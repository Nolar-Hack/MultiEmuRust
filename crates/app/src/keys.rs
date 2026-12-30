//! Touches du compagnon : boutons que le joueur compose, un petit fichier par jeu.

use emu_core::Button;
use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Mode { Press, Keep, Turbo }
pub const MODES: [(Mode, &str); 3] = [(Mode::Press, "Appuyer"), (Mode::Keep, "Garder enfoncé"), (Mode::Turbo, "Rafale")];

/// Boutons pressés ensemble, un bit chacun comme dans `Pad`.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Key { pub pad: u32, pub mode: Mode }

#[derive(Default)]
pub struct Keys { path: PathBuf, pub list: Vec<Key> }

impl Keys {
    pub fn load(path: PathBuf) -> Self {
        let list = std::fs::read_to_string(&path).unwrap_or_default().lines().filter_map(|l| {
                let (mode, pad) = l.split_once(' ')?;
                Some(Key { pad: pad.trim().parse().ok()?, mode: MODES.get(mode.parse::<usize>().ok()?)?.0 })
            }).collect();
        Self { path, list }
    }
    pub fn set(&mut self, list: Vec<Key>) -> Result<(), String> {
        self.list = list;
        let text: String = self.list.iter().map(|k| format!("{} {}\n", MODES.iter().position(|m| m.0 == k.mode).unwrap_or(0), k.pad)).collect();
        crate::config::write_atomic(&self.path, text.as_bytes()).map_err(|e| format!("touches : {e}"))
    }
}

/// « A + B », dans les mots de la console.
pub fn name(pad: u32, system: &str) -> String {
    Button::ALL.iter().filter(|b| pad >> **b as u32 & 1 != 0).map(|b| label(*b, system)).collect::<Vec<_>>().join(" + ")
}
/// Nom d'un bouton tel qu'on le montre.
pub fn label(b: Button, system: &str) -> &'static str {
    if matches!(system, "psx" | "psp") {
        match b {
            Button::A => return "Rond", Button::B => return "Croix", Button::X => return "Triangle", Button::Y => return "Carré",
            Button::L if system == "psx" => return "L1", Button::R if system == "psx" => return "R1", _ => {}
        }
    }
    if system == "n64" {
        match b {
            Button::L2 => return "Z", Button::X => return "C bas", Button::Y => return "C gauche", Button::R2 => return "C droite", Button::R3 => return "C haut", _ => {}
        }
    }
    match b {
        Button::Up => "Haut", Button::Down => "Bas", Button::Left => "Gauche", Button::Right => "Droite",
        Button::A => "A", Button::B => "B", Button::X => "X", Button::Y => "Y", Button::C => "C", Button::Z => "Z",
        Button::L => "L", Button::R => "R", Button::Start => "Start", Button::Select => "Select",
        Button::L2 => "L2", Button::R2 => "R2", Button::L3 => "L3", Button::R3 => "R3",
    }
}

#[test]
fn keys_survive_a_restart() {
    let path = std::env::temp_dir().join(format!("multiemurust-touches-{}.txt", std::process::id()));
    let mut a = Keys::load(path.clone());
    assert!(a.list.is_empty());
    let list = vec![Key { pad: 1 << Button::A as u32 | 1 << Button::B as u32, mode: Mode::Keep }];
    a.set(list.clone()).unwrap();
    assert_eq!(Keys::load(path.clone()).list, list);
    // Une liste vidée exprès le reste.
    a.set(vec![]).unwrap();
    assert!(Keys::load(path.clone()).list.is_empty());
    std::fs::remove_file(path).unwrap();
}
