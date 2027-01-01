//! Les dernières secondes de jeu, toujours prêtes à devenir une vidéo.
//!
//! La puce vidéo de l'appareil encode au fil du jeu ; on ne garde que le résultat, qui pèse peu.

mod mp4;
mod picture;

#[cfg(target_os = "android")]
#[path = "android.rs"]
mod codec;
#[cfg(windows)]
#[path = "windows.rs"]
mod codec;
#[cfg(not(any(windows, target_os = "android")))]
#[path = "none.rs"]
mod codec;

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, SyncSender, channel, sync_channel};

/// Durée gardée, en secondes.
pub const LENGTH: f64 = 30.0;
/// Trente secondes sous les 10 Mo que la plupart des messageries acceptent.
const VIDEO_RATE: u32 = 2_300_000;
const AUDIO_RATE: u32 = 96_000;
const SOUND: u32 = 48_000;
/// On ne peut couper qu'à une image complète : il en faut souvent.
const KEY_EVERY: i64 = 2_000_000;
/// Une image qui ne bouge pas est redonnée de temps en temps.
const STILL: f64 = 0.5;
/// Sur batterie, une image sur deux : c'est la moitié du travail, tout au long du jeu.
const SPARING: bool = cfg!(target_os = "android");
/// Au-delà de cette taille, c'est un jeu en 3D : rien n'y clignote une image sur deux.
const SMALL: usize = 480 * 272;
/// Images en attente ; au-delà, l'encodeur ne suit pas et l'on en saute.
const QUEUE: usize = 6;

/// Une image encodée. `time` en microsecondes de jeu.
#[derive(Clone)]
pub(crate) struct Packet { pub time: i64, pub key: bool, pub data: Vec<u8> }

struct Image { width: usize, height: usize, pixels: Arc<Vec<[u8; 4]>>, time: i64 }
enum Job {
    Image(Image, f64),
    Save { path: PathBuf, sound: Vec<[i16; 2]>, rate: f64, end: f64, done: Sender<Result<PathBuf, String>> },
}

pub struct Recorder {
    jobs: SyncSender<Job>,
    /// L'avant-dernière image : l'encodeur n'en a plus besoin, sa place resservira.
    spare: Arc<Vec<[u8; 4]>>,
    fps: f64,
    rate: f64,
    sound: VecDeque<[i16; 2]>,
    /// Temps de jeu écoulé : celui du son, qui ne dérive jamais.
    clock: f64,
    /// La dernière image donnée, partagée avec l'encodeur : elle n'est copiée qu'une fois.
    last: (usize, usize, Arc<Vec<[u8; 4]>>, f64),
    /// L'image sautée juste avant celle-ci.
    between: Vec<[u8; 4]>,
}

/// Un personnage dessiné une image sur deux disparaîtrait, ou ne clignoterait plus, quand on garde une image sur deux :
/// là où l'image sautée diffère de ses deux voisines pareilles entre elles, on montre la moyenne, comme l'œil.
fn blinking(before: &[[u8; 4]], between: &[[u8; 4]], now: &mut [[u8; 4]]) {
    for ((n, b), a) in now.iter_mut().zip(between).zip(before) {
        let (x, y) = (u32::from_ne_bytes(*n), u32::from_ne_bytes(*b));
        let mean = (x & y) + (((x ^ y) & 0xFEFE_FEFE) >> 1);
        *n = if x == u32::from_ne_bytes(*a) { mean } else { x }.to_ne_bytes();
    }
}

impl Recorder {
    pub fn new(fps: f64) -> Self {
        let drawn = if SPARING && fps > 40.0 { fps / 2.0 } else { fps };
        let (jobs, list) = sync_channel(QUEUE);
        std::thread::Builder::new().name("clip".into()).spawn(move || work(drawn, list)).ok();
        Self { jobs, spare: Arc::default(), fps, rate: 0.0, sound: VecDeque::new(), clock: 0.0, last: (0, 0, Arc::default(), 0.0), between: vec![] }
    }

    /// Une image du jeu et son son. `aspect` : largeur d'un pixel affiché, relativement à sa hauteur.
    pub fn push(&mut self, (width, height): (usize, usize), aspect: f64, pixels: &[[u8; 4]], sound: &[[f32; 2]], rate: f64) {
        if width * height == 0 || pixels.len() < width * height || rate < 1.0 { return }
        if rate != self.rate {
            // Un autre débit : le son gardé ne vaut plus rien.
            self.rate = rate;
            self.sound.clear();
        }
        let now = self.clock;
        self.clock += if sound.is_empty() { 1.0 / self.fps } else { sound.len() as f64 / rate };
        self.sound.extend(sound.iter().map(|s| s.map(|v| (v.clamp(-1.0, 1.0) * 32767.0) as i16)));
        if sound.is_empty() { self.sound.extend(std::iter::repeat_n([0; 2], (rate / self.fps) as usize)) }
        // Un peu plus que la durée : la coupe tombe sur une image complète, un peu avant.
        let most = ((LENGTH + 5.0) * rate) as usize;
        let extra = self.sound.len().saturating_sub(most);
        self.sound.drain(..extra);

        let pixels = &pixels[..width * height];
        let l = &mut self.last;
        let same = (l.0, l.1) == (width, height);
        if SPARING && same && self.fps > 40.0 && now - l.3 < 1.5 / self.fps {
            self.between.clear();
            if pixels.len() <= SMALL { self.between.extend_from_slice(pixels) }
            return;
        }
        // L'image sautée compte aussi : une image qui clignote n'est pas une image qui ne bouge pas.
        let blink = same && self.between.len() == pixels.len() && self.between != *l.2;
        if same && !blink && now - l.3 < STILL && *l.2 == pixels { self.between.clear(); return }
        let mut copy = Arc::try_unwrap(std::mem::take(&mut self.spare)).unwrap_or_default();
        copy.clear();
        copy.extend_from_slice(pixels);
        let copy = Arc::new(copy);
        let mut shown = copy.clone();
        // La comparaison suivante se fera avec la vraie image, pas avec la moyenne.
        if blink { blinking(&l.2, &self.between, Arc::make_mut(&mut shown).as_mut_slice()) }
        self.between.clear();
        if self.jobs.try_send(Job::Image(Image { width, height, pixels: shown, time: (now * 1e6) as i64 }, aspect)).is_ok() {
            self.spare = std::mem::replace(l, (width, height, copy, now)).2;
        }
    }

    /// Écrit la vidéo à part ; la réponse arrive quand elle est prête.
    pub fn save(&self, path: &Path) -> Receiver<Result<PathBuf, String>> {
        let (done, r) = channel();
        let job = Job::Save { path: path.into(), sound: self.sound.iter().copied().collect(), rate: self.rate, end: self.clock, done: done.clone() };
        if self.jobs.send(job).is_err() { let _ = done.send(Err("L'enregistrement s'est arrêté.".into())); }
        r
    }
}

fn work(fps: f64, list: Receiver<Job>) {
    codec::settle();
    let mut video: Option<(codec::Video, picture::Scaler)> = None;
    let mut trouble: Option<String> = None;
    let mut kept: VecDeque<Packet> = VecDeque::new();
    let mut head = mp4::Head::default();
    let mut key = i64::MIN / 2;
    for job in list {
        match job {
            Job::Image(i, aspect) => {
                if trouble.is_none() && video.is_none() {
                    let size = picture::size(i.width, i.height, aspect);
                    match codec::Video::new(size.0, size.1, fps, VIDEO_RATE) {
                        Ok(v) => video = Some((v, picture::Scaler::new(size))),
                        Err(e) => trouble = Some(e),
                    }
                }
                if let Some((v, s)) = &mut video {
                    let full = i.time - key >= KEY_EVERY;
                    let mut out = vec![];
                    let r = v.feed(i.time, full, &mut |to, stride, rows| s.fill(&i.pixels, (i.width, i.height), to, stride, rows), &mut out);
                    match r {
                        Ok(taken) => if taken && full { key = i.time },
                        Err(e) => (video, trouble) = (None, Some(e)),
                    }
                    for mut p in out {
                        p.data = head.strip(&p.data);
                        if !p.data.is_empty() { kept.push_back(p) }
                    }
                    // La plus vieille image complète qui couvre encore la durée voulue reste en tête.
                    let from = i.time - (LENGTH * 1e6) as i64;
                    while let Some(n) = kept.iter().skip(1).position(|p| p.key) && kept[n + 1].time <= from { kept.drain(..=n); }
                }
            }
            Job::Save { path, sound, rate, end, done } => {
                let r = match &trouble {
                    Some(e) => Err(e.clone()),
                    None => write(&path, &kept, &head, &sound, rate, end, video.as_ref().map(|v| v.1.size), fps),
                };
                let _ = done.send(r.map(|_| path));
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn write(path: &Path, kept: &VecDeque<Packet>, head: &mp4::Head, sound: &[[i16; 2]], rate: f64, end: f64, size: Option<(usize, usize)>, fps: f64) -> Result<(), String> {
    let first = kept.iter().position(|p| p.key);
    let (Some(first), Some(size), true) = (first, size, head.ready()) else { return Err("Jouez quelques secondes d'abord.".into()) };
    let images: Vec<&Packet> = kept.iter().skip(first).collect();
    let start = images[0].time as f64 / 1e6;
    // Le son commence où l'image commence, avancé de ce que l'encodeur ajoute devant.
    let begin = end - sound.len() as f64 / rate;
    let count = ((end - start) * SOUND as f64).max(0.0) as usize;
    let pcm: Vec<[i16; 2]> = (0..count).map(|i| {
        let at = (start + (i + codec::AHEAD) as f64 / SOUND as f64 - begin) * rate;
        if at < 0.0 { return [0; 2] }
        let (n, f) = (at as usize, at.fract());
        let get = |n: usize| sound.get(n).copied().unwrap_or_default();
        let (a, b) = (get(n), get(n + 1));
        std::array::from_fn(|c| (a[c] as f64 * (1.0 - f) + b[c] as f64 * f) as i16)
    }).collect();
    let voice = codec::aac(&pcm, SOUND, AUDIO_RATE)?;
    let data = mp4::write(size, head, &images, (end * 1e6) as i64, &voice, SOUND, fps);
    if let Some(d) = path.parent() { std::fs::create_dir_all(d).map_err(|e| e.to_string())? }
    std::fs::write(path, data).map_err(|e| format!("{} : {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_blinking_character_stays_visible() {
        let (sky, hero, other) = ([0, 0, 200, 255], [200, 100, 0, 255], [9, 9, 9, 255]);
        // Le premier clignote, le deuxième ne bouge pas, le troisième vient d'arriver.
        let mut now = [sky, hero, other];
        blinking(&[sky, hero, sky], &[hero, hero, sky], &mut now);
        assert_eq!(now, [[100, 50, 100, 255], hero, other]);
    }

    /// Trente-cinq secondes d'une boule qui traverse l'écran et d'un son qui bat.
    #[test]
    fn records_a_whole_clip() {
        if !codec::PRESENT { return }
        let mut r = Recorder::new(60.0);
        let (w, h) = (240, 160);
        for n in 0..2100usize {
            let px: Vec<[u8; 4]> = (0..w * h).map(|i| {
                let (x, y) = (i % w, i / w);
                let (dx, dy) = (x as i32 - (n % w) as i32, y as i32 - 80);
                if dx * dx + dy * dy < 400 { [250, 60, 40, 255] } else if (x / 8 + y / 8) % 2 == 0 { [40, 120, 60, 255] } else { [30, 90, 200, 255] }
            }).collect();
            let sound: Vec<[f32; 2]> = (0..800).map(|i| { let t = (n * 800 + i) as f32 / 48000.0; [(t * 440.0 * 6.283).sin() * if n % 60 < 6 { 0.5 } else { 0.0 }; 2] }).collect();
            r.push((w, h), 1.0, &px, &sound, 48000.0);
            // L'essai va plus vite que le jeu : l'encodeur doit suivre.
            std::thread::sleep(std::time::Duration::from_millis(4));
        }
        let path = std::env::temp_dir().join("multirust-clip.mp4");
        let made = r.save(&path).recv().unwrap().unwrap();
        let d = std::fs::read(made).unwrap();
        println!("{} octets, {}", d.len(), path.display());
        assert!(d.len() > 50_000 && d.len() < 10_000_000);
        assert_eq!(&d[4..8], b"ftyp");
    }
}
