//! What the compositor draws by: its shaders with what each reads, made once for the card.

use crate::{BENT, BENT_LAID, FORMAT, SHOWN};

/// The stages of a shader that read a binding.
const BOTH: wgpu::ShaderStages = wgpu::ShaderStages::VERTEX_FRAGMENT;
const FRAGMENT: wgpu::ShaderStages = wgpu::ShaderStages::FRAGMENT;

pub(crate) struct Pipelines {
    /// What draws a piece of a drawing sent flattened (`layer.wgsl`).
    pub layer: wgpu::RenderPipeline,
    pub layer_layout: wgpu::BindGroupLayout,
    /// What draws a drawing kept as it was painted, with a texture that holds nothing for
    /// the places a drawing has no art layer in.
    pub sheet: wgpu::RenderPipeline,
    pub sheet_layout: wgpu::BindGroupLayout,
    pub nothing: wgpu::TextureView,
    /// What bends a drawing kept as it was painted (`bend.wgsl`), and what makes what it
    /// lays straight colour (`settle.wgsl`).
    pub bend: wgpu::RenderPipeline,
    pub settle: wgpu::RenderPipeline,
    /// What makes a frame ready to be shown.
    pub show: wgpu::RenderPipeline,
    /// A blur along a row or a column.
    pub blur: wgpu::RenderPipeline,
    pub blur_layout: wgpu::BindGroupLayout,
    /// Reads a picture between its pixels.
    pub between: wgpu::Sampler,
    /// A Colour Correction of a picture.
    pub correct: wgpu::RenderPipeline,
    pub correct_layout: wgpu::BindGroupLayout,
    /// A plane made wider or narrower, along a row or a column; and a Directional or a
    /// Radial Blur: by the same layout.
    pub widen: wgpu::RenderPipeline,
    pub motion: wgpu::RenderPipeline,
    /// What puts the picture of an effect into the picture it is of.
    pub paste: wgpu::RenderPipeline,
    /// The same, laying what an effect made on by a Blend's mode where it is not *Normal*:
    /// in the order of [`iskra_model::BLEND_MODES`] after the first.
    pub blends: Vec<wgpu::RenderPipeline>,
    pub paste_layout: wgpu::BindGroupLayout,
    /// What lays a Particles node's marks and sprites (`particles.wgsl`).
    pub scatter: wgpu::RenderPipeline,
    pub scatter_layout: wgpu::BindGroupLayout,
}

impl Pipelines {
    pub fn new(device: &wgpu::Device) -> Self {
        let make = Maker(device);
        // Colour times alpha, laid over what is there; and the numbers written as they are.
        let over = || target(FORMAT, Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING));
        let plain = || target(FORMAT, None);

        // Both faces of a layer: a mirrored drawing is seen from behind.
        let layer_layout = make.layout("iskra layer", &[told(0, BOTH), read(1)]);
        let layer = make.pipeline("iskra layer", include_str!("layer.wgsl"), &layer_layout, over());
        // A drawing kept as it was painted: the same shader, reading its art layers and the
        // palette where the other reads flattened colours.
        let whole = |binding| texture(binding, wgpu::TextureSampleType::Uint);
        let sheet_layout = make.layout("iskra sheet", &[told(0, BOTH), whole(1), whole(2), whole(3), whole(4), whole(5), told(6, FRAGMENT)]);
        let sheet = make.pipeline("iskra sheet", &sheet_source(), &sheet_layout, over());
        let bend = make.bend(&sheet_layout);
        // What was bent settled, and a frame shown, are told and read as a layer is.
        let settle = make.pipeline("iskra settle", include_str!("settle.wgsl"), &layer_layout, target(BENT, None));
        let show = make.pipeline("iskra show", include_str!("show.wgsl"), &layer_layout, target(SHOWN, None));

        // A blur reads its picture between the pixels.
        let between =
            wgpu::BindGroupLayoutEntry { binding: 2, visibility: FRAGMENT, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None };
        let picture = texture(1, wgpu::TextureSampleType::Float { filterable: true });
        let blur_layout = make.layout("iskra blur", &[told(0, FRAGMENT), picture, between]);
        let blur = make.pipeline("iskra blur", include_str!("blur.wgsl"), &blur_layout, plain());
        // What is pasted reads three pictures: what was made; for a glow its shape spread, for a
        // style the picture in the style; and a style's matte.
        let paste_layout = make.layout("iskra paste", &[told(0, FRAGMENT), read(1), read(2), read(3)]);
        let paste = make.pipeline("iskra paste", include_str!("paste.wgsl"), &paste_layout, over());
        let blends =
            blend_modes().into_iter().map(|mode| make.pipeline("iskra blend", include_str!("paste.wgsl"), &paste_layout, target(FORMAT, Some(mode)))).collect();
        // A Colour Correction reads the picture and the curves' tables. A plane made wider or
        // narrower reads it, and for a rim the original; a Directional or a Radial Blur the
        // picture: by the same layout.
        let correct_layout = make.layout("iskra correct", &[told(0, FRAGMENT), read(1), read(2)]);
        let correct = make.pipeline("iskra correct", include_str!("correct.wgsl"), &correct_layout, plain());
        let widen = make.pipeline("iskra widen", include_str!("widen.wgsl"), &correct_layout, plain());
        let motion = make.pipeline("iskra motion", include_str!("motion.wgsl"), &correct_layout, plain());
        // A Particles node's particles: what it is told, the particles, and its sprites in one
        // picture.
        let particles =
            wgpu::BindGroupLayoutEntry { binding: 1, visibility: BOTH, ty: buffer(wgpu::BufferBindingType::Storage { read_only: true }), count: None };
        let scatter_layout = make.layout("iskra particles", &[told(0, BOTH), particles, read(2)]);
        let scatter = make.pipeline("iskra particles", include_str!("particles.wgsl"), &scatter_layout, over());
        Self {
            layer,
            layer_layout,
            sheet,
            sheet_layout,
            nothing: make.nothing(),
            bend,
            settle,
            show,
            blur,
            blur_layout,
            between: make.between(),
            correct,
            correct_layout,
            widen,
            motion,
            paste,
            blends,
            paste_layout,
            scatter,
            scatter_layout,
        }
    }
}

/// Makes what a shader needs on a card. Every shader has its vertices from `vs` and its colours
/// from `fs`.
struct Maker<'a>(&'a wgpu::Device);

impl Maker<'_> {
    fn layout(&self, label: &str, entries: &[wgpu::BindGroupLayoutEntry]) -> wgpu::BindGroupLayout {
        self.0.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some(label), entries })
    }

    /// A shader that makes its vertices itself, told and given what `layout` says, drawing into
    /// `target`.
    fn pipeline(&self, label: &str, source: &str, layout: &wgpu::BindGroupLayout, target: wgpu::ColorTargetState) -> wgpu::RenderPipeline {
        self.pipeline_of(label, source, layout, &[], target)
    }

    /// The same, of vertices it is given.
    fn pipeline_of(
        &self,
        label: &str,
        source: &str,
        layout: &wgpu::BindGroupLayout,
        buffers: &[Option<wgpu::VertexBufferLayout>],
        target: wgpu::ColorTargetState,
    ) -> wgpu::RenderPipeline {
        let shader = self.0.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some(label), source: wgpu::ShaderSource::Wgsl(source.into()) });
        let layout =
            self.0.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some(label), bind_group_layouts: &[Some(layout)], immediate_size: 0 });
        self.0.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(label),
            layout: Some(&layout),
            vertex: wgpu::VertexState { module: &shader, entry_point: Some("vs"), compilation_options: Default::default(), buffers },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState { module: &shader, entry_point: Some("fs"), compilation_options: Default::default(), targets: &[Some(target)] }),
            multiview_mask: None,
            cache: None,
        })
    }

    /// A drawing kept as it was painted, bent: its mesh drawn into a picture of its own, each
    /// triangle laid under those before it.
    fn bend(&self, sheet_layout: &wgpu::BindGroupLayout) -> wgpu::RenderPipeline {
        let source = format!("{}{}", include_str!("sheet.wgsl"), include_str!("bend.wgsl"));
        let corners = wgpu::VertexBufferLayout {
            array_stride: 4 * 4,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2],
        };
        // Under what is laid: what comes is let through as far as what is there is not.
        let under =
            wgpu::BlendComponent { src_factor: wgpu::BlendFactor::OneMinusDstAlpha, dst_factor: wgpu::BlendFactor::One, operation: wgpu::BlendOperation::Add };
        let laid = target(BENT_LAID, Some(wgpu::BlendState { color: under, alpha: under }));
        self.pipeline_of("iskra bend", &source, sheet_layout, &[Some(corners)], laid)
    }

    /// The texture that holds nothing.
    fn nothing(&self) -> wgpu::TextureView {
        let texture = self.0.create_texture(&wgpu::TextureDescriptor {
            label: Some("iskra nothing"),
            size: wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rg16Uint,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        texture.create_view(&wgpu::TextureViewDescriptor::default())
    }

    fn between(&self) -> wgpu::Sampler {
        self.0.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("iskra between"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        })
    }
}

/// The layer's shader with what it reads from replaced: the art layers and the palette in place
/// of flattened colours.
fn sheet_source() -> String {
    let source = include_str!("layer.wgsl");
    let (before, rest) = source.split_once("// <held>").expect("layer.wgsl marks what it reads from");
    let (_, after) = rest.split_once("// </held>").expect("layer.wgsl marks what it reads from");
    format!("{before}{}{after}", include_str!("sheet.wgsl"))
}

/// A Blend's modes, as `iskra_render::laid` has them: the alpha always one over the other.
fn blend_modes() -> [wgpu::BlendState; 4] {
    let alpha =
        wgpu::BlendComponent { src_factor: wgpu::BlendFactor::One, dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha, operation: wgpu::BlendOperation::Add };
    let mode = |src_factor, dst_factor, operation| wgpu::BlendState { color: wgpu::BlendComponent { src_factor, dst_factor, operation }, alpha };
    let (one, add) = (wgpu::BlendFactor::One, wgpu::BlendOperation::Add);
    [
        mode(one, one, add),
        mode(one, wgpu::BlendFactor::OneMinusSrc, add),
        mode(wgpu::BlendFactor::Dst, wgpu::BlendFactor::OneMinusSrcAlpha, add),
        mode(one, one, wgpu::BlendOperation::ReverseSubtract),
    ]
}

fn target(format: wgpu::TextureFormat, blend: Option<wgpu::BlendState>) -> wgpu::ColorTargetState {
    wgpu::ColorTargetState { format, blend, write_mask: wgpu::ColorWrites::ALL }
}

fn buffer(ty: wgpu::BufferBindingType) -> wgpu::BindingType {
    wgpu::BindingType::Buffer { ty, has_dynamic_offset: false, min_binding_size: None }
}

/// What a shader is told, as numbers.
fn told(binding: u32, visibility: wgpu::ShaderStages) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry { binding, visibility, ty: buffer(wgpu::BufferBindingType::Uniform), count: None }
}

fn texture(binding: u32, sample_type: wgpu::TextureSampleType) -> wgpu::BindGroupLayoutEntry {
    let ty = wgpu::BindingType::Texture { sample_type, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false };
    wgpu::BindGroupLayoutEntry { binding, visibility: FRAGMENT, ty, count: None }
}

/// A picture read pixel by pixel.
fn read(binding: u32) -> wgpu::BindGroupLayoutEntry {
    texture(binding, wgpu::TextureSampleType::Float { filterable: false })
}
