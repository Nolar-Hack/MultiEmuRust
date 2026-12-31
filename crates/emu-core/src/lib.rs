//! Socle commun à toutes les consoles : contrat des cœurs, réglages,
//! sauvegardes d'état, rééchantillonnage audio.

pub mod audio;
pub mod cheat;
pub mod clock;
pub mod crew;
pub mod pace;
pub mod trim;
pub mod eeprom;
pub mod i2c;
pub mod settings;
pub mod state;
#[cfg(all(target_arch = "aarch64", target_os = "android"))]
pub mod zone;

pub use settings::{Kind, SettingDef, Settings, Value};
pub use state::{Persist, StateIo};

/// Boutons logiques communs. Chaque console n'en utilise qu'une partie.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, PartialOrd, Ord)]
#[repr(u8)]
pub enum Button {
    Up, Down, Left, Right,
    A, B, X, Y,
    L, R,
    Start, Select,
    C, Z,
    /// Gâchettes du bas, et sticks que l'on enfonce.
    L2, R2, L3, R3,
}

impl Button {
    pub const ALL: [Button; 18] = [
        Button::Up, Button::Down, Button::Left, Button::Right,
        Button::A, Button::B, Button::X, Button::Y,
        Button::L, Button::R, Button::Start, Button::Select,
        Button::C, Button::Z, Button::L2, Button::R2, Button::L3, Button::R3,
    ];
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Pad(pub u32);

impl Pad {
    pub fn pressed(self, b: Button) -> bool {
        self.0 >> b as u8 & 1 != 0
    }
    pub fn set(&mut self, b: Button, down: bool) {
        self.0 = self.0 & !(1 << b as u8) | (down as u32) << b as u8;
    }
}

/// Souris, doigt ou pistolet, sur l'image du jeu : 0 à 1 dans chaque sens.
#[derive(Clone, Copy, Default, Debug)]
pub struct Pointer {
    pub x: f32,
    pub y: f32,
    pub down: bool,
}

/// Manettes branchées, une par joueur.
#[derive(Clone, Copy, Default, Debug)]
pub struct Input {
    pub pads: [Pad; 4],
    /// Stick analogique du premier joueur, de -1 à 1, vers la droite et vers le bas.
    pub stick: [f32; 2],
    /// Son stick de droite, s'il en a un.
    pub stick2: [f32; 2],
    /// Absent quand le pointeur est hors de l'image.
    pub pointer: Option<Pointer>,
}

/// Ce qu'un cœur produit pour une image.
pub struct Frame {
    pub width: usize,
    pub height: usize,
    /// Largeur d'un pixel affiché, relativement à sa hauteur.
    pub pixel_aspect: f64,
    /// Pixels RGBA8, `width * height`.
    pub pixels: Vec<[u8; 4]>,
    /// Son stéréo à la fréquence `Core::audio_rate`.
    pub audio: Vec<[f32; 2]>,
}

impl Default for Frame {
    fn default() -> Self {
        Self { width: 0, height: 0, pixel_aspect: 1.0, pixels: vec![], audio: vec![] }
    }
}

/// Le décor seul, sans sprites ni fenêtre fixe : de quoi assembler la carte d'un niveau.
#[derive(Default)]
pub struct Scenery {
    pub width: usize,
    pub height: usize,
    /// Comme `Frame::pixels` ; transparent là où le décor n'est pas visible.
    /// Alpha `BEHIND` : un plan lointain, qui ne vaut que tant que rien ne défile.
    pub pixels: Vec<[u8; 4]>,
    /// Point du décor montré en haut à gauche, et taille au bout de laquelle il se répète.
    pub scroll: [i32; 2],
    pub wrap: [i32; 2],
}

pub const BEHIND: u8 = 1;

/// Gauche, haut, largeur, hauteur, et ce qui reconnaît son dessin (zéro s'il est vide).
pub type Sprite = [i32; 5];

/// Un nombre par dessin : le même dessin donne toujours le même.
pub fn look(data: impl IntoIterator<Item = u8>) -> i32 {
    let (mut h, mut any) = (0x811C_9DC5u32, 0);
    for b in data {
        h = (h ^ b as u32).wrapping_mul(0x0100_0193);
        any |= b;
    }
    if any == 0 { 0 } else { (h | 1) as i32 }
}

/// Défilement le plus répandu parmi les lignes : les autres sont des barres d'état ou des effets.
pub fn main_scroll(lines: &[[i32; 2]]) -> [i32; 2] {
    let mut seen: Vec<([i32; 2], usize)> = vec![];
    for l in lines {
        match seen.iter_mut().find(|s| s.0 == *l) {
            Some(s) => s.1 += 1,
            None => seen.push((*l, 1)),
        }
    }
    seen.into_iter().max_by_key(|s| s.1).map_or([0; 2], |s| s.0)
}

/// Description statique d'une console.
pub struct SystemInfo {
    /// Identifiant stable, identique à ceux de Cocoon et Daijishō (`gb`, `snes`...).
    pub id: &'static str,
    pub name: &'static str,
    pub extensions: &'static [&'static str],
    pub fps: f64,
    pub audio_rate: f64,
    pub buttons: &'static [Button],
    pub settings: &'static [SettingDef],
    pub firmware: &'static [Firmware],
}

/// Un bios, cherché par l'application dans le dossier choisi par l'utilisateur.
pub struct Firmware {
    pub id: &'static str,
    /// Noms de fichier courants, sans tenir compte de la casse.
    pub names: &'static [&'static str],
    pub size: usize,
    pub required: bool,
}

/// Un gros fichier lu par morceaux : une image de disque ne tient pas en mémoire.
pub trait Source: Send {
    fn size(&mut self) -> u64;
    /// Remplit `out` ; faux si le fichier s'arrête avant.
    fn read_at(&mut self, at: u64, out: &mut [u8]) -> bool;
}
impl Source for Vec<u8> {
    fn size(&mut self) -> u64 {
        self.len() as u64
    }
    fn read_at(&mut self, at: u64, out: &mut [u8]) -> bool {
        let from = (at as usize).min(self.len());
        self.get(from..from + out.len()).map(|b| out.copy_from_slice(b)).is_some()
    }
}
impl Source for std::fs::File {
    fn size(&mut self) -> u64 {
        self.metadata().map_or(0, |m| m.len())
    }
    fn read_at(&mut self, at: u64, out: &mut [u8]) -> bool {
        // Sans déplacer le curseur : sous Android, le même fichier peut être ouvert deux fois.
        #[cfg(unix)]
        return std::os::unix::fs::FileExt::read_exact_at(self, out, at).is_ok();
        #[cfg(not(unix))]
        {
            use std::io::{Read, Seek, SeekFrom};
            self.seek(SeekFrom::Start(at)).is_ok() && self.read_exact(out).is_ok()
        }
    }
}

/// Les fichiers d'un disque et leurs noms, le principal d'abord.
pub type Files = Vec<(String, Box<dyn Source>)>;

/// Tout ce qu'il faut pour démarrer un jeu. Un cœur n'ouvre jamais de fichier
/// lui-même : sous Android, les jeux arrivent par des adresses `content://`.
#[derive(Default)]
pub struct Media {
    pub rom: Vec<u8>,
    /// Pour un jeu sur disque.
    pub disc: Files,
    /// Nom du fichier : il indique souvent la région, ce que le jeu ne fait pas toujours.
    pub name: String,
    /// Contenu des bios trouvés, par identifiant.
    pub firmware: std::collections::BTreeMap<&'static str, Vec<u8>>,
}

/// Une mémoire de la console, telle que la puce la contient, toutes banques à la suite.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Region { Rom, Ram, Vram, High, SaveRam }

/// Contrat que tout cœur respecte. L'application ne connaît rien d'autre.
pub trait Core: Send {
    fn info(&self) -> &'static SystemInfo;
    /// Fréquence du son produit ; elle peut dépendre de la région du jeu.
    fn audio_rate(&self) -> f64 {
        self.info().audio_rate
    }
    /// Images par seconde ; moins pour un jeu européen sur certaines consoles.
    fn fps(&self) -> f64 {
        self.info().fps
    }
    fn run_frame(&mut self, input: &Input, out: &mut Frame);
    fn reset(&mut self);
    /// Ouvre le lecteur, change le disque et referme.
    fn change_disc(&mut self, _disc: Files) -> Result<(), String> {
        Err("cette console n'a pas de disque".into())
    }
    /// Applique les réglages. Appelé au chargement et à chaque changement.
    fn configure(&mut self, settings: &Settings);

    /// Mémoire de sauvegarde de la cartouche, s'il y en a une.
    fn save_ram(&self) -> Option<Vec<u8>> {
        None
    }
    fn load_save_ram(&mut self, _data: &[u8]) {}
    /// Vrai si la sauvegarde a changé depuis le dernier appel.
    fn take_save_dirty(&mut self) -> bool {
        false
    }

    /// Vrai quand le jeu en cours lit lui-même le stick : il ne double alors plus la croix.
    fn sticks(&self) -> bool {
        false
    }
    /// Vrai si le moteur de vibration de la cartouche a tourné depuis le dernier appel.
    fn take_shake(&mut self) -> bool {
        false
    }

    /// Remplace les codes de triche en service.
    fn set_cheats(&mut self, _list: &[cheat::Patch]) {}

    /// Lecture directe d'une mémoire, sans effet sur le jeu. Vide si la console n'en a pas.
    fn memory(&self, _region: Region) -> &[u8] {
        &[]
    }
    /// Un fichier du disque en cours, dossiers séparés par `/`.
    fn file(&self, _path: &str) -> Option<Vec<u8>> {
        None
    }
    /// Décor et défilement de la dernière image. Faux si l'écran est éteint ou sans décor.
    fn scenery(&self, _out: &mut Scenery) -> bool {
        false
    }
    /// Sprites que la console dessine : gauche, haut, largeur, hauteur, comptés comme les
    /// pixels de `scenery`. Certains peuvent être vides ; aucun sur un terrain incliné.
    fn sprites(&self, _out: &mut Vec<Sprite>) {}
    /// Couleur affichée pour chaque valeur que la console produit, réglages compris.
    fn colors(&self) -> &[[u8; 4]] {
        &[]
    }

    fn save_state(&mut self) -> Vec<u8>;
    fn load_state(&mut self, data: &[u8]) -> Result<(), String>;
}

/// Une console disponible : sa fiche et son constructeur.
pub struct System {
    pub info: &'static SystemInfo,
    pub load: fn(media: Media, settings: &Settings) -> Result<Box<dyn Core>, String>,
}
