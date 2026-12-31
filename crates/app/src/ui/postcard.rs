//! Carte souvenir : une image à partager, avec le jeu, l'équipe et ce qui s'est passé.

use super::dash::{card, event_icon, event_name, event_text, fact_icon, grouped};
use super::{Canvas, Images, Look, body, bold, icon, icons, label, mix, picture_rounded, title};
use crate::game::Game;
use crate::video::Gpu;
use egui::{Align2, Color32, Rect, Stroke, StrokeKind, pos2, vec2};

const SIZE: (u32, u32) = (1280, 720);

/// Largeur, hauteur et points de la carte.
pub fn make(gpu: &Gpu, look: Look, g: &Game, aspect: f32) -> Result<(u32, u32, Vec<u8>), String> {
    if g.frame.pixels.is_empty() { return Err("Le jeu n'a encore rien affiché".into()) }
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let target = gpu.texture(SIZE.0, SIZE.1, format);
    let view = target.create_view(&Default::default());
    let (mut canvas, mut images) = (Canvas::new(gpu, format), Images::default());
    // Le premier passage prépare les polices et les images.
    for _ in 0..2 {
        let mut enc = gpu.device.create_command_encoder(&Default::default());
        let drawn = canvas.run(gpu, SIZE, 1.0, |ui| paint(ui, look, g, aspect, &mut images));
        let mut cmds = canvas.paint(gpu, &mut enc, &view, &drawn, Some(mix(look.panel, look.accent, 0.10)));
        cmds.push(enc.finish());
        gpu.queue.submit(cmds);
        canvas.finish(drawn);
    }
    Ok((SIZE.0, SIZE.1, gpu.download(&target)?))
}

fn paint(ui: &mut egui::Ui, look: Look, g: &Game, aspect: f32, images: &mut Images) {
    let p = ui.painter().clone();
    let s = g.guide.status();
    let story = &g.journal.story.events;
    let facts: Vec<_> = s.facts.iter().filter(|f| !f.value.is_empty()).collect();
    let alone = s.team.is_empty() && facts.is_empty() && story.is_empty();

    // Le jeu : grand à gauche, ou au milieu s'il n'y a rien à dire de plus.
    let room = if alone { Rect::from_min_size(pos2(40.0, 36.0), vec2(1200.0, 560.0)) } else { Rect::from_min_size(pos2(40.0, 36.0), vec2(760.0, 560.0)) };
    let fit = if room.width() / room.height() > aspect { vec2(room.height() * aspect, room.height()) } else { vec2(room.width(), room.width() / aspect) };
    let place = Rect::from_center_size(room.center(), fit);
    let f = &g.frame;
    let small = fit.y / f.height as f32 >= 1.5;
    let t = images.get(ui.ctx(), "jeu", g.tick as u64, small, || (f.width, f.height, f.pixels.iter().flat_map(|c| [c[0], c[1], c[2], 255]).collect()));
    p.rect_filled(place.expand(8.0).translate(vec2(0.0, 6.0)), 26.0, Color32::from_black_alpha(90));
    picture_rounded(&p, &t, place, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), 18);
    p.rect_stroke(place, 18.0, Stroke::new(3.0, look.accent), StrokeKind::Outside);

    // Le nom, la console et le temps passé.
    label(&p, pos2(40.0, 638.0), Align2::LEFT_CENTER, &super::start::clean(&g.name), title(34.0), look.text, 940.0);
    let x = 66.0 + label(&p, pos2(40.0, 676.0), Align2::LEFT_CENTER, g.system.info.name, body(19.0), look.dim, 400.0);
    p.text(pos2(x + 10.0, 676.0), Align2::CENTER_CENTER, icon::CLOCK, icons(20.0), look.accent);
    label(&p, pos2(x + 28.0, 676.0), Align2::LEFT_CENTER, &super::span(g.played as u64), bold(19.0), look.text, 200.0);
    p.text(pos2(1240.0, 676.0), Align2::RIGHT_CENTER, "MultiEmuRust", bold(18.0), look.dim);
    if alone { return }

    let (left, w, end) = (840.0, 400.0, 600.0);
    // Sans équipe, les relevés prennent toute la largeur, au milieu.
    let (cols, tall) = if s.team.is_empty() && facts.len() <= 5 { (1, 80.0) } else { (2, 60.0) };
    let lines = facts.len().div_ceil(cols).min(if s.team.is_empty() { 5 } else { 1 });
    let told = if s.team.is_empty() { story.len().min(5) } else { story.len() };
    let mut y = 28.0;
    if s.team.is_empty() {
        let high = lines as f32 * (tall + 8.0) + if told > 0 { 40.0 + told as f32 * 30.0 } else { 0.0 };
        y = (room.center().y - high / 2.0).max(28.0);
    }
    let head = |y: &mut f32, text: &str| {
        label(&p, pos2(left, *y + 14.0), Align2::LEFT_CENTER, text, title(20.0), look.text, w);
        *y += 34.0;
    };
    if !s.team.is_empty() {
        let n = s.team.len().min(6);
        head(&mut y, "Équipe");
        let h = if n > 4 { 78.0 } else { 88.0 };
        for (i, m) in s.team.iter().take(n).enumerate() {
            card(ui, Rect::from_min_size(pos2(left, y), vec2(w, h)), &look, m, images, &format!("carte {i}"), true);
            y += h + 8.0;
        }
        y += 6.0;
    }
    if !facts.is_empty() && end - y >= tall {
        for row in facts.chunks(cols).take(lines) {
            if end - y < tall { break }
            let cell = (w + 8.0) / row.len() as f32 - 8.0;
            for (i, f) in row.iter().enumerate() {
                let b = Rect::from_min_size(pos2(left + i as f32 * (cell + 8.0), y), vec2(cell, tall));
                p.rect_filled(b, 14.0, mix(look.card, look.accent, 0.16));
                p.text(pos2(b.left() + 28.0, b.center().y), Align2::CENTER_CENTER, fact_icon(f.icon), icons(25.0), look.accent);
                label(&p, pos2(b.left() + 52.0, b.center().y - 11.0), Align2::LEFT_CENTER, f.label, body(13.5), look.dim, cell - 60.0);
                label(&p, pos2(b.left() + 52.0, b.center().y + 11.0), Align2::LEFT_CENTER, &grouped(&f.value), bold(18.0), look.text, cell - 60.0);
            }
            y += tall + 8.0;
        }
        y += 6.0;
    }
    if !story.is_empty() && end - y >= 34.0 + 30.0 {
        head(&mut y, "Dernières aventures");
        for e in story.iter().rev().take((((end - y) / 30.0) as usize).min(told)) {
            p.text(pos2(left + 14.0, y + 12.0), Align2::CENTER_CENTER, event_icon(e.what), icons(19.0), look.accent);
            let side = label(&p, pos2(left + w, y + 12.0), Align2::RIGHT_CENTER, &event_text(e), body(14.0), look.dim, 170.0);
            label(&p, pos2(left + 34.0, y + 12.0), Align2::LEFT_CENTER, &event_name(e), bold(16.0), look.text, w - 44.0 - side);
            y += 30.0;
        }
    }
}
