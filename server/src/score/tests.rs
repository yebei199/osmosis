//! 喜爱度公式的单元测试:锚、单次播放的取值、衰减、有界的修正与合成。

use similar_asserts::assert_eq;

use super::*;

fn close(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() < 1e-9,
        "{actual} 不等于 {expected}"
    );
}

/// 今天放的、时长 200 秒、听了 `listened_ms`。
fn today(listened_ms: i64) -> Listen {
    Listen {
        listened_ms,
        duration_ms: 200_000,
        age_days: 0.0,
        run: 1,
    }
}

#[test]
fn anchors_are_the_four_levels() {
    assert_eq!(anchor(None), 0);
    assert_eq!(anchor(Some(-1)), DISLIKED);
    assert_eq!(anchor(Some(1)), LIKED);
    assert_eq!(anchor(Some(2)), LOVED);
    assert_eq!(
        (DISLIKED, LIKED, LOVED),
        (-600, 400, 800),
        "锚是用户批准过的四档,改它要改 ADR 0042"
    );
}

#[test]
fn a_listen_reads_by_completion() {
    // 九成以上是 +1,四成五是 0,之间线性;更早是切掉,按剩下那段的平方扣
    close(listen_value(200_000, 200_000).unwrap(), 1.0);
    close(listen_value(180_000, 200_000).unwrap(), 1.0);
    close(listen_value(135_000, 200_000).unwrap(), 0.5);
    close(listen_value(90_000, 200_000).unwrap(), 0.0);
    close(
        listen_value(60_000, 200_000).unwrap(),
        -1.0 / 9.0,
    );
    close(
        listen_value(30_000, 200_000).unwrap(),
        -4.0 / 9.0,
    );
    close(listen_value(0, 200_000).unwrap(), -1.0);
    // 往回拖过、累计超过时长的按听完算
    close(listen_value(250_000, 200_000).unwrap(), 1.0);
}

#[test]
fn unknown_lengths_and_negative_times_say_nothing() {
    assert_eq!(listen_value(100_000, 0), None);
    assert_eq!(listen_value(100_000, -1), None);
    assert_eq!(listen_value(-1, 200_000), None);
}

/// 一次单独的播放:切得越早扣得越多,不到 3 秒的也算。
#[test]
fn a_single_listen_moves_the_correction_by_how_far_it_got()
{
    for (listened_ms, expected) in [
        (2_000, -62),
        (5_000, -58),
        (10_000, -51),
        (20_000, -40),
        (30_000, -29),
        (60_000, -7),
        (90_000, 0),
        (140_000, 37),
        (180_000, 64),
        (200_000, 64),
    ] {
        assert_eq!(
            correction([today(listened_ms)]),
            expected,
            "听了 {listened_ms} 毫秒"
        );
    }
    assert_eq!(correction([today(2_000); 3]), -149);
}

#[test]
fn listening_longer_never_reads_worse() {
    let mut previous = -1.0;
    for listened_ms in (0..=220_000).step_by(100) {
        let value =
            listen_value(listened_ms, 200_000).unwrap();
        assert!(
            value >= previous,
            "听到 {listened_ms} 毫秒反而变低:{value} < {previous}"
        );
        previous = value;
    }
}

/// 连着切掉的一串分摊下来,合起来等于单独切掉一首。
#[test]
fn a_run_of_cuts_weighs_as_one() {
    let shared = Listen {
        run: 3,
        ..today(2_000)
    };
    assert_eq!(correction([shared]), -21);
    for run in 1..=20 {
        let listens = (0..run).map(|_| Listen {
            run,
            ..today(2_000)
        });
        assert_eq!(
            correction(listens),
            -62,
            "一串 {run} 首"
        );
    }
}

#[test]
fn weight_halves_every_ninety_days() {
    close(decay(0.0), 1.0);
    close(decay(90.0), 0.5);
    close(decay(180.0), 0.25);
    // 时钟偏差:未来的播放按今天算,不放大
    close(decay(-5.0), 1.0);
}

#[test]
fn correction_grows_with_listens_but_saturates() {
    assert_eq!(correction(Vec::<Listen>::new()), 0);
    assert_eq!(correction([today(200_000)]), 64);
    assert_eq!(correction([today(200_000); 3]), 152);
    // 一百遍也只逼近界,收在 ±199,不与锚的档距之半相接
    assert_eq!(correction([today(200_000); 100]), 199);
    assert_eq!(correction([today(5_000); 100]), -199);
}

#[test]
fn old_listens_weigh_less() {
    let old = Listen {
        age_days: HALF_LIFE_DAYS,
        ..today(200_000)
    };
    assert_eq!(correction([old]), 33);
}

/// 修正只在档内排先后:说过的话压得住听歌习惯。
#[test]
fn listening_never_crosses_a_spoken_level() {
    let loved_forever = [today(200_000); 1000];
    let skipped_forever = [today(5_000); 1000];
    assert_eq!(score(None, loved_forever), 199);
    assert_eq!(score(None, skipped_forever), -199);
    assert_eq!(score(Some(1), skipped_forever), 201);
    assert_eq!(score(Some(1), loved_forever), 599);
    assert_eq!(score(Some(2), skipped_forever), 601);
    assert_eq!(score(Some(2), loved_forever), 999);
    assert_eq!(score(Some(-1), loved_forever), -401);
    assert_eq!(score(Some(-1), skipped_forever), -799);
}

/// 与 `server/tests/facets.rs` 的 `every_facet_is_aggregated` 同一组播放:
/// 踩过,听了 30 秒、29.999 秒(连着切掉的一串)、90 秒(时长 200 秒,正好不算切掉)。
#[test]
fn a_disliked_track_with_three_short_listens() {
    let listens = [
        Listen {
            run: 2,
            ..today(30_000)
        },
        Listen {
            run: 2,
            ..today(29_999)
        },
        today(90_000),
    ];
    assert_eq!(correction(listens), -29);
    assert_eq!(score(Some(-1), listens), -629);
}
