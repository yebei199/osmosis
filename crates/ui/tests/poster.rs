//! 海报把自己摆成什么样报给渲染循环(`Poster.layout`):显卡照着它画底,报错了网点就和
//! 封面、标题对不上。无头跑,拿界面上真实的元素当尺子。

use core::time::Duration;

use crate::{element, present};
use i_slint_backend_testing as testing;
use slint::ComponentHandle as _;
use ui::{MainWindow, Poster, Session, Shell};

fn liked_page(compact: bool, width: f32) -> MainWindow {
    testing::init_no_event_loop();
    let ui = MainWindow::new().expect("建不出主窗口");
    ui.window()
        .set_size(slint::LogicalSize::new(width, 800.0));
    ui.global::<Session>().set_logged_in(true);
    ui.global::<Shell>().set_compact(compact);
    ui.global::<Shell>().set_destination(6);
    ui
}

#[track_caller]
fn assert_near(got: f32, want: f32, what: &str) {
    assert!(
        (got - want).abs() < 0.5,
        "{what}: 报的是 {got},摆在 {want}"
    );
}

/// 报出来的封面、字的右缘与海报尺寸,都和真摆出来的一致。
#[track_caller]
fn assert_layout_matches(compact: bool, width: f32) {
    let ui = liked_page(compact, width);
    let hero = element(&ui, "MusicPage::hero");
    let cover = element(&ui, "PageHero::cover");
    let title = element(&ui, "PageHero::title");
    // `changed` 在时钟走一步时才派发:摆定之后改过的几何由它补报。
    testing::mock_elapsed_time(Duration::ZERO);
    let at = ui.global::<Poster>().get_layout();
    let (origin, size) =
        (hero.absolute_position(), hero.size());

    assert_near(at.width, size.width, "海报宽");
    assert_near(at.height, size.height, "海报高");
    let half = cover.size().width / 2.0;
    let corner = cover.absolute_position();
    assert_near(at.art_half, half, "封面半边长");
    assert_near(
        at.art_x,
        corner.x - origin.x + half,
        "封面中心 x",
    );
    assert_near(
        at.art_y,
        corner.y - origin.y + half,
        "封面中心 y",
    );
    assert_near(
        at.text_edge,
        title.absolute_position().x - origin.x
            + title.size().width,
        "字的右缘",
    );
    assert_near(
        at.sheet_width,
        at.sheet_height * 2.0,
        "网点那张纸 2:1",
    );
}

#[test]
fn the_wide_layout_matches_what_is_on_screen() {
    assert_layout_matches(false, 1200.0);
}

#[test]
fn the_compact_layout_matches_what_is_on_screen() {
    assert_layout_matches(true, 420.0);
}

/// 只有展开的海报算在屏上:收起、换到没有海报的页、播放页盖住,都不算。
#[test]
fn only_an_unfolded_uncovered_poster_is_on_screen() {
    let ui = liked_page(false, 1200.0);
    assert!(present(&ui, "MusicPage::hero"));
    let (poster, shell) =
        (ui.global::<Poster>(), ui.global::<Shell>());
    assert!(poster.get_on_screen());

    poster.set_folded(true);
    assert!(!poster.get_on_screen());
    poster.set_folded(false);

    shell.set_play_page_open(true);
    assert!(!poster.get_on_screen());
    shell.set_play_page_open(false);

    shell.set_destination(0);
    assert!(!poster.get_on_screen());
    assert!(!present(&ui, "MusicPage::hero"));
}
