//! 界面说字和封面摆在哪,这里换算成着色器要的数:排版的尺寸、三句各自的浓度图摆在哪、
//! 多大、多浓,以及场景此刻的样子。纯计算。

use bevy::math::{UVec2, Vec2, Vec4};
use bevy::render::render_resource::ShaderType;

use super::casting::GRID;
use super::cloud::{CRESTS, Shape};
use crate::curve::smoothstep;
use crate::lyric;
use crate::lyric::script::{FLY, LAG, SPAN};
use crate::lyric::type_setting::TypeSpec;
use crate::motion::Motion;
use crate::score::{POURS, Pulse, Sand};
use crate::seam::{WordStage, WordsFrame, drawable_side};
use crate::turnover::Turnover;

/// 进了新段落镜头切近,封面放大到几倍。
const CLOSER: f32 = 1.17;
/// 场景转的幅度是封面实物那一套的几成:有了真实远近,原样转过头。
const TURN: f32 = 0.65;
/// 挂着的下一句是当前句的几倍大。
const SMALL: f32 = 0.6;
/// 当前句还没点亮的字、挂着的下一句各多亮。
const UNLIT: f32 = 0.62;
const HUNG: f32 = 0.68;
/// 字背后压暗那一带的中线,在当前句第一行下面几个窗高。
const BELOW: f32 = 0.09;
/// 当前句的底边离下一句第一行的中线至少几个字号。
const CLEAR: f32 = 0.5;
/// 下一句出现时从下方几个窗高处浮上来。
const RISE: f32 = 0.05;
/// 两级光晕各自每一步隔几个像素,与第一级的明度门槛。
const NEAR_STRIDE: f32 = 1.3;
const FAR_STRIDE: f32 = 1.5;
const GLOW_CUT: f32 = 0.35;

/// 备选的几处沙从哪儿滑下来。`Default` 只给到三十二个的数组,所以包一层。
#[derive(Clone, Copy, ShaderType)]
struct Crests {
    spots: [Vec4; CRESTS],
}

impl Default for Crests {
    fn default() -> Self {
        Self {
            spots: [Vec4::ZERO; CRESTS],
        }
    }
}

/// 此刻跟着拍子的那几样。
#[derive(Clone, Copy, Default)]
pub(crate) struct Moves {
    pub pulse: Pulse,
    pub sands: [Sand; POURS],
    /// 镜头切近了。
    pub close: bool,
}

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
    fly: f32,
    span: f32,
    lag: f32,
    risen: f32,
    open: f32,
    swap: f32,
    scatter: f32,
    whirl: f32,
    energy: f32,
    hush: f32,
    band: f32,
    seed: u32,
    pulse: Vec4,
    core: Vec4,
    wind: Vec2,
    pours: [Vec4; POURS],
    crests: Crests,
    place: [Vec4; 3],
    sheet: [Vec4; 3],
    ink: [Vec4; 3],
    stride: Vec2,
    cut: f32,
}

impl Uniforms {
    /// 四趟模糊用的:第一级横、竖,第二级横、竖。两个参数是两级纹理的宽高。
    pub(crate) fn glow(
        quarter: Vec2,
        sixteenth: Vec2,
    ) -> [Self; 4] {
        let pass = |stride, cut| Self {
            stride,
            cut,
            ..Self::default()
        };
        let near = Vec2::splat(NEAR_STRIDE) / quarter;
        let far = Vec2::splat(FAR_STRIDE) / sixteenth;
        [
            pass(Vec2::new(near.x, 0.0), GLOW_CUT),
            pass(Vec2::new(0.0, near.y), 0.0),
            pass(Vec2::new(far.x, 0.0), 0.0),
            pass(Vec2::new(0.0, far.y), 0.0),
        ]
    }

    /// 封面这一层:摆在哪、朝哪、换到几成。
    pub(crate) fn cover<T>(
        room: &Room,
        motion: &Motion,
        turnover: &Turnover<T>,
    ) -> Self {
        // 没有封面可拼:一直是旋开的星系。
        let scatter = match turnover.sides() {
            [None, None] => 1.0,
            _ => turnover.scatter(),
        };
        Self {
            canvas: room.canvas,
            centre: room.centre,
            turn: Vec2::from(motion.turn()) * TURN,
            half_side: room.side,
            grid: GRID as f32,
            time: motion.clock(),
            fly: FLY,
            span: SPAN,
            lag: LAG,
            open: room.open,
            swap: turnover.swap(),
            scatter,
            energy: motion.energy(),
            ..Self::default()
        }
    }

    /// 场景此刻的样子。远近与旋开都跟着铺开的程度收:收成一张封面时是平的、不转。
    pub(crate) fn scenery(
        &mut self,
        risen: f32,
        whirl: f32,
        seed: u32,
    ) {
        self.risen = risen * self.open;
        self.whirl = whirl * self.open;
        self.seed = seed;
    }

    /// 跟着拍子的那几样落到这张封面上。在 [`Self::scenery`] 之后:立起来几成,镜头就切近几成。
    pub(crate) fn dance(
        &mut self,
        moves: &Moves,
        shape: &Shape,
    ) {
        let Pulse { beats, power, fall } = moves.pulse;
        self.pulse = Vec4::new(beats, power, fall, 0.0);
        self.core = shape.core.extend(0.0);
        self.wind = shape.wind;
        self.crests.spots = shape.crests;
        self.pours = moves.sands.map(|sand| {
            Vec4::new(
                sand.age,
                sand.much,
                sand.nth as f32,
                0.0,
            )
        });
        if moves.close {
            let side = self.half_side
                * (1.0 + (CLOSER - 1.0) * self.risen);
            // 亮的那一处留在原地,别的往四周放大。
            self.centre +=
                shape.heart * (self.half_side - side);
            self.half_side = side;
        }
    }

    /// 字的那几项。`lines` 是离场的、当前的、下一句;换场走了 `since` 秒,
    /// 下一句挂出来 `shown` 成。没有的那一句各项是 0。
    pub(crate) fn write(
        &mut self,
        room: &Room,
        lines: [Option<&Sheet>; 3],
        since: f32,
        shown: f32,
    ) {
        let [was, now, _] = lines.map(|line| {
            line.map_or(0.0, |_| room.presence)
        });
        self.since = since;
        self.hush =
            was + (now - was) * smoothstep(0.0, 1.2, since);
        self.band = room.band();

        let poses = room.stand(lines, since, shown);
        // 字收起来的路上实字先淡掉。
        let clear = smoothstep(0.6, 1.0, room.presence);
        for (i, (line, pose)) in
            lines.into_iter().zip(poses).enumerate()
        {
            let Some(sheet) = line else { continue };
            let at = room.origin(sheet, &pose);
            self.place[i] = Vec4::new(
                at.x,
                at.y,
                pose.scale,
                pose.alpha * clear,
            );
            self.sheet[i] = Vec4::new(
                sheet.size.x,
                sheet.size.y,
                sheet.ink[0],
                sheet.ink[1],
            );
            self.ink[i] = Vec4::new(
                sheet.em, pose.lit, pose.unlit, 0.0,
            );
        }
    }
}

/// 一首歌一个种子:封面像素的 FNV-1a,取低 16 位。
pub(crate) fn seed_of(rgba: &[u8]) -> u32 {
    let hash =
        rgba.iter().fold(0x811C_9DC5_u32, |hash, byte| {
            (hash ^ u32::from(*byte))
                .wrapping_mul(0x0100_0193)
        });
    hash & 0xFFFF
}

/// 一句排好之后的尺寸,都是浓度图里的像素。
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Sheet {
    /// 浓度图的宽高。
    pub size: Vec2,
    /// 第一行的中线。
    pub first_line_y: f32,
    /// 原文墨迹的左右缘。
    pub ink: [f32; 2],
    /// 原文字号。
    pub em: f32,
}

/// 一句此刻摆成什么样。
#[derive(Clone, Copy, Debug)]
struct Pose {
    /// 第一行的中线在画布哪一行像素。
    middle: f32,
    scale: f32,
    alpha: f32,
    /// 点亮到第几成;没点亮的多亮。
    lit: f32,
    unlit: f32,
}

/// 这一帧的画布与界面说的摆法。
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Room {
    canvas: Vec2,
    /// 封面中心离窗口中心多远,单位是半个窗高,y 朝上。
    centre: Vec2,
    /// 封面的半边长(半个窗高为单位),也就是以窗高为单位的边长。
    side: f32,
    words: WordStage,
    presence: f32,
    open: f32,
}

impl Room {
    /// `size` 是画布的像素尺寸,不为 0。
    pub(crate) fn new(
        frame: &WordsFrame<'_>,
        size: (u32, u32),
    ) -> Self {
        let canvas = UVec2::from(size).as_vec2();
        Self {
            canvas,
            centre: frame
                .placement
                .centre(canvas.x / canvas.y),
            side: drawable_side(frame.placement.side),
            words: frame.words,
            presence: lyric::presence(&frame.words),
            open: lyric::share(frame.words.open),
        }
    }

    /// 照什么尺寸排版,见 [`lyric::type_spec`]。
    pub(crate) fn spec(&self) -> Option<TypeSpec> {
        lyric::type_spec(&self.words, self.canvas)
    }

    /// 离场的原地淡掉;当前句从挂着的位置和大小移到自己的位置,再从左往右点亮;
    /// 下一句浮在当前句下面。
    fn stand(
        &self,
        [was, now, _]: [Option<&Sheet>; 3],
        since: f32,
        shown: f32,
    ) -> [Pose; 3] {
        let moved = smoothstep(0.1, 0.6, since);
        let hung = self.hung();
        let to = self.stands(now);
        [
            Pose {
                middle: self.stands(was),
                scale: 1.0,
                alpha: 1.0 - smoothstep(0.1, 0.35, since),
                lit: 1.0,
                unlit: 1.0,
            },
            Pose {
                middle: hung + (to - hung) * moved,
                scale: SMALL + (1.0 - SMALL) * moved,
                alpha: 1.0,
                lit: smoothstep(0.35, 1.15, since),
                unlit: UNLIT,
            },
            Pose {
                middle: hung
                    + RISE * self.canvas.y * (1.0 - shown),
                scale: SMALL,
                // 收成一张封面时不挂下一句。
                alpha: shown * self.open,
                lit: 0.0,
                unlit: HUNG,
            },
        ]
    }

    /// 下一句挂在画布哪一行像素。界面还没量出来时在窗底。
    fn hung(&self) -> f32 {
        if self.words.next_y.is_finite() {
            self.words.next_y * self.canvas.y
        } else {
            self.canvas.y
        }
    }

    /// 当前句第一行的中线在画布哪一行像素。原文有两行的往上让,底边不碰挂着的下一句。
    fn stands(&self, sheet: Option<&Sheet>) -> f32 {
        let line = self.words.line_y * self.canvas.y;
        sheet.map_or(line, |sheet| {
            let below = sheet.size.y - sheet.first_line_y;
            line.min(self.hung() - CLEAR * sheet.em - below)
        })
    }

    /// 浓度图的左上角落在画布的哪个像素,左右居中。原大的取整:实字一个像素对一个像素地
    /// 贴上去才不糊;缩着、移着的不取整,否则一跳一跳。
    fn origin(&self, sheet: &Sheet, pose: &Pose) -> Vec2 {
        let at = Vec2::new(
            (self.canvas.x - sheet.size.x * pose.scale)
                / 2.0,
            pose.middle - sheet.first_line_y * pose.scale,
        );
        if pose.scale >= 1.0 { at.round() } else { at }
    }

    /// 字背后压暗那一带的中线:半个窗高为单位,原点在窗口中心,y 朝上。
    fn band(&self) -> f32 {
        let line = self.words.line_y;
        if line.is_finite() {
            1.0 - 2.0 * (line + BELOW)
        } else {
            0.0
        }
    }
}

#[cfg(test)]
mod tests;
