//! 期望值都是手算写死的,不经被测公式。

use super::{order, weight};

fn close(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() < 1e-12,
        "得 {actual},该是 {expected}"
    );
}

/// 特别喜欢、赞、未表态、踩四个锚的权重是 9、3、1、3^-1.5。
#[test]
fn each_tier_is_three_times_the_next() {
    close(weight(800, None), 9.0);
    close(weight(400, None), 3.0);
    close(weight(0, None), 1.0);
    close(weight(-600, None), 0.192_450_089_729_875_26);
}

/// 一天内听过乘 1/3,之后线性回升,满七天回到 1;从没听过是 1。
#[test]
fn a_recent_listen_steps_back_and_recovers_within_a_week() {
    close(weight(0, None), 1.0);
    close(weight(0, Some(0.0)), 1.0 / 3.0);
    close(weight(0, Some(1.0)), 1.0 / 3.0);
    close(weight(0, Some(4.0)), 2.0 / 3.0);
    close(weight(0, Some(7.0)), 1.0);
    close(weight(0, Some(30.0)), 1.0);
    // 时钟偏差造成的负天数按刚听过算
    close(weight(0, Some(-1.0)), 1.0 / 3.0);
}

/// 两个系数相乘:刚听过的赞过的歌退到没表态那一档。
#[test]
fn recency_multiplies_the_tier() {
    close(weight(400, Some(0.0)), 1.0);
}

fn assert_each_once(weights: &[f64]) {
    for seed in 0..50 {
        let mut drawn = order(weights, seed);
        drawn.sort_unstable();
        assert_eq!(
            drawn,
            (0..weights.len()).collect::<Vec<_>>(),
            "种子 {seed}"
        );
    }
}

/// 一轮里每个下标恰好出现一次。
#[test]
fn every_index_is_drawn_exactly_once() {
    assert_each_once(&[1.0; 100]);
    assert_each_once(&[]);
}

/// 权重差极大时也不丢歌。
#[test]
fn wildly_uneven_weights_lose_nothing() {
    assert_each_once(&[1e300, 1e-300, 1.0, 1e-300, 1e300]);
}

/// ADR 0051 的模拟歌单:600 首里特别喜欢 20、赞 100、未表态 460、踩 20,前 20 首
/// 平均各占 3.6、6.4、10.0、0.1 首。种子固定,结果不随运行变。
#[test]
fn the_first_twenty_lean_towards_what_you_like() {
    const ROUNDS: u64 = 2000;
    let weights: Vec<f64> = [
        (20, 9.0),
        (100, 3.0),
        (460, 1.0),
        (20, 0.192_450_089_729_875_26),
    ]
    .into_iter()
    .flat_map(|(count, weight)| {
        std::iter::repeat_n(weight, count)
    })
    .collect();
    let mut drawn = [0u32; 4];
    for seed in 0..ROUNDS {
        for index in &order(&weights, seed)[..20] {
            let tier = match index {
                0..20 => 0,
                20..120 => 1,
                120..580 => 2,
                _ => 3,
            };
            drawn[tier] += 1;
        }
    }

    let expected =
        [(3.6, 0.2), (6.4, 0.25), (10.0, 0.3), (0.1, 0.05)];
    for (total, (mean, slack)) in
        drawn.into_iter().zip(expected)
    {
        let got = f64::from(total) / ROUNDS as f64;
        assert!(
            (got - mean).abs() <= slack,
            "得 {got},该在 {mean}±{slack}"
        );
    }
}
