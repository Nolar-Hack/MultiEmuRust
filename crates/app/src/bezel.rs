//! Bordures autour de l'image : fichiers de l'utilisateur ou dessin intégré.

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
}

#[derive(Clone, PartialEq, Debug)]
pub enum Source { None, Builtin(Style), File(PathBuf) }

/// Aspect de la bordure dessinée.
#[derive(Clone, PartialEq, Debug)]
pub struct Style { body: [f32; 3], lens: [f32; 3], led: Option<[f32; 3]>, wood: bool, size: f32 }

impl Style {
    fn new(s: &Settings, system: &str) -> Self {
        let (mut body, mut lens, led) = palette(system);
        let name = s.text("bezel.style");
        match name {
            "dark" => (body, lens) = ([0.085, 0.087, 0.095], [0.03, 0.03, 0.035]),
            "light" => (body, lens) = ([0.86, 0.86, 0.85], [0.16, 0.16, 0.18]),
            "wood" => (body, lens) = ([0.36, 0.20, 0.10], [0.05, 0.045, 0.04]),
            "color" => (body, lens) = (s.color("bezel.color").map(|v| v as f32 / 255.0), [0.06, 0.06, 0.07]),
            _ => {}
        }
        Self { body, lens, led: s.bool("bezel.led").then_some(led), wood: name == "wood", size: s.int("bezel.size") as f32 / 100.0 }
    }
}

pub fn choose(s: &Settings, dir: &Path, system: &str, game: &str) -> Source {
    match s.text("bezel.mode") {
        "none" => Source::None,
        "builtin" => Source::Builtin(Style::new(s, system)),
        "file" if !s.text("bezel.file").is_empty() => Source::File(s.text("bezel.file").into()),
        "file" => Source::None,
        _ => [dir.join(system).join(format!("{game}.png")), dir.join(format!("{system}.png"))]
            .into_iter().find(|p| p.exists()).map_or_else(|| Source::Builtin(Style::new(s, system)), Source::File),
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
    Ok(Bezel { width, height, rgba, hole })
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

/// Couleurs de coque, d'entourage d'écran et de voyant, par console.
fn palette(system: &str) -> ([f32; 3], [f32; 3], [f32; 3]) {
    match system {
        "gb" => ([0.76, 0.75, 0.72], [0.35, 0.36, 0.42], [0.85, 0.12, 0.15]),
        "gbc" => ([0.42, 0.25, 0.62], [0.10, 0.10, 0.12], [0.95, 0.25, 0.20]),
        "sms" => ([0.13, 0.13, 0.14], [0.07, 0.07, 0.08], [0.90, 0.12, 0.12]),
        "gg" => ([0.17, 0.18, 0.20], [0.06, 0.06, 0.07], [0.90, 0.20, 0.15]),
        "nes" => ([0.72, 0.71, 0.69], [0.12, 0.12, 0.13], [0.86, 0.12, 0.14]),
        "fds" => ([0.62, 0.11, 0.14], [0.13, 0.09, 0.08], [0.93, 0.80, 0.52]),
        "snes" => ([0.70, 0.69, 0.73], [0.20, 0.19, 0.24], [0.52, 0.40, 0.85]),
        "gba" => ([0.24, 0.22, 0.46], [0.07, 0.07, 0.09], [0.35, 0.85, 0.40]),
        "md" => ([0.08, 0.08, 0.09], [0.04, 0.04, 0.05], [0.95, 0.15, 0.12]),
        _ => ([0.16, 0.17, 0.19], [0.05, 0.05, 0.06], [0.30, 0.75, 0.95]),
    }
}

/// Distance signée à un rectangle aux coins arrondis.
fn rounded(px: f32, py: f32, r: Rect, radius: f32) -> f32 {
    let qx = (px - (r.x + r.w / 2.0)).abs() - r.w / 2.0 + radius;
    let qy = (py - (r.y + r.h / 2.0)).abs() - r.h / 2.0 + radius;
    qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - radius
}

/// Dessine une coque sobre à la taille de la fenêtre, donc toujours nette.
pub fn builtin(st: &Style, width: u32, height: u32, aspect: f32) -> Bezel {
    let Style { body, lens, led, wood, size } = st.clone();
    let (w, h) = (width as f32, height as f32);
    let sh = (h * size).min(w * size / aspect).floor();
    let sw = (sh * aspect).floor();
    let hole = Rect { x: ((w - sw) / 2.0).floor(), y: ((h - sh) / 2.0).floor(), w: sw, h: sh };
    let u = sh / 100.0;
    let grow = |r: Rect, x: f32, y: f32| Rect { x: r.x - x, y: r.y - y, w: r.w + 2.0 * x, h: r.h + 2.0 * y };
    let frame = grow(hole, 11.0 * u, 5.0 * u);
    let (lx, ly) = (frame.x + 5.0 * u, hole.y + hole.h * 0.36);
    let mix = |a: [f32; 3], b: [f32; 3], t: f32| std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t);
    let mut rgba = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
            // Lumière venant du haut, avec un grain très léger de plastique.
            let grain = ((x.wrapping_mul(374761393) ^ y.wrapping_mul(668265263)).wrapping_mul(1274126177) >> 24) as f32 / 255.0;
            let light = 1.06 - 0.16 * py / h + (grain - 0.5) * 0.012;
            let mut c: [f32; 3] = body.map(|v| v * light);
            if wood {
                // Veines : des lignes horizontales qui ondulent lentement.
                let v = py / h * 26.0 + (px / h * 1.7).sin() * 0.9 + (px / h * 5.3 + py / h * 3.0).sin() * 0.25;
                let ring = (v * 2.1).sin() * 0.5 + (v * 6.7 + 1.3).sin() * 0.25;
                c = c.map(|k| k * (1.0 + 0.20 * ring));
            }
            let d = rounded(px, py, frame, 5.0 * u);
            // Ombre et arête autour de l'entourage de l'écran.
            c = mix(c, [0.0; 3], (0.30 * (1.0 - d / (3.0 * u))).clamp(0.0, 0.30));
            c = mix(c, lens.map(|v| v * (1.08 - 0.16 * py / h)), (0.5 - d).clamp(0.0, 1.0));
            let inner = rounded(px, py, grow(hole, 1.2 * u, 1.2 * u), 1.5 * u);
            c = mix(c, [0.01; 3], (0.5 - inner).clamp(0.0, 1.0));
            let ld = (px - lx).hypot(py - ly);
            if let Some(led) = led {
                c = mix(c, led, (0.35 * (1.0 - ld / (3.5 * u))).clamp(0.0, 0.35));
                c = mix(c, led.map(|v| (v * 1.1).min(1.0)), (1.1 * u - ld + 0.5).clamp(0.0, 1.0));
            }
            let a = (rounded(px, py, hole, 0.8 * u) + 0.5).clamp(0.0, 1.0);
            rgba.extend(c.map(|v| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8));
            rgba.push((a * 255.0) as u8);
        }
    }
    Bezel { width, height, rgba, hole }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hole_is_found_in_builtin() {
        let s = Settings::with_defaults(crate::options::OPTIONS);
        let b = builtin(&Style::new(&s, "gb"), 640, 360, 10.0 / 9.0);
        let h = find_hole(&b.rgba, 640, 360).unwrap();
        for (a, b) in [(h.x, b.hole.x), (h.y, b.hole.y), (h.w, b.hole.w), (h.h, b.hole.h)] {
            assert!((a - b).abs() <= 1.0, "{a} {b}");
        }
        assert!(find_hole(&vec![255; 64 * 64 * 4], 64, 64).is_none());
    }

    #[test]
    fn retroarch_overlay_leads_to_its_image() {
        let dir = std::env::temp_dir().join(format!("multirust-overlay-{}", std::process::id()));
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
