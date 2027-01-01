//! L'application, commune à tous les systèmes. Sous Android, tout ce qui touche
//! à la ligne de commande est absent.
#![cfg_attr(target_os = "android", allow(dead_code))]

#[cfg(target_os = "android")]
pub mod android;
mod audio;
mod bezel;
mod shell;
mod clock;
mod cheats;
mod cheevos;
mod config;
mod covers;
mod frontend;
mod game;
mod input;
mod journal;
mod story;
mod keys;
mod lang;
mod launch;
mod library;
mod past;
mod mine;
mod moments;
mod options;
mod patch;
mod pins;
mod picture;
mod recents;
mod touch;
mod stats;
mod trade;
mod update;
mod ui;
mod video;
mod window;

use config::{Config, Dirs};
use game::Game;
use launch::Launch;
use std::path::PathBuf;

const HELP: &str = r#"multiemurust [options] [GAME]

  --system ID          the game's console (see --list-systems)
  --fullscreen         full screen
  --profile NAME       use a profile saved from the menu
  --state N            at start: 0 to 9, auto (where you left off), last (the most
                       recent point) or none (from the beginning)
  --shader, --bezel, --companion, --volume…  simple words (see --list-options)
  --tab NAME           companion tab: game, map, bag, moments, actions…
  --menu true          open the menu right away
  --KEY=VALUE          change a setting for this session, for example
                       --gb.palette=pocket --shader.preset=crt/crt-geom.slangp
  --set "KEY=V;KEY=V"  the same, several settings in a single field
  --cheat "CODE;CODE"  cheat codes for this session: Game Genie, Action Replay,
                       GameShark, or address:value
  --style NAME         ready-made picture: net, grand, pixels, tele, antenne, arcade,
                       poche, dessin
  --patch FILE         apply an IPS, UPS or BPS translation or patch
  --data-dir FOLDER    folder for settings and saves
  --list-systems       supported consoles and file extensions
  --list-settings ID   a console's settings, with possible and default values
  --list-profiles      saved profiles
  --list-options       simple words, values and setting of each
  --make-frontends FOLDER  write the console files for Cocoon and Daijishō

Without a window:
  --render FILE.png    save the final picture, shader and bezel included
  --frames N           number of frames to emulate first (60)
  --size WxH           picture size (1280x720)"#;

#[derive(Default)]
pub struct Args {
    launch: Launch,
    list_profiles: bool,
    frontends: Option<PathBuf>,
    data_dir: Option<PathBuf>,
    render: Option<PathBuf>,
    frames: u32,
    size: (u32, u32),
    /// Essai de l'interface : étapes, et taille du second écran.
    rehearse: Option<String>,
    low: (u32, u32),
}

fn parse() -> Result<Option<Args>, String> {
    let mut a = Args { frames: 60, size: (1280, 720), low: (768, 1024), ..Default::default() };
    let mut it = std::env::args_os().skip(1);
    while let Some(arg) = it.next() {
        let text = arg.to_string_lossy().to_string();
        let mut next = || it.next().ok_or(format!("valeur attendue après {text}"));
        let string = |v: std::ffi::OsString| v.to_string_lossy().to_string();
        match text.as_str() {
            "-h" | "--help" => {
                println!("{HELP}");
                return Ok(None);
            }
            "--fullscreen" => {
                a.launch.set("fullscreen", "true")?;
            }
            "--list-profiles" => a.list_profiles = true,
            "--make-frontends" => a.frontends = Some(next()?.into()),
            "--list-options" => {
                for (w, key, values, about) in launch::WORDS {
                    println!("{w}\t{key}\t{}\t{}", lang::tr(values), lang::tr(about));
                }
                return Ok(None);
            }
            "--data-dir" => a.data_dir = Some(next()?.into()),
            "--render" => a.render = Some(next()?.into()),
            "--frames" => a.frames = string(next()?).parse().map_err(|_| "--frames attend un nombre")?,
            "--size" => {
                let v = string(next()?);
                a.size = v.split_once('x').and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)))
                    .filter(|(w, h)| (1..=8192).contains(w) && (1..=8192).contains(h)).ok_or("--size attend LxH")?;
            }
            // Pour les essais, absents de l'aide.
            "--low" => {
                let v = string(next()?);
                a.low = v.split_once('x').and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?))).ok_or("--low attend LxH")?;
            }
            "--rehearse" => a.rehearse = Some(string(next()?)),
            // Pour les essais : un fichier texte, un shader par ligne.
            "--check-shaders" => {
                let list = std::fs::read_to_string(next()?).map_err(|e| e.to_string())?;
                video::check_shaders(&list.lines().map(PathBuf::from).collect::<Vec<_>>())?;
                return Ok(None);
            }
            "--list-systems" => {
                for s in game::systems() {
                    println!("{}\t{}\t{}", s.info.id, s.info.name, s.info.extensions.join(","));
                }
                return Ok(None);
            }
            "--list-settings" => {
                let id = string(next()?);
                let s = game::systems().find(|s| s.info.id == id).ok_or(format!("console inconnue : {id}"))?;
                for d in options::OPTIONS.iter().chain(s.info.settings) {
                    println!("{}\t{}\t{}", d.key, lang::tr(d.label), d.kind.describe());
                }
                return Ok(None);
            }
            t if t.starts_with("--") => {
                let (name, value) = match t[2..].split_once('=') {
                    Some((n, v)) => (n.to_string(), v.to_string()),
                    None => (t[2..].to_string(), string(next()?)),
                };
                if !a.launch.set(&name, &value)? {
                    return Err(format!("option inconnue : --{name}"));
                }
            }
            // Gardé tel quel : un nom de fichier n'est pas toujours de l'Unicode valide.
            _ => a.launch.rom = Some(arg.into()),
        }
    }
    Ok(Some(a))
}

fn render(a: &Args, dirs: &Dirs, mut cfg: Config, out: &std::path::Path) -> Result<(), String> {
    if a.launch.rom.is_none() {
        return Err("--render demande un jeu".into());
    }
    let mut game = Game::open(&a.launch, dirs, &mut cfg)?;
    let (w, h) = a.size;
    let mut off = video::Offscreen::new(w, h)?;
    let s = cfg.effective();
    off.renderer.sync_shader(&off.gpu, &s, &dirs.sub("shaders"), &Default::default(), true)?;
    for i in 0..a.frames {
        game.run(&Default::default(), &s, false);
        // Les shaders à mémoire ont besoin de quelques images pour se stabiliser.
        if i + 8 >= a.frames {
            let aspect = video::aspect(&s, &game.frame);
            // La vue élargie remplit l'écran : pas de bordure, même pendant les combats.
                let src = if game.large { bezel::Source::None } else { bezel::choose(&s, &dirs.sub("bezels"), game.system.info.id, &game.name) };
            off.renderer.sync_bezel(&off.gpu, src, w, h, aspect)?;
            off.draw(&game.frame, aspect, &s)?;
        }
    }
    off.save(out)
}

fn run() -> Result<(), String> {
    let Some(a) = parse()? else { return Ok(()) };
    let dirs = Dirs::find(a.data_dir.clone());
    log_panics(dirs.root.clone());
    let mut cfg = Config::load(&dirs)?;
    if a.list_profiles {
        cfg.profiles().iter().for_each(|p| println!("{p}"));
        return Ok(());
    }
    if let Some(dir) = &a.frontends {
        println!("{} files written to {}", frontend::write(dir, &cfg.profiles())?, dir.display());
        return Ok(());
    }
    // Un profil peut servir même sans jeu : il règle alors la fenêtre et le menu.
    if a.launch.rom.is_none() {
        cfg.use_profile(a.launch.profile.as_deref())?;
        a.launch.set.iter().try_for_each(|t| cfg.force(t))?;
    }
    if let Some(out) = a.render.clone() {
        return render(&a, &dirs, cfg, &out);
    }
    if let Some(steps) = a.rehearse.clone() {
        let low = a.low;
        return window::rehearse(a, dirs, cfg, &steps, low);
    }
    #[cfg(not(target_os = "android"))]
    return window::run(a, dirs, cfg);
    #[cfg(target_os = "android")]
    Err("lancement par android_main".into())
}

/// Rattache la sortie texte au terminal appelant. Faux s'il n'y en a pas.
#[cfg(windows)]
fn attach_console() -> bool {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn AttachConsole(pid: u32) -> i32;
    }
    const PARENT: u32 = u32::MAX;
    // SAFETY : fonction sans pointeur ; un échec signifie seulement « pas de terminal ».
    unsafe { AttachConsole(PARENT) != 0 }
}
#[cfg(not(windows))]
fn attach_console() -> bool {
    use std::io::IsTerminal;
    std::io::stderr().is_terminal()
}

/// Message pour qui dépanne : le terminal, ou `adb logcat` sous Android.
pub(crate) fn log(text: &str) {
    #[cfg(target_os = "android")]
    android::log(text);
    #[cfg(not(target_os = "android"))]
    eprintln!("multiemurust : {text}");
}

/// Garde une trace des plantages : sans terminal, le message serait perdu.
fn log_panics(dir: PathBuf) {
    let usual = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        use std::io::Write;
        usual(info);
        let when = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let _ = std::fs::create_dir_all(&dir);
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("crash.txt")) {
            let _ = writeln!(f, "--- MultiEmuRust {}, date Unix {when}\n{info}\n{}", env!("CARGO_PKG_VERSION"), std::backtrace::Backtrace::force_capture());
        }
    }));
}

#[cfg(not(target_os = "android"))]
pub fn main() {
    let console = attach_console();
    let r = std::panic::catch_unwind(run).unwrap_or_else(|_| Err("Erreur interne. Les détails sont dans crash.txt, à côté des réglages.".into()));
    if let Err(e) = r {
        log(&e);
        // Lancé d'un double-clic ou par un frontend, l'erreur serait invisible.
        if !console && !std::env::args().any(|a| a == "--render" || a.starts_with("--list")) {
            rfd::MessageDialog::new().set_title("MultiEmuRust").set_description(&*lang::tr(&e)).set_level(rfd::MessageLevel::Error).show();
        }
        std::process::exit(1);
    }
}
