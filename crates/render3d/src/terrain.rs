//! 声音地形:贴着地面往前飞,刚发出的声音在地平线上隆起成山,朝人滚过来;封面是地平线上的
//! 太阳,换歌是一次日落日出(docs/adr/0047)。
//!
//! - `relief` 把一刻的频谱变成一行山,`strata` 按时间一行行攒下来、管着滚动;
//! - `look` 把摆位、颜色、鼓点换算成一块 uniform,`brush` 照着画。
//!
//! 时钟、鼓点、拖动、换封面的先后与画布同化字一样,由 `crate::stage` 管。

mod brush;
mod look;
mod relief;
mod strata;

use slint::wgpu_29::wgpu;

use crate::canvas::{Canvas, Gpu, Painted};
use crate::flow::stain::Stain;
use crate::motion::Tick;
use crate::seam::{CoverUpdate, Placement, Pointer};
use crate::stage::Stage;
use brush::Brush;
use look::Uniforms;
use strata::Strata;

/// 声音地形一帧要的全部输入。
#[derive(Clone, Copy, Debug, Default)]
pub struct TerrainFrame<'a> {
    /// 播放页时钟,秒。暂停时不走。
    pub time: f32,
    /// `spectrum` 布局的载荷,频谱行在前。
    pub audio: &'a [u8],
    pub cover: CoverUpdate<'a>,
    pub pointer: Pointer,
    /// 太阳的圆心与直径。
    pub placement: Placement,
    /// 画布的物理像素尺寸。
    pub width: u32,
    pub height: u32,
}

/// 一张封面当太阳:它的贴图与代表色。
struct Sun {
    view: wgpu::TextureView,
    stain: Stain,
}

pub struct Terrain {
    brush: Brush,
    strata: Strata,
    stage: Stage<Sun>,
}

impl Terrain {
    pub fn new(gpu: Gpu) -> Self {
        Self {
            brush: Brush::new(gpu),
            strata: Strata::default(),
            stage: Stage::default(),
        }
    }

    pub fn paint(
        &mut self,
        frame: &TerrainFrame<'_>,
    ) -> Painted {
        let delta = self.stage.step(&Tick {
            time: frame.time,
            still: false,
            audio: frame.audio,
            pointer: frame.pointer,
            size: (frame.width, frame.height),
        });
        self.change_cover(frame.cover);
        let canvas = self.stage.canvas(self.brush.gpu());
        if let Some(layer) =
            self.strata.step(frame.audio, delta)
        {
            self.brush.lay(&layer);
        }
        if let Some(canvas) = &canvas {
            self.draw(frame, canvas);
        }
        self.stage.painted(canvas, false)
    }

    /// 坏尺寸、全透明、超出显卡上限的封面当没来过。
    fn change_cover(&mut self, cover: CoverUpdate<'_>) {
        let limit = self.brush.gpu().limit();
        self.stage.turnover.follow(cover, |size, rgba| {
            if size.0.max(size.1) > limit {
                return None;
            }
            let stain = Stain::read(size.0, size.1, rgba)?;
            let view = self.brush.cover(size, rgba);
            Some(Sun { view, stain })
        });
    }

    fn draw(
        &mut self,
        frame: &TerrainFrame<'_>,
        canvas: &Canvas,
    ) {
        let Stage {
            motion, turnover, ..
        } = &self.stage;
        let [was, now] = turnover.sides();
        let look = Uniforms::new(
            &frame.placement,
            canvas.size,
            &self.strata,
            motion,
            turnover,
            [was, now].map(|sun| sun.map(|s| &s.stain)),
        );
        // 日落时天上还是旧的那张;它放掉之后才轮到新的升起来。
        let sun = was.or(now).map(|sun| &sun.view);
        self.brush.paint(canvas, sun, &look);
    }

    /// 这一帧没在显示:只收下,不画。换封面直接落到终态,切回来不补放。
    pub fn keep(&mut self, cover: CoverUpdate<'_>) {
        self.strata.rest();
        self.change_cover(cover);
        self.stage.rest();
    }
}
