//! 化字:封面是立体的一团沙,跟着拍子涨落;歌词从沙里来、化开回到沙里去(docs/adr/0047)。
//! 播放页的默认效果。
//!
//! - 封面按服务端算的远近图立起来(`cloud`);换封面先收平,新的算好了再立起来。
//! - 每一拍整张鼓一下、落一批沙,进新段落时镜头切近(`crate::score`)。
//! - 游离的粒子平时有一小部分是星尘,唱到一句就流进字里,唱完化开。总颗数固定。
//! - 下一句提前挂在当前句下面,小一号、暗一些、读得清;唱到时移上来点亮。所以快歌里
//!   一句能读的时间是上一句加这一句。
//! - 间奏里封面外圈旋成星系,开口前收回;换歌时整片旋开,新封面到了再收拢。
//! - 画面只由此刻算出来:歌曲位置、播放页时钟、封面。跳到歌的哪里都接得上。
//!
//! `crate::lyric` 说此刻从哪句去哪句、下一句是谁、旋开几成,并管排版;`casting` 给游离的
//! 粒子分落点,`lines` 把要上台的几句备好,`relief` 管立起来几成,`crate::stage` 管时钟、
//! 拖动、换封面与画布;`look` 把这些换算成一块 uniform,`brush` 照着画。

mod brush;
mod casting;
mod cloud;
mod lines;
mod look;
mod relief;

use slint::wgpu_29::wgpu;

use crate::canvas::{Canvas, Gpu, Painted};
use crate::lyric::script::whirl;
use crate::motion::Tick;
use crate::score::Score;
use crate::seam::{
    CoverUpdate, DepthUpdate, LyricUpdate, News,
    WordsFrame, fills, is_whole,
};
use crate::stage::Stage;
use brush::{Brush, Figure};
use cloud::{Carver, Depth, Print};
use lines::Lines;
use look::{Moves, Room, Uniforms, seed_of};
use relief::Relief;

pub struct Words {
    brush: Brush,
    lines: Lines,
    stage: Stage<wgpu::TextureView>,
    relief: Relief<Figure>,
    /// 眼下这张封面的像素,等着远近图来了一起算。
    print: Option<Print>,
    carver: Carver,
    score: Score,
    /// 这张封面的种子,沙怎么打旋由它定。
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
            print: None,
            carver: Carver::default(),
            score: Score::default(),
            seed: 0,
            bare: true,
        }
    }

    pub fn paint(
        &mut self,
        frame: &WordsFrame<'_>,
    ) -> Painted {
        let now = seconds(frame.position_ms);
        self.receive(frame.news, Some(now));
        self.score.follow(now);
        let delta = self.stage.step(&Tick::from(frame));
        self.relief.step(delta);
        if frame.still {
            self.relief.settle();
        }
        let canvas = self.stage.canvas(self.brush.gpu());
        if let Some(canvas) = &canvas {
            self.draw(frame, canvas);
        }
        self.stage.painted(
            canvas,
            self.relief.moving() || self.carver.busy(),
        )
    }

    /// 这一帧没在显示:只收下,不画。换封面与远近直接落到终态,切回来不补放。
    pub fn keep(&mut self, news: News<'_>) {
        self.receive(news, None);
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

    /// `now` 是歌放到第几秒;没在显示是 `None`,没有正在走的动作要顾。
    fn receive(
        &mut self,
        news: News<'_>,
        now: Option<f64>,
    ) {
        self.change_cover(news.cover);
        self.change_depth(news.depth);
        if let LyricUpdate::Show(verses) = news.lyrics {
            self.lines.rehearse(verses);
        }
        self.score.receive(news.rhythm, now);
        if let Some(cloud) = self.carver.take() {
            self.relief.arrive(self.brush.figure(&cloud));
        }
    }

    /// 坏尺寸、超出显卡上限的封面当没来过。
    fn change_cover(&mut self, cover: CoverUpdate<'_>) {
        let limit = self.brush.gpu().limit();
        let mut changed =
            matches!(cover, CoverUpdate::Clear);
        let mut print = None;
        self.stage.turnover.follow(cover, |size, rgba| {
            changed = is_whole(size.0, size.1, rgba)
                && size.0.max(size.1) <= limit;
            changed.then(|| {
                self.seed = seed_of(rgba);
                print = Some(Print {
                    size,
                    rgba: rgba.to_vec(),
                });
                self.brush.cover(size, rgba)
            })
        });
        if changed {
            self.print = print;
            self.carver.forget();
            self.relief.clear();
        }
    }

    /// 坏的远近图同样当没来过。一张封面只算一次立体。
    fn change_depth(&mut self, depth: DepthUpdate<'_>) {
        let DepthUpdate::Show(width, height, near) = depth
        else {
            return;
        };
        let size = (width, height);
        if fills(size, 1, near)
            && let Some(print) = self.print.take()
        {
            self.carver.ask(
                print,
                Depth {
                    size,
                    near: near.to_vec(),
                },
            );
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
        let moves = if frame.still {
            Moves::default()
        } else {
            moves(&self.score, frame.position_ms)
        };
        let figure = self
            .relief
            .map()
            .unwrap_or_else(|| self.brush.flat());
        look.dance(&moves, &figure.shape);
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
            figure,
            &act,
            &look,
        );
    }
}

fn seconds(position_ms: i64) -> f64 {
    position_ms as f64 / 1000.0
}

fn moves(score: &Score, position_ms: i64) -> Moves {
    let now = seconds(position_ms);
    Moves {
        pulse: score.pulse(now),
        sands: score.sands(now),
        close: score.close(now),
    }
}
