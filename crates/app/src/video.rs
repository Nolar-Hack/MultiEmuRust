//! Rendu : image du jeu, shader libretro, puis bezel par-dessus.

use crate::bezel::{self, Bezel, Rect, Source};
use crate::config::SHADER_PARAM;
use emu_core::{Frame, Settings, Value};
use librashader::presets::{ShaderFeatures, ShaderPreset, get_parameter_meta};
use librashader::preprocess::ShaderParameter;
use librashader::runtime::wgpu::{FilterChain, FrameOptions, WgpuOutputView};
use librashader::runtime::{FilterChainParameters, Size, Viewport};
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub struct Gpu {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    trouble: Arc<Mutex<Trouble>>,
}

/// Ce que la carte graphique signale hors de tout appel.
#[derive(Default)]
pub struct Trouble {
    /// Pilote mis à jour ou planté : il faut tout recréer.
    pub lost: bool,
    pub error: Option<String>,
}

impl Gpu {
    pub fn new(instance: &wgpu::Instance, surface: Option<&wgpu::Surface>) -> Result<(Self, wgpu::Adapter), String> {
        pollster::block_on(async {
            let adapter = instance
                .request_adapter(&wgpu::RequestAdapterOptions {
                    power_preference: wgpu::PowerPreference::HighPerformance,
                    compatible_surface: surface,
                    ..Default::default()
                })
                .await
                .map_err(|e| format!("aucune carte graphique utilisable : {e}"))?;
            // Utiles à certains shaders, absentes de certaines puces mobiles.
            let wanted = wgpu::Features::ADDRESS_MODE_CLAMP_TO_BORDER
                | wgpu::Features::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES
                | wgpu::Features::FLOAT32_FILTERABLE;
            let (device, queue) = adapter
                .request_device(&wgpu::DeviceDescriptor {
                    required_features: adapter.features() & wanted,
                    required_limits: adapter.limits(),
                    ..Default::default()
                })
                .await
                .map_err(|e| format!("carte graphique : {e}"))?;
            let trouble = Arc::new(Mutex::new(Trouble::default()));
            let lock = |t: &Arc<Mutex<Trouble>>, f: &dyn Fn(&mut Trouble)| f(&mut t.lock().unwrap_or_else(|e| e.into_inner()));
            // Sans cela, une erreur d'affichage arrête tout le programme.
            let t = trouble.clone();
            device.on_uncaptured_error(Arc::new(move |e: wgpu::Error| {
                let text = e.to_string();
                crate::log(&text);
                lock(&t, &|t| t.error = Some(format!("affichage : {}", text.lines().next().unwrap_or_default())));
            }));
            let t = trouble.clone();
            device.set_device_lost_callback(move |_, _| lock(&t, &|t| t.lost = true));
            Ok((Self { device, queue, trouble }, adapter))
        })
    }

    pub fn trouble(&self) -> Trouble {
        // La perte de la carte n'est signalée qu'à celui qui l'interroge.
        let _ = self.device.poll(wgpu::PollType::Poll);
        std::mem::take(&mut *self.trouble.lock().unwrap_or_else(|e| e.into_inner()))
    }

    fn texture(&self, w: u32, h: u32, format: wgpu::TextureFormat) -> wgpu::Texture {
        self.device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d { width: w.max(1), height: h.max(1), depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::COPY_DST
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        })
    }

    fn upload(&self, t: &wgpu::Texture, rgba: &[u8]) {
        self.queue.write_texture(
            t.as_image_copy(),
            rgba,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(t.width() * 4), rows_per_image: None },
            t.size(),
        );
    }

    /// Relit une texture RGBA8, pour les captures.
    fn download(&self, t: &wgpu::Texture) -> Result<Vec<u8>, String> {
        let row = (t.width() * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let buf = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: (row * t.height()) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut enc = self.device.create_command_encoder(&Default::default());
        enc.copy_texture_to_buffer(
            t.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buf,
                layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: None },
            },
            t.size(),
        );
        self.queue.submit([enc.finish()]);
        buf.slice(..).map_async(wgpu::MapMode::Read, |_| {});
        self.device.poll(wgpu::PollType::wait_indefinitely()).map_err(|e| e.to_string())?;
        let data = buf.slice(..).get_mapped_range().map_err(|e| e.to_string())?;
        Ok(data.chunks(row as usize).flat_map(|r| &r[..t.width() as usize * 4]).copied().collect())
    }
}

const QUAD: &str = "
struct U { rect: vec4f, tint: vec4f }
@group(0) @binding(0) var<uniform> u: U;
@group(0) @binding(1) var tex: texture_2d<f32>;
@group(0) @binding(2) var smp: sampler;
struct V { @builtin(position) pos: vec4f, @location(0) uv: vec2f }
@vertex fn vs(@builtin(vertex_index) i: u32) -> V {
    let uv = vec2f(f32(i & 1u), f32(i >> 1u));
    let p = u.rect.xy + uv * u.rect.zw;
    return V(vec4f(p.x * 2.0 - 1.0, 1.0 - p.y * 2.0, 0.0, 1.0), uv);
}
@fragment fn fs(v: V) -> @location(0) vec4f {
    // Un point pile entre deux pixels tomberait d'un côté ou de l'autre selon l'arrondi.
    let c = textureSample(tex, smp, v.uv + 0.002 / vec2f(textureDimensions(tex)));
    return vec4f(c.rgb * u.tint.rgb, c.a * u.tint.a);
}";

struct Quad {
    layout: wgpu::BindGroupLayout,
    opaque: wgpu::RenderPipeline,
    blended: wgpu::RenderPipeline,
    nearest: wgpu::Sampler,
    linear: wgpu::Sampler,
}

impl Quad {
    fn new(gpu: &Gpu, format: wgpu::TextureFormat) -> Self {
        let d = &gpu.device;
        let module = d.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("quad"),
            source: wgpu::ShaderSource::Wgsl(QUAD.into()),
        });
        let entry = |binding, ty| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
            ty,
            count: None,
        };
        let layout = d.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &[
                entry(0, wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                }),
                entry(1, wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                }),
                entry(2, wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering)),
            ],
        });
        let pl = d.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipe = |blend| {
            d.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("quad"),
                layout: Some(&pl),
                vertex: wgpu::VertexState {
                    module: &module, entry_point: Some("vs"), compilation_options: Default::default(), buffers: &[],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &module, entry_point: Some("fs"), compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState { format, blend, write_mask: wgpu::ColorWrites::ALL })],
                }),
                primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::TriangleStrip, ..Default::default() },
                depth_stencil: None,
                multisample: Default::default(),
                multiview_mask: None,
                cache: None,
            })
        };
        let sampler = |f| d.create_sampler(&wgpu::SamplerDescriptor { mag_filter: f, min_filter: f, ..Default::default() });
        Self {
            opaque: pipe(None),
            blended: pipe(Some(wgpu::BlendState::ALPHA_BLENDING)),
            layout,
            nearest: sampler(wgpu::FilterMode::Nearest),
            linear: sampler(wgpu::FilterMode::Linear),
        }
    }

    /// `rect` en fraction de la cible, y vers le bas.
    fn bind(&self, gpu: &Gpu, tex: &wgpu::Texture, linear: bool, rect: [f32; 4], tint: [f32; 4]) -> wgpu::BindGroup {
        let ubo = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: None, size: 32, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false,
        });
        gpu.queue.write_buffer(&ubo, 0, bytemuck::cast_slice(&[rect, tint]));
        let sampler = if linear { &self.linear } else { &self.nearest };
        gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: ubo.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&tex.create_view(&Default::default())) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(sampler) },
            ],
        })
    }
}

pub struct Shader {
    chain: FilterChain,
    pub params: Vec<ShaderParameter>,
}

fn load_shader(path: &Path, device: &wgpu::Device, queue: &wgpu::Queue) -> Result<Shader, String> {
    let err = |e: &dyn std::fmt::Display| format!("shader {} : {e}", path.display());
    let features = ShaderFeatures::ORIGINAL_ASPECT_UNIFORMS | ShaderFeatures::FRAMETIME_UNIFORMS;
    let preset = ShaderPreset::try_parse(path, features).map_err(|e| err(&e))?;
    let mut params: Vec<_> = get_parameter_meta(&preset).map_err(|e| err(&e))?.collect();
    params.sort_by(|a, b| a.id.cmp(&b.id));
    let chain = FilterChain::load_from_preset(preset, device, queue, None).map_err(|e| err(&e))?;
    Ok(Shader { chain, params })
}

pub struct Renderer {
    pub format: wgpu::TextureFormat,
    quad: Quad,
    source: Option<wgpu::Texture>,
    output: Option<wgpu::Texture>,
    pub shader: Option<Shader>,
    shader_path: Option<PathBuf>,
    /// Depuis quand ce shader sert.
    shader_since: Option<Instant>,
    pending: Option<Receiver<Result<Shader, String>>>,
    applied: BTreeMap<String, Value>,
    bezel: Option<(wgpu::Texture, Rect)>,
    bezel_key: Option<(Source, u32, u32, u32)>,
    frame_count: usize,
}

impl Renderer {
    pub fn new(gpu: &Gpu, format: wgpu::TextureFormat) -> Self {
        Self {
            format, quad: Quad::new(gpu, format), source: None, output: None, shader: None, shader_path: None,
            shader_since: None,
            pending: None, applied: BTreeMap::new(), bezel: None, bezel_key: None, frame_count: 0,
        }
    }

    /// La carte graphique vient d'être perdue : la faute au shader s'il venait d'arriver.
    pub fn suspect(&self) -> Option<PathBuf> {
        let recent = self.shader_since.is_some_and(|t| t.elapsed() < Duration::from_secs(15));
        self.shader_path.clone().filter(|_| recent && self.shader.is_some())
    }

    pub fn loading(&self) -> bool {
        self.pending.is_some()
    }

    /// Suit le shader choisi. La compilation se fait en arrière-plan : le jeu
    /// continue avec l'ancien rendu pendant ce temps.
    pub fn sync_shader(&mut self, gpu: &Gpu, s: &Settings, shader_dir: &Path, blocked: &HashSet<PathBuf>, wait: bool) -> Result<(), String> {
        let text = s.text("shader.preset");
        let want = (s.bool("shader.enabled") && !text.is_empty()).then(|| shader_dir.join(text)).filter(|p| !blocked.contains(p));
        if want != self.shader_path {
            self.shader_path = want.clone();
            self.pending = None;
            self.applied.clear();
            if let Some(path) = want {
                let (tx, rx) = channel();
                let (device, queue) = (gpu.device.clone(), gpu.queue.clone());
                std::thread::spawn(move || {
                    // Le receveur a pu changer d'avis : résultat alors ignoré.
                    let _ = tx.send(load_shader(&path, &device, &queue));
                });
                self.pending = Some(rx);
            } else {
                self.shader = None;
            }
        }
        if let Some(rx) = &self.pending {
            let r = if wait { rx.recv().map_err(|_| TryRecvError::Disconnected) } else { rx.try_recv() };
            match r {
                Err(TryRecvError::Empty) => {}
                r => {
                    self.pending = None;
                    self.shader = None;
                    self.shader = Some(r.map_err(|_| "le compilateur de shader s'est arrêté".to_string())??);
                    self.shader_since = Some(Instant::now());
                }
            }
        }
        if self.pending.is_none() && let Some(sh) = &self.shader {
            let want: BTreeMap<_, _> = s.0.range(SHADER_PARAM.to_string()..)
                .take_while(|(k, _)| k.starts_with(SHADER_PARAM)).map(|(k, v)| (k.clone(), v.clone())).collect();
            if want != self.applied {
                sh.chain.parameters().update_parameters(|m| {
                    for p in &sh.params {
                        let key = format!("{SHADER_PARAM}{}", p.id);
                        let v = if want.contains_key(&key) { s.float(&key) as f32 } else { p.initial };
                        m.insert(p.id.clone(), v);
                    }
                });
                self.applied = want;
            }
        }
        Ok(())
    }

    pub fn sync_bezel(&mut self, gpu: &Gpu, src: Source, system: &str, w: u32, h: u32, aspect: f32) -> Result<(), String> {
        // Une image de fichier ne dépend pas de la taille de la fenêtre.
        let key = if src == Source::Builtin { (src.clone(), w, h, aspect.to_bits()) } else { (src.clone(), 0, 0, 0) };
        if self.bezel_key.as_ref() == Some(&key) {
            return Ok(());
        }
        self.bezel_key = Some(key);
        self.bezel = None;
        let Bezel { width, height, rgba, hole } = match src {
            Source::None => return Ok(()),
            Source::Builtin => bezel::builtin(system, w, h, aspect),
            Source::File(p) => bezel::load(&p)?,
        };
        if width.max(height) > gpu.device.limits().max_texture_dimension_2d {
            return Err("bezel : image trop grande pour la carte graphique".into());
        }
        let t = gpu.texture(width, height, wgpu::TextureFormat::Rgba8Unorm);
        gpu.upload(&t, &rgba);
        self.bezel = Some((t, hole));
        Ok(())
    }

    /// Place l'image et le bezel, en pixels de la cible.
    pub fn layout(&self, f: &Frame, s: &Settings, aspect: f32, w: f32, h: f32) -> (Rect, Option<Rect>) {
        let full = Rect { x: 0.0, y: 0.0, w, h };
        let (area, bezel) = match &self.bezel {
            None => (full, None),
            Some((t, hole)) => {
                // Le bezel couvre la hauteur ; ce qui dépasse en largeur est coupé.
                let k = h / t.height() as f32;
                let (bw, bx) = (t.width() as f32 * k, (w - t.width() as f32 * k) / 2.0);
                let a = Rect { x: bx + hole.x * k, y: hole.y * k, w: hole.w * k, h: hole.h * k };
                if a.x < 0.0 || a.x + a.w > w + 1.0 {
                    (full, None)
                } else {
                    (a, Some(Rect { x: bx, y: 0.0, w: bw, h }))
                }
            }
        };
        let (iw, ih) = (f.width as f32, f.height as f32);
        let (gw, gh) = match s.text("video.scale") {
            "stretch" => (area.w, area.h),
            "integer" => {
                let k = (area.h / ih).min(area.w / (ih * aspect)).floor().max(1.0);
                // La largeur suit les proportions, arrondie à un multiple si elle en est proche.
                let gw = ih * k * aspect;
                let snapped = (gw / iw).round() * iw;
                (if (snapped - gw).abs() < iw * 0.06 { snapped } else { gw.round() }, ih * k)
            }
            _ => {
                let gh = area.h.min(area.w / aspect);
                (gh * aspect, gh)
            }
        };
        let (gw, gh) = (gw.round(), gh.round());
        let game = Rect { x: (area.x + (area.w - gw) / 2.0).round(), y: (area.y + (area.h - gh) / 2.0).round(), w: gw, h: gh };
        (game, bezel)
    }

    /// Dessine tout dans `target`. `fresh` : l'image du jeu est nouvelle.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &mut self, gpu: &Gpu, enc: &mut wgpu::CommandEncoder, target: &wgpu::TextureView,
        size: (u32, u32), frame: Option<&Frame>, aspect: f32, s: &Settings, fresh: bool,
    ) -> Result<(), String> {
        let mut quads = vec![];
        let (w, h) = (size.0 as f32, size.1 as f32);
        if let Some(f) = frame.filter(|f| f.width > 0) {
            let (fw, fh) = (f.width as u32, f.height as u32);
            if self.source.as_ref().is_none_or(|t| (t.width(), t.height()) != (fw, fh)) {
                self.source = Some(gpu.texture(fw, fh, wgpu::TextureFormat::Rgba8Unorm));
            }
            let src = self.source.as_ref().expect("créée juste avant");
            if fresh {
                gpu.upload(src, bytemuck::cast_slice(&f.pixels));
                self.frame_count += 1;
            }
            let (game, bezel) = self.layout(f, s, aspect, w, h);
            let norm = |r: Rect| [r.x / w, r.y / h, r.w / w, r.h / h];
            if let Some(sh) = &mut self.shader {
                let (gw, gh) = ((game.w as u32).max(1), (game.h as u32).max(1));
                let resized = self.output.as_ref().is_none_or(|t| (t.width(), t.height()) != (gw, gh));
                if resized {
                    self.output = Some(gpu.texture(gw, gh, self.format));
                }
                let out = self.output.as_ref().expect("créée juste avant");
                if fresh || resized {
                    let view = out.create_view(&Default::default());
                    let size = Size::new(gw, gh);
                    let vp = Viewport { x: 0.0, y: 0.0, mvp: None, size, output: WgpuOutputView::new_from_raw(&view, size, self.format) };
                    let opt = FrameOptions { aspect_ratio: aspect, frames_per_second: 60.0, ..Default::default() };
                    sh.chain.frame(src, &vp, enc, self.frame_count, Some(&opt)).map_err(|e| format!("shader : {e}"))?;
                }
                quads.push((false, self.quad.bind(gpu, out, false, norm(game), [1.0; 4])));
            } else {
                let linear = s.text("video.filter") == "linear";
                quads.push((false, self.quad.bind(gpu, src, linear, norm(game), [1.0; 4])));
            }
            if let (Some(r), Some((t, _))) = (bezel, &self.bezel) {
                let b = s.int("bezel.brightness") as f32 / 100.0;
                let tint = [b, b, b, s.int("bezel.opacity") as f32 / 100.0];
                quads.push((true, self.quad.bind(gpu, t, true, norm(r), tint)));
            }
        }
        let [r, g, b] = s.color("video.background").map(|v| v as f64 / 255.0);
        let back = wgpu::Color { r, g, b, a: 1.0 };
        let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("composition"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Clear(back), store: wgpu::StoreOp::Store },
            })],
            ..Default::default()
        });
        for (blend, group) in &quads {
            pass.set_pipeline(if *blend { &self.quad.blended } else { &self.quad.opaque });
            pass.set_bind_group(0, group, &[]);
            pass.draw(0..4, 0..1);
        }
        Ok(())
    }
}

/// Rendu hors écran vers un fichier PNG, avec shader et bezel.
pub struct Offscreen {
    pub gpu: Gpu,
    pub renderer: Renderer,
    target: wgpu::Texture,
}

impl Offscreen {
    pub fn new(w: u32, h: u32) -> Result<Self, String> {
        let instance = wgpu::Instance::default();
        let (gpu, _) = Gpu::new(&instance, None)?;
        let format = wgpu::TextureFormat::Rgba8Unorm;
        Ok(Self { renderer: Renderer::new(&gpu, format), target: gpu.texture(w, h, format), gpu })
    }
    pub fn draw(&mut self, frame: &Frame, aspect: f32, s: &Settings) -> Result<(), String> {
        let mut enc = self.gpu.device.create_command_encoder(&Default::default());
        let view = self.target.create_view(&Default::default());
        let size = (self.target.width(), self.target.height());
        self.renderer.draw(&self.gpu, &mut enc, &view, size, Some(frame), aspect, s, true)?;
        self.gpu.queue.submit([enc.finish()]);
        Ok(())
    }
    pub fn save(&self, path: &Path) -> Result<(), String> {
        let px = self.gpu.download(&self.target)?;
        image::save_buffer(path, &px, self.target.width(), self.target.height(), image::ColorType::Rgba8).map_err(|e| e.to_string())
    }
}

pub fn aspect(s: &Settings, f: &Frame) -> f32 {
    let square = if f.height > 0 { f.width as f32 / f.height as f32 } else { 4.0 / 3.0 };
    match s.text("video.aspect") {
        "pixel" => square,
        "4:3" => 4.0 / 3.0,
        "16:9" => 16.0 / 9.0,
        _ => square * f.pixel_aspect as f32,
    }
}
