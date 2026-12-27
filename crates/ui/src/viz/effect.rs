//! 播放页效果的选择:化字(默认)、封面实物、声音地形、走进封面。
//!
//! 选择在界面上即时生效 —— `.slint` 点下去就改 `Viz.viz-effect`,渲染循环下一帧把它
//! 交给 render3d —— 这里只管「记住」:启动时从 `api::settings` 恢复,选了就落盘。
//! 跟着设备走,与主题、动态效果同一份文件。
//!
//! 编号是界面那一侧的顺序(`viz-effect-names`),落盘写的是名字([`PlayEffect`]),
//! 两者的对照只在这一处。

use api::settings::{self, PlayEffect, Settings};
use slint::{ComponentHandle, Model, ModelRc, VecModel};

use crate::{MainWindow, Viz};

const WORDS: i32 = 0;
const DIORAMA: i32 = 3;

/// 这个效果用得上封面的远近图。
pub(crate) fn takes_depth(index: i32) -> bool {
    matches!(index, WORDS | DIORAMA)
}

/// 这个效果把歌词画进场景。
pub(crate) fn sings(index: i32) -> bool {
    matches!(index, WORDS | DIORAMA)
}

/// 这个效果自己把底铺满、不透明:流动背景不必画,播放页也不叠压在它上面的那几层暗。
/// 声音地形不算:太阳上方的天是透明的。
pub(crate) fn paints_its_ground(index: i32) -> bool {
    matches!(index, WORDS | DIORAMA)
}

/// 把上面那条规则按编号排好交给 `.slint`。
pub(crate) fn tell_grounds(ui: &MainWindow) {
    let viz = ui.global::<Viz>();
    let count = viz.get_viz_effect_names().row_count();
    let grounds: Vec<bool> =
        (0..).take(count).map(paints_its_ground).collect();
    viz.set_viz_effect_grounds(ModelRc::new(
        VecModel::from(grounds),
    ));
}

/// 恢复上次的选择,接上「选了一档」的落盘。
pub(crate) fn bind(ui: &MainWindow) {
    tell_grounds(ui);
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
        PlayEffect::Diorama => DIORAMA,
    }
}

/// 界面上的编号 → 效果。越界落默认(化字),与 render3d 的兜底一致。
fn effect_at(index: i32) -> PlayEffect {
    match index {
        1 => PlayEffect::Object,
        2 => PlayEffect::Terrain,
        DIORAMA => PlayEffect::Diorama,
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
            PlayEffect::Diorama,
        ] {
            assert_eq!(effect_at(index_of(effect)), effect);
        }
    }

    /// 默认效果排在第 0 位:`.slint` 的 `viz-effect` 初值是 0。
    #[test]
    fn the_default_effect_is_index_zero() {
        assert_eq!(index_of(PlayEffect::default()), 0);
    }

    /// 化字与走进封面自己画歌词,另外两个由界面摆歌词栏。
    #[test]
    fn two_effects_draw_the_lyrics_themselves() {
        let singing = [
            PlayEffect::Words,
            PlayEffect::Object,
            PlayEffect::Terrain,
            PlayEffect::Diorama,
        ]
        .map(|effect| sings(index_of(effect)));
        assert_eq!(singing, [true, false, false, true]);
    }

    /// 化字与走进封面按远近摆封面,另外两个用不着远近图。
    #[test]
    fn two_effects_take_the_depth_map() {
        let takes = [
            PlayEffect::Words,
            PlayEffect::Object,
            PlayEffect::Terrain,
            PlayEffect::Diorama,
        ]
        .map(|effect| takes_depth(index_of(effect)));
        assert_eq!(takes, [true, false, false, true]);
    }

    /// 化字与走进封面铺满整窗;封套周围、地形的天上都要垫流动背景。
    #[test]
    fn two_effects_paint_their_own_ground() {
        let grounds = [
            PlayEffect::Words,
            PlayEffect::Object,
            PlayEffect::Terrain,
            PlayEffect::Diorama,
        ]
        .map(|effect| paints_its_ground(index_of(effect)));
        assert_eq!(grounds, [true, false, false, true]);
    }

    /// 越界的编号落默认,不存一个不存在的效果。
    #[test]
    fn an_out_of_range_index_saves_the_default() {
        for index in [-1, 4, 99] {
            assert_eq!(effect_at(index), PlayEffect::Words);
        }
    }
}
