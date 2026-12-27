use bevy::math::Rect;
use similar_asserts::assert_eq;

use super::super::blocked::Blocked;
use super::super::camera::Walk;
use super::*;

fn facts() -> Facts {
    Facts {
        line: 0.4,
        solid: true,
        focus: Vec2::ZERO,
        bright: 0.5,
        blocked: Blocked::of(&[0.1; 64], 8, 0.5),
    }
}

fn set(inside: f32, fold: f32) -> Uniforms {
    let pose = Pose::new(
        Walk {
            inside,
            push: inside * 0.3,
        },
        1.6,
        (Vec2::new(0.1, 0.2), 0.6),
        Vec2::ZERO,
    );
    Uniforms::set(
        Vec2::new(1600.0, 1000.0),
        &pose,
        &Motion::default(),
        &facts(),
        fold,
    )
}

fn line(deep: f32) -> (Placed, Sheet) {
    let placed = Placed {
        at: Vec2::new(0.2, 0.3),
        scale: 1.0,
        ink: 1.0,
        deep,
        hush: 1.0,
    };
    let sheet = Sheet {
        size: Vec2::new(600.0, 300.0),
        words: Rect::new(100.0, 100.0, 500.0, 160.0),
        em: 80.0,
        margin: 80.0,
    };
    (placed, sheet)
}

/// 间奏时照界面摆的来,没有尘埃,景不暗。
#[test]
fn an_interlude_shows_the_plain_cover() {
    let mut look = set(0.0, 0.0);
    look.write([None, None], 1.0, 0.5);
    assert_eq!(look.centre, Vec2::new(0.1, 0.2));
    assert_eq!((look.half_side, look.push), (0.6, 0.0));
    assert_eq!((look.dust, look.dim), (0.0, 1.0));
    // 静音时底也不全黑,与化字同一个响度。
    assert_eq!(look.energy, Motion::default().energy());
    assert_eq!(look.place, [Vec4::ZERO; 2]);
}

/// 换封面时旧的淡掉、退远,收完就看不见了。
#[test]
fn folding_fades_the_set_away() {
    let [open, half, gone] =
        [0.0, 0.5, 1.0].map(|fold| set(1.0, fold));
    assert_eq!((open.shown, gone.shown), (1.0, 0.0));
    assert!(half.half_side < open.half_side);
    assert_eq!(gone.dust, 0.0);
}

/// 有字时身后的景暗下去,背景越亮压得越多;字收起来就亮回来。
#[test]
fn a_line_dims_what_is_behind_it() {
    let dim = |presence, bright| {
        let mut look = set(1.0, 0.0);
        let lines = [None, Some(line(0.4))];
        look.write(lines, presence, bright);
        look.dim
    };
    assert!(dim(1.0, 0.9) < dim(1.0, 0.5));
    assert!(dim(1.0, 0.5) < 1.0);
    assert_eq!(dim(0.0, 0.5), 1.0);
}

/// 两句各写各的那一格;上场的在后。
#[test]
fn each_line_has_its_own_slot() {
    let mut look = set(1.0, 0.0);
    look.write([None, Some(line(1.05))], 0.5, 0.5);
    assert_eq!(look.place[0], Vec4::ZERO);
    assert_eq!(
        look.place[1],
        Vec4::new(0.2, 0.3, 1.0, 0.5)
    );
    assert_eq!(
        look.sheet[1],
        Vec4::new(300.0, 130.0, 600.0, 300.0)
    );
    assert_eq!(look.lines, Vec4::new(0.0, 1.05, 0.0, 80.0));
    assert_eq!(look.dim_from, FRONT_HUSH);
}

/// 一下鼓把镜头往里顶一点点,很快收回去,连着几下也有个头。
#[test]
fn a_kick_nudges_the_camera() {
    let kick = |age| Kick { age, strength: 1.0 };
    assert_eq!(thump(&[]), 0.0);
    assert!(thump(&[kick(0.0)]) > thump(&[kick(0.2)]));
    assert!(thump(&[kick(1.0)]) < THUMP * 0.01);
    assert!(thump(&[kick(0.0); 3]) <= THUMP);
}

#[test]
fn the_shader_reads_what_this_side_writes() {
    crate::canvas::checks::assert_matches::<Uniforms>(
        include_str!("../../diorama.wgsl"),
    );
}
