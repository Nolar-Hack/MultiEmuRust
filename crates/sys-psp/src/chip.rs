//! L'image fine dessinée par la puce graphique.
//!
//! Le processeur garde l'image d'origine dans la mémoire du jeu. La puce refait les mêmes formes en plus
//! fin, dans une planche par image de la mémoire vidéo ; ce que le jeu y écrit lui-même y est reporté.

use crate::fine::Fine as Echo;
use crate::ge::{Draw, Look, Tex, Vert, full, level, near, slopes};
use crate::mem::{Mem, VRAM};
use gpu::{Chip, Post, bytemuck, wgpu};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const SHADER: &str = include_str!("chip.wgsl");
const COLOR: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth24PlusStencil8;
/// Format d'une planche de profondeurs, après les quatre de couleurs.
const RELIEF: u32 = 4;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Point { at: [f32; 4], uv: [f32; 3], c: [u8; 4], spec: [u8; 4], info: [u32; 2] }
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Style { at: [i32; 4], size: [i32; 4], from: [i32; 4], env: [f32; 4], fog: [f32; 4], fix: [[f32; 4]; 2], atest: [u32; 4], ctest: [u32; 4], how: [u32; 4] }
// SAFETY : que des nombres à la suite, sans trou.
unsafe impl bytemuck::Zeroable for Point {}
unsafe impl bytemuck::Pod for Point {}
unsafe impl bytemuck::Zeroable for Style {}
unsafe impl bytemuck::Pod for Style {}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Sort { Draw, Patch, Relief }
/// Le pochoir : question, réponses (raté, caché, peint), bits lus, bits écrits.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
struct Mark { test: u32, ops: [u32; 3], read: u32, write: u32 }
/// Les réglages du calcul des couleurs, pour une version sur mesure.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
struct Fit { bits: i32, kind: i32, func: u32, src: u32, dst: u32, test: u32 }
/// Une façon de peindre. `blend` : facteurs et calcul ; `alpha` : ce que devient la transparence gardée.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
struct Pen { fit: Option<Fit>, sort: Sort, blend: Option<[u32; 3]>, inks: u32, alpha: u32, test: u32, write: bool, mark: Option<Mark>, deep: bool }

/// Ce qu'on relit pendant un dessin : une autre planche, ou la copie de celle qu'on peint.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Source { None, Sheet(u32), Snap }
struct Step { pen: Pen, clip: [u32; 4], value: u32, source: Source, from: u32, to: u32 }
enum Pass { Draw { color: Option<u32>, depth: Option<u32>, steps: Vec<Step> }, Snap(u32), Copy { from: u32, to: u32, at: [u32; 2], into: [u32; 2], size: [u32; 2] } }

/// Une image de la mémoire vidéo. `stale` : lignes à relire, un autre dessin étant passé dessus.
struct Sheet { id: u32, at: u32, pitch: u32, format: u32, wide: u32, rows: u32, tex: wgpu::Texture, view: wgpu::TextureView, stale: [u32; 2], checked: [u32; 2], used: u32, turn: u32 }
impl Sheet {
    fn size(&self) -> u32 { if self.format == 3 { 4 } else { 2 } }
    fn line(&self) -> u32 { self.pitch * self.size() }
}

/// Les façons de peindre que presque tous les jeux emploient.
fn usual() -> Vec<Pen> {
    let base = Pen { fit: None, sort: Sort::Draw, blend: None, inks: 7, alpha: 0, test: 1, write: false, mark: None, deep: true };
    let mut v = vec![Pen { inks: 15, alpha: 2, write: true, mark: Some(Mark { test: 1, ops: [0, 0, 2], read: 0, write: 255 }), ..base }, Pen { sort: Sort::Relief, inks: 0, alpha: 2, write: true, ..base }];
    v.extend([true, false].map(|deep| Pen { sort: Sort::Patch, inks: 15, alpha: 2, deep, ..base }));
    for blend in [None, Some([2, 3, 0]), Some([2, 10, 0]), Some([6, 7, 0]), Some([6, 10, 0]), Some([2, 10, 2]), Some([2, 3, 2])] {
        for (test, write, deep) in [(7, true, true), (1, false, false), (1, false, true), (7, false, true)] { v.push(Pen { blend, test, write, deep, ..base }) }
    }
    v
}

static LOUD: std::sync::LazyLock<bool> = std::sync::LazyLock::new(|| std::env::var("PUCE_DIT").is_ok());

/// Ce que le fil d'envoi a besoin de savoir d'une planche.
struct Shown { id: u32, tex: wgpu::Texture, view: wgpu::TextureView }

struct Tools { chip: Chip, layout: wgpu::BindGroupLayout, whole: wgpu::PipelineLayout, module: wgpu::ShaderModule, dead: Arc<AtomicBool>, /** Les façons de peindre déjà prêtes. */ pens: Mutex<HashMap<Pen, wgpu::RenderPipeline>>, /** Versions sur mesure à préparer. */ wish: Mutex<(Option<std::sync::mpsc::Sender<Pen>>, std::collections::HashSet<Pen>)> }

impl Tools {
    fn get() -> Option<Arc<Self>> {
        static ONE: Mutex<Option<Option<Arc<Tools>>>> = Mutex::new(None);
        let mut one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        if one.as_ref().is_some_and(|t| t.as_ref().is_some_and(|t| t.dead.load(Relaxed))) { *one = None }
        one.get_or_insert_with(|| {
            let t = Arc::new(Self::new()?);
            // Chacune prend le temps d'une image : les plus courantes se préparent d'avance, à côté du jeu.
            let k = t.clone();
            let _ = std::thread::Builder::new().name("puce".into()).spawn(move || {
                let (to, from) = std::sync::mpsc::channel();
                k.wish.lock().unwrap_or_else(|e| e.into_inner()).0 = Some(to);
                usual().into_iter().chain(from).for_each(|p| { k.pen(p); });
            });
            Some(t)
        }).clone()
    }
    fn new() -> Option<Self> {
        let chip = Chip::open()?;
        let d = &chip.device;
        let dead = Arc::new(AtomicBool::new(false));
        let k = dead.clone();
        d.set_device_lost_callback(move |_, _| k.store(true, Relaxed));
        let k = dead.clone();
        d.on_uncaptured_error(Arc::new(move |e: wgpu::Error| { eprintln!("puce graphique : {e}"); k.store(true, Relaxed) }));
        let module = d.create_shader_module(wgpu::ShaderModuleDescriptor { label: None, source: wgpu::ShaderSource::Wgsl(SHADER.into()) });
        let entry = |binding, ty| wgpu::BindGroupLayoutEntry { binding, visibility: wgpu::ShaderStages::FRAGMENT, count: None, ty };
        let buffer = |ty| wgpu::BindingType::Buffer { ty, has_dynamic_offset: false, min_binding_size: None };
        let image = |view_dimension| wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: false }, view_dimension, multisampled: false };
        let list = wgpu::BufferBindingType::Storage { read_only: true };
        let layout = d.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: None, entries: &[
            entry(0, buffer(wgpu::BufferBindingType::Uniform)), entry(1, buffer(list)), entry(2, buffer(list)),
            entry(3, image(wgpu::TextureViewDimension::D2Array)), entry(4, image(wgpu::TextureViewDimension::D2)),
        ] });
        let whole = d.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: None, bind_group_layouts: &[Some(&layout)], immediate_size: 0 });
        Some(Self { layout, whole, module, dead, chip, pens: Mutex::default(), wish: Mutex::default() })
    }
    fn pen(&self, p: Pen) -> wgpu::RenderPipeline {
        let known = || self.pens.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(k) = known().get(&p) { return k.clone() }
        if *LOUD { eprintln!("NEUF {} {p:?}", std::thread::current().name().unwrap_or("")) }
        let k = self.make(p);
        known().insert(p, k.clone());
        k
    }
    /// La version sur mesure si elle est prête ; sinon la générale, en attendant.
    fn best(&self, p: Pen) -> wgpu::RenderPipeline {
        if p.fit.is_none() { return self.pen(p) }
        if let Some(k) = self.pens.lock().unwrap_or_else(|e| e.into_inner()).get(&p) { return k.clone() }
        let mut w = self.wish.lock().unwrap_or_else(|e| e.into_inner());
        if let (Some(to), true) = (w.0.clone(), w.1.insert(p)) { let _ = to.send(p); }
        drop(w);
        self.pen(Pen { fit: None, ..p })
    }
    fn make(&self, p: Pen) -> wgpu::RenderPipeline {
        use wgpu::{BlendFactor as F, BlendOperation as O, CompareFunction as C, StencilOperation as S};
        let attributes = wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x3, 2 => Unorm8x4, 3 => Unorm8x4, 4 => Uint32x2];
        let points = [Some(wgpu::VertexBufferLayout { array_stride: size_of::<Point>() as u64, step_mode: wgpu::VertexStepMode::Vertex, attributes: &attributes })];
        let color = p.blend.map(|[src, dst, eq]| {
            let hard = |k: u32, first: bool| match k { 0 if first => F::Dst, 1 if first => F::OneMinusDst, 4 | 8 => F::DstAlpha, 5 | 9 => F::OneMinusDstAlpha, _ => if first { F::One } else { F::Src1 } };
            let operation = match eq { 0 => O::Add, 1 | 5.. => O::Subtract, 2 => O::ReverseSubtract, 3 => O::Min, _ => O::Max };
            if matches!(eq, 3 | 4) { wgpu::BlendComponent { src_factor: F::One, dst_factor: F::One, operation } } else { wgpu::BlendComponent { src_factor: hard(src, true), dst_factor: hard(dst, false), operation } }
        });
        let (one, zero) = (F::One, F::Zero);
        let (dst_factor, operation) = match p.alpha { 3 => (one, O::Subtract), 4 => (one, O::Add), 5 => (one, O::ReverseSubtract), _ => (zero, O::Add) };
        let blend = (color.is_some() || p.alpha > 2).then(|| wgpu::BlendState { color: color.unwrap_or(wgpu::BlendComponent::REPLACE), alpha: wgpu::BlendComponent { src_factor: one, dst_factor, operation } });
        let ink = [Some(wgpu::ColorTargetState { format: COLOR, blend, write_mask: wgpu::ColorWrites::from_bits_truncate(p.inks) })];
        let compare = |k: u32| match k { 0 => C::Never, 1 => C::Always, 2 => C::Equal, 3 => C::NotEqual, 4 => C::Less, 5 => C::LessEqual, 6 => C::Greater, _ => C::GreaterEqual };
        let op = |k: u32| match k { 1 => S::Zero, 2 => S::Replace, 3 => S::Invert, 4 => S::IncrementClamp, 5 => S::DecrementClamp, _ => S::Keep };
        let face = p.mark.map_or(wgpu::StencilFaceState::IGNORE, |m| wgpu::StencilFaceState { compare: compare(m.test), fail_op: op(m.ops[0]), depth_fail_op: op(m.ops[1]), pass_op: op(m.ops[2]) });
        let fit: Vec<(&str, f64)> = p.fit.map_or(vec![], |f| vec![("FIT", 1.0), ("BITS", f.bits as f64), ("KIND", f.kind as f64), ("FUNC", f.func as f64), ("SRC", f.src as f64), ("DST", f.dst as f64), ("TEST", f.test as f64)]);
        self.chip.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: None, layout: Some(&self.whole),
            vertex: wgpu::VertexState { module: &self.module, entry_point: Some("vs"), compilation_options: Default::default(), buffers: &points },
            fragment: Some(wgpu::FragmentState { module: &self.module, compilation_options: wgpu::PipelineCompilationOptions { constants: &fit, ..Default::default() }, targets: if p.sort == Sort::Relief { &[] } else { &ink },
                entry_point: Some(match p.sort { Sort::Draw if color.is_some() => "both", Sort::Draw => "solid", Sort::Patch => "patch_", Sort::Relief => "relief" }) }),
            primitive: Default::default(),
            depth_stencil: p.deep.then(|| wgpu::DepthStencilState { format: DEPTH, depth_write_enabled: Some(p.write), depth_compare: Some(compare(p.test)), bias: Default::default(),
                stencil: wgpu::StencilState { front: face, back: face, read_mask: p.mark.map_or(0, |m| m.read), write_mask: p.mark.map_or(0, |m| m.write) } }),
            multisample: Default::default(), multiview_mask: None, cache: None,
        })
    }
}

/// Côté des planches de textures, et combien il y en a.
const SIDE: u32 = 2048;
const SHEETS: u32 = 4;
#[derive(Default)]
struct Atlas { shelves: Vec<[u32; 4]>, layer: u32, top: u32, known: HashMap<usize, (Arc<Tex>, [i32; 3])> }
impl Atlas {
    /// Une place de cette taille, ou rien si tout est plein.
    fn room(&mut self, w: u32, h: u32) -> Option<[i32; 3]> {
        let i = match self.shelves.iter().position(|s| s[2] == h && s[3] + w <= SIDE) { Some(i) => i, None => {
            if self.top + h > SIDE { (self.layer, self.top) = (self.layer + 1, 0) }
            if self.layer >= SHEETS { return None }
            self.shelves.push([self.layer, self.top, h, 0]);
            self.top += h;
            self.shelves.len() - 1
        } };
        let s = &mut self.shelves[i];
        s[3] += w;
        Some([(s[3] - w) as i32, s[1] as i32, s[0] as i32])
    }
}

/// Ce que montre une image reprise : sa planche, l'état de celle-ci, et l'endroit.
type Tag = (u32, u32, [u32; 4]);

/// Une image de la mémoire vidéo : adresse, points par ligne, format, lignes utiles.
#[derive(Clone, Copy)]
pub struct Place { pub at: u32, pub pitch: u32, pub format: u32, pub rows: u32 }

pub struct Fine {
    tools: Arc<Tools>,
    pub scale: u32,
    /// Ce que le dessin a mis dans la mémoire, pour repérer ce que le jeu y change lui-même.
    pub echo: Arc<Echo>,
    /// Listes de points vides, à resservir.
    bags: Arc<Mutex<Vec<Vec<Point>>>>,
    frame: wgpu::Buffer,
    /// Points, réglages, puis valeurs écrites par le jeu.
    data: [wgpu::Buffer; 3],
    board: wgpu::TextureView,
    boards: wgpu::Texture,
    nothing: wgpu::TextureView,
    atlas: Atlas,
    sheets: Vec<Sheet>,
    next: u32,
    snap: Option<(wgpu::Texture, wgpu::TextureView)>,
    /// De quelle planche vient la copie, et dans quel état elle était.
    snapped: Option<(u32, u32)>,
    passes: Vec<Pass>,
    list: Vec<Point>,
    styles: Vec<Style>,
    extra: Vec<u32>,
    epoch: u32,
    post: Post<Tag>,
}

impl Fine {
    pub fn new(scale: u32, m: &Mem) -> Option<Self> {
        let tools = Tools::get()?;
        let c = &tools.chip;
        use wgpu::{BufferUsages as B, TextureUsages as U};
        let make = |size: u64, usage| c.device.create_buffer(&wgpu::BufferDescriptor { label: None, size, usage: usage | B::COPY_DST, mapped_at_creation: false });
        let frame = make(16, B::UNIFORM);
        c.queue.write_buffer(&frame, 0, bytemuck::cast_slice(&[scale, 0, 0, 0]));
        let data = [make(1 << 21, B::VERTEX), make(1 << 16, B::STORAGE), make(1 << 20, B::STORAGE)];
        let boards = c.layers(SIDE, SIDE, SHEETS, COLOR, U::TEXTURE_BINDING | U::COPY_DST);
        let board = boards.create_view(&wgpu::TextureViewDescriptor { dimension: Some(wgpu::TextureViewDimension::D2Array), ..Default::default() });
        let nothing = c.texture(1, 1, COLOR, U::TEXTURE_BINDING).create_view(&Default::default());
        Some(Self {
            scale, echo: Arc::new(Echo::new(1, m)), bags: Arc::default(), frame, data, board, boards, nothing, atlas: Atlas::default(), sheets: vec![], next: 1, snap: None, snapped: None,
            passes: vec![], list: vec![], styles: vec![], extra: vec![], epoch: 0, post: Post::new(&tools.chip), tools,
        })
    }
    pub fn dead(&self) -> bool { self.tools.dead.load(Relaxed) }
    pub fn tick(&mut self, epoch: u32) { self.epoch = epoch }

    // --- Planches ---

    fn at(&self, id: u32) -> usize { self.sheets.iter().position(|s| s.id == id).unwrap_or(0) }
    fn sheet(&mut self, p: Place, size: [u32; 2]) -> u32 {
        if let Some(i) = self.sheets.iter().position(|s| (s.at, s.pitch, s.format) == (p.at, p.pitch, p.format)) {
            self.sheets[i].used = self.epoch;
            if self.sheets[i].wide >= size[0] && self.sheets[i].rows >= size[1] { return self.sheets[i].id }
            // Trop petite : ce qui attend la concerne encore, puis elle repart de la mémoire du jeu.
            self.flush();
            let i = self.sheets.iter().position(|s| (s.at, s.pitch, s.format) == (p.at, p.pitch, p.format));
            if let Some(i) = i { let s = self.sheets.remove(i); return self.make(p, [size[0].max(s.wide), size[1].max(s.rows)]) }
        }
        self.make(p, size)
    }
    fn make(&mut self, p: Place, [wide, rows]: [u32; 2]) -> u32 {
        use wgpu::TextureUsages as U;
        let tex = self.tools.chip.texture(wide * self.scale, rows * self.scale, if p.format == RELIEF { DEPTH } else { COLOR }, if p.format == RELIEF { U::RENDER_ATTACHMENT } else { U::RENDER_ATTACHMENT | U::COPY_SRC | U::COPY_DST | U::TEXTURE_BINDING });
        let id = self.next;
        self.next += 1;
        self.sheets.push(Sheet { id, at: p.at, pitch: p.pitch, format: p.format, wide, rows, view: tex.create_view(&Default::default()), tex, stale: [0, rows], checked: [!0, 0], used: self.epoch, turn: 0 });
        id
    }
    /// Quelle taille de planche pour ces lignes.
    fn class(p: &Place) -> [u32; 2] { [if p.pitch <= 512 { 512 } else { 1024 }, if p.rows <= 272 { 272 } else if p.rows <= 512 { 512 } else { 1024 }] }

    /// Ces octets viennent d'être changés par ailleurs : les autres planches qui les montrent devront les relire.
    pub fn spoil(&mut self, from: u32, to: u32, but: [u32; 2]) {
        for s in self.sheets.iter_mut().filter(|s| !but.contains(&s.id)) {
            let line = s.line();
            let end = s.at + s.rows * line;
            if from >= end || to <= s.at { continue }
            let (a, b) = (from.saturating_sub(s.at) / line, (to.min(end) - s.at).div_ceil(line));
            s.stale = if s.stale[0] >= s.stale[1] { [a, b] } else { [s.stale[0].min(a), s.stale[1].max(b)] };
        }
    }
    /// Faut-il relire la mémoire du jeu avant de se servir de ces lignes ?
    fn behind(&self, id: u32, rows: [u32; 2]) -> bool {
        let s = &self.sheets[self.at(id)];
        s.stale[0].max(rows[0]) < s.stale[1].min(rows[1]) || s.format != RELIEF && (s.checked[0] != self.epoch || s.checked[1] < rows[1])
    }
    /// Reporte ce que le jeu a écrit lui-même. L'équipe a fini de dessiner à cet endroit.
    fn refresh(&mut self, m: &Mem, id: u32, rows: [u32; 2]) {
        if !self.behind(id, rows) { return }
        let i = self.at(id);
        let (at, pitch, format, size, wide, tall) = { let s = &self.sheets[i]; (s.at, s.pitch, s.format, s.size(), s.wide, s.rows) };
        let v = m.vram();
        let read = |a: usize| match size { 4 => u32::from_le_bytes(v[a..a + 4].try_into().unwrap()), _ => u16::from_le_bytes([v[a], v[a + 1]]) as u32 };
        let color = |c: u32| if format == RELIEF { c } else { full(c, format) };
        let mut runs: Vec<([u32; 2], u32, u32)> = vec![];
        let [lo, hi] = [self.sheets[i].stale[0].max(rows[0]), self.sheets[i].stale[1].min(rows[1])];
        if lo < hi {
            for y in lo..hi {
                let from = (at + y * pitch * size) as usize;
                let n = pitch.min(wide);
                if from + (n * size) as usize > VRAM { break }
                runs.push(([0, y], self.extra.len() as u32, n));
                self.extra.extend((0..n as usize).map(|x| color(read(from + x * size as usize))));
            }
            let s = &mut self.sheets[i];
            s.stale = if lo == s.stale[0] { [hi, s.stale[1]] } else if hi == s.stale[1] { [s.stale[0], lo] } else { s.stale };
        }
        if format != RELIEF {
            // Ce que l'équipe y a mis et ce qui s'y trouve : la différence vient du jeu.
            let (mut first, mut last) = (u32::MAX, 0);
            let extra = &mut self.extra;
            self.echo.changes(m, at as usize, (rows[1].min(tall) * pitch * size) as usize, |a, old, new| {
                for k in (0..64).step_by(size as usize) {
                    if old[k..k + size as usize] == new[k..k + size as usize] || a + (k as u32) < at { continue }
                    let n = (a + k as u32 - at) / size;
                    let [x, y] = [n % pitch, n / pitch];
                    if x >= wide || y >= tall || (lo..hi).contains(&y) { continue }
                    (first, last) = (first.min(a + k as u32), last.max(a + k as u32 + size));
                    match runs.last_mut() { Some(r) if r.0[1] == y && r.0[0] + r.2 == x => r.2 += 1, _ => runs.push(([x, y], extra.len() as u32, 1)) }
                    extra.push(color(read(a as usize + k)));
                }
            });
            if first < last { self.spoil(first, last, [id, 0]) }
            let s = &mut self.sheets[i];
            s.checked = [self.epoch, if s.checked[0] == self.epoch { s.checked[1].max(rows[1]) } else { rows[1] }];
        }
        if runs.is_empty() { return }
        let from = self.list.len() as u32;
        for ([x, y], start, n) in runs {
            let info = [start.wrapping_sub(x), 0];
            let c = [[x, y], [x + n, y], [x, y + 1], [x, y + 1], [x + n, y], [x + n, y + 1]].map(|p| Point { at: spot([wide, tall], p[0] as f32, p[1] as f32, 0.0, 1.0), info, ..Default::default() });
            self.list.extend(c);
        }
        self.sheets[i].turn += 1;
        let relief = format == RELIEF;
        let pen = Pen { fit: None, sort: if relief { Sort::Relief } else { Sort::Patch }, blend: None, inks: if relief { 0 } else { 15 }, alpha: 2, test: 1, write: relief, mark: None, deep: relief };
        let step = Step { pen, clip: [0, 0, wide, tall], value: 0, source: Source::None, from, to: self.list.len() as u32 };
        self.pass(if relief { [None, Some(id)] } else { [Some(id), None] }).push(step);
    }
    /// La suite se peint là. Une image peinte sans profondeur jusqu'ici peut en recevoir une.
    fn pass(&mut self, [c, z]: [Option<u32>; 2]) -> &mut Vec<Step> {
        let join = match self.passes.last_mut() {
            Some(Pass::Draw { color, depth, .. }) if *color == c && c.is_some() => { if depth.is_none() { *depth = z } z.is_none() || *depth == z }
            Some(Pass::Draw { color, depth, .. }) => (*color, *depth) == (c, z),
            _ => false,
        };
        if !join { self.passes.push(Pass::Draw { color: c, depth: z, steps: vec![] }) }
        match self.passes.last_mut() { Some(Pass::Draw { steps, .. }) => steps, _ => unreachable!() }
    }

    // --- Textures et réglages ---

    /// Cette image de la mémoire vidéo est-elle un écran déjà peint par la puce ? Rend sa planche et l'endroit.
    pub fn source(&mut self, m: &Mem, p: Place) -> Option<(u32, [u32; 2])> {
        let (id, x, y) = self.find(p)?;
        let i = self.at(id);
        let rows = [y, (y + p.rows).min(self.sheets[i].rows)];
        self.sheets[i].used = self.epoch;
        self.refresh(m, id, rows);
        Some((id, [x, y]))
    }
    fn find(&self, p: Place) -> Option<(u32, u32, u32)> {
        self.sheets.iter().filter(|s| (s.pitch, s.format) == (p.pitch, p.format) && p.at >= s.at).filter_map(|s| {
            let n = (p.at - s.at) / s.size();
            let (x, y) = (n % s.pitch, n / s.pitch);
            (y < s.rows && (x == 0 || x < s.wide)).then_some((s.used, s.id, x, y))
        }).max_by_key(|k| k.0).map(|k| (k.1, k.2, k.3))
    }
    /// Rien quand les planches de textures sont pleines.
    fn texture(&mut self, t: &Arc<Tex>) -> Option<[i32; 3]> {
        let id = Arc::as_ptr(t) as usize;
        if let Some(k) = self.atlas.known.get(&id) { return Some(k.1) }
        let at = self.atlas.room(t.w, t.h)?;
        let (tools, boards, tex) = (self.tools.clone(), self.boards.clone(), t.clone());
        self.post.run(move || tools.chip.queue.write_texture(
            wgpu::TexelCopyTextureInfo { texture: &boards, mip_level: 0, origin: wgpu::Origin3d { x: at[0] as u32, y: at[1] as u32, z: at[2] as u32 }, aspect: wgpu::TextureAspect::All },
            bytemuck::cast_slice(&tex.px), wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(tex.w * 4), rows_per_image: None }, wgpu::Extent3d { width: tex.w, height: tex.h, depth_or_array_layers: 1 }));
        // Gardée ici, son adresse ne servira à aucune autre.
        self.atlas.known.insert(id, (t.clone(), at));
        Some(at)
    }

    // --- Dessin ---

    /// Où ce tracé peint : ses couleurs, et sa profondeur ou son pochoir s'il s'en sert.
    fn places(l: &Look) -> (Place, Option<Place>) {
        let rows = l.y[1].max(1) as u32;
        let deep = l.ztest != 1 || l.zwrite || l.stencil.is_some() || l.clear && l.keep >> 24 == 0 && l.ff != 0;
        (Place { at: l.fb & 0x1F_FFFF, pitch: l.fw, format: l.ff, rows }, deep.then_some(Place { at: l.zb & 0x1F_FFFF, pitch: l.zw, format: RELIEF, rows }))
    }
    /// Faut-il que l'équipe ait fini à cet endroit avant d'ajouter ce tracé ?
    pub fn waits(&mut self, l: &Look) -> bool {
        let (c, z) = Self::places(l);
        [Some(c), z].into_iter().flatten().any(|p| match self.sheets.iter().find(|s| (s.at, s.pitch, s.format) == (p.at, p.pitch, p.format)) { Some(s) => self.behind(s.id, [0, p.rows.min(s.rows)]) || s.rows < p.rows, None => true })
    }

    pub fn add(&mut self, m: &Mem, d: &Draw, l: &Look) {
        if l.x[0] >= l.x[1] || l.y[0] >= l.y[1] || l.keep == !0 && !l.zwrite && !l.clear { return }
        // En 16 bits sans transparence, la marque du pochoir vaut toujours 255.
        let stencil = match l.stencil { Some([f, v, k]) if l.ff == 0 => { if !crate::ge::passes(f, v & k, k & 255) { return } None } s => s };
        if self.list.len() > 300_000 || self.styles.len() > 6000 { self.flush() }
        let (cp, zp) = Self::places(l);
        let size = { let (a, b) = (Self::class(&cp), zp.as_ref().map_or([0; 2], Self::class)); [a[0].max(b[0]), a[1].max(b[1])] };
        // Couleurs et profondeurs ont la même taille : quand l'une grandit, l'autre aussi.
        let mut size = size;
        let (mut c, mut z) = (0, None);
        for _ in 0..2 {
            c = self.sheet(cp, size);
            z = zp.map(|p| self.sheet(p, size));
            for i in [Some(c), z].into_iter().flatten().map(|id| self.at(id)) { size = [size[0].max(self.sheets[i].wide), size[1].max(self.sheets[i].rows)] }
        }
        let [wide, tall] = size;
        let rows = [0, cp.rows.min(tall)];
        self.refresh(m, c, rows);
        if let Some(z) = z { self.refresh(m, z, rows) }

        // L'image posée : un écran déjà peint, ou une texture.
        let bit = |b: bool, v: i32| if b { v } else { 0 };
        let mut st = Style {
            env: four(l.env), fog: four(l.fog.unwrap_or_default()), fix: l.fix.map(four),
            atest: l.atest.map_or([0; 4], |[f, v, k]| [f, v, k, 1]), ctest: l.ctest.map_or([0; 4], |[f, v, k]| [f, v, k, 1]),
            ..Default::default()
        };
        let bits = bit(l.wrap[0], 1) | bit(l.wrap[1], 2) | bit(l.linear, 4) | bit(l.tex_alpha, 8) | bit(l.double, 16) | bit(l.fog.is_some(), 32) | bit(l.blend.is_some(), 64) | bit(l.clear, 128);
        let mut source = Source::None;
        if let Some(t) = &d.tex {
            st.size = [t.w as i32, t.h as i32, 3, 0];
            if let Some((id, [x, y])) = d.from && let Some(i) = self.sheets.iter().position(|s| s.id == id) {
                let s = &self.sheets[i];
                st.at[3] = 2;
                st.size[2] = s.format as i32;
                st.from = [x as i32, y as i32, s.wide as i32, s.rows as i32];
                source = Source::Sheet(id);
                if id == c {
                    source = Source::Snap;
                    if self.snapped != Some((id, s.turn)) { self.snapped = Some((id, s.turn)); self.passes.push(Pass::Snap(id)) }
                }
            } else {
                let mut at = self.texture(t);
                if at.is_none() { self.flush(); self.atlas = Atlas::default(); at = self.texture(t) }
                let Some(at) = at else { return };
                st.at = [at[0], at[1], at[2], 1];
            }
        }
        // Ce que devient la transparence gardée, qui sert de pochoir.
        let cut = |v: u32| match l.ff { 1 => (v >> 7) * 255, 2 => (v >> 4) * 17, _ => v };
        let free = l.keep >> 24 != 0xFF && l.ff != 0;
        let mut alpha = 0;
        if let Some([_, v, _]) = stencil && free { alpha = l.ops[2]; st.how[3] = match alpha { 2 => cut(v & 255), 3 => 255, 4 | 5 => 1, _ => 0 } }
        if l.clear && free { alpha = 2 }
        let inks = (0..3).fold(0, |a, i| a | ((l.keep >> (i * 8) & 255 != 255) as u32) << i) | ((alpha != 0) as u32) << 3;
        let blend = l.blend;
        if let Some([a, b, _]) = blend { (st.how[1], st.how[2]) = (a, b) }
        st.how[0] = l.func;
        st.size[3] = bits;

        let mark = if l.clear { (free && z.is_some()).then_some(Mark { test: 1, ops: [0, 0, 2], read: 0, write: 255 }) } else { stencil.map(|[test, _, read]| Mark { test, ops: l.ops, read: read & 255, write: if free { !l.keep >> 24 } else { 0 } }) };
        let fit = Fit { bits, kind: st.at[3], func: l.func, src: st.how[1], dst: st.how[2], test: l.atest.map_or(8, |a| a[0]) | l.ctest.map_or(8, |a| a[0]) << 4 };
        let pen = Pen { fit: Some(fit), sort: Sort::Draw, blend, inks, alpha, test: l.ztest, write: l.zwrite, mark, deep: false };
        let s = [wide, tall];
        let clip = [l.x[0].max(0) as u32, l.y[0].max(0) as u32, (l.x[1] as u32).min(cp.pitch).min(wide), (l.y[1] as u32).min(tall)];
        if clip[0] >= clip[2] || clip[1] >= clip[3] { return }
        let byte = |v: f32| (v + 0.5).clamp(0.0, 255.0) as u8;
        // Pour effacer, la marque du pochoir est la transparence de la forme.
        let mut value = stencil.map_or(0, |s| s[1] & 255);
        let unit = d.tex.as_ref().map_or([1.0; 2], |t| if d.through { [1.0; 2] } else { [t.w as f32, t.h as f32] });
        let whole = |v: f32| (v - v.round()).abs() < 0.004;
        let smooth = l.linear && d.tex.is_some();
        // Deux versions du réglage : adoucie, ou nette pour ce qui tombe juste sur les points de l'image posée,
        // où adoucir ne changerait rien et coûterait quatre lectures au lieu d'une.
        let mut known = [None; 2];
        let (mut from, mut last) = (self.list.len() as u32, None);
        let total = d.tris.len() + d.rects.len();
        for k in 0..=total {
            let mut shape = [Point::default(); 6];
            let (n, still, exact) = if k < d.tris.len() {
                let t = &d.tris[k];
                let still = d.tex.as_ref().is_some_and(|x| level(&slopes(t, x, d.through)));
                if l.clear { value = byte(t[0].c[3]) as u32 }
                for (p, v) in shape.iter_mut().zip(t) {
                    let w = if d.through { 1.0 } else { 1.0 / v.p[3] };
                    *p = Point { at: spot(s, v.p[0], v.p[1], v.p[2], w), uv: [v.uv[0] * unit[0], v.uv[1] * unit[1], v.uv[2]], c: v.c.map(byte), spec: [byte(v.spec[0]), byte(v.spec[1]), byte(v.spec[2]), byte(v.fog * 255.0)], info: [0; 2] };
                }
                (3, still, still && t.iter().all(|v| (0..2).all(|i| whole(v.p[i]) && whole(v.uv[i] * unit[i] / if d.through { 1.0 } else { v.uv[2] }))))
            } else if k < total {
                let [a, b] = &d.rects[k - d.tris.len()];
                if l.clear { value = byte(b.c[3]) as u32 }
                let k = |v: &Vert, i: usize| if d.through { v.uv[i] } else { v.uv[i] * unit[i] / v.uv[2] };
                let ([ua, va], [ub, vb]) = ([k(a, 0), k(a, 1)], [k(b, 0), k(b, 1)]);
                let (w, h) = (b.p[0] - a.p[0], b.p[1] - a.p[1]);
                // Retourné dans un seul sens : la console fait pivoter l'image.
                let turned = w * h < 0.0;
                let still = d.tex.is_some() && near((ub - ua).abs(), w.abs()) && near((vb - va).abs(), h.abs());
                let corner = |x: bool, y: bool| {
                    let (fu, fv) = if turned { (y, x) } else { (x, y) };
                    Point { at: spot(s, if x { b.p[0] } else { a.p[0] }, if y { b.p[1] } else { a.p[1] }, b.p[2], 1.0), uv: [if fu { ub } else { ua }, if fv { vb } else { va }, 1.0],
                        c: b.c.map(byte), spec: [byte(b.spec[0]), byte(b.spec[1]), byte(b.spec[2]), byte(b.fog * 255.0)], info: [0; 2] }
                };
                shape = [corner(false, false), corner(true, false), corner(false, true), corner(false, true), corner(true, false), corner(true, true)];
                let exact = still && [a.p[0], a.p[1], b.p[0], b.p[1], ua, va, ub, vb].into_iter().all(whole) && (ub - ua).abs() == w.abs() && (vb - va).abs() == h.abs();
                (6, still, exact)
            } else { (0, false, false) };
            let soft = smooth && !exact;
            if n > 0 {
                let style = *known[soft as usize].get_or_insert_with(|| {
                    let mut st = st;
                    if smooth && !soft { st.size[3] &= !4 }
                    if self.styles.last().is_none_or(|s| bytemuck::bytes_of(s) != bytemuck::bytes_of(&st)) { self.styles.push(st) }
                    self.styles.len() as u32 - 1
                });
                for p in &mut shape[..n] { p.info = [style, still as u32] }
            }
            // Un changement de version, ou la fin : ce qui précède part ensemble.
            if last.is_some_and(|k| k != soft || n == 0) {
                let to = self.list.len() as u32;
                let pen = if smooth && last == Some(false) { Pen { fit: Some(Fit { bits: bits & !4, ..fit }), ..pen } } else { pen };
                let steps = self.pass([Some(c), z]);
                match steps.last_mut() {
                    Some(k) if k.pen == pen && k.clip == clip && k.value == value && k.source == source && k.to == from => k.to = to,
                    _ => steps.push(Step { pen, clip, value, source, from, to }),
                }
                from = to;
            }
            last = Some(soft);
            self.list.extend_from_slice(&shape[..n]);
        }
        if total == 0 { return }
        for id in [Some(c), z].into_iter().flatten() { let i = self.at(id); self.sheets[i].turn += 1 }
        // Les autres planches qui montrent ces octets ne valent plus rien.
        let zone = |p: Place| { let size = if p.format == 3 { 4 } else { 2 }; (p.at + clip[1] * p.pitch * size, p.at + ((clip[3] - 1) * p.pitch + clip[2]) * size) };
        let but = [c, z.unwrap_or(0)];
        if inks != 0 { let (a, b) = zone(cp); self.spoil(a, b, but) }
        if l.zwrite && let Some(p) = zp { let (a, b) = zone(p); self.spoil(a, b, but) }
    }

    /// Un morceau d'écran recopié ailleurs dans la mémoire vidéo ; déjà fait chez le jeu. Faux si la puce ne l'a pas.
    pub fn copy(&mut self, m: &Mem, from: Place, to: Place, at: [u32; 2], into: [u32; 2], size: [u32; 2]) -> bool {
        let Some((a, x, y)) = self.find(from) else { return false };
        let (at, i) = ([at[0] + x, at[1] + y], self.at(a));
        let to = Place { format: self.sheets[i].format, ..to };
        let b = match self.find(to) { Some((b, 0, 0)) => b, Some(_) => return false, None => self.make(to, Self::class(&to)) };
        let (s, t) = (&self.sheets[i], &self.sheets[self.at(b)]);
        if a == b || at[0] + size[0] > s.wide || at[1] + size[1] > s.rows || into[0] + size[0] > t.wide || into[1] + size[1] > t.rows { return false }
        let (line, bytes) = (t.line(), t.size());
        let start = t.at;
        let whole = into[0] == 0 && size[0] >= 480;
        self.refresh(m, a, [at[1], at[1] + size[1]]);
        self.passes.push(Pass::Copy { from: a, to: b, at, into, size });
        for y in into[1]..into[1] + size[1] { self.echo.settle(m, (start + y * line + into[0] * bytes) as usize, (size[0] * bytes) as usize) }
        let k = self.at(b);
        let t = &mut self.sheets[k];
        (t.turn, t.used) = (t.turn + 1, self.epoch);
        // Recopiées en entier, ces lignes ne sont plus à relire.
        if whole && into[1] <= t.stale[0] { t.stale[0] = t.stale[0].max(into[1] + size[1]) }
        self.spoil(start + into[1] * line, start + (into[1] + size[1]) * line, [b, 0]);
        true
    }

    // --- Envoi ---

    pub fn busy(&self) -> bool { self.list.len() > 600 }
    /// Envoie tout ce qui attend.
    pub fn flush(&mut self) {
        let passes = std::mem::take(&mut self.passes);
        if passes.is_empty() { return }
        let c = &self.tools.chip;
        let sizes = [size_of_val(&self.list[..]), size_of_val(&self.styles[..]), size_of_val(&self.extra[..])];
        for (b, n) in self.data.iter_mut().zip(sizes) {
            if b.size() < n as u64 { *b = c.device.create_buffer(&wgpu::BufferDescriptor { label: None, size: (n as u64).next_power_of_two(), usage: b.usage(), mapped_at_creation: false }) }
        }
        let find = |id: u32| self.sheets.iter().find(|s| s.id == id);
        // La copie de travail a la taille de la plus grande planche recopiée.
        for p in &passes {
            let Pass::Snap(id) = p else { continue };
            let Some(s) = find(*id) else { continue };
            if self.snap.as_ref().is_none_or(|t| t.0.width() < s.tex.width() || t.0.height() < s.tex.height()) {
                let old = self.snap.as_ref().map_or([0; 2], |t| [t.0.width(), t.0.height()]);
                let tex = c.texture(s.tex.width().max(old[0]), s.tex.height().max(old[1]), COLOR, wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::TEXTURE_BINDING);
                self.snap = Some((tex.create_view(&Default::default()), tex)).map(|(v, t)| (t, v));
            }
        }
        // Le reste se fait à côté du jeu.
        let (tools, data, frame, board, nothing, snap, k) = (self.tools.clone(), self.data.clone(), self.frame.clone(), self.board.clone(), self.nothing.clone(), self.snap.clone(), self.scale);
        let sheets: Vec<_> = self.sheets.iter().map(|s| Shown { id: s.id, tex: s.tex.clone(), view: s.view.clone() }).collect();
        let bags = self.bags.clone();
        let empty = bags.lock().unwrap_or_else(|e| e.into_inner()).pop().unwrap_or_default();
        let (list, styles, extra) = (std::mem::replace(&mut self.list, empty), std::mem::take(&mut self.styles), std::mem::take(&mut self.extra));
        self.post.run(move || {
        let c = &tools.chip;
        let bytes: [&[u8]; 3] = [bytemuck::cast_slice(&list), bytemuck::cast_slice(&styles), bytemuck::cast_slice(&extra)];
        for (b, d) in data.iter().zip(bytes) { if !d.is_empty() { c.queue.write_buffer(b, 0, d) } }
        let mut pens: HashMap<Pen, wgpu::RenderPipeline> = HashMap::new();
        let find = |id: u32| sheets.iter().find(|s| s.id == id);
        let group = |view: &wgpu::TextureView| c.device.create_bind_group(&wgpu::BindGroupDescriptor { label: None, layout: &tools.layout, entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: frame.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 1, resource: data[1].as_entire_binding() },
            wgpu::BindGroupEntry { binding: 2, resource: data[2].as_entire_binding() },
            wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(&board) },
            wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::TextureView(view) },
        ] });
        let plain = group(&nothing);
        let mut enc = c.device.create_command_encoder(&Default::default());
        for p in &passes {
            let (color, depth, steps) = match p {
                Pass::Snap(id) => {
                    if let (Some(s), Some(t)) = (find(*id), &snap) { enc.copy_texture_to_texture(s.tex.as_image_copy(), t.0.as_image_copy(), s.tex.size()) }
                    continue
                }
                Pass::Copy { from, to, at, into, size } => {
                    if let (Some(a), Some(b)) = (find(*from), find(*to)) {
                        let place = |t, [x, y]: [u32; 2]| wgpu::TexelCopyTextureInfo { texture: t, mip_level: 0, origin: wgpu::Origin3d { x: x * k, y: y * k, z: 0 }, aspect: wgpu::TextureAspect::All };
                        enc.copy_texture_to_texture(place(&a.tex, *at), place(&b.tex, *into), wgpu::Extent3d { width: size[0] * k, height: size[1] * k, depth_or_array_layers: 1 });
                    }
                    continue
                }
                Pass::Draw { color, depth, steps } => (color.and_then(find), depth.and_then(find), steps),
            };
            if color.is_none() && depth.is_none() || steps.is_empty() { continue }
            let ink = [color.map(|s| wgpu::RenderPassColorAttachment { view: &s.view, depth_slice: None, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store } })];
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: None, color_attachments: if color.is_some() { &ink } else { &[] },
                depth_stencil_attachment: depth.map(|s| wgpu::RenderPassDepthStencilAttachment { view: &s.view,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store }), stencil_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store }) }),
                ..Default::default()
            });
            pass.set_vertex_buffer(0, data[0].slice(..));
            let (mut was, mut seen) = (None, None);
            for s in steps {
                let pen = Pen { deep: depth.is_some(), ..s.pen };
                if was != Some(pen) { pass.set_pipeline(pens.entry(pen).or_insert_with(|| tools.best(pen))); was = Some(pen) }
                if seen != Some(s.source) {
                    match s.source {
                        Source::Sheet(id) if let Some(t) = find(id) => pass.set_bind_group(0, &group(&t.view), &[]),
                        Source::Snap if let Some(t) = &snap => pass.set_bind_group(0, &group(&t.1), &[]),
                        _ => pass.set_bind_group(0, &plain, &[]),
                    }
                    seen = Some(s.source);
                }
                if pen.mark.is_some() { pass.set_stencil_reference(s.value) }
                pass.set_scissor_rect(s.clip[0] * k, s.clip[1] * k, (s.clip[2] - s.clip[0]) * k, (s.clip[3] - s.clip[1]) * k);
                pass.draw(s.from..s.to, 0..1);
            }
        }
        c.queue.submit([enc.finish()]);
        let mut list = list;
        list.clear();
        bags.lock().unwrap_or_else(|e| e.into_inner()).push(list);
        });
        self.snapped = None;
        let now = self.epoch;
        self.sheets.retain(|s| now.wrapping_sub(s.used) < 240);
    }

    // --- Image montrée ---

    /// Demande l'image montrée. `m` : la mémoire du jeu, quand l'équipe a fini de dessiner à cet endroit.
    pub fn ask(&mut self, m: Option<&Mem>, p: Place) -> bool {
        let Some((id, x, y)) = self.find(p) else { return false };
        let i = self.at(id);
        if x + 480 > self.sheets[i].wide || y + 272 > self.sheets[i].rows { return false }
        self.sheets[i].used = self.epoch;
        if let Some(m) = m { self.refresh(m, id, [y, y + 272]) }
        self.flush();
        let i = self.at(id);
        let tag = (id, self.sheets[i].turn, [x, y, 480, 272]);
        if !self.post.asked(&tag) { let c = &self.tools.chip; self.post.ask(c, |_| {}, &self.sheets[i].tex, tag.2.map(|v| v * self.scale), tag) }
        true
    }
    /// L'image demandée, ou la précédente si la puce tarde.
    pub fn take(&mut self, left: Duration, out: &mut Vec<[u8; 4]>) -> bool {
        if self.post.wait(left) != Some([480 * self.scale, 272 * self.scale]) { return false }
        self.post.give(out);
        true
    }
}

fn four([a, b, c]: [f32; 3]) -> [f32; 4] { [a, b, c, 0.0] }
/// Un point de l'écran d'origine, comme la puce les compte ; `w` : l'éloignement.
fn spot([wide, tall]: [u32; 2], x: f32, y: f32, z: f32, w: f32) -> [f32; 4] {
    [(x * 2.0 / wide as f32 - 1.0) * w, (1.0 - y * 2.0 / tall as f32) * w, (z / 65535.0).clamp(0.0, 1.0) * w, w]
}
