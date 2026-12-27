//! 走进封面用到显卡的那一摊:两条管线、布景的贴图。画什么由 [`super::look::Uniforms`] 说了算,
//! 这里只管照画。

use slint::wgpu_29::wgpu;

use super::layers::{Facts, Layers, Picture};
use super::lettering::Line;
use super::look::Uniforms;
use crate::canvas::{
    Canvas, Draw, FORMAT, Gpu, Pass, Program, Style,
    nearest,
};

/// 尘埃有几粒。
const MOTES: u32 = 260;

const PIXELS: wgpu::TextureFormat =
    wgpu::TextureFormat::Rgba8Unorm;

/// 一张封面的布景,都在显卡上了。
pub(super) struct Scenery {
    cover: wgpu::TextureView,
    depth: wgpu::TextureView,
    back: wgpu::TextureView,
    pub facts: Facts,
    /// 是第几轮的封面。
    pub turn: u64,
}

pub(super) struct Brush {
    gpu: Gpu,
    program: Program,
    scene: wgpu::RenderPipeline,
    motes: wgpu::RenderPipeline,
    uniforms: wgpu::Buffer,
    /// 没有字的浓度图。
    blank: wgpu::TextureView,
    depth: Option<((u32, u32), wgpu::TextureView)>,
}

impl Brush {
    pub(super) fn new(gpu: Gpu) -> Self {
        let program = Program::with_more(
            &gpu,
            include_str!("../diorama.wgsl"),
            3,
        );
        Self {
            scene: program.pipeline(&Style {
                depth: Some(nearest(true)),
                ..Style::sheet("scene_fragment", FORMAT)
            }),
            motes: program.pipeline(&Style {
                vertex: "mote_vertex",
                blend: Some(ADDED),
                topology:
                    wgpu::PrimitiveTopology::TriangleStrip,
                depth: Some(nearest(false)),
                ..Style::sheet("mote_fragment", FORMAT)
            }),
            uniforms: program.uniforms::<Uniforms>(),
            blank: gpu.upload(
                "diorama blank",
                (1, 1),
                wgpu::TextureFormat::Rg8Unorm,
                &[0; 2],
            ),
            depth: None,
            program,
            gpu,
        }
    }

    pub(super) fn gpu(&self) -> &Gpu {
        &self.gpu
    }

    /// 备好的布景传上去。封面带 mip:摆成一张时比原图小,从高几级取才不闪。
    pub(super) fn load(
        &self,
        cover: &Picture,
        layers: Layers,
        turn: u64,
    ) -> Scenery {
        let side = (layers.side, layers.side);
        let upload = |label, bytes: &[u8]| {
            self.gpu.upload(label, side, PIXELS, bytes)
        };
        Scenery {
            cover: self.gpu.upload_mipped(
                "diorama cover",
                cover.size,
                PIXELS,
                &cover.bytes,
            ),
            depth: upload("diorama depth", &layers.depth),
            back: upload("diorama back", &layers.back),
            facts: layers.facts,
            turn,
        }
    }

    /// 深度换成画布的尺寸;已经是了就不动。
    pub(super) fn fit(&mut self, size: (u32, u32)) {
        let fits = self
            .depth
            .as_ref()
            .is_some_and(|(held, _)| *held == size);
        if !fits {
            self.depth = Some((size, self.gpu.depth(size)));
        }
    }

    /// 没有布景:整张透明。
    pub(super) fn clear(&self, canvas: &Canvas) {
        self.program.run(&[Pass {
            target: &canvas.view,
            depth: None,
            draws: Vec::new(),
        }]);
    }

    /// 画一帧。`lines` 是离场的与上场的。
    pub(super) fn paint(
        &self,
        canvas: &Canvas,
        scenery: &Scenery,
        lines: [Option<&Line>; 2],
        look: &Uniforms,
    ) {
        self.program.write(&self.uniforms, look);
        let [was, now] = lines.map(|line| {
            line.map_or(&self.blank, |line| &line.ink)
        });
        let bind = self.program.bind_more(
            &self.uniforms,
            &scenery.cover,
            &scenery.depth,
            &[&scenery.back, was, now],
        );
        self.program.run(&[Pass {
            target: &canvas.view,
            depth: self.depth.as_ref().map(|(_, at)| at),
            draws: vec![
                Draw::sheet(&self.scene, &bind),
                Draw {
                    pipeline: &self.motes,
                    bind: &bind,
                    buffers: &[],
                    vertices: 4,
                    instances: MOTES,
                },
            ],
        }]);
    }
}

const SUM: wgpu::BlendComponent = wgpu::BlendComponent {
    src_factor: wgpu::BlendFactor::One,
    dst_factor: wgpu::BlendFactor::One,
    operation: wgpu::BlendOperation::Add,
};

/// 光加上去。片元给的 alpha 是 0,盖住底下多少不变。
const ADDED: wgpu::BlendState = wgpu::BlendState {
    color: SUM,
    alpha: SUM,
};
