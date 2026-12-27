use similar_asserts::assert_eq;

use super::*;

const SIDE: usize = 64;

fn dot(x: usize, y: usize) -> Plate {
    Plate::from_fn(SIDE, |a, b| f32::from(a == x && b == y))
}

fn at(plate: &Plate, x: usize, y: usize) -> f32 {
    plate.cells()[y * plate.side() + x]
}

fn assert_near(got: f32, expected: f32, within: f32) {
    assert!(
        (got - expected).abs() <= within,
        "{got},该是 {expected}"
    );
}

/// 缩小后每格是盖住的那几个像素的平均;放大后还是原来那几块颜色。总的明暗不变。
#[test]
fn shrinking_averages_what_a_cell_covers() {
    // 4×2,红的一路是 0、100、200、40 / 20、60、80、100。
    let bytes: Vec<u8> = [0, 100, 200, 40, 20, 60, 80, 100]
        .into_iter()
        .flat_map(|red| [red, 7, 7, 255])
        .collect();
    let small = shrunk((4, 2), &bytes, [0, 4], 2);
    let seen: Vec<f32> =
        small.cells().iter().map(|v| v * 255.0).collect();
    for (got, expected) in
        seen.into_iter().zip([50.0, 120.0, 40.0, 90.0])
    {
        assert_near(got, expected, 1e-3);
    }

    let gray: Vec<u8> = (0..49).map(|v| v * 5).collect();
    let mean = |plate: &Plate| {
        plate.cells().iter().sum::<f32>()
            / plate.cells().len() as f32
    };
    for side in [3, 7, 20] {
        let plate = shrunk((7, 7), &gray, [0, 1], side);
        assert_near(mean(&plate) * 255.0, 120.0, 0.01);
    }
}

/// 糊开与真的高斯比:总量不变,中心与一个 sigma 处的高度都对得上。
#[test]
fn blurring_matches_a_gaussian() {
    for sigma in [3.0_f32, 6.0, 10.0] {
        let soft = dot(32, 32).blurred(sigma);
        let total: f32 = soft.cells().iter().sum();
        assert_near(total, 1.0, 0.01);
        let peak = 1.0
            / (2.0 * std::f32::consts::PI * sigma * sigma);
        let gauss = |away: f32| {
            peak * (-away * away / (2.0 * sigma * sigma))
                .exp()
        };
        for away in [0, sigma as usize] {
            assert_near(
                at(&soft, 32 + away, 32),
                gauss(away as f32),
                peak * 0.2,
            );
        }
    }
    let even = dot(0, 0).map(|_| 0.5).blurred(9.0);
    assert!(
        even.cells().iter().all(|v| (v - 0.5).abs() < 1e-4),
        "平的糊开还是平的,边上也是"
    );
}

/// 方窗里取最大、最小。
#[test]
fn widening_and_narrowing_use_a_square_window() {
    let wide = dot(10, 20).widest(3);
    let count =
        wide.cells().iter().filter(|v| **v == 1.0).count();
    assert_eq!(count, 49);
    assert_eq!(at(&wide, 13, 23), 1.0);
    assert_eq!(at(&wide, 14, 20), 0.0);
    assert!(
        wide.narrowest(3).cells() == dot(10, 20).cells(),
        "撑开再收回来还是一个点"
    );
}

/// 与挨个量直线距离比,最多长百分之九。
#[test]
fn distances_stay_close_to_straight_lines() {
    let spots = [(5, 9), (40, 30), (60, 2)];
    let plate = Plate::from_fn(SIDE, |x, y| {
        f32::from(spots.contains(&(x, y)))
    });
    let measured = plate.distance();
    for y in 0..SIDE {
        for x in 0..SIDE {
            let straight = spots
                .iter()
                .map(|(a, b)| {
                    (x as f32 - *a as f32)
                        .hypot(y as f32 - *b as f32)
                })
                .fold(f32::MAX, f32::min);
            let got = at(&measured, x, y);
            assert!(
                got >= straight - 1e-3
                    && got <= straight * 1.09 + 1e-3,
                "({x}, {y}):{got} 对 {straight}"
            );
        }
    }
    let empty = dot(0, 0).map(|_| 0.0).distance();
    assert!(empty.cells().iter().all(|v| *v > 1e5));
}

/// 往右、往上为正。
#[test]
fn slopes_point_right_and_up() {
    let ramp = Plate::from_fn(SIDE, |x, y| {
        x as f32 * 0.5 - y as f32 * 0.25
    });
    assert_eq!(ramp.slope(30 * SIDE + 30), [0.5, 0.25]);
}
