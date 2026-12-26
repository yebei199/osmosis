//! 声音地形用到显卡的那一摊:两条管线、存着山的那张贴图。画什么由
//! [`super::look::Uniforms`] 说了算,这里只管照画。

use slint::wgpu_29::wgpu;

use super::look::{STRIPS, Uniforms};
use super::relief::COLUMNS;
use super::strata::{Layer, ROWS, Strata};
use crate::canvas::{
    Canvas, Draw, FORMAT, Gpu, Pass, Program, Style,
    view_of,
};

/// 一个高度拆在两个通道里。着色器自己取整格、自己连,不靠采样器。
const HEIGHTS: wgpu::TextureFormat =
    wgpu::TextureFormat::Rg8Unorm;

pub(super) struct Brush {
    gpu: Gpu,
    program: Program,
    sun: wgpu::RenderPipeline,
    land: wgpu::RenderPipeline,
    uniforms: wgpu::Buffer,
    heights: wgpu::Texture,
    heights_view: wgpu::TextureView,
    /// 没有封面时占着位置,着色器不画它。
    bare: wgpu::TextureView,
}

impl Brush {
    pub(super) fn new(gpu: Gpu) -> Self {
        let program = Program::new(
            &gpu,
            include_str!("../terrain.wgsl"),
        );
        let over = |fragment| {
            Style {
            blend: Some(
                wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING,
            ),
            ..Style::sheet(fragment, FORMAT)
        }
        };
        let heights = gpu.texture(
            "terrain heights",
            (COLUMNS as u32, ROWS as u32),
            HEIGHTS,
            wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_DST,
        );
        let brush = Self {
            sun: program.pipeline(&over("sun")),
            land: program.pipeline(&Style {
                vertex: "land_vertex",
                topology:
                    wgpu::PrimitiveTopology::TriangleStrip,
                ..over("land_fragment")
            }),
            uniforms: program.uniforms::<Uniforms>(),
            heights_view: view_of(&heights),
            heights,
            bare: gpu.upload(
                "terrain bare",
                (1, 1),
                wgpu::TextureFormat::Rgba8Unorm,
                &[0; 4],
            ),
            program,
            gpu,
        };
        brush.store(0, ROWS, &Strata::bed());
        brush
    }

    pub(super) fn gpu(&self) -> &Gpu {
        &self.gpu
    }

    /// 封面按原有的编码存,着色器里也这么算;太阳比封面小时从高几级取,不闪。
    pub(super) fn cover(
        &self,
        size: (u32, u32),
        rgba: &[u8],
    ) -> wgpu::TextureView {
        self.gpu.upload_mipped(
            "terrain cover",
            size,
            wgpu::TextureFormat::Rgba8Unorm,
            rgba,
        )
    }

    /// 新的一行盖掉环里最老的那行。
    pub(super) fn lay(&self, layer: &Layer) {
        self.store(layer.row, 1, &layer.bytes);
    }

    /// 从第 `row` 行起写 `rows` 行。
    fn store(&self, row: usize, rows: usize, bytes: &[u8]) {
        self.gpu.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &self.heights,
                mip_level: 0,
                origin: wgpu::Origin3d {
                    x: 0,
                    y: row as u32,
                    z: 0,
                },
                aspect: wgpu::TextureAspect::All,
            },
            bytes,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(COLUMNS as u32 * 2),
                rows_per_image: None,
            },
            wgpu::Extent3d {
                width: COLUMNS as u32,
                height: rows as u32,
                depth_or_array_layers: 1,
            },
        );
    }

    /// 画一帧。带子从最远的画到最近的,近的盖住远的。
    pub(super) fn paint(
        &self,
        canvas: &Canvas,
        sun: Option<&wgpu::TextureView>,
        look: &Uniforms,
    ) {
        self.program.write(&self.uniforms, look);
        let bind = self.program.bind(
            &self.uniforms,
            sun.unwrap_or(&self.bare),
            &self.heights_view,
        );
        self.program.run(&[Pass {
            target: &canvas.view,
            depth: None,
            draws: vec![
                Draw::sheet(&self.sun, &bind),
                Draw {
                    pipeline: &self.land,
                    bind: &bind,
                    buffers: &[],
                    vertices: COLUMNS as u32 * 2,
                    instances: STRIPS,
                },
            ],
        }]);
    }
}
