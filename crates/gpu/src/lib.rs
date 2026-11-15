//! ToonCraft's GPU renderer (wgpu): drawings, layers, compositing and presenting the canvas to a
//! window surface, for what `tooncraft-engine` describes.
//!
//! The core describes a frame as its layers back to front (each a picture with an opacity and
//! perhaps a tint: the onion skin's neighbours are layers too). The renderer keeps a texture per
//! picture, sending only the tiles whose version changed; composites them over the paper into a
//! canvas texture (with smaller copies for zooming out) only when the frame's revision changes;
//! and every time draws that canvas into the target through the view.

use std::collections::HashMap;
use std::num::NonZeroU64;
use std::sync::mpsc;

use tooncraft_engine::raster::{Raster, TILE, TILE_BYTES};

pub use wgpu;

/// The format of the layers' and the canvas's textures: premultiplied bytes, blended as they are.
pub const CANVAS_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

/// The most bytes of layer textures kept on the GPU at once (the least recently drawn go first).
pub const LAYER_BUDGET: u64 = 256 << 20;

/// A device to draw with.
#[derive(Clone, Debug)]
pub struct Gpu {
    pub instance: wgpu::Instance,
    pub adapter: wgpu::Adapter,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
}

impl Gpu {
    /// A device with no window (tests, exports).
    pub fn headless() -> Result<Gpu, String> {
        Gpu::create(wgpu::Instance::default(), None)
    }

    /// A device that can draw into `surface`, made from `instance`.
    pub fn for_surface(instance: wgpu::Instance, surface: &wgpu::Surface<'_>) -> Result<Gpu, String> {
        Gpu::create(instance, Some(surface))
    }

    fn create(instance: wgpu::Instance, surface: Option<&wgpu::Surface<'_>>) -> Result<Gpu, String> {
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            force_fallback_adapter: false,
            compatible_surface: surface,
            apply_limit_buckets: false,
        }))
        .map_err(|e| format!("no GPU: {e}"))?;
        let info = adapter.get_info();
        log::info!("GPU: {} ({:?})", info.name, info.backend);
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("tooncraft"),
            required_limits: adapter.limits(),
            memory_hints: wgpu::MemoryHints::MemoryUsage,
            ..Default::default()
        }))
        .map_err(|e| format!("the GPU's device: {e}"))?;
        // a validation error must never take the app down: log it instead
        device.on_uncaptured_error(std::sync::Arc::new(|e| log::error!("GPU error: {e}")));
        Ok(Gpu { instance, adapter, device, queue })
    }
}

/// One layer of a frame: a picture, its opacity, its tint (its colour replaced) if any, and where
/// it shows: the map `[a, b, c, d, e, f]` from its pixels to the canvas's,
/// `(a·x + c·y + e, b·x + d·y + f)`.
#[derive(Clone, Copy, Debug)]
pub struct FrameLayer<'a> {
    /// Names the picture's texture: the same id means the same texture, updated tile by tile.
    pub id: u64,
    pub pixels: &'a Raster,
    pub opacity: f32,
    pub tint: Option<[f32; 3]>,
    pub transform: [f32; 6],
}

/// A layer shown where it is.
pub const UNMOVED: [f32; 6] = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

/// A layer scaled up more than this many times shows its pixels as they are; less, blended between
/// them.
pub const NEAREST_ABOVE: f32 = 2.0;

/// What a frame of the canvas shows.
#[derive(Clone, Debug)]
pub struct Frame<'a> {
    /// The canvas's size in pixels.
    pub canvas: (u32, u32),
    /// The paper's colour (sRGB, opaque), or none for a clear canvas.
    pub paper: Option<[f32; 3]>,
    /// Back to front.
    pub layers: Vec<FrameLayer<'a>>,
    /// Changes whenever anything above does: the same revision reuses the last composite.
    pub revision: u64,
}

/// The view: the canvas-to-target map `p ↦ (a·x + c·y + e, b·x + d·y + f)` in target pixels.
pub type ViewMap = [f32; 6];

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct LayerParams {
    tint: [f32; 4],
    opacity: [f32; 4],
    /// The map back from the canvas into the layer's pixels (a, b, c, d) and (e, f, moved,
    /// nearest).
    back: [f32; 4],
    back_move: [f32; 4],
}

/// The parameters' map back for `transform`: none (unmoved), or its inverse and whether to take
/// the nearest pixel.
fn back_params(transform: [f32; 6]) -> ([f32; 4], [f32; 4]) {
    let [a, b, c, d, e, f] = transform;
    let close = |x: f32, y: f32| (x - y).abs() < 1e-6;
    let unmoved = close(a, 1.0) && close(b, 0.0) && close(c, 0.0) && close(d, 1.0) && e.abs() < 1e-4 && f.abs() < 1e-4;
    let det = a * d - b * c;
    if unmoved || !transform.iter().all(|v| v.is_finite()) {
        return ([1.0, 0.0, 0.0, 1.0], [0.0; 4]);
    }
    if det.abs() < 1e-12 {
        // folded away: nothing of it shows
        return ([0.0; 4], [-1.0e9, -1.0e9, 1.0, 1.0]);
    }
    let inv = 1.0 / det;
    let (ia, ib, ic, id) = (d * inv, -b * inv, -c * inv, a * inv);
    let (ie, iff) = (-(ia * e + ic * f), -(ib * e + id * f));
    let nearest = if det.abs().sqrt() > NEAREST_ABOVE { 1.0 } else { 0.0 };
    ([ia, ib, ic, id], [ie, iff, 1.0, nearest])
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct DisplayParams {
    m: [f32; 4],
    t: [f32; 4],
    screen: [f32; 4],
}

/// Each layer's parameters sit this far apart in their buffer (the dynamic offset's alignment).
const PARAMS_STRIDE: u64 = 256;

struct LayerTex {
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    size: (u32, u32),
    /// Each tile's version as sent (0: clear).
    versions: Vec<u64>,
    /// The render that last drew it.
    used: u64,
}

struct CanvasTex {
    texture: wgpu::Texture,
    size: (u32, u32),
    /// One view per mip level, and one of them all.
    levels: Vec<wgpu::TextureView>,
    all: wgpu::TextureView,
}

/// Draws frames of one canvas into targets of one format.
pub struct Renderer {
    format: wgpu::TextureFormat,
    layer_pipeline: wgpu::RenderPipeline,
    layer_bgl: wgpu::BindGroupLayout,
    layer_params: wgpu::Buffer,
    params_capacity: u64,
    down_pipeline: wgpu::RenderPipeline,
    down_bgl: wgpu::BindGroupLayout,
    display_pipeline: wgpu::RenderPipeline,
    display_bgl: wgpu::BindGroupLayout,
    display_params: wgpu::Buffer,
    sampler: wgpu::Sampler,
    canvas: Option<CanvasTex>,
    composed: Option<u64>,
    layers: HashMap<u64, LayerTex>,
    renders: u64,
}

const PREMULTIPLIED_OVER: wgpu::BlendState = wgpu::BlendState {
    color: wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::One,
        dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
        operation: wgpu::BlendOperation::Add,
    },
    alpha: wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::One,
        dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
        operation: wgpu::BlendOperation::Add,
    },
};

fn texture_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}

fn uniform_entry(binding: u32, visibility: wgpu::ShaderStages, dynamic: bool, size: u64) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: dynamic,
            min_binding_size: NonZeroU64::new(size),
        },
        count: None,
    }
}

fn pipeline(
    device: &wgpu::Device,
    label: &str,
    source: &str,
    bgl: &wgpu::BindGroupLayout,
    (vs, fs): (&str, &str),
    format: wgpu::TextureFormat,
    blend: Option<wgpu::BlendState>,
    topology: wgpu::PrimitiveTopology,
) -> wgpu::RenderPipeline {
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some(label),
        source: wgpu::ShaderSource::Wgsl(source.into()),
    });
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some(label),
        bind_group_layouts: &[Some(bgl)],
        immediate_size: 0,
    });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(label),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: &module,
            entry_point: Some(vs),
            compilation_options: Default::default(),
            buffers: &[],
        },
        primitive: wgpu::PrimitiveState { topology, ..Default::default() },
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        fragment: Some(wgpu::FragmentState {
            module: &module,
            entry_point: Some(fs),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState { format, blend, write_mask: wgpu::ColorWrites::ALL })],
        }),
        multiview_mask: None,
        cache: None,
    })
}

/// Begins a pass drawing into `view`.
fn begin<'e>(
    encoder: &'e mut wgpu::CommandEncoder,
    label: &str,
    view: &wgpu::TextureView,
    load: wgpu::LoadOp<wgpu::Color>,
) -> wgpu::RenderPass<'e> {
    encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some(label),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations { load, store: wgpu::StoreOp::Store },
        })],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    })
}

static ZEROS: [u8; TILE_BYTES] = [0; TILE_BYTES];

impl Renderer {
    /// A renderer drawing into targets of `format`.
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Renderer {
        let frag = wgpu::ShaderStages::FRAGMENT;
        let layer_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("layer"),
            entries: &[texture_entry(0), uniform_entry(1, frag, true, size_of::<LayerParams>() as u64)],
        });
        let down_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("down"),
            entries: &[texture_entry(0)],
        });
        let display_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("display"),
            entries: &[
                texture_entry(0),
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: frag,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                uniform_entry(2, wgpu::ShaderStages::VERTEX, false, size_of::<DisplayParams>() as u64),
            ],
        });
        let list = wgpu::PrimitiveTopology::TriangleList;
        let layer_pipeline = pipeline(
            device,
            "layer",
            include_str!("shaders/layer.wgsl"),
            &layer_bgl,
            ("vs_full", "fs_layer"),
            CANVAS_FORMAT,
            Some(PREMULTIPLIED_OVER),
            list,
        );
        let down_pipeline = pipeline(
            device,
            "down",
            include_str!("shaders/down.wgsl"),
            &down_bgl,
            ("vs_full", "fs_down"),
            CANVAS_FORMAT,
            None,
            list,
        );
        let display_pipeline = pipeline(
            device,
            "display",
            include_str!("shaders/display.wgsl"),
            &display_bgl,
            ("vs_display", "fs_display"),
            format,
            Some(PREMULTIPLIED_OVER),
            wgpu::PrimitiveTopology::TriangleStrip,
        );
        let params_capacity = 16;
        let layer_params = params_buffer(device, params_capacity);
        let display_params = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("display"),
            size: size_of::<DisplayParams>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("canvas"),
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });
        Renderer {
            format,
            layer_pipeline,
            layer_bgl,
            layer_params,
            params_capacity,
            down_pipeline,
            down_bgl,
            display_pipeline,
            display_bgl,
            display_params,
            sampler,
            canvas: None,
            composed: None,
            layers: HashMap::new(),
            renders: 0,
        }
    }

    /// The format of the targets it draws into.
    pub fn format(&self) -> wgpu::TextureFormat {
        self.format
    }

    /// How many layer textures it keeps.
    pub fn kept_layers(&self) -> usize {
        self.layers.len()
    }

    /// Forgets the composite, so the next render makes it again.
    pub fn invalidate(&mut self) {
        self.composed = None;
    }

    /// Draws `frame` into `target` (`target_size` pixels) through `view`, over `surround` (the
    /// target's colour around the canvas, as the target encodes it). The commands are returned to
    /// be submitted before anything drawn over them.
    pub fn render(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        frame: &Frame<'_>,
        target: &wgpu::TextureView,
        target_size: (u32, u32),
        view: ViewMap,
        surround: [f32; 4],
    ) -> wgpu::CommandBuffer {
        self.renders += 1;
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("canvas") });
        let max_side = device.limits().max_texture_dimension_2d;
        let size = (frame.canvas.0.clamp(1, max_side), frame.canvas.1.clamp(1, max_side));
        if self.canvas.as_ref().is_none_or(|c| c.size != size) {
            self.canvas = Some(canvas_texture(device, size));
            self.composed = None;
        }
        let mut uploaded = false;
        for layer in &frame.layers {
            uploaded |= self.sync_layer(device, queue, layer.id, layer.pixels);
        }
        self.evict();
        if uploaded || self.composed != Some(frame.revision) {
            self.compose(device, queue, &mut encoder, frame);
            self.composed = Some(frame.revision);
        }
        self.display(device, queue, &mut encoder, target, target_size, view, surround);
        encoder.finish()
    }

    /// Brings the texture of picture `id` up to date with `pixels`; true when anything was sent.
    fn sync_layer(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, id: u64, pixels: &Raster) -> bool {
        let size = (pixels.width(), pixels.height());
        let (cols, rows) = pixels.grid();
        let renders = self.renders;
        let tex = match self.layers.get_mut(&id) {
            Some(t) if t.size == size => t,
            _ => {
                let texture = device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("layer"),
                    size: extent(size.0, size.1),
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: CANVAS_FORMAT,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                    view_formats: &[],
                });
                let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
                let versions = vec![0; (cols * rows) as usize];
                self.layers.entry(id).insert_entry(LayerTex { texture, view, size, versions, used: renders }).into_mut()
            }
        };
        tex.used = renders;
        let mut sent = false;
        for ty in 0..rows {
            for tx in 0..cols {
                let Some(kept) = tex.versions.get_mut((ty * cols + tx) as usize) else { continue };
                let version = pixels.tile_version(tx, ty);
                if *kept == version {
                    continue;
                }
                *kept = version;
                sent = true;
                let data = pixels.tile(tx, ty).map_or(&ZEROS[..], |t| &t.px[..]);
                let (x, y) = (tx * TILE, ty * TILE);
                queue.write_texture(
                    wgpu::TexelCopyTextureInfo {
                        texture: &tex.texture,
                        mip_level: 0,
                        origin: wgpu::Origin3d { x, y, z: 0 },
                        aspect: wgpu::TextureAspect::All,
                    },
                    data,
                    wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(TILE * 4),
                        rows_per_image: Some(TILE),
                    },
                    extent(TILE.min(size.0 - x), TILE.min(size.1 - y)),
                );
            }
        }
        sent
    }

    /// Lets go of the least recently drawn layer textures past the budget (never this render's).
    fn evict(&mut self) {
        let bytes = |t: &LayerTex| u64::from(t.size.0) * u64::from(t.size.1) * 4;
        let mut total: u64 = self.layers.values().map(bytes).sum();
        while total > LAYER_BUDGET {
            let oldest = self.layers.iter().filter(|(_, t)| t.used < self.renders).min_by_key(|(_, t)| t.used);
            let Some((&id, t)) = oldest else { break };
            total -= bytes(t);
            self.layers.remove(&id);
        }
    }

    fn compose(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        frame: &Frame<'_>,
    ) {
        let count = frame.layers.len() as u64;
        if count > self.params_capacity {
            self.params_capacity = count.next_power_of_two();
            self.layer_params = params_buffer(device, self.params_capacity);
        }
        let Some(canvas) = self.canvas.as_ref() else { return };
        let mut params = vec![0u8; (PARAMS_STRIDE * count.max(1)) as usize];
        for (i, layer) in frame.layers.iter().enumerate() {
            let (back, back_move) = back_params(layer.transform);
            let p = LayerParams {
                tint: layer.tint.map_or([0.0; 4], |[r, g, b]| [r, g, b, 1.0]),
                opacity: [if layer.opacity.is_finite() { layer.opacity.clamp(0.0, 1.0) } else { 0.0 }, 0.0, 0.0, 0.0],
                back,
                back_move,
            };
            let at = i * PARAMS_STRIDE as usize;
            if let Some(slot) = params.get_mut(at..at + size_of::<LayerParams>()) {
                slot.copy_from_slice(bytemuck::bytes_of(&p));
            }
        }
        queue.write_buffer(&self.layer_params, 0, &params);
        let groups: Vec<Option<wgpu::BindGroup>> = frame
            .layers
            .iter()
            .map(|layer| {
                let tex = self.layers.get(&layer.id)?;
                Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("layer"),
                    layout: &self.layer_bgl,
                    entries: &[
                        wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&tex.view) },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                                buffer: &self.layer_params,
                                offset: 0,
                                size: NonZeroU64::new(size_of::<LayerParams>() as u64),
                            }),
                        },
                    ],
                }))
            })
            .collect();
        let clear = match frame.paper {
            Some([r, g, b]) => wgpu::Color { r: f64::from(r), g: f64::from(g), b: f64::from(b), a: 1.0 },
            None => wgpu::Color::TRANSPARENT,
        };
        if let Some(level0) = canvas.levels.first() {
            let mut pass = begin(encoder, "compose", level0, wgpu::LoadOp::Clear(clear));
            pass.set_pipeline(&self.layer_pipeline);
            for (i, group) in groups.iter().enumerate() {
                let Some(group) = group else { continue };
                pass.set_bind_group(0, group, &[(i as u64 * PARAMS_STRIDE) as u32]);
                pass.draw(0..3, 0..1);
            }
        }
        // the smaller copies, each from the one before
        for pair in canvas.levels.windows(2) {
            let [from, to] = pair else { continue };
            let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("down"),
                layout: &self.down_bgl,
                entries: &[wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(from) }],
            });
            let mut pass = begin(encoder, "down", to, wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT));
            pass.set_pipeline(&self.down_pipeline);
            pass.set_bind_group(0, &group, &[]);
            pass.draw(0..3, 0..1);
        }
    }

    fn display(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        target_size: (u32, u32),
        view: ViewMap,
        surround: [f32; 4],
    ) {
        let [r, g, b, a] = surround.map(f64::from);
        let mut pass = begin(encoder, "display", target, wgpu::LoadOp::Clear(wgpu::Color { r, g, b, a }));
        let Some(canvas) = self.canvas.as_ref() else { return };
        if !view.iter().all(|v| v.is_finite()) {
            return;
        }
        let [va, vb, vc, vd, ve, vf] = view;
        let p = DisplayParams {
            m: [va, vb, vc, vd],
            t: [ve, vf, canvas.size.0 as f32, canvas.size.1 as f32],
            screen: [target_size.0.max(1) as f32, target_size.1.max(1) as f32, 0.0, 0.0],
        };
        queue.write_buffer(&self.display_params, 0, bytemuck::bytes_of(&p));
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("display"),
            layout: &self.display_bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&canvas.all) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                wgpu::BindGroupEntry { binding: 2, resource: self.display_params.as_entire_binding() },
            ],
        });
        pass.set_pipeline(&self.display_pipeline);
        pass.set_bind_group(0, &group, &[]);
        pass.draw(0..4, 0..1);
    }

    /// The composite's pixels (premultiplied, row by row), as the last render made it.
    pub fn read_canvas(&self, gpu: &Gpu) -> Result<Vec<u8>, String> {
        let canvas = self.canvas.as_ref().ok_or("nothing rendered yet")?;
        read_texture(gpu, &canvas.texture, canvas.size.0, canvas.size.1)
    }
}

fn params_buffer(device: &wgpu::Device, capacity: u64) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("layer params"),
        size: PARAMS_STRIDE * capacity.max(1),
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

fn canvas_texture(device: &wgpu::Device, size: (u32, u32)) -> CanvasTex {
    let mips = size.0.max(size.1).max(1).ilog2() + 1;
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("canvas"),
        size: extent(size.0, size.1),
        mip_level_count: mips,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: CANVAS_FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT
            | wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let levels = (0..mips)
        .map(|level| {
            texture.create_view(&wgpu::TextureViewDescriptor {
                label: Some("canvas level"),
                base_mip_level: level,
                mip_level_count: Some(1),
                ..Default::default()
            })
        })
        .collect();
    let all = texture.create_view(&wgpu::TextureViewDescriptor::default());
    CanvasTex { texture, size, levels, all }
}

fn extent(width: u32, height: u32) -> wgpu::Extent3d {
    wgpu::Extent3d { width: width.max(1), height: height.max(1), depth_or_array_layers: 1 }
}

/// Reads a texture's first level back: 4 bytes a pixel, rows top to bottom without padding.
pub fn read_texture(gpu: &Gpu, texture: &wgpu::Texture, width: u32, height: u32) -> Result<Vec<u8>, String> {
    let row = width as usize * 4;
    let padded = row.div_ceil(256) * 256;
    let size = (padded * height as usize) as u64;
    let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("readback"),
        size,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("readback") });
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded as u32),
                rows_per_image: Some(height),
            },
        },
        extent(width, height),
    );
    gpu.queue.submit([encoder.finish()]);
    let (tx, rx) = mpsc::channel();
    buffer.slice(..).map_async(wgpu::MapMode::Read, move |r| {
        let _ = tx.send(r);
    });
    gpu.device.poll(wgpu::PollType::wait_indefinitely()).map_err(|e| e.to_string())?;
    rx.recv().map_err(|e| e.to_string())?.map_err(|e| e.to_string())?;
    let view = buffer.slice(..).get_mapped_range().map_err(|e| e.to_string())?;
    let mut out = Vec::with_capacity(row * height as usize);
    for chunk in view.chunks(padded.max(1)) {
        out.extend_from_slice(chunk.get(..row).unwrap_or(chunk));
    }
    drop(view);
    buffer.unmap();
    Ok(out)
}
