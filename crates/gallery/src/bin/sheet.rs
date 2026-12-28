//! Planche d'images : `sheet SORTIE.png COLONNES LxH image…`
use image::imageops::{FilterType, overlay, resize};

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let cols: u32 = a[1].parse().unwrap();
    let (cw, ch) = a[2].split_once('x').map(|(w, h)| (w.parse::<u32>().unwrap(), h.parse::<u32>().unwrap())).unwrap();
    let files = &a[3..];
    let mut s = image::RgbaImage::from_pixel(cw * cols, ch * (files.len() as u32).div_ceil(cols), image::Rgba([60, 0, 60, 255]));
    for (i, f) in files.iter().enumerate() {
        let Ok(m) = image::open(f) else { continue };
        let m = m.to_rgba8();
        let k = (cw as f32 / m.width() as f32).min(ch as f32 / m.height() as f32);
        let filter = if k >= 1.0 { FilterType::Nearest } else { FilterType::Triangle };
        let m = resize(&m, ((m.width() as f32 * k) as u32).max(1), ((m.height() as f32 * k) as u32).max(1), filter);
        overlay(&mut s, &m, (i as u32 % cols * cw) as i64, (i as u32 / cols * ch) as i64);
    }
    s.save(&a[0]).unwrap();
}
