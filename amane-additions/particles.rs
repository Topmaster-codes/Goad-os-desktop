use std::borrow::Cow;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::Instant;

use vello::wgpu::util::{BufferInitDescriptor, DeviceExt};

use vello::wgpu::naga::ShaderStage;
use vello::wgpu::{
    BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindGroupLayoutDescriptor,
    BindGroupLayoutEntry, BindingType, BlendState, Buffer, BufferBindingType, BufferDescriptor,
    BufferUsages, ColorTargetState, ColorWrites, ComputePipeline, ComputePipelineDescriptor,
    Device, FragmentState, LoadOp, Operations, PipelineLayout, PipelineLayoutDescriptor,
    RenderPassColorAttachment, RenderPassDescriptor, RenderPipeline, RenderPipelineDescriptor,
    ShaderModule, ShaderModuleDescriptor, ShaderSource, ShaderStages, StoreOp, Texture,
    TextureFormat, VertexState,
};

use crate::graphics::{Area, Transform, VALUE_ROWS};

use super::{Gpu, texture};

// the shader's time counts from when the first particles were drawn
static START: LazyLock<Instant> = LazyLock::new(Instant::now);

/*
 * Goad-OS addition, not upstream Amane: amane-additions/ holds this file and
 * particles.wgsl, and links them into vendor/amane (see amane-additions/README.md).
 * particles live in a buffer on the gpu. every frame a user's glsl compute
 * shader moves them, and particles.wgsl draws what it left there: each one a
 * dot, a streak or a little star
 */

const PAINTER: &str = include_str!("particles.wgsl");

// what amane puts in front of a particle shader
const STEPPER_INPUTS: &str = "#version 450
layout(local_size_x = 64) in;
layout(set = 0, binding = 0) uniform Size { vec2 size; };
layout(set = 0, binding = 1) uniform Time { float time; };
layout(set = 0, binding = 2) uniform Frame { float delta; float population; };
layout(set = 0, binding = 3) uniform Values { vec4 values[16]; };
struct Particle { vec4 place; vec4 color; vec4 shape; vec4 memory; };
layout(std430, set = 0, binding = 4) buffer Particles { Particle particles[]; };
";

// the four vec4s of a Particle
const PARTICLE_BYTES: u64 = 64;

// how many particles a workgroup moves, as STEPPER_INPUTS says
const GROUP: u32 = 64;

// seconds without being drawn after which they start over, all zero
const FORGOTTEN_AFTER: f32 = 0.5;

// the most they are moved by at once, so a slow frame doesn't throw them far
const LONGEST_STEP: f32 = 1.0 / 20.0;

pub struct Particles {
    count: u32,
    state: Buffer,
    stepper: ComputePipeline,
    stepper_inputs: BindGroupLayout,
    painter: RenderPipeline,
    painter_inputs: BindGroupLayout,
    moved: Option<Instant>,
}

impl Gpu {
    // moves the particles one frame on and draws them over the canvas
    pub(super) fn particles(
        &mut self,
        canvas: &Texture,
        shader: &Path,
        count: u32,
        values: &[[f32; 4]],
        area: Area,
        transform: Transform,
    ) {
        if !self.can_simulate {
            return;
        }

        let loaded = self.particles.get(shader);

        if loaded.is_none_or(|particles| particles.count != count) {
            let particles = Particles::load(&self.device, shader, count);

            self.particles.insert(PathBuf::from(shader), particles);
        }

        let now = Instant::now();

        let since = self
            .particles
            .get_mut(shader)
            .and_then(|particles| particles.moved.replace(now))
            .map(|before| now.duration_since(before).as_secs_f32());

        let (forgotten, delta) = match since {
            Some(since) if since < FORGOTTEN_AFTER => (false, since.min(LONGEST_STEP)),
            _ => (true, 1.0 / 60.0),
        };

        let particles = &self.particles[shader];

        let time = START.elapsed().as_secs_f32();

        let size = self.particle_row([area.width, area.height, 0.0, 0.0]);
        let time = self.particle_row([time, 0.0, 0.0, 0.0]);
        let frame = self.particle_row([delta, count as f32, 0.0, 0.0]);

        let placement = self.particle_rows([
            [area.x, area.y, area.width, area.height],
            [transform.sx, transform.kx, transform.tx, 0.0],
            [transform.ky, transform.sy, transform.ty, 0.0],
            [canvas.width() as f32, canvas.height() as f32, 0.0, 0.0],
        ]);

        let mut rows = [[0.0; 4]; VALUE_ROWS];

        for (row, value) in rows.iter_mut().zip(values) {
            *row = *value;
        }

        let values = self.particle_rows(rows);

        let stepper_inputs = self.device.create_bind_group(&BindGroupDescriptor {
            label: None,
            layout: &particles.stepper_inputs,
            entries: &[
                bound(0, &size),
                bound(1, &time),
                bound(2, &frame),
                bound(3, &values),
                bound(4, &particles.state),
            ],
        });

        let painter_inputs = self.device.create_bind_group(&BindGroupDescriptor {
            label: None,
            layout: &particles.painter_inputs,
            entries: &[bound(2, &placement), bound(4, &particles.state)],
        });

        let target = texture::view(canvas);

        let attachment = RenderPassColorAttachment {
            view: &target,
            depth_slice: None,
            resolve_target: None,
            ops: Operations {
                load: LoadOp::Load,
                store: StoreOp::Store,
            },
        };

        let mut encoder = self.take_encoder();

        if forgotten {
            encoder.clear_buffer(&particles.state, 0, None);
        }

        {
            let mut pass = encoder.begin_compute_pass(&Default::default());

            pass.set_pipeline(&particles.stepper);

            pass.set_bind_group(0, &stepper_inputs, &[]);

            pass.dispatch_workgroups(count.div_ceil(GROUP), 1, 1);
        }

        {
            let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
                color_attachments: &[Some(attachment)],
                ..Default::default()
            });

            pass.set_pipeline(&particles.painter);

            pass.set_bind_group(0, &painter_inputs, &[]);

            // a rectangle of six corners for every particle
            pass.draw(0..6, 0..count);
        }

        self.keep_encoder(encoder);
    }
}

impl Particles {
    fn load(device: &Device, path: &Path, count: u32) -> Self {
        let source = fs::read_to_string(path).expect("failed to read particle shader");

        let moving = module(
            device,
            ShaderSource::Glsl {
                shader: Cow::Owned(format!("{STEPPER_INPUTS}{source}")),
                stage: ShaderStage::Compute,
                defines: Default::default(),
            },
        );

        let painting = module(device, ShaderSource::Wgsl(Cow::Borrowed(PAINTER)));

        let uniform = BufferBindingType::Uniform;

        let stepper_inputs = inputs(
            device,
            &[
                entry(0, ShaderStages::COMPUTE, uniform),
                entry(1, ShaderStages::COMPUTE, uniform),
                entry(2, ShaderStages::COMPUTE, uniform),
                entry(3, ShaderStages::COMPUTE, uniform),
                entry(
                    4,
                    ShaderStages::COMPUTE,
                    BufferBindingType::Storage { read_only: false },
                ),
            ],
        );

        let painter_inputs = inputs(
            device,
            &[
                entry(2, ShaderStages::VERTEX, uniform),
                entry(
                    4,
                    ShaderStages::VERTEX,
                    BufferBindingType::Storage { read_only: true },
                ),
            ],
        );

        let stepper = device.create_compute_pipeline(&ComputePipelineDescriptor {
            label: None,
            layout: Some(&layout(device, &stepper_inputs)),
            module: &moving,
            entry_point: Some("main"),
            compilation_options: Default::default(),
            cache: None,
        });

        let painter = painter(device, &layout(device, &painter_inputs), &painting);

        // new buffers start out all zero
        let state = device.create_buffer(&BufferDescriptor {
            label: None,
            size: u64::from(count) * PARTICLE_BYTES,
            usage: BufferUsages::STORAGE | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        Self {
            count,
            state,
            stepper,
            stepper_inputs,
            painter,
            painter_inputs,
            moved: None,
        }
    }
}

fn module(device: &Device, source: ShaderSource) -> ShaderModule {
    device.create_shader_module(ShaderModuleDescriptor {
        label: Some("particles"),
        source,
    })
}

fn inputs(device: &Device, entries: &[BindGroupLayoutEntry]) -> BindGroupLayout {
    device.create_bind_group_layout(&BindGroupLayoutDescriptor {
        label: None,
        entries,
    })
}

fn layout(device: &Device, inputs: &BindGroupLayout) -> PipelineLayout {
    device.create_pipeline_layout(&PipelineLayoutDescriptor {
        label: None,
        bind_group_layouts: &[Some(inputs)],
        immediate_size: 0,
    })
}

fn painter(device: &Device, layout: &PipelineLayout, module: &ShaderModule) -> RenderPipeline {
    // blending over the canvas turns the plain color into a premultiplied one
    let target = ColorTargetState {
        format: TextureFormat::Rgba8Unorm,
        blend: Some(BlendState::ALPHA_BLENDING),
        write_mask: ColorWrites::ALL,
    };

    device.create_render_pipeline(&RenderPipelineDescriptor {
        label: None,
        layout: Some(layout),
        vertex: VertexState {
            module,
            entry_point: Some("vertex"),
            compilation_options: Default::default(),
            buffers: &[],
        },
        primitive: Default::default(),
        depth_stencil: None,
        multisample: Default::default(),
        fragment: Some(FragmentState {
            module,
            entry_point: Some("fragment"),
            compilation_options: Default::default(),
            targets: &[Some(target)],
        }),
        multiview_mask: None,
        cache: None,
    })
}

fn entry(binding: u32, visibility: ShaderStages, ty: BufferBindingType) -> BindGroupLayoutEntry {
    BindGroupLayoutEntry {
        binding,
        visibility,
        ty: BindingType::Buffer {
            ty,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

fn bound(binding: u32, buffer: &Buffer) -> BindGroupEntry<'_> {
    BindGroupEntry {
        binding,
        resource: buffer.as_entire_binding(),
    }
}

impl Gpu {
    fn particle_row(&self, values: [f32; 4]) -> Buffer {
        self.particle_rows([values])
    }

    fn particle_rows<const ROWS: usize>(&self, rows: [[f32; 4]; ROWS]) -> Buffer {
        let mut bytes = Vec::new();

        for row in rows {
            for value in row {
                bytes.extend(value.to_ne_bytes());
            }
        }

        self.device.create_buffer_init(&BufferInitDescriptor {
            label: None,
            contents: &bytes,
            usage: BufferUsages::UNIFORM,
        })
    }
}
