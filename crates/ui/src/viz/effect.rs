//! 播放页效果的选择:化字(默认)、封面实物、声音地形。
//!
//! 选择在界面上即时生效 —— `.slint` 点下去就改 `Viz.viz-effect`,渲染循环下一帧把它
//! 交给 render3d —— 这里只管「记住」:启动时从 `api::settings` 恢复,选了就落盘。
//! 跟着设备走,与主题、动态效果同一份文件。
//!
//! 编号是界面那一侧的顺序(`viz-effect-names`),落盘写的是名字([`PlayEffect`]),
//! 两者的对照只在这一处。

use api::settings::{self, PlayEffect, Settings};
use slint::ComponentHandle;

use crate::{MainWindow, Viz};

/// 化字的编号。渲染循环要认得它:只有它把歌词画进场景。
pub(crate) const WORDS: i32 = 0;

/// 恢复上次的选择,接上「选了一档」的落盘。
pub(crate) fn bind(ui: &MainWindow) {
    let viz = ui.global::<Viz>();
    viz.set_viz_effect(index_of(
        settings::load().play_effect,
    ));
    viz.on_viz_effect_chosen(|index| {
        settings::save(&Settings {
            play_effect: effect_at(index),
            ..settings::load()
        });
    });
}

/// 效果 → 界面上的编号。
fn index_of(effect: PlayEffect) -> i32 {
    match effect {
        PlayEffect::Words => WORDS,
        PlayEffect::Object => 1,
        PlayEffect::Terrain => 2,
    }
}

/// 界面上的编号 → 效果。越界落默认(化字),与 render3d 的兜底一致。
fn effect_at(index: i32) -> PlayEffect {
    match index {
        1 => PlayEffect::Object,
        2 => PlayEffect::Terrain,
        _ => PlayEffect::Words,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 两个方向互为反函数 —— 存进去的是哪一档,读出来就落在哪一档上。
    #[test]
    fn every_effect_round_trips_through_its_index() {
        for effect in [
            PlayEffect::Words,
            PlayEffect::Object,
            PlayEffect::Terrain,
        ] {
            assert_eq!(effect_at(index_of(effect)), effect);
        }
    }

    /// 默认效果排在第 0 位:`.slint` 的 `viz-effect` 初值是 0。
    #[test]
    fn the_default_effect_is_index_zero() {
        assert_eq!(index_of(PlayEffect::default()), 0);
    }

    /// 越界的编号落默认,不存一个不存在的效果。
    #[test]
    fn an_out_of_range_index_saves_the_default() {
        for index in [-1, 3, 99] {
            assert_eq!(effect_at(index), PlayEffect::Words);
        }
    }
}
