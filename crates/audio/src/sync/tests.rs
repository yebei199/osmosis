//! 同步播放的规则与同步源。
//!
//! 媒体采样率一律取 1000Hz:一帧就是一毫秒，数字读得出来。媒体的第 n 帧的值就是 n,
//! 吐出来的是媒体的哪一帧一眼看得见。

use std::sync::{Arc, Mutex};
use std::time::Duration;

use rodio::source::SeekError;
use rodio::{ChannelCount, SampleRate};
use similar_asserts::assert_eq;

use super::*;

const RATE: f64 = 1000.0;
const MS: i64 = 1_000_000;

// ── 时间线 ──

fn follow(
    at_ns: i64,
    media_ns: i64,
    playing: bool,
    start_ns: i64,
) -> Target {
    Target::Follow {
        anchor: Anchor { at_ns, media_ns },
        playing,
        start_ns,
    }
}

/// 起播之后按锚点线性往前走;起播之前、暂停着、不跟时间线，都是「不该出声」。
#[test]
fn the_timeline_maps_a_moment_to_a_media_position() {
    let target =
        follow(10_000 * MS, 5_000 * MS, true, 10_000 * MS);
    assert_eq!(
        target.desired(10_500 * MS),
        Some(5_500 * MS)
    );
    assert_eq!(
        target.desired(9_900 * MS),
        None,
        "还没到起播"
    );

    let paused = follow(10_000 * MS, 5_000 * MS, false, 0);
    assert_eq!(paused.desired(10_500 * MS), None, "暂停着");
    assert_eq!(Target::Free.desired(10_500 * MS), None);
}

/// 校时微调锚点时，起播那一刻不跟着动：早已开始的，锚点挪到未来也还是在放。
#[test]
fn a_later_anchor_does_not_undo_a_start_that_already_happened()
 {
    let target =
        follow(20_000 * MS, 15_000 * MS, true, 10_000 * MS);
    assert_eq!(
        target.desired(19_000 * MS),
        Some(14_000 * MS)
    );
}

#[test]
fn until_start_counts_down_only_before_the_start() {
    let target = follow(10_000 * MS, 0, true, 10_000 * MS);
    assert_eq!(
        target.until_start(9_000 * MS),
        Some(1_000 * MS)
    );
    assert_eq!(target.until_start(10_000 * MS), None);
    assert_eq!(
        follow(10_000 * MS, 0, false, 10_000 * MS)
            .until_start(9_000 * MS),
        None
    );
    assert_eq!(Target::Free.until_start(0), None);
}

// ── 跟随器 ──

/// 已经跟上时间线的跟随器:第一块对齐之后才算在跟。
fn running(target: &Target, present_ns: i64) -> Follower {
    let mut follower = Follower::default();
    let want = target.desired(present_ns).expect("在放")
        as f64
        * RATE
        / 1e9;
    let _ =
        follower.decide(target, present_ns, want, RATE, 10);
    let _ =
        follower.decide(target, present_ns, want, RATE, 10);
    follower
}

/// 不跟时间线就照放，一帧一帧往下走。
#[test]
fn free_playback_just_plays() {
    let mut follower = Follower::default();
    assert_eq!(
        follower.decide(&Target::Free, 0, 123.0, RATE, 10),
        Decision::Play {
            step: 1.0,
            muted: false
        }
    );
}

/// 落后得不多(缓冲里就有)就往前丢帧，落后太多就 seek;超前不多就静音等着，超前太多也 seek
/// (退不回去)。超前 100ms 从前也走 seek,#145 起改成等:seek 换通道之后必然断流再跳。
#[test]
fn a_large_error_skips_or_seeks() {
    let target = follow(0, 0, true, 0);
    let now = 10_000 * MS; // 该在媒体第 10 秒

    let mut behind_a_little = Follower::default();
    assert_eq!(
        behind_a_little
            .decide(&target, now, 9_000.0, RATE, 10),
        Decision::Skip { frames: 1_000 }
    );

    let mut behind_a_lot = Follower::default();
    assert_eq!(
        behind_a_lot.decide(&target, now, 0.0, RATE, 10),
        Decision::Seek {
            to_frames: 10_000.0
        }
    );

    let mut ahead_a_little = Follower::default();
    assert_eq!(
        ahead_a_little
            .decide(&target, now, 10_100.0, RATE, 10),
        Decision::Wait { frames: 100 }
    );

    let mut ahead_a_lot = Follower::default();
    assert_eq!(
        ahead_a_lot
            .decide(&target, now, 11_000.0, RATE, 10),
        Decision::Seek {
            to_frames: 10_000.0
        }
    );
}

/// 小误差用 ±0.1% 以内的速率慢慢追，方向对：超前就放慢，落后就加快。
#[test]
fn a_small_error_nudges_the_rate_within_bounds() {
    let target = follow(0, 0, true, 0);
    let now = 10_000 * MS;
    let mut follower = running(&target, now);

    let Decision::Play { step, muted } =
        follower.decide(&target, now, 10_002.0, RATE, 10)
    else {
        panic!("小误差该照放");
    };
    assert!(!muted, "已经对齐过了，小误差不该静音");
    assert!(
        (1.0 - MAX_CORR..1.0).contains(&step),
        "超前 2ms 该放慢: {step}"
    );

    let Decision::Play { step, .. } =
        follower.decide(&target, now, 9_998.0, RATE, 10)
    else {
        panic!("小误差该照放");
    };
    assert!(
        step > 1.0 && step <= 1.0 + MAX_CORR,
        "落后 2ms 该加快: {step}"
    );
}

/// 跳过之后先静音，误差回到对齐判据以内才出声：不放出一段错位的声音。
#[test]
fn after_a_jump_it_stays_muted_until_aligned() {
    let target = follow(0, 0, true, 0);
    let now = 10_000 * MS;
    let mut follower = Follower::default();
    let _ =
        follower.decide(&target, now, 9_000.0, RATE, 10); // 丢帧

    assert!(
        matches!(
            follower
                .decide(&target, now, 10_003.0, RATE, 10),
            Decision::Play { muted: true, .. }
        ),
        "误差 3ms,还没对齐"
    );
    assert!(
        matches!(
            follower
                .decide(&target, now, 10_001.0, RATE, 10),
            Decision::Play { muted: false, .. }
        ),
        "误差 1ms,对齐了"
    );
}

/// 起播那一刻落在这一块里：先出这么多帧静音，下一帧就从起播位置开始。
#[test]
fn a_start_inside_the_block_holds_for_the_lead_frames() {
    let target =
        follow(10_004 * MS, 500 * MS, true, 10_004 * MS);
    let mut follower = Follower::default();
    assert_eq!(
        follower.decide(
            &target,
            10_000 * MS,
            500.0,
            RATE,
            10
        ),
        Decision::Hold {
            lead_frames: Some(4)
        }
    );
    assert_eq!(
        Follower::default().decide(
            &target,
            9_000 * MS,
            500.0,
            RATE,
            10
        ),
        Decision::Hold { lead_frames: None },
        "起播还远，这一块整块静音"
    );
}

/// 还没起播，但手上不在起播位置：先 seek 过去备着。
#[test]
fn before_the_start_it_prepares_at_the_start_position() {
    let target =
        follow(10_000 * MS, 500 * MS, true, 10_000 * MS);
    assert_eq!(
        Follower::default().decide(
            &target,
            9_000 * MS,
            0.0,
            RATE,
            10
        ),
        Decision::Seek { to_frames: 500.0 }
    );
}

/// 暂停着：停在锚点位置，不在就 seek 过去。
#[test]
fn paused_it_holds_at_the_anchor() {
    let target = follow(10_000 * MS, 500 * MS, false, 0);
    assert_eq!(
        Follower::default().decide(
            &target,
            12_000 * MS,
            500.0,
            RATE,
            10
        ),
        Decision::Hold { lead_frames: None }
    );
    assert_eq!(
        Follower::default().decide(
            &target,
            12_000 * MS,
            90.0,
            RATE,
            10
        ),
        Decision::Seek { to_frames: 500.0 }
    );
}

// ── 同步源 ──

/// 测试用的媒体：第 n 帧每个声道的值都是 n;可以指定第几次拉取欠载;记下 seek。
struct FakeFeed {
    frames: usize,
    channels: u16,
    cursor: usize,
    pulls: usize,
    starve_on: Vec<usize>,
    seeks: Arc<Mutex<Vec<Duration>>>,
    /// 跳不动：解码线程已经收工(曲尾最后几秒只剩缓冲，#145)。
    seek_fails: bool,
}

impl FakeFeed {
    fn mono(frames: usize) -> Self {
        Self {
            frames,
            channels: 1,
            cursor: 0,
            pulls: 0,
            starve_on: Vec::new(),
            seeks: Arc::default(),
            seek_fails: false,
        }
    }
}

impl Feed for FakeFeed {
    fn pull(&mut self) -> Pulled {
        self.pulls += 1;
        if self.starve_on.contains(&self.pulls) {
            return Pulled::Starved;
        }
        let frame =
            self.cursor / usize::from(self.channels);
        if frame >= self.frames {
            return Pulled::End;
        }
        self.cursor += 1;
        Pulled::Sample(frame as f32)
    }

    fn seek(
        &mut self,
        to: Duration,
    ) -> Result<(), SeekError> {
        self.seeks.lock().unwrap().push(to);
        if self.seek_fails {
            return Err(SeekError::NotSupported {
                underlying_source: "FakeFeed",
            });
        }
        let frame =
            (to.as_secs_f64() * RATE).round() as usize;
        self.cursor = frame * usize::from(self.channels);
        Ok(())
    }

    fn channels(&self) -> ChannelCount {
        ChannelCount::new(self.channels).unwrap()
    }

    fn sample_rate(&self) -> SampleRate {
        SampleRate::new(RATE as u32).unwrap()
    }
}

fn take(
    source: &mut impl Iterator<Item = f32>,
    n: usize,
) -> Vec<f32> {
    (0..n)
        .map(|_| source.next().expect("还没放完"))
        .collect()
}

fn values(from: usize, n: usize) -> Vec<f32> {
    (from..from + n).map(|v| v as f32).collect()
}

/// 不跟时间线：媒体原样往下放，位置跟着走。
#[test]
fn free_playback_passes_the_media_through() {
    let shared = SyncShared::new();
    let mut source = SyncSource::new(
        FakeFeed::mono(100),
        shared.clone(),
    );

    assert_eq!(take(&mut source, 10), values(0, 10));
    assert_eq!(shared.position(), Duration::from_millis(9));
}

/// 多声道按帧交错，一帧的几个声道一起走。
#[test]
fn channels_stay_interleaved() {
    let shared = SyncShared::new();
    let feed = FakeFeed {
        channels: 2,
        ..FakeFeed::mono(100)
    };
    let mut source = SyncSource::new(feed, shared);

    assert_eq!(
        take(&mut source, 6),
        vec![0.0, 0.0, 1.0, 1.0, 2.0, 2.0]
    );
}

/// 欠载时吐静音，但位置不往前走：那段时间媒体一帧都没放。
#[test]
fn a_starved_feed_does_not_advance_the_position() {
    let shared = SyncShared::new();
    let feed = FakeFeed {
        starve_on: vec![4, 5],
        ..FakeFeed::mono(100)
    };
    let mut source = SyncSource::new(feed, shared.clone());

    assert_eq!(
        take(&mut source, 7),
        vec![0.0, 1.0, 2.0, 0.0, 0.0, 3.0, 4.0]
    );
    assert_eq!(shared.position(), Duration::from_millis(4));
    assert_eq!(
        shared.report().starves,
        1,
        "连着两次拉不到算一次欠载"
    );
}

/// 放了三帧之后停住的一路。
fn paused_after_three()
-> (Arc<SyncShared>, SyncSource<FakeFeed>) {
    let shared = SyncShared::new();
    let mut source = SyncSource::new(
        FakeFeed::mono(100),
        shared.clone(),
    );
    take(&mut source, 3);
    shared.pause();
    (shared, source)
}

/// 暂停：不出声、不消耗媒体;继续之后从停下的地方接着放。
#[test]
fn pausing_holds_the_media_in_place() {
    let (shared, mut source) = paused_after_three();
    assert!(shared.is_paused());
    assert_eq!(take(&mut source, 4), vec![0.0; 4]);

    shared.resume();
    assert_eq!(take(&mut source, 2), values(3, 2));
}

/// 跳转请求在下一次被拉时执行，裁决如实回来，之后吐的就是那一刻的媒体。
#[test]
fn a_seek_request_is_carried_out_on_the_next_pull() {
    let shared = SyncShared::new();
    let feed = FakeFeed::mono(100);
    let seeks = feed.seeks.clone();
    let mut source = SyncSource::new(feed, shared.clone());
    take(&mut source, 3);

    let verdict =
        shared.request_seek(Duration::from_millis(50));
    assert_eq!(take(&mut source, 2), values(50, 2));
    assert!(verdict.try_recv().expect("该有裁决").is_ok());
    assert_eq!(
        *seeks.lock().unwrap(),
        vec![Duration::from_millis(50)]
    );
    assert_eq!(
        shared.position(),
        Duration::from_millis(51)
    );
}

/// 暂停着跳：不出声，但位置当场就是跳到的那一刻 —— 进度条停着的时候也得对。
#[test]
fn a_seek_while_paused_moves_the_position_at_once() {
    let (shared, mut source) = paused_after_three();

    let _verdict =
        shared.request_seek(Duration::from_millis(50));

    assert_eq!(take(&mut source, 2), vec![0.0; 2]);
    assert_eq!(
        shared.position(),
        Duration::from_millis(50)
    );
}

/// 预定起播：先备到起播位置，起播那一刻之前全是静音，起播那一帧正好是起播位置。
#[test]
fn a_scheduled_start_begins_on_the_exact_frame() {
    let shared = SyncShared::new();
    let mut source = SyncSource::new(
        FakeFeed::mono(1_000),
        shared.clone(),
    );
    let present = 5_000 * MS;
    shared.set_target(follow(
        present + 10 * MS,
        20 * MS,
        true,
        present + 10 * MS,
    ));
    shared.block(present, 32);

    let mut expected = vec![0.0; 10];
    expected.extend(values(20, 5));
    assert_eq!(take(&mut source, 15), expected);
}

/// 已经开始的时间线上落后了:往前丢帧追上，追上之前静音，对齐之后照常出声。
#[test]
fn falling_behind_a_running_timeline_skips_ahead_silently()
{
    let shared = SyncShared::new();
    let mut source = SyncSource::new(
        FakeFeed::mono(1_000),
        shared.clone(),
    );
    let present = 5_000 * MS;
    // 该在媒体第 100 帧,手上在第 0 帧
    shared.set_target(follow(present, 100 * MS, true, 0));
    shared.block(present, 5);
    assert_eq!(
        take(&mut source, 5),
        vec![0.0; 5],
        "丢帧之后还在对齐，不出声"
    );

    shared.block(present + 5 * MS, 5);
    assert_eq!(
        take(&mut source, 3),
        values(105, 3),
        "对齐了，照常出声"
    );
}

/// 小误差靠速率修正：超前时读得慢一点，一千帧少读一帧。
#[test]
fn a_small_lead_is_absorbed_by_reading_slower() {
    let shared = SyncShared::new();
    let feed = FakeFeed::mono(10_000);
    let mut source = SyncSource::new(feed, shared.clone());
    let present = 5_000 * MS;
    // 起播就在这一刻，起播位置第 0 帧
    shared.set_target(follow(present, 0, true, present));
    shared.block(present, 1_000);
    take(&mut source, 1_000);
    // 过了一秒，时间线说该在第 998 帧,手上在第 1000 帧:超前 2ms
    shared.set_target(follow(
        present,
        -2 * MS,
        true,
        present,
    ));
    shared.block(present + 1_000 * MS, 1_000);
    take(&mut source, 1_000);

    let at = shared.position().as_secs_f64() * RATE;
    assert!(
        at < 1_999.5,
        "该读得慢一点,实际读到第 {at} 帧"
    );
}

/// 每一块记下「这一块第一帧的呈现时刻 ↔ 它是媒体的第几纳秒」:主端据此把实际播放写成计划。
#[test]
fn each_block_pairs_its_presentation_time_with_the_media_position()
 {
    let shared = SyncShared::new();
    let mut source = SyncSource::new(
        FakeFeed::mono(1_000),
        shared.clone(),
    );
    assert_eq!(shared.pairing(), None, "还没有块");

    shared.block(5_000 * MS, 4);
    take(&mut source, 4);
    assert_eq!(shared.pairing(), Some((5_000 * MS, 0)));

    shared.block(5_004 * MS, 4);
    take(&mut source, 1);
    assert_eq!(
        shared.pairing(),
        Some((5_004 * MS, 4 * MS))
    );
}

/// 耳朵听到的位置跟着时钟连续走:一块交出去还没响,就还在它前面;跳转、暂停后不照旧配对推。
#[test]
fn the_heard_position_runs_smoothly_between_blocks() {
    let shared = SyncShared::new();
    let mut source = SyncSource::new(
        FakeFeed::mono(10_000),
        shared.clone(),
    );
    let ms = |n| Duration::from_millis(n);
    assert_eq!(shared.heard(5_000 * MS), ms(0), "还没有块");

    shared.block(5_000 * MS, 20);
    take(&mut source, 20);
    shared.block(5_020 * MS, 20);
    take(&mut source, 20);
    assert_eq!(shared.position(), ms(39), "整块已经交了");
    assert_eq!(shared.heard(5_012 * MS), ms(12));
    assert_eq!(shared.heard(5_020 * MS), ms(20));
    assert_eq!(shared.heard(5_033 * MS), ms(33));
    assert_eq!(
        shared.heard(9_000 * MS),
        ms(39),
        "断流之后不接着往前推"
    );

    shared.pause();
    assert_eq!(shared.heard(5_030 * MS), ms(39));
}

/// 跳到两帧之间(跟随器按时间线算出来的位置几乎都带小数):从那一帧插值往下放，不越界。
/// 从前把手上的起点按四舍五入定、读指针按向下取整算，差出的一帧让下标成了负数，
/// 声卡回调线程当场 panic,那台从此一声不出(⑤ 多实例验证时撞上)。
#[test]
fn a_seek_between_two_frames_plays_on_from_there() {
    let shared = SyncShared::new();
    let feed = FakeFeed::mono(100);
    let seeks = feed.seeks.clone();
    let mut source = SyncSource::new(feed, shared.clone());
    take(&mut source, 3);

    let verdict = shared
        .request_seek(Duration::from_secs_f64(0.0507));
    let got = take(&mut source, 2);

    assert!(verdict.try_recv().expect("该有裁决").is_ok());
    assert_eq!(
        *seeks.lock().unwrap(),
        vec![Duration::from_millis(50)],
        "媒体跳到那一帧的开头"
    );
    assert!((got[0] - 50.7).abs() < 1e-3, "{got:?}");
    assert!((got[1] - 51.7).abs() < 1e-3, "{got:?}");
}

// ── 小毛刺不许连成一串(#145 pc1 现场) ──

/// 放着放着时间线往回挪了 30ms(校时噪声):等 30ms 静音就对上了，不去 seek。
/// seek 要换一条空通道重新解码，接着就断流、再跳，现场一两秒就来一次。
#[test]
fn a_small_lead_on_a_running_timeline_waits_instead_of_seeking()
 {
    let shared = SyncShared::new();
    let feed = FakeFeed::mono(10_000);
    let seeks = feed.seeks.clone();
    let mut source = SyncSource::new(feed, shared.clone());
    let present = 5_000 * MS;
    shared.set_target(follow(present, 0, true, present));
    shared.block(present, 100);
    assert_eq!(take(&mut source, 100), values(0, 100));

    shared.set_target(follow(
        present,
        -30 * MS,
        true,
        present,
    ));
    shared.block(present + 100 * MS, 100);
    let mut expected = vec![0.0; 30];
    expected.extend(values(100, 70));
    assert_eq!(take(&mut source, 100), expected);
    assert_eq!(*seeks.lock().unwrap(), vec![], "不该 seek");
}

/// 曲尾解码线程收工了，往回 seek 必然失败：只试一次，然后静音等到时间线追上，
/// 而不是每一块都再 seek 一次、一直静音到切歌(现场歌尾每秒 85 次 Seek)。
#[test]
fn a_seek_that_fails_is_not_retried_every_block() {
    let shared = SyncShared::new();
    let feed = FakeFeed {
        seek_fails: true,
        ..FakeFeed::mono(10_000)
    };
    let seeks = feed.seeks.clone();
    let mut source = SyncSource::new(feed, shared.clone());
    take(&mut source, 2_000);

    // 手上在第 2000 帧，时间线说该在第 1000 帧：超前一秒
    let present = 5_000 * MS;
    shared.set_target(follow(present, 1_000 * MS, true, 0));
    for block in 0..11 {
        shared.block(present + block * 100 * MS, 100);
        take(&mut source, 100);
    }
    shared.block(present + 1_100 * MS, 100);
    assert_eq!(
        take(&mut source, 100),
        values(2_100, 100),
        "等够一秒，对上了照常出声"
    );
    assert_eq!(seeks.lock().unwrap().len(), 1, "只试一次");
}

/// 断流期间每一块都「落后一块」,但那不是跑偏：不许每块丢一次帧(现场误差钉在 -11.6ms、
/// 每秒 Skip 85 次)。数据回来之后一次丢到位，对齐了照常出声。
#[test]
fn a_starving_feed_is_not_skipped_block_by_block() {
    let shared = SyncShared::new();
    let feed = FakeFeed {
        starve_on: (6..=40).collect(),
        ..FakeFeed::mono(10_000)
    };
    let mut source = SyncSource::new(feed, shared.clone());
    let present = 5_000 * MS;
    shared.set_target(follow(present, 0, true, present));
    shared.block(present, 5);
    assert_eq!(take(&mut source, 5), values(0, 5));

    for block in 1..=9 {
        shared.block(present + block * 5 * MS, 5);
        take(&mut source, 5);
    }
    shared.block(present + 50 * MS, 5);
    assert_eq!(take(&mut source, 5), values(50, 5));
    assert_eq!(shared.report().follower.skips, 1);
}

// ── 声卡用不用得着(#138) ──

/// 暂停着(不跟时间线)、或者跟着一条暂停着的时间线，声卡就用不着;在放、等着起播、
/// 有跳转在等执行(它要声卡拉一次才执行),都还用得着。
#[test]
fn the_output_is_idle_only_while_nothing_needs_to_be_pulled()
 {
    let shared = SyncShared::new();
    assert!(!shared.idle(), "在放");

    shared.pause();
    assert!(shared.idle(), "按着暂停");

    let _verdict =
        shared.request_seek(Duration::from_secs(3));
    assert!(
        !shared.idle(),
        "暂停着拖了进度条：跳转要声卡拉一次才执行"
    );
}

/// 跟时间线时本机的暂停键不算数(同步源也不看它),看的是时间线自己放不放。
#[test]
fn following_a_timeline_is_idle_only_while_the_timeline_is_paused()
 {
    let shared = SyncShared::new();
    shared.pause();
    shared.set_target(follow(
        10_000 * MS,
        0,
        true,
        20_000 * MS,
    ));
    assert!(!shared.idle(), "等着起播：前导静音要按块数");

    shared.resume();
    shared.set_target(follow(10_000 * MS, 0, false, 0));
    assert!(shared.idle(), "时间线暂停着");
}

/// 流关了，旧配对就作废：主端恢复时不能拿关流之前那一块的「呈现时刻 ↔ 媒体位置」去写计划,
/// 那一刻离现在可能已经好几十秒。
#[test]
fn closing_the_output_forgets_the_last_pairing() {
    let shared = SyncShared::new();
    let mut source = SyncSource::new(
        FakeFeed::mono(1_000),
        shared.clone(),
    );
    shared.block(5_000 * MS, 4);
    take(&mut source, 4);
    assert_eq!(shared.pairing(), Some((5_000 * MS, 0)));

    shared.output_closed();
    assert_eq!(shared.pairing(), None);
    assert!(!shared.report().sounding, "流关着就不在出声");
}

// ── 诊断日志限频 ──

/// 同一类事件一秒最多写一行，那一行带上累计次数与其间省掉的条数。
#[test]
fn diagnostics_write_at_most_one_line_per_second_per_kind()
{
    use std::time::Instant;
    let t0 = Instant::now();
    let at = |ms: u64| t0 + Duration::from_millis(ms);
    let mut throttle = Throttle::default();
    assert_eq!(
        throttle.hit(at(0)),
        Some((1, 0)),
        "第一次照写"
    );
    assert_eq!(throttle.hit(at(500)), None);
    assert_eq!(throttle.hit(at(999)), None);
    assert_eq!(
        throttle.hit(at(1_000)),
        Some((4, 2)),
        "满一秒再写，带上累计 4 次、其间省掉 2 条"
    );
    assert_eq!(throttle.hit(at(1_100)), None);
}

// ── 回调路径不等锁(#192) ──

/// 跑在别的线程上拉 `n` 个采样，1 秒内拉不完就当它卡在锁上了。
fn pulls_within_a_second(
    mut source: SyncSource<FakeFeed>,
    n: usize,
) -> Option<SyncSource<FakeFeed>> {
    let (done, finished) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        take(&mut source, n);
        let _ = done.send(source);
    });
    finished.recv_timeout(Duration::from_secs(1)).ok()
}

/// 控制线程拿着同步状态的每一把锁时，声卡那边照样拉得动：拿不到就用上一次的值或跳过这一次。
/// 实时线程等一个被抢走 CPU 的普通线程放锁，就是满载时的卡顿(优先级反转)。
#[test]
fn pulling_never_waits_for_a_lock_held_elsewhere() {
    let shared = SyncShared::new();
    let source = SyncSource::new(
        FakeFeed::mono(10_000),
        shared.clone(),
    );
    let _seek =
        shared.request_seek(Duration::from_millis(50));
    let held = shared.hold_locks();
    shared.block(5_000 * MS, 4);

    let source = pulls_within_a_second(source, 100)
        .expect("拿着锁的时候拉不动：回调路径上有阻塞的锁");
    drop(held);
    drop(source);
}

/// 跳转请求赶上锁被占着：这一次不执行，留着;锁放了，下一次拉的时候照常执行。
#[test]
fn a_seek_request_waits_for_the_next_pull_when_its_lock_is_busy()
 {
    let shared = SyncShared::new();
    let mut source = SyncSource::new(
        FakeFeed::mono(1_000),
        shared.clone(),
    );
    take(&mut source, 3);
    let verdict =
        shared.request_seek(Duration::from_millis(500));
    let held = shared.hold_locks();
    let mut source = pulls_within_a_second(source, 2)
        .expect("拿着锁的时候拉不动");
    drop(held);

    assert_eq!(take(&mut source, 2), values(500, 2));
    assert!(verdict.try_recv().expect("该有裁决").is_ok());
}

/// 诊断不在回调里写日志：事件排进队列，由持流线程取走再写。
#[test]
fn diagnostics_are_queued_for_another_thread_to_log() {
    let shared = SyncShared::new();
    let feed = FakeFeed {
        starve_on: vec![2],
        ..FakeFeed::mono(100)
    };
    let mut source = SyncSource::new(feed, shared.clone());
    take(&mut source, 4);

    let notes = shared.take_notes();
    assert_eq!(notes.len(), 1, "{notes:?}");
    assert!(notes[0].contains("Starved"), "{notes:?}");
    assert!(shared.take_notes().is_empty(), "取过就没了");
}

/// 回调每块报一次：墙钟与线程 CPU 时间、距上一块开始多久、开始时队列里还剩几帧。超过块长的
/// 那一块记一条事件(带两种时间，分得清是在算还是在等);欠载另记事件。都只做原子操作。
#[test]
fn callback_blocks_and_underruns_are_recorded() {
    let shared = SyncShared::new();
    let block = |start_ms: i64,
                 wall_ms: i64,
                 cpu_ms: i64,
                 queued| {
        shared.callback_block(super::CallbackBlock {
            start_ns: start_ms * MS,
            wall_ns: (wall_ms * MS) as u64,
            cpu_ns: (cpu_ms * MS) as u64,
            budget_ns: (20 * MS) as u64,
            frames: 960,
            queued_frames: queued,
        });
    };
    block(0, 5, 1, 1_900);
    block(20, 25, 24, 1_000);
    block(70, 3, 1, 1_800);
    shared.underrun(75 * MS);
    shared.fill_missed();

    let report = shared.report();
    assert_eq!(report.callback_worst_ns, (25 * MS) as u64);
    assert_eq!(
        report.callback_worst_cpu_ns,
        (24 * MS) as u64
    );
    assert_eq!(report.callbacks_late, 1);
    assert_eq!(report.wake_gap_worst_ns, (50 * MS) as u64);
    assert_eq!(report.queue_low_frames, 1_000);
    assert_eq!(report.period_frames, 960);
    assert_eq!(report.underruns, 1);
    assert_eq!(report.fill_misses, 1);
    assert_eq!(
        shared.events(),
        vec![
            super::Event::Late {
                at_ns: 20 * MS,
                wall_ns: (25 * MS) as u64,
                cpu_ns: (24 * MS) as u64,
            },
            super::Event::Underrun { at_ns: 75 * MS },
        ]
    );
}
