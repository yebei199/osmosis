//! 封面与网点浓度的取用口:各交出一次,一排上队就叫醒渲染循环。

use std::cell::Cell;

use similar_asserts::assert_eq;

use super::super::*;
use super::pixels;
use crate::Shell;
use crate::viz::CoverUpdate;

/// 封面像素只交出一次:换歌那一帧给一个动作,之后一直是"没消息"。
/// 一张封面是兆级的字节,每帧搬一次过 seam 纯属白耗。
#[test]
fn cover_feed_hands_pixels_over_once_per_track() {
    let ui = cover_window();
    let feed = CoverFeed::default();
    assert!(
        matches!(feed.take(), CoverUpdate::Unchanged),
        "没换歌不该有动作"
    );

    feed.replace(&ui, Arc::new(pixels(2)));
    assert!(
        matches!(feed.take(), CoverUpdate::Show(p) if p.width == 2)
    );
    assert!(
        matches!(feed.take(), CoverUpdate::Unchanged),
        "同一张被交出了两次"
    );
}

/// 上一张还没被取走就又换歌:取到的是新的那张。场景只显示当前这一首,
/// 过期的封面排队也没人要 —— 播放页收起时门是关的,没人来取,连着换几首
/// 就会攒下一串。
#[test]
fn cover_feed_replaces_a_pending_cover() {
    let ui = cover_window();
    let feed = CoverFeed::default();
    feed.replace(&ui, Arc::new(pixels(2)));
    feed.replace(&ui, Arc::new(pixels(4)));
    assert!(
        matches!(feed.take(), CoverUpdate::Show(p) if p.width == 4)
    );
    assert!(matches!(feed.take(), CoverUpdate::Unchanged));
}

/// **换歌当场就要清,不等新封面。**
///
/// 这是那个 bug 的回归测试:取封面要几百毫秒,而且常常根本取不到
/// (CDN 会过期、有的歌压根没有封面)。只在成功时换图的话,场景会挂着
/// 上一首的封面 —— 少则几百毫秒,多则一直到下次换歌
/// (见 `CONTEXT.md`「播放页效果」)。
#[test]
fn cover_feed_clears_before_the_new_art_arrives() {
    let ui = cover_window();
    let feed = CoverFeed::default();
    feed.replace(&ui, Arc::new(pixels(2)));
    // 上一首的图还排在队里没人取,这时候用户按了下一首。
    feed.clear(&ui);

    assert!(
        matches!(feed.take(), CoverUpdate::Clear),
        "换歌那一帧该是清空,而不是把上一首的图交出去"
    );
    assert!(matches!(feed.take(), CoverUpdate::Unchanged));
}

/// 封面一排上队就叫醒渲染循环(#153):循环可能正定格着,没人叫的话换歌
/// 之后场景要等到下一次触摸才换图。清空与新图两条路都要叫。
#[test]
fn a_cover_arrival_wakes_the_render_loop() {
    let ui = cover_window();
    let settles = count_settles(&ui);
    let feed = CoverFeed::default();

    feed.clear(&ui);
    assert_eq!(settles.get(), 1, "换歌清空时没叫醒");
    assert!(feed.pending());

    feed.replace(&ui, Arc::new(pixels(2)));
    assert_eq!(settles.get(), 2, "新封面到了没叫醒");

    let _ = feed.take();
    assert!(!feed.pending(), "取走之后不该还挂着");
}

/// 网点浓度同一条规矩:一排上队就叫醒,取走一次就没了。
#[test]
fn an_ink_arrival_wakes_the_render_loop() {
    let ui = cover_window();
    let settles = count_settles(&ui);
    let feed = InkFeed::default();
    assert!(!feed.pending());

    feed.replace(&ui, vec![1]);
    feed.replace(&ui, vec![2]);

    assert_eq!(settles.get(), 2, "浓度到了没叫醒");
    assert_eq!(feed.take(), Some(vec![2]));
    assert!(!feed.pending(), "取走之后不该还挂着");
}

/// 封面测试用的无头窗口:叫醒要经它的 `Shell` 回调。
fn cover_window() -> MainWindow {
    i_slint_backend_testing::init_no_event_loop();
    MainWindow::new().expect("建不出主窗口")
}

/// 数渲染循环被叫醒几次。
fn count_settles(ui: &MainWindow) -> Rc<Cell<i32>> {
    let settles = Rc::new(Cell::new(0));
    let count = settles.clone();
    ui.global::<Shell>()
        .on_settle(move || count.set(count.get() + 1));
    settles
}
