//! 一句字站在布景的哪儿、怎么上场、怎么离场。纯计算。
//! 长度的单位是半个窗高,原点在窗口中心,y 朝上;远近 0 最远、1 最近。

use bevy::math::Vec2;

use super::camera::{LEAD, Pose};
use super::layers::Facts;
use crate::curve::smoothstep;
use crate::lyric::script;
use crate::seam::WordStage;

/// 浮上来要多久,唱过的字用多久从身边掠过去,秒。
const COME: f32 = 0.7;
const PASS: f32 = 0.62;
/// 上一句先走这么一点,秒。
const YIELD: f32 = 0.06;
/// 一句从头唱到尾慢慢大这么多。
const SWELL: f32 = 0.035;
/// 站在所有东西前面。
const FRONT: f32 = 1.05;
/// 挡住这么多以上就读不清,换到最前面站。
const TOO_HIDDEN: f32 = 0.18;
/// 左右至多占窗口宽的这么多。
const ROOM_ACROSS: f32 = 0.92;
/// 上下每隔这么远试一个地方。
const TRY_STEP: f32 = 0.05;
/// 界面没给上下界时用的。
const DEFAULT_SPAN: [f32; 2] = [0.1, 0.81];

/// 字能站的上下界,上在前。
pub(super) fn span(stage: &WordStage) -> [f32; 2] {
    let given = [stage.top, stage.bottom];
    let usable = (0.0..1.0).contains(&given[0])
        && given[1] > given[0];
    let [top, bottom] = if usable && given[1] <= 1.0 {
        given
    } else {
        DEFAULT_SPAN
    };
    [1.0 - 2.0 * top, 1.0 - 2.0 * bottom]
}

/// 一句字占多大:原文的半宽半高,与原文下面译文那截有多高。
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Block {
    pub half: Vec2,
    pub low: f32,
}

/// 字站的地方:原文正中在哪,站在多近。
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Spot {
    pub at: Vec2,
    pub deep: f32,
}

/// 挑地方时要看的。
pub(super) struct Set<'a> {
    pub facts: &'a Facts,
    /// 唱到这句中间时镜头的样子。
    pub pose: Pose,
    pub aspect: f32,
    pub span: [f32; 2],
}

impl Set<'_> {
    /// 挑前景挡得少的地方站,又别紧挨着上一句(`before` 是它的高低)。
    /// 哪儿都挡得多、或者封面分不出远近,就站到最前面。
    pub(super) fn spot(
        &self,
        block: Block,
        before: Option<f32>,
    ) -> Spot {
        let best = self
            .tries(block)
            .map(|at| (at, self.hidden(at, block.half)))
            .min_by(|a, b| {
                let score = |(at, hidden): &(Vec2, f32)| {
                    unease(
                        *at,
                        self.aside(at.x, block),
                        *hidden,
                        before,
                    )
                };
                score(a).total_cmp(&score(b))
            });
        match best {
            Some((at, hidden))
                if self.facts.solid
                    && hidden <= TOO_HIDDEN =>
            {
                Spot {
                    at,
                    deep: self.facts.line,
                }
            }
            _ => self.front(block, before),
        }
    }

    /// 从中间往两边、从上往下试。
    fn tries(
        &self,
        block: Block,
    ) -> impl Iterator<Item = Vec2> {
        let slack = self.slack(block);
        let [low, high] = self.heights(block);
        let rows =
            ((high - low) / TRY_STEP).max(-1.0) + 1.0;
        [0.0, -0.5, 0.5, -1.0, 1.0].into_iter().flat_map(
            move |side| {
                (0..rows as usize).map(move |row| {
                    Vec2::new(
                        side * slack,
                        high - row as f32 * TRY_STEP,
                    )
                })
            },
        )
    }

    fn slack(&self, block: Block) -> f32 {
        (self.aspect * ROOM_ACROSS - block.half.x).max(0.0)
    }

    /// 往旁边偏了几成。
    fn aside(&self, x: f32, block: Block) -> f32 {
        x.abs() / self.slack(block).max(1e-6)
    }

    /// 原文正中最低、最高能到哪。
    fn heights(&self, block: Block) -> [f32; 2] {
        let [top, bottom] = self.span;
        [
            bottom + block.half.y + block.low,
            top - block.half.y,
        ]
    }

    /// 在这儿会被前景挡住几成。
    fn hidden(&self, at: Vec2, half: Vec2) -> f32 {
        let uv = |at: Vec2| {
            let q = self.pose.through(at, self.facts.line);
            Vec2::new(q.x, -q.y) * 0.5 + 0.5
        };
        let corner = Vec2::new(half.x, -half.y);
        self.facts
            .blocked
            .share(uv(at - corner), uv(at + corner))
    }

    /// 最前面:左右居中,与上一句一高一低。
    fn front(
        &self,
        block: Block,
        before: Option<f32>,
    ) -> Spot {
        let wanted: f32 = match before {
            Some(y) if y > -0.1 => -0.24,
            _ => 0.1,
        };
        let [low, high] = self.heights(block);
        // 放不下时宁可压到播放条,不顶到歌名。
        Spot {
            at: Vec2::new(0.0, wanted.max(low).min(high)),
            deep: FRONT,
        }
    }
}

/// 站在这儿有多别扭,越小越好。被人物略微挡住一点最像站在景里;挡多了读不清。
fn unease(
    at: Vec2,
    aside: f32,
    hidden: f32,
    before: Option<f32>,
) -> f32 {
    let cover = if hidden > 0.12 {
        (hidden - 0.12) * 9.0
    } else {
        (0.06 - hidden.min(0.06)) * 1.5
    };
    let crowded = before.map_or(0.0, |y| {
        (0.34 - (at.y - y).abs()).max(0.0) * 0.9
    });
    cover + at.y.abs() * 0.1 + aside * 0.06 + crowded
}

/// 一句此刻画成什么样。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Placed {
    pub at: Vec2,
    pub scale: f32,
    /// 0 是看不见。
    pub ink: f32,
    pub deep: f32,
    /// 让身后的景暗下去几成。
    pub hush: f32,
}

/// 从远处浮上来。换场走了 `since` 秒,这一句唱到了几成 `along`。
pub(super) fn coming(
    spot: Spot,
    since: f32,
    along: f32,
) -> Placed {
    let late = script::LEAD - LEAD;
    let come = smoothstep(late, late + COME, since);
    let near = |from: f32| from + (1.0 - from) * come;
    Placed {
        at: spot.at * near(0.8),
        scale: near(0.72) + SWELL * along.clamp(0.0, 1.0),
        ink: come.powf(1.5),
        deep: spot.deep * near(0.4),
        hush: come,
    }
}

/// 唱过了,越来越大,从身边掠过去。
pub(super) fn leaving(spot: Spot, since: f32) -> Placed {
    let late = script::LEAD - LEAD - YIELD;
    let gone = ((since - late) / PASS).clamp(0.0, 1.0);
    let rush = gone * gone * 1.9;
    Placed {
        at: spot.at * (1.0 + rush),
        scale: 1.0 + SWELL + rush,
        ink: (1.0 - gone).powf(1.7),
        deep: spot.deep
            + (1.1 - spot.deep) * (gone * 2.2).min(1.0),
        hush: 1.0 - gone,
    }
}

#[cfg(test)]
mod tests;
