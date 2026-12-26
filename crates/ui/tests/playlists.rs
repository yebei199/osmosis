//! 歌单列表与详情的界面行为。无头跑,与 login.rs / music_nav.rs 同一套路。
//!
//! 这里钉的是**两层之间的关系**:Rust 侧的 `Source` 证明的是「该问谁要曲目」,
//! 而这些 `if` 决定的是「此刻用户在哪一层」。后者写错的话,返回键该收哪一层
//! 就说不清了。

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

use crate::{element, present};
use i_slint_backend_testing as testing;
use slint::ComponentHandle as _;
use ui::Library;
use ui::MainWindow;
use ui::Player;
use ui::PlaylistRow;
use ui::Session;
use ui::Shell;

/// 停在「我的歌单」这一节。
fn playlists_section() -> MainWindow {
    testing::init_no_event_loop();
    let ui = MainWindow::new().expect("建不出主窗口");
    ui.global::<Session>().set_logged_in(true);
    ui.global::<Shell>().set_destination(0);
    ui.global::<Shell>().set_destination(1);
    ui
}

/// 列表与详情互斥,任何时刻只有一层在。
///
/// 两个都在的话,返回键该收哪一层就说不清了。
#[test]
fn the_list_and_the_detail_are_never_both_shown() {
    let ui = playlists_section();

    // 没打开任何歌单 = 停在列表层
    assert!(present(&ui, "MusicPage::playlist-list"));
    assert!(!present(&ui, "PageHero::back"));

    ui.global::<Library>()
        .set_open_playlist_name("睡前".into());
    assert!(present(&ui, "PageHero::back"));
    assert!(
        !present(&ui, "MusicPage::playlist-list"),
        "进了详情就不该还摆着列表"
    );
}

/// 进详情后标题是那个歌单的名字,不是「我的歌单」。
#[test]
fn opening_a_playlist_shows_its_name() {
    let ui = playlists_section();
    ui.global::<Library>()
        .set_open_playlist_name("华语经典".into());

    let title = testing::ElementHandle::find_by_element_id(
        &ui,
        "PageHero::title",
    )
    .next()
    .expect("歌单标题");
    assert_eq!(
        title.accessible_label().as_deref(),
        Some("华语经典")
    );
    assert!(present(&ui, "PageHero::back"));
    // 详情里摆的是曲目,与别的分区同一个列表组件。曲目到了才摆列表,
    // 一首都没有时是空状态(#116)。
    ui.global::<Player>().set_tracks(slint::ModelRc::new(
        slint::VecModel::from(
            vec![ui::TrackRow::default()],
        ),
    ));
    assert!(present(&ui, "MusicPage::track-list"));
}

/// 返回回到列表,且**留在歌单分区** —— 不是跳回每日推荐。
#[test]
fn going_back_returns_to_the_list() {
    let ui = playlists_section();
    ui.global::<Library>()
        .set_open_playlist_name("睡前".into());

    ui.global::<Library>()
        .set_open_playlist_name("".into());

    assert_eq!(
        ui.global::<Shell>().get_destination(),
        1,
        "返回是退一层,不是换一节"
    );
    assert!(present(&ui, "MusicPage::playlist-list"));
    assert!(!present(&ui, "PageHero::back"));
}

/// 歌单分区停在列表层时不摆曲目列表 —— 那一层摆的是歌单。
#[test]
fn the_list_layer_shows_playlists_not_tracks() {
    let ui = playlists_section();

    assert!(
        !present(&ui, "MusicPage::track-list"),
        "列表层摆的是歌单,不是某一批歌"
    );
}

// ── 歌单架:一格格的卡 ──

/// 摆着 `count` 个歌单的歌单架,与它要过封面的那些标识。
fn shelf(
    compact: bool,
    width: f32,
    count: usize,
) -> (MainWindow, Rc<RefCell<HashSet<String>>>) {
    let ui = playlists_section();
    ui.window()
        .set_size(slint::LogicalSize::new(width, 800.0));
    ui.global::<Shell>().set_compact(compact);
    let asked = Rc::new(RefCell::new(HashSet::new()));
    let seen = asked.clone();
    ui.global::<Library>().on_needs_cover(
        move |id, _, _| {
            seen.borrow_mut().insert(id.to_string());
        },
    );
    let rows: Vec<PlaylistRow> = (0..count)
        .map(|index| PlaylistRow {
            id: index.to_string().into(),
            name: format!("歌单 {index}").into(),
            source: 2,
            ..Default::default()
        })
        .collect();
    ui.global::<Library>().set_playlists(
        slint::ModelRc::new(slint::VecModel::from(rows)),
    );
    (ui, asked)
}

fn cards(ui: &MainWindow) -> Vec<testing::ElementHandle> {
    testing::ElementHandle::find_by_element_id(
        ui,
        "PlaylistList::touch",
    )
    .collect()
}

/// 这一排有几列;每张卡竖着、互不相压,都在列表里面。
#[track_caller]
fn assert_grid(ui: &MainWindow, columns: usize) {
    let list = element(ui, "MusicPage::playlist-list");
    let cards = cards(ui);
    let top = cards[0].absolute_position().y;
    let row: Vec<_> = cards
        .iter()
        .take_while(|card| {
            (card.absolute_position().y - top).abs() < 1.0
        })
        .collect();
    assert_eq!(row.len(), columns);
    let right = |card: &testing::ElementHandle| {
        card.absolute_position().x + card.size().width
    };
    for pair in row.windows(2) {
        assert!(
            right(pair[0]) < pair[1].absolute_position().x
        );
    }
    let last = row[columns - 1];
    assert!(last.size().height > last.size().width);
    assert!(
        (right(last) - right(&list)).abs() < 1.0,
        "右边没有排满"
    );
}

#[test]
fn the_shelf_has_two_columns_when_compact() {
    let (ui, _) = shelf(true, 420.0, 5);
    assert_grid(&ui, 2);
}

/// 1280 宽的窗口里内容区 992 宽,排五列。
#[test]
fn the_shelf_has_more_columns_when_wide() {
    let (ui, _) = shelf(false, 1280.0, 7);
    assert_grid(&ui, 5);
    assert_eq!(cards(&ui).len(), 7, "凑不满的一排不补空卡");
}

/// 歌单再多,也只要看得见的那几张封面。
#[test]
fn only_visible_cards_ask_for_covers() {
    let (ui, asked) = shelf(false, 1280.0, 300);
    let shown = cards(&ui).len();
    let asked = asked.borrow();
    assert!(asked.contains("0"));
    assert!(!asked.contains("299"));
    assert!(
        asked.len() < 60,
        "摆出来 {shown} 张,却要了 {} 张封面",
        asked.len()
    );
}

/// 点一张卡报的是它自己的标识与来源。
#[test]
fn a_card_opens_its_own_playlist() {
    let (ui, _) = shelf(false, 1280.0, 7);
    let opened = Rc::new(RefCell::new(None));
    let sink = opened.clone();
    ui.global::<Library>().on_open_playlist(
        move |id, source| {
            *sink.borrow_mut() =
                Some((id.to_string(), source));
        },
    );
    let card =
        testing::ElementHandle::find_by_accessible_label(
            &ui, "歌单 6",
        )
        .next()
        .expect("第二排的卡");
    card.invoke_accessible_default_action();
    assert_eq!(
        opened.borrow().clone(),
        Some(("6".to_owned(), 2))
    );
}

// ── #116:歌单页下半部不许空着 ──

/// 这一格在页面里的底边,离页面底还有多远。
fn blank_below(ui: &MainWindow, id: &str) -> f32 {
    let el =
        testing::ElementHandle::find_by_element_id(ui, id)
            .next()
            .unwrap_or_else(|| panic!("{id} 该在"));
    let page =
        testing::ElementHandle::find_by_element_type_name(
            ui,
            "MusicPage",
        )
        .next()
        .expect("音乐页该在");
    let bottom = |h: &testing::ElementHandle| {
        h.absolute_position().y + h.size().height
    };
    bottom(&page) - bottom(&el)
}

/// 页边距 16 加上一格布局间距 12:没有控制条时,列表底下最多空这么多。
const BARE_BLANK: f32 = 16.0 + 12.0;

/// 没有控制条时,歌单列表一直铺到页底 —— 页尾不再垫一块写死的 100px。
#[test]
fn the_playlist_list_reaches_the_bottom_without_a_bar() {
    let ui = playlists_section();
    ui.global::<Player>().set_has_track(false);

    let blank =
        blank_below(&ui, "MusicPage::playlist-list");
    assert!(
        blank <= BARE_BLANK,
        "没有控制条,列表底下却空着 {blank}px"
    );
}

/// 控制条在时,列表从它底下过去,一直铺到页底。
#[test]
fn the_playlist_list_runs_under_the_bar() {
    let ui = playlists_section();
    ui.global::<Player>().set_has_track(true);

    let blank =
        blank_below(&ui, "MusicPage::playlist-list");
    assert!(
        blank.abs() < 0.5,
        "列表该铺到页底,底下却空着 {blank}px"
    );
}

/// 歌单详情还没有曲目时,空状态独占这一层 —— 不再和一张空列表各分一半。
#[test]
fn an_empty_detail_is_all_empty_state() {
    let ui = playlists_section();
    ui.global::<Player>().set_has_track(false);
    ui.global::<Library>()
        .set_open_playlist_name("睡前".into());

    assert!(
        !present(&ui, "MusicPage::track-list"),
        "一首都没有时摆一张空列表,下半页就是空的"
    );
    let blank = blank_below(&ui, "MusicPage::empty-state");
    assert!(
        blank <= BARE_BLANK,
        "空状态该铺到页底,底下却空着 {blank}px"
    );
}

/// 曲目到了,列表接手整层,空状态退场。
#[test]
fn a_filled_detail_is_all_track_list() {
    let ui = playlists_section();
    ui.global::<Player>().set_has_track(false);
    ui.global::<Library>()
        .set_open_playlist_name("睡前".into());
    ui.global::<Player>().set_tracks(slint::ModelRc::new(
        slint::VecModel::from(
            vec![ui::TrackRow::default()],
        ),
    ));

    assert!(!present(&ui, "MusicPage::empty-state"));
    let blank = blank_below(&ui, "MusicPage::track-list");
    assert!(
        blank <= BARE_BLANK,
        "曲目列表该铺到页底,底下却空着 {blank}px"
    );
}
