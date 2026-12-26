//! 化字:封面由约十万颗粒子铺成,唱到一句,字背后那片封面碎开,飞到前面拼成这句
//! (docs/adr/0047)。播放页的默认效果。
//!
//! - `script` 由行表与播放位置说此刻从哪句去哪句,`type_setting` 排版,`casting` 给粒子分落点;
//! - `lines` 把要上台的几句备好,`motion` 与 `turnover` 管时钟、鼓点、拖动与换封面;
//! - `look` 把上面这些换算成一块 uniform,`brush` 照着画。

mod brush;
mod casting;
mod lines;
mod look;
mod motion;
mod script;
mod turnover;
mod type_setting;

use slint::wgpu_29::wgpu;

use crate::canvas::{Canvas, Gpu, Painted};
use crate::seam::{
    CoverUpdate, LyricUpdate, WordsFrame, is_whole,
};
use brush::Brush;
use lines::Lines;
use look::{Room, Uniforms};
use motion::Motion;
use turnover::Turnover;

pub struct Words {
    brush: Brush,
    lines: Lines,
    motion: Motion,
    turnover: Turnover<wgpu::TextureView>,
    canvas: Option<Canvas>,
}

impl Words {
    /// `fonts` 是内嵌的字体;缺的字找系统的。
    pub fn new(
        gpu: Gpu,
        fonts: &'static [&'static [u8]],
    ) -> Self {
        Self {
            brush: Brush::new(gpu),
            lines: Lines::new(fonts),
            motion: Motion::default(),
            turnover: Turnover::default(),
            canvas: None,
        }
    }

    pub fn paint(
        &mut self,
        frame: &WordsFrame<'_>,
    ) -> Painted {
        let delta = self.motion.step(frame);
        self.turnover.step(delta);
        self.change_cover(frame.cover);
        self.change_lyrics(frame.lyrics);
        if frame.still {
            self.turnover.settle();
        }
        Painted {
            image: self.draw(frame),
            settling: self.turnover.moving()
                || self.motion.swinging(),
        }
    }

    /// 这一帧没在显示:只收下,不画。换封面直接落到终态,切回来不补放。
    pub fn keep(
        &mut self,
        cover: CoverUpdate<'_>,
        lyrics: LyricUpdate<'_>,
    ) {
        self.motion.rest();
        self.change_cover(cover);
        self.change_lyrics(lyrics);
        self.turnover.settle();
    }

    fn change_cover(&mut self, cover: CoverUpdate<'_>) {
        match cover {
            CoverUpdate::Unchanged => {}
            CoverUpdate::Clear => self.turnover.clear(),
            CoverUpdate::Show(width, height, rgba) => {
                self.show(width, height, rgba);
            }
        }
    }

    fn change_lyrics(&mut self, lyrics: LyricUpdate<'_>) {
        if let LyricUpdate::Show(verses) = lyrics {
            self.lines.rehearse(verses);
        }
    }

    fn show(
        &mut self,
        width: u32,
        height: u32,
        rgba: &[u8],
    ) {
        let limit = self.limit();
        if is_whole(width, height, rgba)
            && width.max(height) <= limit
        {
            let cover =
                self.brush.cover((width, height), rgba);
            self.turnover.show(cover);
        }
    }

    fn limit(&self) -> u32 {
        self.brush
            .gpu()
            .device
            .limits()
            .max_texture_dimension_2d
    }

    /// 画进画布;尺寸为 0 时交回空图。
    fn draw(
        &mut self,
        frame: &WordsFrame<'_>,
    ) -> slint::Image {
        let limit = self.limit();
        let size = (
            frame.width.min(limit),
            frame.height.min(limit),
        );
        Canvas::fit(
            &mut self.canvas,
            self.brush.gpu(),
            size,
        );
        let Some(canvas) = &self.canvas else {
            return slint::Image::default();
        };
        self.brush.fit(size);

        let room = Room::new(frame, size);
        let mut look = Uniforms::cover(
            &room,
            &self.motion,
            &self.turnover,
        );
        let act =
            self.lines.act(self.brush.gpu(), &room, frame);
        look.write(
            &room,
            act.lines.map(|line| line.map(|l| &l.sheet)),
            act.since,
        );
        self.brush.paint(
            canvas,
            self.turnover.sides(),
            &act,
            &look,
        );
        canvas.image.clone()
    }
}
