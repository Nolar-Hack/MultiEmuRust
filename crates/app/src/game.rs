//! Un jeu en cours : cœur, sauvegardes, états, rembobinage.

use crate::cheats::Cheats;
use crate::config::{Config, Dirs, write_atomic};
use crate::launch::Launch;
use crate::picture::Picture;
use companion::Guide;
use emu_core::{Core, Files, Frame, Input, Media, Settings, System};
use std::io::Read;
use std::path::{Path, PathBuf};

pub use systems::all as systems;

pub fn system_for(ext: &str) -> Option<&'static System> {
    systems().find(|s| s.info.extensions.contains(&ext))
}

/// La console annoncée par le lanceur, sauf si le fichier dit clairement autre chose : on range souvent
/// des jeux Master System avec ceux de la Game Gear, et des disquettes avec les cartouches NES.
fn choose(forced: Option<&'static System>, file: Option<&'static System>) -> Option<&'static System> {
    match (forced, file) {
        (Some(a), Some(b)) if matches!((a.info.id, b.info.id), ("gg", "sms") | ("sms", "gg") | ("nes", "fds") | ("fds", "nes")) => Some(b),
        _ => forced.or(file),
    }
}

fn extension(p: &Path) -> String {
    p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

/// Nom de l'état de secours, parmi les fichiers d'état.
pub const BACKUP: &str = "secours";
/// La partie en cours, puis les deux précédentes.
pub const BACKUPS: [&str; 3] = [BACKUP, "secours-2", "secours-3"];

const MAX_ROM: u64 = 64 << 20;

/// « Final Fantasy VII (Disc 2) » : le titre du jeu, et le numéro du disque.
pub fn split_disc(stem: &str) -> (String, Option<u32>) {
    let low = stem.to_ascii_lowercase();
    for word in ["(disc ", "(disk ", "(cd "] {
        let Some(at) = low.find(word) else { continue };
        let rest = &low[at + word.len()..];
        let Some(end) = rest.find(')') else { continue };
        // « Disc 1 of 3 » existe aussi.
        let Some(n) = rest[..end].split(' ').next().and_then(|n| n.parse().ok()) else { continue };
        let title = format!("{} {}", stem[..at].trim_end(), stem[at + word.len() + end + 1..].trim_start());
        return (title.trim().into(), Some(n));
    }
    (stem.into(), None)
}
/// Nom d'un jeu d'après son fichier. Tous ses disques n'en font qu'un.
pub fn title_of(path: &Path) -> String {
    split_disc(&path.file_stem().unwrap_or_default().to_string_lossy()).0
}

/// Première ligne d'un petit fichier que `MainActivity.java` laisse à la place d'un disque : les
/// disques sont trop gros pour être recopiés. Suivent le processus qui tient le vrai fichier
/// ouvert, son adresse Android, puis un numéro de fichier ouvert et un nom par ligne.
const STUB: &str = "MultiEmuRust disque";

struct Stub { pid: u32, from: String, files: Vec<(i32, String)> }

fn stub(path: &Path) -> Option<Stub> {
    if !on_disc(&extension(path)) { return None }
    let mut head = vec![];
    std::fs::File::open(path).ok()?.take(1 << 16).read_to_end(&mut head).ok()?;
    let text = String::from_utf8(head).ok()?;
    let mut l = text.lines();
    (l.next()? == STUB).then_some(())?;
    let (pid, from) = (l.next()?.parse().ok()?, l.next()?.into());
    Some(Stub { pid, from, files: l.filter_map(|l| { let (n, name) = l.split_once(' ')?; Some((n.parse().ok()?, name.into())) }).collect() })
}
/// L'adresse Android d'un disque ouvert plus tôt : il faut la rouvrir à chaque fois.
pub fn origin(path: &Path) -> Option<String> {
    stub(path).map(|s| s.from)
}

#[cfg(unix)]
fn held(fd: i32) -> std::io::Result<std::fs::File> {
    use std::os::fd::{AsRawFd, BorrowedFd};
    if fd <= std::io::stderr().as_raw_fd() { return Err(std::io::ErrorKind::InvalidInput.into()) }
    // SAFETY: Java a ouvert ce fichier pour nous dans ce même processus et ne le ferme jamais.
    unsafe { BorrowedFd::borrow_raw(fd) }.try_clone_to_owned().map(Into::into)
}
#[cfg(not(unix))]
fn held(_: i32) -> std::io::Result<std::fs::File> {
    Err(std::io::ErrorKind::Unsupported.into())
}

fn on_disc(ext: &str) -> bool {
    matches!(ext, "chd" | "cue" | "iso" | "cso")
}

/// Ouvre un disque et les fichiers qu'il cite, sans rien en lire d'avance.
pub fn disc_files(path: &Path) -> Result<Files, String> {
    let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    if let Some(s) = stub(path) {
        if s.pid != std::process::id() { return Err(format!("{name} : à relancer depuis l'accueil")) }
        return s.files.into_iter().map(|(fd, n)| Ok((n.clone(), Box::new(held(fd).map_err(|e| format!("{n} : {e}"))?) as _))).collect();
    }
    let mut out: Files = vec![(name.clone(), Box::new(std::fs::File::open(path).map_err(|e| format!("{name} : {e}"))?))];
    if extension(path) == "cue" {
        let mut text = vec![];
        std::fs::File::open(path).and_then(|f| f.take(1 << 16).read_to_end(&mut text)).map_err(|e| format!("{name} : {e}"))?;
        for c in disc::cited(&String::from_utf8_lossy(&text)) {
            let own = c.rsplit(['/', '\\']).next().unwrap_or(&c).to_string();
            let f = std::fs::File::open(path.with_file_name(&own)).map_err(|_| format!("Il manque le fichier « {own} », qui va avec {name}"))?;
            out.push((own, Box::new(f)));
        }
    }
    Ok(out)
}

/// Un jeu lu : sa console, son contenu en mémoire ou son disque, et son nom de fichier.
struct Opened { system: &'static System, rom: Vec<u8>, disc: Files, name: String }

/// Lit le jeu, au besoin dans une archive zip, et reconnaît sa console.
/// Le nom rendu est celui du jeu dans l'archive.
fn open_rom(path: &Path, forced: Option<&str>) -> Result<Opened, String> {
    // Un nom inconnu ne doit pas gêner : le fichier dit en général sa console.
    let forced = forced.and_then(|id| systems().find(|s| s.info.id == id));
    let name = path.file_name().unwrap_or(path.as_os_str()).to_string_lossy();
    if matches!(path.try_exists(), Ok(false)) {
        return Err(format!("Fichier introuvable : {name}"));
    }
    let err = |e: &dyn std::fmt::Display| format!("{name} : {e}");
    let read = |r: &mut dyn Read| {
        let mut v = vec![];
        r.take(MAX_ROM + 1).read_to_end(&mut v).map_err(|e| err(&e))?;
        if v.len() as u64 > MAX_ROM { Err(err(&"fichier trop gros pour une cartouche")) } else { Ok(v) }
    };
    let mut file = std::fs::File::open(path).map_err(|e| err(&e))?;
    if matches!(extension(path).as_str(), "7z" | "rar") {
        return Err(err(&"seules les archives zip sont prises en charge"));
    }
    if extension(path) != "zip" {
        let sys = choose(forced, system_for(&extension(path)))
            .ok_or_else(|| err(&"console non reconnue, précisez --system"))?;
        let name = path.file_name().unwrap_or_default().to_string_lossy().into();
        if on_disc(&extension(path)) {
            return Ok(Opened { system: sys, rom: vec![], disc: disc_files(path)?, name });
        }
        return Ok(Opened { system: sys, rom: read(&mut file)?, disc: vec![], name });
    }
    let mut zip = zip::ZipArchive::new(file).map_err(|e| err(&e))?;
    let names: Vec<String> = zip.file_names().filter_map(|n| Some(n.ok()?.to_string())).collect();
    let (name, sys) = names.iter()
        .find_map(|n| {
            let s = system_for(&extension(Path::new(n)))?;
            Some((n, choose(forced, Some(s))?))
        })
        .ok_or_else(|| err(&"aucun jeu reconnu dans l'archive"))?;
    if on_disc(&extension(Path::new(name))) {
        return Err(err(&"ce jeu sur disque doit d'abord être sorti de son archive zip"));
    }
    let mut f = zip.by_name(name).map_err(|e| err(&e))?;
    Ok(Opened { system: sys, rom: read(&mut f)?, disc: vec![], name: name.clone() })
}

/// Console et nom d'un jeu, sans le lancer.
pub fn identify(path: &Path, forced: Option<&str>) -> Result<(&'static System, String), String> {
    Ok((open_rom(path, forced)?.system, title_of(path)))
}

/// La cartouche telle qu'elle serait jouée, sans la lancer.
pub fn cartridge(path: &Path, system: &str) -> Result<(&'static emu_core::SystemInfo, Vec<u8>), String> {
    let o = open_rom(path, Some(system))?;
    let rom = match find_patch(path, None)? { Some((p, d)) => crate::patch::apply(&o.rom, &d).map_err(|e| format!("{} : {e}", p.display()))?, None => o.rom };
    Ok((o.system.info, rom))
}

/// Fichier de modification : celui du lancement, sinon celui qui porte le nom du jeu à côté de lui.
fn find_patch(rom: &Path, asked: Option<&Path>) -> Result<Option<(PathBuf, Vec<u8>)>, String> {
    if let Some(p) = asked {
        return std::fs::read(p).map(|d| Some((p.into(), d))).map_err(|e| format!("{} : {e}", p.display()));
    }
    Ok(["bps", "ups", "ips"].into_iter().map(|e| rom.with_extension(e)).find_map(|p| Some((p.clone(), std::fs::read(&p).ok()?))))
}

/// Empreinte qui dit à RetroAchievements de quel jeu il s'agit. Relit le jeu : à faire à part.
pub fn fingerprint(path: &Path, patch: Option<&Path>, system: &str) -> Option<String> {
    let o = open_rom(path, Some(system)).ok()?;
    match system {
        "psx" => cheevos::hash_cd(system, disc::Disc::open(o.disc).ok()?),
        "psp" => {
            let mut iso = sys_psp::iso::Iso::open(o.disc.into_iter().next()?.1).ok()?;
            let end = iso.size() / 2048;
            cheevos::hash_disc(system, &mut |n, out| { if (n as u64) < end { iso.read(n as u64 * 2048, out) } (n as u64) < end })
        }
        _ => {
            let rom = match find_patch(path, patch).ok()? { Some((_, d)) => crate::patch::apply(&o.rom, &d).ok()?, None => o.rom };
            cheevos::hash_rom(system, &rom)
        }
    }
}

/// Vrai si ce nom est celui d'un bios que MultiEmuRust sait utiliser.
pub fn firmware_named(name: &str) -> bool {
    systems().flat_map(|s| s.info.firmware).any(|f| f.names.iter().any(|n| n.eq_ignore_ascii_case(name)))
}

/// Range un fichier de bios ouvert comme un jeu. Rend le nom de la console servie.
pub fn install_firmware(path: &Path, dir: &Path) -> Option<&'static str> {
    let size = std::fs::metadata(path).ok()?.len();
    let name = path.file_name()?;
    let known = |f: &&emu_core::Firmware| f.size as u64 == size && f.names.iter().any(|n| name.eq_ignore_ascii_case(n));
    let (system, f) = systems().find_map(|s| Some((s, s.info.firmware.iter().find(known)?)))?;
    std::fs::create_dir_all(dir).ok()?;
    let own = f.names.iter().find(|n| name.eq_ignore_ascii_case(n))?;
    std::fs::copy(path, dir.join(own)).ok()?;
    Some(system.info.name)
}

fn find_firmware(sys: &System, dirs: &[PathBuf]) -> std::collections::BTreeMap<&'static str, Vec<u8>> {
    let files: Vec<PathBuf> = dirs.iter()
        .filter_map(|d| std::fs::read_dir(d).ok())
        .flat_map(|d| d.flatten().map(|e| e.path()))
        .collect();
    let find = |f: &emu_core::Firmware| {
        f.names.iter().find_map(|n| {
            let p = files.iter().find(|p| p.file_name().is_some_and(|x| x.eq_ignore_ascii_case(n)))?;
            std::fs::read(p).ok().filter(|b| b.len() == f.size)
        })
    };
    sys.info.firmware.iter().filter_map(|f| Some((f.id, find(f)?))).collect()
}

/// Un état enregistré : sa date et son image.
pub struct Slot {
    time: std::time::SystemTime,
    pub picture: Option<companion::Picture>,
}

impl Slot {
    /// En secondes.
    pub fn age(&self) -> u64 {
        self.time.elapsed().map_or(0, |d| d.as_secs())
    }
    pub fn stamp(&self) -> u64 {
        self.time.duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
    }
}

pub struct Game {
    pub system: &'static System,
    pub name: String,
    pub core: Box<dyn Core>,
    /// Image prête à afficher, et le son produit.
    pub frame: Frame,
    /// Image telle que la console la produit.
    pub raw: Frame,
    /// Temps que la console elle-même a pris pour la dernière image.
    pub spent: std::time::Duration,
    /// Images calculées d'avance, jetées une fois montrées.
    ahead: Frame,
    /// La vue élargie, quand le jeu s'y prête ; et vrai dès qu'elle a servi, tant que le réglage reste.
    broad: Frame,
    pub large: bool,
    /// Taille demandée pour cette vue, et vrai si elle est en relief.
    view: Option<((usize, usize), bool)>,
    pub picture: Picture,
    pub slot: u32,
    screenshot_dir: PathBuf,
    save_dirty: bool,
    save_path: PathBuf,
    state_dir: PathBuf,
    past: crate::past::Past,
    /// Sauts dans la partie : chargement, retour en arrière.
    pub leaps: u32,
    /// Images émulées depuis l'ouverture.
    pub tick: u32,
    pub slots: Vec<Option<Slot>>,
    pub guide: Box<dyn Guide>,
    map_path: PathBuf,
    pub cheats: Cheats,
    /// Nom du fichier de modification appliqué.
    pub patched: Option<String>,
    pub pins: crate::pins::Pins,
    pub keys: crate::keys::Keys,
    /// Vibrations demandées : par la cartouche, par un coup reçu.
    pub shake: [bool; 2],
    /// Temps passé sur ce jeu, en secondes, et le fichier qui le retient.
    pub played: f64,
    /// Secondes depuis la dernière fois qu'on y a joué, à l'ouverture.
    pub away: Option<u64>,
    played_path: PathBuf,
    /// Partie telle qu'elle était avant le dernier chargement d'état.
    before_load: Option<Vec<u8>>,
    /// Emplacement écrasé en dernier, avec son contenu et sa vignette.
    before_save: Option<(u32, Vec<u8>, Option<Vec<u8>>)>,
    /// Sauvegardes de secours, dans l'ordre de `BACKUPS`.
    pub backups: [Option<Slot>; 3],
    /// Celle de cette partie est faite : les autres ont déjà été décalées.
    backed: bool,
    pub moments: crate::moments::Moments,
    /// Les dernières secondes, prêtes à devenir une vidéo.
    clip: Option<clip::Recorder>,
    pub journal: crate::journal::Journal,
    /// La partie a repris là où elle en était.
    pub resumed: bool,
    /// Le joueur a touché à la manette depuis l'ouverture.
    active: bool,
    /// Nom du jeu d'origine.
    title: String,
    /// Les relevés déduits des codes sont voulus.
    guess: bool,
    /// Disque dans la console, pour un jeu qui en a plusieurs.
    pub disc: Option<u32>,
    /// Tous ceux qu'on connaît : leur numéro et où les trouver.
    pub discs: Vec<(u32, String)>,
    disc_path: PathBuf,
    /// Options de lancement écartées, à dire au joueur.
    pub ignored: Vec<String>,
}

impl Drop for Game {
    /// Dernier recours, si l'application s'arrête sur une erreur.
    fn drop(&mut self) {
        let _ = self.flush_save();
    }
}

impl Game {
    pub fn open(launch: &Launch, dirs: &Dirs, cfg: &mut Config) -> Result<Self, String> {
        let path = launch.rom.as_deref().ok_or("aucun jeu à ouvrir")?;
        let Opened { system, mut rom, disc: files, name: file_name } = open_rom(path, launch.system.as_deref())?;
        let id = system.info.id;
        let name = Some(title_of(path)).filter(|n| !n.is_empty()).unwrap_or_else(|| "jeu".into());
        // Les codes connus portent le nom du jeu d'origine.
        let title = name.clone();
        let (mut name, mut patched) = (name, None);
        if launch.patch.is_some() && !files.is_empty() {
            return Err("Une modification ne s'applique pas à un jeu sur disque".into());
        }
        if files.is_empty() && let Some((file, data)) = find_patch(path, launch.patch.as_deref())? {
            let stem = |p: &Path| p.file_stem().unwrap_or_default().to_string_lossy().into_owned();
            rom = crate::patch::apply(&rom, &data).map_err(|e| format!("{} : {e}", file.display()))?;
            // Un fichier choisi à part donne un autre jeu, avec ses propres sauvegardes.
            name = stem(&file);
            patched = Some(name.clone());
        }
        cfg.open_game(id, &name, crate::config::folder_of(path).as_deref(), system.info.settings)?;
        cfg.forced.clear();
        // Un profil effacé ou un réglage mal écrit n'empêche pas de jouer.
        let mut ignored = launch.ignored.clone();
        ignored.extend(cfg.use_profile(launch.profile.as_deref()).err());
        ignored.extend(launch.set.iter().filter_map(|t| cfg.force(t).err()));
        let s = cfg.effective();
        let mut bios = vec![dirs.sub("bios")];
        if !s.text("emu.bios_dir").is_empty() {
            bios.insert(0, s.text("emu.bios_dir").into());
        }
        let firmware = find_firmware(system, &bios);
        crate::clock::set();
        if let Some(f) = system.info.firmware.iter().find(|f| f.required && !firmware.contains_key(f.id)) {
            return Err(format!("il manque le bios {} ({} octets) : ouvrez-le avec « Ouvrir un jeu… », ou placez-le dans {}", f.names[0], f.size, bios[0].display()));
        }
        let mut core = (system.load)(Media { rom, disc: files, name: file_name, firmware }, &s)?;
        let place = |key: &str, name: &str| match s.text(key) { "" => dirs.sub(name), p => p.into() };
        let save_path = place("dir.saves", "saves").join(id).join(format!("{name}.srm"));
        match std::fs::read(&save_path) {
            Ok(d) => core.load_save_ram(&d),
            // Première partie ici : une sauvegarde d'un autre émulateur, posée à côté du jeu, sert de départ.
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => if let Some(d) = beside(path) { core.load_save_ram(&d) },
            // Continuer écraserait plus tard une sauvegarde existante mais illisible.
            Err(e) => return Err(format!("sauvegarde illisible, {} : {e}", save_path.display())),
        }
        let mut cheats = Cheats::load(dirs.sub("cheats").join(id).join(format!("{name}.cht")), id, launch.cheats.clone(), &title);
        cheats.extra.retain(|c| emu_core::cheat::parse(id, c).map_err(|e| ignored.push(e)).is_ok());
        core.set_cheats(&cheats.patches());
        cheats.find_boosts(core.as_ref(), &title);
        let mut guide = companion::detect(core.as_ref(), &title, &if s.bool("map.guess") { cheats.hints() } else { vec![] });
        let map_path = dirs.sub("maps").join(id).join(format!("{name}.map"));
        if s.bool("map.keep") && let Some(d) = std::fs::read(&map_path).ok().and_then(|d| unpack(&d)) {
            guide.load(&d);
        }
        let disc_name = name.clone();
        let played_path = dirs.sub("temps").join(id).join(format!("{name}.txt"));
        let played = std::fs::read_to_string(&played_path).ok().and_then(|t| t.trim().parse().ok()).unwrap_or(0) as f64;
        let away = std::fs::metadata(&played_path).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).map(|d| d.as_secs());
        let mut game = Self {
            keys: crate::keys::Keys::load(dirs.sub("maps").join(id).join(format!("{name}.touches.txt"))),
            pins: crate::pins::Pins::load(dirs.sub("maps").join(id).join(format!("{name}.reperes.txt"))),
            played, away, played_path,
            shake: [false; 2], before_load: None, before_save: None, backups: [None, None, None], backed: false, guess: s.bool("map.guess"), cheats, patched, title, guide, map_path, slots: vec![],
            system, core, frame: Frame::default(), raw: Frame::default(), spent: Default::default(), ahead: Frame::default(), broad: Frame::default(), large: false, view: None,
            picture: Picture::new(&s), slot: 0, save_path, save_dirty: false,
            clip: None, moments: crate::moments::Moments::load(place("dir.states", "states").join(id).join(format!("{name}.moments"))),
            journal: crate::journal::Journal::load(dirs.sub("temps").join(id).join(format!("{name}.journal"))), active: false, resumed: false,
            state_dir: place("dir.states", "states").join(id), screenshot_dir: place("dir.screenshots", "screenshots"), name,
            past: Default::default(), leaps: 0, tick: 0, ignored, disc: None, discs: vec![], disc_path: dirs.sub("temps").join(id).join(format!("{disc_name}.disque")),
        };
        game.on_disc(path);
        game.slots = (0..10).map(|n| game.look(&n.to_string())).collect();
        game.backups = BACKUPS.map(|n| game.look(n));
        Ok(game)
    }

    /// Retient quel disque est dans la console : c'est lui qu'il faudra pour reprendre.
    fn on_disc(&mut self, path: &Path) {
        self.disc = split_disc(&path.file_stem().unwrap_or_default().to_string_lossy()).1;
        if let Some(n) = self.disc {
            let _ = write_atomic(&self.disc_path, n.to_string().as_bytes());
        }
    }
    /// Le disque suivant de ce jeu : après le dernier, le premier.
    pub fn next_disc(&self) -> Option<&(u32, String)> {
        self.discs.iter().find(|d| Some(d.0) > self.disc).or(self.discs.first()).filter(|d| Some(d.0) != self.disc)
    }
    pub fn insert(&mut self, path: &Path) -> Result<(), String> {
        self.core.change_disc(disc_files(path)?)?;
        self.on_disc(path);
        // Revenir avant l'échange demanderait l'ancien disque.
        self.past.clear();
        Ok(())
    }

    /// Change les codes de triche, et les applique aussitôt.
    pub fn cheat(&mut self, d: crate::cheats::Do) -> Result<(), String> {
        let r = self.cheats.act(d);
        self.core.set_cheats(&self.cheats.patches());
        r
    }

    fn look(&self, slot: &str) -> Option<Slot> {
        let path = self.state_path(&slot.to_string());
        let time = std::fs::metadata(&path).ok()?.modified().ok()?;
        let picture = image::open(path.with_extension("png")).ok().map(|i| i.to_rgba8())
            .map(|i| companion::Picture { width: i.width() as usize, height: i.height() as usize, rgba: i.into_raw() });
        Some(Slot { time, picture })
    }

    pub fn run(&mut self, input: &Input, set: &Settings, record: bool) {
        let mut input = *input;
        let guided = set.text("second.where") != "off";
        if guided {
            self.guide.drive(self.core.as_ref(), &mut input.pads[0]);
        }
        let input = &input;
        // Des points plus ou moins serrés ne se mélangent pas : les durées seraient fausses.
        let step = set.int("emu.rewind_step");
        if std::mem::replace(&mut self.past.step, step) != step {
            self.past.clear();
            self.past.step = step;
        }
        if record && self.tick % self.past.every(step) as u32 == 0 {
            self.past.push(self.core.save_state(), (set.int("emu.rewind_mb") as usize) << 20);
        }
        self.tick = self.tick.wrapping_add(1);
        self.moments.played |= input.pads[0].0 != 0;
        self.active |= input.pads[0].0 != 0;
        self.view = match set.0.get(if self.system.info.id == "gba" { "gba.wide" } else { "gb.wide" }) {
            Some(emu_core::Value::Text(t)) if t == "relief" => Some(((640, 360), true)),
            Some(emu_core::Value::Text(t)) => t.split_once('x').and_then(|(w, h)| Some(((w.parse().ok()?, h.parse().ok()?), false))),
            _ => None,
        };
        let begun = std::time::Instant::now();
        self.core.run_frame(input, &mut self.raw);
        self.spent = begun.elapsed();
        self.shake[0] |= self.core.take_shake();
        if self.tick % 4 == 0 && set.bool("input.rumble_hit") {
            self.shake[1] |= self.guide.hit(self.core.as_ref());
        }
        if guided && self.tick % 4 == 0 {
            self.guide.update(self.core.as_ref(), &self.raw);
        } else if guided {
            self.guide.pace(self.core.as_ref());
        }
        std::mem::swap(&mut self.frame.audio, &mut self.raw.audio);
        let n = set.int("emu.run_ahead");
        if n > 0 {
            // On montre l'image que ces commandes produiront dans `n` images, puis on revient.
            self.save_dirty |= self.core.take_save_dirty();
            let state = self.core.save_state();
            (0..n).for_each(|_| self.core.run_frame(input, &mut self.ahead));
            let wide = self.widen(true);
            // Cet état vient d'être écrit par ce même cœur : il se recharge toujours.
            let ok = self.core.load_state(&state).is_ok();
            self.core.take_save_dirty();
            self.core.take_shake();
            if ok {
                self.picture.apply(if wide { &self.broad } else { &self.ahead }, &mut self.frame);
                return self.film(set);
            }
        }
        self.show();
        self.film(set);
    }

    /// Dessine la suite du décor autour de l'image. Faux si le jeu ne s'y prête pas en ce moment.
    fn widen(&mut self, ahead: bool) -> bool {
        let Some((size, relief)) = self.view else { self.large = false; return false };
        let screen = if ahead { &self.ahead } else { &self.raw };
        let Some(p) = self.guide.widen(self.core.as_ref(), screen, size, relief) else { self.large = false; return false };
        if p.width == 0 { return self.large && self.broad.width > 0 }
        self.large = true;
        (self.broad.width, self.broad.height) = (p.width, p.height);
        self.broad.pixels.clear();
        self.broad.pixels.extend_from_slice(p.rgba.as_chunks::<4>().0);
        true
    }

    fn film(&mut self, set: &Settings) {
        if !set.bool("emu.clip") { self.clip = None; return }
        // Une vidéo ne peut pas changer de taille en route : celle-ci garde l'image d'origine.
        let f = if self.large { &self.raw } else { &self.frame };
        if f.width * f.height == 0 { return }
        let aspect = crate::video::aspect(set, f) as f64 * f.height as f64 / f.width as f64;
        self.clip.get_or_insert_with(|| clip::Recorder::new(self.system.info.fps)).push((f.width, f.height), aspect, &f.pixels, &self.frame.audio, self.core.audio_rate());
    }
    /// Prépare la vidéo des dernières secondes ; la réponse arrive plus tard.
    pub fn clip(&self) -> Option<std::sync::mpsc::Receiver<Result<PathBuf, String>>> {
        Some(self.clip.as_ref()?.save(&crate::clock::dated(&self.screenshot_dir, &self.name, "mp4")))
    }

    fn show(&mut self) {
        let wide = self.widen(false);
        self.picture.apply(if wide { &self.broad } else { &self.raw }, &mut self.frame);
    }

    /// Reprend les réglages d'image, y compris pour l'image en cours.
    pub fn restyle(&mut self, s: &Settings) {
        let p = Picture::new(s);
        if p != self.picture {
            self.picture = p;
            if self.raw.width > 0 {
                self.show();
            }
        }
    }

    /// Secondes qu'on peut encore remonter.
    pub fn behind(&self, set: &Settings) -> f64 {
        self.past.len() as f64 * self.past.every(set.int("emu.rewind_step")) as f64 / self.core.fps()
    }

    /// Recule d'un coup. Faux si la mémoire ne va pas si loin : on revient alors au plus ancien point.
    pub fn jump_back(&mut self, seconds: u32, set: &Settings) -> bool {
        let want = (seconds as f64 * self.core.fps() / self.past.every(set.int("emu.rewind_step")) as f64).round() as usize;
        let far = want <= self.past.len();
        for _ in 1..want.min(self.past.len()) {
            self.past.pop();
        }
        self.step_back() && far
    }

    /// Recule d'un point. Faux quand il n'y a plus rien à rembobiner.
    pub fn step_back(&mut self) -> bool {
        let Some(s) = self.past.pop() else { return false };
        self.moments.jumped();
        self.journal.jumped();
        self.leaps += 1;
        self.guide.jumped();
        if self.core.load_state(&s).is_err() {
            return false;
        }
        self.core.run_frame(&Input::default(), &mut self.raw);
        self.frame.audio.clear();
        self.show();
        true
    }

    /// Écrit la sauvegarde de la cartouche si elle a changé.
    pub fn flush_save(&mut self) -> Result<(), String> {
        self.save_dirty |= self.core.take_save_dirty();
        if self.save_dirty && let Some(d) = self.core.save_ram() {
            // En cas d'échec, `save_dirty` reste vrai : on réessaiera.
            write_atomic(&self.save_path, &d).map_err(|e| format!("La sauvegarde du jeu n'a pas pu être écrite, nouvel essai dans un instant : {e}"))?;
        }
        self.save_dirty = false;
        Ok(())
    }

    pub fn screenshot(&self) -> Result<PathBuf, String> {
        let f = &self.frame;
        self.photo("", f.width as u32, f.height as u32, bytemuck::cast_slice(&f.pixels))
    }
    /// Range une image parmi les captures.
    pub fn photo(&self, kind: &str, w: u32, h: u32, rgba: &[u8]) -> Result<PathBuf, String> {
        std::fs::create_dir_all(&self.screenshot_dir).map_err(|e| e.to_string())?;
        let path = crate::clock::dated(&self.screenshot_dir, &format!("{}{kind}", self.name), "png");
        image::save_buffer(&path, rgba, w, h, image::ColorType::Rgba8)
            .map_err(|e| e.to_string())?;
        Ok(path)
    }

    fn state_path(&self, slot: &str) -> PathBuf {
        self.state_dir.join(format!("{}.{slot}.state", self.name))
    }
    pub fn save_state(&mut self, slot: &str) -> Result<(), String> {
        let d = self.core.save_state();
        let path = self.state_path(slot);
        if let Ok(n) = slot.parse() && let Ok(old) = std::fs::read(&path) {
            self.before_save = Some((n, old, std::fs::read(path.with_extension("png")).ok()));
        }
        write_atomic(&path, &d).map_err(|e| e.to_string())?;
        // Sans image, l'état reste bon : l'échec ne compte pas.
        let f = &self.frame;
        if slot == "auto" || slot.parse::<u32>().is_ok() {
            let _ = image::save_buffer(path.with_extension("png"), bytemuck::cast_slice(&f.pixels), f.width as u32, f.height as u32, image::ColorType::Rgba8);
        }
        if let Ok(n) = slot.parse::<u32>() {
            let seen = self.look(slot);
            if let Some(s) = self.slots.get_mut(n as usize) {
                *s = seen;
            }
        }
        Ok(())
    }
    pub fn erase_state(&mut self, slot: u32) -> Result<(), String> {
        let path = self.state_path(&slot.to_string());
        std::fs::remove_file(&path).map_err(|e| e.to_string())?;
        let _ = std::fs::remove_file(path.with_extension("png"));
        self.slots[slot as usize] = None;
        Ok(())
    }

    /// Retient le temps de jeu.
    pub fn keep_time(&mut self) {
        self.journal.save();
        if let Err(e) = write_atomic(&self.played_path, format!("{}\n", self.played as u64).as_bytes()) {
            crate::log(&format!("temps de jeu : {e}"));
        }
    }

    /// Garde la carte assemblée. L'écriture se fait à part : elle peut prendre un instant.
    pub fn keep_map(&mut self, wait: bool) {
        let Some(d) = self.guide.save() else { return };
        let path = self.map_path.clone();
        let t = std::thread::spawn(move || {
            if let Err(e) = write_atomic(&path, &pack(&d)) {
                crate::log(&format!("carte : {e}"));
            }
        });
        if wait {
            let _ = t.join();
        }
    }
    pub fn forget_map(&mut self) {
        // Les lieux vont changer de numéro : les repères n'auraient plus de sens.
        if let Err(e) = self.pins.clear() {
            crate::log(&e);
        }
        self.guide = companion::detect(self.core.as_ref(), &self.title, &if self.guess { self.cheats.hints() } else { vec![] });
        let _ = std::fs::remove_file(&self.map_path);
    }
    pub fn load_state(&mut self, slot: &str) -> Result<(), String> {
        let d = std::fs::read(self.state_path(slot)).map_err(|_| "aucune sauvegarde dans cet emplacement".to_string())?;
        let now = self.core.save_state();
        self.core.load_state(&d)?;
        self.before_load = Some(now);
        self.moments.jumped();
        self.journal.jumped();
        self.leaps += 1;
        self.guide.jumped();
        Ok(())
    }
    /// Un moment demandé par le joueur.
    pub fn keep_now(&mut self) {
        let f = &self.frame;
        let picture = companion::Picture { width: f.width, height: f.height, rgba: bytemuck::cast_slice(&f.pixels).to_vec() };
        self.moments.keep("Gardé par vous", self.core.save_state(), picture);
    }
    /// On repart de zéro : la partie quittée devient un moment, pour ne pas être perdue.
    pub fn keep_left(&mut self, slot: &str) {
        let path = self.state_path(slot);
        let Ok(d) = std::fs::read(&path) else { return };
        let Ok(i) = image::open(path.with_extension("png")).map(|i| i.to_rgba8()) else {
            return self.moments.keep("Partie précédente", d, companion::Picture { width: 1, height: 1, rgba: vec![40, 40, 60, 255] });
        };
        self.moments.keep("Partie précédente", d, companion::Picture { width: i.width() as usize, height: i.height() as usize, rgba: i.into_raw() });
    }
    /// Reprend le point le plus récent, quelle que soit la façon dont il a été gardé.
    pub fn load_last(&mut self) -> Result<(), String> {
        let states = (0..10).map(|n| n.to_string()).chain(["auto".into()]).chain(BACKUPS.map(String::from));
        let state = states.filter_map(|n| Some((std::fs::metadata(self.state_path(&n)).ok()?.modified().ok()?, n))).max();
        let moment = self.moments.list.last().map(|m| (std::time::UNIX_EPOCH + std::time::Duration::from_millis(m.id), m.id));
        match (state, moment) {
            (Some((t, n)), m) if m.is_none_or(|m| m.0 <= t) => self.load_state(&n),
            (_, Some(m)) => self.load_moment(m.1),
            _ => Err("aucune partie à reprendre pour ce jeu".into()),
        }
    }
    /// Revient à un moment gardé automatiquement.
    pub fn load_moment(&mut self, id: u64) -> Result<(), String> {
        let d = self.moments.state(id)?;
        let now = self.core.save_state();
        self.core.load_state(&d)?;
        self.before_load = Some(now);
        self.moments.jumped();
        self.journal.jumped();
        self.leaps += 1;
        self.guide.jumped();
        Ok(())
    }
    /// Garde un point de retour si c'est le moment.
    /// Tient le journal. Rend le score s'il bat le record.
    pub fn note(&mut self) -> Option<u64> {
        self.journal.watch(self.tick, self.system.info.fps.round() as u32, self.guide.status(), self.active)
    }
    pub fn remember(&mut self) {
        let core = &mut self.core;
        self.moments.watch(self.tick, self.system.info.fps.round() as u32, self.guide.status(), &self.frame, &mut || core.save_state());
    }

    /// Revient à la partie d'avant le dernier chargement. Une seconde fois : l'inverse.
    pub fn undo_load(&mut self) -> Result<(), String> {
        let Some(d) = self.before_load.take() else { return Ok(()) };
        self.before_load = Some(self.core.save_state());
        self.moments.jumped();
        self.journal.jumped();
        self.leaps += 1;
        self.guide.jumped();
        self.core.load_state(&d)
    }
    pub fn can_undo(&self) -> (bool, Option<u32>) {
        (self.before_load.is_some(), self.before_save.as_ref().map(|b| b.0))
    }
    /// Remet l'état que la dernière sauvegarde a écrasé.
    pub fn undo_save(&mut self) -> Result<(), String> {
        let Some((n, d, png)) = self.before_save.take() else { return Ok(()) };
        let path = self.state_path(&n.to_string());
        write_atomic(&path, &d).map_err(|e| e.to_string())?;
        let small = path.with_extension("png");
        let _ = match png { Some(p) => std::fs::write(&small, p), None => std::fs::remove_file(&small) };
        self.slots[n as usize] = self.look(&n.to_string());
        Ok(())
    }

    /// État de secours, écrit à part pour ne pas ralentir le jeu.
    pub fn keep_backup(&mut self) {
        let (d, path, f) = (self.core.save_state(), self.state_path(BACKUP), &self.frame);
        let picture = (bytemuck::cast_slice::<_, u8>(&f.pixels).to_vec(), f.width as u32, f.height as u32);
        // La première de la partie ne doit pas effacer celle de la partie d'avant.
        let shift = !std::mem::replace(&mut self.backed, true) && path.exists();
        let old = BACKUPS.map(|n| self.state_path(n));
        if shift {
            self.backups.rotate_right(1);
        }
        self.backups[0] = Some(Slot { time: std::time::SystemTime::now(), picture: None });
        std::thread::spawn(move || {
            if shift {
                for i in [1, 0] {
                    for ext in ["state", "png"] {
                        let _ = std::fs::rename(old[i].with_extension(ext), old[i + 1].with_extension(ext));
                    }
                }
            }
            let r = write_atomic(&path, &d);
            if let Err(e) = r {
                crate::log(&format!("sauvegarde de secours : {e}"));
            }
            let _ = image::save_buffer(path.with_extension("png"), &picture.0, picture.1, picture.2, image::ColorType::Rgba8);
        });
    }
    /// D'où reprendre : l'état laissé en quittant, ou la copie de secours si elle est plus fraîche
    /// (l'application avait été fermée d'un coup). Jamais un état plus ancien que la sauvegarde
    /// du jeu : le recharger la ferait perdre.
    pub fn resume_from(&self) -> Option<&'static str> {
        let time = |p: &Path| std::fs::metadata(p).and_then(|m| m.modified()).ok();
        let (state, slot) = ["auto", BACKUP].into_iter().filter_map(|n| Some((time(&self.state_path(n))?, n))).max()?;
        time(&self.save_path).is_none_or(|save| state + std::time::Duration::from_secs(10) >= save).then_some(slot)
    }
}

pub fn pack(d: &[u8]) -> Vec<u8> {
    use std::io::Write;
    let mut z = flate2::write::DeflateEncoder::new(vec![], flate2::Compression::fast());
    // Écrire en mémoire n'échoue pas.
    z.write_all(d).and_then(|_| z.finish()).unwrap_or_default()
}
pub fn unpack(d: &[u8]) -> Option<Vec<u8>> {
    let mut v = vec![];
    flate2::read::DeflateDecoder::new(d).take(256 << 20).read_to_end(&mut v).ok()?;
    Some(v)
}

/// La sauvegarde d'un autre émulateur à côté du jeu, sous le même nom. Elle n'est jamais modifiée.
fn beside(rom: &Path) -> Option<Vec<u8>> {
    ["srm", "sav", "eep", "sra", "fla", "mcd", "mcr"].iter().map(|x| rom.with_extension(x)).find(|p| std::fs::metadata(p).is_ok_and(|m| m.len() < 4 << 20)).and_then(|p| std::fs::read(p).ok()).filter(|d| !d.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discs_of_a_game_share_its_name() {
        let s = |t| split_disc(t);
        assert_eq!(s("Final Fantasy VII (Disc 2)"), ("Final Fantasy VII".into(), Some(2)));
        assert_eq!(s("Chrono Cross (USA) (Disc 1) (Rev 1)"), ("Chrono Cross (USA) (Rev 1)".into(), Some(1)));
        assert_eq!(s("Jeu (CD 3 of 4)"), ("Jeu".into(), Some(3)));
        assert_eq!(s("Aventure (Disc)"), ("Aventure (Disc)".into(), None));
        assert_eq!(s("Gran Turismo 2 (Arcade Mode)").1, None);
    }

    #[test]
    fn a_disc_is_opened_without_being_read() {
        let dir = std::env::temp_dir().join(format!("multiemurust-disque-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let cue = dir.join("Jeu (Disc 1).cue");
        std::fs::write(&cue, "FILE \"piste 1.bin\" BINARY\n  TRACK 01 MODE2/2352\n    INDEX 01 00:00:00\n").unwrap();
        assert!(disc_files(&cue).err().unwrap().contains("piste 1.bin"));
        std::fs::write(dir.join("piste 1.bin"), [7; 10]).unwrap();
        let mut f = disc_files(&cue).unwrap();
        assert_eq!((f.len(), f[1].0.clone(), f[1].1.size()), (2, "piste 1.bin".into(), 10));
        // Laissé par un autre lancement : le fichier n'est plus ouvert, mais son adresse reste connue.
        let old = dir.join("Vieux.chd");
        std::fs::write(&old, format!("{STUB}\n0\ncontent://x/y\n5 Vieux.chd\n")).unwrap();
        assert_eq!(origin(&old).as_deref(), Some("content://x/y"));
        assert!(disc_files(&old).is_err() && origin(&cue).is_none());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_file_corrects_the_launcher() {
        let s = |id: &str| systems().find(|s| s.info.id == id);
        let id = |a: &str, b: &str| choose(s(a), s(b)).map(|s| s.info.id);
        assert_eq!([id("gg", "sms"), id("nes", "fds"), id("gbc", "gb"), id("md", "sms"), id("", "gg"), id("snes", "")], [Some("sms"), Some("fds"), Some("gbc"), Some("md"), Some("gg"), Some("snes")]);
    }

    #[test]
    fn rewind_returns_to_the_exact_past() {
        let root = std::env::temp_dir().join(format!("multiemurust-rewind-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        // Boucle Z80 qui compte en mémoire : inc a / ld (C000),a / jr -6
        let mut rom = vec![0; 0x8000];
        rom[..6].copy_from_slice(&[0x3C, 0x32, 0x00, 0xC0, 0x18, 0xFA]);
        let path = root.join("jeu.sms");
        std::fs::write(&path, rom).unwrap();
        let dirs = Dirs { root: root.clone() };
        let mut cfg = Config::load(&dirs).unwrap();
        let mut g = Game::open(&Launch { rom: Some(path), ..Default::default() }, &dirs, &mut cfg).unwrap();
        let mut s = cfg.effective();
        let mut past = vec![];
        for n in 0..30 {
            // L'avance des commandes ne doit rien changer au déroulement.
            s.0.insert("emu.run_ahead".into(), emu_core::Value::Int(n / 10));
            if n % 3 == 0 {
                g.core.run_frame(&Input::default(), &mut g.raw);
                past.push(g.core.save_state());
            }
            g.run(&Input::default(), &s, true);
        }
        while let Some(want) = past.pop() {
            assert!(g.step_back());
            // `step_back` rejoue une image : on compare avec le même départ.
            let shown = g.core.save_state();
            g.core.load_state(&want).unwrap();
            g.core.run_frame(&Input::default(), &mut g.raw);
            assert!(shown == g.core.save_state());
        }
        assert!(!g.step_back() && g.past.len() == 0);
        (0..600).for_each(|_| g.run(&Input::default(), &s, true));
        let full = g.behind(&s);
        assert!((9.0..11.0).contains(&full) && g.jump_back(3, &s) && g.behind(&s) < full - 2.5 && !g.jump_back(60, &s) && g.behind(&s) == 0.0);
        std::fs::remove_dir_all(root).unwrap();
    }

    /// Un jeu minuscule qui boucle sur place, ouvert depuis un dossier jetable.
    fn tiny(tag: &str) -> (Game, PathBuf) {
        let root = std::env::temp_dir().join(format!("multiemurust-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let mut rom = vec![0u8; 0x8000];
        // Compte sans fin en C000.
        rom[0x100..0x108].copy_from_slice(&[0x21, 0x00, 0xC0, 0x34, 0x18, 0xFD, 0, 0]);
        std::fs::write(root.join("petit.gb"), rom).unwrap();
        let dirs = Dirs { root: root.clone() };
        let mut cfg = Config::load(&dirs).unwrap();
        (Game::open(&Launch { rom: Some(root.join("petit.gb")), ..Default::default() }, &dirs, &mut cfg).unwrap(), root)
    }

    #[test]
    fn states_can_be_undone() {
        let (mut g, root) = tiny("annuler");
        let run = |g: &mut Game| {
            let mut f = Frame::default();
            (0..7).for_each(|_| g.core.run_frame(&Input::default(), &mut f));
            g.frame = Frame { width: 1, height: 1, pixels: vec![[0; 4]], ..Default::default() };
            g.core.save_state()
        };
        let a = run(&mut g);
        g.save_state("3").unwrap();
        let b = run(&mut g);
        assert_ne!(a, b);
        assert_eq!(g.can_undo(), (false, None));
        g.load_state("3").unwrap();
        assert_eq!(g.core.save_state(), a);
        g.undo_load().unwrap();
        assert_eq!(g.core.save_state(), b);
        // Écraser puis remettre l'ancien.
        g.save_state("3").unwrap();
        assert_eq!(g.can_undo().1, Some(3));
        g.undo_save().unwrap();
        g.load_state("3").unwrap();
        assert_eq!(g.core.save_state(), a);
        g.keep_backup();
        for _ in 0..100 {
            if g.state_path(BACKUP).exists() { break }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        g.load_state(BACKUP).unwrap();
        // Une nouvelle partie garde la sauvegarde de secours de la précédente.
        let first = std::fs::read(g.state_path(BACKUP)).unwrap();
        run(&mut g);
        g.backed = false;
        g.keep_backup();
        for _ in 0..100 {
            if g.state_path(BACKUPS[1]).exists() && g.state_path(BACKUP).exists() { break }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert_eq!(std::fs::read(g.state_path(BACKUPS[1])).unwrap(), first);
        assert!(g.backups[1].is_some());
        // Reprise : jamais avec un état plus ancien que la sauvegarde du jeu.
        // Fermée d'un coup, l'application n'a laissé que la copie de secours.
        assert_eq!(g.resume_from(), Some(BACKUP));
        g.save_state("auto").unwrap();
        assert_eq!(g.resume_from(), Some("auto"));
        std::fs::create_dir_all(g.save_path.parent().unwrap()).unwrap();
        let f = std::fs::File::create(&g.save_path).unwrap();
        f.set_modified(std::time::SystemTime::now() + std::time::Duration::from_secs(60)).unwrap();
        assert_eq!(g.resume_from(), None);
        drop(f);
        std::fs::remove_file(&g.save_path).unwrap();
        // Le temps de jeu se retrouve à la réouverture.
        g.played += 125.0;
        g.keep_time();
        let dirs = Dirs { root: root.clone() };
        let again = Game::open(&Launch { rom: Some(root.join("petit.gb")), ..Default::default() }, &dirs, &mut Config::load(&dirs).unwrap()).unwrap();
        assert_eq!(again.played, 125.0);
        drop(g);
        std::thread::sleep(std::time::Duration::from_millis(100));
        std::fs::remove_dir_all(root).unwrap();
    }
}
