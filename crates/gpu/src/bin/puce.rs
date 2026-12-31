//! Mesure de la puce graphique : textures à palette, transparences, puis relecture de l'image.
use std::time::Instant;

const CODE: &str = "
enable dual_source_blending;
@group(0) @binding(0) var vram: texture_2d<u32>;
struct V { @builtin(position) pos: vec4f, @location(0) uv: vec2f, @location(1) c: vec3f }
struct O { @location(0) @blend_src(0) c: vec4f, @location(0) @blend_src(1) f: vec4f }
@vertex fn vs(@builtin(vertex_index) n: u32) -> V {
    let q = n / 6u; let k = array(0u, 1u, 2u, 2u, 1u, 3u)[n % 6u];
    let p = vec2f(f32(k & 1u), f32(k >> 1u));
    let at = vec2f(f32(q * 37u % 100u), f32(q * 61u % 100u)) / 100.0 * (2.0 - SIZE) - 1.0;
    return V(vec4f(at + p * SIZE, 0.0, 1.0), p * 200.0, vec3f(p, 0.7));
}
@fragment fn fs(v: V) -> O {
    let uv = vec2u(v.uv);
    let i = textureLoad(vram, vec2u(uv.x >> 1u, uv.y), 0).r >> ((uv.x & 1u) * 8u) & 255u;
    let t = textureLoad(vram, vec2u(i, 500u), 0).r;
    if t == 0u { discard; }
    let c = vec3f(vec3u(t, t >> 5u, t >> 10u) & vec3u(31u)) / 31.0 * v.c;
    let semi = f32(t >> 15u);
    return O(vec4f(c * (1.0 - 0.5 * semi), 1.0), vec4f(vec3f(0.5 * semi), 0.0));
}";

fn main() {
    let instance = wgpu::Instance::default();
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions { power_preference: wgpu::PowerPreference::HighPerformance, ..Default::default() })).unwrap();
    println!("{:?}", adapter.get_info().name);
    let dual = wgpu::Features::DUAL_SOURCE_BLENDING;
    println!("transparences en une passe : {}", adapter.features().contains(dual));
    if !adapter.features().contains(dual) { return }
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor { required_features: dual, required_limits: adapter.limits(), ..Default::default() })).unwrap();
    let vram = device.create_texture(&wgpu::TextureDescriptor {
        label: None, size: wgpu::Extent3d { width: 1024, height: 512, depth_or_array_layers: 1 }, mip_level_count: 1, sample_count: 1,
        dimension: wgpu::TextureDimension::D2, format: wgpu::TextureFormat::R16Uint, usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST, view_formats: &[],
    });
    let data: Vec<u16> = (0..1024 * 512u32).map(|i| (i.wrapping_mul(2654435761) >> 13) as u16 | 1).collect();
    queue.write_texture(vram.as_image_copy(), bytemuck::cast_slice(&data), wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(2048), rows_per_image: None }, vram.size());
    for (w, h) in [(960u32, 720u32), (1280, 960)] {
        for (count, size) in [(40u32, 0.8f32), (3000, 0.09)] {
            let module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: None, source: wgpu::ShaderSource::Wgsl(CODE.replace("SIZE", &format!("{size:?}")).into()) });
            let format = wgpu::TextureFormat::Rgba8Unorm;
            let mix = wgpu::BlendComponent { src_factor: wgpu::BlendFactor::One, dst_factor: wgpu::BlendFactor::Src1, operation: wgpu::BlendOperation::Add };
            let pipe = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: None, layout: None,
                vertex: wgpu::VertexState { module: &module, entry_point: Some("vs"), compilation_options: Default::default(), buffers: &[] },
                fragment: Some(wgpu::FragmentState { module: &module, entry_point: Some("fs"), compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState { format, blend: Some(wgpu::BlendState { color: mix, alpha: wgpu::BlendComponent::REPLACE }), write_mask: wgpu::ColorWrites::ALL })] }),
                primitive: Default::default(), depth_stencil: None, multisample: Default::default(), multiview_mask: None, cache: None,
            });
            let bind = device.create_bind_group(&wgpu::BindGroupDescriptor { label: None, layout: &pipe.get_bind_group_layout(0),
                entries: &[wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&vram.create_view(&Default::default())) }] });
            let target = device.create_texture(&wgpu::TextureDescriptor {
                label: None, size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 }, mip_level_count: 1, sample_count: 1,
                dimension: wgpu::TextureDimension::D2, format, usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC, view_formats: &[],
            });
            let view = target.create_view(&Default::default());
            let row = (w * 4).next_multiple_of(256);
            let bufs: Vec<_> = (0..2).map(|_| device.create_buffer(&wgpu::BufferDescriptor { label: None, size: (row * h) as u64, usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ, mapped_at_creation: false })).collect();
            let mut out = vec![0u8; (w * h * 4) as usize];
            for back in [false, true] {
                let (mut sent, mut wait, mut read) = (0.0, 0.0, 0.0);
                let n = 60;
                let begun = Instant::now();
                for i in 0..n {
                    let t = Instant::now();
                    let mut enc = device.create_command_encoder(&Default::default());
                    {
                        let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor { label: None, color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: &view, depth_slice: None, resolve_target: None,
                            ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store } })], ..Default::default() });
                        pass.set_pipeline(&pipe);
                        pass.set_bind_group(0, &bind, &[]);
                        pass.draw(0..count * 6, 0..1);
                    }
                    let buf = &bufs[i % 2];
                    if back { enc.copy_texture_to_buffer(target.as_image_copy(), wgpu::TexelCopyBufferInfo { buffer: buf, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: None } }, target.size()) }
                    queue.submit([enc.finish()]);
                    if back { buf.slice(..).map_async(wgpu::MapMode::Read, |_| {}) }
                    sent += t.elapsed().as_secs_f64();
                    let t = Instant::now();
                    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
                    wait += t.elapsed().as_secs_f64();
                    if back {
                        let t = Instant::now();
                        let data = buf.slice(..).get_mapped_range().unwrap();
                        for (o, r) in out.chunks_exact_mut(w as usize * 4).zip(data.chunks(row as usize)) { o.copy_from_slice(&r[..w as usize * 4]) }
                        drop(data);
                        buf.unmap();
                        read += t.elapsed().as_secs_f64();
                    }
                }
                let ms = 1000.0 / n as f64;
                println!("{w}x{h}, {count} carrés (image peinte {:.0} fois), relue {back} : {:.1} ms (préparer {:.1}, puce {:.1}, copier {:.1})", count as f32 * size * size / 4.0, begun.elapsed().as_secs_f64() * ms, sent * ms, wait * ms, read * ms);
            }
        }
    }
}
