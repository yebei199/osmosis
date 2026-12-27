use similar_asserts::assert_eq;

use super::*;

/// 一块实心的墨:左上角 (20, 10)、`ink` 那么大,四周留白,
/// 白处全是译文。
fn slab(ink: [u32; 2]) -> Setting {
    let [width, height] = [ink[0] + 40, ink[1] + 20];
    let mut mask = Vec::new();
    for y in 0..height {
        for x in 0..width {
            let inside = (20..20 + ink[0]).contains(&x)
                && (10..10 + ink[1]).contains(&y);
            mask.extend(if inside {
                [255, 0]
            } else {
                [0, 255]
            });
        }
    }
    Setting {
        width,
        height,
        mask,
        first_line_y: height as f32 / 2.0,
    }
}

/// 有落点的粒子:(编号, 落点)。
fn movers(cast: &Cast) -> Vec<(usize, [f32; 4])> {
    cast.goals
        .iter()
        .copied()
        .enumerate()
        .filter(|(_, goal)| goal[2] > 0.0)
        .collect()
}

/// 墨不多时一个像素恰好一颗,译文与空白处一颗不落。
#[test]
fn every_inked_pixel_gets_one_particle() {
    let cast = cast(&slab([100, 50]), 0);
    assert_eq!(cast.goals.len(), LOOSE as usize);
    assert_eq!(cast.ink, [20.0, 120.0]);
    let mut pixels: Vec<_> = movers(&cast)
        .iter()
        .map(|(_, [x, y, _, _])| (*y as u32, *x as u32))
        .collect();
    pixels.sort_unstable();
    let ink: Vec<_> = (10..60)
        .flat_map(|y| (20..120).map(move |x| (y, x)))
        .collect();
    assert_eq!(pixels, ink);
}

/// 墨再多,一句也只用一半,而且撒得匀。
#[test]
fn a_line_takes_at_most_half_and_spreads_evenly() {
    let movers = movers(&cast(&slab([600, 200]), 0));
    let half = LOOSE as usize / 2;
    assert_eq!(movers.len(), half);
    for right in [false, true] {
        for low in [false, true] {
            let quarter = movers
                .iter()
                .filter(|(_, [x, y, ..])| {
                    (*x >= 320.0) == right
                        && (*y >= 110.0) == low
                })
                .count();
            let share = quarter as f32 / half as f32;
            assert!((share - 0.25).abs() < 0.02, "{share}");
        }
    }
}

/// 前后两句用的不是同一批粒子:一句化开时不抢下一句的。
#[test]
fn neighbouring_lines_use_different_halves() {
    let setting = slab([600, 200]);
    for (nth, parity) in [(0, 0), (1, 1), (6, 0)] {
        let movers = movers(&cast(&setting, nth));
        assert!(!movers.is_empty());
        assert!(
            movers.iter().all(|(id, _)| id % 2 == parity)
        );
    }
}

/// 第四个数从左到右由 0 走到 1。
#[test]
fn the_fraction_runs_from_left_to_right() {
    let cast = cast(&slab([200, 40]), 1);
    for (_, [x, _, _, along]) in movers(&cast) {
        assert!((0.0..=1.0).contains(&along));
        let expected = (x - 20.0) / 200.0;
        assert!((along - expected).abs() < 1e-3);
    }
}

#[test]
fn the_same_verse_is_always_cast_the_same_way() {
    let setting = slab([300, 150]);
    assert!(cast(&setting, 0) == cast(&setting, 0));
}

#[test]
fn nothing_flies_without_ink() {
    let cast = cast(&slab([0, 0]), 0);
    assert!(movers(&cast).is_empty());
    assert_eq!(cast.ink, [0.0; 2]);
}
