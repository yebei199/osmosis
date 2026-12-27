use similar_asserts::assert_eq;

use super::*;

const FOUR: Option<NonZeroU8> = NonZeroU8::new(4);
const FREE: Option<NonZeroU8> = None;

/// 一拍半秒、一小节四拍,从 `from` 起 `count` 个小节;末尾不带下一小节的首拍。
fn steady(heard: &mut Heard, from: f64, count: u32) {
    for bar in 0..count {
        let start = from + 2.0 * f64::from(bar);
        heard.downs.push(start);
        heard.beats.extend(
            [0.0, 0.5, 1.0, 1.5].map(|beat| start + beat),
        );
    }
}

fn song(from: f64, count: u32) -> Heard {
    let mut heard = Heard::default();
    steady(&mut heard, from, count);
    heard
}

/// 首尾相接的一排,写成 (到哪为止, 有没有拍子),与期望逐段比。
#[track_caller]
fn check(
    heard: &Heard,
    end: f64,
    expected: &[(f64, Option<NonZeroU8>)],
) {
    let spans = repair(heard, end);
    let mut start = 0.0;
    let mut close = spans.len() == expected.len();
    for (span, &(until, beats)) in
        spans.iter().zip(expected)
    {
        close &= span.start == start
            && (span.end - until).abs() < 1e-6
            && span.beats == beats;
        start = span.end;
    }
    assert!(close, "{spans:#?}\n该是 {expected:?}");
}

/// 开头与收尾不满一小节的没有拍子;最后一个首拍后面还够一小节就算一小节。
#[test]
fn a_steady_song_is_all_bars() {
    check(
        &song(1.0, 3),
        7.3,
        &[
            (1.0, FREE),
            (3.0, FOUR),
            (5.0, FOUR),
            (7.0, FOUR),
            (7.3, FREE),
        ],
    );
}

/// 小节里漏了一拍还是一个四拍的小节。
#[test]
fn a_dropped_beat_is_put_back() {
    let mut heard = song(0.0, 4);
    heard.beats.retain(|&at| at != 3.0);
    check(
        &heard,
        8.0,
        &[
            (2.0, FOUR),
            (4.0, FOUR),
            (6.0, FOUR),
            (8.0, FOUR),
        ],
    );
}

/// 首拍漏听了,两个小节连成一个:从中间拆开。鼓全停了、一拍都没听到也一样。
#[test]
fn a_missed_downbeat_splits_the_long_bar() {
    let bars =
        [2.0, 4.0, 6.0, 8.0, 10.0].map(|end| (end, FOUR));
    let mut heard = song(0.0, 5);
    heard.downs.retain(|&at| at != 4.0);
    check(&heard, 10.0, &bars);
    heard.beats.retain(|&at| at <= 2.0 || at >= 6.0);
    check(&heard, 10.0, &bars);
}

/// 小节中间多听出一个首拍:拍点都在格子上,就并回一个小节。
#[test]
fn an_extra_downbeat_is_absorbed() {
    let mut heard = song(0.0, 5);
    heard.downs.insert(2, 3.5);
    check(
        &heard,
        10.0,
        &[2.0, 4.0, 6.0, 8.0, 10.0].map(|end| (end, FOUR)),
    );
}

/// 自由速度的一段:首拍乱落,总长凑巧是整数个小节,拍点却不在格子上,不能硬拆。
#[test]
fn a_rubato_passage_has_no_pulse() {
    let mut heard = song(0.0, 4);
    heard.downs.extend([8.0, 8.7, 10.3, 11.1]);
    heard
        .beats
        .extend([8.0, 8.7, 9.15, 9.9, 10.3, 11.1, 11.35]);
    steady(&mut heard, 12.0, 4);
    check(
        &heard,
        20.0,
        &[
            (2.0, FOUR),
            (4.0, FOUR),
            (6.0, FOUR),
            (8.0, FOUR),
            (12.0, FREE),
            (14.0, FOUR),
            (16.0, FOUR),
            (18.0, FOUR),
            (20.0, FOUR),
        ],
    );
}

/// 乱的小节比好的多,平常的小节仍是占时间最多的那一种。
#[test]
fn many_short_wrong_bars_do_not_set_the_length() {
    let mut heard = Heard::default();
    let mut at = 0.0;
    for step in [0.3, 0.6, 0.35, 0.8, 0.45, 0.25, 0.7, 0.55]
    {
        heard.downs.push(at);
        heard.beats.push(at);
        at += step;
    }
    steady(&mut heard, 4.0, 5);
    let spans = repair(&heard, 14.0);
    let bars: Vec<f64> = spans
        .iter()
        .filter(|span| span.beats == FOUR)
        .map(|span| span.start)
        .collect();
    assert_eq!(bars, [4.0, 6.0, 8.0, 10.0, 12.0]);
}

/// 一半小节漏了两拍、另一半漏了一拍,拍点仍都在四等分上:还是四拍。三拍子不能认成四拍。
#[test]
fn the_meter_survives_dropped_beats() {
    let mut heard = song(0.0, 6);
    heard.beats.retain(|at| {
        let place = at % 4.0;
        place != 0.5 && place != 1.5 && place != 3.5
    });
    let six = [2.0, 4.0, 6.0, 8.0, 10.0, 12.0];
    check(&heard, 12.0, &six.map(|end| (end, FOUR)));

    let waltz = Heard {
        beats: (0..18)
            .map(|beat| f64::from(beat) * 0.5)
            .collect(),
        downs: (0..6)
            .map(|bar| f64::from(bar) * 1.5)
            .collect(),
    };
    let three = NonZeroU8::new(3);
    check(
        &waltz,
        9.0,
        &[1.5, 3.0, 4.5, 6.0, 7.5, 9.0]
            .map(|end| (end, three)),
    );
}

/// 模型后一半按半速报:小节两倍长、还是四拍。速度其实没变,整首都是短的那种小节。
#[test]
fn a_half_time_report_is_the_same_tempo() {
    let mut heard = song(0.0, 5);
    for bar in 0..3 {
        let start = 10.0 + 4.0 * f64::from(bar);
        heard.downs.push(start);
        heard.beats.extend(
            [0.0, 1.0, 2.0, 3.0].map(|beat| start + beat),
        );
    }
    heard.downs.push(22.0);
    heard.beats.push(22.0);
    let bars: Vec<_> = (1..=12)
        .map(|bar| (f64::from(bar) * 2.0, FOUR))
        .collect();
    check(&heard, 24.0, &bars);
}

/// 没听到、或只听到一个首拍,整首都没有拍子;每拍都当成首拍也一样。
#[test]
fn too_little_to_go_on_means_no_pulse() {
    check(&Heard::default(), 9.0, &[(9.0, FREE)]);
    check(&song(1.0, 1), 9.0, &[(9.0, FREE)]);
    let beats: Vec<f64> =
        (0..16).map(|beat| f64::from(beat) * 0.5).collect();
    let heard = Heard {
        downs: beats.clone(),
        beats,
    };
    check(&heard, 9.0, &[(9.0, FREE)]);
}
