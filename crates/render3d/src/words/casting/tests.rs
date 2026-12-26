use similar_asserts::assert_eq;

use super::*;

const LOW: Clearing = Clearing {
    centre: 0.7,
    spread: 0.0,
};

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

fn cast(ink: [u32; 2], clearing: Clearing) -> Cast {
    Caster::default().cast(&slab(ink), clearing)
}

/// 去拼字的粒子:(列, 行, 落点)。
fn movers(cast: &Cast) -> Vec<(u32, u32, [f32; 4])> {
    (0..GRID * GRID)
        .zip(&cast.goals)
        .filter(|(_, goal)| goal[2] > 0.0)
        .map(|(id, goal)| (id % GRID, id / GRID, *goal))
        .collect()
}

/// 粒子不增不减:每颗一个位置,墨不多时一个像素恰好一颗。
#[test]
fn every_inked_pixel_gets_one_particle() {
    let cast = cast([100, 50], LOW);
    assert_eq!(cast.goals.len(), CELLS);
    assert_eq!(
        cast.ink,
        Rect::new(20.0, 10.0, 120.0, 60.0)
    );
    let mut pixels: Vec<_> = movers(&cast)
        .iter()
        .map(|(_, _, [x, y, on, _])| {
            assert_eq!(*on, 1.0);
            (*y as u32, *x as u32)
        })
        .collect();
    pixels.sort_unstable();
    let ink: Vec<_> = (10..60)
        .flat_map(|y| (20..120).map(move |x| (y, x)))
        .collect();
    assert_eq!(pixels, ink);
}

/// 墨再多也只抽走三万颗,每颗放大到仍然铺得满。
#[test]
fn a_big_verse_uses_bigger_dots_not_more_particles() {
    let small = cast([100, 50], LOW);
    let big = cast([600, 200], LOW);
    assert_eq!(movers(&big).len(), 30_000);
    assert!(big.dot > small.dot);
    assert!(30_000.0 * big.dot * big.dot >= 120_000.0);
}

/// 抽走的是离字最近的那一片。
#[test]
fn particles_come_from_behind_the_words() {
    let cast = cast([100, 96], LOW);
    let movers = movers(&cast);
    // 9600 颗正好三十行,以 0.7(第 224 行的上沿)为中心。
    let rows: Vec<_> =
        movers.iter().map(|(_, row, _)| *row).collect();
    assert_eq!(rows.iter().min(), Some(&209));
    assert_eq!(rows.iter().max(), Some(&238));
}

/// 边缘参差:有的行只走了一部分。
#[test]
fn the_clearing_has_a_ragged_edge() {
    let ragged = Clearing {
        spread: 0.17,
        ..LOW
    };
    let cast = cast([100, 96], ragged);
    let mut taken = vec![0; GRID as usize];
    for (_, row, _) in movers(&cast) {
        taken[row as usize] += 1;
    }
    let partial = taken
        .iter()
        .filter(|n| (1..GRID).contains(*n))
        .count();
    assert!(partial > 10, "{partial}");
}

/// 左边的去左边、上面的去上面,路径大多不交叉。
#[test]
fn paths_keep_left_to_right_and_top_to_bottom() {
    let cast = cast([400, 60], LOW);
    let movers = movers(&cast);
    let left = movers
        .iter()
        .filter(|(_, _, goal)| goal[3] < 0.25)
        .map(|(column, _, _)| *column)
        .max();
    let right = movers
        .iter()
        .filter(|(_, _, goal)| goal[3] > 0.35)
        .map(|(column, _, _)| *column)
        .min();
    assert!(left <= right, "{left:?} {right:?}");

    let mean_row = |keep: fn(f32) -> bool| {
        let rows: Vec<_> = movers
            .iter()
            .filter(|(_, _, goal)| keep(goal[1]))
            .map(|(_, row, _)| *row as f32)
            .collect();
        rows.iter().sum::<f32>() / rows.len() as f32
    };
    assert!(
        mean_row(|y| y < 30.0) < mean_row(|y| y > 50.0)
    );
}

/// 第四个数从左到右由 0 走到 1。
#[test]
fn the_fraction_runs_from_left_to_right() {
    let cast = cast([200, 40], LOW);
    for (_, _, [x, _, _, along]) in movers(&cast) {
        assert!((0.0..=1.0).contains(&along));
        let expected = (x - 20.0) / 200.0;
        assert!((along - expected).abs() < 1e-3);
    }
}

/// 结果只由输入定,与之前排过什么无关。
#[test]
fn the_same_verse_is_always_cast_the_same_way() {
    let ragged = Clearing { spread: 0.2, ..LOW };
    let fresh = cast([300, 150], ragged);
    let mut used = Caster::default();
    used.cast(&slab([50, 50]), LOW);
    for _ in 0..2 {
        let again = used.cast(&slab([300, 150]), ragged);
        assert!(again == fresh);
    }
}

#[test]
fn nothing_leaves_the_cover_without_ink() {
    let cast = cast([0, 0], LOW);
    assert!(movers(&cast).is_empty());
    assert!(cast.ink.is_empty());
    assert!(cast.dot.is_finite());
}
