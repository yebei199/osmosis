//! 电台:在它的列表上点歌、开在哪一页、放空了怎么等、点开不打断在放的。

use similar_asserts::assert_eq;

use super::super::fixtures::*;
use super::super::*;
use super::grouping::{
    chip_index, faceted_batch, faceted_window,
};
use super::queue_now;
use crate::Shell;

/// 电台在放,摆着 `source` 这个视图,选「夜」再点其中一首。返回电台还在不在放、带什么筛选。
fn pick_filtered_on(
    source: ViewSource,
) -> Option<Vec<app_core::FacetPickDto>> {
    let (ui, deck) = faceted_window(source);
    bind_play(&ui, &deck);
    radio::begin(
        &ui,
        &deck,
        api::RadioMode::Fm,
        faceted_batch().tracks,
    );
    assert!(radio::taste(&deck).is_some());

    ui.global::<Player>()
        .invoke_toggle_chip(chip_index(&ui, "夜 1"));
    ui.global::<Player>().invoke_play("c".into());
    radio::taste(&deck)
}

/// 电台区里选了 chip 再点歌(#166):换出来的那一批仍是电台的,选着的筛选记下来续歌用。
#[test]
fn picking_on_the_radio_list_keeps_the_radio_with_its_filter()
 {
    assert_eq!(
        pick_filtered_on(ViewSource::Radio),
        Some(vec![app_core::FacetPickDto {
            facet: app_core::FacetDto::Tag,
            label: "夜".to_owned(),
        }])
    );
}

/// 点的正是在放的那首(连点去重挡掉,没换批):电台仍在放这一批,筛选照样记下。
#[test]
fn a_deduplicated_pick_on_the_radio_list_still_takes_the_filter()
 {
    let (ui, deck) = faceted_window(ViewSource::Radio);
    radio::begin(
        &ui,
        &deck,
        api::RadioMode::Fm,
        faceted_batch().tracks,
    );
    ui.global::<Player>()
        .invoke_toggle_chip(chip_index(&ui, "夜 1"));

    let batch = deck.queue.borrow().batch();
    radio::adopt(
        &deck,
        batch,
        deck.views.current_source().as_ref(),
    );

    assert_eq!(
        radio::taste(&deck),
        Some(vec![app_core::FacetPickDto {
            facet: app_core::FacetDto::Tag,
            label: "夜".to_owned(),
        }])
    );
}

/// 在别的视图点歌,电台照旧让位。
#[test]
fn picking_elsewhere_still_stops_the_radio() {
    assert_eq!(pick_filtered_on(ViewSource::Daily), None);
}

/// 开电台时用户站在哪,决定这批歌摆上屏还是只进电台自己那份。返回开完之后摆着的视图。
///
/// 只看 `start` 同步做完的那一段:请求在 spawn 出去的协程里,这台窗口不推进它,
/// 不发 HTTP。
fn view_after_radio_start(
    destination: i32,
    open_playlist: &str,
) -> Option<ViewSource> {
    let (ui, deck) = deck_window();
    ui.global::<Shell>().set_destination(destination);
    ui.global::<crate::Library>()
        .set_open_playlist_name(open_playlist.into());
    radio::start(&ui, &deck, api::RadioMode::Fm);
    deck.views.current_source()
}

/// 站在电台区:电台那份当场切上屏,先是加载态。
#[test]
fn starting_the_radio_on_its_page_shows_it() {
    assert_eq!(
        view_after_radio_start(Section::Radio as i32, ""),
        Some(ViewSource::Radio)
    );
}

/// 在别的目的地开(播放页的心动模式):眼前那页不换。
#[test]
fn starting_the_radio_elsewhere_keeps_the_page() {
    assert_eq!(
        view_after_radio_start(Section::Daily as i32, ""),
        None
    );
}

/// 电台区里正开着一张歌单:也不把它换掉。
#[test]
fn starting_the_radio_over_an_open_playlist_keeps_it() {
    assert_eq!(
        view_after_radio_start(Section::Radio as i32, "夜"),
        None
    );
}

/// 电台在放,手上只剩一首。
fn radio_on_its_last_track() -> (MainWindow, Deck) {
    let (ui, deck) = deck_window();
    radio::begin(
        &ui,
        &deck,
        api::RadioMode::Fm,
        vec![track_with_id("a")],
    );
    (ui, deck)
}

/// 电台放空了不算完(线上症状:无歌可放之后再也不续):还是它这一批就接着等。
#[test]
fn a_radio_that_ran_dry_keeps_looking_for_tracks() {
    let (ui, deck) = radio_on_its_last_track();

    after_advance(&ui, &deck, false);

    assert!(radio::stalled(&deck));
    assert!(radio::due(&deck, u64::MAX));
}

/// 一直等不到新歌就放弃:没人听的机器不该整夜问平台。
#[test]
fn a_stalled_radio_gives_up_after_its_tries() {
    let (ui, deck) = radio_on_its_last_track();
    after_advance(&ui, &deck, false);

    for _ in 0..100 {
        radio::settle(&ui, &deck, 0, false, 0);
    }

    assert!(!radio::stalled(&deck));
}

/// 用户点了别的歌,这一批不归电台了,放空也不等。
#[test]
fn a_queue_that_is_not_the_radios_does_not_stall() {
    let (ui, deck) = radio_on_its_last_track();
    deck.queue.borrow_mut().replace(
        vec![track_with_id("b")],
        0,
        0,
    );

    after_advance(&ui, &deck, false);

    assert!(!radio::stalled(&deck));
}

/// 有歌在放:点开电台只摆歌单,不另开一批私人 FM。
#[test]
fn opening_radio_does_not_interrupt_what_is_playing() {
    let (ui, deck) = deck_window();
    ui.global::<Shell>().set_destination(4);
    ui.global::<Player>().set_is_playing(true);

    assert!(
        !radio::starts_fresh(&ui, &deck),
        "有歌在放,不取一批来放"
    );
    radio::open(&ui, &deck);

    assert_eq!(
        deck.views.current_source(),
        Some(ViewSource::Radio)
    );
}

/// 有歌在放时第一次进电台:那份歌单还没取过,页面说「正在取」;取过的就直接摆,
/// 哪怕它是空的。
#[test]
fn the_first_look_at_the_radio_says_it_is_loading() {
    let (ui, deck) = deck_window();
    ui.global::<Shell>().set_destination(4);
    ui.global::<Player>().set_is_playing(true);
    radio::open(&ui, &deck);
    assert!(ui.global::<Player>().get_tracks_loading());

    let ticket =
        deck.views.begin_in_background(ViewSource::Radio);
    let nothing = TracksDto {
        tracks: Vec::new(),
        unavailable: 0,
        hidden: 0,
    };
    deck.views.accept(&ticket, nothing, true);
    radio::open(&ui, &deck);
    assert!(!ui.global::<Player>().get_tracks_loading());
}

/// 暂停着(或重启后恢复)的那一首也不换掉:点开电台只摆歌单。
#[test]
fn opening_radio_keeps_a_paused_queue() {
    let (ui, deck) = deck_window();
    ui.global::<Shell>().set_destination(4);
    deck.queue.borrow_mut().replace(
        vec![track_with_id("a")],
        0,
        0,
    );
    ui.global::<Player>().set_is_playing(false);

    assert!(!radio::starts_fresh(&ui, &deck));
    radio::open(&ui, &deck);

    assert_eq!(queue_now(&deck).as_deref(), Some("a"));
}

/// 什么都没放:点开电台开私人 FM。
#[test]
fn opening_radio_with_nothing_playing_starts_fm() {
    let (ui, deck) = deck_window();
    ui.global::<Shell>().set_destination(4);

    assert!(radio::starts_fresh(&ui, &deck));
    radio::open(&ui, &deck);

    assert!(
        ui.global::<Player>().get_tracks_loading(),
        "什么都没放:开私人 FM,取一批"
    );
}

/// 遥控端在电台区点歌(#186):点进组队列的那些记作交给过播放,
/// 续歌从共享歌单挑歌时不会把它们再续一遍。
#[test]
fn a_pick_on_the_radio_list_in_the_group_hands_its_tracks()
{
    let (ui, deck) = deck_window();
    super::group::wire(&ui, &deck);
    super::group::group_radio_at_its_end(
        &ui,
        &deck,
        ViewSource::Radio,
    );
    let picked =
        super::dispatch::batch_of(&deck, &["c", "d"]);

    let then = radio::follow(
        &deck,
        &picked,
        deck.views.current_source().as_ref(),
    );
    then(Ok(Some((7, 4))));

    let handed = radio::handed(&deck);
    assert!(handed.contains("c") && handed.contains("d"));
}
