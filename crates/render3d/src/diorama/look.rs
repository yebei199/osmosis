//! 镜头、布景与两句字此刻的样子,换算成着色器要的数。纯计算。

use bevy::math::{Vec2, Vec4};
use bevy::render::render_resource::ShaderType;

use super::camera::Pose;
use super::layers::Facts;
use super::lettering::Sheet;
use super::staging::Placed;
use crate::motion::{Kick, Motion};

/// 镜头自己晃的幅度与快慢(弧度每秒):左右、上下。
const SWAY: [(f32, f32); 2] =
    [(0.075, 0.37), (0.035, 0.29)];
/// 看着整张封面时、走进去之后,晃的幅度各乘多少。
const SWAY_SHARE: [f32; 2] = [0.8, 0.62];
/// 拖出来的一弧度合镜头挪多远。
const PULL: f32 = 0.28;
/// 一下鼓把镜头往里顶多远,多快收回去(1/秒)。
const THUMP: f32 = 0.012;
const THUMP_FADE: f32 = 7.0;
/// 尘埃多亮。
const DUST: f32 = 0.7;
/// 换封面时旧的一边淡掉一边退远这么多。
const RECEDE: f32 = 0.12;
/// 字站在最前面时,身后从多近起暗下去。
const FRONT_HUSH: f32 = 0.75;

/// 与 `diorama.wgsl` 的 `struct Diorama` 逐字段对应。
#[derive(Clone, Copy, Debug, Default, ShaderType)]
pub(super) struct Uniforms {
    canvas: Vec2,
    centre: Vec2,
    focus: Vec2,
    sway: Vec2,
    half_side: f32,
    push: f32,
    inside: f32,
    shown: f32,
    dim: f32,
    dim_from: f32,
    time: f32,
    dust: f32,
    energy: f32,
    place: [Vec4; 2],
    sheet: [Vec4; 2],
    /// 两句各站多近,字号各多大(像素)。
    lines: Vec4,
}

impl Uniforms {
    /// 布景这一层。`fold` 是换封面收起来几成。字由 [`Self::write`] 补。
    pub(super) fn set(
        canvas: Vec2,
        pose: &Pose,
        motion: &Motion,
        facts: &Facts,
        fold: f32,
    ) -> Self {
        let inside = pose.walk.inside;
        let shown = 1.0 - fold;
        Self {
            canvas,
            centre: pose.centre,
            focus: pose.focus,
            sway: sway(motion, inside),
            half_side: pose.half * (1.0 - RECEDE * fold),
            push: pose.walk.push
                + thump(&motion.kicks()) * inside,
            inside,
            shown,
            dim: 1.0,
            dim_from: facts.line,
            time: motion.clock(),
            dust: DUST * inside * shown,
            energy: motion.energy(),
            ..Self::default()
        }
    }

    /// 补上离场的与上场的两句,没有的是 `None`。`presence` 是字有多显,`bright` 是背景多亮。
    pub(super) fn write(
        &mut self,
        lines: [Option<(Placed, Sheet)>; 2],
        presence: f32,
        bright: f32,
    ) {
        let mut hush = 0.0_f32;
        for (i, line) in lines.into_iter().enumerate() {
            let Some((placed, sheet)) = line else {
                continue;
            };
            self.place[i] = Vec4::new(
                placed.at.x,
                placed.at.y,
                placed.scale,
                placed.ink * presence,
            );
            let anchor = sheet.words.center();
            self.sheet[i] = Vec4::new(
                anchor.x,
                anchor.y,
                sheet.size.x,
                sheet.size.y,
            );
            self.lines[i] = placed.deep;
            self.lines[i + 2] = sheet.em;
            hush = hush.max(placed.hush * presence);
            if placed.deep > 1.0 {
                self.dim_from = FRONT_HUSH;
            }
        }
        // 背景越亮压得越暗,字才读得清。
        let dark =
            (0.3 / bright.max(0.01)).clamp(0.34, 0.8);
        self.dim = 1.0 + (dark - 1.0) * hush;
    }
}

/// 镜头晃到哪:自己晃的叠上拖出来的。
fn sway(motion: &Motion, inside: f32) -> Vec2 {
    let [x, y] = SWAY.map(|(reach, pace)| {
        reach * (motion.clock() * pace).sin()
    });
    let (yaw, pitch) = motion.pulled();
    let [outside, within] = SWAY_SHARE;
    Vec2::new(x + yaw * PULL, y - pitch * PULL)
        * (outside + (within - outside) * inside)
}

/// 几下鼓合起来把镜头往里顶多远。
fn thump(kicks: &[Kick]) -> f32 {
    let one = |kick: &Kick| {
        kick.strength * (-kick.age * THUMP_FADE).exp()
    };
    kicks.iter().map(one).sum::<f32>().min(1.0) * THUMP
}

#[cfg(test)]
mod tests;
