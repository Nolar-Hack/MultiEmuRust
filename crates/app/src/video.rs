//! Rendu : image du jeu, shader libretro, puis bezel par-dessus.

use crate::bezel::{self, Bezel, Rect, Source};
use crate::config::SHADER_PARAM;
use emu_core::{Frame, Settings, Value};
use librashader::presets::{ParameterMeta, ShaderFeatures, ShaderPreset, get_parameter_meta};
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
    /// La dernière surface à régler ne l'a pas été.
    refused: bool,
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
            // Pour les essais : se contente de ce qu'offre une puce de téléphone.
            let wanted = if std::env::var_os("MULTIEMURUST_MOBILE").is_some() { wgpu::Features::empty() } else { wanted };
            let (device, queue) = adapter
                .request_device(&wgpu::DeviceDescriptor {
                    required_features: adapter.features() & wanted,
                    required_limits: match std::env::var_os("MULTIEMURUST_MOBILE") {
                        // Comme l'Adreno de la Pocket DS.
                        Some(_) => wgpu::Limits { max_inter_stage_shader_variables: 27, ..adapter.limits() },
                        None => adapter.limits(),
                    },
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
                // Celle-ci a son propre remède : voir `configure`.
                if text.contains("Surface::configure") {
                    return lock(&t, &|t| t.refused = true);
                }
                crate::log(&text);
                lock(&t, &|t| t.error = Some(format!("affichage : {}", text.lines().next().unwrap_or_default())));
            }));
            let t = trouble.clone();
            device.set_device_lost_callback(move |_, _| lock(&t, &|t| t.lost = true));
            Ok((Self { device, queue, trouble }, adapter))
        })
    }

    /// Règle une surface. Faux si la carte l'a refusé : elle le fait quand un
    /// autre fil lui donne du travail au même moment, un shader en préparation par exemple.
    pub fn configure(&self, surface: &wgpu::Surface, config: &wgpu::SurfaceConfiguration) -> bool {
        let refused = || std::mem::take(&mut self.trouble.lock().unwrap_or_else(|e| e.into_inner()).refused);
        refused();
        for i in 0..12 {
            surface.configure(&self.device, config);
            if !refused() {
                return true;
            }
            std::thread::sleep(std::time::Duration::from_millis(1 + i));
        }
        false
    }

    pub fn trouble(&self) -> Trouble {
        // La perte de la carte n'est signalée qu'à celui qui l'interroge.
        let _ = self.device.poll(wgpu::PollType::Poll);
        std::mem::take(&mut *self.trouble.lock().unwrap_or_else(|e| e.into_inner()))
    }

    pub fn texture(&self, w: u32, h: u32, format: wgpu::TextureFormat) -> wgpu::Texture {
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
    pub fn download(&self, t: &wgpu::Texture) -> Result<Vec<u8>, String> {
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
struct U { rect: vec4f, tint: vec4f, sharp: vec4f }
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
    let size = vec2f(textureDimensions(tex));
    // Un point pile entre deux pixels tomberait d'un côté ou de l'autre selon l'arrondi.
    var uv = v.uv + 0.002 / size;
    if u.sharp.x > 0.0 {
        // Net et régulier : on ne mélange deux pixels que sur la largeur d'un pixel d'écran.
        let p = v.uv * size;
        let k = max(u.sharp.xy, vec2f(1.0));
        let f = fract(p) - 0.5;
        let edge = 0.5 - 0.5 / k;
        uv = (floor(p) + 0.5 + (f - clamp(f, -edge, edge)) * k) / size;
    }
    let c = textureSample(tex, smp, uv);
    return vec4f(c.rgb * u.tint.rgb, c.a * u.tint.a);
}";

/// Fond d'ambiance : l'image réduite à quelques points, puis étalée sans arêtes.
const BLUR: &str = "
struct U { rect: vec4f, tint: vec4f, sharp: vec4f }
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
    var sum = vec3f(0.0);
    var total = 0.0;
    for (var y = -4; y <= 4; y++) {
        for (var x = -4; x <= 4; x++) {
            let d = vec2f(f32(x), f32(y));
            let w = exp(-dot(d, d) * 0.12);
            sum += w * textureSampleLevel(tex, smp, clamp(v.uv + d * u.sharp.xy, vec2f(0.01), vec2f(0.99)), 0.0).rgb;
            total += w;
        }
    }
    // Un bruit d'un demi-niveau évite les bandes dans les dégradés.
    let n = fract(sin(dot(v.pos.xy, vec2f(12.9898, 78.233))) * 43758.5453) - 0.5;
    return vec4f(sum / total * u.tint.rgb + n / 255.0, u.tint.a);
}";

/// Reflet du jeu dans le bord du cadre : l'image retournée comme dans un miroir, de plus en plus floue.
const MIRROR: &str = "
struct U { rect: vec4f, tint: vec4f, sharp: vec4f }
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
    // Zéro et un tombent sur les bords de l'image.
    let p = (v.uv - u.sharp.xy) / (1.0 - 2.0 * u.sharp.xy);
    let out = max(-p, p - 1.0) / u.sharp.xy;
    let far = clamp(max(out.x, out.y), 0.0, 1.0);
    if far <= 0.0 { return vec4f(0.0, 0.0, 0.0, 1.0); }
    let q = clamp(1.0 - abs(1.0 - abs(p)), vec2f(0.0), vec2f(1.0));
    let r = (0.007 + 0.026 * far) * vec2f(1.0, 1.4);
    var sum = vec3f(0.0);
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            sum += textureSampleLevel(tex, smp, clamp(q + vec2f(f32(x), f32(y)) * r, vec2f(0.01), vec2f(0.99)), 0.0).rgb;
        }
    }
    return vec4f(sum / 9.0 * u.tint.rgb * (1.0 - 0.45 * far), 1.0);
}";

/// Netteté demandée à un rectangle : échantillonnage et taille des pixels d'origine à l'écran.
#[derive(Clone, Copy)]
enum Sample { Nearest, Linear, Sharp([f32; 2]) }

struct Quad {
    layout: wgpu::BindGroupLayout,
    opaque: wgpu::RenderPipeline,
    blended: wgpu::RenderPipeline,
    mirror: wgpu::RenderPipeline,
    /// Vers la petite image intermédiaire, toujours en RGBA8.
    shrink: wgpu::RenderPipeline,
    nearest: wgpu::Sampler,
    linear: wgpu::Sampler,
}

impl Quad {
    fn new(gpu: &Gpu, format: wgpu::TextureFormat) -> Self {
        let d = &gpu.device;
        let compile = |text: &'static str| d.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("quad"),
            source: wgpu::ShaderSource::Wgsl(text.into()),
        });
        let (module, blur) = (compile(QUAD), compile(BLUR));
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
        let pipe = |module: &wgpu::ShaderModule, format, blend| {
            d.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("quad"),
                layout: Some(&pl),
                vertex: wgpu::VertexState {
                    module, entry_point: Some("vs"), compilation_options: Default::default(), buffers: &[],
                },
                fragment: Some(wgpu::FragmentState {
                    module, entry_point: Some("fs"), compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState { format, blend, // La cible reste opaque : certains shaders laissent une transparence quelconque.
                    write_mask: wgpu::ColorWrites::COLOR })],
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
            opaque: pipe(&module, format, None),
            blended: pipe(&module, format, Some(wgpu::BlendState::ALPHA_BLENDING)),
            mirror: pipe(&compile(MIRROR), format, None),
            shrink: pipe(&blur, wgpu::TextureFormat::Rgba8Unorm, None),
            layout,
            nearest: sampler(wgpu::FilterMode::Nearest),
            linear: sampler(wgpu::FilterMode::Linear),
        }
    }

    /// `rect` en fraction de la cible, y vers le bas.
    fn bind(&self, gpu: &Gpu, tex: &wgpu::Texture, sample: Sample, rect: [f32; 4], tint: [f32; 4]) -> wgpu::BindGroup {
        let ubo = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: None, size: 48, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false,
        });
        let sharp = if let Sample::Sharp([x, y]) = sample { [x, y, 0.0, 0.0] } else { [0.0; 4] };
        gpu.queue.write_buffer(&ubo, 0, bytemuck::cast_slice(&[rect, tint, sharp]));
        let sampler = if matches!(sample, Sample::Nearest) { &self.nearest } else { &self.linear };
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

/// Une dernière passe à taille imposée est calculée à cette taille puis étirée,
/// comme dans RetroArch : on ajoute pour cela une passe qui recopie l'image.
fn stretch_last(preset: &mut ShaderPreset, path: &Path) {
    use librashader::presets::{PassConfig, PassMeta, Scale2D, ScaleFactor, ScaleType, Scaling};
    let Some(last) = preset.passes.last() else { return };
    let s = &last.meta.scaling;
    let full = |a: &Scaling| matches!(a.scale_type, ScaleType::Viewport) && f32::from(a.factor) == 1.0;
    let stock = path.ancestors().map(|d| d.join("stock.slang")).find(|p| p.exists());
    if s.valid && !(full(&s.x) && full(&s.y)) && let Some(stock) = stock {
        let one = Scaling { scale_type: ScaleType::Viewport, factor: ScaleFactor::Float(1.0) };
        let meta = PassMeta {
            id: last.meta.id + 1, alias: None, filter: librashader::FilterMode::Linear, wrap_mode: Default::default(), frame_count_mod: 0,
            srgb_framebuffer: false, float_framebuffer: false, mipmap_input: false, scaling: Scale2D { valid: false, x: one.clone(), y: one },
        };
        preset.passes.push(PassConfig { path: stock, meta });
        preset.pass_count += 1;
    }
}

/// Ces shaders dessinent la coque d'une portable, à une taille fixée d'avance par `video_scale`.
const SHELLS: &str = "handheld/console-border/";

/// Sur le jeu seul, il remplit sa place : leur coque sort du cadre et laisse voir notre bordure.
/// Sur tout l'écran, le plus grand agrandissement entier qui laisse voir la leur.
fn shell_scale(whole: bool, screen: (u32, u32), game: (usize, usize)) -> f32 {
    let fit = |s: u32, g: usize| s as f32 / g.max(1) as f32;
    let fit = |k: f32| (fit(screen.0, game.0) * k).min(fit(screen.1, game.1) * k);
    if whole { fit(0.9).floor() } else { fit(1.0) }.clamp(1.0, 20.0)
}

/// Réglages de départ des shaders qui ne vont pas à nos écrans. On peut les changer dans leurs paramètres.
/// - La correction des gris de la famille « Game Boy » divisait la cadence par deux sans que l'œil voie la différence.
/// - Une image de 480 lignes n'en montrait qu'une sur deux, tour à tour : le texte scintillait et perdait des traits.
const OURS: &[(&str, f32)] = &[("fullscreen_matching", 0.0), ("interm", 4.0)];

fn spare(preset: &mut ShaderPreset) {
    for (name, value) in OURS {
        // Ce qu'un préréglage demande lui-même reste comme il l'a voulu.
        if !preset.parameters.iter().any(|p| p.name.as_str() == *name) {
            preset.parameters.push(ParameterMeta { name: (*name).into(), value: *value });
        }
    }
}

/// Corrections de la famille « Game Boy » : texte d'origine, et le nôtre.
/// - Grille des points : quand un trait tombe pile entre deux pixels, l'arrondi en allume deux, et une ligne
///   claire coupe l'écran en son milieu. Un décalage d'un tiers de pixel, qui ne tombe jamais juste, donne à
///   chaque trait un seul pixel.
/// - Coque : son dessin pose sur l'écran un faux reflet de vitre, plus clair en haut à droite, et une ombre en
///   bas. Ce voile presque transparent disparaît ; la coque et l'ombre de ses bords restent.
const MENDED: [(&str, &str); 2] = [
    (
        "mod(vTexCoord.x, dot_size.x) > one_texel.x && mod(vTexCoord.y, dot_size.y * 1.0001) > one_texel.y",
        "mod(vTexCoord.x + one_texel.x * 0.3703, dot_size.x) > one_texel.x && mod(vTexCoord.y + one_texel.y * 0.3703, dot_size.y) > one_texel.y",
    ),
    (
        "mix(frame, border * params.border_brightness, border.a)",
        "mix(frame, border * params.border_brightness, border.a * smoothstep(0.17, 0.4, border.a))",
    ),
];

fn mend(preset: &mut ShaderPreset, path: &Path) {
    if !path.to_string_lossy().replace('\\', "/").contains(SHELLS) { return }
    for pass in &mut preset.passes {
        let Ok(text) = std::fs::read_to_string(&pass.path) else { continue };
        let better = MENDED.iter().fold(text.clone(), |t, (from, to)| t.replace(from, to));
        if better == text { continue }
        let name = pass.path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let ours = pass.path.with_file_name(format!("{name}-multiemurust.slang"));
        // Dossier protégé : le shader d'origine reste, avec ses défauts.
        if std::fs::read_to_string(&ours).is_ok_and(|t| t == better) || std::fs::write(&ours, &better).is_ok() {
            pass.path = ours;
        }
    }
}

fn load_shader(path: &Path, device: &wgpu::Device, queue: &wgpu::Queue) -> Result<Shader, String> {
    // Le message utile est souvent tout au bout de la chaîne des causes.
    let err = |e: &dyn std::error::Error| {
        let mut text = format!("shader {} : {e}", path.display());
        let mut next = e.source();
        while let Some(s) = next {
            text += &format!(" : {s}");
            next = s.source();
        }
        text
    };
    let features = ShaderFeatures::ORIGINAL_ASPECT_UNIFORMS | ShaderFeatures::FRAMETIME_UNIFORMS;
    let mut preset = ShaderPreset::try_parse(path, features).map_err(|e| err(&e))?;
    stretch_last(&mut preset, path);
    mend(&mut preset, path);
    if cfg!(target_os = "android") {
        spare(&mut preset);
    }
    let mut params: Vec<_> = get_parameter_meta(&preset).map_err(|e| err(&e))?.collect();
    params.sort_by(|a, b| a.id.cmp(&b.id));
    let chain = FilterChain::load_from_preset(preset, device, queue, None).map_err(|e| err(&e))?;
    Ok(Shader { chain, params })
}

/// Dessine quelques images avec ce shader, et rend leur clarté moyenne.
fn try_shader(p: &Path, gpu: &Gpu) -> Result<f32, String> {
    let mut sh = load_shader(p, &gpu.device, &gpu.queue)?;
    let (w, h) = (256, 224);
    let src = gpu.texture(w, h, wgpu::TextureFormat::Rgba8Unorm);
    let px: Vec<u8> = (0..w * h).flat_map(|i| { let (x, y) = (i % w, i / w); [(x / 32 * 36) as u8, (y / 28 * 36) as u8, 160, 255] }).collect();
    gpu.upload(&src, &px);
    let out = gpu.texture(1440, 1080, wgpu::TextureFormat::Rgba8Unorm);
    let view = out.create_view(&Default::default());
    // L'image met parfois un instant à apparaître, comme sur un vrai tube.
    for n in 0..40 {
        let mut enc = gpu.device.create_command_encoder(&Default::default());
        let vp = Viewport { x: 0.0, y: 0.0, mvp: None, output: WgpuOutputView::new_from_raw(&view, Size::new(1440, 1080), out.format()), size: Size::new(1440, 1080) };
        let opt = FrameOptions { aspect_ratio: 4.0 / 3.0, frames_per_second: 60.0, ..Default::default() };
        sh.chain.frame(&src, &vp, &mut enc, n, Some(&opt)).map_err(|e| e.to_string())?;
        gpu.queue.submit([enc.finish()]);
    }
    let px = gpu.download(&out)?;
    Ok(px.chunks(4 * 97).map(|c| (c[0] as f32 + c[1] as f32 + c[2] as f32) / 765.0).sum::<f32>() / px.chunks(4 * 97).len() as f32)
}

/// Essaie chaque fichier de la liste et dit lesquels échouent.
pub fn check_shaders(list: &[PathBuf]) -> Result<(), String> {
    let next = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|s| for _ in 0..6 {
        s.spawn(|| while let Ok((gpu, _)) = Gpu::new(&wgpu::Instance::default(), None) && let Some(p) = list.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
            let t = Instant::now();
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| try_shader(p, &gpu)));
            let bad = gpu.trouble().error;
            let r = r.unwrap_or_else(|_| Err("plantage".into()));
            let light = *r.as_ref().unwrap_or(&0.0);
            let r = r.err().or(bad);
            println!("{}\t{}\t{:.1}\t{light:.2}\t{}", if r.is_none() { "ok" } else { "NON" }, p.display(), t.elapsed().as_secs_f32(), r.unwrap_or_default().replace('\n', " "));
        });
    });
    Ok(())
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
    /// Agrandissement donné aux shaders à coque ; zéro s'il est à redonner.
    grown: f32,
    /// Elle a été poussée hors de l'écran, pour la vue élargie.
    broad: bool,
    /// Le shader ou ses réglages ont changé : l'image est à refaire même en pause.
    stale: bool,
    small: Option<wgpu::Texture>,
    /// Fond flou déjà étalé, et image réduite que reflète le cadre quand un shader change les couleurs.
    glow: Option<wgpu::Texture>,
    mirrored: Option<wgpu::Texture>,
    /// Image, emplacement de l'écran, largeur du reflet, et vrai si on l'a dessinée nous-mêmes.
    bezel: Option<(wgpu::Texture, Rect, f32, bool)>,
    bezel_key: Option<(Source, u32, u32, u32)>,
    frame_count: usize,
}

impl Renderer {
    pub fn new(gpu: &Gpu, format: wgpu::TextureFormat) -> Self {
        Self {
            format, quad: Quad::new(gpu, format), source: None, output: None, shader: None, shader_path: None,
            shader_since: None,
            pending: None, applied: BTreeMap::new(), grown: 0.0, broad: false, stale: true, small: None, glow: None, mirrored: None, bezel: None, bezel_key: None, frame_count: 0,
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
                    (self.shader_since, self.grown, self.broad, self.stale) = (Some(Instant::now()), 0.0, false, true);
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
                (self.applied, self.grown, self.broad, self.stale) = (want, 0.0, false, true);
            }
        }
        Ok(())
    }

    pub fn sync_bezel(&mut self, gpu: &Gpu, src: Source, w: u32, h: u32, aspect: f32) -> Result<(), String> {
        // Une image de fichier ne dépend pas de la taille de la fenêtre.
        let key = if matches!(src, Source::Builtin(_)) { (src.clone(), w, h, aspect.to_bits()) } else { (src.clone(), 0, 0, 0) };
        if self.bezel_key.as_ref() == Some(&key) {
            return Ok(());
        }
        self.bezel_key = Some(key);
        self.bezel = None;
        let ours = matches!(src, Source::Builtin(_));
        let Bezel { width, height, rgba, hole, band } = match src {
            Source::None => return Ok(()),
            Source::Builtin(st) => bezel::builtin(&st, w, h, aspect),
            Source::File(p) => bezel::load(&p)?,
        };
        if width.max(height) > gpu.device.limits().max_texture_dimension_2d {
            return Err("bezel : image trop grande pour la carte graphique".into());
        }
        let t = gpu.texture(width, height, wgpu::TextureFormat::Rgba8Unorm);
        gpu.upload(&t, &rgba);
        self.bezel = Some((t, hole, band, ours));
        Ok(())
    }

    /// Le shader dessine lui-même tout l'écran, bordure comprise.
    /// Rend la largeur à couvrir pour cette taille d'écran.
    fn covers(&self, s: &Settings, w: f32, h: f32) -> Option<f32> {
        self.shader.as_ref()?;
        let tv = w.min(h * 4.0 / 3.0);
        match s.text("shader.area") {
            "screen" => Some(w),
            "4:3" => Some(tv),
            "image" => None,
            _ => {
                let p = s.text("shader.preset").replace('\\', "/");
                let under = |d: &str| p.starts_with(d) || p.contains(&format!("/{d}"));
                // Le Super Game Boy dessinait pour une télévision 4:3.
                if under("border/sgb") { Some(tv) } else { (under("bezel/") || under("border/")).then_some(w) }
            }
        }
    }

    /// Place l'image et le bezel, en pixels de la scène.
    pub fn layout(&self, f: &Frame, s: &Settings, aspect: f32, w: f32, h: f32) -> (Rect, Option<Rect>) {
        let full = Rect { x: 0.0, y: 0.0, w, h };
        if let Some(cw) = self.covers(s, w, h) {
            let ch = if cw < w { h.min(cw * 0.75) } else { h };
            return (Rect { x: ((w - cw) / 2.0).round(), y: ((h - ch) / 2.0).round(), w: cw.round(), h: ch.round() }, None);
        }
        let (area, bezel) = match &self.bezel {
            None => (full, None),
            Some((t, hole, ..)) => {
                let (tw, th) = (t.width() as f32, t.height() as f32);
                // Ce qui dépasse est coupé.
                let (kx, ky) = match s.text("bezel.fit") {
                    "stretch" => (w / tw, h / th),
                    "width" => (w / tw, w / tw),
                    _ => (h / th, h / th),
                };
                let b = Rect { x: (w - tw * kx) / 2.0, y: (h - th * ky) / 2.0, w: tw * kx, h: th * ky };
                let a = Rect { x: b.x + hole.x * kx, y: b.y + hole.y * ky, w: hole.w * kx, h: hole.h * ky };
                if a.x < -1.0 || a.y < -1.0 || a.x + a.w > w + 1.0 || a.y + a.h > h + 1.0 { (full, None) } else { (a, Some(b)) }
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
            "fill" => {
                let gh = area.h.max(area.w / aspect);
                (gh * aspect, gh)
            }
            _ => {
                let gh = area.h.min(area.w / aspect);
                (gh * aspect, gh)
            }
        };
        let of = |k: &str| s.int(k) as f32 / 100.0;
        let zoom = of("video.zoom");
        let (gw, gh) = ((gw * zoom).round().max(1.0), (gh * zoom).round().max(1.0));
        let x = area.x + (area.w - gw) / 2.0 + of("video.move_x") * area.w;
        let y = area.y + (area.h - gh) / 2.0 + of("video.move_y") * area.h;
        (Rect { x: x.round(), y: y.round(), w: gw, h: gh }, bezel)
    }

    /// Dessine la scène dans `place`, une partie de la cible aux mêmes proportions.
    /// `fresh` : l'image du jeu est nouvelle.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &mut self, gpu: &Gpu, enc: &mut wgpu::CommandEncoder, target: &wgpu::TextureView,
        size: (u32, u32), place: Place, frame: Option<&Frame>, aspect: f32, s: &Settings, fresh: bool,
    ) -> Result<(), String> {
        let mut quads: Vec<Layer> = vec![];
        let (tw, th) = (size.0 as f32, size.1 as f32);
        let Place { scene: (w, h), view } = place;
        let shrunk = (view.w - w).abs() > 0.5;
        let norm = |r: Rect| {
            let k = view.w / w;
            [(view.x + r.x * k) / tw, (view.y + r.y * k) / th, r.w * k / tw, r.h * k / th]
        };
        let at = |r: Rect| { let [x, y, w, h] = norm(r); Rect { x: x * tw, y: y * th, w: w * tw, h: h * th } };
        let mut result = Ok(());
        if let Some(f) = frame.filter(|f| f.width > 0) {
            let (fw, fh) = (f.width as u32, f.height as u32);
            let new = self.source.as_ref().is_none_or(|t| (t.width(), t.height()) != (fw, fh));
            if new {
                self.source = Some(gpu.texture(fw, fh, wgpu::TextureFormat::Rgba8Unorm));
            }
            let src = self.source.as_ref().expect("créée juste avant");
            if fresh || new {
                gpu.upload(src, bytemuck::cast_slice(&f.pixels));
                self.frame_count += 1;
            }
            let (game, bezel) = self.layout(f, s, aspect, w, h);
            let visible = game.x > 0.5 || game.y > 0.5 || game.x + game.w < w - 0.5 || game.y + game.h < h - 0.5;
            if s.text("video.surround") == "blur" && (visible && bezel.is_none() || shrunk) {
                // L'étalement coûte 81 lectures par point : il se fait en petit, une fois par image du jeu.
                let small = self.small.get_or_insert_with(|| gpu.texture(48, 32, wgpu::TextureFormat::Rgba8Unorm));
                let all = [0.0, 0.0, 1.0, 1.0];
                if fresh || new || self.stale || self.glow.is_none() {
                    let group = self.quad.bind(gpu, src, Sample::Sharp([0.022, 0.03]), all, [1.0; 4]);
                    let view = small.create_view(&Default::default());
                    pass(enc, &view, wgpu::Color::BLACK, &[(&self.quad.shrink, group, None)]);
                    let glow = self.glow.get_or_insert_with(|| gpu.texture(240, 136, wgpu::TextureFormat::Rgba8Unorm));
                    let group = self.quad.bind(gpu, small, Sample::Sharp([0.05, 0.07]), all, [1.0; 4]);
                    pass(enc, &glow.create_view(&Default::default()), wgpu::Color::BLACK, &[(&self.quad.shrink, group, None)]);
                }
                let k = s.int("video.surround_light") as f32 / 100.0;
                if let Some(glow) = &self.glow {
                    let part = (!shrunk).then(|| ring(at(Rect { x: 0.0, y: 0.0, w, h }), at(game), size));
                    quads.push((&self.quad.opaque, self.quad.bind(gpu, glow, Sample::Linear, all, [k, k, k, 1.0]), part));
                }
            }
            let tinted = self.shader.is_some().then(|| &*self.mirrored.get_or_insert_with(|| gpu.texture(48, 36, wgpu::TextureFormat::Rgba8Unorm)));
            // Le reflet passe sous la bordure, dont le bord est à demi transparent.
            if let (Some(_), Some((t, hole, band, _))) = (bezel, &self.bezel) && *band > 0.5 && t.width() as f32 == w {
                let (bx, by) = (band + (game.x - hole.x).max(0.0), band + (game.y - hole.y).max(0.0));
                let r = Rect { x: game.x - bx, y: game.y - by, w: game.w + 2.0 * bx, h: game.h + 2.0 * by };
                let k = s.int("bezel.brightness") as f32 / 100.0 * 1.15;
                quads.push((&self.quad.mirror, self.quad.bind(gpu, tinted.unwrap_or(src), Sample::Sharp([bx / r.w, by / r.h]), norm(r), [k, k, k, 1.0]), Some(ring(at(r), at(game), size))));
                // Entre le jeu et le cadre, la vitre éteinte.
                if bx > band + 1.0 || by > band + 1.0 {
                    quads.push((&self.quad.opaque, self.quad.bind(gpu, src, Sample::Linear, norm(*hole), [0.0, 0.0, 0.0, 1.0]), Some(ring(at(*hole), at(game), size))));
                }
            }
            if let Some(sh) = &mut self.shader {
                let (gw, gh) = ((game.w as u32).max(1), (game.h as u32).max(1));
                let resized = self.output.as_ref().is_none_or(|t| (t.width(), t.height()) != (gw, gh));
                if resized {
                    self.output = Some(gpu.texture(gw, gh, self.format));
                }
                let out = self.output.as_ref().expect("créée juste avant");
                // La coque suit la taille de l'écran, sauf si le joueur a choisi la sienne.
                let grow = shell_scale(s.text("shader.area") == "screen", (gw, gh), (fw as usize, fh as usize));
                // Vue élargie, la seule image en 16:9 exact : la coque cacherait le décor. Quatre fois plus grande, elle sort de l'écran.
                let broad = fw as usize * 9 == fh as usize * 16;
                if broad != self.broad && s.text("shader.preset").replace('\\', "/").contains(SHELLS) && let Some(p) = sh.params.iter().find(|p| p.id.as_str() == "border_texture_scale") {
                    let usual = if s.0.contains_key("shader.param.border_texture_scale") { s.float("shader.param.border_texture_scale") as f32 } else { p.initial };
                    sh.chain.parameters().update_parameters(|m| { m.insert("border_texture_scale".into(), if broad { 1.0 } else { usual }); });
                    (self.broad, self.stale) = (broad, true);
                }
                if grow != self.grown && s.text("shader.preset").replace('\\', "/").contains(SHELLS) && !s.0.contains_key("shader.param.video_scale")
                    && sh.params.iter().any(|p| p.id.as_str() == "video_scale")
                {
                    sh.chain.parameters().update_parameters(|m| { m.insert("video_scale".into(), grow); });
                    (self.grown, self.stale) = (grow, true);
                }
                if fresh || resized || self.stale {
                    let view = out.create_view(&Default::default());
                    let size = Size::new(gw, gh);
                    let vp = Viewport { x: 0.0, y: 0.0, mvp: None, size, output: WgpuOutputView::new_from_raw(&view, size, self.format) };
                    let opt = FrameOptions { aspect_ratio: aspect, frames_per_second: 60.0, ..Default::default() };
                    result = sh.chain.frame(src, &vp, enc, self.frame_count, Some(&opt)).map_err(|e| format!("shader : {e}"));
                    // Le shader change souvent les couleurs : c'est son image que le cadre reflète.
                    if let Some(small) = tinted.filter(|_| matches!(self.bezel, Some((_, _, band, _)) if band > 0.5)) {
                        let group = self.quad.bind(gpu, out, Sample::Sharp([0.006, 0.008]), [0.0, 0.0, 1.0, 1.0], [1.0; 4]);
                        pass(enc, &small.create_view(&Default::default()), wgpu::Color::BLACK, &[(&self.quad.shrink, group, None)]);
                    }
                }
                let sample = if shrunk { Sample::Linear } else { Sample::Nearest };
                quads.push((&self.quad.opaque, self.quad.bind(gpu, out, sample, norm(game), [1.0; 4]), None));
            } else {
                let r = norm(game);
                let sample = match s.text("video.filter") {
                    "linear" => Sample::Linear,
                    "nearest" if !shrunk => Sample::Nearest,
                    _ => Sample::Sharp([r[2] * tw / fw as f32, r[3] * th / fh as f32]),
                };
                quads.push((&self.quad.opaque, self.quad.bind(gpu, src, sample, r, [1.0; 4]), None));
            }
            self.stale = false;
            if let (Some(r), Some((t, hole, _, ours))) = (bezel, &self.bezel) {
                let b = s.int("bezel.brightness") as f32 / 100.0;
                let tint = [b, b, b, s.int("bezel.opacity") as f32 / 100.0];
                // Au milieu, notre bordure est vide : seuls ses coins arrondis touchent l'écran.
                let part = ours.then(|| {
                    let c = hole.h * 0.04;
                    ring(at(r), at(Rect { x: r.x + hole.x + c, y: r.y + hole.y + c, w: hole.w - 2.0 * c, h: hole.h - 2.0 * c }), size)
                });
                quads.push((&self.quad.blended, self.quad.bind(gpu, t, Sample::Linear, norm(r), tint), part));
            }
        }
        let [r, g, b] = s.color("video.background").map(|v| v as f64 / 255.0);
        pass(enc, target, wgpu::Color { r, g, b, a: 1.0 }, &quads);
        result
    }
}

/// Taille de la scène, et où elle se place dans la cible.
#[derive(Clone, Copy)]
pub struct Place { pub scene: (f32, f32), pub view: Rect }

impl Place {
    pub fn whole(w: f32, h: f32) -> Self {
        Self { scene: (w, h), view: Rect { x: 0.0, y: 0.0, w, h } }
    }
}

/// Un rectangle à dessiner, limité s'il le faut à quelques zones de la cible.
type Layer<'a> = (&'a wgpu::RenderPipeline, wgpu::BindGroup, Option<Vec<[u32; 4]>>);

/// Le tour de `inner` dans `outer`, en quatre bandes de pixels. Peindre sous le jeu
/// ce qu'il recouvre coûterait autant que le jeu lui-même.
fn ring(outer: Rect, inner: Rect, (w, h): (u32, u32)) -> Vec<[u32; 4]> {
    let cut = |v: f32, max: u32| v.clamp(0.0, max as f32) as u32;
    let (x0, y0) = (cut(outer.x.floor(), w), cut(outer.y.floor(), h));
    let (x3, y3) = (cut((outer.x + outer.w).ceil(), w), cut((outer.y + outer.h).ceil(), h));
    // Arrondi vers l'intérieur : un pixel partagé est peint, jamais oublié.
    let (x1, y1) = (cut(inner.x.ceil(), w).clamp(x0, x3.max(x0)), cut(inner.y.ceil(), h).clamp(y0, y3.max(y0)));
    let (x2, y2) = (cut((inner.x + inner.w).floor(), w).clamp(x1, x3.max(x1)), cut((inner.y + inner.h).floor(), h).clamp(y1, y3.max(y1)));
    [(x0, y0, x3, y1), (x0, y2, x3, y3), (x0, y1, x1, y2), (x2, y1, x3, y2)].into_iter()
        .filter(|(a, b, c, d)| c > a && d > b).map(|(a, b, c, d)| [a, b, c - a, d - b]).collect()
}

fn pass(enc: &mut wgpu::CommandEncoder, target: &wgpu::TextureView, back: wgpu::Color, quads: &[Layer]) {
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
    let (w, h) = (target.texture().width(), target.texture().height());
    for (pipe, group, part) in quads {
        pass.set_pipeline(pipe);
        pass.set_bind_group(0, group, &[]);
        match part {
            None => {
                pass.set_scissor_rect(0, 0, w, h);
                pass.draw(0..4, 0..1);
            }
            Some(list) => for [x, y, w, h] in list {
                pass.set_scissor_rect(*x, *y, *w, *h);
                pass.draw(0..4, 0..1);
            },
        }
    }
}

/// Rendu hors écran vers un fichier PNG, avec shader et bezel.
pub struct Offscreen {
    pub gpu: Gpu,
    pub renderer: Renderer,
    pub target: wgpu::Texture,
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
        self.renderer.draw(&self.gpu, &mut enc, &view, size, Place::whole(size.0 as f32, size.1 as f32), Some(frame), aspect, s, true)?;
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

#[cfg(test)]
mod tests {
    use super::*;

    /// Les quatre bandes couvrent tout le tour, sans se chevaucher ni sortir de la cible.
    #[test]
    fn drawn_shells_fill_their_place() {
        assert_eq!(shell_scale(true, (1920, 1080), (160, 144)), 6.0);
        assert_eq!(shell_scale(true, (1920, 1080), (240, 160)), 6.0);
        assert_eq!(shell_scale(false, (1120, 1008), (160, 144)), 7.0);
        assert_eq!(shell_scale(false, (1, 1), (160, 144)), 1.0);
    }

    #[test]
    fn ring_covers_all_but_the_middle() {
        let r = |x, y, w, h| Rect { x, y, w, h };
        for (outer, inner) in [(r(0.0, 0.0, 60.0, 40.0), r(10.5, 4.2, 30.0, 30.0)), (r(-5.0, -5.0, 90.0, 90.0), r(8.0, 0.0, 40.0, 40.0)), (r(4.0, 4.0, 20.0, 20.0), r(0.0, 0.0, 60.0, 40.0)), (r(3.0, 3.0, 30.0, 30.0), r(50.0, 30.0, 4.0, 4.0)), (r(70.0, 50.0, 9.0, 9.0), r(72.0, 52.0, 2.0, 2.0))] {
            let bands = ring(outer, inner, (60, 40));
            for y in 0..40u32 {
                for x in 0..60u32 {
                    let n = bands.iter().filter(|b| x >= b[0] && x < b[0] + b[2] && y >= b[1] && y < b[1] + b[3]).count();
                    let (a, b) = (x as f32, y as f32);
                    let whole = |r: Rect| a >= r.x && a + 1.0 <= r.x + r.w && b >= r.y && b + 1.0 <= r.y + r.h;
                    let touch = |r: Rect| a + 1.0 > r.x && a < r.x + r.w && b + 1.0 > r.y && b < r.y + r.h;
                    assert_eq!(n, (touch(outer) && !whole(inner)) as usize, "{outer:?} {inner:?} {x} {y}");
                }
            }
            assert!(bands.iter().all(|b| b[0] + b[2] <= 60 && b[1] + b[3] <= 40));
        }
    }
}
