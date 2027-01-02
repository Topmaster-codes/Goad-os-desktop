//! The wgpu side: one Vulkan device shared by every output, one set of pipelines per design, and
//! a canvas (uniforms and the line layer) per output. Nothing here knows about Wayland, so the
//! same code renders to a swapchain image or, for `--snapshot`, to a PNG.

use std::borrow::Cow;
use std::collections::HashMap;

use wgpu::util::{BufferInitDescriptor, DeviceExt};

use crate::design::{Design, Instance, Overlay, Params};
use crate::palette::Palette;
use crate::text;

/// What the line pass draws into; its pixels hold the strongest value written, premultiplied.
const LAYER_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const GLOBALS_SIZE: u64 = (4 + 9 + 16) * 16;

pub struct Gpu {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub format: wgpu::TextureFormat,
    adapter: wgpu::Adapter,
    /// Samples per pixel this gpu can draw the screen's format with, lowest first.
    levels: Vec<u32>,
    samples: u32,
    globals_layout: wgpu::BindGroupLayout,
    layer_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    designs: HashMap<Key, Prepared>,
    // made the first time the sequence of intro.rs plays
    intro: Option<wgpu::RenderPipeline>,
}

/// A design, the quality its words are drawn at, and its samples per pixel.
type Key = (Design, u32, u32);

struct Prepared {
    back: wgpu::RenderPipeline,
    over: Option<Over>,
    lines: Option<Lines>,
    front: Option<wgpu::RenderPipeline>,
    mask: wgpu::TextureView,
    params: Params,
}

// what is drawn straight over the background: towers, motes or land
struct Over {
    pipeline: wgpu::RenderPipeline,
    mesh: Option<wgpu::Buffer>,
    vertices: u32,
    instances: u32,
}

struct Lines {
    pipeline: wgpu::RenderPipeline,
    instances: wgpu::Buffer,
    count: u32,
}

/// Everything one output needs to draw one design at one size.
pub struct Canvas {
    pub design: Design,
    pub size: (u32, u32),
    key: Key,
    uniform: wgpu::Buffer,
    globals: wgpu::BindGroup,
    layer: Option<(wgpu::TextureView, wgpu::BindGroup)>,
    // what the background is drawn into before it is resolved onto the screen, with MSAA on
    multisampled: Option<wgpu::TextureView>,
    // with this the design is drawn off screen, and the intro's shader puts it on the screen
    staged: Option<(wgpu::TextureView, wgpu::BindGroup)>,
}

impl Canvas {
    pub fn is_staged(&self) -> bool {
        self.staged.is_some()
    }
}

/// Pixels per SVG unit when the 1920x1080 design covers a target, like the still wallpapers.
pub fn cover_scale(size: (u32, u32)) -> f32 {
    (size.0 as f32 / 1920.0).max(size.1 as f32 / 1080.0)
}

// Only the towers have edges that need it: every other design draws its lines smooth by itself.
fn samples_for(design: Design, samples: u32) -> u32 {
    if design == Design::Towers { samples } else { 1 }
}

/// The most samples that are available and not more than asked for.
fn best_level(levels: &[u32], asked: u32) -> u32 {
    levels
        .iter()
        .copied()
        .filter(|level| *level <= asked.max(1))
        .max()
        .unwrap_or(1)
}

fn supported_levels(
    adapter: &wgpu::Adapter,
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
) -> Vec<u32> {
    let flags = adapter.get_texture_format_features(format).flags;
    // without this feature wgpu only allows what WebGPU guarantees: 1 and 4
    let any = device
        .features()
        .contains(wgpu::Features::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES);
    let resolves = flags.contains(wgpu::TextureFormatFeatureFlags::MULTISAMPLE_RESOLVE);
    [1u32, 2, 4, 8]
        .into_iter()
        .filter(|&level| {
            level == 1 || (resolves && flags.sample_count_supported(level) && (any || level == 4))
        })
        .collect()
}

fn quality(size: (u32, u32)) -> u32 {
    // text is drawn at a resolution that suits the output, in quarters
    ((cover_scale(size).clamp(1.0, 2.0) * 4.0).round() as u32).clamp(4, 8)
}

impl Gpu {
    /// `surface` is the first window's, so the adapter is one that can draw to it.
    pub fn new(instance: &wgpu::Instance, surface: Option<&wgpu::Surface>) -> Result<Self, String> {
        // On a laptop with two gpus the default picks the discrete one, which wakes up to draw a
        // wallpaper and presents through the integrated one. Take the low power gpu unless
        // WGPU_POWER_PREF (low, high, none) says otherwise.
        let adapter = pollster(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference:
                wgpu::PowerPreference::from_env().unwrap_or(wgpu::PowerPreference::LowPower),
            compatible_surface: surface,
            ..Default::default()
        }))
        .map_err(|e| format!("no gpu can draw here: {e}"))?;
        // the shaders write display ready values, so an srgb format would convert them twice
        let format = match surface {
            Some(surface) => surface
                .get_capabilities(&adapter)
                .formats
                .iter()
                .copied()
                .find(|f| {
                    matches!(
                        f,
                        wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Rgba8Unorm
                    )
                })
                .ok_or("the surface has no format without srgb conversion")?,
            None => wgpu::TextureFormat::Rgba8Unorm,
        };
        let info = adapter.get_info();
        eprintln!(
            "goad-wall: drawing with {} ({:?}, {:?})",
            info.name, info.backend, info.device_type
        );
        let (device, queue) = pollster(adapter.request_device(&wgpu::DeviceDescriptor {
            memory_hints: wgpu::MemoryHints::MemoryUsage,
            // 2x and 8x MSAA, where the gpu has them
            required_features: adapter.features()
                & wgpu::Features::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES,
            ..Default::default()
        }))
        .map_err(|e| format!("could not open the gpu: {e}"))?;
        device.on_uncaptured_error(std::sync::Arc::new(|e| {
            eprintln!("goad-wall: gpu error: {e}")
        }));

        let both = wgpu::ShaderStages::VERTEX_FRAGMENT;
        let globals_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("globals"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: both,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let layer_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("line layer"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: false },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            }],
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let levels = supported_levels(&adapter, &device, format);
        Ok(Self {
            device,
            queue,
            format,
            levels,
            samples: 1,
            adapter,
            globals_layout,
            layer_layout,
            sampler,
            designs: HashMap::new(),
            intro: None,
        })
    }

    /// Samples per pixel this gpu offers, lowest first; 1 is no MSAA.
    pub fn msaa_levels(&self) -> &[u32] {
        &self.levels
    }

    /// Asks for this many samples per pixel on the towers, or the nearest below that the gpu
    /// has. Canvases made before this keep what they had.
    pub fn set_msaa(&mut self, asked: u32) {
        self.samples = best_level(&self.levels, asked);
    }

    fn prepare(&mut self, key: Key) {
        if self.designs.contains_key(&key) {
            return;
        }
        let (design, quality, samples) = key;
        let scene = design.scene();
        let module = self
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some(design.name()),
                source: wgpu::ShaderSource::Wgsl(Cow::Owned(design.shader())),
            });

        let mask = text::render(&scene.texts, quality as f32 / 4.0);
        let texture = self.device.create_texture_with_data(
            &self.queue,
            &wgpu::TextureDescriptor {
                label: Some("words"),
                size: wgpu::Extent3d {
                    width: mask.width,
                    height: mask.height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rg8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            &mask.pixels,
        );

        let only_globals = self
            .device
            .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: None,
                bind_group_layouts: &[Some(&self.globals_layout)],
                immediate_size: 0,
            });
        let with_layer = self
            .device
            .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: None,
                bind_group_layouts: &[Some(&self.globals_layout), Some(&self.layer_layout)],
                immediate_size: 0,
            });

        let fullscreen = |layout: &wgpu::PipelineLayout,
                          fragment: &str,
                          blend: Option<wgpu::BlendState>,
                          samples: u32| {
            self.device
                .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some(fragment),
                    layout: Some(layout),
                    vertex: wgpu::VertexState {
                        module: &module,
                        entry_point: Some("vs_full"),
                        compilation_options: Default::default(),
                        buffers: &[],
                    },
                    primitive: Default::default(),
                    depth_stencil: None,
                    multisample: wgpu::MultisampleState {
                        count: samples,
                        ..Default::default()
                    },
                    fragment: Some(wgpu::FragmentState {
                        module: &module,
                        entry_point: Some(fragment),
                        compilation_options: Default::default(),
                        targets: &[Some(wgpu::ColorTargetState {
                            format: self.format,
                            blend,
                            write_mask: wgpu::ColorWrites::ALL,
                        })],
                    }),
                    multiview_mask: None,
                    cache: None,
                })
        };

        let back = fullscreen(&only_globals, "fs_back", None, samples);
        let over = design.overlay().map(|overlay| {
            let attributes = [wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x4,
                offset: 0,
                shader_location: 0,
            }];
            let corner = wgpu::VertexBufferLayout {
                array_stride: 16,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &attributes,
            };
            let (buffers, blend, mesh, vertices, instances) = match overlay {
                Overlay::Shapes {
                    vertices,
                    instances,
                    additive,
                } => {
                    let blend = if additive {
                        let add = wgpu::BlendComponent {
                            src_factor: wgpu::BlendFactor::SrcAlpha,
                            dst_factor: wgpu::BlendFactor::One,
                            operation: wgpu::BlendOperation::Add,
                        };
                        wgpu::BlendState {
                            color: add,
                            alpha: wgpu::BlendComponent::OVER,
                        }
                    } else {
                        wgpu::BlendState::ALPHA_BLENDING
                    };
                    (Vec::new(), Some(blend), None, vertices, instances)
                }
                Overlay::Mesh => {
                    let mesh = self.device.create_buffer_init(&BufferInitDescriptor {
                        label: Some("mesh"),
                        contents: &scene
                            .mesh
                            .iter()
                            .flatten()
                            .flat_map(|v| v.to_ne_bytes())
                            .collect::<Vec<u8>>(),
                        usage: wgpu::BufferUsages::VERTEX,
                    });
                    let count = scene.mesh.len() as u32;
                    let blend = Some(wgpu::BlendState::ALPHA_BLENDING);
                    (vec![Some(corner)], blend, Some(mesh), count, 1)
                }
            };
            let pipeline = self
                .device
                .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some("over"),
                    layout: Some(&only_globals),
                    vertex: wgpu::VertexState {
                        module: &module,
                        entry_point: Some("vs_over"),
                        compilation_options: Default::default(),
                        buffers: &buffers,
                    },
                    primitive: Default::default(),
                    depth_stencil: None,
                    multisample: wgpu::MultisampleState {
                        count: samples,
                        ..Default::default()
                    },
                    fragment: Some(wgpu::FragmentState {
                        module: &module,
                        entry_point: Some("fs_over"),
                        compilation_options: Default::default(),
                        targets: &[Some(wgpu::ColorTargetState {
                            format: self.format,
                            blend,
                            write_mask: wgpu::ColorWrites::ALL,
                        })],
                    }),
                    multiview_mask: None,
                    cache: None,
                });
            Over {
                pipeline,
                mesh,
                vertices,
                instances,
            }
        });
        let (lines, front) = if design.has_lines() {
            let premultiplied = wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                operation: wgpu::BlendOperation::Add,
            };
            let front = fullscreen(
                &with_layer,
                "fs_front",
                Some(wgpu::BlendState {
                    color: premultiplied,
                    alpha: premultiplied,
                }),
                1,
            );
            let keep_largest = wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::One,
                operation: wgpu::BlendOperation::Max,
            };
            let attributes = [0u64, 16, 32].map(|offset| wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x4,
                offset,
                shader_location: (offset / 16) as u32,
            });
            let pipeline = self
                .device
                .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some("lines"),
                    layout: Some(&only_globals),
                    vertex: wgpu::VertexState {
                        module: &module,
                        entry_point: Some("vs_lines"),
                        compilation_options: Default::default(),
                        buffers: &[Some(wgpu::VertexBufferLayout {
                            array_stride: Instance::STRIDE,
                            step_mode: wgpu::VertexStepMode::Instance,
                            attributes: &attributes,
                        })],
                    },
                    primitive: Default::default(),
                    depth_stencil: None,
                    multisample: Default::default(),
                    fragment: Some(wgpu::FragmentState {
                        module: &module,
                        entry_point: Some("fs_lines"),
                        compilation_options: Default::default(),
                        targets: &[Some(wgpu::ColorTargetState {
                            format: LAYER_FORMAT,
                            blend: Some(wgpu::BlendState {
                                color: keep_largest,
                                alpha: keep_largest,
                            }),
                            write_mask: wgpu::ColorWrites::ALL,
                        })],
                    }),
                    multiview_mask: None,
                    cache: None,
                });
            let mut bytes = Vec::with_capacity(scene.instances.len() * Instance::STRIDE as usize);
            for instance in &scene.instances {
                instance.write(&mut bytes);
            }
            let instances = self.device.create_buffer_init(&BufferInitDescriptor {
                label: Some("line segments"),
                contents: &bytes,
                usage: wgpu::BufferUsages::VERTEX,
            });
            (
                Some(Lines {
                    pipeline,
                    instances,
                    count: scene.instances.len() as u32,
                }),
                Some(front),
            )
        } else {
            (None, None)
        };

        self.designs.insert(
            key,
            Prepared {
                back,
                over,
                lines,
                front,
                mask: texture.create_view(&Default::default()),
                params: scene.params,
            },
        );
    }

    /// How a window's swapchain is set up; the size is filled in when the window has one.
    pub fn surface_config(
        &self,
        surface: &wgpu::Surface,
        size: (u32, u32),
    ) -> wgpu::SurfaceConfiguration {
        let capabilities = surface.get_capabilities(&self.adapter);
        // the compositor paces the frames, so presenting should not wait on top of that
        let present_mode = if capabilities
            .present_modes
            .contains(&wgpu::PresentMode::Mailbox)
        {
            wgpu::PresentMode::Mailbox
        } else {
            wgpu::PresentMode::Fifo
        };
        let alpha_mode = if capabilities
            .alpha_modes
            .contains(&wgpu::CompositeAlphaMode::Opaque)
        {
            wgpu::CompositeAlphaMode::Opaque
        } else {
            capabilities.alpha_modes[0]
        };
        wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format: self.format,
            color_space: wgpu::SurfaceColorSpace::Auto,
            width: size.0,
            height: size.1,
            present_mode,
            desired_maximum_frame_latency: 2,
            alpha_mode,
            view_formats: Vec::new(),
        }
    }

    /// Drops what a design held once no output shows it any more.
    pub fn forget_except(&mut self, keep: &[(Design, (u32, u32))]) {
        let keys: Vec<Key> = keep
            .iter()
            .map(|(d, s)| (*d, quality(*s), samples_for(*d, self.samples)))
            .collect();
        self.designs.retain(|key, _| keys.contains(key));
    }

    pub fn canvas(&mut self, design: Design, size: (u32, u32)) -> Canvas {
        let key = (design, quality(size), samples_for(design, self.samples));
        self.prepare(key);
        let prepared = &self.designs[&key];
        let uniform = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("globals"),
            size: GLOBALS_SIZE,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let globals = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("globals"),
            layout: &self.globals_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uniform.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&prepared.mask),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
            ],
        });
        let layer = prepared.lines.as_ref().map(|_| {
            let texture = self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("line layer"),
                size: wgpu::Extent3d {
                    width: size.0,
                    height: size.1,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: LAYER_FORMAT,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            });
            let view = texture.create_view(&Default::default());
            let group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("line layer"),
                layout: &self.layer_layout,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                }],
            });
            (view, group)
        });
        let multisampled = (key.2 > 1).then(|| {
            self.device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some("multisampled background"),
                    size: wgpu::Extent3d {
                        width: size.0,
                        height: size.1,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: key.2,
                    dimension: wgpu::TextureDimension::D2,
                    format: self.format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                    view_formats: &[],
                })
                .create_view(&Default::default())
        });
        Canvas {
            design,
            size,
            key,
            uniform,
            globals,
            layer,
            multisampled,
            staged: None,
        }
    }

    /// Readies a canvas for the intro: its frames then go through `shaders/intro.wgsl`.
    pub fn stage(&mut self, canvas: &mut Canvas) {
        if self.intro.is_none() {
            let module = self
                .device
                .create_shader_module(wgpu::ShaderModuleDescriptor {
                    label: Some("intro"),
                    source: wgpu::ShaderSource::Wgsl(Cow::Owned(Design::intro_shader())),
                });
            let layout = self
                .device
                .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: None,
                    bind_group_layouts: &[Some(&self.globals_layout), Some(&self.layer_layout)],
                    immediate_size: 0,
                });
            let pipeline = self
                .device
                .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some("intro"),
                    layout: Some(&layout),
                    vertex: wgpu::VertexState {
                        module: &module,
                        entry_point: Some("vs_full"),
                        compilation_options: Default::default(),
                        buffers: &[],
                    },
                    primitive: Default::default(),
                    depth_stencil: None,
                    multisample: Default::default(),
                    fragment: Some(wgpu::FragmentState {
                        module: &module,
                        entry_point: Some("fs_intro"),
                        compilation_options: Default::default(),
                        targets: &[Some(self.format.into())],
                    }),
                    multiview_mask: None,
                    cache: None,
                });
            self.intro = Some(pipeline);
        }
        let view = self
            .device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("under the intro"),
                size: wgpu::Extent3d {
                    width: canvas.size.0,
                    height: canvas.size.1,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: self.format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
            .create_view(&Default::default());
        let group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("under the intro"),
            layout: &self.layer_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&view),
            }],
        });
        canvas.staged = Some((view, group));
    }

    /// Draws one frame of the canvas's design. `time` is seconds, already taken modulo 600, and
    /// `live` is this frame's numbers for a design that lives on readings.
    pub fn draw(
        &self,
        canvas: &Canvas,
        target: &wgpu::TextureView,
        time: f32,
        palette: &Palette,
        live: Option<&Params>,
    ) {
        let prepared = &self.designs[&canvas.key];
        let mut bytes = Vec::with_capacity(GLOBALS_SIZE as usize);
        let push = |bytes: &mut Vec<u8>, values: [f32; 4]| {
            for v in values {
                bytes.extend_from_slice(&v.to_ne_bytes());
            }
        };
        push(
            &mut bytes,
            [
                canvas.size.0 as f32,
                canvas.size.1 as f32,
                time,
                cover_scale(canvas.size),
            ],
        );
        for row in palette.rows() {
            push(&mut bytes, [row[0], row[1], row[2], 1.0]);
        }
        for row in live.unwrap_or(&prepared.params) {
            push(&mut bytes, *row);
        }
        self.queue.write_buffer(&canvas.uniform, 0, &bytes);

        // the screen, unless the intro stands in between
        let screen = target;
        let target = canvas.staged.as_ref().map_or(screen, |(view, _)| view);
        let mut encoder = self.device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("background"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: canvas.multisampled.as_ref().unwrap_or(target),
                    depth_slice: None,
                    resolve_target: canvas.multisampled.as_ref().map(|_| target),
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        // the samples are not needed again once they are resolved
                        store: if canvas.multisampled.is_some() {
                            wgpu::StoreOp::Discard
                        } else {
                            wgpu::StoreOp::Store
                        },
                    },
                })],
                ..Default::default()
            });
            pass.set_pipeline(&prepared.back);
            pass.set_bind_group(0, &canvas.globals, &[]);
            pass.draw(0..3, 0..1);
            if let Some(over) = &prepared.over {
                pass.set_pipeline(&over.pipeline);
                if let Some(mesh) = &over.mesh {
                    pass.set_vertex_buffer(0, mesh.slice(..));
                }
                pass.draw(0..over.vertices, 0..over.instances);
            }
        }
        if let (Some(lines), Some(front), Some((layer, layer_group))) =
            (&prepared.lines, &prepared.front, &canvas.layer)
        {
            {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("lines"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: layer,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    ..Default::default()
                });
                pass.set_pipeline(&lines.pipeline);
                pass.set_bind_group(0, &canvas.globals, &[]);
                pass.set_vertex_buffer(0, lines.instances.slice(..));
                pass.draw(0..6, 0..lines.count);
            }
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("front"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            pass.set_pipeline(front);
            pass.set_bind_group(0, &canvas.globals, &[]);
            pass.set_bind_group(1, layer_group, &[]);
            pass.draw(0..3, 0..1);
        }
        if let (Some((_, group)), Some(pipeline)) = (&canvas.staged, &self.intro) {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("intro"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: screen,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, &canvas.globals, &[]);
            pass.set_bind_group(1, group, &[]);
            pass.draw(0..3, 0..1);
        }
        self.queue.submit([encoder.finish()]);
    }

    /// One frame as RGBA bytes, for `--snapshot` and the tests.
    pub fn snapshot(
        &mut self,
        design: Design,
        size: (u32, u32),
        time: f32,
        palette: &Palette,
        live: Option<&Params>,
        intro: bool,
    ) -> Vec<u8> {
        let mut canvas = self.canvas(design, size);
        if intro {
            self.stage(&mut canvas);
        }
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("snapshot"),
            size: wgpu::Extent3d {
                width: size.0,
                height: size.1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: self.format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = texture.create_view(&Default::default());
        self.draw(&canvas, &view, time, palette, live);

        let row = (size.0 * 4).div_ceil(256) * 256;
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("readback"),
            size: (row * size.1) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = self.device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(row),
                    rows_per_image: Some(size.1),
                },
            },
            wgpu::Extent3d {
                width: size.0,
                height: size.1,
                depth_or_array_layers: 1,
            },
        );
        self.queue.submit([encoder.finish()]);
        buffer.slice(..).map_async(wgpu::MapMode::Read, |result| {
            result.expect("failed to read the frame back");
        });
        self.device
            .poll(wgpu::PollType::wait_indefinitely())
            .expect("failed to wait for the gpu");
        let data = buffer
            .slice(..)
            .get_mapped_range()
            .expect("failed to map the frame");
        let mut out = Vec::with_capacity((size.0 * size.1 * 4) as usize);
        for y in 0..size.1 as usize {
            out.extend_from_slice(&data[y * row as usize..y * row as usize + size.0 as usize * 4]);
        }
        out
    }
}

// wgpu's native futures are ready when they are made, one poll finishes them
fn pollster<T>(future: impl std::future::Future<Output = T>) -> T {
    use std::pin::pin;
    use std::task::{Context, Poll, Waker};
    let mut context = Context::from_waker(Waker::noop());
    match pin!(future).poll(&mut context) {
        Poll::Ready(value) => value,
        Poll::Pending => panic!("the gpu did not answer"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn msaa_falls_back_to_what_the_gpu_has() {
        assert_eq!(best_level(&[1, 4], 8), 4);
        assert_eq!(best_level(&[1, 4], 2), 1);
        assert_eq!(best_level(&[1, 2, 4, 8], 8), 8);
        assert_eq!(best_level(&[1], 0), 1);
    }

    #[test]
    fn only_the_towers_are_multisampled() {
        assert_eq!(samples_for(Design::Towers, 4), 4);
        assert_eq!(samples_for(Design::Sonar, 4), 1);
    }
}
