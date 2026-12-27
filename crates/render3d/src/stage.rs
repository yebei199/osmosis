//! 封面做主角、又不进 bevy 的几个效果(化字、声音地形、走进封面)共用的台:时钟与拖动、换封面、画布。

use crate::canvas::{Canvas, Gpu, Painted};
use crate::motion::{Motion, Tick};
use crate::turnover::Turnover;

/// `T` 是一张封面传上显卡之后的样子。
pub(crate) struct Stage<T> {
    pub motion: Motion,
    pub turnover: Turnover<T>,
    /// 这一帧的窗口多大,物理像素。
    size: (u32, u32),
    canvas: Option<Canvas>,
}

impl<T> Default for Stage<T> {
    fn default() -> Self {
        Self {
            motion: Motion::default(),
            turnover: Turnover::default(),
            size: (0, 0),
            canvas: None,
        }
    }
}

impl<T> Stage<T> {
    /// 走一帧,交回走了几秒。动效停着时换封面直接落到终态,所以新封面要在这之前收下。
    pub(crate) fn step(&mut self, tick: &Tick<'_>) -> f32 {
        self.size = tick.size;
        let delta = self.motion.step(tick);
        self.turnover.step(delta);
        if tick.still {
            self.turnover.settle();
        }
        delta
    }

    /// 没在显示:停下来,换封面直接落到终态,切回来不补放。
    pub(crate) fn rest(&mut self) {
        self.motion.rest();
        self.turnover.settle();
    }

    /// 这一帧画在哪。没有大小时是 `None`,这一帧不画。
    pub(crate) fn canvas(
        &mut self,
        gpu: &Gpu,
    ) -> Option<Canvas> {
        Canvas::fit(&mut self.canvas, gpu, self.size)
    }

    /// 画完了交出去。`busy`:换封面与拖动之外,这个效果自己还有没走完的过渡。
    pub(crate) fn painted(
        &self,
        canvas: Option<Canvas>,
        busy: bool,
    ) -> Painted {
        Painted {
            image: canvas
                .map(|canvas| canvas.image)
                .unwrap_or_default(),
            settling: busy
                || self.turnover.moving()
                || self.motion.swinging(),
        }
    }
}
