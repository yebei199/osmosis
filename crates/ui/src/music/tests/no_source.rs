//! 暂无音源的红心:队列跳过、不预取,点它只说一句;以及歌手规则放过红心。

use similar_asserts::assert_eq;

use super::super::fixtures::*;
use super::super::*;
use super::{queue_now, show_and_queue, shown_ids};

const NOTICE: &str = "暂无音源,服务器会接着找";

fn missing(id: &str) -> TrackDto {
    let mut track = track_with_id(id);
    track.facets.no_source = true;
    track
}

/// 列表与队列都是 a、b(暂无音源)、c,在放 a。
fn a_missing_b_c() -> (MainWindow, Deck) {
    let (ui, deck) = deck_window();
    show_and_queue(
        &ui,
        &deck,
        vec![
            track_with_id("a"),
            missing("b"),
            track_with_id("c"),
        ],
        0,
    );
    (ui, deck)
}

fn banner(ui: &MainWindow) -> String {
    ui.global::<crate::Shell>().get_banner_text().into()
}

/// 自动续播、「下一首」、「上一首」与预取都越过它。
#[test]
fn the_queue_steps_over_it_both_ways() {
    let (ui, deck) = a_missing_b_c();
    assert_eq!(
        playback::advance::upcoming(&deck)
            .map(|track| track.id)
            .as_deref(),
        Some("c")
    );

    playback::advance::advance_auto(&ui, &deck);
    assert_eq!(queue_now(&deck).as_deref(), Some("c"));
    dispatch(&ui, &deck, Intent::Prev);
    assert_eq!(queue_now(&deck).as_deref(), Some("a"));
    dispatch(&ui, &deck, Intent::Next);
    assert_eq!(queue_now(&deck).as_deref(), Some("c"));
}

/// 在列表里点它:说一句,队列与在放的那首都不动。
#[test]
fn tapping_it_only_says_so() {
    let (ui, deck) = a_missing_b_c();
    playback::controls::bind_play(&ui, &deck);
    let batch = deck.queue.borrow().batch();

    ui.global::<Player>().invoke_play("b".into());

    assert_eq!(banner(&ui), NOTICE);
    assert_eq!(deck.queue.borrow().batch(), batch);
    assert_eq!(queue_now(&deck).as_deref(), Some("a"));
}

/// 队列页里点它也一样;没同步过的队列用现编的条目号,第二条是 -2。
#[test]
fn tapping_it_in_the_queue_only_says_so() {
    let (ui, deck) = a_missing_b_c();
    queuepage::bind(&ui, &deck);

    ui.global::<crate::Viz>()
        .invoke_queue_pick("-2".into());

    assert_eq!(banner(&ui), NOTICE);
    assert_eq!(queue_now(&deck).as_deref(), Some("a"));
}

/// 海报上的播放键从第一首放得出来的起;整批都没有音源就说一句。
#[test]
fn play_all_starts_from_a_playable_track() {
    let (ui, deck) = deck_window();
    ui.global::<Player>().set_shuffle_on(false);
    playback::controls::bind_play(&ui, &deck);
    *deck.tracks.borrow_mut() =
        vec![missing("a"), track_with_id("b")];
    ui.global::<Player>().invoke_play_all(false);
    assert_eq!(queue_now(&deck).as_deref(), Some("b"));

    *deck.tracks.borrow_mut() = vec![missing("x")];
    ui.global::<Player>().invoke_play_all(false);
    assert_eq!(banner(&ui), NOTICE);
    assert_eq!(queue_now(&deck).as_deref(), Some("b"));
}

/// 屏蔽歌手:点过红心的留在队列与列表里,别的移走;取消红心后重新被命中。
#[test]
fn blocking_the_artist_keeps_the_liked_ones() {
    let (ui, deck) = a_missing_b_c();
    crate::library::liked::set_liked(
        &deck.liked,
        "a",
        true,
    );
    deck.blocks.borrow_mut().push(app_core::BlockRuleDto {
        id: "1".into(),
        kind: app_core::BlockKind::Artist,
        value: "LiSA".into(),
        label: "LiSA".into(),
    });

    apply_blocks(&ui, &deck);
    let left: Vec<String> = deck
        .queue
        .borrow()
        .tracks()
        .iter()
        .map(|track| track.id.clone())
        .collect();
    assert_eq!(left, ["a"]);

    let whole = || TracksDto {
        tracks: ["a", "b"].map(track_with_id).to_vec(),
        unavailable: 0,
        hidden: 0,
    };
    list::show(&ui, &deck, whole());
    assert_eq!(shown_ids(&ui), ["a"]);
    crate::library::liked::set_liked(
        &deck.liked,
        "a",
        false,
    );
    list::show(&ui, &deck, whole());
    assert!(shown_ids(&ui).is_empty());
}
