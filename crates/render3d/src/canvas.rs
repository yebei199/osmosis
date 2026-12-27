//! 不进 bevy 场景的画面:在共享的 wgpu device 上用自己的着色器画到一张纹理上,交给 Slint
//! 当图用。海报的底([`crate::Press`])、播放页的流动背景([`crate::Flow`])与播放页几个
//! 不进 bevy 的效果走这条路。

use bevy::render::render_resource::ShaderType;
use bevy::render::render_resource::encase::UniformBuffer;
use bevy::render::render_resource::encase::internal::WriteInto;
use slint::wgpu_29::wgpu;
use slint::wgpu_29::wgpu::util::DeviceExt;

use crate::mips::with_mips;

/// Slint 收的格式,与 bevy 离屏目标同一种(见 `scene::make_target`)。
pub(crate) const FORMAT: wgpu::TextureFormat =
    wgpu::TextureFormat::Rgba8Unorm;

/// 要分前后的那几趟用的深度格式。
const DEPTH: wgpu::TextureFormat =
    wgpu::TextureFormat::Depth24Plus;

/// 与 Slint、bevy 共用的那套 device 与 queue。
#[derive(Clone)]
pub struct Gpu {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
}

/// 画完一帧。`settling`:没在放歌也还要接着画,换封面、减速、指针松开还没走完。
pub struct Painted {
    pub image: slint::Image,
    pub settling: bool,
}

impl Gpu {
    /// 纹理的边长最多到多少。
    pub(crate) fn limit(&self) -> u32 {
        self.device.limits().max_texture_dimension_2d
    }

    /// 造一张二维纹理,只取默认视图。
    pub(crate) fn texture(
        &self,
        label: &str,
        size: (u32, u32),
        format: wgpu::TextureFormat,
        usage: wgpu::TextureUsages,
    ) -> wgpu::Texture {
        self.device.create_texture(&flat(
            label, size, format, usage,
        ))
    }

    /// 一张画得上去、也读得到的中间纹理。
    pub(crate) fn sheet(
        &self,
        label: &str,
        size: (u32, u32),
        format: wgpu::TextureFormat,
    ) -> wgpu::TextureView {
        view_of(&self.texture(
            label,
            size,
            format,
            wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING,
        ))
    }

    /// 一趟里分前后用的深度,与画布一样大。
    pub(crate) fn depth(
        &self,
        size: (u32, u32),
    ) -> wgpu::TextureView {
        self.sheet("depth", size, DEPTH)
    }

    /// 传一张图上去,交回它的视图。`bytes` 逐行紧排,每像素字节数由格式定。
    pub(crate) fn upload(
        &self,
        label: &str,
        size: (u32, u32),
        format: wgpu::TextureFormat,
        bytes: &[u8],
    ) -> wgpu::TextureView {
        self.upload_levels(label, size, format, bytes, 1)
    }

    /// 同 [`Self::upload`],连整条 mip 链。只收每个通道一个字节的格式。
    pub(crate) fn upload_mipped(
        &self,
        label: &str,
        size: (u32, u32),
        format: wgpu::TextureFormat,
        bytes: &[u8],
    ) -> wgpu::TextureView {
        let pixel =
            format.block_copy_size(None).unwrap_or(4);
        let (bytes, levels) =
            with_mips(size, pixel as usize, bytes);
        self.upload_levels(
            label, size, format, &bytes, levels,
        )
    }

    fn upload_levels(
        &self,
        label: &str,
        size: (u32, u32),
        format: wgpu::TextureFormat,
        bytes: &[u8],
        levels: u32,
    ) -> wgpu::TextureView {
        let texture = self.device.create_texture_with_data(
            &self.queue,
            &wgpu::TextureDescriptor {
                mip_level_count: levels,
                ..flat(
                    label,
                    size,
                    format,
                    wgpu::TextureUsages::TEXTURE_BINDING,
                )
            },
            wgpu::util::TextureDataOrder::default(),
            bytes,
        );
        view_of(&texture)
    }
}

/// 一张不带 mip 的二维纹理。
fn flat(
    label: &str,
    (width, height): (u32, u32),
    format: wgpu::TextureFormat,
    usage: wgpu::TextureUsages,
) -> wgpu::TextureDescriptor<'_> {
    wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage,
        view_formats: &[],
    }
}

pub(crate) fn view_of(
    texture: &wgpu::Texture,
) -> wgpu::TextureView {
    texture.create_view(
        &wgpu::TextureViewDescriptor::default(),
    )
}

/// 一张画给 Slint 的画布。尺寸不变就一直是同一张纹理,Slint 重绘时取到的是最新内容。
#[derive(Clone)]
pub(crate) struct Canvas {
    pub view: wgpu::TextureView,
    pub image: slint::Image,
    pub size: (u32, u32),
}

impl Canvas {
    /// 画布换成这个尺寸,最大到显卡的上限;已经是了就不动。
    /// 交回的那份与 `slot` 里的是同一张纹理。没有大小、导入不了 Slint 时是 `None`。
    pub(crate) fn fit(
        slot: &mut Option<Self>,
        gpu: &Gpu,
        (width, height): (u32, u32),
    ) -> Option<Self> {
        let limit = gpu.limit();
        let size = (width.min(limit), height.min(limit));
        let fits = slot
            .as_ref()
            .is_some_and(|canvas| canvas.size == size);
        if !fits {
            *slot = Self::new(gpu, size);
        }
        slot.clone()
    }

    fn new(gpu: &Gpu, size: (u32, u32)) -> Option<Self> {
        if size.0 == 0 || size.1 == 0 {
            return None;
        }
        let texture = gpu.texture(
            "canvas",
            size,
            FORMAT,
            wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
        );
        let view = view_of(&texture);
        slint::Image::try_from(texture)
            .inspect_err(|err| {
                log::error!("画布导入 Slint 失败: {err:?}");
            })
            .ok()
            .map(|image| Self { view, image, size })
    }
}

/// 近的盖住远的。`write`:自己也挡得住后来的。
pub(crate) fn nearest(
    write: bool,
) -> wgpu::DepthStencilState {
    wgpu::DepthStencilState {
        format: DEPTH,
        depth_write_enabled: Some(write),
        depth_compare: Some(
            wgpu::CompareFunction::LessEqual,
        ),
        stencil: Default::default(),
        bias: Default::default(),
    }
}

/// 一条管线怎么画:形状从哪个顶点入口来,哪个片元入口上色。
pub(crate) struct Style<'a> {
    pub vertex: &'a str,
    pub fragment: &'a str,
    pub format: wgpu::TextureFormat,
    pub blend: Option<wgpu::BlendState>,
    pub topology: wgpu::PrimitiveTopology,
    pub buffers: &'a [wgpu::VertexBufferLayout<'a>],
    pub depth: Option<wgpu::DepthStencilState>,
}

impl<'a> Style<'a> {
    /// 盖满整张画布,不混合。
    pub(crate) fn sheet(
        fragment: &'a str,
        format: wgpu::TextureFormat,
    ) -> Self {
        Self {
            vertex: "vertex",
            fragment,
            format,
            blend: None,
            topology: Default::default(),
            buffers: &[],
            depth: None,
        }
    }
}

/// 画一次:哪条管线、哪份绑定、多少个顶点。
pub(crate) struct Draw<'a> {
    pub pipeline: &'a wgpu::RenderPipeline,
    pub bind: &'a wgpu::BindGroup,
    pub buffers: &'a [&'a wgpu::Buffer],
    pub vertices: u32,
    pub instances: u32,
}

impl<'a> Draw<'a> {
    /// 盖满整张画布。
    pub(crate) fn sheet(
        pipeline: &'a wgpu::RenderPipeline,
        bind: &'a wgpu::BindGroup,
    ) -> Self {
        Self {
            pipeline,
            bind,
            buffers: &[],
            vertices: 3,
            instances: 1,
        }
    }
}

/// 往一张纹理上画的一趟:先清成全透明,再依次画。
pub(crate) struct Pass<'a> {
    pub target: &'a wgpu::TextureView,
    pub depth: Option<&'a wgpu::TextureView>,
    pub draws: Vec<Draw<'a>>,
}

impl<'a> Pass<'a> {
    /// 只画一次、盖满整张画布的一趟。
    pub(crate) fn sheet(
        pipeline: &'a wgpu::RenderPipeline,
        bind: &'a wgpu::BindGroup,
        target: &'a wgpu::TextureView,
    ) -> Self {
        Self {
            target,
            depth: None,
            draws: vec![Draw::sheet(pipeline, bind)],
        }
    }

    fn record(&self, encoder: &mut wgpu::CommandEncoder) {
        let mut pass = encoder.begin_render_pass(
            &wgpu::RenderPassDescriptor {
                color_attachments: &[Some(
                    wgpu::RenderPassColorAttachment {
                        view: self.target,
                        resolve_target: None,
                        depth_slice: None,
                        // 整张盖满的那几趟清不清一样;清掉省得移动端先读旧内容。
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(
                                wgpu::Color::TRANSPARENT,
                            ),
                            store: wgpu::StoreOp::Store,
                        },
                    },
                )],
                depth_stencil_attachment: self
                    .depth
                    .map(fresh_depth),
                ..Default::default()
            },
        );
        for draw in &self.draws {
            pass.set_pipeline(draw.pipeline);
            pass.set_bind_group(0, draw.bind, &[]);
            for (slot, buffer) in (0..).zip(draw.buffers) {
                pass.set_vertex_buffer(
                    slot,
                    buffer.slice(..),
                );
            }
            pass.draw(0..draw.vertices, 0..draw.instances);
        }
    }
}

/// 深度只在这一趟里用:从最远处开始,画完就不要了。
fn fresh_depth(
    view: &wgpu::TextureView,
) -> wgpu::RenderPassDepthStencilAttachment<'_> {
    wgpu::RenderPassDepthStencilAttachment {
        view,
        depth_ops: Some(wgpu::Operations {
            load: wgpu::LoadOp::Clear(1.0),
            store: wgpu::StoreOp::Discard,
        }),
        stencil_ops: None,
    }
}

/// 一份着色器与它那几趟共用的绑定:一块 uniform、两张贴图、一个采样器,要的话后面再接几张贴图,
/// 顶点与片元都读得到。
pub(crate) struct Program {
    gpu: Gpu,
    module: wgpu::ShaderModule,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
}

/// 着色器的全文:共用的部分在前。
pub(crate) fn source_of(body: &str) -> String {
    format!("{}\n{body}", include_str!("common.wgsl"))
}

impl Program {
    pub(crate) fn new(gpu: &Gpu, body: &str) -> Self {
        Self::with_more(gpu, body, 0)
    }

    /// 共用的两张之外还要 `more` 张贴图,着色器里从 4 号绑定起。
    pub(crate) fn with_more(
        gpu: &Gpu,
        body: &str,
        more: usize,
    ) -> Self {
        let device = &gpu.device;
        let module = device.create_shader_module(
            wgpu::ShaderModuleDescriptor {
                label: None,
                source: wgpu::ShaderSource::Wgsl(
                    source_of(body).into(),
                ),
            },
        );
        let picture = wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float {
                filterable: true,
            },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        };
        let entries = [
            wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            picture,
            picture,
            wgpu::BindingType::Sampler(
                wgpu::SamplerBindingType::Filtering,
            ),
        ];
        let entries: Vec<_> =
            (0..)
                .zip(entries.into_iter().chain(
                    std::iter::repeat_n(picture, more),
                ))
                .map(|(binding, ty)| {
                    wgpu::BindGroupLayoutEntry {
                    binding,
                    visibility:
                        wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty,
                    count: None,
                }
                })
                .collect();
        Self {
            gpu: gpu.clone(),
            module,
            layout: device.create_bind_group_layout(
                &wgpu::BindGroupLayoutDescriptor {
                    label: None,
                    entries: &entries,
                },
            ),
            sampler: device.create_sampler(
                &wgpu::SamplerDescriptor {
                    mag_filter: wgpu::FilterMode::Linear,
                    min_filter: wgpu::FilterMode::Linear,
                    mipmap_filter:
                        wgpu::MipmapFilterMode::Linear,
                    ..Default::default()
                },
            ),
        }
    }

    pub(crate) fn pipeline(
        &self,
        style: &Style<'_>,
    ) -> wgpu::RenderPipeline {
        let device = &self.gpu.device;
        let layout = device.create_pipeline_layout(
            &wgpu::PipelineLayoutDescriptor {
                label: Some(style.fragment),
                bind_group_layouts: &[Some(&self.layout)],
                immediate_size: 0,
            },
        );
        device.create_render_pipeline(
            &wgpu::RenderPipelineDescriptor {
                label: Some(style.fragment),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &self.module,
                    entry_point: Some(style.vertex),
                    buffers: style.buffers,
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &self.module,
                    entry_point: Some(style.fragment),
                    targets: &[Some(
                        wgpu::ColorTargetState {
                            blend: style.blend,
                            ..style.format.into()
                        },
                    )],
                    compilation_options: Default::default(),
                }),
                primitive: wgpu::PrimitiveState {
                    topology: style.topology,
                    ..Default::default()
                },
                depth_stencil: style.depth.clone(),
                multisample: Default::default(),
                multiview_mask: None,
                cache: None,
            },
        )
    }

    /// 装得下一份 `T` 的 uniform。
    pub(crate) fn uniforms<T>(&self) -> wgpu::Buffer
    where
        T: ShaderType,
    {
        self.gpu.device.create_buffer(
            &wgpu::BufferDescriptor {
                label: None,
                size: T::min_size().get(),
                usage: wgpu::BufferUsages::UNIFORM
                    | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            },
        )
    }

    /// 写 uniform。对齐由 encase 按 WGSL 的规则排。
    pub(crate) fn write<T>(
        &self,
        buffer: &wgpu::Buffer,
        value: &T,
    ) where
        T: ShaderType + WriteInto,
    {
        let mut bytes = UniformBuffer::new(Vec::new());
        match bytes.write(value) {
            Ok(()) => self.gpu.queue.write_buffer(
                buffer,
                0,
                bytes.as_ref(),
            ),
            Err(err) => {
                log::error!("uniform 排不进去: {err}");
            }
        }
    }

    pub(crate) fn bind(
        &self,
        uniforms: &wgpu::Buffer,
        first: &wgpu::TextureView,
        second: &wgpu::TextureView,
    ) -> wgpu::BindGroup {
        self.bind_more(uniforms, first, second, &[])
    }

    /// 同 [`Self::bind`],`more` 与 [`Self::with_more`] 说的一样多。
    pub(crate) fn bind_more(
        &self,
        uniforms: &wgpu::Buffer,
        first: &wgpu::TextureView,
        second: &wgpu::TextureView,
        more: &[&wgpu::TextureView],
    ) -> wgpu::BindGroup {
        let more = more.iter().map(|picture| {
            wgpu::BindingResource::TextureView(picture)
        });
        let resources = [
            uniforms.as_entire_binding(),
            wgpu::BindingResource::TextureView(first),
            wgpu::BindingResource::TextureView(second),
            wgpu::BindingResource::Sampler(&self.sampler),
        ];
        let entries: Vec<_> = (0..)
            .zip(resources.into_iter().chain(more))
            .map(|(binding, resource)| {
                wgpu::BindGroupEntry { binding, resource }
            })
            .collect();
        self.gpu.device.create_bind_group(
            &wgpu::BindGroupDescriptor {
                label: None,
                layout: &self.layout,
                entries: &entries,
            },
        )
    }

    /// 依次画几趟,一次提交。
    pub(crate) fn run(&self, passes: &[Pass<'_>]) {
        let mut encoder =
            self.gpu.device.create_command_encoder(
                &wgpu::CommandEncoderDescriptor::default(),
            );
        for pass in passes {
            pass.record(&mut encoder);
        }
        self.gpu.queue.submit([encoder.finish()]);
    }
}

#[cfg(test)]
pub(crate) mod checks {
    use slint::wgpu_29::wgpu::naga;

    /// 着色器过得了校验,而且它那块 uniform 与 Rust 这边排出来的一样大。
    /// 不用显卡:名字撞上保留字、字段漏一个,测试里就能看见。
    pub(crate) fn assert_matches<T>(body: &str)
    where
        T: super::ShaderType,
    {
        let source = super::source_of(body);
        let module =
            match naga::front::wgsl::parse_str(&source) {
                Ok(module) => module,
                Err(err) => {
                    panic!(
                        "{}",
                        err.emit_to_string(&source)
                    )
                }
            };
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::empty(),
        )
        .validate(&module)
        .expect("着色器过不了校验");
        assert_powers_are_safe(&module, &source);

        let uniform = module
            .global_variables
            .iter()
            .find(|(_, var)| {
                var.space == naga::AddressSpace::Uniform
            })
            .map(|(_, var)| {
                module.types[var.ty]
                    .inner
                    .size(module.to_ctx())
            })
            .expect("着色器该有一块 uniform");
        assert_eq!(u64::from(uniform), T::min_size().get());
    }

    /// `pow` 的底数是负的就得 NaN,光晕再把那一个像素糊成一大块黑。底数由相减得来时,
    /// 减数要当场夹住:先用 `if` 比过不算数,显卡约分时会差出一点点。
    fn assert_powers_are_safe(
        module: &naga::Module,
        source: &str,
    ) {
        let functions = module
            .functions
            .iter()
            .map(|(_, function)| function)
            .chain(
                module
                    .entry_points
                    .iter()
                    .map(|entry| &entry.function),
            );
        let line = |function: &naga::Function, at| {
            let span = function.expressions.get_span(at);
            let nth = span.location(source).line_number;
            source.lines().nth(nth as usize - 1)
        };
        let unsafe_lines: Vec<_> = functions
            .flat_map(|function| {
                function
                    .expressions
                    .iter()
                    .filter(|(_, e)| {
                        may_go_negative(function, e)
                    })
                    .map(move |(at, _)| line(function, at))
            })
            .collect();
        assert!(
            unsafe_lines.is_empty(),
            "pow 的底数可能是负的,减数要夹住: {unsafe_lines:#?}"
        );
    }

    /// 是不是一次 `pow`,底数是 `a - b`,又看不出 `b` 不超过 `a`。
    fn may_go_negative(
        function: &naga::Function,
        expression: &naga::Expression,
    ) -> bool {
        use naga::{
            BinaryOperator, Expression, MathFunction,
        };
        let Expression::Math {
            fun: MathFunction::Pow,
            arg: base,
            ..
        } = expression
        else {
            return false;
        };
        let Expression::Binary {
            op: BinaryOperator::Subtract,
            left,
            right,
        } = function.expressions[*base]
        else {
            return false;
        };
        let from = literal(function, left);
        let most = at_most(function, right);
        !from.zip(most).is_some_and(|(a, b)| b <= a)
    }

    fn literal(
        function: &naga::Function,
        at: naga::Handle<naga::Expression>,
    ) -> Option<f32> {
        match function.expressions[at] {
            naga::Expression::Literal(
                naga::Literal::F32(value),
            ) => Some(value),
            _ => None,
        }
    }

    /// 怎么舍入都不超过多少;看不出来是 `None`。
    fn at_most(
        function: &naga::Function,
        at: naga::Handle<naga::Expression>,
    ) -> Option<f32> {
        use naga::MathFunction::{Clamp, SmoothStep};
        match function.expressions[at] {
            naga::Expression::Math {
                fun: Clamp,
                arg2: Some(most),
                ..
            } => literal(function, most),
            naga::Expression::Math {
                fun: SmoothStep,
                ..
            } => Some(1.0),
            _ => literal(function, at),
        }
    }
}
