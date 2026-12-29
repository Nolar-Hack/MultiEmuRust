//! Touches du compagnon : boutons que le joueur compose, un petit fichier par jeu.

use emu_core::Button;
use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Mode { Press, Keep, Turbo }
pub const MODES: [(Mode, &str); 3] = [(Mode::Press, "Appuyer"), (Mode::Keep, "Garder enfoncé"), (Mode::Turbo, "Rafale")];

/// Boutons pressés ensemble, un bit chacun comme dans `Pad`.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Key { pub pad: u16, pub mode: Mode }

#[derive(Default)]
pub struct Keys { path: PathBuf, pub list: Vec<Key> }

impl Keys {
    pub fn load(path: PathBuf, buttons: &[Button]) -> Self {
        let list = match std::fs::read_to_string(&path) {
            Ok(t) => t.lines().filter_map(|l| {
                let (mode, pad) = l.split_once(' ')?;
                Some(Key { pad: pad.trim().parse().ok()?, mode: MODES.get(mode.parse::<usize>().ok()?)?.0 })
            }).collect(),
            // De quoi commencer : ce que la console possède, et une rafale.
            Err(_) => [(Button::Select, Mode::Press), (Button::Start, Mode::Press), (Button::A, Mode::Turbo)].into_iter()
                .filter(|k| buttons.contains(&k.0)).map(|(b, mode)| Key { pad: 1 << b as u16, mode }).collect(),
        };
        Self { path, list }
    }
    pub fn set(&mut self, list: Vec<Key>) -> Result<(), String> {
        self.list = list;
        let text: String = self.list.iter().map(|k| format!("{} {}\n", MODES.iter().position(|m| m.0 == k.mode).unwrap_or(0), k.pad)).collect();
        crate::config::write_atomic(&self.path, text.as_bytes()).map_err(|e| format!("touches : {e}"))
    }
}

/// « A + B », dans les mots de la console.
pub fn name(pad: u16) -> String {
    Button::ALL.iter().filter(|b| pad >> **b as u16 & 1 != 0).map(|b| label(*b)).collect::<Vec<_>>().join(" + ")
}
/// Nom d'un bouton tel qu'on le montre.
pub fn label(b: Button) -> &'static str {
    match b {
        Button::Up => "Haut", Button::Down => "Bas", Button::Left => "Gauche", Button::Right => "Droite",
        Button::A => "A", Button::B => "B", Button::X => "X", Button::Y => "Y", Button::C => "C", Button::Z => "Z",
        Button::L => "L", Button::R => "R", Button::Start => "Start", Button::Select => "Select",
    }
}

#[test]
fn keys_survive_a_restart() {
    let path = std::env::temp_dir().join(format!("multirust-touches-{}.txt", std::process::id()));
    let mut a = Keys::load(path.clone(), &[Button::A, Button::Start]);
    assert_eq!(a.list.len(), 2);
    let list = vec![Key { pad: 1 << Button::A as u16 | 1 << Button::B as u16, mode: Mode::Keep }];
    a.set(list.clone()).unwrap();
    assert_eq!(Keys::load(path.clone(), &[]).list, list);
    // Une liste vidée exprès le reste.
    a.set(vec![]).unwrap();
    assert!(Keys::load(path.clone(), &[Button::A]).list.is_empty());
    std::fs::remove_file(path).unwrap();
}
