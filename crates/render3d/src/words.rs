//! 化字:封面由约十万颗粒子铺成,唱到一句,字背后那片封面碎开,飞到前面拼成这句
//! (docs/adr/0047)。播放页的默认效果。
//!
//! - `script` 由行表与播放位置说此刻从哪句去哪句,`type_setting` 排版,`casting` 给粒子分落点;
//! - `lines` 把要上台的几句备好,`crate::stage` 管时钟、鼓点、拖动、换封面与画布;
//! - `look` 把上面这些换算成一块 uniform,`brush` 照着画。

mod brush;
mod casting;
mod lines;
mod look;
mod script;
mod type_setting;

use slint::wgpu_29::wgpu;

use crate::canvas::{Canvas, Gpu, Painted};
use crate::motion::Tick;
use crate::seam::{
    CoverUpdate, LyricUpdate, WordsFrame, is_whole,
};
use crate::stage::Stage;
use brush::Brush;
use lines::Lines;
use look::{Room, Uniforms};

pub struct Words {
    brush: Brush,
    lines: Lines,
    stage: Stage<wgpu::TextureView>,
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
            stage: Stage::default(),
        }
    }

    pub fn paint(
        &mut self,
        frame: &WordsFrame<'_>,
    ) -> Painted {
        self.stage.step(&Tick {
            time: frame.time,
            still: frame.still,
            audio: frame.audio,
            pointer: frame.pointer,
            size: (frame.width, frame.height),
        });
        self.change_cover(frame.cover);
        self.change_lyrics(frame.lyrics);
        if frame.still {
            self.stage.turnover.settle();
        }
        let canvas = self.stage.canvas(self.brush.gpu());
        if let Some(canvas) = &canvas {
            self.draw(frame, canvas);
        }
        self.stage.painted(canvas)
    }

    /// 这一帧没在显示:只收下,不画。换封面直接落到终态,切回来不补放。
    pub fn keep(
        &mut self,
        cover: CoverUpdate<'_>,
        lyrics: LyricUpdate<'_>,
    ) {
        self.change_cover(cover);
        self.change_lyrics(lyrics);
        self.stage.rest();
    }

    /// 坏尺寸、超出显卡上限的封面当没来过。
    fn change_cover(&mut self, cover: CoverUpdate<'_>) {
        let limit = self.brush.gpu().limit();
        self.stage.turnover.follow(cover, |size, rgba| {
            let usable = is_whole(size.0, size.1, rgba)
                && size.0.max(size.1) <= limit;
            usable.then(|| self.brush.cover(size, rgba))
        });
    }

    fn change_lyrics(&mut self, lyrics: LyricUpdate<'_>) {
        if let LyricUpdate::Show(verses) = lyrics {
            self.lines.rehearse(verses);
        }
    }

    fn draw(
        &mut self,
        frame: &WordsFrame<'_>,
        canvas: &Canvas,
    ) {
        let size = canvas.size;
        self.brush.fit(size);

        let room = Room::new(frame, size);
        let mut look = Uniforms::cover(
            &room,
            &self.stage.motion,
            &self.stage.turnover,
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
            self.stage.turnover.sides(),
            &act,
            &look,
        );
    }
}
