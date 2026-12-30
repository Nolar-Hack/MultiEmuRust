//! Retire les bandes noires que beaucoup de jeux laissent autour de leur image.
//!
//! Les vieux téléviseurs cachaient les bords ; les jeux n'y dessinaient donc rien. On regarde
//! pendant une seconde et demie où l'image commence vraiment, puis on coupe là. Dès que quelque
//! chose apparaît dans une bande, on la rend aussitôt, et pour de bon.

use crate::Frame;

/// Haut, bas, gauche, droite, en pixels d'origine.
type Edges = [usize; 4];

#[derive(Default)]
pub struct Trim {
    pub on: bool,
    /// Pour chaque taille d'image rencontrée : les bandes, et depuis combien d'images on regarde.
    known: Vec<((usize, usize), Edges, u32)>,
}

const LOOK: u32 = 90;

fn dark(p: &[u8; 4]) -> bool { p[0] | p[1] | p[2] < 8 }

impl Trim {
    /// `unit` : combien de points de l'image font un pixel d'origine.
    pub fn apply(&mut self, f: &mut Frame, unit: usize) {
        if !self.on || f.pixels.len() < f.width * f.height || f.width == 0 { return }
        let (w, h, u) = (f.width, f.height, unit.max(1));
        let size = (w / u, h / u);
        let k = self.known.iter().position(|(s, ..)| *s == size).unwrap_or_else(|| {
            if self.known.len() > 15 { self.known.remove(0); }
            // Jamais plus d'un huitième de chaque côté.
            self.known.push((size, [size.1 / 8, size.1 / 8, size.0 / 8, size.0 / 8], 0));
            self.known.len() - 1
        });
        let (_, edges, seen) = &mut self.known[k];
        let px = &f.pixels;
        let row = |y: usize| px[y * w..y * w + w].iter().step_by(u).all(dark);
        let column = |x: usize| (0..h).step_by(u).all(|y| dark(&px[y * w + x]));
        let now: Edges = [
            (0..edges[0]).find(|n| !row(n * u)).unwrap_or(edges[0]),
            (0..edges[1]).find(|n| !row(h - 1 - n * u)).unwrap_or(edges[1]),
            (0..edges[2]).find(|n| !column(n * u)).unwrap_or(edges[2]),
            (0..edges[3]).find(|n| !column(w - 1 - n * u)).unwrap_or(edges[3]),
        ];
        // Une image toute noire n'apprend rien.
        let lit = now != *edges || px[h / 4 * w..h / 2 * w].iter().step_by(37).any(|p| !dark(p));
        *edges = now;
        if lit { *seen += 1 }
        if *seen < LOOK || *edges == [0; 4] { return }
        let [top, bottom, left, right] = edges.map(|v| v * u);
        let (nw, nh) = (w - left - right, h - top - bottom);
        for y in 0..nh { let from = (y + top) * w + left; f.pixels.copy_within(from..from + nw, y * nw) }
        f.pixels.truncate(nw * nh);
        (f.width, f.height) = (nw, nh);
    }
}

#[test]
fn cuts_only_what_stays_dark() {
    let draw = |x0: usize, y0: usize| {
        let mut f = Frame { width: 64, height: 48, pixels: vec![[0, 0, 0, 255]; 64 * 48], ..Frame::default() };
        for y in y0..44 { for x in x0..64 { f.pixels[y * 64 + x] = [200, x as u8, y as u8, 255] } }
        f
    };
    let mut t = Trim { on: true, ..Trim::default() };
    for _ in 0..LOOK - 1 { let mut f = draw(4, 2); t.apply(&mut f, 2); assert_eq!((f.width, f.height), (64, 48)) }
    // Une image noire ne change rien.
    let mut f = Frame { width: 64, height: 48, pixels: vec![[0; 4]; 64 * 48], ..Frame::default() };
    t.apply(&mut f, 2);
    let mut f = draw(4, 2);
    t.apply(&mut f, 2);
    assert_eq!((f.width, f.height, f.pixels.len()), (60, 42, 60 * 42));
    assert_eq!(f.pixels[0], [200, 4, 2, 255]);
    assert_eq!(f.pixels[60], [200, 4, 3, 255]);
    // Le décor atteint le bord : on le rend tout de suite, et on n'y revient plus.
    let mut f = draw(0, 2);
    t.apply(&mut f, 2);
    assert_eq!((f.width, f.height), (64, 42));
    let mut f = draw(4, 2);
    t.apply(&mut f, 2);
    assert_eq!((f.width, f.height), (64, 42));
}
