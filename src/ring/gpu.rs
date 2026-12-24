// Ring Royale: draws one stage picture on the graphics card. Like the map game, it renders into its
// own texture, which egui then shows in the window. One pass holds everything: the ring behind the
// wrestlers, the wrestlers themselves, and all signs and names in front of them.
use super::body::{self, BodyVertex, JOINTS};
use super::canvas::{Batch, Canvas, Tex, Vtx, ATLAS};
use super::pose::{Mat, Skeleton};
use eframe::egui::TextureId;
use eframe::egui_wgpu::RenderState;
use eframe::wgpu::{self, util::DeviceExt};
use std::collections::HashMap;

const SAMPLES: u32 = 4;
const COLOR: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
/// Two wrestlers, plus two partners in tag matches.
const MAX_BODIES: usize = 4;

/// Art data with premultiplied opacity and all of its smaller copies.
pub struct Art {
    pub width: u32,
    pub height: u32,
    pub levels: Vec<Vec<u8>>,
}

impl Art {
    pub fn decode(bytes: &[u8]) -> Result<Self, String> {
        Ok(Self::new(image::load_from_memory(bytes).map_err(|e| e.to_string())?.to_rgba8()))
    }

    pub fn new(img: image::RgbaImage) -> Self {
        let (width, height) = img.dimensions();
        let mut data = img.into_raw();
        for p in data.chunks_exact_mut(4) {
            let a = p[3] as u32;
            for c in &mut p[..3] {
                *c = ((*c as u32 * a + 127) / 255) as u8;
            }
        }
        let mut levels = vec![data];
        let (mut w, mut h) = (width as usize, height as usize);
        while w > 1 || h > 1 {
            let (nw, nh) = ((w / 2).max(1), (h / 2).max(1));
            let last = levels.last().expect("at least one level");
            let mut next = Vec::with_capacity(nw * nh * 4);
            for y in 0..nh {
                for x in 0..nw {
                    for c in 0..4 {
                        let at = |i: usize, j: usize| last[((y * 2 + j).min(h - 1) * w + (x * 2 + i).min(w - 1)) * 4 + c] as u32;
                        next.push(((at(0, 0) + at(1, 0) + at(0, 1) + at(1, 1) + 2) / 4) as u8);
                    }
                }
            }
            levels.push(next);
            (w, h) = (nw, nh);
        }
        Self { width, height, levels }
    }
}

pub struct BodyDraw {
    pub wrestler: usize,
    pub side: usize,
    pub alternate: bool,
    pub joints: Skeleton,
    pub hit: f32,
    pub glow: f32,
    pub belt: bool,
}

pub struct Scene {
    pub view: Mat,
    pub proj: Mat,
    /// Screen shake as a share of half the picture.
    pub shake: [f32; 2],
    pub bodies: Vec<BodyDraw>,
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct WrestlerUbo {
    view: [f32; 16],
    proj: [f32; 16],
    joints: [[f32; 16]; JOINTS],
    key: [f32; 4],
    rim: [f32; 4],
    extra: [f32; 4],
}

struct Mesh {
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    belt_start: u32,
    count: u32,
}

struct Target {
    size: [u32; 2],
    color: wgpu::TextureView,
    depth: wgpu::TextureView,
    flat: wgpu::Texture,
    flat_view: wgpu::TextureView,
    shown: wgpu::Texture,
}

pub struct RingGpu {
    device: wgpu::Device,
    queue: wgpu::Queue,
    normal: wgpu::RenderPipeline,
    glow: wgpu::RenderPipeline,
    skin: wgpu::RenderPipeline,
    ink: wgpu::RenderPipeline,
    stage: wgpu::BindGroup,
    letters: wgpu::Texture,
    picture_layout: wgpu::BindGroupLayout,
    blank: wgpu::BindGroup,
    pictures: HashMap<Tex, wgpu::BindGroup>,
    slots: Vec<(wgpu::Buffer, wgpu::BindGroup)>,
    meshes: HashMap<(usize, usize, bool), Mesh>,
    vertices: wgpu::Buffer,
    room: u64,
    target: Option<Target>,
    shown_id: Option<TextureId>,
}

fn vertex_buffer(device: &wgpu::Device, room: u64) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("ring-vertices"),
        size: room,
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

impl RingGpu {
    /// Sets everything up, or tells why this graphics card or driver refused.
    pub fn start(rs: &RenderState) -> Result<Self, String> {
        let kinds = [wgpu::ErrorFilter::Internal, wgpu::ErrorFilter::OutOfMemory, wgpu::ErrorFilter::Validation];
        kinds.iter().for_each(|k| rs.device.push_error_scope(*k));
        let gpu = Self::new(rs);
        let trouble = kinds.iter().filter_map(|_| pollster::block_on(rs.device.pop_error_scope())).last();
        trouble.map_or(Ok(gpu), |e| Err(e.to_string()))
    }

    fn new(rs: &RenderState) -> Self {
        let device = rs.device.clone();
        let queue = rs.queue.clone();
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("ring-sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let letters = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("ring-letters"),
            size: wgpu::Extent3d { width: ATLAS as u32, height: ATLAS as u32, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let stage_ubo = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("ring-stage"),
            contents: bytemuck::cast_slice(&[super::stage::W, super::stage::H, 0.0f32, 0.0]),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let uniform = |binding, visibility| wgpu::BindGroupLayoutEntry {
            binding,
            visibility,
            ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
            count: None,
        };
        let texture = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
            count: None,
        };
        let stage_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("ring-stage-layout"),
            entries: &[
                uniform(0, wgpu::ShaderStages::VERTEX),
                texture(1),
                wgpu::BindGroupLayoutEntry { binding: 2, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None },
            ],
        });
        let picture_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some("ring-picture-layout"), entries: &[texture(0)] });
        let body_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some("ring-body-layout"), entries: &[uniform(0, wgpu::ShaderStages::VERTEX_FRAGMENT)] });
        let stage = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("ring-stage-group"),
            layout: &stage_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: stage_ubo.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&letters.create_view(&Default::default())) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&sampler) },
            ],
        });
        let flat_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("ring-flat"), source: wgpu::ShaderSource::Wgsl(include_str!("flat.wgsl").into()) });
        let body_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("ring-body"), source: wgpu::ShaderSource::Wgsl(include_str!("body.wgsl").into()) });
        let flat_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("ring-flat-pipeline"), bind_group_layouts: &[&stage_layout, &picture_layout], push_constant_ranges: &[] });
        let solid_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("ring-body-pipeline"), bind_group_layouts: &[&body_layout], push_constant_ranges: &[] });

        let flat_attributes = wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32, 2 => Float32, 3 => Float32x2, 4 => Unorm8x4, 5 => Float32, 6 => Float32];
        let body_attributes = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x3, 3 => Uint32];
        let build = |label: &str, layout: &wgpu::PipelineLayout, shader: &wgpu::ShaderModule, entry: [&str; 2], buffer: wgpu::VertexBufferLayout, blend: Option<wgpu::BlendState>, cull: Option<wgpu::Face>| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(layout),
                vertex: wgpu::VertexState { module: shader, entry_point: Some(entry[0]), compilation_options: Default::default(), buffers: &[buffer] },
                fragment: Some(wgpu::FragmentState {
                    module: shader,
                    entry_point: Some(entry[1]),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState { format: COLOR, blend, write_mask: wgpu::ColorWrites::ALL })],
                }),
                primitive: wgpu::PrimitiveState { cull_mode: cull, ..Default::default() },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH,
                    depth_write_enabled: true,
                    depth_compare: wgpu::CompareFunction::Greater,
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: wgpu::MultisampleState { count: SAMPLES, ..Default::default() },
                multiview: None,
                cache: None,
            })
        };
        let flat_vertex = || wgpu::VertexBufferLayout { array_stride: std::mem::size_of::<Vtx>() as u64, step_mode: wgpu::VertexStepMode::Vertex, attributes: &flat_attributes };
        let body_vertex = || wgpu::VertexBufferLayout { array_stride: std::mem::size_of::<BodyVertex>() as u64, step_mode: wgpu::VertexStepMode::Vertex, attributes: &body_attributes };
        let screen = wgpu::BlendState {
            color: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::One, dst_factor: wgpu::BlendFactor::OneMinusSrc, operation: wgpu::BlendOperation::Add },
            alpha: wgpu::BlendComponent::OVER,
        };
        let normal = build("ring-normal", &flat_layout, &flat_shader, ["vs_flat", "fs_flat"], flat_vertex(), Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING), None);
        let glow = build("ring-glow", &flat_layout, &flat_shader, ["vs_flat", "fs_flat"], flat_vertex(), Some(screen), None);
        let skin = build("ring-skin", &solid_layout, &body_shader, ["vs_skin", "fs_skin"], body_vertex(), None, None);
        let ink = build("ring-ink", &solid_layout, &body_shader, ["vs_ink", "fs_ink"], body_vertex(), None, Some(wgpu::Face::Front));

        let slots = (0..MAX_BODIES)
            .map(|_| {
                let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("ring-wrestler"),
                    size: std::mem::size_of::<WrestlerUbo>() as u64,
                    usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
                let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("ring-wrestler-group"),
                    layout: &body_layout,
                    entries: &[wgpu::BindGroupEntry { binding: 0, resource: buffer.as_entire_binding() }],
                });
                (buffer, group)
            })
            .collect();
        let blank_picture = Art { width: 1, height: 1, levels: vec![vec![255; 4]] };
        let blank = Self::upload(&device, &queue, &picture_layout, &blank_picture);
        let room = 1 << 20;
        let vertices = vertex_buffer(&device, room);
        Self {
            device, queue, normal, glow, skin, ink, stage, letters, picture_layout, blank, pictures: HashMap::new(), slots, meshes: HashMap::new(), vertices, room, target: None, shown_id: None,
        }
    }

    fn upload(device: &wgpu::Device, queue: &wgpu::Queue, layout: &wgpu::BindGroupLayout, p: &Art) -> wgpu::BindGroup {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("ring-picture"),
            size: wgpu::Extent3d { width: p.width, height: p.height, depth_or_array_layers: 1 },
            mip_level_count: p.levels.len() as u32,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        for (level, data) in p.levels.iter().enumerate() {
            let (w, h) = ((p.width >> level).max(1), (p.height >> level).max(1));
            queue.write_texture(
                wgpu::TexelCopyTextureInfo { texture: &texture, mip_level: level as u32, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
                data,
                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w * 4), rows_per_image: Some(h) },
                wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            );
        }
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("ring-picture-group"),
            layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&texture.create_view(&Default::default())) }],
        })
    }

    pub fn add_picture(&mut self, tex: Tex, p: &Art) {
        let group = Self::upload(&self.device, &self.queue, &self.picture_layout, p);
        self.pictures.insert(tex, group);
    }

    pub fn drop_picture(&mut self, tex: Tex) {
        self.pictures.remove(&tex);
    }

    /// Keeps the bodies of the wrestlers on stage and forgets the rest.
    pub fn dress(&mut self, cast: &[(usize, usize, bool)]) {
        self.meshes.retain(|k, _| cast.contains(k));
        for &(id, side, alternate) in cast {
            if self.meshes.contains_key(&(id, side, alternate)) {
                continue;
            }
            let m = body::sculpt(id, body::kit(side, alternate));
            let buffer = |label, contents: &[u8], usage| self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: Some(label), contents, usage });
            let mesh = Mesh {
                vertices: buffer("ring-body-vertices", bytemuck::cast_slice(&m.vertices), wgpu::BufferUsages::VERTEX),
                indices: buffer("ring-body-indices", bytemuck::cast_slice(&m.indices), wgpu::BufferUsages::INDEX),
                belt_start: m.belt_start,
                count: m.indices.len() as u32,
            };
            self.meshes.insert((id, side, alternate), mesh);
        }
    }

    fn resize(&mut self, rs: &RenderState, size: [u32; 2]) {
        if self.target.as_ref().is_some_and(|t| t.size == size) {
            return;
        }
        let make = |label, format, samples, usage| {
            self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d { width: size[0], height: size[1], depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: samples,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage,
                view_formats: &[],
            })
        };
        let attach = wgpu::TextureUsages::RENDER_ATTACHMENT;
        let color = make("ring-color", COLOR, SAMPLES, attach).create_view(&Default::default());
        let depth = make("ring-depth", DEPTH, SAMPLES, attach).create_view(&Default::default());
        let flat = make("ring-flat", COLOR, 1, attach | wgpu::TextureUsages::COPY_SRC);
        // egui expects textures that convert to linear light when they are read.
        let shown = make("ring-shown", wgpu::TextureFormat::Rgba8UnormSrgb, 1, wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST);
        let view = shown.create_view(&Default::default());
        let mut egui = rs.renderer.write();
        match self.shown_id {
            Some(id) => egui.update_egui_texture_from_wgpu_texture(&self.device, &view, wgpu::FilterMode::Linear, id),
            None => self.shown_id = Some(egui.register_native_texture(&self.device, &view, wgpu::FilterMode::Linear)),
        }
        let flat_view = flat.create_view(&Default::default());
        self.target = Some(Target { size, color, depth, flat, flat_view, shown });
    }

    /// Draws the picture and returns the texture to show.
    pub fn render(&mut self, rs: &RenderState, canvas: &mut Canvas, scene: Option<&Scene>, size: [u32; 2]) -> TextureId {
        self.resize(rs, size);
        if std::mem::take(&mut canvas.letters.dirty) {
            self.queue.write_texture(
                self.letters.as_image_copy(),
                &canvas.letters.pixels,
                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(ATLAS as u32), rows_per_image: Some(ATLAS as u32) },
                self.letters.size(),
            );
        }
        let bytes: &[u8] = bytemuck::cast_slice(&canvas.vertices);
        if bytes.len() as u64 > self.room {
            self.room = (bytes.len() as u64).next_power_of_two();
            self.vertices = vertex_buffer(&self.device, self.room);
        }
        self.queue.write_buffer(&self.vertices, 0, bytes);
        let small = |m: &Mat| m.map(|v| v as f32);
        if let Some(s) = scene {
            for (b, (buffer, _)) in s.bodies.iter().zip(&self.slots) {
                let l = (0.35f32 * 0.35 + 0.72 * 0.72 + 0.6 * 0.6).sqrt();
                let rim = body::linear([0xff5a86, 0x4fd0ff][b.side]);
                let low = b.joints[body::HEAD][13] <= 0.96;
                let ubo = WrestlerUbo {
                    view: small(&s.view),
                    proj: small(&s.proj),
                    joints: b.joints.map(|j| small(&j)),
                    key: [0.35 / l, 0.72 / l, 0.6 / l, b.hit],
                    rim: [rim[0], rim[1], rim[2], b.glow],
                    extra: [s.shake[0], s.shake[1], low as u8 as f32, 0.013],
                };
                self.queue.write_buffer(buffer, 0, bytemuck::bytes_of(&ubo));
            }
        }
        let t = self.target.as_ref().expect("sized above");
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("ring-encoder") });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("ring-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &t.color,
                    resolve_target: Some(&t.flat_view),
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color { r: 0.035, g: 0.02, b: 0.07, a: 1.0 }), store: wgpu::StoreOp::Discard },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &t.depth,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(0.0), store: wgpu::StoreOp::Discard }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            let (behind, front) = canvas.batches.split_at(canvas.behind.min(canvas.batches.len()));
            self.draw_flat(&mut pass, behind);
            if let Some(s) = scene {
                for (b, (_, group)) in s.bodies.iter().zip(&self.slots) {
                    let Some(mesh) = self.meshes.get(&(b.wrestler, b.side, b.alternate)) else { continue };
                    pass.set_vertex_buffer(0, mesh.vertices.slice(..));
                    pass.set_index_buffer(mesh.indices.slice(..), wgpu::IndexFormat::Uint32);
                    pass.set_pipeline(&self.skin);
                    pass.set_bind_group(0, group, &[]);
                    pass.draw_indexed(0..if b.belt { mesh.count } else { mesh.belt_start }, 0, 0..1);
                    pass.set_pipeline(&self.ink);
                    pass.set_bind_group(0, group, &[]);
                    pass.draw_indexed(0..mesh.belt_start, 0, 0..1);
                }
            }
            self.draw_flat(&mut pass, front);
        }
        encoder.copy_texture_to_texture(t.flat.as_image_copy(), t.shown.as_image_copy(), t.flat.size());
        self.queue.submit(Some(encoder.finish()));
        self.shown_id.expect("registered above")
    }

    fn draw_flat(&self, pass: &mut wgpu::RenderPass, batches: &[Batch]) {
        if batches.is_empty() {
            return;
        }
        pass.set_vertex_buffer(0, self.vertices.slice(..));
        for b in batches {
            pass.set_pipeline(if b.glow { &self.glow } else { &self.normal });
            pass.set_bind_group(0, &self.stage, &[]);
            pass.set_bind_group(1, self.pictures.get(&b.tex).unwrap_or(&self.blank), &[]);
            pass.draw(b.start..b.end, 0..1);
        }
    }
}
