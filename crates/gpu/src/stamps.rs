//! Brush stamps laid on the GPU the canvas draws with: a batch of a stroke's stamps (see
//! `tooncraft_engine::paint::StampJob`) laid on its tiles' coverage masks, one invocation a pixel
//! taking the stamps that reach its tile in their order, the processor's steps in the same order
//! (the masks within a level of the processor's). The masks are sent, laid on and read back; the
//! brush's pictures are sent once and kept while the brush draws with them, and the batches'
//! buffers are kept and reused (made larger as a batch needs: a pen sends one a sample). The
//! pipeline binds [`STORAGE_BUFFERS`] storage buffers, which every device with compute shaders
//! takes but OpenGL ES's can be short of: a device without compute shaders or with fewer, a
//! pipeline it refuses, or a batch past its buffers or refused, is left to the processor.

use std::num::NonZeroU64;

use std::sync::{Mutex, PoisonError};
use tooncraft_engine::paint::{STAMP_WORDS, StampJob};
use tooncraft_engine::raster::TILE;

use crate::{Gpu, WAIT_LONGEST, wait_for};

/// The look's words the shader reads (the job's eight, the tile count, where the cells start in
/// the batch's words and the grain in the pictures', and padding).
const LOOK_WORDS: usize = 12;

/// The storage buffers the stamps' shader binds: the stamps, the batch's other words (the tiles'
/// origins and lists, the order, the cells), the masks, and the brush's pictures. Four is the
/// fewest a device with compute shaders takes in a stage (an OpenGL ES one may take no more).
pub const STORAGE_BUFFERS: u32 = 4;

/// The stamps' pipeline on a device.
pub struct Stamps {
    gpu: Gpu,
    pipeline: wgpu::ComputePipeline,
    layout: wgpu::BindGroupLayout,
    /// The brush pictures last sent and the buffers kept for the batches.
    kept: Mutex<Kept>,
}

/// What a [`Stamps`] keeps between batches: the brush pictures last sent (where they were, how
/// long) and their buffers, each part of a batch's buffer by its name, and whether the batch at
/// hand made one.
#[derive(Default)]
struct Kept {
    sent: Option<Sent>,
    buffers: Vec<(&'static str, wgpu::Buffer)>,
    made: bool,
}

/// Buffer `b` bound at `binding`.
fn entry(binding: u32, b: &wgpu::Buffer) -> wgpu::BindGroupEntry<'_> {
    wgpu::BindGroupEntry { binding, resource: b.as_entire_binding() }
}

/// The shape and grain pictures as sent, in one buffer (the grain from word `grain_at`).
struct Sent {
    picture: (usize, usize),
    grain: (usize, usize),
    buffer: wgpu::Buffer,
    grain_at: u32,
}

/// `bytes` as whole words: how many.
fn words(bytes: usize) -> usize {
    bytes.div_ceil(4)
}

impl Stamps {
    /// The pipeline on `gpu`; why not when its device has no compute shaders, takes fewer storage
    /// buffers in a stage than it binds, or refuses it (the stamps stay on the processor, and no
    /// pipeline the device refused is left to fail each batch).
    pub fn new(gpu: &Gpu) -> Result<Stamps, String> {
        let flags = gpu.adapter.get_downlevel_capabilities().flags;
        if !flags.contains(wgpu::DownlevelFlags::COMPUTE_SHADERS) {
            return Err("the GPU has no compute shaders".to_owned());
        }
        let device = &gpu.device;
        let most = device.limits().max_storage_buffers_per_shader_stage;
        if most < STORAGE_BUFFERS {
            return Err(format!("the GPU takes {most} storage buffers in a shader, the stamps bind {STORAGE_BUFFERS}"));
        }
        let refused = device.push_error_scope(wgpu::ErrorFilter::Validation);
        let storage = |binding: u32, read_only: bool| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::COMPUTE,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Storage { read_only },
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("stamps"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: NonZeroU64::new((LOOK_WORDS * 4) as u64),
                    },
                    count: None,
                },
                storage(1, true),
                storage(2, true),
                storage(3, false),
                storage(4, true),
            ],
        });
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("stamps"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/stamps.wgsl").into()),
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("stamps"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("stamps"),
            layout: Some(&pipeline_layout),
            module: &module,
            entry_point: Some("lay"),
            compilation_options: Default::default(),
            cache: None,
        });
        if let Some(e) = pollster::block_on(refused.pop()) {
            return Err(format!("the GPU refused the stamps' pipeline: {e}"));
        }
        Ok(Stamps { gpu: gpu.clone(), pipeline, layout, kept: Mutex::new(Kept::default()) })
    }

    /// Writes `bytes` into `buffer` from byte `at` (a whole word's), the last word padded.
    fn write(&self, buffer: &wgpu::Buffer, at: u64, bytes: &[u8]) {
        let whole = bytes.len() / 4 * 4;
        if whole > 0 {
            self.gpu.queue.write_buffer(buffer, at, bytes.get(..whole).unwrap_or_default());
        }
        let rest = bytes.get(whole..).unwrap_or_default();
        if !rest.is_empty() {
            let mut last = [0u8; 4];
            last.get_mut(..rest.len()).unwrap_or_default().copy_from_slice(rest);
            self.gpu.queue.write_buffer(buffer, at + whole as u64, &last);
        }
    }

    /// A buffer of `parts` one after another, each from a whole word (one word at least).
    fn parts_buffer(&self, label: &str, parts: &[&[u8]], usage: wgpu::BufferUsages) -> wgpu::Buffer {
        let size = (parts.iter().map(|p| words(p.len())).sum::<usize>().max(1) * 4) as u64;
        let buffer = self.gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(label),
            size,
            usage: usage | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut at = 0;
        for part in parts {
            self.write(&buffer, at, part);
            at += (words(part.len()) * 4) as u64;
        }
        buffer
    }

    /// The kept buffer `name` holding at least `len` bytes (made, or made again larger, as needed:
    /// to the next power of two, 4 KB at least), with `parts` written one after another from its
    /// start, each from a whole word.
    fn kept_buffer(
        &self,
        kept: &mut Kept,
        name: &'static str,
        len: usize,
        parts: &[&[u8]],
        usage: wgpu::BufferUsages,
    ) -> wgpu::Buffer {
        let want = len.div_ceil(4).max(1) as u64 * 4;
        let usage = usage | wgpu::BufferUsages::COPY_DST;
        let found = kept.buffers.iter().find(|(n, b)| *n == name && b.size() >= want).map(|(_, b)| b.clone());
        let buffer = found.unwrap_or_else(|| {
            kept.made = true;
            let size = want.next_power_of_two().max(4096);
            let b = self.gpu.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(name),
                size,
                usage,
                mapped_at_creation: false,
            });
            kept.buffers.retain(|(n, _)| *n != name);
            kept.buffers.push((name, b.clone()));
            b
        });
        let mut at = 0;
        for part in parts {
            self.write(&buffer, at, part);
            at += (words(part.len()) * 4) as u64;
        }
        buffer
    }

    /// Lays `job`'s stamps on its masks in place.
    pub fn run(&self, job: &mut StampJob) -> Result<(), String> {
        let tiles = job.origins.len();
        let len = (TILE * TILE) as usize;
        if tiles == 0 {
            return Ok(());
        }
        if job.lists.len() != tiles || job.masks.len() != tiles * len || !job.stamps.len().is_multiple_of(STAMP_WORDS) {
            return Err("a batch of stamps that doesn't hold together".to_owned());
        }
        let device = &self.gpu.device;
        let limits = device.limits();
        let mask_bytes = (job.masks.len() * 4) as u64;
        // the batch's words: the tiles' origins, their lists, the order, then the cells' bytes
        let origins: Vec<i32> = job.origins.iter().flatten().copied().collect();
        let lists: Vec<u32> = job.lists.iter().flatten().copied().collect();
        let batch: [&[u8]; 4] = [
            bytemuck::cast_slice(&origins),
            bytemuck::cast_slice(&lists),
            bytemuck::cast_slice(&job.order),
            &job.cells,
        ];
        let cells_at = 4 * tiles + job.order.len();
        let biggest = [
            mask_bytes,
            (job.stamps.len() * 4) as u64,
            batch.iter().map(|p| words(p.len()) as u64 * 4).sum(),
            (words(job.picture.len()) + words(job.grain.len())) as u64 * 4,
        ]
        .into_iter()
        .max()
        .unwrap_or(0);
        if tiles > limits.max_compute_workgroups_per_dimension as usize
            || biggest > limits.max_storage_buffer_binding_size
            || biggest > limits.max_buffer_size
        {
            return Err(format!("a batch of {tiles} tiles doesn't fit the GPU's buffers"));
        }
        let storage = wgpu::BufferUsages::STORAGE;
        // one batch at a time: the kept buffers are its own while it runs
        let mut kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
        kept.made = false;
        // the brush's pictures, sent again only when they change
        let key = |b: &[u8]| (b.as_ptr() as usize, b.len());
        let fresh = kept.sent.as_ref().is_none_or(|s| s.picture != key(job.picture) || s.grain != key(job.grain));
        if fresh {
            kept.sent = Some(Sent {
                picture: key(job.picture),
                grain: key(job.grain),
                buffer: self.parts_buffer("stamps pictures", &[job.picture, job.grain], storage),
                grain_at: words(job.picture.len()) as u32,
            });
        }
        let Some(pictures) = kept.sent.as_ref().map(|s| (s.buffer.clone(), s.grain_at)) else {
            return Err("the brush's pictures weren't sent".to_owned());
        };
        let mut look = [0u32; LOOK_WORDS];
        look.get_mut(..8).unwrap_or_default().copy_from_slice(&job.look);
        look.get_mut(8..11).unwrap_or_default().copy_from_slice(&[tiles as u32, cells_at as u32, pictures.1]);
        let look_buffer = self.parts_buffer("stamps look", &[bytemuck::cast_slice(&look)], wgpu::BufferUsages::UNIFORM);
        let mut part = |name: &'static str, parts: &[&[u8]], usage: wgpu::BufferUsages| {
            let len = parts.iter().map(|p| words(p.len()) * 4).sum();
            self.kept_buffer(&mut kept, name, len, parts, usage)
        };
        let stamps = part("stamps", &[bytemuck::cast_slice(&job.stamps)], storage);
        let batch = part("stamps batch", &batch, storage);
        let masks = part("stamps masks", &[bytemuck::cast_slice(&job.masks)], storage | wgpu::BufferUsages::COPY_SRC);
        let readback =
            self.kept_buffer(&mut kept, "stamps readback", mask_bytes as usize, &[], wgpu::BufferUsages::MAP_READ);
        // (a batch that sent the pictures or made a buffer: its time holds a cost paid once)
        job.warming = fresh || kept.made;
        // a batch the device refuses is left to the processor (its masks as they were)
        let refused = device.push_error_scope(wgpu::ErrorFilter::Validation);
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("stamps"),
            layout: &self.layout,
            entries: &[
                entry(0, &look_buffer),
                entry(1, &stamps),
                entry(2, &batch),
                entry(3, &masks),
                entry(4, &pictures.0),
            ],
        });
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("stamps") });
        {
            let mut cp = encoder
                .begin_compute_pass(&wgpu::ComputePassDescriptor { label: Some("stamps"), timestamp_writes: None });
            cp.set_pipeline(&self.pipeline);
            cp.set_bind_group(0, &group, &[]);
            cp.dispatch_workgroups(tiles as u32, TILE, 1);
        }
        encoder.copy_buffer_to_buffer(&masks, 0, &readback, 0, mask_bytes);
        let done = self.gpu.queue.submit([encoder.finish()]);
        if let Some(e) = pollster::block_on(refused.pop()) {
            return Err(format!("the GPU refused a batch of stamps: {e}"));
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let slice = readback.slice(..mask_bytes);
        slice.map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        let watch = self.gpu.watch.clone();
        let waited = wait_for(device, done, WAIT_LONGEST, move || watch.is_lost())
            .and_then(|_| rx.recv_timeout(crate::WAIT_SLICE).map_err(|e| e.to_string()))
            .and_then(|r| r.map_err(|e| e.to_string()));
        if let Err(e) = waited {
            // (a buffer left waiting on its mapping is made afresh next time)
            kept.buffers.clear();
            return Err(e);
        }
        let read = slice.get_mapped_range().map(|view| {
            let out: &mut [u8] = bytemuck::cast_slice_mut(&mut job.masks);
            out.copy_from_slice(&view);
        });
        readback.unmap();
        read.map_err(|e| e.to_string())
    }
}
