//! Les derniers jeux, avec leur dernière image : l'écran d'accueil.

use crate::config::Dirs;
use companion::Picture;
use emu_core::Settings;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

/// Retenus au plus.
pub const MANY: usize = 12;

pub struct Recent {
    pub path: PathBuf,
    pub name: String,
    /// Code et nom de sa console, si l'on a déjà pu les reconnaître.
    pub system: Option<(&'static str, &'static str)>,
    pub picture: Option<Arc<Picture>>,
    /// Secondes de jeu, et depuis la dernière fois.
    pub played: u64,
    pub age: Option<u64>,
    pub moments: usize,
    /// Leur dossier.
    pub dir: PathBuf,
    /// La partie reprendra où elle en était.
    pub resumes: bool,
    /// Réglages propres au jeu, à son dossier, à sa console.
    pub own: [Option<usize>; 3],
}

pub fn look(path: &Path, dirs: &Dirs, s: &Settings) -> Recent {
    let name = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    // Un zip ne dit pas sa console : ce que le jeu a déjà laissé, si.
    let ext = path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
    about(path, name, |clock| crate::game::system_for(&ext).or_else(|| crate::game::systems().filter(|s| clock(s.info.id).is_file()).max_by_key(|s| time(&clock(s.info.id)))), crate::config::folder_of(path).as_deref(), dirs, s)
}

fn time(p: &Path) -> Option<SystemTime> {
    std::fs::metadata(p).and_then(|m| m.modified()).ok()
}

/// Ce qu'on sait d'un jeu avant d'avoir lu ses fichiers.
pub fn bare(source: &str, name: &str, system: &str) -> Recent {
    let system = crate::game::systems().find(|x| x.info.id == system).map(|s| (s.info.id, s.info.name));
    Recent { path: source.into(), name: name.into(), system, picture: None, played: 0, age: None, moments: 0, dir: PathBuf::new(), resumes: false, own: [None; 3] }
}

/// Le même, pour un jeu de la bibliothèque dont on connaît la console.
pub fn known(source: &str, name: &str, system: &str, folder: &Path, dirs: &Dirs, s: &Settings) -> Recent {
    about(Path::new(source), name.into(), |_| crate::game::systems().find(|x| x.info.id == system), Some(folder), dirs, s)
}

fn about(path: &Path, name: String, find: impl FnOnce(&dyn Fn(&str) -> PathBuf) -> Option<&'static emu_core::System>, folder: Option<&Path>, dirs: &Dirs, s: &Settings) -> Recent {
    let states = match s.text("dir.states") { "" => dirs.sub("states"), p => p.into() };
    let clock = |id: &str| dirs.sub("temps").join(id).join(format!("{name}.txt"));
    let system = find(&clock);
    let id = system.map_or("", |s| s.info.id);
    let dir = states.join(id);

    // L'image la plus fraîche : états, secours, ou dernier moment.
    let mut best: Option<(SystemTime, PathBuf)> = None;
    let mut seen = |p: PathBuf| if let Some(t) = time(&p) && best.as_ref().is_none_or(|b| b.0 < t) { best = Some((t, p)) };
    for n in ["auto", "secours", "0", "1", "2", "3", "4", "5", "6", "7", "8", "9"] {
        seen(dir.join(format!("{name}.{n}.png")));
    }
    let moments: Vec<PathBuf> = std::fs::read_dir(dir.join(format!("{name}.moments"))).into_iter().flatten().flatten()
        .map(|f| f.path()).filter(|p| p.extension().is_some_and(|e| e == "moment")).collect();
    // Leur nom est leur date : inutile de les ouvrir tous.
    moments.iter().max().cloned().into_iter().for_each(&mut seen);
    let picture = best.and_then(|(_, p)| if p.extension().is_some_and(|e| e == "moment") {
        crate::moments::picture(&std::fs::read(p).ok()?)
    } else {
        let i = image::open(p).ok()?.to_rgba8();
        Some(Picture { width: i.width() as usize, height: i.height() as usize, rgba: i.into_raw() })
    });
    let auto = dir.join(format!("{name}.auto.state"));
    Recent {
        own: crate::config::own(&dirs.root, id, &name, folder),
        path: path.into(), system: system.map(|s| (s.info.id, s.info.name)), picture: picture.map(Arc::new),
        played: std::fs::read_to_string(clock(id)).ok().and_then(|t| t.trim().parse().ok()).unwrap_or(0),
        age: time(&clock(id)).and_then(|t| t.elapsed().ok()).map(|d| d.as_secs()),
        moments: moments.len(), dir: dir.join(format!("{name}.moments")), resumes: s.bool("emu.auto_state") && auto.is_file(), name,
    }
}
