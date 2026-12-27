use similar_asserts::assert_eq;

use super::*;

/// 看着像乱的一片数,`0..1`,每次一样。
fn noise(n: usize) -> Vec<f32> {
    (0..n * n)
        .map(|i| {
            let mixed = (i as u32)
                .wrapping_mul(2_654_435_761)
                .rotate_left(13)
                .wrapping_mul(1_103_515_245);
            (mixed >> 16) as f32 / 65_536.0
        })
        .collect()
}

/// 一格一格地数:每个点周围 `radius` 以内的都交给 `fold`。
fn by_hand(
    grid: &[f32],
    n: usize,
    radius: usize,
    fold: impl Fn(&[f32]) -> f32,
) -> Vec<f32> {
    let near = |at: usize| {
        at.saturating_sub(radius)..(at + radius + 1).min(n)
    };
    (0..n * n)
        .map(|i| {
            let around: Vec<f32> = near(i / n)
                .flat_map(|y| {
                    near(i % n).map(move |x| (x, y))
                })
                .map(|(x, y)| grid[y * n + x])
                .collect();
            fold(&around)
        })
        .collect()
}

fn least(around: &[f32]) -> f32 {
    around.iter().copied().fold(f32::INFINITY, f32::min)
}

/// 与一格一格找出来的最小值一样,半径比图还大也一样。
#[test]
fn the_sliding_minimum_matches_a_plain_search() {
    for n in [1, 2, 7, 24] {
        let grid = noise(n);
        for radius in [0, 1, 3, 8, 30] {
            assert_eq!(
                sliding_min(&grid, n, radius),
                by_hand(&grid, n, radius, least),
                "{n} {radius}"
            );
        }
    }
}

#[test]
fn the_sliding_maximum_matches_a_plain_search() {
    let grid = noise(24);
    let most = |around: &[f32]| {
        around
            .iter()
            .copied()
            .fold(f32::NEG_INFINITY, f32::max)
    };
    assert_eq!(
        sliding_max(&grid, 24, 5),
        by_hand(&grid, 24, 5, most)
    );
}

#[test]
fn the_running_mean_matches_a_plain_mean() {
    let grid = noise(24);
    let mean = |around: &[f32]| {
        around.iter().sum::<f32>() / around.len() as f32
    };
    for radius in [0, 1, 4, 40] {
        let fast = boxed(&grid, 24, radius);
        let slow = by_hand(&grid, 24, radius, mean);
        for (fast, slow) in fast.iter().zip(slow) {
            assert!((fast - slow).abs() < 1e-4, "{radius}");
        }
    }
}

const N: usize = 260;

/// 正中一块 30×30 的人站在远处的景前面:人红、近,景蓝、远。`edge` 是远近的坡有多宽。
fn figure(edge: f32) -> (Vec<[f32; 4]>, Vec<f32>) {
    (0..N * N)
        .map(|i| {
            let away = |at: usize| {
                (at as f32 - 129.5).abs() - 15.0
            };
            let out = away(i % N).max(away(i / N));
            let paint = if out < 0.0 {
                [220.0, 30.0, 30.0, 255.0]
            } else {
                [30.0, 60.0, 200.0, 255.0]
            };
            let near = (0.5 - out / edge).clamp(0.0, 1.0);
            (paint, 0.2 + 0.6 * near)
        })
        .unzip()
}

fn made(edge: f32) -> Layers {
    let (paint, deep) = figure(edge);
    layers(&paint, &deep, N)
}

fn pixel(bytes: &[u8], x: usize, y: usize) -> [u8; 4] {
    bytes.as_chunks::<4>().0[y * N + x]
}

/// 人后面那层看不见人:颜色从四周补上来,远近也是景的远近;离人远的地方照原图。
#[test]
fn the_figure_is_gone_from_the_back_layer() {
    let made = made(4.0);
    for (x, y) in [(130, 130), (117, 130), (130, 142)] {
        let [r, _, b, own] = pixel(&made.back, x, y);
        assert!(b > 150 && r < 80, "{x},{y}: {r} {b}");
        assert_eq!(own, 0);
        let [near, _, far, _] = pixel(&made.depth, x, y);
        assert!(near > 180, "{near}");
        assert!(far < 80, "{far}");
    }
    assert_eq!(pixel(&made.back, 5, 5), [30, 60, 200, 255]);
}

/// 模型给的缓坡收成一道断边:坡两头归到近的、远的,断边只标在轮廓上。
#[test]
fn a_soft_slope_becomes_a_cut() {
    let made = made(4.0);
    let deep = |x| pixel(&made.depth, x, 130)[0];
    assert!(deep(105) < 70 && deep(122) > 185);
    let edge = |x| pixel(&made.depth, x, 130)[1];
    assert_eq!((edge(20), edge(130)), (0, 0));
    assert!((108..120).any(|x| edge(x) > 100));
}

/// 量出来的几样:分界在人与景中间,看向人,背景的明暗是景的明暗,挡着的是人那一块。
#[test]
fn the_facts_describe_the_scene() {
    let facts = made(4.0).facts;
    assert!(facts.solid);
    assert!(facts.line > 0.2 && facts.line < 0.8);
    assert!(facts.focus.length() < 0.02);
    let blue =
        (30.0 * 0.3 + 60.0 * 0.59 + 200.0 * 0.11) / 255.0;
    assert!((facts.bright - blue).abs() < 0.03);
    let share = |from: f32, to: f32| {
        facts
            .blocked
            .share(Vec2::splat(from), Vec2::splat(to))
    };
    assert_eq!(share(0.46, 0.54), 1.0);
    assert_eq!(share(0.0, 0.2), 0.0);
}

/// 从左上到右下一片缓坡、没有断边的封面:分不出远近。
#[test]
fn a_plain_slope_is_not_solid() {
    let (paint, deep): (Vec<[f32; 4]>, Vec<f32>) = (0..N
        * N)
        .map(|i| {
            let along =
                (i % N + i / N) as f32 / (2 * N) as f32;
            ([along * 255.0; 4], along)
        })
        .unzip();
    assert!(!layers(&paint, &deep, N).facts.solid);
}

/// 整张一样远、整张一样近都有个结果,不出坏数。
#[test]
fn a_flat_cover_still_has_facts() {
    for deep in [0.0, 0.5, 1.0] {
        let made = layers(
            &vec![[128.0; 4]; N * N],
            &vec![deep; N * N],
            N,
        );
        let facts = &made.facts;
        assert!(facts.focus.is_finite());
        assert!(facts.bright.is_finite());
        assert!(!facts.solid);
        assert_eq!(pixel(&made.back, 9, 9)[0], 128);
    }
}

/// 封面与远近图大小、比例都可以不同,拉到一样大之后左还是左、上还是上。
#[test]
fn pictures_of_any_size_line_up() {
    let picture = Picture {
        size: (2, 1),
        bytes: vec![0, 200],
    };
    let wide = stretched::<1>(&picture, 8);
    assert_eq!(wide.len(), 64);
    for row in wide.as_chunks::<8>().0 {
        assert_eq!((row[0], row[7]), ([0.0], [200.0]));
        assert!(row.windows(2).all(|p| p[0] <= p[1]));
    }
}

/// 备料交出来的几块字节正好填满显卡要的那么大。
#[test]
fn the_layers_fill_their_textures() {
    let made = made(4.0);
    let bytes = (made.side * made.side * 4) as usize;
    assert_eq!(made.side as usize, N);
    assert_eq!(made.back.len(), bytes);
    assert_eq!(made.depth.len(), bytes);
}

/// 没换的、坏的、太大的都不动眼下这张;说没有封面了才清掉。
#[test]
fn only_a_whole_cover_replaces_the_current_one() {
    let pixels = [7; 2 * 3 * 4];
    let size = |cover| {
        incoming(cover, 3)
            .map(|cover| cover.map(|cover| cover.size))
    };
    assert_eq!(size(CoverUpdate::Unchanged), None);
    assert_eq!(size(CoverUpdate::Clear), Some(None));
    assert_eq!(
        size(CoverUpdate::Show(2, 3, &pixels)),
        Some(Some((2, 3)))
    );
    assert_eq!(
        size(CoverUpdate::Show(3, 3, &pixels)),
        None
    );
    assert_eq!(
        size(CoverUpdate::Show(1, 6, &pixels)),
        None
    );
}
