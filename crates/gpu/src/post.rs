//! Le retour des images : demandées d'avance à la puce, reprises quand elles sont prêtes.
//! Un fil prépare et envoie le travail de la puce, un autre attend ses images et les recopie : le jeu
//! n'a plus qu'à confier et à prendre.

use crate::{Chip, wgpu};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

type Pixels = Vec<[u8; 4]>;
type Job = Box<dyn FnOnce(&Sender<Asked>) + Send>;
struct Asked { size: [u32; 2], sent: wgpu::SubmissionIndex, back: wgpu::Buffer, spare: [Pixels; 2] }
/// Deux exemplaires : l'un se donne, l'autre se garde pour les images montrées plusieurs fois.
struct Done { size: [u32; 2], keep: Pixels, gift: Option<Pixels>, back: Option<wgpu::Buffer> }

/// `K` : ce que montre l'image, pour savoir si elle vaut encore.
pub struct Post<K> {
    desk: Option<Sender<Job>>,
    ready: Receiver<Done>,
    threads: Vec<std::thread::JoinHandle<()>>,
    /// Les demandes en route, de la plus ancienne à la plus récente.
    asked: Vec<K>,
    held: Option<(K, Done)>,
    free: Vec<wgpu::Buffer>,
    spare: Vec<Pixels>,
}

fn work(device: wgpu::Device, desk: Receiver<Asked>, ready: Sender<Done>) {
    for a in desk {
        let wide = a.size[0] as usize * 4;
        let ok = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let k = ok.clone();
        a.back.slice(..).map_async(wgpu::MapMode::Read, move |e| k.store(e.is_ok(), std::sync::atomic::Ordering::Relaxed));
        let _ = device.poll(wgpu::PollType::Wait { submission_index: Some(a.sent), timeout: None });
        let [mut keep, mut gift] = a.spare;
        (keep.clear(), gift.clear());
        // Sans réponse, l'image reste vide : la console s'en aperçoit et reprend le dessin.
        if ok.load(std::sync::atomic::Ordering::Relaxed) && let Ok(data) = a.back.slice(..).get_mapped_range() {
            for r in data.chunks(wide.next_multiple_of(256)).take(a.size[1] as usize) {
                // La transparence ne sert qu'à la console : à l'écran, tout est opaque.
                keep.extend(bytemuck::cast_slice::<u8, [u8; 4]>(&r[..wide]).iter().map(|p| [p[0], p[1], p[2], 255]));
            }
        }
        a.back.unmap();
        gift.extend_from_slice(&keep);
        if ready.send(Done { size: a.size, keep, gift: Some(gift), back: Some(a.back) }).is_err() { return }
    }
}

impl<K: PartialEq> Post<K> {
    pub fn new(c: &Chip) -> Self {
        let ((desk, jobs), (go, from), (to, ready)) = (channel::<Job>(), channel(), channel());
        let device = c.device.clone();
        let one = std::thread::Builder::new().name("envoi".into()).spawn(move || for job in jobs { job(&go) });
        let two = std::thread::Builder::new().name("retour".into()).spawn(move || work(device, from, to));
        Self { desk: Some(desk), ready, threads: [one, two].into_iter().flatten().collect(), asked: vec![], held: None, free: vec![], spare: vec![] }
    }

    /// L'image est déjà demandée, ou déjà là : bien des jeux gardent la même plusieurs fois de suite.
    pub fn asked(&self, tag: &K) -> bool { self.asked.last().or(self.held.as_ref().map(|h| &h.0)).is_some_and(|k| k == tag) }

    /// À faire par le fil d'envoi, dans l'ordre des demandes.
    pub fn run(&self, job: impl FnOnce() + Send + 'static) { if let Some(d) = &self.desk { let _ = d.send(Box::new(move |_| job())); } }
    /// Attend que tout ce qui a été confié soit parti vers la puce.
    pub fn settle(&self) {
        let (to, from) = channel();
        self.run(move || { let _ = to.send(()); });
        let _ = from.recv();
    }
    /// Demande cette partie d'une image. `draw` : ce qu'il faut peindre juste avant.
    pub fn ask(&mut self, c: &Chip, draw: impl FnOnce(&mut wgpu::CommandEncoder) + Send + 'static, from: &wgpu::Texture, [x, y, w, h]: [u32; 4], tag: K) {
        let row = (w * 4).next_multiple_of(256);
        let size = row as u64 * h as u64;
        self.free.retain(|b| b.size() == size);
        let back = self.free.pop().unwrap_or_else(|| c.device.create_buffer(&wgpu::BufferDescriptor { label: None, size, usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ, mapped_at_creation: false }));
        let spare = [(); 2].map(|_| self.spare.pop().unwrap_or_default());
        let (device, queue, from) = (c.device.clone(), c.queue.clone(), from.clone());
        let job = move |go: &Sender<Asked>| {
        let mut enc = device.create_command_encoder(&Default::default());
        draw(&mut enc);
        enc.copy_texture_to_buffer(wgpu::TexelCopyTextureInfo { texture: &from, mip_level: 0, origin: wgpu::Origin3d { x, y, z: 0 }, aspect: wgpu::TextureAspect::All },
            wgpu::TexelCopyBufferInfo { buffer: &back, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: None } },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 });
        let sent = queue.submit([enc.finish()]);
        let _ = go.send(Asked { size: [w, h], sent, back, spare });
        };
        if self.desk.as_ref().is_some_and(|d| d.send(Box::new(job)).is_ok()) { self.asked.push(tag) }
    }

    fn receive(&mut self, mut d: Done) {
        self.free.extend(d.back.take());
        let tag = self.asked.remove(0);
        if let Some((_, old)) = self.held.replace((tag, d)) { self.spare.extend([Some(old.keep), old.gift].into_iter().flatten()) }
    }
    /// Attend l'image demandée, au plus `left` : si la puce tarde, l'écran garde celle d'avant.
    /// Rend la taille de la plus récente, ou rien quand la puce ne répond plus.
    pub fn wait(&mut self, left: Duration) -> Option<[u32; 2]> {
        while let Ok(d) = self.ready.try_recv() { self.receive(d) }
        let end = std::time::Instant::now() + left;
        while !self.asked.is_empty() {
            // Trois images d'avance, ou rien à montrer en attendant : là, il faut patienter.
            let must = self.held.is_none() || self.asked.len() > 2 || *EXACT;
            let left = if must { Duration::from_secs(2) } else { end.saturating_duration_since(std::time::Instant::now()) };
            match self.ready.recv_timeout(left) { Ok(d) => self.receive(d), Err(_) if must => return None, Err(_) => break }
        }
        self.held.as_ref().filter(|h| !h.1.keep.is_empty()).map(|h| h.1.size)
    }
    /// Remplace `out` par l'image entière, sans la recopier si c'est la première fois.
    pub fn give(&mut self, out: &mut Pixels) {
        let Some((_, h)) = &mut self.held else { return };
        match h.gift.take() { Some(g) => self.spare.push(std::mem::replace(out, g)), None => { out.clear(); out.extend_from_slice(&h.keep) } }
    }
    pub fn lines(&self) -> impl Iterator<Item = &[[u8; 4]]> { self.held.iter().flat_map(|(_, h)| h.keep.chunks(h.size[0].max(1) as usize)) }
}
impl<K> Drop for Post<K> {
    fn drop(&mut self) {
        self.desk = None;
        for t in self.threads.drain(..) { let _ = t.join(); }
    }
}

/// `MER_PUCE=2` : toujours attendre, pour comparer des images.
static EXACT: std::sync::LazyLock<bool> = std::sync::LazyLock::new(|| std::env::var("MER_PUCE").is_ok_and(|v| v == "2"));
