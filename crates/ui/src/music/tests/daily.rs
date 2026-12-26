//! 日推:原地刷新、滚到在放的那首、按推荐日分段。

use similar_asserts::assert_eq;

use super::super::fixtures::*;
use super::super::*;
use super::grouping::{
    chip_index, faceted_batch, faceted_window, headers,
    queue_ids,
};
use super::restore::restore_second_track;
use super::{batch, shown_ids};
use crate::Shell;

/// 停在日推那一页,今天的已经取过,分组条接好了。
fn daily_page() -> (MainWindow, Deck) {
    let (ui, deck) = deck_window_pumped();
    facets::bind(&ui, &deck);
    deck.last_daily
        .set(Some(daily_day(chrono::Utc::now())));
    ui.global::<Shell>().set_destination(0);
    (ui, deck)
}

/// 日推摆着、选了「夜」:刷新时筛选留着,磁盘上那份旧的一帧都不摆。
#[test]
fn refreshing_the_shown_daily_keeps_chips_and_skips_the_disk_copy()
 {
    let (ui, deck) = daily_page();
    let (ticket, shown) =
        deck.views.begin(ViewSource::Daily);
    project(&ui, &deck, shown);
    deck.views.accept(&ticket, faceted_batch(), true);
    show(&ui, &deck, faceted_batch());
    ui.global::<Player>()
        .invoke_toggle_chip(chip_index(&ui, "夜 1"));
    let seen = Rc::new(RefCell::new(Vec::new()));
    let probe = seen.clone();
    let weak = ui.as_weak();

    fetch_daily_from(
        &ui.as_weak(),
        &deck,
        async { Some(batch(&["stale"])) },
        async move {
            if let Some(ui) = weak.upgrade() {
                *probe.borrow_mut() = shown_ids(&ui);
            }
            let mut fresh = faceted_batch();
            fresh.tracks.push(track_with_id("d"));
            Ok(fresh)
        },
    );

    assert_eq!(
        *seen.borrow(),
        vec!["c"],
        "等网络时摆着内存里那份"
    );
    assert_eq!(ui.global::<Player>().get_chosen_count(), 1);
    assert_eq!(shown_ids(&ui), vec!["c"]);
}

/// 上面少了一首(听过了挪走):眼前那一行不跟着跳。
#[test]
fn a_row_leaving_above_keeps_the_visible_row_in_place() {
    let (ui, deck) = faceted_window(ViewSource::Daily);
    let row = ui.global::<Player>().get_track_row_height();
    // 视口顶在第三行 c
    ui.global::<Player>().set_list_scroll_y(-2.0 * row);

    let mut fresh = faceted_batch();
    fresh.tracks.remove(0);
    show(&ui, &deck, fresh);

    assert_eq!(
        ui.global::<Player>().get_list_scroll_to(),
        row
    );
}

/// 打开日推:滚到在放的那一首,上面留一行。
#[test]
fn opening_daily_scrolls_to_the_track_now_playing() {
    let (ui, deck) = daily_page();
    ui.global::<Player>().set_now_id("d".into());
    let row = ui.global::<Player>().get_track_row_height();

    fetch_daily_from(
        &ui.as_weak(),
        &deck,
        async { None },
        async { Ok(batch(&["a", "b", "c", "d", "e"])) },
    );

    assert_eq!(
        ui.global::<Player>().get_list_scroll_to(),
        2.0 * row
    );
    assert!(!deck.reveal_now.get(), "只滚这一次");
}

/// 重启后先打开日推、恢复后才知道在放哪首:行先到就等它,它一到就滚过去,仍只滚一次。
#[test]
fn daily_scrolls_to_the_restored_track_once_it_is_known() {
    let (ui, deck) = daily_page();
    let row = ui.global::<Player>().get_track_row_height();
    fetch_daily_from(
        &ui.as_weak(),
        &deck,
        async { None },
        async { Ok(batch(&["x", "y", "z", "a", "b"])) },
    );
    assert_eq!(
        ui.global::<Player>().get_list_scroll_to(),
        0.0
    );
    assert!(
        deck.reveal_now.get(),
        "还不知道在放哪首,接着等"
    );

    restore_second_track(&ui, &deck);

    assert_eq!(
        ui.global::<Player>().get_list_scroll_to(),
        3.0 * row
    );
    assert!(!deck.reveal_now.get(), "只滚这一次");
}

/// 推荐日的说法:今天、昨天、几月几号,跨年带年份。
#[test]
fn daily_days_read_as_today_yesterday_or_a_date() {
    let today =
        chrono::NaiveDate::from_ymd_opt(2026, 11, 10)
            .expect("日子");
    let label = |day| facets::day_label(day, today);

    assert_eq!(label("2026-11-10"), "今天");
    assert_eq!(label("2026-11-09"), "昨天");
    assert_eq!(label("2026-11-01"), "11月1日");
    assert_eq!(label("2025-12-31"), "2025年12月31日");
}

/// 日推列表按推荐日分段。
#[test]
fn the_daily_list_is_split_by_day() {
    let (ui, deck) = deck_window();
    let today = daily_day(chrono::Utc::now());
    let yesterday = today - chrono::Duration::days(1);
    let mut picks = batch(&["a", "b", "c"]);
    for (track, day) in picks
        .tracks
        .iter_mut()
        .zip([today, today, yesterday])
    {
        track.facets.picked_on = Some(day.to_string());
    }
    let (_ticket, shown) =
        deck.views.begin(ViewSource::Daily);
    project(&ui, &deck, shown);
    show(&ui, &deck, picks);

    assert_eq!(
        headers(&ui),
        vec!["今天 2 首", "昨天 1 首"]
    );
    assert_eq!(queue_ids(&deck), vec!["a", "b", "c"]);
}
