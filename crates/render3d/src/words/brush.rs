//! 化字用到显卡的那一摊:管线、中间纹理,以及把一帧依次画完。画什么由
//! [`super::look::Uniforms`] 与各句备好的落点说了算,这里只管照画。

use bevy::math::UVec2;
use slint::wgpu_29::wgpu;
use slint::wgpu_29::wgpu::util::DeviceExt;

use super::casting::{GRID, LOOSE};
use super::lines::Act;
use super::look::Uniforms;
use crate::canvas::{
    Canvas, Draw, FORMAT, Gpu, Pass, Program, Style,
    nearest,
};

/// 没有封面时粒子的颜色:中性的灰。`diorama.wgsl` 的 `BARE` 是同一个颜色。
const BARE_PIXEL: [u8; 4] = [104, 106, 112, 255];
/// 没有远近图时处处一样近:着色器按近处放大粒子,取中间偏近,图换上时大小不跳。
const BARE_NEAR: u8 = 178;

/// 场景与光晕的格式:粒子的光是叠加的,会大于 1。
const LIGHT: wgpu::TextureFormat =
    wgpu::TextureFormat::Rgba16Float;

/// 两级光晕纹理的边长是画布的几分之一。
const NEAR_SHRINK: u32 = 4;
const FAR_SHRINK: u32 = 16;

/// 一颗粒子的落点是四个浮点数。
const GOAL_BYTES: u64 = size_of::<[f32; 4]>() as u64;

/// 跟着画布尺寸走的中间纹理。
struct Field {
    size: (u32, u32),
    scene: wgpu::TextureView,
    depth: wgpu::TextureView,
    /// 两级光晕各自的横、竖两趟。
    near: [wgpu::TextureView; 2],
    far: [wgpu::TextureView; 2],
}

impl Field {
    fn new(gpu: &Gpu, size: (u32, u32)) -> Self {
        let pair = |shrink| {
            let small = small(size, shrink);
            ["words across", "words glow"]
                .map(|label| gpu.sheet(label, small, LIGHT))
        };
        Self {
            size,
            scene: gpu.sheet("words scene", size, LIGHT),
            depth: gpu.depth(size),
            near: pair(NEAR_SHRINK),
            far: pair(FAR_SHRINK),
        }
    }
}

fn small(
    (width, height): (u32, u32),
    shrink: u32,
) -> (u32, u32) {
    let shrink = |side: u32| (side / shrink).max(1);
    (shrink(width), shrink(height))
}

pub(crate) struct Brush {
    gpu: Gpu,
    program: Program,
    backdrop: wgpu::RenderPipeline,
    settled: wgpu::RenderPipeline,
    loose: wgpu::RenderPipeline,
    blur: wgpu::RenderPipeline,
    join: wgpu::RenderPipeline,
    lettering: wgpu::RenderPipeline,
    uniforms: wgpu::Buffer,
    /// 四趟模糊各自的 uniform。
    glow: [wgpu::Buffer; 4],
    /// 谁都没有落点:游离的粒子全在星尘与丝带上。
    nowhere: wgpu::Buffer,
    /// 没有字的浓度图。
    blank: wgpu::TextureView,
    /// 没有封面时的那张。
    bare: wgpu::TextureView,
    /// 没有远近图时的那张。
    flat: wgpu::TextureView,
    field: Option<Field>,
}

impl Brush {
    pub(crate) fn new(gpu: Gpu) -> Self {
        let program = Program::with_more(
            &gpu,
            include_str!("../words.wgsl"),
            1,
        );
        let blur =
            program.pipeline(&Style::sheet("blur", LIGHT));
        let pixel = |label, format, bytes: &[u8]| {
            gpu.upload(label, (1, 1), format, bytes)
        };
        Self {
            backdrop: program.pipeline(&Style {
                depth: Some(underneath()),
                ..Style::sheet("backdrop", LIGHT)
            }),
            settled: program.pipeline(&particles(
                ["settled_vertex", "settled_fragment"],
                &[],
                true,
            )),
            loose: loose_pipeline(&program),
            blur,
            join: program
                .pipeline(&Style::sheet("join", FORMAT)),
            lettering: program.pipeline(&Style {
                blend: Some(OVER),
                ..Style::sheet("lettering", FORMAT)
            }),
            uniforms: program.uniforms::<Uniforms>(),
            glow: std::array::from_fn(|_| {
                program.uniforms::<Uniforms>()
            }),
            nowhere: Self::goals(
                &gpu,
                &vec![[0.0; 4]; LOOSE as usize],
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
            flat: pixel(
                "words flat",
                wgpu::TextureFormat::R8Unorm,
                &[BARE_NEAR],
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

    /// 封面按原有的编码存,着色器里也这么算;带整条 mip 链,平均明暗从高几级取。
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

    /// 远近图:单通道,255 最近。
    pub(crate) fn depth(
        &self,
        size: (u32, u32),
        near: &[u8],
    ) -> wgpu::TextureView {
        self.gpu.upload(
            "words depth",
            size,
            wgpu::TextureFormat::R8Unorm,
            near,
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
        let [quarter, sixteenth] =
            [NEAR_SHRINK, FAR_SHRINK].map(|shrink| {
                UVec2::from(small(size, shrink)).as_vec2()
            });
        let values = Uniforms::glow(quarter, sixteenth);
        for (buffer, value) in self.glow.iter().zip(values)
        {
            self.program.write(buffer, &value);
        }
    }

    /// 画一帧。`covers` 是换封面的两头,`None` 是没有封面;`depth` 是远近图。
    pub(crate) fn paint(
        &self,
        canvas: &Canvas,
        covers: [Option<&wgpu::TextureView>; 2],
        depth: Option<&wgpu::TextureView>,
        act: &Act<'_>,
        look: &Uniforms,
    ) {
        let Some(field) = &self.field else { return };
        self.program.write(&self.uniforms, look);

        let bind = |uniforms,
                    [a, b, c]: [&wgpu::TextureView; 3]| {
            self.program.bind_more(uniforms, a, b, &[c])
        };
        let [was, now] =
            covers.map(|cover| cover.unwrap_or(&self.bare));
        let masks = act.lines.map(|line| {
            line.map_or(&self.blank, |line| &line.mask)
        });
        let [leaving, coming, _] = act.lines.map(|line| {
            line.map_or(&self.nowhere, |line| &line.goals)
        });
        let goals = [leaving, coming];
        let scene = &field.scene;
        let [near_across, near] = &field.near;
        let [far_across, far] = &field.far;
        let scene_bind = bind(
            &self.uniforms,
            [was, now, depth.unwrap_or(&self.flat)],
        );
        // 四趟模糊,一趟吃上一趟的结果。
        let blurs = [
            (scene, near_across),
            (near_across, near),
            (near, far_across),
            (far_across, far),
        ];
        let blur_binds: Vec<_> = self
            .glow
            .iter()
            .zip(blurs)
            .map(|(uniforms, (from, _))| {
                bind(uniforms, [from, from, &self.blank])
            })
            .collect();
        let join_bind =
            bind(&self.uniforms, [scene, near, far]);
        let lettering_bind = bind(&self.uniforms, masks);

        let mut passes = vec![Pass {
            target: scene,
            depth: Some(&field.depth),
            draws: vec![
                Draw::sheet(&self.backdrop, &scene_bind),
                Draw {
                    pipeline: &self.settled,
                    bind: &scene_bind,
                    buffers: &[],
                    vertices: 4,
                    instances: GRID * GRID,
                },
                Draw {
                    pipeline: &self.loose,
                    bind: &scene_bind,
                    buffers: &goals,
                    vertices: 4,
                    instances: LOOSE,
                },
            ],
        }];
        passes.extend(blur_binds.iter().zip(blurs).map(
            |(bind, (_, to))| {
                Pass::sheet(&self.blur, bind, to)
            },
        ));
        passes.push(Pass {
            target: &canvas.view,
            depth: None,
            draws: vec![
                Draw::sheet(&self.join, &join_bind),
                Draw::sheet(
                    &self.lettering,
                    &lettering_bind,
                ),
            ],
        });
        self.program.run(&passes);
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

/// 粒子:每颗四个顶点。`write`:近的盖住远的;游离的只比不写。
/// 游离粒子的片元交回的 alpha 是 0,同一种混合下就是相加。
fn particles<'a>(
    [vertex, fragment]: [&'a str; 2],
    buffers: &'a [wgpu::VertexBufferLayout<'a>],
    write: bool,
) -> Style<'a> {
    Style {
        vertex,
        fragment,
        format: LIGHT,
        blend: Some(OVER),
        topology: wgpu::PrimitiveTopology::TriangleStrip,
        buffers,
        depth: Some(nearest(write)),
    }
}

/// 游离的粒子:离场的、当前的一句里的落点各占一份实例数据。
fn loose_pipeline(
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
    program.pipeline(&particles(
        ["loose_vertex", "loose_fragment"],
        &buffers,
        false,
    ))
}
