//! 化字用到显卡的那一摊:管线、中间纹理,以及把一帧依次画完。画什么由
//! [`super::look::Uniforms`] 与各句备好的落点说了算,这里只管照画。

use bevy::math::{UVec2, Vec2};
use slint::wgpu_29::wgpu;
use slint::wgpu_29::wgpu::util::DeviceExt;

use super::casting::GRID;
use super::lines::Act;
use super::look::Uniforms;
use crate::canvas::{
    Canvas, Draw, FORMAT, Gpu, Pass, Program, Style,
    nearest,
};

/// 没有封面时粒子的颜色:中性的灰。`diorama.wgsl` 的 `BARE` 是同一个颜色。
const BARE_PIXEL: [u8; 4] = [104, 106, 112, 255];

/// 光晕那两张纹理的边长是画布的几分之一。
const GLOW_SHRINK: u32 = 4;

/// 一颗粒子的落点是四个浮点数。
const GOAL_BYTES: u64 = size_of::<[f32; 4]>() as u64;

/// 跟着画布尺寸走的中间纹理。
struct Field {
    size: (u32, u32),
    grains: wgpu::TextureView,
    depth: wgpu::TextureView,
    across: wgpu::TextureView,
    glow: wgpu::TextureView,
}

impl Field {
    fn new(gpu: &Gpu, size: (u32, u32)) -> Self {
        let small = small(size);
        Self {
            size,
            grains: gpu.sheet("words grains", size, FORMAT),
            depth: gpu.depth(size),
            across: gpu.sheet(
                "words across",
                small,
                FORMAT,
            ),
            glow: gpu.sheet("words glow", small, FORMAT),
        }
    }
}

fn small((width, height): (u32, u32)) -> (u32, u32) {
    let shrink = |side: u32| (side / GLOW_SHRINK).max(1);
    (shrink(width), shrink(height))
}

pub(crate) struct Brush {
    gpu: Gpu,
    program: Program,
    backdrop: wgpu::RenderPipeline,
    grain: wgpu::RenderPipeline,
    blur: wgpu::RenderPipeline,
    join: wgpu::RenderPipeline,
    lettering: wgpu::RenderPipeline,
    uniforms: wgpu::Buffer,
    /// 光晕横、竖两趟各自的 uniform。
    glow: [wgpu::Buffer; 2],
    /// 谁都没有落点:粒子全在封面上。
    nowhere: wgpu::Buffer,
    /// 没有字的浓度图。
    blank: wgpu::TextureView,
    /// 没有封面时的那张。
    bare: wgpu::TextureView,
    field: Option<Field>,
}

impl Brush {
    pub(crate) fn new(gpu: Gpu) -> Self {
        let program = Program::new(
            &gpu,
            include_str!("../words.wgsl"),
        );
        let sheet = |fragment| {
            program
                .pipeline(&Style::sheet(fragment, FORMAT))
        };
        let pixel = |label, format, bytes: &[u8]| {
            gpu.upload(label, (1, 1), format, bytes)
        };
        Self {
            backdrop: program.pipeline(&Style {
                depth: Some(underneath()),
                ..Style::sheet("backdrop", FORMAT)
            }),
            grain: grain_pipeline(&program),
            blur: sheet("blur"),
            join: sheet("join"),
            lettering: program.pipeline(&Style {
                blend: Some(OVER),
                ..Style::sheet("lettering", FORMAT)
            }),
            uniforms: program.uniforms::<Uniforms>(),
            glow: [0, 1]
                .map(|_| program.uniforms::<Uniforms>()),
            nowhere: Self::goals(
                &gpu,
                &vec![[0.0; 4]; (GRID * GRID) as usize],
            ),
            blank: pixel(
                "words blank",
                wgpu::TextureFormat::Rg8Unorm,
                &[0; 2],
            ),
            bare: pixel(
                "words bare",
                wgpu::TextureFormat::Rgba8Unorm,
                &BARE_PIXEL,
            ),
            field: None,
            program,
            gpu,
        }
    }

    pub(crate) fn gpu(&self) -> &Gpu {
        &self.gpu
    }

    /// 落点传上去,一颗粒子一份实例数据。
    pub(crate) fn goals(
        gpu: &Gpu,
        goals: &[[f32; 4]],
    ) -> wgpu::Buffer {
        let bytes: Vec<u8> = goals
            .as_flattened()
            .iter()
            .flat_map(|value| value.to_ne_bytes())
            .collect();
        gpu.device.create_buffer_init(
            &wgpu::util::BufferInitDescriptor {
                label: Some("words goals"),
                contents: &bytes,
                usage: wgpu::BufferUsages::VERTEX,
            },
        )
    }

    /// 封面按原有的编码存,着色器里也这么算;带整条 mip 链,起伏与平均明暗从高几级取。
    pub(crate) fn cover(
        &self,
        size: (u32, u32),
        rgba: &[u8],
    ) -> wgpu::TextureView {
        self.gpu.upload_mipped(
            "words cover",
            size,
            wgpu::TextureFormat::Rgba8Unorm,
            rgba,
        )
    }

    /// 中间纹理换成画布的尺寸;已经是了就不动。
    pub(crate) fn fit(&mut self, size: (u32, u32)) {
        let fits = self
            .field
            .as_ref()
            .is_some_and(|field| field.size == size);
        if fits {
            return;
        }
        self.field = Some(Field::new(&self.gpu, size));
        let small = UVec2::from(small(size)).as_vec2();
        self.write_glow(small);
    }

    fn write_glow(&self, field: Vec2) {
        for (buffer, value) in
            self.glow.iter().zip(Uniforms::glow(field))
        {
            self.program.write(buffer, &value);
        }
    }

    /// 画一帧。`covers` 是换封面的两头,`None` 是没有封面。
    pub(crate) fn paint(
        &self,
        canvas: &Canvas,
        covers: [Option<&wgpu::TextureView>; 2],
        act: &Act<'_>,
        look: &Uniforms,
    ) {
        let Some(field) = &self.field else { return };
        self.program.write(&self.uniforms, look);

        let bind =
            |uniforms, [a, b]: [&wgpu::TextureView; 2]| {
                self.program.bind(uniforms, a, b)
            };
        let covers =
            covers.map(|cover| cover.unwrap_or(&self.bare));
        let masks = act.lines.map(|line| {
            line.map_or(&self.blank, |line| &line.mask)
        });
        let goals = act.lines.map(|line| {
            line.map_or(&self.nowhere, |line| &line.goals)
        });
        let grains = &field.grains;
        let [across, down] = &self.glow;
        let grain_bind = bind(&self.uniforms, covers);
        let across_bind = bind(across, [grains; 2]);
        let down_bind = bind(down, [&field.across; 2]);
        let join_bind =
            bind(&self.uniforms, [grains, &field.glow]);
        let lettering_bind = bind(&self.uniforms, masks);

        self.program.run(&[
            Pass {
                target: grains,
                depth: Some(&field.depth),
                draws: vec![
                    Draw::sheet(
                        &self.backdrop,
                        &grain_bind,
                    ),
                    Draw {
                        pipeline: &self.grain,
                        bind: &grain_bind,
                        buffers: &goals,
                        vertices: 4,
                        instances: GRID * GRID,
                    },
                ],
            },
            Pass::sheet(
                &self.blur,
                &across_bind,
                &field.across,
            ),
            Pass::sheet(
                &self.blur,
                &down_bind,
                &field.glow,
            ),
            Pass {
                target: &canvas.view,
                depth: None,
                draws: vec![
                    Draw::sheet(&self.join, &join_bind),
                    Draw::sheet(
                        &self.lettering,
                        &lettering_bind,
                    ),
                ],
            },
        ]);
    }
}

const OVER: wgpu::BlendState =
    wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING;

/// 垫在粒子底下:与粒子同一趟,所以也得声明深度,但不看也不写。
fn underneath() -> wgpu::DepthStencilState {
    wgpu::DepthStencilState {
        depth_compare: Some(wgpu::CompareFunction::Always),
        ..nearest(false)
    }
}

/// 粒子:每颗四个顶点,上一句、这一句的落点各占一份实例数据。写深度,近的盖住远的。
fn grain_pipeline(
    program: &Program,
) -> wgpu::RenderPipeline {
    let slots = [0, 1].map(|shader_location| {
        [wgpu::VertexAttribute {
            format: wgpu::VertexFormat::Float32x4,
            offset: 0,
            shader_location,
        }]
    });
    let buffers = slots.each_ref().map(|attributes| {
        wgpu::VertexBufferLayout {
            array_stride: GOAL_BYTES,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes,
        }
    });
    program.pipeline(&Style {
        vertex: "grain_vertex",
        fragment: "grain_fragment",
        format: FORMAT,
        blend: Some(OVER),
        topology: wgpu::PrimitiveTopology::TriangleStrip,
        buffers: &buffers,
        depth: Some(nearest(true)),
    })
}
