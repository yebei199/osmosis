use similar_asserts::assert_eq;

use super::*;
use crate::seam::Placement;

const SIZE: (u32, u32) = (1600, 900);

fn frame() -> WordsFrame<'static> {
    WordsFrame {
        placement: Placement {
            x: 0.5,
            y: 0.45,
            side: 0.6,
        },
        words: WordStage {
            line_y: 0.6,
            size: 0.1,
            gloss_size: 0.04,
            width: 0.88,
            presence: 1.0,
            next_y: 0.85,
            open: 1.0,
            ..Default::default()
        },
        ..Default::default()
    }
}

/// 一张 800×200 的浓度图,第一行的中线在 70。
fn sheet() -> Sheet {
    Sheet {
        size: Vec2::new(800.0, 200.0),
        first_line_y: 70.0,
        ink: [20.0, 780.0],
        em: 90.0,
    }
}

fn assert_near(got: f32, expected: f32) {
    assert!(
        (got - expected).abs() < 1e-3,
        "{got},该是 {expected}"
    );
}

fn written_in(
    frame: &WordsFrame<'_>,
    lines: [Option<&Sheet>; 3],
    since: f32,
    shown: f32,
) -> Uniforms {
    let room = Room::new(frame, SIZE);
    let mut look = Uniforms::default();
    look.write(&room, lines, since, shown);
    look
}

fn written(
    lines: [Option<&Sheet>; 3],
    since: f32,
) -> Uniforms {
    written_in(&frame(), lines, since, 1.0)
}

/// 三句都有时,第 `i` 句第一行的中线在画布哪一行。
fn middle(look: &Uniforms, i: usize) -> f32 {
    look.place[i].y + 70.0 * look.place[i].z
}

/// 站稳的当前句:第一行中线在界面说的地方,左右居中,原大,对齐到整像素。
#[test]
fn the_standing_line_lands_where_the_ui_said() {
    let odd = Sheet {
        size: Vec2::new(801.0, 200.0),
        first_line_y: 70.3,
        ..sheet()
    };
    let look = written([None, Some(&odd), None], 5.0);
    let place = look.place[1];
    assert_eq!(place.z, 1.0);
    assert_eq!(
        Vec2::new(place.x, place.y).fract(),
        Vec2::ZERO
    );
    assert!((place.y + 70.3 - 540.0).abs() <= 0.5);
    assert!((place.x + 400.5 - 800.0).abs() <= 0.5);
}

/// 当前句从挂着的位置和大小出发,移上去变成原大;路上不取整。
#[test]
fn the_current_line_rises_from_where_it_hung() {
    let sheet = sheet();
    let all = [Some(&sheet); 3];
    let start = written(all, 0.0);
    assert_near(start.place[1].z, 0.6);
    assert_near(middle(&start, 1), 0.85 * 900.0);
    assert_near(start.place[1].x, 800.0 - 240.0);
    assert_near(start.ink[1].y, 0.0);

    let halfway = written(all, 0.35);
    assert_near(halfway.place[1].z, 0.8);
    assert_near(middle(&halfway, 1), 0.725 * 900.0);

    let done = written(all, 2.0);
    assert_near(done.place[1].z, 1.0);
    assert_near(middle(&done, 1), 540.0);
    assert_near(done.ink[1].y, 1.0);
    assert_near(done.ink[1].z, 0.62);
}

/// 离场的原地淡掉。
#[test]
fn a_leaving_line_fades_where_it_stood() {
    let sheet = sheet();
    let line = [Some(&sheet), None, None];
    let start = written(line, 0.0);
    let gone = written(line, 0.4);
    assert_near(start.place[0].w, 1.0);
    assert_near(gone.place[0].w, 0.0);
    assert_eq!(start.place[0].y, gone.place[0].y);
    assert_near(middle(&gone, 0), 540.0);
}

/// 下一句小一号、暗一些、不点亮;刚出现时低一点,随挂出来的程度浮上来。
#[test]
fn the_next_line_floats_up_under_the_current_one() {
    let sheet = sheet();
    let all = [None, Some(&sheet), Some(&sheet)];
    let half = written_in(&frame(), all, 5.0, 0.5);
    let full = written_in(&frame(), all, 5.0, 1.0);
    assert_near(full.place[2].z, 0.6);
    assert_near(full.place[2].w, 1.0);
    assert_near(half.place[2].w, 0.5);
    assert_near(middle(&full, 2), 765.0);
    assert_near(middle(&half, 2), 765.0 + 0.025 * 900.0);
    assert_near(full.ink[2].y, 0.0);
    assert_near(full.ink[2].z, 0.68);
}

/// 当前句有两行原文时整句往上让,底边不碰挂着的下一句;下一句的位置不因它而变。
/// 离场时停在让过的那个位置,不跳回去。
#[test]
fn a_tall_line_makes_room_upwards() {
    let tall = Sheet {
        size: Vec2::new(800.0, 340.0),
        ..sheet()
    };
    let small = sheet();
    let look =
        written([None, Some(&tall), Some(&small)], 5.0);
    let bottom = look.place[1].y + 340.0;
    assert!(bottom < look.place[2].y);
    assert!(middle(&look, 1) < 540.0);
    assert_near(middle(&look, 2), 765.0);

    let next =
        written([Some(&tall), Some(&small), None], 0.0);
    assert_near(next.place[0].y, look.place[1].y);
    assert_near(middle(&next, 1), 765.0);
}

/// 收起字的路上实字先淡;场景收成一张封面时不挂下一句。
#[test]
fn letters_fade_first_and_a_shut_scene_hangs_nothing() {
    let sheet = sheet();
    let all = [None, Some(&sheet), Some(&sheet)];
    let mut fading = frame();
    fading.words.presence = 0.6;
    let look = written_in(&fading, all, 5.0, 1.0);
    assert_near(look.place[1].w, 0.0);

    let mut shut = frame();
    shut.words.open = 0.0;
    let look = written_in(&shut, all, 5.0, 1.0);
    assert_near(look.place[1].w, 1.0);
    assert_near(look.place[2].w, 0.0);
}

/// 场景铺开 `open` 成时封面那一层。
fn opened(open: f32) -> Uniforms {
    let mut frame = frame();
    frame.words.open = open;
    Uniforms::cover(
        &Room::new(&frame, SIZE),
        &Motion::default(),
        &Turnover::<()>::default(),
    )
}

/// 收成一张封面:远近与旋开都没有。坏值当收着。
#[test]
fn a_shut_scene_is_flat_and_still() {
    for (open, share) in [
        (1.0, 1.0),
        (0.5, 0.5),
        (f32::NAN, 0.0),
        (3.0, 1.0),
    ] {
        let mut look = opened(open);
        look.scenery(0.8, 0.6, 7);
        assert_near(look.open, share);
        assert_near(look.risen, 0.8 * share);
        assert_near(look.whirl, 0.6 * share);
        assert_eq!(look.seed, 7);
    }
}

/// FNV-1a 的公开测试向量,取低 16 位。
#[test]
fn the_seed_follows_the_cover() {
    assert_eq!(seed_of(b""), 0x9DC5);
    assert_eq!(seed_of(b"a"), 0x292C);
    assert_eq!(seed_of(b"foobar"), 0xF968);
}

/// 字号按窗高、行宽按窗宽换成像素。
#[test]
fn type_sizes_are_in_pixels() {
    let spec =
        Room::new(&frame(), SIZE).spec().expect("有字可排");
    assert_eq!(
        (spec.width_px, spec.size_px, spec.gloss_px),
        (1408.0, 90.0, 36.0)
    );
}

/// 字收起来了、尺寸没量出来或是坏值,就没有字,不去排版。
#[test]
fn hidden_or_broken_words_are_not_set() {
    let hidden = |change: fn(&mut WordStage)| {
        let mut frame = frame();
        change(&mut frame.words);
        Room::new(&frame, SIZE).spec().is_none()
    };
    assert!(hidden(|words| words.presence = 0.0));
    assert!(hidden(|words| words.presence = f32::NAN));
    assert!(hidden(|words| words.size = 0.0));
    assert!(hidden(|words| words.size = f32::NAN));
    assert!(hidden(|words| words.width = f32::NAN));
    assert!(hidden(|words| words.line_y = f32::NAN));
}

/// 字后面那片压暗:有字就暗,一句接一句时一直暗着不闪,唱完亮回来。
#[test]
fn the_cover_dims_only_behind_words() {
    let sheet = sheet();
    let line = Some(&sheet);
    for since in [0.0, 0.3, 0.6, 5.0] {
        let hush = written([line, line, None], since).hush;
        assert_near(hush, 1.0);
    }
    let hush = |lines, since| written(lines, since).hush;
    assert_near(hush([None, line, None], 0.0), 0.0);
    assert_near(hush([None, line, None], 5.0), 1.0);
    assert_near(hush([line, None, None], 5.0), 0.0);
    // 只挂着下一句,台上没有字。
    assert_near(hush([None, None, line], 5.0), 0.0);
}

/// 没有的那一句各项是 0,着色器据此不画它。
#[test]
fn an_absent_line_is_all_zeros() {
    let sheet = sheet();
    let look = written([None, Some(&sheet), None], 1.0);
    for i in [0, 2] {
        assert_eq!(look.place[i], Vec4::ZERO);
        assert_eq!(look.ink[i], Vec4::ZERO);
    }
    assert_eq!(look.ink[1].x, 90.0);
}

/// 封面中心换算过去,再按着色器的投影换回来,还是界面说的那一点。
#[test]
fn the_cover_centre_round_trips() {
    let mut frame = frame();
    frame.placement.x = 0.2;
    frame.placement.y = 0.3;
    let room = Room::new(&frame, SIZE);
    let aspect = 1600.0 / 900.0;
    assert_near(room.centre.x / aspect * 0.5 + 0.5, 0.2);
    assert_near(0.5 - room.centre.y * 0.5, 0.3);
}

#[test]
fn the_shader_reads_what_this_side_writes() {
    crate::canvas::checks::assert_matches::<Uniforms>(
        include_str!("../../words.wgsl"),
    );
}

/// 立起来、铺开着的一帧,镜头切近了 `close` 成。重心在封面右上。
fn danced(open: f32, close: f32) -> Uniforms {
    let mut look = opened(open);
    look.scenery(1.0, 0.0, 7);
    let moves = Moves {
        pulse: Pulse {
            beats: 0.2,
            power: 0.9,
            fall: 0.5,
        },
        close,
        ..Default::default()
    };
    let shape = Shape {
        heart: Vec2::new(0.4, 0.2),
        ..Default::default()
    };
    look.dance(&moves, &shape);
    look
}

/// 切近时封面放大,亮的那一处留在原地,退到一半就只大一半;收成一张封面时不切。
#[test]
fn a_close_shot_grows_around_the_bright_spot() {
    let (wide, close) =
        (danced(1.0, 0.0), danced(1.0, 1.0));
    assert!(close.half_side > wide.half_side * 1.1);
    assert_near(
        danced(1.0, 0.5).half_side,
        (wide.half_side + close.half_side) / 2.0,
    );
    let heart = |look: &Uniforms| {
        look.centre + Vec2::new(0.4, 0.2) * look.half_side
    };
    assert!((heart(&wide) - heart(&close)).length() < 1e-5);
    assert_eq!(wide.pulse.y, 0.9);

    let (wide, close) =
        (danced(0.0, 0.0), danced(0.0, 1.0));
    assert_eq!(wide.half_side, close.half_side);
    assert_eq!(wide.centre, close.centre);
}
