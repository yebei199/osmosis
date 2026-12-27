//! 共用一个集成测试产物；nextest 为每条测试启动独立进程，隔离 Slint 后端状态。

mod banner;
mod controls;
mod download;
mod facets;
mod fonts;
mod group_capsule;
mod liked;
mod literals;
mod login;
mod lyrics_page;
mod music_list_layout;
mod music_page_highlight;
mod navigation;
#[path = "player_bar/main.rs"]
mod player_bar;
mod player_bar_reserve;
mod playlist_edit;
mod playlists;
mod poster;
mod profile;
mod queue_page;
mod resting_page;
mod search;
mod settings_page;
mod status_strips;
mod theme;
mod thumbnail;
mod viz_effect;
mod words_page;

/// 按 id 找元素,没有就当场失败。
fn element(
    ui: &ui::MainWindow,
    id: &str,
) -> i_slint_backend_testing::ElementHandle {
    i_slint_backend_testing::ElementHandle::find_by_element_id(
        ui, id,
    )
    .next()
    .unwrap_or_else(|| panic!("找不到 {id}"))
}

/// 这个 id 此刻在不在树里。
fn present(ui: &ui::MainWindow, id: &str) -> bool {
    i_slint_backend_testing::ElementHandle::find_by_element_id(
        ui, id,
    )
    .next()
    .is_some()
}

/// 一个从零数起的计数器，和让它加一的闭包。
fn tally()
-> (std::rc::Rc<std::cell::Cell<i32>>, impl Fn() + 'static)
{
    let count = std::rc::Rc::new(std::cell::Cell::new(0));
    let hand = count.clone();
    (count, move || hand.set(hand.get() + 1))
}

/// 登录后的主窗口，版式由 `compact` 直接给定：无头后端里宽度推不出它。
fn signed_in(compact: bool) -> ui::MainWindow {
    i_slint_backend_testing::init_no_event_loop();
    another_signed_in(compact)
}

/// 同上,后端已经装好:一条测试里要开几个窗口时用它,后端一个线程只装得了一次。
fn another_signed_in(compact: bool) -> ui::MainWindow {
    use slint::ComponentHandle;
    let ui = ui::MainWindow::new().expect("建不出主窗口");
    ui.global::<ui::Session>().set_logged_in(true);
    ui.global::<ui::Shell>().set_compact(compact);
    ui
}

/// Build a signed-in player window so pointer events reach the playback page.
fn playback_window(
    width: f32,
    height: f32,
    compact: bool,
) -> ui::MainWindow {
    use slint::ComponentHandle;
    let ui = signed_in(compact);
    ui.window()
        .set_size(slint::LogicalSize::new(width, height));
    ui.global::<ui::Shell>().set_play_page_open(true);
    ui.global::<ui::Player>().set_has_track(true);
    ui
}

/// 一行曲目，只填认得出它的那几样；别的由调用者自己补。
fn track_row(id: &str) -> ui::TrackRow {
    ui::TrackRow {
        id: id.into(),
        title: format!("曲{id}").into(),
        artists: "人".into(),
        duration: "03:00".into(),
        ..Default::default()
    }
}

/// 把当前这一页的列表换成给定的几行。
fn show_tracks(
    ui: &ui::MainWindow,
    rows: Vec<ui::TrackRow>,
) {
    use slint::ComponentHandle;
    ui.global::<ui::Player>().set_tracks(
        slint::ModelRc::new(slint::VecModel::from(rows)),
    );
}

/// 登录后停在曲库第一页，列表里是给定的几行。
fn library_page(rows: Vec<ui::TrackRow>) -> ui::MainWindow {
    use slint::ComponentHandle;
    let ui = signed_in(false);
    ui.global::<ui::Shell>().set_destination(0);
    show_tracks(&ui, rows);
    ui
}

/// 数「拨随机」被喊了几声。
fn count_shuffles(
    ui: &ui::MainWindow,
) -> std::rc::Rc<std::cell::Cell<i32>> {
    use slint::ComponentHandle;
    let (asked, count) = tally();
    ui.global::<ui::Player>().on_shuffle_toggled(count);
    asked
}
