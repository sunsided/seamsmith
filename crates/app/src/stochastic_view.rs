//! GPU preview of the texture as a shader would sample it: plain repeat or stochastic tiling.
//!
//! Drawn with [`Painter::custom`] into the window under the (transparent) central egui panel,
//! with the same WGSL the export bundle ships.

use game_toolkit::prelude::{Graphics, Layer, Painter, wgpu};
use seamsmith_core::Image;
use seamsmith_core::image::{quantize8, to_u32};
use seamsmith_core::stochastic::Prepared;

/// The shader, also written into the export bundle.
pub const WGSL: &str = include_str!("shaders/stochastic.wgsl");

/// Uniform block matching `Params` in the shader; 48 bytes.
struct Uniforms {
    /// Target rectangle in framebuffer pixels: x, y, width, height.
    rect: [f32; 4],
    /// Texture repetitions across the rectangle's height.
    scale: f32,
    /// 0 = plain repeat, 1 = stochastic.
    mode: u32,
    /// Encode sRGB in the shader (non-sRGB target).
    encode_srgb: u32,
    /// Blend weight exponent.
    contrast: f32,
    /// UV pan in texture repetitions.
    pan: [f32; 2],
}

impl Uniforms {
    /// The block as the shader's bytes, little-endian, padded to 48.
    fn bytes(&self) -> Vec<u8> {
        let words: [u32; 12] = [
            self.rect[0].to_bits(),
            self.rect[1].to_bits(),
            self.rect[2].to_bits(),
            self.rect[3].to_bits(),
            self.scale.to_bits(),
            self.mode,
            self.encode_srgb,
            self.contrast.to_bits(),
            self.pan[0].to_bits(),
            self.pan[1].to_bits(),
            0,
            0,
        ];
        words.iter().flat_map(|w| w.to_le_bytes()).collect()
    }
}

/// What one frame of the preview shows.
#[derive(Clone, Copy, Debug)]
pub struct Draw {
    /// Target rectangle in framebuffer pixels: x, y, width, height.
    pub rect: [f32; 4],
    /// Texture repetitions across the rectangle's height.
    pub scale: f32,
    /// Stochastic tiling instead of plain repetition.
    pub stochastic: bool,
    /// Blend weight exponent; higher keeps more of each sample's detail.
    pub contrast: f32,
    /// UV pan in texture repetitions.
    pub pan: [f32; 2],
}

/// Pipeline, samplers and the current textures of the preview.
pub struct StochasticView {
    /// The render pipeline for the window target.
    pipeline: wgpu::RenderPipeline,
    /// Layout of the one bind group.
    layout: wgpu::BindGroupLayout,
    /// The [`Uniforms`] buffer.
    uniforms: wgpu::Buffer,
    /// Trilinear, repeating.
    repeat: wgpu::Sampler,
    /// Linear, clamped; for the LUT.
    clamp: wgpu::Sampler,
    /// Textures of the current image; `None` until the first upload.
    bind_group: Option<wgpu::BindGroup>,
    /// The window target is not sRGB, so the shader encodes.
    encode_srgb: bool,
}

impl StochasticView {
    /// Build the pipeline for the window's surface.
    pub fn new(gfx: &Graphics) -> Self {
        let device = gfx.device();
        let layout = bind_group_layout(device);
        let format = gfx.surface_format();
        let pipeline = pipeline(device, &layout, format, gfx);
        let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("stochastic.uniforms"),
            size: 48,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        Self {
            pipeline,
            layout,
            uniforms,
            repeat: sampler(device, wgpu::AddressMode::Repeat),
            clamp: sampler(device, wgpu::AddressMode::ClampToEdge),
            bind_group: None,
            encode_srgb: !format.is_srgb(),
        }
    }

    /// Upload the plain image and its stochastic textures, with mip chains.
    pub fn upload(&mut self, gfx: &Graphics, plain: &Image, prepared: &Prepared) {
        let (device, queue) = (gfx.device(), gfx.queue());
        let plain = texture(
            device,
            queue,
            &mip_chain(plain),
            wgpu::TextureFormat::Rgba8UnormSrgb,
            Encoding::Srgb,
        );
        let gaussian = texture(
            device,
            queue,
            &mip_chain(&prepared.gaussian),
            wgpu::TextureFormat::Rgba8Unorm,
            Encoding::Data,
        );
        let lut = texture(
            device,
            queue,
            std::slice::from_ref(&prepared.lut),
            wgpu::TextureFormat::Rgba8UnormSrgb,
            Encoding::Srgb,
        );
        let views = [&gaussian, &lut, &plain]
            .map(|t| t.create_view(&wgpu::TextureViewDescriptor::default()));

        self.bind_group = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("stochastic.bind_group"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: self.uniforms.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&views[0]),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&views[1]),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(&views[2]),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::Sampler(&self.repeat),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: wgpu::BindingResource::Sampler(&self.clamp),
                },
            ],
        }));
    }

    /// Forget the uploaded textures, e.g. when the image went away.
    pub fn clear(&mut self) {
        self.bind_group = None;
    }

    /// Whether textures are uploaded.
    pub fn is_ready(&self) -> bool {
        self.bind_group.is_some()
    }

    /// Queue the preview into `painter` at the bottom layer.
    pub fn draw(&self, painter: &mut Painter<'_>, queue: &wgpu::Queue, draw: Draw) {
        let Some(bind_group) = self.bind_group.clone() else {
            return;
        };

        let uniforms = Uniforms {
            rect: draw.rect,
            scale: draw.scale,
            mode: u32::from(draw.stochastic),
            encode_srgb: u32::from(self.encode_srgb),
            contrast: draw.contrast,
            pan: draw.pan,
        };
        queue.write_buffer(&self.uniforms, 0, &uniforms.bytes());

        let pipeline = self.pipeline.clone();
        painter.custom(Layer::BOTTOM, move |pass| {
            let Some((x, y, w, h)) = scissor(draw.rect, pass.size()) else {
                return;
            };

            let mut rp = pass.begin_render_pass("stochastic.preview");
            rp.set_scissor_rect(x, y, w, h);
            rp.set_pipeline(&pipeline);
            rp.set_bind_group(0, &bind_group, &[]);
            rp.draw(0..3, 0..1);
        });
    }
}

/// `rect` as a scissor rectangle clipped to a `size` target; `None` if nothing is left.
fn scissor(rect: [f32; 4], size: [u32; 2]) -> Option<(u32, u32, u32, u32)> {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss,
        reason = "framebuffer sizes are far below f32's exact-integer range; clamped to the target"
    )]
    let clip = |v: f32, max: u32| v.round().clamp(0.0, max as f32) as u32;
    let (x0, y0) = (clip(rect[0], size[0]), clip(rect[1], size[1]));
    let (x1, y1) = (
        clip(rect[0] + rect[2], size[0]),
        clip(rect[1] + rect[3], size[1]),
    );
    (x1 > x0 && y1 > y0).then_some((x0, y0, x1 - x0, y1 - y0))
}

/// How image values become texel bytes.
#[derive(Clone, Copy)]
enum Encoding {
    /// Linear colour encoded to sRGB, for `*Srgb` formats.
    Srgb,
    /// Values stored as they are, for data textures.
    Data,
}

/// `img` and its successive halvings down to 1×1.
fn mip_chain(img: &Image) -> Vec<Image> {
    let mut levels = vec![img.clone()];
    while let Some(last) = levels.last()
        && (last.width() > 1 || last.height() > 1)
    {
        levels.push(last.half());
    }

    levels
}

/// A sampled 2D texture holding `levels` as its mip chain.
fn texture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    levels: &[Image],
    format: wgpu::TextureFormat,
    encoding: Encoding,
) -> wgpu::Texture {
    let extent = |img: &Image| wgpu::Extent3d {
        width: to_u32(img.width()),
        height: to_u32(img.height()),
        depth_or_array_layers: 1,
    };
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("stochastic.texture"),
        size: extent(&levels[0]),
        mip_level_count: to_u32(levels.len()),
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });

    for (level, img) in levels.iter().enumerate() {
        let bytes = match encoding {
            Encoding::Srgb => img.to_rgba8_srgb(),
            Encoding::Data => img
                .pixels()
                .iter()
                .flatten()
                .copied()
                .map(quantize8)
                .collect(),
        };
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: to_u32(level),
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &bytes,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4 * to_u32(img.width())),
                rows_per_image: Some(to_u32(img.height())),
            },
            extent(img),
        );
    }

    texture
}

/// A linear sampler with `mode` addressing on both axes.
fn sampler(device: &wgpu::Device, mode: wgpu::AddressMode) -> wgpu::Sampler {
    device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("stochastic.sampler"),
        address_mode_u: mode,
        address_mode_v: mode,
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        mipmap_filter: wgpu::MipmapFilterMode::Linear,
        anisotropy_clamp: 8,
        ..Default::default()
    })
}

/// Layout: uniforms, three textures, two samplers, all for the fragment stage.
fn bind_group_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    let texture = |binding| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    };
    let sampler = |binding| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
        count: None,
    };

    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("stochastic.layout"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            texture(1),
            texture(2),
            texture(3),
            sampler(4),
            sampler(5),
        ],
    })
}

/// The preview pipeline for `format`, matching the painter's MSAA and depth state.
fn pipeline(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    format: wgpu::TextureFormat,
    gfx: &Graphics,
) -> wgpu::RenderPipeline {
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("stochastic.wgsl"),
        source: wgpu::ShaderSource::Wgsl(WGSL.into()),
    });
    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("stochastic.pipeline_layout"),
        bind_group_layouts: &[Some(layout)],
        ..Default::default()
    });

    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("stochastic.pipeline"),
        layout: Some(&pipeline_layout),
        vertex: wgpu::VertexState {
            module: &module,
            entry_point: Some("vs_main"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            buffers: &[],
        },
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: gfx.depth_stencil(),
        multisample: gfx.multisample(),
        fragment: Some(wgpu::FragmentState {
            module: &module,
            entry_point: Some("fs_main"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: None,
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        multiview_mask: None,
        cache: None,
    })
}
