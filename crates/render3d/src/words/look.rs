//! 界面说字和封面摆在哪,这里换算成着色器要的数:排版的尺寸、浓度图的左上角、
//! 字背后是封面的哪一片,以及一句什么时候显出来。纯计算。

use bevy::math::{Rect, UVec2, Vec2, Vec4};
use bevy::render::render_resource::ShaderType;

use super::casting::{Clearing, GRID};
use super::motion::Motion;
use super::script::{FLY, LAG, SPAN};
use super::turnover::Turnover;
use super::type_setting::TypeSpec;
use crate::seam::{WordStage, WordsFrame, drawable_side};

/// 字背后那片的边缘参差多少,单位是封面边长。
const RAGGED: f32 = 0.17;
/// 那片的中线按封面边长的这么多分之一取整:差一点点的几句共用同一份取用次序。
const CLEARING_STEPS: f32 = 20.0;
/// 光晕的明度门槛,与每一步隔几个像素。
const GLOW_CUT: f32 = 0.5;
const GLOW_STRIDE: f32 = 1.3;

/// 与 `words.wgsl` 的 `struct Words` 逐字段对应。
#[derive(Clone, Copy, Default, ShaderType)]
pub(crate) struct Uniforms {
    canvas: Vec2,
    centre: Vec2,
    turn: Vec2,
    half_side: f32,
    grid: f32,
    time: f32,
    since: f32,
    span: f32,
    fly: f32,
    lag: f32,
    presence: f32,
    swap: f32,
    scatter: f32,
    energy: f32,
    hush: f32,
    band: f32,
    ages: Vec4,
    strengths: Vec4,
    spot: [Vec4; 2],
    ink: [Vec4; 2],
    show: [Vec4; 2],
    stride: Vec2,
    cut: f32,
}

impl Uniforms {
    /// 光晕横竖两趟用的。`field` 是那两张纹理的宽高;横着的那趟只取亮的部分。
    pub(crate) fn glow(field: Vec2) -> [Self; 2] {
        let step = Vec2::splat(GLOW_STRIDE) / field;
        [
            Self {
                stride: Vec2::new(step.x, 0.0),
                cut: GLOW_CUT,
                ..Self::default()
            },
            Self {
                stride: Vec2::new(0.0, step.y),
                ..Self::default()
            },
        ]
    }

    /// 封面这一层:摆在哪、朝哪、换到几成、鼓点。字的那几项由 [`Self::write`] 补。
    pub(crate) fn cover<T>(
        room: &Room,
        motion: &Motion,
        turnover: &Turnover<T>,
    ) -> Self {
        let [a, b, c] = motion.kicks();
        Self {
            canvas: room.canvas,
            centre: room.centre,
            turn: motion.turn().into(),
            half_side: room.side,
            grid: GRID as f32,
            time: motion.clock(),
            span: SPAN,
            fly: FLY,
            lag: LAG,
            swap: turnover.swap(),
            scatter: turnover.scatter(),
            energy: motion.energy(),
            ages: Vec4::new(a.age, b.age, c.age, 0.0),
            strengths: Vec4::new(
                a.strength, b.strength, c.strength, 0.0,
            ),
            ..Self::default()
        }
    }

    /// 补上字的那几项:从 `lines[0]` 飞向 `lines[1]`,`None` 是封面,已经走了 `since` 秒。
    pub(crate) fn write(
        &mut self,
        room: &Room,
        lines: [Option<&Sheet>; 2],
        since: f32,
    ) {
        let shows =
            [Show::leaving(since), Show::coming(since)];
        for (i, line) in lines.into_iter().enumerate() {
            let Some(sheet) = line else { continue };
            let at = room.origin(sheet);
            self.spot[i] = Vec4::new(
                at.x,
                at.y,
                sheet.size.x,
                sheet.size.y,
            );
            self.ink[i] = Vec4::new(
                sheet.ink.min.x,
                sheet.ink.max.x,
                sheet.em,
                sheet.dot,
            );
            self.show[i] = shows[i].faded(room.presence);
        }
        let [was, now] = lines;
        let [before, after] = lines.map(|line| {
            line.map_or(0.0, |_| room.presence)
        });
        self.presence = room.presence;
        self.since = since;
        self.hush = before
            + (after - before) * smooth(0.0, 1.2, since);
        self.band = now
            .or(was)
            .map_or(0.0, |sheet| room.band(sheet));
    }
}

/// 一句排好之后的尺寸,都是浓度图里的像素。
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Sheet {
    /// 浓度图的宽高。
    pub size: Vec2,
    /// 第一行的中线。
    pub first_line_y: f32,
    /// 原文墨迹的包围盒。
    pub ink: Rect,
    /// 原文字号。
    pub em: f32,
    /// 一颗粒子该多大。
    pub dot: f32,
}

/// 这一帧的画布与上面两样东西的摆法。长度的单位是半个窗高,原点在窗口中心,y 朝上。
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Room {
    canvas: Vec2,
    centre: Vec2,
    /// 封面的半边长,也就是以窗高为单位的边长。
    side: f32,
    words: WordStage,
    presence: f32,
}

impl Room {
    /// `size` 是画布的像素尺寸,不为 0。
    pub(crate) fn new(
        frame: &WordsFrame<'_>,
        size: (u32, u32),
    ) -> Self {
        let canvas = UVec2::from(size).as_vec2();
        let axis = frame.placement.axis();
        let aspect = canvas.x / canvas.y;
        let presence = frame.words.presence;
        Self {
            canvas,
            centre: Vec2::new(
                (axis.x * 2.0 - 1.0) * aspect,
                1.0 - axis.y * 2.0,
            ),
            side: drawable_side(frame.placement.side),
            words: frame.words,
            presence: if presence.is_finite() {
                presence.clamp(0.0, 1.0)
            } else {
                0.0
            },
        }
    }

    /// 照什么尺寸排版。字收起来了、或界面还没量出尺寸时是 `None`,这一帧就没有字。
    ///
    /// 取整到像素:界面那边的浮点抖一下不值得重排。
    pub(crate) fn spec(&self) -> Option<TypeSpec> {
        let spec = TypeSpec {
            width_px: (self.words.width * self.canvas.x)
                .round(),
            size_px: (self.words.size * self.canvas.y)
                .round(),
            gloss_px: (self.words.gloss_size
                * self.canvas.y)
                .round(),
        };
        let shown = self.presence > 0.0
            && self.words.line_y.is_finite()
            && spec.width_px >= 1.0
            && spec.size_px >= 1.0;
        shown.then_some(spec)
    }

    /// 浓度图的左上角落在画布的哪个像素。左右居中,第一行的中线对到界面说的地方。
    /// 取整:实字一个像素对一个像素地贴上去才不糊。
    fn origin(&self, sheet: &Sheet) -> Vec2 {
        Vec2::new(
            (self.canvas.x - sheet.size.x) / 2.0,
            self.words.line_y * self.canvas.y
                - sheet.first_line_y,
        )
        .round()
    }

    /// 整块字(连译文)的中线,相对封面中心。
    fn band(&self, sheet: &Sheet) -> f32 {
        let middle =
            self.origin(sheet).y + sheet.size.y / 2.0;
        1.0 - 2.0 * middle / self.canvas.y - self.centre.y
    }

    /// 字背后是封面的哪一片。
    pub(crate) fn clearing(
        &self,
        sheet: &Sheet,
    ) -> Clearing {
        let centre =
            0.5 - self.band(sheet) / (2.0 * self.side);
        Clearing {
            centre: (centre * CLEARING_STEPS).round()
                / CLEARING_STEPS,
            spread: RAGGED,
        }
    }
}

/// 一句的实字显到什么程度。
#[derive(Clone, Copy, Debug, PartialEq)]
struct Show {
    /// 从左到右写到第几成;超过 1 之后最右边那个字才全显出来。
    along: f32,
    words: f32,
    gloss: f32,
}

impl Show {
    /// 粒子到齐了,清楚的字才跟着从左往右显出来,译文随后淡入。
    fn coming(since: f32) -> Self {
        Self {
            along: (since - FLY * 0.82) / SPAN,
            words: 1.0,
            gloss: 0.8 * smooth(0.9, 1.7, since),
        }
    }

    /// 粒子一动身,实字与译文就一起淡掉。
    fn leaving(since: f32) -> Self {
        let left = 1.0 - smooth(0.0, 0.2, since);
        Self {
            along: 2.0,
            words: left,
            gloss: 0.8 * left,
        }
    }

    /// 字收起来的路上,实字先淡掉,粒子才好散开。
    fn faded(self, presence: f32) -> Vec4 {
        let clear = smooth(0.6, 1.0, presence);
        Vec4::new(
            self.along,
            self.words * clear,
            self.gloss * clear,
            0.0,
        )
    }
}

fn smooth(from: f32, to: f32, x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[cfg(test)]
mod tests;
