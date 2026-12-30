//! Bordures autour de l'image : fichiers de l'utilisateur ou dessin intégré.

use crate::shell::{self, Scene};
use emu_core::Settings;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Rect { pub x: f32, pub y: f32, pub w: f32, pub h: f32 }

pub struct Bezel {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    /// Emplacement de l'écran, en pixels de l'image.
    pub hole: Rect,
    /// Largeur du bord qui reflète le jeu, en pixels. Zéro : aucun reflet.
    pub band: f32,
}

#[derive(Clone, PartialEq, Debug)]
pub enum Source { None, Builtin(Style), File(PathBuf) }

/// Aspect de la bordure dessinée.
#[derive(Clone, PartialEq, Debug)]
pub struct Style { scene: Scene, led: bool, pad: bool, reflect: bool, size: f32 }

impl Style {
    fn new(s: &Settings, system: &str, game: &str) -> Self {
        let plain = |body, wood| Scene::Plain { body, wood };
        let scene = match s.text("bezel.style") {
            "dark" => plain([0.085, 0.087, 0.095], false),
            "light" => plain([0.86, 0.86, 0.85], false),
            "wood" => plain([0.36, 0.20, 0.10], true),
            "color" => plain(s.color("bezel.color").map(|v| v as f32 / 255.0), false),
            _ => Scene::Console(twin(s.text("bezel.version"), system, game).into(), COATS.iter().find(|c| c.0 == s.text("bezel.shell")).map(|c| shell::hex(c.1))),
        };
        Self { scene, led: s.bool("bezel.led"), pad: s.bool("bezel.pad"), reflect: s.bool("bezel.reflect"), size: s.int("bezel.size") as f32 / 100.0 }
    }
}

/// Couleurs de coque proposées.
const COATS: &[(&str, u32)] = &[("white", 0xE4E4E2), ("black", 0x1E1E22), ("red", 0xB3222E), ("blue", 0x2B62B8), ("green", 0x2F8A57), ("yellow", 0xE3B52A), ("pink", 0xE58AAE), ("purple", 0x6A3FA6)];

/// Au Japon, la NES et la Super Nintendo avaient une autre allure et un autre nom.
fn twin<'a>(version: &str, system: &'a str, game: &str) -> &'a str {
    let japan = version == "japan" || version == "auto" && ["(Japan)", "(J)", "(JP)", "[J]"].iter().any(|t| game.contains(t));
    match system { "nes" if japan => "famicom", "snes" if japan => "sfc", _ => system }
}

pub fn choose(s: &Settings, dir: &Path, system: &str, game: &str) -> Source {
    match s.text("bezel.mode") {
        "none" => Source::None,
        "builtin" => Source::Builtin(Style::new(s, system, game)),
        "file" if !s.text("bezel.file").is_empty() => Source::File(s.text("bezel.file").into()),
        "file" => Source::None,
        _ => [dir.join(system).join(format!("{game}.png")), dir.join(format!("{system}.png"))]
            .into_iter().find(|p| p.exists()).map_or_else(|| Source::Builtin(Style::new(s, system, game)), Source::File),
    }
}

/// Image annoncée par une bordure RetroArch, et l'emplacement de l'écran s'il est donné.
fn overlay(path: &Path) -> Result<PathBuf, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("bordure {} : {e}", path.display()))?;
    let get = |key: &str| text.lines().find_map(|l| {
        let (k, v) = l.split_once('=')?;
        (k.trim() == key).then(|| v.split('#').next().unwrap_or("").trim().trim_matches('"').to_string())
    });
    // Une bordure RetroArch s'atteint par `input_overlay` depuis un fichier de réglages, ou directement.
    let next = get("overlay0_overlay").or_else(|| get("input_overlay")).ok_or(format!("bordure {} : aucune image indiquée", path.display()))?;
    Ok(path.parent().unwrap_or(Path::new("")).join(next.replace('\\', "/").trim_start_matches(":/")))
}

pub fn load(path: &Path) -> Result<Bezel, String> {
    let cfg = |p: &Path| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("cfg"));
    let mut path = path.to_path_buf();
    for _ in 0..3 {
        if cfg(&path) {
            path = overlay(&path)?;
        }
    }
    let path = path.as_path();
    let img = image::open(path).map_err(|e| format!("bezel {} : {e}", path.display()))?.to_rgba8();
    let (width, height) = img.dimensions();
    let rgba = img.into_raw();
    let hole = find_hole(&rgba, width as usize, height as usize)
        .ok_or(format!("bezel {} : aucune zone transparente pour l'écran", path.display()))?;
    Ok(Bezel { width, height, rgba, hole, band: 0.0 })
}

/// Part du point transparent le plus proche du centre et s'étend dans les
/// quatre directions. Les bords d'image transparents ne sont donc pas pris
/// pour l'écran, ni les coins arrondis pour un écran plus petit.
fn find_hole(rgba: &[u8], w: usize, h: usize) -> Option<Rect> {
    let clear = |x: usize, y: usize| rgba[(y * w + x) * 4 + 3] < 128;
    let (cx, cy) = (w / 2, h / 2);
    let (x, y) = (0..w.max(h) / 2).step_by(4).find_map(|d| {
        [(cx, cy), (cx + d, cy), (cx.wrapping_sub(d), cy), (cx, cy + d), (cx, cy.wrapping_sub(d))]
            .into_iter().find(|&(x, y)| x < w && y < h && clear(x, y))
    })?;
    let left = (0..=x).rev().take_while(|&i| clear(i, y)).last()?;
    let right = (x..w).take_while(|&i| clear(i, y)).last()?;
    let mid = (left + right) / 2;
    let top = (0..=y).rev().take_while(|&i| clear(mid, i)).last()?;
    let bottom = (y..h).take_while(|&i| clear(mid, i)).last()?;
    let r = Rect { x: left as f32, y: top as f32, w: (right - left + 1) as f32, h: (bottom - top + 1) as f32 };
    (r.w >= 16.0 && r.h >= 16.0).then_some(r)
}

/// Dessine la coque à la taille de la fenêtre, donc toujours nette.
pub fn builtin(st: &Style, width: u32, height: u32, aspect: f32) -> Bezel {
    let shell::Shell { rgba, hole, band } = shell::draw(&st.scene, st.led, st.pad, st.size, width, height, aspect);
    Bezel { width, height, rgba, hole, band: if st.reflect { band } else { 0.0 } }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hole_is_found_in_builtin() {
        let s = Settings::with_defaults(crate::options::OPTIONS);
        for id in ["gb", "gba", "md", "inconnue"] {
            let b = builtin(&Style::new(&s, id, ""), 640, 360, 10.0 / 9.0);
            // Le bord qui reflète est à demi transparent : seul l'écran l'est tout à fait.
            let solid: Vec<u8> = b.rgba.chunks(4).flat_map(|c| [0, 0, 0, if c[3] > 40 { 255 } else { 0 }]).collect();
            let h = find_hole(&solid, 640, 360).unwrap();
            for (a, b) in [(h.x, b.hole.x), (h.y, b.hole.y), (h.w, b.hole.w), (h.h, b.hole.h)] {
                assert!((a - b).abs() <= 1.0, "{id} {a} {b}");
            }
        }
        assert!(find_hole(&vec![255; 64 * 64 * 4], 64, 64).is_none());
    }

    /// Aucune taille de fenêtre, même étrange, ne doit faire planter le dessin.
    #[test]
    fn any_window_gets_a_shell() {
        let mut s = Settings::with_defaults(crate::options::OPTIONS);
        for size in [50, 84, 98] {
            s.0.insert("bezel.size".into(), emu_core::Value::Int(size));
            s.0.insert("bezel.pad".into(), emu_core::Value::Bool(size != 50));
            for id in ["gb", "gbc", "gba", "gg", "nes", "famicom", "fds", "snes", "sfc", "sms", "md", "psx", "n64", "psp"] {
                for (w, h) in [(320, 240), (240, 400), (700, 90), (16, 16), (1, 1)] {
                    for aspect in [4.0 / 3.0, 10.0 / 9.0, 3.0] {
                        assert_eq!(builtin(&Style::new(&s, id, ""), w, h, aspect).rgba.len(), (w * h * 4) as usize);
                    }
                }
            }
        }
    }

    #[test]
    fn japanese_games_get_their_console() {
        assert_eq!(twin("auto", "nes", "Kirby (Japan)"), "famicom");
        assert_eq!(twin("auto", "snes", "Kirby (Europe)"), "snes");
        assert_eq!(twin("japan", "snes", "Kirby"), "sfc");
        assert_eq!(twin("west", "nes", "Kirby (Japan)"), "nes");
        assert_eq!(twin("japan", "md", "Sonic"), "md");
        // Chaque couleur du menu doit exister ici, sauf celle d'origine.
        let d = crate::options::OPTIONS.iter().find(|d| d.key == "bezel.shell").unwrap();
        let emu_core::Kind::Choice(list) = d.kind else { panic!() };
        assert!(list.iter().skip(1).map(|c| c.0).eq(COATS.iter().map(|c| c.0)));
    }

    /// Pour regarder le résultat : une image par console dans le dossier donné.
    #[test]
    #[ignore]
    fn sheet() {
        let mut s = Settings::with_defaults(crate::options::OPTIONS);
        s.0.insert("bezel.shell".into(), emu_core::Value::Text(std::env::var("COQUE").unwrap_or("origin".into())));
        s.0.insert("bezel.pad".into(), emu_core::Value::Bool(std::env::var("SANS_MANETTE").is_err()));
        for (id, aspect) in [("famicom", 4.0 / 3.0), ("sfc", 4.0 / 3.0), ("gb", 10.0 / 9.0), ("gbc", 10.0 / 9.0), ("gba", 1.5), ("gg", 4.0 / 3.0), ("nes", 4.0 / 3.0), ("fds", 4.0 / 3.0), ("snes", 4.0 / 3.0), ("sms", 4.0 / 3.0), ("md", 4.0 / 3.0), ("psx", 4.0 / 3.0), ("n64", 4.0 / 3.0), ("psp", 480.0 / 272.0)] {
            let since = std::time::Instant::now();
            let mut b = builtin(&Style::new(&s, id, ""), 1920, 1080, aspect);
            println!("{id} {:?}", since.elapsed());
            b.rgba.chunks_mut(4).for_each(|c| { let a = c[3] as u32; (0..3).for_each(|i| c[i] = ((c[i] as u32 * a + [70, 110, 150][i] * (255 - a)) / 255) as u8); c[3] = 255; });
            image::save_buffer(format!("coque-{id}.png"), &b.rgba, 1920, 1080, image::ColorType::Rgba8).unwrap();
        }
    }

    #[test]
    fn retroarch_overlay_leads_to_its_image() {
        let dir = std::env::temp_dir().join(format!("multiemurust-overlay-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("img")).unwrap();
        let px: Vec<u8> = (0..64 * 48).flat_map(|i| [9, 9, 9, if (16..48).contains(&(i % 64)) && (8..40).contains(&(i / 64)) { 0 } else { 255 }]).collect();
        image::save_buffer(dir.join("img/tele.png"), &px, 64, 48, image::ColorType::Rgba8).unwrap();
        std::fs::write(dir.join("a.cfg"), "overlays = 1\noverlay0_overlay = \"img/tele.png\"\noverlay0_full_screen = true\n").unwrap();
        std::fs::write(dir.join("jeu.cfg"), "input_overlay = \"a.cfg\"\n").unwrap();
        assert_eq!(load(&dir.join("jeu.cfg")).unwrap().hole, Rect { x: 16.0, y: 8.0, w: 32.0, h: 32.0 });
        std::fs::write(dir.join("vide.cfg"), "overlays = 0").unwrap();
        assert!(load(&dir.join("vide.cfg")).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
