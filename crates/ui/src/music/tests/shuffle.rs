//! 随机的开局、落盘,与海报上那两颗播放键。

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
