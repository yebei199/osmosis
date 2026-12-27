//! 化字:封面是一片有远近的粒子,歌词从游离的粒子里来、化开回到它们里去(docs/adr/0047)。
//! 播放页的默认效果。
//!
//! - 封面的粒子按服务端算的远近图摆在空间里;换封面先收平,新图到了再升起来。
//! - 游离的粒子平时是星尘和丝带,唱到一句就成股流进字里,唱完化开。总颗数固定。
//! - 下一句提前挂在当前句下面,小一号、暗一些、读得清;唱到时移上来点亮。所以快歌里
//!   一句能读的时间是上一句加这一句。
//! - 间奏里封面外圈旋成星系,开口前收回;换歌时整片旋开,新封面到了再收拢。
//! - 画面只由此刻算出来:歌曲位置、播放页时钟、封面、最近几下鼓。
//!
//! `crate::lyric` 说此刻从哪句去哪句、下一句是谁、旋开几成,并管排版;`casting` 给游离的
//! 粒子分落点,`lines` 把要上台的几句备好,`relief` 管远近图,`crate::stage` 管时钟、鼓点、
//! 拖动、换封面与画布;`look` 把这些换算成一块 uniform,`brush` 照着画。

mod brush;
mod casting;
mod lines;
mod look;
mod relief;

use slint::wgpu_29::wgpu;

use crate::canvas::{Canvas, Gpu, Painted};
use crate::lyric::script::whirl;
use crate::motion::Tick;
use crate::seam::{
    CoverUpdate, DepthUpdate, LyricUpdate, News,
    WordsFrame, fills, is_whole,
};
use crate::stage::Stage;
use brush::Brush;
use lines::Lines;
use look::{Room, Uniforms, seed_of};
use relief::Relief;

pub struct Words {
    brush: Brush,
    lines: Lines,
    stage: Stage<wgpu::TextureView>,
    relief: Relief<wgpu::TextureView>,
    /// 这张封面的种子,丝带怎么走由它定。
    seed: u32,
    /// 上一次画的时候台上没有字。
    bare: bool,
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
            relief: Relief::default(),
            seed: 0,
            bare: true,
        }
    }

    pub fn paint(
        &mut self,
        frame: &WordsFrame<'_>,
    ) -> Painted {
        self.receive(frame.news);
        let delta = self.stage.step(&Tick::from(frame));
        self.relief.step(delta);
        if frame.still {
            self.relief.settle();
        }
        let canvas = self.stage.canvas(self.brush.gpu());
        if let Some(canvas) = &canvas {
            self.draw(frame, canvas);
        }
        self.stage.painted(canvas, self.relief.moving())
    }

    /// 这一帧没在显示:只收下,不画。换封面与远近直接落到终态,切回来不补放。
    pub fn keep(&mut self, news: News<'_>) {
        self.receive(news);
        self.relief.settle();
        self.stage.rest();
    }

    /// 台上没有字,封面也拼好了:场景收成一张封面(界面的 `open` 压到 0)时样子就是
    /// 界面摆的那张,这时换别的来画接得上。
    pub fn resting(&self) -> bool {
        self.bare && !self.stage.turnover.moving()
    }

    /// 手上的封面从散着的样子拼起来。接替刚把旧封面收起来的那个效果时用。
    pub fn gather(&mut self) {
        self.stage.turnover.regather();
    }

    fn receive(&mut self, news: News<'_>) {
        self.change_cover(news.cover);
        self.change_depth(news.depth);
        if let LyricUpdate::Show(verses) = news.lyrics {
            self.lines.rehearse(verses);
        }
    }

    /// 坏尺寸、超出显卡上限的封面当没来过。
    fn change_cover(&mut self, cover: CoverUpdate<'_>) {
        let limit = self.brush.gpu().limit();
        let mut changed =
            matches!(cover, CoverUpdate::Clear);
        self.stage.turnover.follow(cover, |size, rgba| {
            changed = is_whole(size.0, size.1, rgba)
                && size.0.max(size.1) <= limit;
            changed.then(|| {
                self.seed = seed_of(rgba);
                self.brush.cover(size, rgba)
            })
        });
        if changed {
            self.relief.clear();
        }
    }

    /// 坏的远近图同样当没来过。
    fn change_depth(&mut self, depth: DepthUpdate<'_>) {
        let DepthUpdate::Show(width, height, near) = depth
        else {
            return;
        };
        let size = (width, height);
        if fills(size, 1, near)
            && width.max(height) <= self.brush.gpu().limit()
        {
            self.relief
                .arrive(self.brush.depth(size, near));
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
        // 停着时不旋:旋到一半没有下一帧把它转完。
        let whirled = if frame.still {
            0.0
        } else {
            whirl(self.lines.verses(), frame.position_ms)
        };
        look.scenery(
            self.relief.risen(),
            whirled,
            self.seed,
        );
        let act = self.lines.act(
            self.brush.gpu(),
            room.spec(),
            frame,
        );
        let [was, now, _] = act.lines;
        self.bare = was.is_none() && now.is_none();
        look.write(
            &room,
            act.lines.map(|line| line.map(|l| &l.sheet)),
            act.since,
            act.shown,
        );
        self.brush.paint(
            canvas,
            self.stage.turnover.sides(),
            self.relief.map(),
            &act,
            &look,
        );
    }
}
