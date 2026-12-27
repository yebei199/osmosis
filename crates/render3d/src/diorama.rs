//! 走进封面:封面按远近做成一座布景,一段开唱前镜头走进去,每唱一句再往里一步,字站在前景后面;
//! 唱过的从身边掠过去,下一句从远处浮上来(docs/adr/0047)。
//!
//! - `layers` 把封面与远近图做成前后两层,`workshop` 在后台做;
//! - `camera` 说镜头在哪,`staging` 说一句字站哪儿、怎么来去,`blocking` 排整首歌的走位;
//! - `look` 换算成一块 uniform,`brush` 照着画,`handover` 管没备好时由化字顶上。
//!
//! 时钟、鼓点、拖动、换封面的先后与画布由 `crate::stage` 管,排版与唱到哪句由 `crate::lyric` 管。

mod blocked;
mod blocking;
mod brush;
mod camera;
mod handover;
mod layers;
mod lettering;
mod look;
mod staging;
mod workshop;

use bevy::math::{UVec2, Vec2};

pub use handover::Handover;

use crate::canvas::{Canvas, Gpu, Painted};
use crate::lyric::script::{Stay, sections};
use crate::lyric::shelf::{Cue, Shelf};
use crate::lyric::{presence, type_spec};
use crate::motion::Tick;
use crate::seam::{
    CoverUpdate, DepthUpdate, DioramaFrame, LyricUpdate,
    WordsFrame, drawable_side, fills,
};
use crate::stage::Stage;
use blocking::{Blocking, Room};
use brush::{Brush, Scenery};
use camera::{Pose, Walk, walk};
use layers::{Facts, Layers, Picture, incoming, prepared};
use lettering::{Line, Sheet};
use look::Uniforms;
use staging::{Placed, Spot, coming, leaving, span};
use workshop::Workshop;

/// 一张封面与它的远近图。
struct Order {
    cover: Picture,
    depth: Picture,
}

pub struct Diorama {
    brush: Brush,
    shelf: Shelf<Line>,
    blocking: Blocking,
    stage: Stage<Scenery>,
    workshop: Workshop<Order, (Picture, Layers)>,
    /// 第几轮封面。换一次加一,过了期的布景据此认出来丢掉。
    turn: u64,
    /// 这一轮的封面,等着远近图。
    cover: Option<Picture>,
    /// 镜头上一次在哪。旧布景收起来时停在那儿,不跟着新歌的位置跳回去。
    walk: Walk,
}

impl Diorama {
    /// `fonts` 是内嵌的字体;缺的字找系统的。
    pub fn new(
        gpu: Gpu,
        fonts: &'static [&'static [u8]],
    ) -> Self {
        Self {
            brush: Brush::new(gpu),
            shelf: Shelf::new(fonts),
            blocking: Blocking::default(),
            stage: Stage::default(),
            workshop: Workshop::new(|order: Order| {
                let layers =
                    prepared(&order.cover, &order.depth);
                (order.cover, layers)
            }),
            turn: 0,
            cover: None,
            walk: Walk::default(),
        }
    }

    pub fn paint(
        &mut self,
        frame: &DioramaFrame<'_>,
    ) -> Painted {
        let words = &frame.words;
        self.stage.step(&Tick::from(words));
        self.receive(
            words.cover,
            frame.depth,
            words.lyrics,
        );
        if words.still {
            self.stage.turnover.settle();
        }
        let canvas = self.stage.canvas(self.brush.gpu());
        if let Some(canvas) = &canvas {
            self.draw(words, canvas);
        }
        let mut painted = self.stage.painted(canvas);
        painted.settling |= self.preparing();
        painted
    }

    /// 这一帧没在显示:只收下,不画。备料照做,换封面直接落到终态。
    pub fn keep(
        &mut self,
        cover: CoverUpdate<'_>,
        depth: DepthUpdate<'_>,
        lyrics: LyricUpdate<'_>,
    ) {
        self.receive(cover, depth, lyrics);
        self.stage.rest();
    }

    /// 这张封面的布景备好了没有。旧布景还在收的那一小段也算:收完了才轮到别人来画。
    pub fn ready(&self) -> bool {
        self.scenery().is_some()
    }

    /// 眼下这张封面的布景正在备。没在放歌也要接着要帧,备好了才有人来取。
    pub fn preparing(&self) -> bool {
        self.workshop.busy(self.turn)
    }

    fn scenery(&self) -> Option<&Scenery> {
        let [was, now] = self.stage.turnover.sides();
        was.or(now)
    }

    fn receive(
        &mut self,
        cover: CoverUpdate<'_>,
        depth: DepthUpdate<'_>,
        lyrics: LyricUpdate<'_>,
    ) {
        self.change_cover(cover);
        self.change_depth(depth);
        if let LyricUpdate::Show(verses) = lyrics {
            self.shelf.rehearse(verses);
            self.blocking.rehearse(sections(verses));
        }
        if let Some((turn, (cover, layers))) =
            self.workshop.collect()
            && turn == self.turn
        {
            let scenery =
                self.brush.load(&cover, layers, turn);
            self.stage.turnover.show(scenery);
        }
    }

    /// 换封面:旧布景收起来,新的要等远近图到了才开始备。坏尺寸、超出显卡上限的当没来过。
    fn change_cover(&mut self, cover: CoverUpdate<'_>) {
        let Some(cover) =
            incoming(cover, self.brush.gpu().limit())
        else {
            return;
        };
        self.turn += 1;
        self.cover = cover;
        self.stage.turnover.clear();
    }

    fn change_depth(&mut self, depth: DepthUpdate<'_>) {
        let DepthUpdate::Show(width, height, near) = depth
        else {
            return;
        };
        let size = (width, height);
        if !fills(size, 1, near) {
            return;
        }
        if let Some(cover) = self.cover.take() {
            let depth = Picture {
                size,
                bytes: near.to_vec(),
            };
            self.workshop
                .order(self.turn, Order { cover, depth });
        }
    }

    fn draw(
        &mut self,
        frame: &WordsFrame<'_>,
        canvas: &Canvas,
    ) {
        self.brush.fit(canvas.size);
        let cue = Cue::read(
            self.shelf.verses(),
            frame.position_ms,
            frame.still,
        );
        self.dress(frame, canvas, &cue);
        self.step_in(frame);
        let Some(scenery) = self.scenery() else {
            self.brush.clear(canvas);
            return;
        };
        let lines = self.shelf.on_stage(&cue);
        let look = self.look(
            frame,
            canvas,
            &scenery.facts,
            &cue,
            lines,
        );
        self.brush.paint(canvas, scenery, lines, &look);
    }

    /// 备齐这一帧要的几句,排好走位。
    fn dress(
        &mut self,
        frame: &WordsFrame<'_>,
        canvas: &Canvas,
        cue: &Cue,
    ) {
        let size = UVec2::from(canvas.size).as_vec2();
        let spec = type_spec(&frame.words, size);
        let gpu = self.brush.gpu();
        self.shelf.prepare(
            spec,
            cue,
            |_| true,
            |setting, spec| Line::new(gpu, setting, spec),
        );
        let [was, now] = self.stage.turnover.sides();
        if let Some(scenery) = was.or(now)
            && let Some(spec) = spec
        {
            let room = Room {
                turn: scenery.turn,
                aspect: size.x / size.y,
                tall: size.y,
                span: span(&frame.words),
                spec,
            };
            self.blocking.arrange(
                room,
                &scenery.facts,
                self.shelf.verses(),
            );
        }
    }

    /// 镜头走到此刻该在的地方。
    fn step_in(&mut self, frame: &WordsFrame<'_>) {
        if !self.stage.turnover.leaving() {
            self.walk = walk(
                self.blocking.sections(),
                seconds(frame.position_ms),
                frame.still,
                presence(&frame.words),
            );
        }
    }

    fn look(
        &self,
        frame: &WordsFrame<'_>,
        canvas: &Canvas,
        facts: &Facts,
        cue: &Cue,
        lines: [Option<&Line>; 2],
    ) -> Uniforms {
        let size = UVec2::from(canvas.size).as_vec2();
        let aspect = size.x / size.y;
        let pose = Pose::new(
            self.walk,
            aspect,
            (
                frame.placement.centre(aspect),
                drawable_side(frame.placement.side),
            ),
            facts.focus,
        );
        let mut look = Uniforms::set(
            size,
            &pose,
            &self.stage.motion,
            facts,
            self.stage.turnover.scatter(),
        );
        let since = cue.since;
        let t = seconds(frame.position_ms);
        let go = |spot, _: Stay| leaving(spot, since);
        let come = |spot, stay: Stay| {
            let whole = (stay.to - stay.from).max(1e-3);
            coming(spot, since, (t - stay.from) / whole)
        };
        let [was, now] = lines;
        let [leaver, comer] = cue.stage;
        look.write(
            [
                self.placed(leaver, was, facts, size, go),
                self.placed(comer, now, facts, size, come),
            ],
            presence(&frame.words),
            facts.bright,
        );
        look
    }

    /// 一句此刻画成什么样。不在台上、没备好的是 `None`。
    fn placed(
        &self,
        verse: Option<usize>,
        line: Option<&Line>,
        facts: &Facts,
        size: Vec2,
        act: impl Fn(Spot, Stay) -> Placed,
    ) -> Option<(Placed, Sheet)> {
        let sheet = line?.sheet;
        let (stay, spot) = self.blocking.find(
            verse?,
            sheet.block(size.y),
            facts,
        )?;
        Some((act(spot, stay), sheet))
    }
}

fn seconds(ms: i64) -> f32 {
    ms as f32 / 1_000.0
}
