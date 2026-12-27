//! 播放页的效果切换与场景图的铺法(docs/adr/0041)。无头跑。
//!
//! 效果本身画在 render3d 里(有它自己的单测),这里钉的是界面这一半:菜单开得出、
//! 收得起,点一行就把编号写进 `Viz.viz-effect` 并通知 Rust 落盘;场景图在两种版式下
//! 都铺满整窗 —— 曾经宽版式把它整张左移两成,右边那条没有任何 3D 内容。

use std::cell::Cell;
use std::rc::Rc;

use super::playback_window as play_window;
use i_slint_backend_testing as testing;
use slint::ComponentHandle;
use ui::MainWindow;
use ui::Shell;
use ui::Viz;

fn element(
    ui: &MainWindow,
    id: &str,
) -> Option<testing::ElementHandle> {
    testing::ElementHandle::find_by_element_id(ui, id)
        .next()
}

fn options(ui: &MainWindow) -> Vec<testing::ElementHandle> {
    testing::ElementHandle::find_by_element_id(
        ui,
        "PlayPage::effect-option",
    )
    .collect()
}

fn open_menu(ui: &MainWindow) {
    element(ui, "PlayPage::effect-entry")
        .expect("播放页该有效果入口")
        .mock_single_click(
            slint::platform::PointerEventButton::Left,
        );
}

/// 默认是化字,菜单收着;入口写着当前效果的名字。
#[test]
fn words_are_the_default_and_the_menu_starts_closed() {
    let ui = play_window(400.0, 800.0, true);
    assert_eq!(ui.global::<Viz>().get_viz_effect(), 0);
    assert!(
        options(&ui).is_empty(),
        "菜单不该一开始就开着"
    );
    let entry =
        testing::ElementHandle::find_by_accessible_label(
            &ui,
            "视觉效果:化字",
        )
        .next();
    assert!(entry.is_some(), "入口该报出当前效果的名字");
}

/// 点入口开菜单,一档一行;点第二行切到封面实物、收起菜单、通知 Rust 落盘。
#[test]
fn picking_a_row_switches_the_effect_and_closes_the_menu() {
    let ui = play_window(400.0, 800.0, true);
    let chosen = Rc::new(Cell::new(-1));
    {
        let chosen = chosen.clone();
        ui.global::<Viz>()
            .on_viz_effect_chosen(move |i| chosen.set(i));
    }

    open_menu(&ui);
    let rows = options(&ui);
    assert_eq!(rows.len(), 4, "四个效果各一行");

    rows[1].mock_single_click(
        slint::platform::PointerEventButton::Left,
    );
    assert_eq!(ui.global::<Viz>().get_viz_effect(), 1);
    assert_eq!(chosen.get(), 1, "选了要通知落盘");
    assert!(!ui.global::<Viz>().get_effect_menu_open());
    assert!(options(&ui).is_empty(), "选完菜单该收起");
}

/// 歌词占满时入口还在原处:歌词排在它下面,用不着让位。队列页盖上来才让。
#[test]
fn the_entry_stays_put_while_lyrics_are_expanded() {
    let ui = play_window(400.0, 800.0, true);
    let entry = || element(&ui, "PlayPage::effect-entry");
    let before = entry()
        .expect("播放页该有效果入口")
        .absolute_position();
    ui.global::<Viz>().set_lyric_rows(one_line());
    ui.global::<Viz>().set_lyrics_expanded(true);
    settle();
    let after = entry()
        .expect("歌词占满时入口不该没了")
        .absolute_position();
    assert_eq!((before.x, before.y), (after.x, after.y));
    let lyrics = element(&ui, "PlayPage::lyrics")
        .expect("该摆着歌词")
        .absolute_position();
    assert!(lyrics.y > after.y + 32.0);

    ui.global::<Viz>().set_queue_page_open(true);
    assert!(entry().is_none());
}

fn one_line() -> slint::ModelRc<ui::LyricRow> {
    slint::ModelRc::new(slint::VecModel::from(vec![
        ui::LyricRow {
            text: "只有一句".into(),
            ..Default::default()
        },
    ]))
}

fn picture() -> slint::Image {
    slint::Image::from_rgba8(slint::SharedPixelBuffer::<
        slint::Rgba8Pixel,
    >::new(64, 64))
}

fn settle() {
    for _ in 0..3 {
        testing::mock_elapsed_time(
            std::time::Duration::from_millis(700),
        );
    }
}

/// 宽窄两种窗口:宽、高、是不是紧凑版式。
const SHAPES: [(f32, f32, bool); 2] =
    [(1280.0, 800.0, false), (400.0, 800.0, true)];

fn reshape(
    ui: &MainWindow,
    (width, height, compact): (f32, f32, bool),
) {
    ui.window()
        .set_size(slint::LogicalSize::new(width, height));
    ui.global::<Shell>().set_compact(compact);
}

/// 场景图在两种版式下都铺满整窗:封面摆在哪由 render3d 的相机移轴做,
/// 不再把整张图挪出窗外。
#[test]
fn the_scene_image_covers_the_whole_window() {
    let ui = play_window(1280.0, 800.0, false);
    for (width, height, compact) in SHAPES {
        reshape(&ui, (width, height, compact));
        ui.global::<Viz>().set_viz_scene(picture());
        let image = element(&ui, "PlayPage::scene-image")
            .expect("有场景图时该摆出来");
        let at = image.absolute_position();
        let size = image.size();
        assert_eq!(
            (at.x, at.y),
            (0.0, 0.0),
            "compact = {compact}"
        );
        assert_eq!(
            (size.width, size.height),
            (width, height),
            "compact = {compact}"
        );
    }
}

/// 走进封面只看一句:封面占窗高的 0.66、字在它中心下面 0.17 个边长,化字顶上时用的也是
/// 这一套,两者才接得上;点一下画面展开整栏。
#[test]
fn the_diorama_keeps_its_own_layout() {
    let ui = play_window(1280.0, 800.0, false);
    let viz = ui.global::<Viz>();
    viz.set_lyric_rows(one_line());
    viz.set_viz_effect(3);
    settle();
    let near = |got: f32, want: f32| {
        assert!((got - want).abs() < 1e-3, "{got} {want}");
    };
    let cover = viz.get_placement();
    let stage = viz.get_word_stage();
    near(cover.side, 0.66);
    near(stage.line_y - cover.y, 0.17 * 0.66);
    assert!(element(&ui, "PlayPage::lyrics").is_none());

    element(&ui, "PlayPage::picture")
        .expect("画面点得到")
        .mock_single_click(
            slint::platform::PointerEventButton::Left,
        );
    settle();
    assert!(viz.get_lyrics_expanded());
    assert_eq!(viz.get_word_stage().presence, 0.0);
}

/// 字只在顶上那排下沿与播放条上沿之间挑地方;那排与播放条后面各垫着一层暗。
#[test]
fn the_diorama_keeps_clear_of_the_top_row_and_the_bar() {
    let ui = play_window(1280.0, 800.0, false);
    let viz = ui.global::<Viz>();
    viz.set_lyric_rows(one_line());
    viz.set_viz_effect(3);
    for (width, height, compact) in SHAPES {
        reshape(&ui, (width, height, compact));
        settle();
        let edges = |id: &str| {
            let found = element(&ui, id)
                .unwrap_or_else(|| panic!("找不到 {id}"));
            let top = found.absolute_position().y;
            [top, top + found.size().height]
        };
        let row = edges("PlayPage::effect-entry");
        let bar = edges("PlayPage::player-bar");
        let stage = viz.get_word_stage();
        assert!((stage.top * height - row[1]).abs() < 1.0);
        assert!(stage.bottom * height <= bar[0] + 0.5);
        assert!(stage.bottom - stage.top > 0.4);

        let head = edges("PlayPage::head-veil");
        let foot = edges("PlayPage::foot-veil");
        assert!(head[0] <= 0.0 && head[1] > row[1]);
        assert!(foot[0] < bar[0] && foot[1] >= height);
    }
}
