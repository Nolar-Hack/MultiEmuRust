//! L'image fine dessinée par la puce graphique.
//!
//! Le processeur garde l'image d'origine, que le jeu relit. La puce refait les mêmes formes en plus fin,
//! dans ses propres images. Tout s'accumule et part d'un bloc, une fois l'image finie.

use crate::pixel::*;
use gpu::{Chip, Post, bytemuck, wgpu};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const SHADER: &str = include_str!("chip.wgsl");
const COLOR: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth24PlusStencil8;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Point { at: [f32; 3], shade: [f32; 4], stw: [f32; 3], info: [u32; 2] }
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Tile { at: [i32; 4], how: [i32; 4], ends: [i32; 4], more: [i32; 4] }
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Kind { mix: [[u32; 4]; 4], prim: [i32; 4], env: [i32; 4], fog: [i32; 4], blend: [i32; 4], center: [i32; 4], width: [i32; 4], rest: [i32; 4], blender: [[u32; 4]; 2], convert: [i32; 4], tex: [i32; 8], flags: [u32; 4] }
// SAFETY : que des nombres de quatre octets à la suite.
unsafe impl bytemuck::Zeroable for Point {}
unsafe impl bytemuck::Pod for Point {}
unsafe impl bytemuck::Zeroable for Tile {}
unsafe impl bytemuck::Pod for Tile {}
unsafe impl bytemuck::Zeroable for Kind {}
unsafe impl bytemuck::Pod for Kind {}

/// De combien les bords débordent, en points de la puce.
const SEAM: f64 = 0.03;
const TEXTURED: u32 = 1;
const EXACT: u32 = 2;
const FLAT: u32 = 4;
const PATCH: u32 = 8;

/// Ce que le jeu a écrit lui-même dans une image : premier point, puis couleurs ou profondeurs.
/// L'équipe le remplit pendant qu'elle dessine l'image d'origine.
#[derive(Default)]
pub struct Patch(pub Mutex<Vec<(u32, Vec<u32>)>>);

/// Une façon de peindre : ce qu'on fait de la profondeur, et si l'image déjà là compte.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
struct Pen { color: bool, depth: bool, test: u8, write: bool, mixed: bool, relief: bool, mark: u8 }
/// Ce qui se pose sur une surface ne se peint que tout près d'elle, devant ou derrière : un premier passage
/// marque les points pas trop loin derrière, un second peint ceux-là s'ils ne sont pas trop loin devant.
const MARK: u8 = 1;
const MARKED: u8 = 2;
const ALWAYS: u8 = 0;
const NEAR: u8 = 1;
const ON: u8 = 2;

struct Decals { color: Arc<Target>, depth: Arc<Target>, pen: Pen, clip: [i32; 4], marks: Vec<Point>, inks: Vec<Point> }

enum Step { Draw { pen: Pen, value: u32, clip: [i32; 4], from: u32, to: u32 }, Patch(Arc<Patch>, bool) }
struct Pass { color: Option<usize>, depth: Option<usize>, steps: Vec<Step> }

struct Sheet { t: Arc<Target>, tex: wgpu::Texture, view: wgpu::TextureView, turn: u64 }

/// Les façons de peindre que presque tous les jeux emploient.
fn usual() -> Vec<Pen> {
    let base = Pen { color: true, depth: true, test: NEAR, write: true, mixed: false, relief: false, mark: 0 };
    let mut v = vec![];
    for (test, write, mixed) in [(NEAR, true, false), (NEAR, false, true), (ALWAYS, false, false), (ALWAYS, false, true), (NEAR, true, true), (NEAR, false, false), (ALWAYS, true, false), (ALWAYS, true, true)] {
        v.push(Pen { test, write, mixed, ..base });
        if test == ALWAYS && !write { v.push(Pen { depth: false, test, write, mixed, ..base }) }
    }
    v.extend([Pen { color: false, test: ALWAYS, ..base }, Pen { test: ON, write: false, mark: MARK, ..base }, Pen { test: ON, write: false, mark: MARKED, ..base }, Pen { test: ON, write: false, mixed: true, mark: MARKED, ..base }]);
    v.extend([true, false].map(|color| Pen { color, test: ALWAYS, relief: true, ..base }));
    v
}

static LOUD: std::sync::LazyLock<bool> = std::sync::LazyLock::new(|| std::env::var("PUCE_DIT").is_ok());

struct Tools { chip: Chip, layout: wgpu::BindGroupLayout, whole: wgpu::PipelineLayout, module: wgpu::ShaderModule, dead: Arc<AtomicBool>, /** Les façons de peindre déjà prêtes. */ pens: Mutex<HashMap<Pen, wgpu::RenderPipeline>> }

impl Tools {
    fn get() -> Option<Arc<Self>> {
        static ONE: Mutex<Option<Option<Arc<Tools>>>> = Mutex::new(None);
        let mut one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        if one.as_ref().is_some_and(|t| t.as_ref().is_some_and(|t| t.dead.load(Relaxed))) { *one = None }
        one.get_or_insert_with(|| {
            let t = Arc::new(Self::new()?);
            // Chacune prend le temps d'une image : les plus courantes se préparent d'avance, à côté du jeu.
            let k = t.clone();
            let _ = std::thread::Builder::new().name("puce".into()).spawn(move || usual().into_iter().for_each(|p| { k.pen(p); }));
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
        let buffer = |binding, ty| wgpu::BindGroupLayoutEntry { binding, visibility: wgpu::ShaderStages::FRAGMENT, count: None, ty: wgpu::BindingType::Buffer { ty, has_dynamic_offset: false, min_binding_size: None } };
        let list = wgpu::BufferBindingType::Storage { read_only: true };
        let layout = d.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: None, entries: &[
            buffer(0, wgpu::BufferBindingType::Uniform), buffer(1, list), buffer(2, list), buffer(3, list),
            wgpu::BindGroupLayoutEntry { binding: 4, visibility: wgpu::ShaderStages::FRAGMENT, count: None,
                ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: false }, view_dimension: wgpu::TextureViewDimension::D2Array, multisampled: false } },
        ] });
        let whole = d.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: None, bind_group_layouts: &[Some(&layout)], immediate_size: 0 });
        Some(Self { layout, whole, module, dead, chip, pens: Mutex::default() })
    }
    fn pen(&self, p: Pen) -> wgpu::RenderPipeline {
        let known = || self.pens.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(k) = known().get(&p) { return k.clone() }
        if *LOUD { eprintln!("NEUF {} {p:?}", std::thread::current().name().unwrap_or("")) }
        let k = self.make(p);
        known().insert(p, k.clone());
        k
    }
    fn make(&self, p: Pen) -> wgpu::RenderPipeline {
        use wgpu::{BlendFactor::*, BlendOperation::Add};
        let attributes = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x4, 2 => Float32x3, 3 => Uint32x2];
        let points = [Some(wgpu::VertexBufferLayout { array_stride: size_of::<Point>() as u64, step_mode: wgpu::VertexStepMode::Vertex, attributes: &attributes })];
        let rule = |src_factor, dst_factor| wgpu::BlendComponent { src_factor, dst_factor, operation: Add };
        let ink = Some(wgpu::ColorTargetState { format: COLOR, blend: p.mixed.then_some(wgpu::BlendState { color: rule(One, Src1), alpha: rule(One, Zero) }), write_mask: if p.relief || p.mark == MARK { wgpu::ColorWrites::empty() } else { wgpu::ColorWrites::ALL } });
        let (one, none) = ([ink], []);
        let face = match p.mark {
            MARK => wgpu::StencilFaceState { compare: wgpu::CompareFunction::Always, fail_op: wgpu::StencilOperation::Keep, depth_fail_op: wgpu::StencilOperation::Keep, pass_op: wgpu::StencilOperation::Replace },
            MARKED => wgpu::StencilFaceState { compare: wgpu::CompareFunction::Equal, ..wgpu::StencilFaceState::IGNORE },
            _ => wgpu::StencilFaceState::IGNORE,
        };
        let stencil = wgpu::StencilState { front: face, back: face, read_mask: if p.mark == MARKED { 255 } else { 0 }, write_mask: if p.mark == MARK { 255 } else { 0 } };
        self.chip.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: None, layout: Some(&self.whole),
            vertex: wgpu::VertexState { module: &self.module, entry_point: Some("vs"), compilation_options: Default::default(), buffers: &points },
            fragment: (p.color || p.relief).then(|| wgpu::FragmentState { module: &self.module, compilation_options: Default::default(),
                entry_point: Some(if p.mark == MARK { "nothing" } else if p.relief { "relief" } else if p.mixed { "both" } else { "solid" }), targets: if p.color { &one } else { &none } }),
            primitive: wgpu::PrimitiveState { unclipped_depth: self.chip.clamps(), ..Default::default() },
            depth_stencil: p.depth.then(|| wgpu::DepthStencilState { format: DEPTH, depth_write_enabled: Some(p.write),
                depth_compare: Some(match p.test { NEAR => wgpu::CompareFunction::Less, ON if p.mark == MARK => wgpu::CompareFunction::GreaterEqual, ON => wgpu::CompareFunction::LessEqual, _ => wgpu::CompareFunction::Always }), stencil, bias: Default::default() }),
            multisample: Default::default(), multiview_mask: None, cache: None,
        })
    }
}

/// Côté des planches de textures, et combien il y en a.
const SIDE: u32 = 2048;
const SHEETS: u32 = 4;
#[derive(Default)]
struct Atlas { shelves: Vec<[u32; 4]>, layer: u32, top: u32, known: HashMap<usize, (Arc<Vec<u32>>, [i32; 3])> }
impl Atlas {
    /// Une place de cette taille, ou rien si tout est plein.
    fn room(&mut self, w: u32, h: u32) -> Option<[i32; 3]> {
        let tall = h.next_power_of_two();
        let i = match self.shelves.iter().position(|s| s[2] == tall && s[3] + w <= SIDE) { Some(i) => i, None => {
            if self.top + tall > SIDE { (self.layer, self.top) = (self.layer + 1, 0) }
            if self.layer >= SHEETS { return None }
            self.shelves.push([self.layer, self.top, tall, 0]);
            self.top += tall;
            self.shelves.len() - 1
        } };
        let s = &mut self.shelves[i];
        s[3] += w;
        Some([(s[3] - w) as i32, s[1] as i32, s[0] as i32])
    }
}

/// Ce que montre une image reprise : sa planche, l'état de celle-ci, et l'endroit.
type Tag = (usize, u64, [u32; 4]);

pub struct Fine {
    tools: Arc<Tools>,
    s: u32,
    /// Listes de points vides, à resservir.
    bags: Arc<Mutex<Vec<Vec<Point>>>>,
    frame: wgpu::Buffer,
    /// Points, réglages, textures, puis valeurs écrites par le jeu.
    data: [wgpu::Buffer; 4],
    bind: Option<wgpu::BindGroup>,
    board: wgpu::Texture,
    atlas: Atlas,
    sheets: Vec<Sheet>,
    passes: Vec<Pass>,
    list: Vec<Point>,
    kinds: Vec<Kind>,
    tiles: Vec<Tile>,
    last: Option<(Arc<Style>, u32)>,
    turn: u64,
    /// Le dernier endroit montré, relatif à son image, pour demander le prochain d'avance.
    seen: Option<[u32; 4]>,
    post: Post<Tag>,
    decals: Option<Decals>,
    /// Valeur du pochoir pour ce groupe-ci : elle change à chaque fois, inutile de l'effacer.
    value: u32,
}

/// Case du tableau de la puce pour une case du nôtre ; 64 en plus quand rouge, vert et bleu s'y suivent.
fn code(i: u8) -> u32 {
    match i { ONE => 24, ZERO => 25, NOISE => 26, LOD => 27, PRIM_LOD => 28, K4 => 29, K5 => 30, CENTER..WIDTH => 32 + (i - CENTER) as u32, WIDTH.. => 36 + (i - WIDTH) as u32, _ => i as u32 }
}

/// De combien une marque peut s'écarter de la surface où elle est posée.
fn margin(dz: i32) -> f32 { (8 << dz).max(64) as f32 }

impl Fine {
    pub fn new(s: u32) -> Option<Self> {
        let tools = Tools::get()?;
        let c = &tools.chip;
        use wgpu::{BufferUsages as B, TextureUsages as U};
        let make = |size: u64, usage| c.device.create_buffer(&wgpu::BufferDescriptor { label: None, size, usage: usage | B::COPY_DST, mapped_at_creation: false });
        let frame = make(16, B::UNIFORM);
        c.queue.write_buffer(&frame, 0, bytemuck::cast_slice(&[s, 0, 0, 0]));
        let data = [make(1 << 20, B::VERTEX), make(1 << 16, B::STORAGE), make(1 << 16, B::STORAGE), make(1 << 20, B::STORAGE)];
        let board = c.layers(SIDE, SIDE, SHEETS, COLOR, U::TEXTURE_BINDING | U::COPY_DST);
        Some(Self { s, bags: Arc::default(), frame, data, bind: None, board, atlas: Atlas::default(), sheets: vec![], passes: vec![], list: vec![], kinds: vec![], tiles: vec![], last: None, turn: 0, seen: None, post: Post::new(&tools.chip), decals: None, value: 0, tools })
    }
    pub fn dead(&self) -> bool { self.tools.dead.load(Relaxed) }
    /// De quoi remplir un bon morceau d'image : autant l'envoyer.
    pub fn full(&self) -> bool { self.list.len() > 200_000 || self.kinds.len() > 6000 }

    // --- Ce qu'on dessine, et où ---

    fn sheet(&mut self, t: &Arc<Target>) -> usize {
        if let Some(i) = self.sheets.iter().position(|s| Arc::ptr_eq(&s.t, t)) { return i }
        use wgpu::TextureUsages as U;
        let tex = self.tools.chip.texture(t.pitch * self.s, t.rows * self.s, if t.depth { DEPTH } else { COLOR }, if t.depth { U::RENDER_ATTACHMENT } else { U::RENDER_ATTACHMENT | U::COPY_SRC });
        self.sheets.push(Sheet { t: t.clone(), view: tex.create_view(&Default::default()), tex, turn: 0 });
        self.sheets.len() - 1
    }
    fn pass(&mut self, color: &Arc<Target>, depth: Option<&Arc<Target>>) -> &mut Pass {
        // Le jeu efface les profondeurs comme il peindrait une image.
        let (c, z) = if color.depth { (None, Some(self.sheet(color))) } else { (Some(self.sheet(color)), depth.filter(|z| z.rows == color.rows).map(|z| self.sheet(z))) };
        self.turn += 1;
        for i in [c, z].into_iter().flatten() { self.sheets[i].turn = self.turn }
        if self.passes.last().is_none_or(|p| p.color != c || p.depth != z) { self.passes.push(Pass { color: c, depth: z, steps: vec![] }) }
        self.passes.last_mut().unwrap()
    }
    fn draw(&mut self, color: &Arc<Target>, depth: Option<&Arc<Target>>, pen: Pen, clip: [i32; 4], corners: &[Point]) {
        self.settle();
        self.put(color, depth, pen, 0, clip, corners);
    }
    /// Les ombres et marques au sol qui se suivent partent ensemble.
    fn settle(&mut self) {
        let Some(d) = self.decals.take() else { return };
        self.value = self.value % 255 + 1;
        self.put(&d.color, Some(&d.depth), Pen { mark: MARK, mixed: false, ..d.pen }, self.value, d.clip, &d.marks);
        self.put(&d.color, Some(&d.depth), Pen { mark: MARKED, ..d.pen }, self.value, d.clip, &d.inks);
    }
    fn put(&mut self, color: &Arc<Target>, depth: Option<&Arc<Target>>, pen: Pen, value: u32, clip: [i32; 4], corners: &[Point]) {
        let from = self.list.len() as u32;
        self.list.extend_from_slice(corners);
        let to = self.list.len() as u32;
        let p = self.pass(color, depth);
        let pen = Pen { color: p.color.is_some(), depth: p.depth.is_some(), ..pen };
        let pen = if pen.depth { pen } else { Pen { test: ALWAYS, write: false, mark: if pen.mark == MARK { return } else { 0 }, ..pen } };
        match p.steps.last_mut() {
            Some(Step::Draw { pen: k, value: v, clip: c, to: end, .. }) if *k == pen && *v == value && *c == clip && *end == from => *end = to,
            _ => p.steps.push(Step::Draw { pen, value, clip, from, to }),
        }
    }
    /// Reprend ce que le jeu a écrit lui-même.
    pub fn patch(&mut self, t: &Arc<Target>, patch: Arc<Patch>) {
        self.settle();
        let depth = t.depth;
        self.pass(t, None).steps.push(Step::Patch(patch, depth));
    }

    // --- Réglages et textures ---

    fn texture(&mut self, t: &Tex) -> i32 {
        let id = Arc::as_ptr(&t.data) as usize;
        let raw = t.wrap != -1;
        let (w, h) = if raw { (0x800, 2) } else { (t.width.max(1) as u32, (t.data.len() as u32 / t.width.max(1) as u32).max(1)) };
        if t.data.is_empty() || w > SIDE || h > SIDE || t.data.len() < (w * h) as usize { return -1 }
        let at = match self.atlas.known.get(&id) { Some(k) => k.1, None => {
            let Some(at) = self.atlas.room(w, h) else { return -2 };
            let (tools, board, data) = (self.tools.clone(), self.board.clone(), t.data.clone());
            self.post.run(move || tools.chip.queue.write_texture(
                wgpu::TexelCopyTextureInfo { texture: &board, mip_level: 0, origin: wgpu::Origin3d { x: at[0] as u32, y: at[1] as u32, z: at[2] as u32 }, aspect: wgpu::TextureAspect::All },
                bytemuck::cast_slice(&data[..(w * h) as usize]), wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w * 4), rows_per_image: None }, wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 }));
            // Gardée ici, son adresse ne servira à aucune autre.
            self.atlas.known.insert(id, (t.data.clone(), at));
            at
        } };
        let bit = |b: bool, v: i32| if b { v } else { 0 };
        self.tiles.push(Tile {
            at: [at[0], at[1], at[2], h as i32], how: [t.shift[0], t.shift[1], t.mask[0], t.mask[1]], ends: [t.low[0], t.low[1], t.last[0], t.last[1]],
            more: [bit(t.mirror[0], 1) | bit(t.clamp[0], 2) | bit(t.mirror[1], 4) | bit(t.clamp[1], 8) | bit(raw, 16) | bit(t.yuv, 32), t.width, t.from, 0],
        });
        self.tiles.len() as i32 - 1
    }
    /// Rien quand les planches de textures sont pleines.
    fn style(&mut self, st: &Arc<Style>) -> Option<u32> {
        if let Some((s, i)) = &self.last && Arc::ptr_eq(s, st) { return Some(*i) }
        let mut tex = [-1; 8];
        // Rangées à partir de la première : la puce compte les versions, pas les cases de la console.
        for (k, t) in tex.iter_mut().enumerate() {
            if let Some(Some(x)) = st.tex.get((st.tile + k) & 7) { *t = self.texture(x) }
            if *t == -2 { return None }
        }
        let mut mix = [[0; 4]; 4];
        for p in 0..2 { for i in 0..4 {
            let [r, g, _, a] = std::array::from_fn(|k| st.mix[p][k][i]);
            (mix[p * 2][i], mix[p * 2 + 1][i]) = (code(r) | if r == g { 0 } else { 64 }, code(a));
        } }
        let f = &st.fixed;
        let four = |i: u8| std::array::from_fn(|k| f[i as usize + k]);
        let three = |i: u8| [f[i as usize], f[i as usize + 1], f[i as usize + 2], 0];
        let bits = [st.cycles == 2, st.copy, st.force, st.persp, st.lod, st.detail, st.sharpen, st.alpha_cvg, st.cvg_alpha, st.uses.tex0, st.uses.tex1];
        self.kinds.push(Kind {
            mix, prim: four(PRIM), env: four(ENV), fog: st.fog, blend: st.blend, center: three(CENTER), width: three(WIDTH), rest: [f[PRIM_LOD as usize], f[K4 as usize], f[K5 as usize], st.min_level],
            blender: st.blender.map(|b| b.map(|v| v as u32)), convert: st.convert, tex,
            flags: [bits.iter().enumerate().fold(0, |a, (i, b)| a | (*b as u32) << i), st.levels as u32 | (st.alpha_test as u32) << 8, st.filter as u32, st.field.unwrap_or(2)],
        });
        let i = self.kinds.len() as u32 - 1;
        self.last = Some((st.clone(), i));
        Some(i)
    }

    // --- Formes ---

    /// `at` : le milieu d'un point de la puce est le coin d'un point de la console.
    fn point(&self, st: &Style, sh: &Shape, [x, y]: [f64; 2], info: [u32; 2]) -> Point {
        let s = self.s as f64;
        let (nx, ny) = ((x - 0.5) / s, (y - 0.5) / s);
        let v = |k: usize| { let p = &sh.planes[k]; (p.at + p.dx * nx + p.dy * ny) as f32 };
        let (z, dz) = match st.z_prim { Some((z, dz)) => (z as f32, dz), None => (v(7) / 8192.0, sh.dz) };
        // Certains jeux posent des sommets derrière la caméra : la puce borne chaque point, pas les sommets.
        let free = self.tools.chip.clamps();
        let z = if free { z } else { z.clamp(0.0, 0x3FFFE as f32) };
        // Ce qui se pose sur une surface passe un peu devant elle.
        let z = z - if st.z_mode == 3 { margin(dz) } else { 0.0 };
        Point { at: self.spot(&st.color, x, y, if free { z } else { z.max(0.0) } / 262_144.0), shade: [v(0), v(1), v(2), v(3)], stw: [v(4), v(5), v(6)], info }
    }
    fn spot(&self, t: &Target, x: f64, y: f64, z: f32) -> [f32; 3] {
        let s = self.s as f64;
        [(x / (t.pitch as f64 * s) * 2.0 - 1.0) as f32, (1.0 - y / (t.rows as f64 * s) * 2.0) as f32, z]
    }
    fn clip(&self, st: &Style) -> [i32; 4] {
        let s = self.s as i32;
        [(st.clip[0] * s + 3) >> 2, (st.clip[1] >> 2) * s, (st.clip[2] * s + 3) >> 2, ((st.clip[3] + 3) >> 2) * s]
    }
    fn paint(&mut self, st: &Arc<Style>, dz: i32, corners: &[Point]) {
        let pen = Pen { color: true, depth: true, relief: false, mixed: st.uses.memory && !st.copy, write: st.z_set && st.z_mode != 3, test: if !st.z_cmp { ALWAYS } else if st.z_mode == 3 { ON } else { NEAR }, mark: 0 };
        if pen.test == ON && let Some(z) = &st.depth {
            let clip = self.clip(st);
            if self.decals.as_ref().is_some_and(|d| !Arc::ptr_eq(&d.color, &st.color) || !Arc::ptr_eq(&d.depth, z) || (d.pen, d.clip) != (pen, clip)) { self.settle() }
            let d = self.decals.get_or_insert_with(|| Decals { color: st.color.clone(), depth: z.clone(), pen, clip, marks: vec![], inks: vec![] });
            d.inks.extend_from_slice(corners);
            // `point` les a déjà avancés d'une marge ; il faut les reculer d'autant.
            let back = 2.0 * margin(st.z_prim.map_or(dz, |z| z.1)) / 262_144.0;
            d.marks.extend(corners.iter().map(|p| Point { at: [p.at[0], p.at[1], p.at[2] + back], ..*p }));
            return;
        }
        self.draw(&st.color, st.depth.as_ref(), pen, self.clip(st), corners);
    }

    /// Bords en 65536es de point : position et pente. Rend faux s'il faut d'abord vider les planches de textures.
    pub fn triangle(&mut self, st: &Arc<Style>, sh: &Shape, [yh, ym, yl]: [i32; 3], major: [i32; 2], minor: [[i32; 2]; 2], left: bool, seed: u32) -> bool {
        if st.color.depth || yh >= yl { return true }
        let Some(k) = self.style(st) else { return false };
        let info = [k, sh.textured as u32 * TEXTURED | seed & !15];
        let s = self.s as f64;
        let along = |e: [i32; 2], from: i32, y: i32| (e[0] as f64 + e[1] as f64 * (y - from) as f64 / 4.0) / 65536.0 * s + 0.5;
        let base = yh >> 2 << 2;
        let at = |y: i32| y as f64 / 4.0 * s + 0.5;
        let mut corners = [Point::default(); 12];
        let mut n = 0;
        for (e, from, y0, y1) in [(minor[0], base, yh, ym.min(yl)), (minor[1], ym, ym.max(yh), yl)] {
            if y0 >= y1 { continue }
            let (a0, a1, mut b0, mut b1) = (along(major, base, y0), along(major, base, y1), along(e, from, y0), along(e, from, y1));
            // Deux triangles voisins calculent chacun leur bord : un cheveu de plus évite les trous entre eux.
            // Pas sur ce qui se mélange : la bande commune, peinte deux fois, se verrait.
            let more = if st.uses.memory && !st.copy { 0.0 } else { SEAM * if left { 1.0 } else { -1.0 } };
            let (a0, a1) = (a0 - more, a1 - more);
            (b0, b1) = (b0 + more, b1 + more);
            // Les côtés croisés ne peignent rien.
            if left { (b0, b1) = (b0.max(a0), b1.max(a1)) } else { (b0, b1) = (b0.min(a0), b1.min(a1)) }
            let mut put = |p: [(f64, f64); 3]| for q in p { corners[n] = self.point(st, sh, [q.0, q.1], info); n += 1 };
            let (t, b) = (at(y0), at(y1));
            if b0 != a0 { put([(a0, t), (b0, t), (a1, b)]) }
            if b1 != a1 { put([(b0, t), (b1, b), (a1, b)]) }
        }
        if n > 0 { self.paint(st, sh.dz, &corners[..n]) }
        true
    }

    /// Bornes en quarts de point : tout point touché est peint.
    pub fn rectangle(&mut self, st: &Arc<Style>, sh: &Shape, x: [i32; 2], y: [i32; 2], seed: u32) -> bool {
        if st.color.depth { return true }
        let Some(k) = self.style(st) else { return false };
        let s = self.s as i32;
        let [cx0, cy0, cx1, cy1] = st.clip;
        let (x0, x1) = ((x[0].max(cx0) * s) >> 2, (x[1].min(cx1) * s + 3) >> 2);
        let (y0, y1) = ((y[0].max(cy0) >> 2).max(0) * s, ((y[1].min(cy1) + 3) >> 2) * s);
        if x0 >= x1 || y0 >= y1 { return true }
        let info = [k, sh.textured as u32 * TEXTURED | (sh.textured && sh.exact) as u32 * EXACT | seed & !15];
        let c = [[x0, y0], [x1, y0], [x0, y1], [x0, y1], [x1, y0], [x1, y1]].map(|p| self.point(st, sh, p.map(f64::from), info));
        self.paint(st, sh.dz, &c);
        true
    }

    /// Un aplat : bornes en points, droite et bas exclus.
    pub fn fill(&mut self, t: &Arc<Target>, z: Option<&Arc<Target>>, value: u32, x: [i32; 2], y: [i32; 2]) {
        if x[0] >= x[1] || y[0] >= y[1] { return }
        let s = self.s as i32;
        let half = [value >> 16, value & 0xFFFF];
        let far = unpack_z(half[0] as i32);
        let far = if far >= 0x3FFFF { 1.0 } else { far as f32 / 262_144.0 };
        let shade = |v: u32| { let c = full(v, t.bytes); [c & 255, c >> 8 & 255, c >> 16 & 255].map(|c| c as f32) };
        let (a, b) = match t.bytes { 2 => (shade(half[0]), shade(half[1])), 1 => (shade(value >> 24), shade(value >> 16 & 255)), _ => (shade(value), shade(value)) };
        let c = [[x[0], y[0]], [x[1], y[0]], [x[0], y[1]], [x[0], y[1]], [x[1], y[0]], [x[1], y[1]]]
            .map(|p| Point { at: self.spot(t, (p[0] * s) as f64, (p[1] * s) as f64, if t.depth { far } else { 0.0 }), shade: [a[0], a[1], a[2], 0.0], stw: b, info: [0, FLAT] });
        let pen = Pen { color: true, depth: true, test: ALWAYS, write: t.depth, mixed: false, relief: false, mark: 0 };
        self.draw(t, z, pen, [0, 0, t.pitch as i32 * s, t.rows as i32 * s], &c);
    }

    // --- Envoi ---

    /// Les planches de textures repartent de zéro. À n'appeler qu'après un envoi.
    pub fn empty(&mut self) { self.atlas = Atlas::default(); self.last = None }

    /// Envoie tout ce qui attend. L'équipe a fini l'image d'origine : les morceaux écrits par le jeu sont connus.
    pub fn flush(&mut self) {
        self.settle();
        let mut passes = std::mem::take(&mut self.passes);
        if passes.is_empty() { return }
        let mut extra: Vec<u32> = vec![];
        for p in &mut passes {
            for step in &mut p.steps {
                let Step::Patch(patch, depth) = step else { continue };
                let depth = *depth;
                let i = if depth { p.depth } else { p.color };
                let Some(t) = i.map(|i| self.sheets[i].t.clone()) else { continue };
                let from = self.list.len() as u32;
                for (at, v) in patch.0.lock().unwrap_or_else(|e| e.into_inner()).drain(..) {
                    let s = self.s;
                    let (x, y) = (at % t.pitch, at / t.pitch);
                    let info = [(extra.len() as u32).wrapping_sub(x), PATCH];
                    let (x0, y0, x1, y1) = ((x * s) as f64, (y * s) as f64, ((x + v.len() as u32) * s) as f64, ((y + 1) * s) as f64);
                    let c = [[x0, y0], [x1, y0], [x0, y1], [x0, y1], [x1, y0], [x1, y1]].map(|p| Point { at: self.spot(&t, p[0], p[1], 0.0), info, ..Default::default() });
                    self.list.extend(c);
                    extra.extend(v);
                }
                let pen = Pen { color: p.color.is_some(), depth: p.depth.is_some(), test: ALWAYS, write: depth, mixed: false, relief: depth, mark: 0 };
                *step = Step::Draw { pen, value: 0, clip: [0, 0, (t.pitch * self.s) as i32, (t.rows * self.s) as i32], from, to: self.list.len() as u32 };
            }
        }
        let c = &self.tools.chip;
        let sizes = [size_of_val(&self.list[..]), size_of_val(&self.kinds[..]), size_of_val(&self.tiles[..]), size_of_val(&extra[..])];
        for (b, n) in self.data.iter_mut().zip(sizes) {
            if b.size() < n as u64 {
                *b = c.device.create_buffer(&wgpu::BufferDescriptor { label: None, size: (n as u64).next_power_of_two(), usage: b.usage(), mapped_at_creation: false });
                self.bind = None;
            }
        }
        let bind = self.bind.get_or_insert_with(|| c.device.create_bind_group(&wgpu::BindGroupDescriptor { label: None, layout: &self.tools.layout, entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: self.frame.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 1, resource: self.data[1].as_entire_binding() },
            wgpu::BindGroupEntry { binding: 2, resource: self.data[2].as_entire_binding() },
            wgpu::BindGroupEntry { binding: 3, resource: self.data[3].as_entire_binding() },
            wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::TextureView(&self.board.create_view(&wgpu::TextureViewDescriptor { dimension: Some(wgpu::TextureViewDimension::D2Array), ..Default::default() })) },
        ] })).clone();
        // Le reste se fait à côté du jeu.
        let (tools, data) = (self.tools.clone(), self.data.clone());
        let sheets: Vec<_> = self.sheets.iter().map(|s| (s.view.clone(), s.tex.width() as i32, s.tex.height() as i32)).collect();
        let bags = self.bags.clone();
        let empty = bags.lock().unwrap_or_else(|e| e.into_inner()).pop().unwrap_or_default();
        let (list, kinds, tiles) = (std::mem::replace(&mut self.list, empty), std::mem::take(&mut self.kinds), std::mem::take(&mut self.tiles));
        self.post.run(move || {
        let c = &tools.chip;
        let bytes: [&[u8]; 4] = [bytemuck::cast_slice(&list), bytemuck::cast_slice(&kinds), bytemuck::cast_slice(&tiles), bytemuck::cast_slice(&extra)];
        for (b, d) in data.iter().zip(bytes) { if !d.is_empty() { c.queue.write_buffer(b, 0, d) } }
        let mut pens: HashMap<Pen, wgpu::RenderPipeline> = HashMap::new();
        let mut enc = c.device.create_command_encoder(&Default::default());
        for p in &passes {
            let Some(any) = p.color.or(p.depth) else { continue };
            let (wide, high) = (sheets[any].1, sheets[any].2);
            let color = [p.color.map(|i| wgpu::RenderPassColorAttachment { view: &sheets[i].0, depth_slice: None, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store } })];
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: None, color_attachments: if p.color.is_some() { &color } else { &[] },
                depth_stencil_attachment: p.depth.map(|i| wgpu::RenderPassDepthStencilAttachment { view: &sheets[i].0, depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store }), stencil_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store }) }),
                ..Default::default()
            });
            pass.set_bind_group(0, &bind, &[]);
            pass.set_vertex_buffer(0, data[0].slice(..));
            let mut was = None;
            for step in &p.steps {
                let Step::Draw { pen, value, clip, from, to } = step else { continue };
                let (x0, y0, x1, y1) = (clip[0].clamp(0, wide), clip[1].clamp(0, high), clip[2].min(wide), clip[3].min(high));
                if from == to || x1 <= x0 || y1 <= y0 { continue }
                if was != Some(*pen) { pass.set_pipeline(pens.entry(*pen).or_insert_with(|| tools.pen(*pen))); was = Some(*pen) }
                if pen.mark != 0 { pass.set_stencil_reference(*value) }
                pass.set_scissor_rect(x0 as u32, y0 as u32, (x1 - x0) as u32, (y1 - y0) as u32);
                pass.draw(*from..*to, 0..1);
            }
        }
        c.queue.submit([enc.finish()]);
        let mut list = list;
        list.clear();
        bags.lock().unwrap_or_else(|e| e.into_inner()).push(list);
        });
        self.last = None;
        // Les images que plus personne n'utilise.
        self.sheets.retain(|s| Arc::strong_count(&s.t) > 1);
    }

    // --- Image montrée ---

    /// Demande cette partie d'une image, en points d'origine ; tout ce qui la peint est déjà parti.
    pub fn ask(&mut self, t: &Arc<Target>, view: [u32; 4]) -> bool {
        let Some(s) = self.sheets.iter().find(|s| Arc::ptr_eq(&s.t, t)) else { return false };
        self.seen = Some(view);
        let tag = (Arc::as_ptr(t) as usize, s.turn, view);
        if !self.post.asked(&tag) { self.post.ask(&self.tools.chip, |_| {}, &s.tex, view.map(|v| v * self.s), tag) }
        true
    }
    /// L'image vient d'être finie : elle sera sans doute montrée au même endroit que la précédente.
    pub fn guess(&mut self, t: &Arc<Target>) {
        if let Some(v) = self.seen && !t.depth && v[0] + v[2] <= t.pitch && v[1] + v[3] <= t.rows { self.ask(t, v); }
    }
    /// L'image demandée, ou la précédente si la puce tarde. Faux si rien ne vient, ou si elle n'a pas cette taille.
    pub fn take(&mut self, left: Duration, size: [u32; 2], out: &mut Vec<[u8; 4]>) -> bool {
        // Une image de l'ancienne taille ne vaut rien : on attend la nouvelle.
        let mut got = self.post.wait(left);
        if got.is_some() && got != Some(size) { got = self.post.wait(Duration::from_millis(200)) }
        if got != Some(size) { return false }
        self.post.give(out);
        true
    }
}
