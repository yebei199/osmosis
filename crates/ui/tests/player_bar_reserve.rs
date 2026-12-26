//! 守卫(#143):控制条悬在页面上面,内容从它底下滚过去,每一页都得**自己记得**在
//! 内容最后留出 `BarMetrics.page-reserve`(条身 76 + 上下间隙各 20 = 116px)。
//! 整页滚动的三页量那一列长高了多少;音乐页的四种列表滚到底,量最后一行、真点一下。
//!
//! 这些测试本身**认不出**将来新加的目的地 —— 新页不在这份清单里,
//! 没人会为它添一条测试,它们也不会跑到它。真正兜住「新页忘了留空」的
//! 是最后那条 `every_destination_is_either_covered_or_exempted`:它从
//! `Destinations`(导航真正在用的那份条目表)读出目的地总数,与「已覆盖 +
//! 已豁免」的显式清单比对,对不上就挂 —— 逼着新增目的地的人把它加进清单里。

use crate::{present, signed_in};
use i_slint_backend_testing as testing;
use slint::ComponentHandle as _;
use slint::Model as _;
use ui::Library;
use ui::MainWindow;
use ui::Player;
use ui::Shell;

/// `BarMetrics.page-reserve`:条身 76 + 上下两段 20。
const BAR_RESERVE: f32 = 76.0 + 20.0 * 2.0;

fn window(tab: i32) -> MainWindow {
    let ui = signed_in(false);
    ui.global::<Shell>().set_destination(tab);
    ui
}

/// Flickable 型页面(个人页、设置页):留空进 `column` 的 padding,
/// `column` 的 preferred-height 会跟着长 —— 量它在有条、没条两种状态
/// 下的高度差。
fn column_reserve(ui: &MainWindow, column_id: &str) -> f32 {
    let height = |ui: &MainWindow| {
        // 查一次把条件元素逼出来 —— 无头下它们惰性实例化。
        let _ = present(ui, column_id);
        testing::ElementHandle::find_by_element_id(
            ui, column_id,
        )
        .next()
        .unwrap_or_else(|| panic!("{column_id} 该在"))
        .size()
        .height
    };
    ui.global::<Player>().set_has_track(false);
    let without = height(ui);
    ui.global::<Player>().set_has_track(true);
    let with = height(ui);
    with - without
}

#[test]
fn profile_page_reserves_room_for_the_bar() {
    let ui = window(7);
    ui.global::<ui::Profile>().set_loaded(true);

    assert!(
        column_reserve(&ui, "ProfilePage::column")
            >= BAR_RESERVE,
        "个人页忘了照 BarMetrics.page-reserve 留空"
    );
}

#[test]
fn settings_page_reserves_room_for_the_bar() {
    let ui = window(8);

    assert!(
        column_reserve(&ui, "SettingsPage::column")
            >= BAR_RESERVE,
        "设置页忘了照 BarMetrics.page-reserve 留空"
    );
}

#[test]
fn blocked_page_reserves_room_for_the_bar() {
    let ui = window(9);

    assert!(
        column_reserve(&ui, "BlockedPage::column")
            >= BAR_RESERVE,
        "已屏蔽页忘了照 BarMetrics.page-reserve 留空"
    );
}

/// 音乐页的一列有多少行:多到一屏放不下。
const ROWS: usize = 40;
/// 最后一行的 id。
const LAST: &str = "39";

/// 音乐页某个目的地,有条、窗口够宽。
fn music_window(tab: i32) -> MainWindow {
    let ui = window(tab);
    ui.window()
        .set_size(slint::LogicalSize::new(1000.0, 700.0));
    ui.global::<Player>().set_has_track(true);
    ui
}

fn bottom(h: &testing::ElementHandle) -> f32 {
    h.absolute_position().y + h.size().height
}

/// 走 `ms` 毫秒并让界面摆定:`changed`(窗口变宽、出表头)只在时钟走一步时派发。
fn settle(ms: u64) {
    testing::mock_elapsed_time(
        std::time::Duration::from_millis(ms),
    );
}

/// 用滚轮把 `list` 滚到底,交回此刻最靠下的那一行(按行里可点的那块 `touch` 认)。
fn last_row_at_the_end(
    ui: &MainWindow,
    list: &str,
    touch: &str,
) -> testing::ElementHandle {
    // 总长是按看得见的行估的,滚到底要分几下;每一下等动画走完。
    for _ in 0..4 {
        // 每次重新量列表在哪。宽版式的表头要等 `changed width` 派发才出现,把列表往下
        // 推一截:拿摆定之前的位置去滚,指针停在表头上,列表一动不动。
        settle(0);
        let at =
            crate::element(ui, list).absolute_position();
        ui.window().dispatch_event(
            slint::platform::WindowEvent::PointerScrolled {
                position: slint::LogicalPosition::new(
                    at.x + 40.0,
                    at.y + 20.0,
                ),
                delta_x: 0.0,
                delta_y: -100_000.0,
            },
        );
        for _ in 0..10 {
            settle(100);
            let _ = present(ui, touch);
        }
    }
    testing::ElementHandle::find_by_element_id(ui, touch)
        .max_by(|a, b| bottom(a).total_cmp(&bottom(b)))
        .expect("列表里该有行")
}

/// 列表从条底下过去;滚到底时最后一行整行在条的上方,点下去点到的是 `last`。
#[track_caller]
pub fn assert_last_row_clears_the_bar(
    ui: &MainWindow,
    list: &str,
    touch: &str,
    picked: &std::cell::RefCell<String>,
    last: &str,
) {
    let row = last_row_at_the_end(ui, list, touch);
    let bar = crate::element(ui, "PlayerBar::capsule");
    let bar_top = bar.absolute_position().y;
    let reach = bottom(&crate::element(ui, list));
    assert!(
        reach >= bottom(&bar),
        "{list} 底 {reach} 没铺到条底下 {}",
        bottom(&bar)
    );
    assert!(
        bottom(&row) <= bar_top,
        "{list} 的最后一行底 {} 压在条顶 {bar_top} 底下",
        bottom(&row),
    );
    row.mock_single_click(
        slint::platform::PointerEventButton::Left,
    );
    assert_eq!(
        *picked.borrow(),
        last,
        "{list} 滚到底点最后一行,点到的不是它"
    );
}

/// 最近一次点到的是哪一个 id,和记下它的闭包。
pub fn picked() -> (
    std::rc::Rc<std::cell::RefCell<String>>,
    impl Fn(slint::SharedString) + 'static,
) {
    let hit = std::rc::Rc::new(std::cell::RefCell::new(
        String::new(),
    ));
    let sink = hit.clone();
    (hit, move |id| *sink.borrow_mut() = id.to_string())
}

fn rows<T: Clone + 'static>(
    row: impl Fn(slint::SharedString) -> T,
) -> slint::ModelRc<T> {
    let rows: Vec<T> = (0..ROWS)
        .map(|i| row(i.to_string().into()))
        .collect();
    slint::ModelRc::new(slint::VecModel::from(rows))
}

#[test]
fn the_last_track_scrolls_clear_of_the_bar() {
    let ui = music_window(3);
    ui.global::<Player>()
        .set_tracks(rows(|id| crate::track_row(&id)));
    let (hit, pick) = picked();
    ui.global::<Player>().on_play(pick);
    assert_last_row_clears_the_bar(
        &ui,
        "MusicPage::track-list",
        "TrackList::touch",
        &hit,
        LAST,
    );
}

#[test]
fn the_last_playlist_scrolls_clear_of_the_bar() {
    let ui = music_window(1);
    ui.global::<Library>()
        .set_open_playlist_name("".into());
    ui.global::<Library>().set_playlists(rows(|id| {
        ui::PlaylistRow {
            name: id.clone(),
            id,
            ..Default::default()
        }
    }));
    let (hit, pick) = picked();
    ui.global::<Library>()
        .on_open_playlist(move |id, _| pick(id));
    assert_last_row_clears_the_bar(
        &ui,
        "MusicPage::playlist-list",
        "PlaylistList::touch",
        &hit,
        LAST,
    );
}

#[test]
fn the_last_artist_scrolls_clear_of_the_bar() {
    let ui = music_window(2);
    ui.global::<Library>().set_search_tab(1);
    ui.global::<Library>().set_found_artists(rows(|id| {
        ui::ArtistRow {
            name: id.clone(),
            id,
            ..Default::default()
        }
    }));
    let (hit, pick) = picked();
    ui.global::<Library>()
        .on_open_artist(move |id, _| pick(id));
    assert_last_row_clears_the_bar(
        &ui,
        "MusicPage::artist-list",
        "ArtistList::touch",
        &hit,
        LAST,
    );
}

#[test]
fn the_last_download_scrolls_clear_of_the_bar() {
    let ui = music_window(5);
    ui.global::<ui::Downloads>().set_rows(rows(|id| {
        ui::DownloadRow {
            title: id.clone(),
            id,
            ..Default::default()
        }
    }));
    let (hit, pick) = picked();
    ui.global::<ui::Downloads>().on_toggle(pick);
    assert_last_row_clears_the_bar(
        &ui,
        "DownloadManager::files",
        "DownloadManager::entry-touch",
        &hit,
        LAST,
    );
}

/// 绊线:目的地总数必须等于「已覆盖 + 已豁免」这份显式清单的长度。
///
/// `Destinations` 的三组是导航真正在用的那份条目表 —— 新加一个目的地,
/// 这里的行数会跟着涨。清单不会自己跟着涨,于是两边对不上,这条测试就挂:
/// 提醒把新页纳入上面某条测试,或者显式豁免并写明理由。不这样兜底的话,
/// 上面各自钉一页的测试对新目的地视而不见(#143 R-1)。
#[test]
fn every_destination_is_either_covered_or_exempted() {
    let ui = window(0);
    let nav = ui.global::<ui::Destinations>();
    let total = nav.get_listen().row_count()
        + nav.get_library().row_count()
        + nav.get_account().row_count();

    // 覆盖:上面的测试钉住的页面,以及它们各自承载的目的地。
    // 音乐页的七个目的地只摆四种列表,留空都来自 `MusicPage.tail`。
    let covered = [
        ("MusicPage", 7),
        ("ProfilePage", 1),
        ("SettingsPage", 1),
        ("BlockedPage", 1),
    ];
    // 豁免:无。
    let exempted: [&str; 0] = [];
    let claimed: usize =
        covered.iter().map(|(_, n)| n).sum::<usize>()
            + exempted.len();

    assert_eq!(
        total, claimed,
        "目的地总数是 {total},但「覆盖 + 豁免」清单只认领了 {claimed} 个 —— \
         新加的目的地还没被这份清单认领,把它加进 covered 或 exempted(写明理由)"
    );
}
