//! 只看一句时没人碰就只剩画面:顶上那排与播放条淡出,有输入就回来(docs/adr/0047)。无头跑。

use core::time::Duration;

use i_slint_backend_testing as testing;
use slint::platform::{PointerEventButton, WindowEvent};
use slint::{ComponentHandle, LogicalPosition};
use testing::ElementHandle;
use ui::{MainWindow, Player, Shell, Viz};

use crate::lyrics_page::{
    NARROW, WIDE, click, put, settle, sheet,
};
use crate::words_page::{expanded, singing};
use crate::{element, tally};

const BAR: &str = "PlayPage::player-bar";

fn shown(ui: &MainWindow, id: &str) -> f32 {
    element(ui, id).computed_opacity()
}

/// 走 `ms` 毫秒,再把随后的淡入淡出走完。动画从第一次被读到那一刻起算,所以先读一遍。
fn wait(ui: &MainWindow, ms: u64) {
    for step in [0, ms, 0, 700] {
        testing::mock_elapsed_time(Duration::from_millis(
            step,
        ));
        shown(ui, BAR);
    }
    testing::mock_elapsed_time(Duration::ZERO);
}

/// 放着歌,刚有过输入,什么都显着。
fn playing(size: (f32, f32), compact: bool) -> MainWindow {
    let ui = singing(size, compact);
    ui.global::<Viz>().set_queue_total(30);
    ui.global::<Player>().set_is_playing(true);
    testing::mock_elapsed_time(Duration::ZERO);
    assert_eq!(shown(&ui, BAR), 1.0);
    ui
}

/// 放着歌,已经淡出了。
fn resting(size: (f32, f32), compact: bool) -> MainWindow {
    let ui = playing(size, compact);
    wait(&ui, 3_100);
    assert_eq!(shown(&ui, BAR), 0.0, "三秒没人碰还没淡出");
    ui
}

/// 三秒之前都在,过了三秒顶上那排与播放条一起淡出;淡完就不再有动画要帧。
#[track_caller]
fn assert_fades_on_time(ui: &MainWindow) {
    testing::mock_elapsed_time(Duration::from_millis(
        2_800,
    ));
    assert_eq!(shown(ui, BAR), 1.0, "没到三秒就淡了");

    wait(ui, 300);
    for id in [
        BAR,
        "PlayPage::queue-entry",
        "PlayPage::translation-entry",
        "PlayPage::lyrics-entry",
        "PlayPage::effect-entry",
    ] {
        assert_eq!(shown(ui, id), 0.0, "{id} 还显着");
    }
    assert!(!ui.window().has_active_animations());
}

#[test]
fn the_controls_fade_after_three_quiet_seconds() {
    assert_fades_on_time(&playing(WIDE[0], false));
}

#[test]
fn a_phone_fades_the_same_way() {
    assert_fades_on_time(&playing(NARROW[0], true));
}

/// 指针一挪、按一个键,都让它们回来,并且从那一刻起重新数三秒。
#[test]
fn any_input_brings_the_controls_back() {
    let ui = resting(WIDE[0], false);
    let moved = |x: f32| {
        ui.window().dispatch_event(
            WindowEvent::PointerMoved {
                position: LogicalPosition::new(x, 300.0),
            },
        );
    };
    moved(500.0);
    wait(&ui, 0);
    assert_eq!(shown(&ui, BAR), 1.0, "挪了指针没回来");

    wait(&ui, 1_000);
    moved(510.0);
    wait(&ui, 1_500);
    assert_eq!(shown(&ui, BAR), 1.0, "没有重新计时");

    wait(&ui, 3_100);
    assert_eq!(shown(&ui, BAR), 0.0);
    ui.window().dispatch_event(WindowEvent::KeyPressed {
        text: "a".into(),
    });
    wait(&ui, 0);
    assert_eq!(shown(&ui, BAR), 1.0, "按了键没回来");
}

/// 淡出之后第一下点在画面上只叫回来,不展开歌词,也走唤醒的那条路;第二下才算数。
#[test]
fn the_first_tap_on_the_picture_only_wakes() {
    let ui = resting(WIDE[0], false);
    let (touched, count) = tally();
    ui.global::<Shell>().on_user_input(count);

    click(&ui, "PlayPage::picture");
    settle(&ui);
    assert!(!expanded(&ui), "第一下就展开了歌词");
    assert_eq!(shown(&ui, BAR), 1.0);
    assert!(touched.get() > 0, "没叫醒环境动效");

    click(&ui, "PlayPage::picture");
    settle(&ui);
    assert!(expanded(&ui), "叫回来之后点不动了");
}

/// 点在看不见的播放键上也一样:第一下不暂停。
#[test]
fn the_first_tap_never_hits_a_hidden_key() {
    let ui = resting(WIDE[0], false);
    let (toggled, count) = tally();
    ui.global::<Player>().on_toggle_play(count);
    let press = || {
        element(&ui, BAR)
            .query_descendants()
            .match_id("TransportKeys::play-key")
            .find_first()
            .expect("条上该有播放键")
            .mock_single_click(PointerEventButton::Left);
        wait(&ui, 0);
    };
    press();
    assert_eq!(toggled.get(), 0, "点到了看不见的键");
    press();
    assert_eq!(toggled.get(), 1);
}

/// 暂停着、展开了整栏、没有歌词、菜单或队列页开着:不淡出。
#[test]
fn the_controls_stay_while_they_are_needed() {
    let ui = playing(WIDE[0], false);
    let viz = ui.global::<Viz>();
    let stays = |why: &str| {
        wait(&ui, 5_000);
        assert_eq!(shown(&ui, BAR), 1.0, "{why}也淡出了");
    };

    ui.global::<Player>().set_is_playing(false);
    stays("暂停着");
    ui.global::<Player>().set_is_playing(true);

    viz.set_effect_menu_open(true);
    stays("菜单开着");
    viz.set_effect_menu_open(false);

    viz.set_queue_page_open(true);
    stays("队列页开着");
    viz.set_queue_page_open(false);

    viz.set_lyrics_expanded(true);
    stays("展开着整栏");
    viz.set_lyrics_expanded(false);

    put(&ui, Vec::new(), -1);
    stays("没有歌词");
    put(&ui, sheet(3, false), 0);

    wait(&ui, 3_100);
    assert_eq!(shown(&ui, BAR), 0.0, "都收起来了还不淡出");
}

/// 抽屉开着不淡出,收起来才重新计时。
#[test]
fn an_open_drawer_keeps_the_controls() {
    let ui = playing(WIDE[0], false);
    let press = |label: &str| {
        element(&ui, BAR)
            .query_descendants()
            .match_accessible_label(label)
            .find_first()
            .unwrap_or_else(|| panic!("找不到「{label}」"))
            .invoke_accessible_default_action();
    };
    press("更多");
    wait(&ui, 5_000);
    assert_eq!(shown(&ui, BAR), 1.0, "抽屉开着也淡出了");

    press("收起更多");
    wait(&ui, 3_100);
    assert_eq!(shown(&ui, BAR), 0.0);
}

/// 淡出之后读屏的入口都还在,也都管用。
#[test]
fn a_screen_reader_still_reaches_everything() {
    let ui = resting(WIDE[0], false);
    let named = |label: &str| {
        ElementHandle::find_by_accessible_label(&ui, label)
            .next()
            .unwrap_or_else(|| panic!("找不到「{label}」"))
    };
    named("视觉效果:化字");
    named("暂停");
    named("翻译");
    named("展开歌词").invoke_accessible_default_action();
    settle(&ui);
    assert!(expanded(&ui));
    assert_eq!(shown(&ui, BAR), 1.0);
}

/// 走进封面垫在顶上与播放条后面的两层暗跟着一起淡。
#[test]
fn the_diorama_veils_fade_along() {
    const VEILS: [&str; 2] =
        ["PlayPage::head-veil", "PlayPage::foot-veil"];
    let ui = playing(WIDE[0], false);
    ui.global::<Viz>().set_viz_effect(3);
    testing::mock_elapsed_time(Duration::ZERO);
    assert!(VEILS.iter().all(|id| shown(&ui, id) == 1.0));
    wait(&ui, 3_100);
    assert!(VEILS.iter().all(|id| shown(&ui, id) == 0.0));
}
