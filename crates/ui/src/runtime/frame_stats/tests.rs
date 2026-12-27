use similar_asserts::assert_eq;

use super::*;

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

/// 从 `at` 起画一帧:回调 `callback` 毫秒,第 `drawn` 毫秒画完。
fn frame(
    ledger: &mut Ledger,
    at: Instant,
    callback: u64,
    drawn: u64,
    asked_next: bool,
) -> Option<(Duration, Tally)> {
    let due = ledger.begin(at);
    ledger.callback_done(at + ms(callback), asked_next);
    ledger.drawn(at + ms(drawn));
    due
}

fn split(period: u64, callback: u64, render: u64) -> Split {
    Split {
        period: ms(period),
        callback: ms(callback),
        render: ms(render),
    }
}

/// 整帧与前两段归同一帧;最慢那帧带着它自己的三段;超过 33ms 才算慢帧。
#[test]
fn means_slow_frames_and_the_worst_split_add_up() {
    let t0 = Instant::now();
    let mut ledger = Ledger::default();
    frame(&mut ledger, t0, 2, 6, true);
    frame(&mut ledger, t0 + ms(33), 4, 10, true);
    frame(&mut ledger, t0 + ms(66 + 34), 3, 8, true);
    ledger.begin(t0 + ms(116));

    let tally = &ledger.tally;
    assert_eq!(tally.frames, 3);
    // 三个整帧是 33、67、16
    assert_eq!(tally.slow, 1);
    assert_eq!(tally.worst, split(67, 4, 6));
    assert_eq!(tally.worst.idle(), ms(57));
    assert_eq!(
        tally.mean(),
        Split {
            period: ms(116) / 3,
            callback: ms(3),
            render: ms(5),
        }
    );
}

/// 没要下一帧,之后隔多久来都是停着,不进账。
#[test]
fn a_gap_nobody_asked_to_fill_is_not_a_frame() {
    let t0 = Instant::now();
    let mut ledger = Ledger::default();
    frame(&mut ledger, t0, 2, 6, false);
    frame(&mut ledger, t0 + ms(200), 2, 6, true);
    ledger.begin(t0 + ms(216));

    assert_eq!(ledger.tally.frames, 1);
    assert_eq!(ledger.tally.slow, 0);
    assert_eq!(ledger.tally.worst.period, ms(16));
}

/// 要了下一帧但平台停了派发(最小化),超过一秒的间隔不算掉帧。
#[test]
fn a_platform_pause_is_not_a_frame() {
    let t0 = Instant::now();
    let mut ledger = Ledger::default();
    frame(&mut ledger, t0, 2, 6, true);
    frame(&mut ledger, t0 + PAUSE_GAP, 2, 6, true);
    ledger.begin(t0 + PAUSE_GAP * 2 + ms(1));

    assert_eq!(ledger.tally.frames, 1);
    assert_eq!(ledger.tally.worst.period, PAUSE_GAP);
}

/// 满一分钟才交一行,交完从空的重新攒。
#[test]
fn a_summary_is_due_once_a_minute() {
    let t0 = Instant::now();
    let mut ledger = Ledger::default();
    let mut due = Vec::new();
    // 每 500ms 一帧连续出 150s
    for n in 0..=300 {
        let at = t0 + ms(500) * n;
        due.extend(
            frame(&mut ledger, at, 1, 2, true)
                .map(|(span, tally)| (span, tally.frames)),
        );
    }

    assert_eq!(
        due,
        [(REPORT_EVERY, 120), (REPORT_EVERY, 120)]
    );
}

/// 停着过了很久,停之前攒下的账在下一帧交出来。
#[test]
fn a_stale_window_is_reported_when_frames_resume() {
    let t0 = Instant::now();
    let mut ledger = Ledger::default();
    frame(&mut ledger, t0, 1, 2, true);
    frame(&mut ledger, t0 + ms(16), 1, 2, false);
    let later = t0 + REPORT_EVERY * 10;

    let (span, tally) = ledger.begin(later).unwrap();

    assert_eq!(span, REPORT_EVERY * 10);
    assert_eq!(tally.frames, 1);
    assert_eq!(ledger.tally.frames, 0);
}
