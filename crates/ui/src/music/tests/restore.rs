//! 独奏重启后接着上次(用户 2026-11-10 的 6)。

use similar_asserts::assert_eq;

use super::super::fixtures::*;
use super::super::*;

fn saved_head(
    entry_id: Option<i64>,
    play_order: Option<Vec<i64>>,
) -> api::QueueHeadDto {
    api::QueueHeadDto {
        queue_id: 9,
        revision: 2,
        total: 3,
        intent: None,
        report: Some(api::QueueReportDto {
            device_id: "pc".to_owned(),
            epoch: 1,
            state_seq: 4,
            applied_revision: 2,
            entry_id,
            play_order,
            round: 0,
            position_ms: 61_500,
            state: app_core::RemotePlayState::Paused,
            operation: None,
            play: Some(api::PlayProgressDto {
                play_event_id: 77,
                listened_ms: 100_000,
            }),
            source: None,
        }),
    }
}

fn saved_entries() -> Vec<api::QueueEntryDto> {
    ["a", "b", "c"]
        .into_iter()
        .enumerate()
        .map(|(at, id)| api::QueueEntryDto {
            entry_id: 100 + at as i64,
            position: at as i64,
            track: track_with_id(id),
        })
        .collect()
}

/// 照停在第二首的那份检查点恢复。
pub(super) fn restore_second_track(
    ui: &MainWindow,
    deck: &Deck,
) {
    let resume = resume_from(
        &saved_head(Some(101), None),
        saved_entries(),
    )
    .expect("该恢复");
    apply(ui, deck, 9, 2, resume);
}

/// 检查点说停在第二首的 61.5 秒:恢复成那一首那一秒;随机次序照存的那份。
#[test]
fn a_saved_checkpoint_resumes_at_its_track_and_second() {
    let resume = resume_from(
        &saved_head(Some(101), Some(vec![102, 101, 100])),
        saved_entries(),
    )
    .expect("该恢复");

    assert_eq!(resume.index, 1);
    assert_eq!(resume.order, Some(vec![2, 1, 0]));
    assert_eq!(
        resume.position,
        core::time::Duration::from_millis(61_500)
    );
    assert_eq!(resume.entry_ids, vec![100, 101, 102]);
}

/// 没有检查点、或检查点指的条目不在这一版里:不瞎猜。原序的次序不当成随机。
#[test]
fn an_unusable_checkpoint_does_not_resume() {
    assert_eq!(
        resume_from(
            &saved_head(Some(7), None),
            saved_entries()
        ),
        None
    );
    let natural = resume_from(
        &saved_head(Some(100), Some(vec![100, 101, 102])),
        saved_entries(),
    )
    .expect("该恢复");
    assert_eq!(natural.order, None);
}

/// 恢复是停着的:装回队列、指着那一首,不自己出声。
#[test]
fn restoring_points_at_the_track_without_playing() {
    let (ui, deck) = deck_window();
    restore_second_track(&ui, &deck);

    assert_eq!(
        deck.queue.borrow().current().map(|t| t.id.clone()),
        Some("b".to_owned())
    );
    assert_eq!(deck.execution.identity().0, Some(9));
    assert!(!ui.global::<Player>().get_is_playing());
}

/// 恢复接着停下那一段算:同一行起播事件,累计从存下的 100 秒往上加,按下播放出声时
/// 不另记一次起播。跨着重启听够了也算听过(用户 2026-11-10)。
#[test]
fn restoring_continues_the_play_that_was_stopped() {
    let (ui, deck) = deck_window();
    restore_second_track(&ui, &deck);

    let play =
        (*deck.current_play.borrow()).expect("接着那一行");
    assert_eq!(play.id, 77);
    assert!(play.continued, "出声时不另记起播");
    let clock = deck
        .listen_clock
        .get()
        .observe(core::time::Duration::from_millis(63_500));
    assert_eq!(clock.listened_ms(), 102_000);
}

/// 日推、电台起播的那一批,重启恢复后还是日推、电台的:接着跳过听过的、接着续电台;
/// 检查点照样报出它的来源,下一次重启也接得上。
#[test]
fn a_restored_daily_or_radio_queue_keeps_its_source() {
    let (_ui, deck) = deck_window();
    for source in [
        api::QueueSourceDto::Daily,
        api::QueueSourceDto::Fm,
        api::QueueSourceDto::Heart {
            seed: "a".to_owned(),
        },
    ] {
        let mut head = saved_head(Some(101), None);
        head.report.as_mut().expect("有检查点").source =
            Some(source.clone());
        let resume = resume_from(&head, saved_entries())
            .expect("该恢复");
        deck.queue.borrow_mut().replace(
            resume.tracks.clone(),
            resume.index,
            0,
        );

        heard::resume_source(
            &deck,
            resume.source.as_ref().expect("带着来源"),
        );

        assert!(heard::sourced(&deck), "{source:?}");
        assert_eq!(heard::source(&deck), Some(source));
    }
}

/// 检查点报听了多久,事件行留在手上:下一次检查点、这一段结束时还接着报同一行。
#[test]
fn a_checkpoint_reports_the_play_without_letting_it_go() {
    let (_ui, deck) = deck_window();
    let play = CurrentPlay {
        id: 5,
        duration_ms: 200_000,
        continued: false,
    };
    deck.current_play.replace(Some(play));
    deck.listen_clock.set(ListenClock::resumed(
        30_000,
        core::time::Duration::ZERO,
    ));

    checkpoint(&deck, 0);

    assert_eq!(*deck.current_play.borrow(), Some(play));
    assert_eq!(
        report_listened_so_far(&deck),
        Some(api::PlayProgressDto {
            play_event_id: 5,
            listened_ms: 30_000,
        })
    );
}

/// 上次洗好的次序只在这台设备随机开着时接着用;关着就照原序往下放。
#[test]
fn the_saved_order_is_used_only_while_shuffle_is_on() {
    let (ui, deck) = deck_window();
    let saved = || {
        resume_from(
            &saved_head(
                Some(101),
                Some(vec![102, 101, 100]),
            ),
            saved_entries(),
        )
        .expect("该恢复")
    };

    deck.queue.borrow_mut().shuffle(0);
    apply(&ui, &deck, 9, 2, saved());
    assert!(deck.queue.borrow().is_shuffled());
    assert_eq!(deck.queue.borrow().order(), &[2, 1, 0]);

    deck.queue.borrow_mut().unshuffle();
    apply(&ui, &deck, 9, 2, saved());
    assert!(!deck.queue.borrow().is_shuffled());
    assert_eq!(deck.queue.borrow().order(), &[0, 1, 2]);
    assert_eq!(deck.queue.borrow().index(), 1);
}
