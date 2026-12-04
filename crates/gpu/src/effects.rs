//! Effects run on the GPU over a symbol frame's composite (see `tooncraft_engine::nested`): the
//! frame is composited as any other, then each of its effects is a pass from its texture into a
//! second one or back, the last into its own. They do the processor's sums on the same bytes, so
//! what they make is what the processor's effects make of the frame drawn, within a level.
//!
//! Adjustments works pixel by pixel. Pixelate works over the box round what the frame paints (its
//! cells are laid from that box), which two small passes find first, without reading anything
//! back: each row's painted span into a texture one pixel wide, then the box of the spans into one
//! of two pixels, which the pixelate's pass reads.

use std::num::NonZeroU64;

use tooncraft_engine::effects::EffectKind;

use crate::{CANVAS_FORMAT, PARAMS_STRIDE, extent, pipeline, texture_entry, uniform_entry};

/// A pass's numbers, as the shader reads them.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Fx {
    a: [f32; 4],
    size: [f32; 4],
}

/// An effect's pass, with its numbers.
#[derive(Clone, Copy)]
enum Step {
    Pixelate([f32; 4]),
    Adjust([f32; 4]),
}

/// The passes `effects` take, in order (an effect the GPU doesn't run is never laid out for it:
/// see `tooncraft_engine::nested::runs_on_gpu`).
fn steps(effects: &[EffectKind]) -> Vec<Step> {
    effects
        .iter()
        .filter_map(|kind| match kind {
            EffectKind::Pixelate { cell_size, pivot } => {
                Some(Step::Pixelate([(*cell_size).clamp(1, 1 << 20) as f32, pivot.x, pivot.y, 0.0]))
            }
            EffectKind::Adjustments { hue, saturation, brightness, contrast } => {
                Some(Step::Adjust([*hue, *saturation, *brightness, *contrast]))
            }
            _ => None,
        })
        .collect()
}

/// Textures the passes share grow in steps of this many pixels a side.
const GROW: u32 = 256;

/// The shared textures are let go of once no frame with effects was composited for this many
/// renders.
const KEPT_RENDERS: u64 = 120;

struct Tex {
    texture: wgpu::Texture,
    view: wgpu::TextureView,
}

fn tex(device: &wgpu::Device, label: &str, (w, h): (u32, u32), copied_into: bool) -> Tex {
    let mut usage = wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING;
    if copied_into {
        usage |= wgpu::TextureUsages::COPY_DST;
    }
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: extent(w.max(1), h.max(1)),
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: CANVAS_FORMAT,
        usage,
        view_formats: &[],
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    Tex { texture, view }
}

/// The effects' pipelines on a device, and the textures their passes share.
pub(crate) struct EffectPasses {
    layout: wgpu::BindGroupLayout,
    rows: wgpu::RenderPipeline,
    bounds: wgpu::RenderPipeline,
    pixelate: wgpu::RenderPipeline,
    adjust: wgpu::RenderPipeline,
    /// Every pass's numbers of a render, each in a slot of its own.
    params: wgpu::Buffer,
    capacity: u64,
    next: u64,
    /// The second texture passes draw into and from: at least as large as the frame worked on.
    scratch: Option<Tex>,
    /// Each row's painted span, a pixel wide and at least as tall as the frame.
    spans: Option<Tex>,
    /// The box round what is painted, in two pixels.
    corners: Tex,
    /// The render that last ran effects.
    used: u64,
}

impl EffectPasses {
    pub(crate) fn new(device: &wgpu::Device) -> EffectPasses {
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("effects"),
            entries: &[
                texture_entry(0),
                texture_entry(1),
                uniform_entry(2, wgpu::ShaderStages::FRAGMENT, true, size_of::<Fx>() as u64),
            ],
        });
        let source = include_str!("shaders/effects.wgsl");
        let list = wgpu::PrimitiveTopology::TriangleList;
        let make = |label: &str, fs: &str| {
            pipeline(device, label, source, &layout, ("vs_full", fs), CANVAS_FORMAT, None, list)
        };
        EffectPasses {
            rows: make("effect rows", "fs_rows"),
            bounds: make("effect box", "fs_box"),
            pixelate: make("pixelate", "fs_pixelate"),
            adjust: make("adjustments", "fs_adjust"),
            layout,
            params: params(device, 16),
            capacity: 16,
            next: 0,
            scratch: None,
            spans: None,
            corners: tex(device, "effect box", (2, 1), false),
            used: 0,
        }
    }

    /// A render begins: its passes' numbers from the first slot, and the shared textures let go
    /// of when no frame has had effects for a while.
    pub(crate) fn begin(&mut self, renders: u64) {
        self.next = 0;
        if self.used + KEPT_RENDERS < renders {
            self.scratch = None;
            self.spans = None;
        }
    }

    /// The bytes the shared textures take.
    pub(crate) fn bytes(&self) -> u64 {
        let of = |t: &Option<Tex>| {
            t.as_ref().map_or(0, |t| u64::from(t.texture.width()) * u64::from(t.texture.height()) * 4)
        };
        of(&self.scratch) + of(&self.spans)
    }

    /// The shared textures made large enough for a frame `w` × `h`, and room for `slots` more
    /// passes' numbers.
    fn ready(&mut self, device: &wgpu::Device, (w, h): (u32, u32), slots: u64) {
        let most = device.limits().max_texture_dimension_2d;
        let grown = |v: u32| (v.div_ceil(GROW) * GROW).min(most).max(v);
        let (sw, sh) = self.scratch.as_ref().map_or((0, 0), |t| (t.texture.width(), t.texture.height()));
        if sw < w || sh < h {
            self.scratch = Some(tex(device, "effect scratch", (grown(w).max(sw), grown(h).max(sh)), true));
        }
        if self.spans.as_ref().is_none_or(|t| t.texture.height() < h) {
            self.spans = Some(tex(device, "effect rows", (1, grown(h)), false));
        }
        if self.next + slots > self.capacity {
            // (the passes drawn so far keep the buffer they were given)
            self.capacity = (self.next + slots).next_power_of_two();
            self.params = params(device, self.capacity);
            self.next = 0;
        }
    }

    /// Runs `effects` over the frame composited in `texture` (`view` its view), in place; `renders`
    /// the render's number.
    pub(crate) fn run(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        (texture, view): (&wgpu::Texture, &wgpu::TextureView),
        effects: &[EffectKind],
        renders: u64,
    ) {
        let steps = steps(effects);
        if steps.is_empty() {
            return;
        }
        let (w, h) = (texture.width(), texture.height());
        self.used = renders;
        self.ready(device, (w, h), steps.len() as u64 + 2);
        let (Some(scratch), Some(spans)) = (self.scratch.as_ref(), self.spans.as_ref()) else { return };
        let size = [w as f32, h as f32, 0.0, 0.0];
        let mut next = self.next;
        let mut pass = |encoder: &mut wgpu::CommandEncoder,
                        pipeline: &wgpu::RenderPipeline,
                        (src, bounds, dst): (&wgpu::TextureView, &wgpu::TextureView, &wgpu::TextureView),
                        a: [f32; 4],
                        (pw, ph): (u32, u32)| {
            queue.write_buffer(&self.params, next * PARAMS_STRIDE, bytemuck::bytes_of(&Fx { a, size }));
            let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("effect"),
                layout: &self.layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(src) },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(bounds) },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                            buffer: &self.params,
                            offset: 0,
                            size: NonZeroU64::new(size_of::<Fx>() as u64),
                        }),
                    },
                ],
            });
            let mut rp = crate::begin(encoder, "effect", dst, wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT));
            rp.set_viewport(0.0, 0.0, pw as f32, ph as f32, 0.0, 1.0);
            rp.set_scissor_rect(0, 0, pw, ph);
            rp.set_pipeline(pipeline);
            rp.set_bind_group(0, &group, &[(next * PARAMS_STRIDE) as u32]);
            rp.draw(0..3, 0..1);
            next += 1;
        };
        // the box round what the frame paints, for the effects laid from it
        if steps.iter().any(|s| matches!(s, Step::Pixelate(_))) {
            pass(encoder, &self.rows, (view, &self.corners.view, &spans.view), [0.0; 4], (1, h));
            pass(encoder, &self.bounds, (&spans.view, &spans.view, &self.corners.view), [0.0; 4], (2, 1));
        }
        // each effect from one texture into the other, the last into the frame's own: an odd
        // count starts from a copy of it
        let mut from_scratch = steps.len() % 2 == 1;
        if from_scratch {
            encoder.copy_texture_to_texture(texture.as_image_copy(), scratch.texture.as_image_copy(), extent(w, h));
        }
        for step in steps {
            let (src, dst) = if from_scratch { (&scratch.view, view) } else { (view, &scratch.view) };
            let (pipeline, a) = match step {
                Step::Pixelate(a) => (&self.pixelate, a),
                Step::Adjust(a) => (&self.adjust, a),
            };
            pass(encoder, pipeline, (src, &self.corners.view, dst), a, (w, h));
            from_scratch = !from_scratch;
        }
        self.next = next;
    }
}

fn params(device: &wgpu::Device, capacity: u64) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("effect params"),
        size: PARAMS_STRIDE * capacity.max(1),
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}
