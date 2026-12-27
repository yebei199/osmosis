//! 把歌词画进场景的几个效果(化字、走进封面)共用的部分:此刻唱哪句(`script`)、
//! 一句怎么排(`type_setting`)、备好哪几句(`shelf`)。

pub(crate) mod script;
pub(crate) mod shelf;
pub(crate) mod type_setting;

use bevy::math::Vec2;

use crate::seam::WordStage;
use type_setting::TypeSpec;

/// 字此刻有多显,`0..=1`。界面还没量出来的坏值当没有字。
pub(crate) fn presence(stage: &WordStage) -> f32 {
    share(stage.presence)
}

/// 界面报来的一个几成,收进 `0..=1`;非有限的坏值当 0。
pub(crate) fn share(value: f32) -> f32 {
    if value.is_finite() {
        value.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// 照什么尺寸排版。字收起来了、或界面还没量出尺寸时是 `None`,这一帧就没有字。
///
/// 取整到像素:界面那边的浮点抖一下不值得重排。
pub(crate) fn type_spec(
    stage: &WordStage,
    canvas: Vec2,
) -> Option<TypeSpec> {
    let spec = TypeSpec {
        width_px: (stage.width * canvas.x).round(),
        size_px: (stage.size * canvas.y).round(),
        gloss_px: (stage.gloss_size * canvas.y).round(),
    };
    let shown = presence(stage) > 0.0
        && stage.line_y.is_finite()
        && spec.width_px >= 1.0
        && spec.size_px >= 1.0;
    shown.then_some(spec)
}
