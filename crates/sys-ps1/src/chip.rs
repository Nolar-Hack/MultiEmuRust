//! L'image fine dessinée par la puce graphique.
//!
//! Le processeur garde l'image d'origine, que le jeu relit. La puce en a un reflet, où elle lit les
//! textures, et peint à côté l'image fine. Les tracés s'accumulent et partent d'un bloc, dans une
//! toile de la taille de la zone touchée : la mémoire vidéo entière serait bien trop lourde à manier.

use crate::draw::{Brush, DITHER, Exact, Look, RAW, SEMI, SHADE, TEX, Vertex, Vram, W};
use gpu::{Chip, bytemuck, wgpu};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub type Mask = [u64; 32];

const DIRECT: u32 = 32;
const SOFT: u32 = 64;
const COARSE: u32 = 128;
const PLAIN: u32 = 256;
const FORCE: u32 = 512;
const BARE: u32 = 1024;
const EXPAND: u32 = 2048;
/// Deux bits : 1, les points opaques seulement ; 2, les transparents seulement.
const PART: u32 = 12;
const BLEND: u32 = 14;
const DEPTH: u32 = 16;

const SHADER: &str = include_str!("chip.wgsl");

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Point { at: [f32; 2], uvq: [f32; 3], ends: [f32; 4], color: [f32; 3], info: [u32; 4] }
// SAFETY : que des nombres de quatre octets à la suite.
unsafe impl bytemuck::Zeroable for Point {}
unsafe impl bytemuck::Pod for Point {}

#[repr(C)]
#[derive(Clone, Copy)]
struct Frame { origin: [f32; 2], size: [f32; 2], scale: u32, layer: u32, pad: [u32; 2], view: [u32; 4], fine: [u32; 64] }
unsafe impl bytemuck::Zeroable for Frame {}
unsafe impl bytemuck::Pod for Frame {}

/// Ce qui ne dépend pas de la finesse, préparé une fois pour toutes.
struct Tools { chip: Chip, layout: wgpu::BindGroupLayout, pens: [wgpu::RenderPipeline; 5], show: wgpu::RenderPipeline, dead: Arc<AtomicBool> }

const MIX: usize = 0;
const MINUS: usize = 1;
const CHECK: usize = 2;
const CHECK_PLUS: usize = 3;
const CHECK_MINUS: usize = 4;

/// Exemplaires du reflet : une texture qui change entre deux tracés passe au suivant, sans couper le travail en deux.
const LAYERS: usize = 24;

const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

impl Tools {
    fn get() -> Option<Arc<Self>> {
        static ONE: Mutex<Option<Option<Arc<Tools>>>> = Mutex::new(None);
        let mut one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        if one.as_ref().is_some_and(|t| t.as_ref().is_some_and(|t| t.dead.load(Relaxed))) { *one = None }
        one.get_or_insert_with(|| Self::new().map(Arc::new)).clone()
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
        let texture = |binding, sample_type| wgpu::BindGroupLayoutEntry { binding, visibility: wgpu::ShaderStages::FRAGMENT, count: None,
            ty: wgpu::BindingType::Texture { sample_type, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false } };
        let layout = d.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: None, entries: &[
            wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::VERTEX_FRAGMENT, count: None, ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None } },
            wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::FRAGMENT, count: None,
                ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Uint, view_dimension: wgpu::TextureViewDimension::D2Array, multisampled: false } },
            texture(2, wgpu::TextureSampleType::Float { filterable: false }),
        ] });
        let whole = d.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: None, bind_group_layouts: &[Some(&layout)], immediate_size: 0 });
        let attributes = wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x3, 2 => Float32x4, 3 => Float32x3, 4 => Uint32x4];
        let points = [Some(wgpu::VertexBufferLayout { array_stride: size_of::<Point>() as u64, step_mode: wgpu::VertexStepMode::Vertex, attributes: &attributes })];
        let pipe = |vs, fs, buffers: &[Option<wgpu::VertexBufferLayout>], blend| d.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: None, layout: Some(&whole),
            vertex: wgpu::VertexState { module: &module, entry_point: Some(vs), compilation_options: Default::default(), buffers },
            fragment: Some(wgpu::FragmentState { module: &module, entry_point: Some(fs), compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState { format: FORMAT, blend, write_mask: wgpu::ColorWrites::ALL })] }),
            primitive: Default::default(), depth_stencil: None, multisample: Default::default(), multiview_mask: None, cache: None,
        });
        use wgpu::{BlendFactor::*, BlendOperation::*};
        let rule = |src_factor, dst_factor, operation| wgpu::BlendComponent { src_factor, dst_factor, operation };
        let pen = |fs, color, alpha| pipe("vs", fs, &points, Some(wgpu::BlendState { color, alpha }));
        let (over, kept) = (rule(One, Zero, Add), rule(OneMinusDstAlpha, DstAlpha, Add));
        let pens = [
            pen("both", rule(One, Src1, Add), over),
            pen("one", rule(One, One, ReverseSubtract), over),
            // Le jeu protège des points déjà peints : leur transparence vaut un.
            pen("one", kept, kept),
            pen("one", rule(OneMinusDstAlpha, One, Add), kept),
            pen("one", rule(OneMinusDstAlpha, One, ReverseSubtract), kept),
        ];
        let show = pipe("screen", "show", &[], None);
        Some(Self { layout, pens, show, dead, chip })
    }
}

struct Asked {
    view: [u32; 4],
    tiles: Mask,
    /// Rien n'a changé là depuis la demande.
    good: bool,
    sent: wgpu::SubmissionIndex,
    back: wgpu::Buffer,
    ready: Arc<AtomicBool>,
}
/// Au-delà, l'écran garde l'image d'avant : le jeu ne ralentit pas parce que la puce tarde.
const PATIENCE: Duration = Duration::from_millis(3);
/// Une image de console tient en 16,7 ms : après ce temps de calcul, il n'y a plus rien à attendre.
const DUE: Duration = Duration::from_millis(14);

struct Run { pen: usize, clip: [i32; 4], from: u32 }

pub struct Fine {
    tools: Arc<Tools>,
    s: i32,
    mirror: wgpu::Texture,
    sheet: wgpu::Texture,
    frame: wgpu::Buffer,
    bind: wgpu::BindGroup,
    points: Option<wgpu::Buffer>,
    tiles: Vec<u16>,
    /// Tampons libres pour rapporter les images.
    back: Vec<wgpu::Buffer>,
    /// Toiles déjà faites, par taille.
    canvas: Vec<wgpu::Texture>,
    /// L'exemplaire du reflet en cours, et ses cases dépassées par l'image d'origine.
    layer: u32,
    pub stale: Mask,
    /// Ce que le jeu a envoyé lui-même, et les cases où c'est toujours vrai : inutile d'attendre l'équipe pour les relire.
    pub known: Mask,
    copy: Box<[u16]>,
    reads: Mask,
    writes: Mask,
    list: Vec<Point>,
    runs: Vec<Run>,
    /// Images demandées à la puce, dans l'ordre, et la dernière reçue.
    asked: Vec<Asked>,
    held: Option<Asked>,
}

fn meet(a: &Mask, b: &Mask) -> bool { a.iter().zip(b).any(|(a, b)| a & b != 0) }

impl Fine {
    pub fn new(scale: i32) -> Option<Self> {
        let tools = Tools::get()?;
        let c = &tools.chip;
        use wgpu::TextureUsages as U;
        let mirror = c.layers(W as u32, 512, LAYERS as u32, wgpu::TextureFormat::R16Uint, U::TEXTURE_BINDING | U::COPY_DST);
        let sheet = c.texture(W as u32 * scale as u32, 512 * scale as u32, FORMAT, U::TEXTURE_BINDING | U::COPY_DST | U::COPY_SRC);
        let frame = c.device.create_buffer(&wgpu::BufferDescriptor { label: None, size: size_of::<Frame>() as u64, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let bind = c.device.create_bind_group(&wgpu::BindGroupDescriptor { label: None, layout: &tools.layout, entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: frame.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&mirror.create_view(&wgpu::TextureViewDescriptor { dimension: Some(wgpu::TextureViewDimension::D2Array), ..Default::default() })) },
            wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&sheet.create_view(&Default::default())) },
        ] });
        Some(Self { s: scale, mirror, sheet, frame, bind, points: None, tiles: vec![], back: vec![], canvas: vec![], layer: 0, stale: [!0; 32], known: [0; 32], copy: vec![0; W * 512].into(), reads: [0; 32], writes: [0; 32], list: vec![], runs: vec![], asked: vec![], held: None, tools })
    }
    pub fn dead(&self) -> bool { self.tools.dead.load(Relaxed) }

    /// Avant de changer ces cases du reflet : ce qui les lisait doit partir.
    /// `all` : tout ce que lira le tracé, à remettre en entier dans un nouvel exemplaire.
    pub fn mirror(&mut self, need: &Mask, all: Mask, mem: &Vram) {
        // Le reste du nouvel exemplaire se remplira au besoin.
        let mut need = *need;
        if meet(&self.reads, &need) {
            if self.layer as usize + 1 == LAYERS { self.flush(); self.layer = 0 } else { self.layer += 1 }
            (self.stale, self.reads) = ([!0; 32], [0; 32]);
            need = all;
        }
        for (r, cols) in need.iter().enumerate() {
            let mut left = *cols;
            while left != 0 {
                let x = left.trailing_zeros() as usize;
                let n = (left >> x).trailing_ones() as usize;
                left &= !(if n == 64 { !0 } else { ((1 << n) - 1) << x });
                self.tiles.clear();
                for y in r * 16..r * 16 + 16 { 
                    for x in x..x + n {
                        let at = y * W + x * 16;
                        if self.known[r] >> x & 1 == 0 { self.copy[at..at + 16].copy_from_slice(mem.row(at, 16)) }
                        self.tiles.extend_from_slice(&self.copy[at..at + 16]);
                    }
                }
                self.tools.chip.queue.write_texture(
                    wgpu::TexelCopyTextureInfo { texture: &self.mirror, mip_level: 0, origin: wgpu::Origin3d { x: x as u32 * 16, y: r as u32 * 16, z: self.layer }, aspect: wgpu::TextureAspect::All },
                    bytemuck::cast_slice(&self.tiles), wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(n as u32 * 32), rows_per_image: None },
                    wgpu::Extent3d { width: n as u32 * 16, height: 16, depth_or_array_layers: 1 });
            }
            self.stale[r] &= !cols;
            self.known[r] |= cols;
        }
    }

    /// Ce que le prochain tracé va lire et écrire. `direct` : il lit l'image fine elle-même.
    fn plan(&mut self, reads: &Mask, writes: &Mask, direct: bool) {
        if direct && meet(&self.writes, reads) || self.list.len() > 60_000 { self.flush() }
        for i in 0..32 {
            if !direct { self.reads[i] |= reads[i] }
            self.writes[i] |= writes[i];
        }
    }

    fn run(&mut self, pen: usize, clip: [i32; 4]) {
        if self.runs.last().is_none_or(|r| r.pen != pen || r.clip != clip) { self.runs.push(Run { pen, clip, from: self.list.len() as u32 }) }
    }

    /// Choisit comment mêler les couleurs, et trace autant de fois qu'il le faut.
    fn stroke(&mut self, b: &Brush, flags: u32, corners: &[Point]) {
        let semi = flags & SEMI != 0;
        let mixed = semi && flags & TEX != 0;
        let clip = [b.area[0], b.area[1], b.area[2] + 1, b.area[3] + 1];
        let mut put = |pen, part: u32| {
            self.run(pen, clip);
            self.list.extend(corners.iter().map(|p| Point { info: [p.info[0] | part << PART, p.info[1], p.info[2], p.info[3]], ..*p }));
        };
        let pen = match b.blend { 0 => MIX, 2 if b.check == 0 => MINUS, 2 => CHECK_MINUS, _ if b.check == 0 => MIX, _ => CHECK_PLUS };
        let solid = if b.check == 0 { MIX } else { CHECK };
        match (semi, mixed) {
            (false, _) => put(solid, 0),
            (true, false) => put(pen, 0),
            _ if pen == solid => put(pen, 0),
            _ => { put(solid, 1); put(pen, 2) }
        }
    }

    /// Le jeu envoie ces points : autant les noter tout de suite. `known` : les cases qu'on savait déjà par cœur.
    pub fn note(&mut self, [x, y, w, _]: [u32; 4], first: usize, data: &[u16], mask: u16) {
        for (i, v) in data.iter().enumerate() {
            let i = first + i;
            self.copy[((y as usize + i / w as usize) & 511) * W + ((x as usize + i % w as usize) & 1023)] = v | (mask & 1) << 15;
        }
    }

    fn info(&self, b: &Brush, flags: u32, look: &Look, more: u32) -> [u32; 4] {
        let f = self.layer << 18 | flags & (TEX | SHADE | SEMI | RAW | DITHER) | more | if look.smooth_colors { 0 } else { COARSE } | if b.force != 0 { FORCE } else { 0 } | b.blend << BLEND | b.depth.min(2) << DEPTH;
        let w = b.window.map(|w| w as u32 & 255);
        [f, b.page[0] as u32 | (b.page[1] as u32) << 16, b.palette[0] as u32 | ((b.palette[1] / W) as u32) << 16, w[0] | w[1] << 8 | w[2] << 16 | w[3] << 24]
    }

    #[allow(clippy::too_many_arguments)]
    pub fn triangle(&mut self, b: &Brush, flags: u32, v: &[Vertex; 3], exact: &Exact, look: &Look, direct: bool, reads: &Mask, writes: &Mask) {
        let p: [[f64; 2]; 3] = match exact { Some(e) => e.map(|e| [e[0] as f64, e[1] as f64]), None => v.map(|v| [v.x as f64, v.y as f64]) };
        let [a, c, d] = p;
        let area = (c[0] - a[0]) * (d[1] - a[1]) - (d[0] - a[0]) * (c[1] - a[1]);
        if area.abs() < 1e-3 { return }
        self.plan(reads, writes, direct);
        let edge = 0.5 / self.s as f64;
        // Les positions entières de la console désignent le milieu d'un point.
        let off = edge - if exact.is_some() { 0.0 } else { 0.5 };
        let slope = |k: [f64; 3]| [((c[1] - d[1]) * k[0] + (d[1] - a[1]) * k[1] + (a[1] - c[1]) * k[2]) / area, ((d[0] - c[0]) * k[0] + (a[0] - d[0]) * k[1] + (c[0] - a[0]) * k[2]) / area];
        let shift = |k: [f64; 3]| { let s = slope(k); k.map(|k| (k + (s[0] + s[1]) * off) as f32) };
        let q = match exact { Some(e) if look.straight && flags & TEX != 0 && e.iter().all(|e| e[2] > 0.0) => e.map(|e| e[2].recip() as f64), _ => [1.0; 3] };
        // Des distances minuscules ou immenses se lisent mieux ramenées près de un.
        let near = q[0].max(q[1]).max(q[2]);
        let q = q.map(|q| q / near);
        let (us, vs) = (v.map(|v| v.u as f64), v.map(|v| v.v as f64));
        let of = |k: [f64; 3]| shift(std::array::from_fn(|i| k[i] * q[i]));
        let (pu, pv, pq) = if flags & TEX != 0 { (of(us), of(vs), shift(q)) } else { ([0.0; 3], [0.0; 3], [1.0; 3]) };
        let tint: [[f32; 3]; 3] = std::array::from_fn(|i| { let k = v.map(|v| v.c[i] as f64); if flags & SHADE != 0 { shift(k) } else { [k[0] as f32; 3] } });
        let ends = |k: [f64; 3]| [k[0].min(k[1]).min(k[2]) as f32, k[0].max(k[1]).max(k[2]) as f32];
        let ([u0, u1], [v0, v1]) = (ends(us), ends(vs));
        let (gu, gv) = (slope(us), slope(vs));
        // Un décor posé à plat n'a pas à être adouci : ses points tombent juste.
        let flat = exact.is_none() && (gu[0].abs() - 1.0).abs() < 0.01 && gu[1] == 0.0 && gv[0] == 0.0 && (gv[1].abs() - 1.0).abs() < 0.01;
        let info = self.info(b, flags, look, if direct { DIRECT } else { 0 } | if look.smooth_textures && !flat && !direct { SOFT } else { 0 });
        let corners: [Point; 3] = std::array::from_fn(|i| Point {
            at: [(p[i][0] + edge) as f32, (p[i][1] + edge) as f32], uvq: [pu[i], pv[i], pq[i]], ends: [u0, v0, u1 + 0.999, v1 + 0.999], color: [tint[0][i], tint[1][i], tint[2][i]], info,
        });
        self.stroke(b, flags, &corners);
    }

    /// Un rectangle droit : place, puis bords de la texture.
    fn quad([x0, y0, x1, y1]: [f32; 4], [u0, v0, u1, v1]: [f32; 4], color: [f32; 3], info: [u32; 4]) -> [Point; 6] {
        [(x0, y0, u0, v0), (x1, y0, u1, v0), (x0, y1, u0, v1), (x0, y1, u0, v1), (x1, y0, u1, v0), (x1, y1, u1, v1)]
            .map(|(x, y, u, v)| Point { at: [x, y], uvq: [u, v, 1.0], ends: [-1e6, -1e6, 1e6, 1e6], color, info })
    }

    #[allow(clippy::too_many_arguments)]
    pub fn rectangle(&mut self, b: &Brush, flags: u32, p: Vertex, size: [i32; 2], flip: u32, look: &Look, direct: bool, reads: &Mask, writes: &Mask) {
        if size[0] <= 0 || size[1] <= 0 { return }
        self.plan(reads, writes, direct);
        let [w, h] = size.map(|s| s as f32);
        let (u0, u1) = if flip & 1 != 0 { let u = (p.u | 1) as f32 + 1.0; (u, u - w) } else { (p.u as f32, p.u as f32 + w) };
        let (v0, v1) = if flip & 2 != 0 { let v = p.v as f32 + 1.0; (v, v - h) } else { (p.v as f32, p.v as f32 + h) };
        let info = self.info(b, flags & !DITHER, look, PLAIN | if direct { DIRECT } else { 0 });
        let (x, y) = (p.x as f32, p.y as f32);
        self.stroke(b, flags, &Self::quad([x, y, x + w, y + h], [u0, v0, u1, v1], p.c.map(|c| c as f32), info));
    }

    /// Un trait garde son épaisseur : un point de la console.
    pub fn line(&mut self, b: &Brush, flags: u32, a: Vertex, z: Vertex, look: &Look, writes: &Mask) {
        self.plan(&[0; 32], writes, false);
        let (dx, dy) = (z.x - a.x, z.y - a.y);
        let flat = dx.abs() >= dy.abs();
        let (a, z) = if if flat { dx < 0 } else { dy < 0 } { (z, a) } else { (a, z) };
        let end = if flags & SHADE != 0 { z.c } else { a.c };
        let info = self.info(b, flags & !TEX, look, 0);
        let at = |v: Vertex, far: i32, side: i32, c: [i32; 3]| {
            let (x, y) = if flat { (v.x + far, v.y + side) } else { (v.x + side, v.y + far) };
            Point { at: [x as f32, y as f32], uvq: [0.0, 0.0, 1.0], color: c.map(|c| c as f32), info, ..Default::default() }
        };
        let k = [at(a, 0, 0, a.c), at(z, 1, 0, end), at(a, 0, 1, a.c), at(z, 1, 1, end)];
        self.stroke(b, flags, &[k[0], k[1], k[2], k[2], k[1], k[3]]);
    }

    pub fn fill(&mut self, x: u32, y: u32, w: u32, h: u32, color: u16, writes: &Mask) {
        self.plan(&[0; 32], writes, false);
        let c = crate::draw::expand(color);
        self.run(MIX, [0, 0, 1024, 512]);
        // La mémoire se replie sur ses bords.
        for (x, y) in [(x as f32, y as f32), (x as f32 - 1024.0, y as f32), (x as f32, y as f32 - 512.0), (x as f32 - 1024.0, y as f32 - 512.0)] {
            if x + w as f32 <= 0.0 || y + h as f32 <= 0.0 { continue }
            self.list.extend(Self::quad([x, y, x + w as f32, y + h as f32], [0.0; 4], [c & 255, c >> 8 & 255, c >> 16 & 255].map(|c| c as f32), [BARE, 0, 0, 0]));
        }
    }

    /// Reprend ces cases, ou ce morceau, depuis l'image d'origine ; le reflet est déjà à jour.
    pub fn expand(&mut self, tiles: &Mask, part: Option<[i32; 4]>) {
        self.plan(tiles, tiles, false);
        self.run(MIX, part.unwrap_or([0, 0, 1024, 512]));
        for (r, cols) in tiles.iter().enumerate() {
            let mut left = *cols;
            while left != 0 {
                let x = left.trailing_zeros();
                let n = (left >> x).trailing_ones();
                left &= !(if n == 64 { !0 } else { ((1 << n) - 1) << x });
                let at = [x as f32 * 16.0, r as f32 * 16.0, (x + n) as f32 * 16.0, r as f32 * 16.0 + 16.0];
                self.list.extend(Self::quad(at, at, [0.0; 3], [EXPAND | self.layer << 18, 0, 0, 0]));
            }
        }
    }

    pub fn copy(&mut self, from: [u32; 2], to: [u32; 2], size: [u32; 2]) {
        self.flush();
        let s = self.s as u32;
        let area = wgpu::Extent3d { width: size[0] * s, height: size[1] * s, depth_or_array_layers: 1 };
        let k = self.canvas(size[0].next_multiple_of(16) * s, size[1].next_multiple_of(16) * s);
        let mut enc = self.tools.chip.device.create_command_encoder(&Default::default());
        enc.copy_texture_to_texture(Self::spot(&self.sheet, from.map(|v| v * s)), Self::spot(&self.canvas[k], [0; 2]), area);
        enc.copy_texture_to_texture(Self::spot(&self.canvas[k], [0; 2]), Self::spot(&self.sheet, to.map(|v| v * s)), area);
        self.tools.chip.queue.submit([enc.finish()]);
    }

    fn spot(texture: &wgpu::Texture, [x, y]: [u32; 2]) -> wgpu::TexelCopyTextureInfo<'_> {
        wgpu::TexelCopyTextureInfo { texture, mip_level: 0, origin: wgpu::Origin3d { x, y, z: 0 }, aspect: wgpu::TextureAspect::All }
    }

    /// Une toile de cette taille, gardée pour la suite.
    fn canvas(&mut self, w: u32, h: u32) -> usize {
        if let Some(k) = self.canvas.iter().position(|t| t.width() == w && t.height() == h) { return k }
        if self.canvas.len() >= 8 { self.canvas.remove(0); }
        use wgpu::TextureUsages as U;
        self.canvas.push(self.tools.chip.texture(w, h, FORMAT, U::RENDER_ATTACHMENT | U::COPY_SRC | U::COPY_DST));
        self.canvas.len() - 1
    }

    /// Envoie tout ce qui attend.
    pub fn flush(&mut self) {
        let (list, runs) = (std::mem::take(&mut self.list), std::mem::take(&mut self.runs));
        let writes = std::mem::replace(&mut self.writes, [0; 32]);
        self.reads = [0; 32];
        let cols = writes.iter().fold(0, |a, b| a | b);
        if cols == 0 || list.is_empty() { return }
        let rows = writes.iter().enumerate().fold(0u32, |a, (r, c)| a | ((*c != 0) as u32) << r);
        let (x0, x1) = (cols.trailing_zeros() as i32 * 16, (64 - cols.leading_zeros()) as i32 * 16);
        let (y0, y1) = (rows.trailing_zeros() as i32 * 16, (32 - rows.leading_zeros()) as i32 * 16);
        let s = self.s;
        let (w, h) = (((x1 - x0) * s) as u32, ((y1 - y0) * s) as u32);
        let k = self.canvas(w, h);
        let c = &self.tools.chip;
        let bytes: &[u8] = bytemuck::cast_slice(&list);
        if self.points.as_ref().is_none_or(|b| b.size() < bytes.len() as u64) {
            self.points = Some(c.device.create_buffer(&wgpu::BufferDescriptor { label: None, size: (bytes.len() as u64).next_power_of_two().max(1 << 18), usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false }));
        }
        let points = self.points.as_ref().unwrap();
        c.queue.write_buffer(points, 0, bytes);
        let frame = Frame { origin: [(x0 * s) as f32, (y0 * s) as f32], size: [w as f32, h as f32], scale: s as u32, layer: 0, pad: [0; 2], view: [0; 4], fine: [0; 64] };
        c.queue.write_buffer(&self.frame, 0, bytemuck::bytes_of(&frame));
        let mut enc = c.device.create_command_encoder(&Default::default());
        let area = wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 };
        let at = [(x0 * s) as u32, (y0 * s) as u32];
        enc.copy_texture_to_texture(Self::spot(&self.sheet, at), Self::spot(&self.canvas[k], [0; 2]), area);
        {
            let view = self.canvas[k].create_view(&Default::default());
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor { label: None, color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: &view, depth_slice: None, resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store } })], ..Default::default() });
            pass.set_bind_group(0, &self.bind, &[]);
            pass.set_vertex_buffer(0, points.slice(..bytes.len() as u64));
            for (i, r) in runs.iter().enumerate() {
                let to = runs.get(i + 1).map_or(list.len() as u32, |r| r.from);
                let (cx0, cy0, cx1, cy1) = (r.clip[0].max(x0), r.clip[1].max(y0), r.clip[2].min(x1), r.clip[3].min(y1));
                if cx1 <= cx0 || cy1 <= cy0 || to == r.from { continue }
                pass.set_pipeline(&self.tools.pens[r.pen]);
                pass.set_scissor_rect(((cx0 - x0) * s) as u32, ((cy0 - y0) * s) as u32, ((cx1 - cx0) * s) as u32, ((cy1 - cy0) * s) as u32);
                pass.draw(r.from..to, 0..1);
            }
        }
        enc.copy_texture_to_texture(Self::spot(&self.canvas[k], [0; 2]), Self::spot(&self.sheet, at), area);
        c.queue.submit([enc.finish()]);
        (self.list, self.runs) = (list, runs);
        self.list.clear();
        self.runs.clear();
    }

    /// Ces cases changent : une image demandée d'avance n'est plus la bonne si elle les montre.
    pub fn touch(&mut self, tiles: &Mask) {
        for a in self.asked.iter_mut().chain(&mut self.held) { a.good = a.good && !meet(&a.tiles, tiles) }
    }

    /// Demande la partie montrée, trous bouchés. `fine` : cases où l'image fine fait foi.
    pub fn ask(&mut self, view: [u32; 4], tiles: &Mask, fine: &Mask) {
        // Ce qui attend ne touche en général pas l'image montrée : il partira juste après elle.
        if meet(&self.writes, tiles) { self.flush() }
        let [x, y, w, h] = view;
        let s = self.s as u32;
        let (wide, high) = (w * s, h * s);
        let k = self.canvas(wide, high);
        let c = &self.tools.chip;
        let mut bits = [0; 64];
        for (r, m) in fine.iter().enumerate() { (bits[r * 2], bits[r * 2 + 1]) = (*m as u32, (*m >> 32) as u32) }
        let frame = Frame { origin: [(x * s) as f32, (y * s) as f32], size: [wide as f32, high as f32], scale: s, layer: self.layer, pad: [0; 2], view: [x * s, y * s, wide, high], fine: bits };
        c.queue.write_buffer(&self.frame, 0, bytemuck::bytes_of(&frame));
        let row = (wide * 4).next_multiple_of(256);
        let size = row as u64 * high as u64;
        self.back.retain(|b| b.size() == size);
        let back = self.back.pop().unwrap_or_else(|| c.device.create_buffer(&wgpu::BufferDescriptor { label: None, size, usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ, mapped_at_creation: false }));
        let mut enc = c.device.create_command_encoder(&Default::default());
        {
            let view = self.canvas[k].create_view(&Default::default());
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor { label: None, color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: &view, depth_slice: None, resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store } })], ..Default::default() });
            pass.set_pipeline(&self.tools.show);
            pass.set_bind_group(0, &self.bind, &[]);
            pass.draw(0..3, 0..1);
        }
        enc.copy_texture_to_buffer(self.canvas[k].as_image_copy(), wgpu::TexelCopyBufferInfo { buffer: &back, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: None } },
            wgpu::Extent3d { width: wide, height: high, depth_or_array_layers: 1 });
        let sent = c.queue.submit([enc.finish()]);
        let ready = Arc::new(AtomicBool::new(false));
        let r = ready.clone();
        back.slice(..).map_async(wgpu::MapMode::Read, move |e| r.store(e.is_ok(), Relaxed));
        self.asked.push(Asked { view, tiles: *tiles, good: true, sent, back, ready });
    }
    /// L'image est déjà demandée, ou déjà là : bien des jeux gardent la même deux fois de suite.
    pub fn asked(&self, view: [u32; 4]) -> bool { self.asked.last().or(self.held.as_ref()).is_some_and(|a| a.good && a.view == view) }

    /// Attend un peu l'image demandée, et donne la plus récente ligne par ligne.
    /// `since` : début du calcul de cette image, dont le retard raccourcit l'attente.
    pub fn take(&mut self, since: Instant, mut line: impl FnMut(usize, &[[u8; 4]])) {
        // La puce commence la suite pendant ce temps.
        self.flush();
        if let Some(last) = self.asked.last() {
            let same = self.held.as_ref().is_some_and(|h| h.view[2..] == last.view[2..]);
            // Trois images d'avance, ou rien à montrer en attendant : là, il faut patienter.
            let must = !same || self.asked.len() > 2 || *EXACT;
            let _ = self.tools.chip.device.poll(wgpu::PollType::Wait { submission_index: Some(last.sent.clone()), timeout: (!must).then(|| DUE.saturating_sub(since.elapsed()).min(PATIENCE)) });
            if let Some(k) = self.asked.iter().rposition(|a| a.ready.load(Relaxed)) {
                for old in self.held.replace(self.asked.remove(k)).into_iter().chain(self.asked.drain(..k)) {
                    old.back.unmap();
                    self.back.push(old.back);
                }
            } else if must {
                self.tools.dead.store(true, Relaxed);
            }
        }
        let Some(h) = &self.held else { return };
        let wide = (h.view[2] * self.s as u32) as usize * 4;
        if let Ok(data) = h.back.slice(..).get_mapped_range() {
            data.chunks(wide.next_multiple_of(256)).enumerate().for_each(|(y, r)| line(y, bytemuck::cast_slice(&r[..wide])));
        }
    }
}
/// `MER_PUCE=2` : toujours attendre, pour comparer des images.
static EXACT: std::sync::LazyLock<bool> = std::sync::LazyLock::new(|| std::env::var("MER_PUCE").is_ok_and(|v| v == "2"));
