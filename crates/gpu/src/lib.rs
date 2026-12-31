//! La puce graphique, pour les consoles qui dessinent en trois dimensions.
//! Elle a sa propre connexion, séparée de l'affichage : chacun travaille sans gêner l'autre.

pub use bytemuck;
pub use wgpu;

pub struct Chip { pub device: wgpu::Device, pub queue: wgpu::Queue }

impl Chip {
    /// Rien si la puce manque ou ne sait pas mêler les couleurs comme il faut : le processeur dessine alors tout.
    /// `MER_PUCE=0` la laisse de côté, pour comparer.
    pub fn open() -> Option<Self> {
        if std::env::var("MER_PUCE").is_ok_and(|v| v == "0") { return None }
        let instance = wgpu::Instance::default();
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions { power_preference: wgpu::PowerPreference::HighPerformance, ..Default::default() })).ok()?;
        let need = wgpu::Features::DUAL_SOURCE_BLENDING;
        if !adapter.features().contains(need) || adapter.get_info().device_type == wgpu::DeviceType::Cpu { return None }
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor { required_features: need, required_limits: adapter.limits(), ..Default::default() })).ok()?;
        Some(Self { device, queue })
    }

    pub fn texture(&self, w: u32, h: u32, format: wgpu::TextureFormat, usage: wgpu::TextureUsages) -> wgpu::Texture { self.layers(w, h, 1, format, usage) }
    pub fn layers(&self, w: u32, h: u32, n: u32, format: wgpu::TextureFormat, usage: wgpu::TextureUsages) -> wgpu::Texture {
        self.device.create_texture(&wgpu::TextureDescriptor {
            label: None, size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: n }, mip_level_count: 1, sample_count: 1,
            dimension: wgpu::TextureDimension::D2, format, usage, view_formats: &[],
        })
    }
}
