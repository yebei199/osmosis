//! 界面说太阳摆在哪、封面是什么颜色、鼓点过去了多久,这里换算成着色器要的数。纯计算。

use bevy::color::{ColorToComponents, Mix, Oklaba, Srgba};
use bevy::math::{UVec2, Vec2, Vec4};
use bevy::render::render_resource::ShaderType;

use super::relief::{BEND, REACH, TOP};
use super::strata::{STRIDE, Strata};
use crate::flow::stain::Stain;
use crate::motion::{Kick, Motion};
use crate::seam::{Placement, drawable_side};
use crate::turnover::Turnover;

/// 地面最远到哪。
const FAR: f32 = 18.0;
/// 地面分几条带子;从第几条起一行切成两条:近处一行占的像素多。
pub(super) const STRIPS: u32 = 125;
const DENSE: u32 = 61;
/// 地平线在太阳圆心往下多少个半径(直径的 0.18)。
const HORIZON: f32 = 0.36;
/// 拖出来的偏转有几成给镜头。转多了会看见地面的边。
const LEAN: f32 = 0.3;
/// 一下鼓过去几秒时太阳胀到最大。
const SWELL_SECS: f32 = 0.06;
/// 窗口的宽高比到这儿,山就不用往中间收了;再窄也至少留着这么宽。
const ROOMY: f32 = 1.6;
const TIGHTEST: f32 = 0.5;

/// 一样东西用哪个颜色:取封面的哪个代表色、明度、彩度最多到多少。
struct Ink {
    source: Source,
    lightness: f32,
    most: f32,
}

enum Source {
    Shadow,
    Main,
    /// 其余几个里与主色差得最远的。
    Accent,
}

const fn ink(
    source: Source,
    lightness: f32,
    most: f32,
) -> Ink {
    Ink {
        source,
        lightness,
        most,
    }
}

/// 岩石、低处的线、坡上的线、山脊的线、太阳的光。
const INKS: [Ink; 5] = [
    ink(Source::Shadow, 0.20, 0.06),
    ink(Source::Main, 0.50, 0.13),
    ink(Source::Main, 0.70, 0.13),
    ink(Source::Accent, 0.90, 0.12),
    ink(Source::Main, 0.82, 0.11),
];

/// 与 `terrain.wgsl` 的 `struct Terrain` 逐字段对应。
#[derive(Clone, Copy, Debug, ShaderType)]
pub(super) struct Uniforms {
    canvas: Vec2,
    centre: Vec2,
    turn: Vec2,
    radius: f32,
    sunk: f32,
    swell: f32,
    lit: f32,
    row: f32,
    since: f32,
    stride: f32,
    reach: f32,
    bend: f32,
    gather: f32,
    top: f32,
    energy: f32,
    dense: f32,
    horizon: f32,
    far: f32,
    ages: Vec4,
    strengths: Vec4,
    paint: [Vec4; 5],
}

impl Uniforms {
    /// `size` 是画布的像素尺寸,不为 0。`stains` 是换封面两头的颜色,`None` 是没有封面。
    pub(super) fn new<T>(
        placement: &Placement,
        size: (u32, u32),
        strata: &Strata,
        motion: &Motion,
        turnover: &Turnover<T>,
        stains: [Option<&Stain>; 2],
    ) -> Self {
        let canvas = UVec2::from(size).as_vec2();
        let aspect = canvas.x / canvas.y;
        let axis = placement.axis();
        let kicks = motion.kicks();
        let [a, b, c] = kicks;
        let covered = stains.iter().any(Option::is_some);
        Self {
            canvas,
            centre: Vec2::new(
                (axis.x * 2.0 - 1.0) * aspect,
                1.0 - axis.y * 2.0,
            ),
            turn: Vec2::from(motion.pulled()) * LEAN,
            // 长度以半个窗高为单位,直径以窗高为单位,数值正好相等。
            radius: drawable_side(placement.side),
            sunk: turnover.scatter(),
            swell: swell(&kicks),
            lit: if covered { 1.0 } else { 0.0 },
            row: strata.row() as f32,
            since: strata.since(),
            stride: STRIDE,
            reach: REACH,
            bend: BEND,
            gather: (aspect / ROOMY).clamp(TIGHTEST, 1.0),
            top: TOP,
            energy: motion.energy(),
            dense: DENSE as f32,
            horizon: HORIZON,
            far: FAR,
            ages: Vec4::new(a.age, b.age, c.age, 0.0),
            strengths: Vec4::new(
                a.strength, b.strength, c.strength, 0.0,
            ),
            paint: paint(stains, turnover.swap()),
        }
    }
}

/// 几下鼓合起来把太阳胀到几成:一下子鼓起来,慢一点收回去。
fn swell(kicks: &[Kick]) -> f32 {
    let one = |kick: &Kick| {
        let t = kick.age / SWELL_SECS;
        kick.strength * t * (1.0 - t).exp()
    };
    kicks.iter().map(one).sum::<f32>().min(1.2)
}

/// 从一张封面的颜色换到另一张,走到 `part`。
fn paint(
    stains: [Option<&Stain>; 2],
    part: f32,
) -> [Vec4; 5] {
    let [was, now] = stains.map(|stain| {
        stain.map_or_else(|| inks(&Stain::neutral()), inks)
    });
    std::array::from_fn(|i| {
        let mixed = was[i].mix(&now[i], part);
        Srgba::from(mixed)
            .to_vec4()
            .clamp(Vec4::ZERO, Vec4::ONE)
    })
}

/// 代表色只给色相与彩度,明暗由用在哪儿定:封面再暗,山脊也得亮得出来。
fn inks(stain: &Stain) -> [Oklaba; 5] {
    let [main, .., shadow] = stain.anchors;
    let far = |lab: &Oklaba| {
        (lab.a - main.a).hypot(lab.b - main.b)
    };
    let accent = stain.anchors[1..4]
        .iter()
        .max_by(|u, v| far(u).total_cmp(&far(v)))
        .copied()
        .unwrap_or(main);
    INKS.map(|ink| {
        let lab = match ink.source {
            Source::Shadow => shadow,
            Source::Main => main,
            Source::Accent => accent,
        };
        let chroma = lab.a.hypot(lab.b);
        let scale = ink.most / chroma.max(ink.most);
        Oklaba::lab(
            ink.lightness,
            lab.a * scale,
            lab.b * scale,
        )
    })
}

#[cfg(test)]
mod tests;
