use similar_asserts::assert_eq;

use super::super::blocked::Blocked;
use super::super::camera::Walk;
use super::*;

const BLOCK: Block = Block {
    half: Vec2::new(0.9, 0.12),
    low: 0.15,
};

/// 32×32 的封面,`near` 的地方是前景。
fn facts(
    solid: bool,
    near: impl Fn(usize, usize) -> bool,
) -> Facts {
    let deep: Vec<f32> =
        (0..32 * 32)
            .map(|i| {
                if near(i % 32, i / 32) { 0.9 } else { 0.1 }
            })
            .collect();
    Facts {
        line: 0.5,
        solid,
        focus: Vec2::ZERO,
        bright: 0.5,
        blocked: Blocked::of(&deep, 32, 0.5),
    }
}

fn set(facts: &Facts) -> Set<'_> {
    let inside = Walk {
        inside: 1.0,
        push: 0.0,
    };
    Set {
        facts,
        pose: Pose::new(
            inside,
            1.6,
            (Vec2::ZERO, 0.6),
            Vec2::ZERO,
        ),
        aspect: 1.6,
        span: span(&WordStage::default()),
    }
}

/// 下半张都是人:字站到上面空着的地方,插在前景与背景之间。
#[test]
fn a_line_stands_where_the_cover_is_open() {
    let facts = facts(true, |_, y| y >= 16);
    let spot = set(&facts).spot(BLOCK, None);
    assert_eq!(spot.deep, facts.line);
    assert!(spot.at.y > 0.0, "{spot:?}");
}

/// 哪儿都挡着、或者封面分不出远近:站到所有东西前面,左右居中。
#[test]
fn a_blocked_or_flat_cover_puts_the_line_in_front() {
    for facts in [
        facts(true, |_, _| true),
        facts(false, |_, _| false),
    ] {
        let spot = set(&facts).spot(BLOCK, None);
        assert!(spot.deep > 1.0);
        assert_eq!(spot.at.x, 0.0);
    }
}

/// 相邻两句不挨着,插在景里还是站在最前面都一样。
#[test]
fn neighbours_do_not_stand_together() {
    for solid in [true, false] {
        let facts = facts(solid, |x, _| x == 0);
        let set = set(&facts);
        let mut before = set.spot(BLOCK, None).at.y;
        for _ in 0..6 {
            let next = set.spot(BLOCK, Some(before)).at.y;
            assert!(
                (next - before).abs() > 0.2,
                "{before} {next}"
            );
            before = next;
        }
    }
}

/// 整块字连译文都在界面给的上下界里,左右不出窗口。
#[test]
fn a_line_stays_between_the_title_and_the_bar() {
    for given in [[0.1, 0.81], [0.3, 0.7], [0.05, 0.5]] {
        for solid in [true, false] {
            let facts = facts(solid, |x, y| x * y % 5 == 0);
            let set = Set {
                span: span(&WordStage {
                    top: given[0],
                    bottom: given[1],
                    ..Default::default()
                }),
                ..set(&facts)
            };
            for before in [None, Some(0.4), Some(-0.4)] {
                let at = set.spot(BLOCK, before).at;
                let top = at.y + BLOCK.half.y;
                let low = at.y - BLOCK.half.y - BLOCK.low;
                assert!(top <= 1.0 - 2.0 * given[0] + 1e-4);
                assert!(low >= 1.0 - 2.0 * given[1] - 1e-4);
                assert!(at.x.abs() + BLOCK.half.x <= 1.6);
            }
        }
    }
}

/// 放不下也有个地方站;界面给的坏边界不算数。
#[test]
fn tight_or_broken_bounds_still_give_a_spot() {
    let facts = facts(true, |_, _| false);
    let huge = Block {
        half: Vec2::new(5.0, 2.0),
        low: 1.0,
    };
    assert!(set(&facts).spot(huge, None).at.is_finite());

    let usual = span(&WordStage::default());
    for (top, bottom) in
        [(f32::NAN, 0.8), (0.9, 0.2), (0.1, 3.0)]
    {
        let stage = WordStage {
            top,
            bottom,
            ..Default::default()
        };
        assert_eq!(span(&stage), usual);
    }
}

const SPOT: Spot = Spot {
    at: Vec2::new(0.2, 0.4),
    deep: 0.5,
};

/// 从远处小小地浮上来,到了就停在说好的地方。
#[test]
fn a_line_floats_up_to_its_spot() {
    let start = coming(SPOT, 0.0, 0.0);
    assert_eq!(start.ink, 0.0);
    assert!(start.scale < 0.8 && start.deep < SPOT.deep);
    let there = coming(SPOT, 60.0, 0.0);
    assert_eq!(
        there,
        Placed {
            at: SPOT.at,
            scale: 1.0,
            ink: 1.0,
            deep: SPOT.deep,
            hush: 1.0,
        }
    );
}

/// 开口 0.28 秒之后已经到位:提前 0.42 秒动身,走 0.7 秒。
#[test]
fn a_line_arrives_shortly_after_it_is_sung() {
    let sung = script::LEAD;
    assert!(coming(SPOT, sung + 0.27, 0.0).ink < 1.0);
    assert_eq!(coming(SPOT, sung + 0.29, 0.0).ink, 1.0);
    assert_eq!(coming(SPOT, sung - 0.43, 0.0).ink, 0.0);
}

/// 掠过去:从停着的样子接着变大、往边上走、越过所有前景,最后看不见。
#[test]
fn a_finished_line_rushes_past() {
    let held = coming(SPOT, 60.0, 1.0);
    let start = leaving(SPOT, 0.0);
    assert!((start.scale - held.scale).abs() < 1e-5);
    assert_eq!((start.at, start.ink), (held.at, held.ink));

    let mut last = start;
    for i in 1..=70 {
        let now = leaving(SPOT, i as f32 * 0.01);
        assert!(now.scale >= last.scale);
        assert!(now.ink <= last.ink);
        last = now;
    }
    assert_eq!((last.ink, last.hush), (0.0, 0.0));
    assert!(last.scale > 2.5 && last.deep > 1.0);
}
