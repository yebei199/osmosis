use similar_asserts::assert_eq;

use super::*;

fn line(
    start_ms: i64,
    end_ms: i64,
    text: &str,
) -> app_core::LyricLineDto {
    app_core::LyricLineDto {
        start_ms,
        end_ms,
        text: text.to_owned(),
        translation: Some(format!("译 {text}")),
    }
}

/// 三句:头两句紧挨着,第二句与第三句之间是一段间奏。
fn sheet() -> Vec<app_core::LyricLineDto> {
    vec![
        line(1_000, 5_000, "one"),
        line(5_000, 9_000, "two"),
        line(20_000, 24_000, "three"),
    ]
}

/// 播放页开着、放着一首有词的歌,歌放到 `at_ms`。
fn singing(
    at_ms: i64,
) -> (MainWindow, FrameLoop, Rc<Calls>) {
    let (ui, frame_loop, _, calls) = setup();
    open_play_page(&ui);
    ui.global::<Player>().set_is_playing(true);
    frame_loop.feeds.lyrics.settle(sheet());
    frame_loop.feeds.lyrics.stage_at(at_ms);
    (ui, frame_loop, calls)
}

/// 同上,但动效已经停着,停下来的那一帧画好了。末一项是此刻。
fn stopped(
    at_ms: i64,
) -> (MainWindow, FrameLoop, Rc<Calls>, Instant) {
    let (ui, mut frame_loop, calls) = singing(at_ms);
    let now = idle();
    frame_loop.frame(&ui, now);
    assert_rests(&ui, &mut frame_loop, &calls, now);
    (ui, frame_loop, calls, now)
}

/// 什么都没变:不画,也不要下一帧。
#[track_caller]
fn assert_rests(
    ui: &MainWindow,
    frame_loop: &mut FrameLoop,
    calls: &Calls,
    now: Instant,
) {
    let drawn = calls.scene.get();
    assert!(!frame_loop.frame(ui, now), "没事还在要帧");
    assert_eq!(calls.scene.get(), drawn, "没事还在画");
}

/// 刚好补画一帧,字直接到位,然后又停下。
#[track_caller]
fn assert_one_still_frame(
    ui: &MainWindow,
    frame_loop: &mut FrameLoop,
    calls: &Calls,
    now: Instant,
) {
    let drawn = calls.scene.get();
    frame_loop.frame(ui, now);
    assert_eq!(calls.scene.get(), drawn + 1, "没有补画");
    assert!(last(calls, |shot| shot.still), "停着还在飞");
    assert_rests(ui, frame_loop, calls, now);
}

/// 最近一次画收到的某一样。
fn last<T>(calls: &Calls, read: impl Fn(&Shot) -> T) -> T {
    read(calls.shots.borrow().last().expect("一次都没画"))
}

/// 整份歌词换了一份才给;译文关着时那一份不带译文。
#[test]
fn verses_are_handed_over_once_per_sheet() {
    let (ui, mut frame_loop, calls) = singing(0);
    let now = Instant::now();
    let mut handed = || {
        frame_loop.frame(&ui, now);
        last(&calls, |shot| shot.verses.clone())
    };

    let whole = handed().expect("第一帧该拿到整份");
    assert_eq!(whole.len(), 3);
    assert_eq!(
        whole[1],
        VizVerse {
            start_ms: 5_000,
            end_ms: 9_000,
            text: "two".to_owned(),
            gloss: Some("译 two".to_owned()),
        }
    );
    assert_eq!(handed(), None, "没换歌词又给了一遍");

    ui.global::<Viz>().set_translation_on(false);
    let bare = handed().expect("关掉译文该重给一份");
    assert!(bare.iter().all(|verse| verse.gloss.is_none()));
    assert_eq!(handed(), None);
}

/// 没有歌词也是一份:空的交过去,上一首的字才撤得下来。
#[test]
fn a_song_without_lyrics_hands_over_an_empty_sheet() {
    let (ui, mut frame_loop, calls) = singing(0);
    frame_loop.frame(&ui, Instant::now());
    frame_loop.feeds.lyrics.settle(Vec::new());

    frame_loop.frame(&ui, Instant::now());

    assert_eq!(
        last(&calls, |shot| shot.verses.clone()),
        Some(Vec::new())
    );
}

/// 动效开着、放着歌:每帧都画,字是飞过去的,位置跟着歌走。
#[test]
fn words_fly_every_frame_while_playing() {
    let (ui, mut frame_loop, calls) = singing(1_000);
    let now = Instant::now();
    for step in 0..3 {
        frame_loop.feeds.lyrics.stage_at(1_000 + 16 * step);
        assert!(frame_loop.frame(&ui, now));
    }
    let shots = calls.shots.borrow();
    let at: Vec<i64> =
        shots.iter().map(|shot| shot.position_ms).collect();
    assert_eq!(at, [1_000, 1_016, 1_032]);
    assert!(shots.iter().all(|shot| !shot.still));
}

/// 到了停止时间:换句、进间奏、跳到别的句各补画一帧;一句之内不画。
#[test]
fn stopped_words_repaint_only_when_the_line_changes() {
    let (ui, mut frame_loop, calls, now) = stopped(2_000);
    frame_loop.feeds.lyrics.stage_at(3_000);
    assert_rests(&ui, &mut frame_loop, &calls, now);

    // 换句、进间奏、间奏之后、往回跳。
    for at_ms in [5_100, 9_100, 20_100, 1_100] {
        frame_loop.feeds.lyrics.stage_at(at_ms);
        assert_one_still_frame(
            &ui,
            &mut frame_loop,
            &calls,
            now,
        );
        assert_eq!(
            last(&calls, |shot| shot.position_ms),
            at_ms
        );
    }
}

/// 飞到一半时到了停止时间:补一帧把这句摆到位,不留半句在半路。
#[test]
fn reaching_the_idle_limit_mid_flight_lands_the_words() {
    let (ui, mut frame_loop, calls) = singing(1_100);
    frame_loop.frame(&ui, Instant::now());
    assert!(!last(&calls, |shot| shot.still));

    assert_one_still_frame(
        &ui,
        &mut frame_loop,
        &calls,
        idle(),
    );
}

/// 「动态效果」关着:还在活跃期里也不逐帧画,换句直接到位。
#[test]
fn words_do_not_fly_with_motion_switched_off() {
    let (ui, mut frame_loop, calls) = singing(2_000);
    ui.global::<Shell>().set_motion_on(false);
    let now = Instant::now();
    let mut drawn = |at_ms| {
        frame_loop.feeds.lyrics.stage_at(at_ms);
        for _ in 0..3 {
            frame_loop.frame(&ui, now);
        }
        assert!(last(&calls, |shot| shot.still));
        calls.scene.get()
    };
    assert_eq!(drawn(2_000), 1);
    assert_eq!(drawn(3_000), 1, "没换句也画了");
    assert_eq!(drawn(5_100), 2, "换句没画");
}

/// 停着时换了歌词、换了字的摆法,各补画一帧。
#[test]
fn stopped_words_follow_new_lyrics_and_a_new_stage() {
    let (ui, mut frame_loop, calls, now) = stopped(2_000);

    frame_loop
        .feeds
        .lyrics
        .settle(vec![line(0, 4_000, "new")]);
    assert_one_still_frame(
        &ui,
        &mut frame_loop,
        &calls,
        now,
    );

    ui.global::<Viz>().set_word_stage(WordStage {
        presence: 0.5,
        ..Default::default()
    });
    assert_one_still_frame(
        &ui,
        &mut frame_loop,
        &calls,
        now,
    );
    assert_eq!(last(&calls, |shot| shot.presence), 0.5);
}

/// 暂停停在按下那一刻:飞到一半的留在半路,位置漂一点也不算跳转。真跳转了就直接到位。
#[test]
fn pausing_freezes_and_a_paused_seek_lands_directly() {
    let (ui, mut frame_loop, calls) = singing(1_100);
    let now = Instant::now();
    frame_loop.frame(&ui, now);

    ui.global::<Player>().set_is_playing(false);
    frame_loop.feeds.lyrics.stage_at(1_130);
    frame_loop.frame(&ui, now);
    let later = idle();
    frame_loop.frame(&ui, later);
    assert_eq!(
        last(&calls, |shot| (shot.still, shot.position_ms)),
        (false, 1_100)
    );
    assert_rests(&ui, &mut frame_loop, &calls, later);

    // 同一句里跳也要补画:原先那帧停在半路。
    frame_loop.feeds.lyrics.stage_at(1_900);
    assert_one_still_frame(
        &ui,
        &mut frame_loop,
        &calls,
        later,
    );
    assert_eq!(
        last(&calls, |shot| shot.position_ms),
        1_900
    );
}

/// 换封面的过渡比活跃期长也要走完,时钟跟着走;收住就停。
#[test]
fn an_unsettled_scene_outlives_the_live_period() {
    let (ui, mut frame_loop, calls, now) = stopped(2_000);
    let second = Duration::from_secs(1);
    calls.settling.set(true);
    frame_loop.feeds.cover.clear(&ui);
    frame_loop.frame(&ui, now);
    let from = last(&calls, |shot| shot.time);

    for step in 1..=4 {
        assert!(
            frame_loop.frame(&ui, now + second * step),
            "第 {step} 秒还没收住,不该停帧"
        );
    }
    let walked = last(&calls, |shot| shot.time) - from;
    assert!(
        (walked - 4.0).abs() < 1e-3,
        "走了 {walked} 秒"
    );

    calls.settling.set(false);
    let end = now + second * 5;
    frame_loop.frame(&ui, end);
    assert_rests(&ui, &mut frame_loop, &calls, end);
}

/// 封面实物不画歌词:停着时换句与它无关。
#[test]
fn the_sleeve_ignores_line_changes() {
    let (ui, mut frame_loop, calls) = singing(2_000);
    ui.global::<Viz>().set_viz_effect(1);
    let now = idle();
    frame_loop.frame(&ui, now);

    frame_loop.feeds.lyrics.stage_at(5_100);

    assert_rests(&ui, &mut frame_loop, &calls, now);
}

/// 走进封面也自己画歌词:停着时换句同样补画一帧。
#[test]
fn the_diorama_follows_line_changes() {
    let (ui, mut frame_loop, calls) = singing(2_000);
    ui.global::<Viz>().set_viz_effect(3);
    let now = idle();
    frame_loop.frame(&ui, now);
    assert_rests(&ui, &mut frame_loop, &calls, now);

    frame_loop.feeds.lyrics.stage_at(5_100);

    assert_one_still_frame(
        &ui,
        &mut frame_loop,
        &calls,
        now,
    );
}

/// 节奏听出来了才给,一份给一次;同一首听得更全了,说清是接着的;换了歌,旧的当场撤掉。
#[test]
fn a_rhythm_is_handed_over_once_per_version() {
    let (ui, mut frame_loop, calls) = singing(0);
    let now = Instant::now();
    let heard = frame_loop.feeds.rhythm.clone();
    let mut handed = |song: &str| {
        ui.global::<Player>().set_now_id(song.into());
        frame_loop.frame(&ui, now);
        last(&calls, |shot| {
            shot.passages.map(|count| (count, shot.refines))
        })
    };
    let rhythm = |count| audio::rhythm::Rhythm {
        passages: vec![
            audio::rhythm::Passage {
                start: 0.0,
                end: 2.0,
                level: -12.0,
                beats: None,
            };
            count
        ],
        loud: -9.0,
    };
    assert_eq!(handed("a"), None, "还没听出来");

    heard.stage("a", rhythm(3));
    assert_eq!(handed("a"), Some((3, true)));
    assert_eq!(handed("a"), None, "同一份又给了一遍");
    heard.stage("a", rhythm(4));
    assert_eq!(handed("a"), Some((4, true)));
    assert_eq!(handed("b"), Some((0, false)), "旧的没撤");
    assert_eq!(handed("b"), None);

    heard.stage("c", rhythm(5));
    assert_eq!(
        handed("c"),
        Some((5, false)),
        "备好的下一首是换歌,不是接着上一首"
    );
}
