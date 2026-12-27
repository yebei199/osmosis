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
        ink: Rect::new(20.0, 20.0, 780.0, 120.0),
        em: 90.0,
        dot: 3.0,
    }
}

fn assert_near(got: f32, expected: f32) {
    assert!(
        (got - expected).abs() < 1e-3,
        "{got},该是 {expected}"
    );
}

/// 界面说第一行字的中线在哪,它就在哪;左右居中;一个像素对一个像素。
#[test]
fn the_first_line_lands_where_the_ui_said() {
    let room = Room::new(&frame(), SIZE);
    let at = room.origin(&sheet());
    assert_near(at.y + 70.0, 0.6 * 900.0);
    assert_near(at.x + 400.0, 800.0);

    let odd = Sheet {
        size: Vec2::new(801.0, 200.0),
        first_line_y: 70.3,
        ..sheet()
    };
    assert_eq!(room.origin(&odd).fract(), Vec2::ZERO);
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

/// 去拼字的取自字背后那一片:字往下挪,取的也往下挪;字正压着封面中心时就是正中。
#[test]
fn the_clearing_is_behind_the_words() {
    let centre = |line_y: f32| {
        let mut frame = frame();
        frame.words.line_y = line_y;
        Room::new(&frame, SIZE).clearing(&sheet()).centre
    };
    // 封面中心在 405 像素;整块字高 200,中线比第一行低 30。
    assert_near(centre((405.0 - 30.0) / 900.0), 0.5);
    // 封面高 540 像素:字往下挪半个封面,就在封面底边。
    assert_near(
        centre((405.0 - 30.0 + 270.0) / 900.0),
        1.0,
    );
}

/// 实字等粒子快到齐才从左边开始显,译文更晚;最后都全显出来。
#[test]
fn letters_wait_for_the_grains() {
    let early = Show::coming(FLY * 0.5);
    assert!(early.along < 0.0);
    assert_eq!(early.gloss, 0.0);
    let late = Show::coming(60.0);
    assert!(late.along > 2.0);
    assert_near(late.words, 0.92);
    assert_near(late.gloss, 0.8);
}

/// 离场的一句先是全显着的,很快淡干净,不与新的一句叠着。
#[test]
fn a_leaving_line_fades_out_quickly() {
    let start = Show::leaving(0.0);
    assert_near(start.words, 0.92);
    assert_near(start.gloss, 0.8);
    let gone = Show::leaving(0.3);
    assert_eq!((gone.words, gone.gloss), (0.0, 0.0));
}

fn written(
    lines: [Option<&Sheet>; 2],
    since: f32,
) -> Uniforms {
    let room = Room::new(&frame(), SIZE);
    let mut look = Uniforms::default();
    look.write(&room, lines, since);
    look
}

/// 字后面那片压暗:有字就暗,一句接一句时一直暗着不闪,飞回封面后亮回来。
#[test]
fn the_cover_dims_only_behind_words() {
    let sheet = sheet();
    let line = Some(&sheet);
    for since in [0.0, 0.3, 0.6, 5.0] {
        let hush = written([line, line], since).hush;
        assert_near(hush, 1.0);
    }
    assert_near(written([None, line], 0.0).hush, 0.0);
    assert_near(written([None, line], 5.0).hush, 1.0);
    assert_near(written([line, None], 5.0).hush, 0.0);
    assert_near(written([None, None], 5.0).hush, 0.0);
}

/// 没有的那一句各项是 0,着色器据此不画它。
#[test]
fn an_absent_line_is_all_zeros() {
    let sheet = sheet();
    let look = written([None, Some(&sheet)], 1.0);
    assert_eq!(look.ink[0], Vec4::ZERO);
    assert_eq!(look.show[0], Vec4::ZERO);
    assert_eq!(look.ink[1].z, 90.0);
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
