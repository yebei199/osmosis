use similar_asserts::assert_eq;

use super::*;

const SIDE: usize = 224;
const PIXELS: u32 = 300;

/// 暗底上一个亮圆:圆里近,圆外远。`middle` 是圆心在封面上哪儿(-1..1)。
fn ball(middle: Vec2) -> (Print, Depth) {
    let inside = |at: u32| {
        spot(at as usize, PIXELS as usize).distance(middle)
            < 0.5
    };
    let size = (PIXELS, PIXELS);
    let count = PIXELS * PIXELS;
    let rgba = (0..count)
        .flat_map(|at| {
            if inside(at) {
                [230, 180, 60, 255]
            } else {
                [20, 40, 90, 255]
            }
        })
        .collect();
    let near = (0..count)
        .map(|at| if inside(at) { 200 } else { 40 })
        .collect();
    (Print { size, rgba }, Depth { size, near })
}

fn carved(middle: Vec2) -> Cloud {
    let (print, depth) = ball(middle);
    Cloud::on_grid(&print, &depth, SIDE)
}

/// 封面上 `at` 处的那一片:形状,与往哪边鼓。
fn chip(cloud: &Cloud, at: Vec2) -> [[f32; 4]; 2] {
    let cell =
        |v: f32| ((v * 0.5 + 0.5) * SIDE as f32) as usize;
    chips(cloud)[cell(-at.y) * SIDE + cell(at.x)]
}

fn chips(cloud: &Cloud) -> &[[[f32; 4]; 2]] {
    cloud.front.as_chunks::<2>().0
}

/// 圆的边卷了起来:左边的朝左,右边的朝右,上边的朝上;中间的正对着人。
#[test]
fn the_rim_curls_away() {
    let cloud = carved(Vec2::ZERO);
    let form =
        |x: f32, y: f32| chip(&cloud, Vec2::new(x, y))[0];
    assert!(form(-0.44, 0.0)[1] < -0.15);
    assert!(form(0.44, 0.0)[1] > 0.15);
    assert!(form(0.0, 0.44)[2] > 0.15);
    let [_, x, y, _] = form(0.0, 0.0);
    assert!(x.hypot(y) < 0.05, "({x}, {y})");
}

/// 中间鼓得最多、直直朝人;边上鼓得少。
#[test]
fn the_middle_swells_the_most() {
    let cloud = carved(Vec2::ZERO);
    let push = |x: f32| {
        let [_, [x, y, z, _]] =
            chip(&cloud, Vec2::new(x, 0.0));
        Vec3::new(x, y, z)
    };
    let middle = push(0.0);
    assert!(middle.z > 0.8, "{middle}");
    assert!(middle.truncate().length() < 0.05);
    assert!(push(0.42).length() < 0.75 * middle.length());
}

/// 脸上再有一个小鼻子,光照看得见它,鼓的方向却不跟着它岔开:涨到顶时五官还在原来的相对位置上。
#[test]
fn small_features_do_not_steer_the_swell() {
    let (print, mut depth) = ball(Vec2::ZERO);
    for (at, near) in depth.near.iter_mut().enumerate() {
        let off = spot(at, PIXELS as usize).length();
        *near += (50.0 * (-off * off / 0.003).exp()) as u8;
    }
    let cloud = Cloud::on_grid(&print, &depth, SIDE);
    let beside = |x: f32| chip(&cloud, Vec2::new(x, 0.0));
    let ([form, push], [_, across]) =
        (beside(0.04), beside(-0.04));
    assert!(form[1] > 0.2, "看不见鼻子:{form:?}");
    let apart = push[0] - across[0];
    assert!(apart.abs() < 0.3 * form[1], "{apart}");
}

/// 断口之外处处有。
#[test]
fn only_the_break_is_torn() {
    let cloud = carved(Vec2::ZERO);
    let mut gone = 0;
    for (at, [form, _]) in chips(&cloud).iter().enumerate()
    {
        assert!((0.0..=1.0).contains(&form[0]));
        let off = (spot(at, SIDE).length() - 0.5).abs();
        assert!(off < 0.05 || form[3] == 0.0, "{at}");
        gone += usize::from(form[3] > 0.0);
    }
    assert!(gone > SIDE, "断口上有 {gone} 片");
}

/// 背后那一层只垫在圆的里侧,用的是外面的颜色,也比圆远。
#[test]
fn the_layer_behind_takes_after_the_background() {
    let cloud = carved(Vec2::ZERO);
    let (chips, rest) = cloud.behind.as_chunks::<2>();
    assert!(rest.is_empty());
    assert!(chips.len() > SIDE);
    for [[x, y, near, _], [red, _, blue, _]] in chips {
        let out = x.hypot(*y);
        assert!((0.3..0.54).contains(&out), "{out}");
        assert!(*near < 0.45, "{near}");
        assert!(blue > red, "({red}, {blue})");
    }
}

/// 身体的中心跟着亮的近的那一块走,但不会偏出中部;风往暗的那边吹,镜头往亮的那边切。
#[test]
fn the_centre_follows_the_subject_within_bounds() {
    let left = carved(Vec2::new(-0.4, 0.2)).shape;
    assert!(left.heart.x < -0.1 && left.heart.y > 0.0);
    assert!(left.wind.x > 0.0);
    assert_eq!(left.core.x, -CENTRED);

    let right = carved(Vec2::new(0.4, 0.2)).shape;
    assert!(right.heart.x > 0.1 && right.wind.x < 0.0);
    assert_eq!(right.core.x, CENTRED);
    assert_eq!(right.wind.y, left.wind.y);
}

/// 沙多半从轮廓或四边滑下来。
#[test]
fn sand_leaves_from_edges() {
    let shape = carved(Vec2::ZERO).shape;
    let steep = shape
        .crests
        .iter()
        .filter(|crest| {
            let at = Vec2::new(crest.x, crest.y);
            (at.length() - 0.5).abs() < 0.06
                || at.abs().max_element() > 0.62
        })
        .count();
    assert!(steep > CRESTS * 9 / 10, "{steep}");
}

/// 浓到看得见沙的起点有几处。门槛是 `words.wgsl` 里亮起一半的那一点。
fn plenty(shape: &Shape) -> usize {
    shape.crests.iter().filter(|c| c.w > 0.11).count()
}

/// 远近糊成一片的,沙从画里明暗的边上落;整张偏暗的,和自己比,照样有沙。
#[test]
fn blurry_and_dark_covers_shed_sand_too() {
    let (print, mut depth) = ball(Vec2::ZERO);
    depth.near.fill(128);
    let blurry = Cloud::on_grid(&print, &depth, SIDE).shape;
    assert!(plenty(&blurry) > CRESTS / 4);
    let on_the_rim = blurry
        .crests
        .iter()
        .filter(|c| c.w > 0.11)
        .filter(|c| {
            let off = Vec2::new(c.x, c.y).length() - 0.5;
            off.abs() < 0.06
        })
        .count();
    assert!(on_the_rim > CRESTS / 4, "{on_the_rim}");

    let (mut print, depth) = ball(Vec2::ZERO);
    for value in &mut print.rgba {
        *value /= 10;
    }
    let dark = Cloud::on_grid(&print, &depth, SIDE).shape;
    assert!(plenty(&dark) > CRESTS / 4);
}

/// 没有任何明暗和远近变化的一张,黑的也算:数都是好的,只有四边落一点。
#[test]
fn a_blank_cover_is_harmless() {
    for paint in [0, 128, 255] {
        for near in [0, 128, 255] {
            let (mut print, mut depth) = ball(Vec2::ZERO);
            print.rgba.fill(paint);
            depth.near.fill(near);
            let shape =
                Cloud::on_grid(&print, &depth, SIDE).shape;
            assert!(shape.heart.length() < 1e-3);
            for crest in shape.crests {
                assert!(crest.is_finite(), "{crest}");
                assert!((0.0..=1.0).contains(&crest.w));
            }
        }
    }
}

/// 一马平川:处处正对着人,背后不用垫,数都是好的。
#[test]
fn a_flat_map_stays_flat() {
    let (print, mut depth) = ball(Vec2::ZERO);
    depth.near.fill(128);
    let cloud = Cloud::on_grid(&print, &depth, SIDE);
    assert!(cloud.behind.is_empty());
    for [[near, x, y, torn], _] in chips(&cloud) {
        assert!((near - 128.0 / 255.0).abs() < 1e-3);
        assert!(x.hypot(*y) < 0.02, "({x}, {y})");
        assert_eq!(*torn, 0.0);
    }
}
