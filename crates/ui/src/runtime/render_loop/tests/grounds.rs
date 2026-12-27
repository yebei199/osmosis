use i_slint_backend_testing::ElementHandle;
use similar_asserts::assert_eq;

use super::*;

/// 四个效果的编号,与各自底下垫不垫流动背景。
const EFFECTS: [(i32, bool); 4] =
    [(0, false), (1, true), (2, true), (3, false)];

/// 播放页开着、放着歌,选了 `effect`。
fn playing(
    effect: i32,
    compact: bool,
) -> (MainWindow, FrameLoop, Rc<Calls>) {
    let (ui, frame_loop, _, calls) = setup();
    ui.window()
        .set_size(slint::LogicalSize::new(400.0, 800.0));
    i_slint_backend_testing::mock_elapsed_time(
        Duration::ZERO,
    );
    ui.global::<Shell>().set_compact(compact);
    open_play_page(&ui);
    ui.global::<Player>().set_is_playing(true);
    ui.global::<Viz>().set_viz_effect(effect);
    (ui, frame_loop, calls)
}

/// 播放页上那几层底:流动背景、糊封面、四周压暗、手机上的上下压暗。
fn layers(ui: &MainWindow) -> [bool; 4] {
    ["flow-image", "blur-image", "vignette", "compact-veil"]
        .map(|id| {
            ElementHandle::find_by_element_id(
                ui,
                &format!("PlayPage::{id}"),
            )
            .next()
            .is_some()
        })
}

/// 自己铺满底的效果:流动背景一次也不画,播放页不摆它,也不摆压在它上面的暗。别的照旧。
#[test]
fn an_effect_with_its_own_ground_has_no_flow_beneath() {
    let (ui, mut frame_loop, calls) = playing(0, true);
    ui.global::<Viz>().set_cover_blur(drawn());
    let now = Instant::now();
    for (effect, flows) in EFFECTS {
        ui.global::<Viz>().set_viz_effect(effect);
        let [flowed, drew] =
            [calls.flow.count(), calls.scene.get()];
        for _ in 0..3 {
            assert!(frame_loop.frame(&ui, now));
        }
        assert_eq!(calls.scene.get(), drew + 3);
        assert_eq!(
            calls.flow.count(),
            flowed + if flows { 3 } else { 0 },
            "效果 {effect}"
        );
        assert_eq!(
            layers(&ui),
            [flows, false, flows, flows],
            "效果 {effect}"
        );
    }
}

/// 画不出场景的端没有谁来铺底:选着化字也退回糊封面。
#[test]
fn without_a_stage_the_blurred_cover_comes_back() {
    let (ui, _, _) = playing(0, false);
    ui.global::<Viz>().set_cover_blur(drawn());
    assert_eq!(layers(&ui), [false; 4]);
    ui.global::<Viz>().set_staged(false);
    assert_eq!(layers(&ui), [false, true, true, false]);
}

/// 停画期间换的封面:切回来的第一帧就交给流动背景,直接到位;之后再换的照常渐变。
#[test]
fn a_cover_missed_while_hidden_lands_at_once() {
    let (ui, mut frame_loop, calls) = playing(1, false);
    let now = Instant::now();
    frame_loop.frame(&ui, now);

    ui.global::<Viz>().set_viz_effect(0);
    frame_loop.feeds.cover.clear(&ui);
    frame_loop.frame(&ui, now);
    frame_loop.feeds.cover.replace(&ui, some_cover());
    frame_loop.frame(&ui, now);
    assert_eq!(calls.scene_cover.get(), 2);
    assert_eq!(calls.flow.count(), 1);

    ui.global::<Viz>().set_viz_effect(1);
    frame_loop.frame(&ui, now);
    assert_eq!(calls.flow.count(), 2);
    let got =
        || (calls.flow_cover.get(), calls.flow_still.get());
    assert_eq!(got(), (2, true));

    frame_loop.frame(&ui, now);
    assert_eq!(got(), (0, false), "同一张又交了一遍");
    frame_loop.feeds.cover.replace(&ui, some_cover());
    frame_loop.frame(&ui, now);
    assert_eq!(got(), (2, false));
}

/// 暂停着切回来也补画,画完照样停下。
#[test]
fn a_missed_cover_is_painted_even_while_paused() {
    let (ui, mut frame_loop, _, calls) = setup();
    open_sleeve_page(&ui);
    frame_loop.frame(&ui, idle());
    ui.global::<Viz>().set_viz_effect(0);
    frame_loop.feeds.cover.replace(&ui, some_cover());
    frame_loop.frame(&ui, idle());

    ui.global::<Viz>().set_viz_effect(1);
    let later = idle() + Duration::from_secs(5);
    let before = calls.flow.count();
    frame_loop.frame(&ui, later);
    assert_eq!(calls.flow.count(), before + 1);
    assert_eq!(calls.flow_cover.get(), 2);

    let settled = later + Duration::from_secs(5);
    frame_loop.frame(&ui, settled);
    assert!(!frame_loop.frame(&ui, settled));
}
