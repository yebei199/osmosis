//! 随机的开局、落盘,海报上那两颗播放键,与服务端排的次序怎么换上。

use std::cell::{Cell, RefCell};
use std::future::{Ready, ready};
use std::time::Duration;

use i_slint_backend_testing::mock_elapsed_time;
use similar_asserts::assert_eq;

use super::super::fixtures::*;
use super::super::*;
use super::dispatch::SETTINGS_FILE;

/// 控制条与点歌都接上的一副,随机从存着的那一位开局。
fn wired(
    saved: bool,
) -> (crate::MainWindow, crate::music::Deck) {
    // 先开窗口:它把设置的落点挪进临时目录,倒过来写的就是本机真的那份
    let (ui, deck) = deck_window();
    api::settings::save(&api::settings::Settings {
        shuffle: saved,
        ..api::settings::load()
    });
    playback::controls::bind_play(&ui, &deck);
    playback::controls::bind_controls(&ui, &deck);
    *deck.tracks.borrow_mut() =
        ["a", "b", "c"].map(track_with_id).to_vec();
    (ui, deck)
}

fn now_id(deck: &crate::music::Deck) -> Option<String> {
    deck.queue
        .borrow()
        .current()
        .map(|track| track.id.clone())
}

/// 开局照这台设备存着的来,拨一下当场存回去。
fn assert_opens_and_saves(saved: bool) {
    let _file = SETTINGS_FILE
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let (ui, deck) = wired(saved);
    let player = ui.global::<crate::Player>();
    assert_eq!(player.get_shuffle_on(), saved);
    assert_eq!(deck.queue.borrow().is_shuffled(), saved);

    player.invoke_shuffle_toggled();

    assert_eq!(player.get_shuffle_on(), !saved);
    assert_eq!(api::settings::load().shuffle, !saved);
}

#[test]
fn a_device_that_left_shuffle_on_opens_with_it_on() {
    assert_opens_and_saves(true);
}

#[test]
fn a_device_that_left_shuffle_off_opens_with_it_off() {
    assert_opens_and_saves(false);
}

/// 两颗播放键各把随机拨成自己那样;不随机就从第一首放。
#[test]
fn each_play_key_sets_its_own_order() {
    let _file = SETTINGS_FILE
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let (ui, deck) = wired(true);
    // 开着按两种、关着按两种
    for asked in [true, false, false, true] {
        ui.global::<crate::Player>().invoke_play_all(asked);
        // 随机那颗先等服务端的次序,这里没人答,等满了照放
        mock_elapsed_time(Duration::from_secs(1));

        assert_eq!(
            deck.queue.borrow().is_shuffled(),
            asked
        );
        assert_eq!(deck.queue.borrow().tracks().len(), 3);
        assert!(now_id(&deck).is_some());
        if !asked {
            assert_eq!(now_id(&deck).as_deref(), Some("a"));
        }
    }
}

/// 空列表按播放什么都不发生,也不去动随机。
#[test]
fn playing_an_empty_list_changes_nothing() {
    let _file = SETTINGS_FILE
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let (ui, deck) = wired(true);
    deck.tracks.borrow_mut().clear();

    ui.global::<crate::Player>().invoke_play_all(false);

    assert!(deck.queue.borrow().is_shuffled());
    assert_eq!(now_id(&deck), None);
}

/// 组里换了一版队列:在放的那条还在就停在它上面,这台设备自己的随机开关不跟着丢。
#[test]
fn a_group_copy_keeps_the_track_and_the_switch() {
    let (_ui, deck) = deck_window();
    let copy = |ids: &[(i64, &str)]| {
        ids.iter()
            .enumerate()
            .map(|(at, (entry_id, id))| {
                api::QueueEntryDto {
                    entry_id: *entry_id,
                    position: at as i64,
                    track: track_with_id(id),
                }
            })
            .collect::<Vec<_>>()
    };
    let adopt = |revision, ids: &[(i64, &str)]| {
        playback::group::adopt_copy(
            &deck,
            7,
            revision,
            copy(ids),
        );
    };
    deck.queue.borrow_mut().shuffle(0);

    adopt(1, &[(10, "a"), (11, "b")]);
    adopt(2, &[(12, "c"), (10, "a"), (11, "b")]);

    assert_eq!(now_id(&deck).as_deref(), Some("a"));
    assert!(deck.queue.borrow().is_shuffled());
}

type Answer = Ready<Result<Vec<u32>, api::ApiError>>;

fn answer(order: &[u32]) -> Answer {
    ready(Ok(order.to_vec()))
}

/// 四首、开着随机、播放次序摆成原序,在放第一首。
fn dealt_deck() -> (crate::MainWindow, crate::music::Deck) {
    let (ui, deck) = deck_window_pumped();
    {
        let mut queue = deck.queue.borrow_mut();
        queue.replace(
            ["a", "b", "c", "d"]
                .map(track_with_id)
                .to_vec(),
            0,
            0,
        );
        assert!(
            queue.restore_order(vec![0, 1, 2, 3], true)
        );
    }
    (ui, deck)
}

/// 问的是还没放的那几首;答案到了按它换上,在放的那首不动。
#[test]
fn an_answer_reorders_what_is_ahead() {
    let (ui, deck) = dealt_deck();
    let asked = RefCell::new(Vec::new());

    crate::music::shuffle::ask_with(&ui, &deck, |ids| {
        *asked.borrow_mut() = ids;
        answer(&[2, 0, 1])
    });

    assert_eq!(asked.into_inner(), ["b", "c", "d"]);
    assert_eq!(deck.queue.borrow().order(), &[0, 3, 1, 2]);
    assert_eq!(now_id(&deck).as_deref(), Some("a"));
}

/// 问不到就维持等概率洗出来的那一份。
#[test]
fn a_failed_request_leaves_the_order_alone() {
    let (ui, deck) = dealt_deck();

    crate::music::shuffle::ask_with(&ui, &deck, |_| {
        ready(Err(api::ApiError::Transport(
            "断网".to_owned(),
        )))
    });

    assert_eq!(deck.queue.borrow().order(), &[0, 1, 2, 3]);
}

/// 组的次序归服务端:在组里一次都不问。
#[test]
fn a_member_never_asks() {
    let (ui, deck) = dealt_deck();
    deck.group
        .assume(Some(super::group::state(&["pc"], true)));
    let asked = Cell::new(false);

    crate::music::shuffle::ask_with(&ui, &deck, |_| {
        asked.set(true);
        answer(&[2, 0, 1])
    });

    assert!(!asked.get());
}

/// 随机播放键问到了次序:从它的第一首放起,整批照它排。
#[test]
fn the_shuffle_key_plays_in_the_dealt_order() {
    let (ui, deck) = deck_window_pumped();
    deck.queue.borrow_mut().shuffle(0);
    ui.global::<crate::Player>().set_shuffle_on(true);
    let tracks =
        ["a", "b", "c"].map(track_with_id).to_vec();
    *deck.tracks.borrow_mut() = tracks.clone();

    crate::music::shuffle::play_dealt(
        &ui,
        &deck,
        tracks,
        |_| answer(&[2, 0, 1]),
    );

    assert_eq!(now_id(&deck).as_deref(), Some("c"));
    assert_eq!(deck.queue.borrow().order(), &[2, 0, 1]);
}

/// 随机播放键最多等 1 秒,等不到照样放。
#[test]
fn the_shuffle_key_plays_anyway_after_a_second() {
    let _file = SETTINGS_FILE
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let (ui, deck) = wired(true);

    ui.global::<crate::Player>().invoke_play_all(true);
    mock_elapsed_time(Duration::from_millis(900));
    assert_eq!(now_id(&deck), None);

    mock_elapsed_time(Duration::from_millis(100));

    assert!(now_id(&deck).is_some());
    assert_eq!(deck.queue.borrow().tracks().len(), 3);
    assert!(deck.queue.borrow().is_shuffled());
}

/// 等的时候用户点了别的歌:那一下作废。
#[test]
fn a_tap_while_waiting_wins_over_the_shuffle_key() {
    let _file = SETTINGS_FILE
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let (ui, deck) = wired(true);
    let player = ui.global::<crate::Player>();

    player.invoke_play_all(true);
    player.invoke_play("b".into());
    let batch = deck.queue.borrow().batch();
    mock_elapsed_time(Duration::from_secs(1));

    assert_eq!(now_id(&deck).as_deref(), Some("b"));
    assert_eq!(deck.queue.borrow().batch(), batch);
}

/// 等的时候翻到别的页去了:按下时那一批照放,也仍认得是从每日推荐点的。
#[test]
fn leaving_the_page_while_waiting_still_plays() {
    let _file = SETTINGS_FILE
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let (ui, deck) = wired(true);
    deck.views.show(ViewSource::Daily);

    ui.global::<crate::Player>().invoke_play_all(true);
    deck.views.show(ViewSource::Recent);
    *deck.tracks.borrow_mut() = vec![track_with_id("z")];
    mock_elapsed_time(Duration::from_secs(1));

    assert_eq!(deck.queue.borrow().tracks().len(), 3);
    assert_eq!(
        crate::music::heard::source(&deck),
        Some(api::QueueSourceDto::Daily)
    );
}

/// 次序换过之后,备好的那一份只有仍是下一首时才留着。
#[test]
fn a_prefetch_that_is_no_longer_next_is_dropped() {
    let slot = RefCell::new(Some(("a".to_owned(), 1)));

    playback::advance::drop_stale(&slot, Some("a"));
    assert_eq!(*slot.borrow(), Some(("a".to_owned(), 1)));

    for next in [Some("b"), None] {
        *slot.borrow_mut() = Some(("a".to_owned(), 1));
        playback::advance::drop_stale(&slot, next);
        assert_eq!(*slot.borrow(), None);
    }
}
