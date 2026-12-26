use similar_asserts::assert_eq;

use super::*;
use crate::terrain::relief::{self, COLUMNS, SIDE};
use crate::terrain::strata::ROWS;

const WIDE: (u32, u32) = (1600, 1000);

fn look(
    placement: Placement,
    size: (u32, u32),
) -> Uniforms {
    Uniforms::new(
        &placement,
        size,
        &Strata::default(),
        &Motion::default(),
        &Turnover::<()>::default(),
        [None, None],
    )
}

/// 一张蓝底、角上一块黄的封面的代表色。
fn blue_and_gold() -> Stain {
    let pixels: Vec<u8> = (0..64 * 64)
        .flat_map(|i| {
            if i % 64 < 16 {
                [230, 190, 40, 255]
            } else {
                [30, 60, 170, 255]
            }
        })
        .collect();
    Stain::read(64, 64, &pixels).expect("是张好封面")
}

fn brightness(c: Vec4) -> f32 {
    0.3 * c.x + 0.59 * c.y + 0.11 * c.z
}

/// 圆心与直径照界面说的来:单位是半个窗高,原点在窗口中心,y 朝上。
#[test]
fn the_sun_sits_where_the_ui_said() {
    let look = look(
        Placement {
            x: 0.25,
            y: 0.4,
            side: 0.6,
        },
        WIDE,
    );
    assert!((look.centre.x + 0.8).abs() < 1e-5);
    assert!((look.centre.y - 0.2).abs() < 1e-5);
    // 直径 0.6 个窗高 = 1.2 个半窗高,半径是它的一半。
    assert!((look.radius - 0.6).abs() < 1e-5);
}

/// 窄屏把山往中间收,宽屏不往外拉;坏的摆位不带进着色器。
#[test]
fn narrow_windows_gather_the_hills() {
    let gather =
        |size| look(Placement::default(), size).gather;
    assert!(gather((420, 900)) < gather(WIDE));
    assert!(gather((420, 900)) >= TIGHTEST);
    assert_eq!(gather((3000, 1000)), 1.0);

    let broken = look(
        Placement {
            x: f32::NAN,
            y: 0.5,
            side: f32::NAN,
        },
        WIDE,
    );
    assert!(broken.centre.is_finite());
    assert!(broken.radius.is_finite());
}

/// 地面一直铺到脚边还不越过眼睛,用到的行环里都有,三角形不超过四万。
#[test]
fn the_ground_reaches_the_feet_within_budget() {
    let last = DENSE as f32 + (STRIPS - DENSE) as f32 * 0.5;
    let near = FAR - (last + 1.0) * STRIDE;
    assert!(near > 0.0 && near < 0.6, "{near}");
    // 样条往后多用两行,滚动中再多一行。
    assert!(last + 3.0 < ROWS as f32);
    let triangles = STRIPS as usize * (COLUMNS - 1) * 2;
    assert!(triangles <= 40_000, "{triangles}");
}

/// 鼓点刚到时太阳还没动,很快胀到最大,半秒后收回去;几下叠起来也有个顶。
#[test]
fn a_kick_swells_the_sun_briefly() {
    let at = |age| swell(&[Kick { age, strength: 1.0 }]);
    assert_eq!(at(0.0), 0.0);
    assert!((at(SWELL_SECS) - 1.0).abs() < 1e-5);
    assert!(at(0.5) < 0.02);
    let one = Kick {
        age: SWELL_SECS,
        strength: 1.0,
    };
    assert!(swell(&[one; 3]) <= 1.2);
}

/// 越高越亮:岩石最暗,低处的线、坡上的线、山脊的线依次亮上去。
#[test]
fn higher_lines_are_brighter() {
    let stain = blue_and_gold();
    for side in [None, Some(&stain)] {
        let paint = paint([None, side], 1.0);
        let steps: Vec<_> = paint[..4]
            .iter()
            .map(|c| brightness(*c))
            .collect();
        assert!(steps.is_sorted(), "{steps:?}");
        assert!(steps[0] < 0.2, "{steps:?}");
    }
}

/// 颜色跟着封面:坡是主色,山脊换成另一个色相;没有封面就是灰的。
#[test]
fn the_ground_wears_the_cover() {
    let stain = blue_and_gold();
    let [_, _, slope, crest, _] =
        paint([None, Some(&stain)], 1.0);
    assert!(slope.z > slope.x, "坡该是蓝的: {slope}");
    assert!(crest.x > crest.z, "脊该是黄的: {crest}");

    for gray in paint([None, None], 1.0) {
        let c = gray.truncate();
        let spread = c.max_element() - c.min_element();
        assert!(spread < 0.01, "{gray}");
    }
}

/// 换到一半的颜色在两头之间,两头各是各的。
#[test]
fn colors_turn_over_with_the_cover() {
    let stain = blue_and_gold();
    let sides = [Some(&stain), None];
    let slope = |part| paint(sides, part)[2];
    let blueness = |c: Vec4| c.z - c.x;
    assert!(blueness(slope(0.0)) > blueness(slope(0.5)));
    assert!(blueness(slope(0.5)) > blueness(slope(1.0)));
    assert!(blueness(slope(1.0)).abs() < 0.01);
}

#[test]
fn the_shader_reads_what_this_side_writes() {
    crate::canvas::checks::assert_matches::<Uniforms>(
        include_str!("../../terrain.wgsl"),
    );
}

/// 所有频段一直响到顶时,太阳上半边平均被山挡掉几成。逐点从眼睛往太阳看过去,沿途的山高过视线就算挡住。
/// `gather` 是窄屏把两边的山收拢多少。
fn hidden(radius: f32, gather: f32) -> f32 {
    // 与 terrain.wgsl 的 EYE、LENS 相同。
    let (eye, lens) = (1.05, 1.75);
    let rows = (FAR / STRIDE) as usize;
    let land: Vec<Vec<f32>> = (0..rows * 8)
        .map(|made| {
            let along = made as f32 * STRIDE;
            let height =
                |c| relief::height(&[0.9; SIDE], c, along);
            (0..COLUMNS).map(height).collect()
        })
        .collect();
    let columns: Vec<f32> = (0..COLUMNS)
        .map(|c| relief::across(c) * gather)
        .collect();
    let (mut seen, mut blocked) = (0, 0);
    for newest in (rows..land.len()).step_by(16) {
        for (x, y) in upper_half() {
            let side = x * radius / lens;
            let up =
                (y + HORIZON) * radius / lens - eye / FAR;
            let hit = (0..rows - 6).any(|back| {
                let z = FAR - back as f32 * STRIDE;
                let column = columns
                    .partition_point(|at| *at < side * z)
                    .min(COLUMNS - 1);
                land[newest - back][column] > eye + up * z
            });
            seen += 1;
            blocked += usize::from(hit);
        }
    }
    blocked as f32 / seen as f32
}

/// 单位圆上半边里均匀撒的点。
fn upper_half() -> impl Iterator<Item = (f32, f32)> {
    let step = |i: i32| i as f32 / 10.0;
    (-10..=10)
        .flat_map(move |i| {
            (0..=10).map(move |j| (step(i), step(j)))
        })
        .filter(|(x, y)| x * x + y * y <= 1.0)
}

/// 哪怕所有频段一直顶满,太阳的上半边也至少露着一半:宽屏、手机都是。
#[test]
fn loud_hills_leave_the_sun_in_view() {
    let (wide, phone) =
        (hidden(0.44, 1.0), hidden(0.37, 0.5));
    assert!(wide.max(phone) < 0.5, "{wide} {phone}");
}
