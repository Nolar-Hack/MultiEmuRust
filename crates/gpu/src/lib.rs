//! La puce graphique, pour les consoles qui dessinent en trois dimensions.
//! Elle a sa propre connexion, séparée de l'affichage : chacun travaille sans gêner l'autre.

pub use bytemuck;
pub use wgpu;

mod post;
pub use post::Post;

#[cfg(target_os = "android")]
mod turnip;

/// La liaison avec la puce, par Turnip s'il est là, sinon par le pilote du système.
/// `MER_TURNIP` : un autre fichier de pilote, ou `0` pour celui du système.
pub fn instance() -> wgpu::Instance {
    #[cfg(target_os = "android")]
    {
        let path = std::env::var("MER_TURNIP").unwrap_or_else(|_| "libvulkan_freedreno.so".into());
        if path != "0" {
            match turnip::instance(&path) {
                Ok(i) => { turnip::say("Turnip en service"); return i }
                Err(e) => turnip::say(&format!("Turnip absent : {e}")),
            }
            // Une mise à jour qui ne le contient pas : celui de la version d'avant a été mis de côté.
            if let Some(dir) = std::env::var_os("MER_PILOTE").filter(|_| std::env::var_os("MER_TURNIP").is_none()) {
                match turnip::spare(std::path::Path::new(&dir)) {
                    Ok(i) => { turnip::say("Turnip en service (gardé)"); return i }
                    Err(e) => turnip::say(&format!("Turnip gardé absent : {e}")),
                }
            }
        }
    }
    wgpu::Instance::default()
}

pub struct Chip { pub device: wgpu::Device, pub queue: wgpu::Queue, clamps: bool }

impl Chip {
    /// Rien si la puce manque ou ne sait pas mêler les couleurs comme il faut : le processeur dessine alors tout.
    /// `MER_PUCE=0` la laisse de côté, pour comparer.
    pub fn open() -> Option<Self> {
        if std::env::var("MER_PUCE").is_ok_and(|v| v == "0") { return None }
        let instance = instance();
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions { power_preference: wgpu::PowerPreference::HighPerformance, ..Default::default() })).ok()?;
        let need = wgpu::Features::DUAL_SOURCE_BLENDING;
        if !adapter.features().contains(need) || adapter.get_info().device_type == wgpu::DeviceType::Cpu { return None }
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor { required_features: need | adapter.features() & wgpu::Features::DEPTH_CLIP_CONTROL, required_limits: adapter.limits(), ..Default::default() })).ok()?;
        let clamps = device.features().contains(wgpu::Features::DEPTH_CLIP_CONTROL);
        Some(Self { device, queue, clamps })
    }

    /// Sait-elle borner la profondeur point par point, sans couper les formes qui dépassent ?
    pub fn clamps(&self) -> bool { self.clamps }

    pub fn texture(&self, w: u32, h: u32, format: wgpu::TextureFormat, usage: wgpu::TextureUsages) -> wgpu::Texture { self.layers(w, h, 1, format, usage) }
    pub fn layers(&self, w: u32, h: u32, n: u32, format: wgpu::TextureFormat, usage: wgpu::TextureUsages) -> wgpu::Texture {
        self.device.create_texture(&wgpu::TextureDescriptor {
            label: None, size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: n }, mip_level_count: 1, sample_count: 1,
            dimension: wgpu::TextureDimension::D2, format, usage, view_formats: &[],
        })
    }
}
