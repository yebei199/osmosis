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
mod nav_glass;
mod navigation;
#[path = "player_bar/main.rs"]
mod player_bar;
mod player_bar_reserve;
mod playlist_edit;
mod playlists;
mod profile;
mod queue_page;
mod search;
mod settings_page;
mod status_strips;
mod theme;
mod thumbnail;
mod viz_effect;
mod wall_view;

/// Build a signed-in player window so pointer events reach the playback page.
fn playback_window(
    width: f32,
    height: f32,
    compact: bool,
) -> ui::MainWindow {
    use slint::ComponentHandle;
    i_slint_backend_testing::init_no_event_loop();
    let ui = ui::MainWindow::new().expect("建不出主窗口");
    ui.window()
        .set_size(slint::LogicalSize::new(width, height));
    ui.global::<ui::Session>().set_logged_in(true);
    ui.global::<ui::Shell>().set_compact(compact);
    ui.global::<ui::Shell>().set_play_page_open(true);
    ui.global::<ui::Player>().set_has_track(true);
    ui
}
