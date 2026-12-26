use bevy::color::{Oklaba, Srgba};

use super::Stain;

const SIDE: u32 = 80;

/// 左半一色、右半另一色的封面。
fn halves(left: [u8; 4], right: [u8; 4]) -> Vec<u8> {
    (0..SIDE * SIDE)
        .flat_map(|i| {
            if i % SIDE < SIDE / 2 { left } else { right }
        })
        .collect()
}

fn read(left: [u8; 4], right: [u8; 4]) -> Stain {
    Stain::read(SIDE, SIDE, &halves(left, right))
        .expect("封面应当读得出")
}

fn plain(color: [u8; 4]) -> Stain {
    read(color, color)
}

fn chroma(lab: Oklaba) -> f32 {
    lab.a.hypot(lab.b)
}

fn assert_dark(stain: Stain) {
    for anchor in stain.anchors {
        assert!(
            (0.135..=0.56).contains(&anchor.lightness),
            "{anchor:?}"
        );
    }
    let [low, high] = stain.span;
    assert!(0.0 <= low && low < high && high <= 1.0);
}

const RED: [u8; 4] = [200, 30, 40, 255];
const BLUE: [u8; 4] = [30, 60, 200, 255];

#[test]
fn anchors_stay_dark_enough_for_white_text() {
    for color in [
        RED,
        BLUE,
        [250, 230, 20, 255],
        [120, 255, 200, 255],
        [255, 255, 255, 255],
        [0, 0, 0, 255],
    ] {
        assert_dark(plain(color));
        assert_dark(read(color, RED));
    }
    assert_dark(Stain::neutral());
}

#[test]
fn both_colors_of_a_two_tone_cover_survive() {
    let anchors = read(RED, BLUE).anchors;
    let blocks: Vec<Srgba> = anchors[..4]
        .iter()
        .map(|&lab| Srgba::from(lab))
        .collect();
    assert!(blocks.iter().any(|c| {
        c.red > c.green + 0.2 && c.red > c.blue + 0.2
    }));
    assert!(blocks.iter().any(|c| {
        c.blue > c.red + 0.2 && c.blue > c.green + 0.2
    }));
}

#[test]
fn a_single_color_cover_still_varies() {
    let anchors = plain(RED).anchors;
    assert!(anchors[1..4].iter().any(|&a| a != anchors[0]));
}

#[test]
fn gray_and_white_covers_stay_colorless() {
    for color in
        [[128, 128, 128, 255], [255, 255, 255, 255]]
    {
        let stain = plain(color);
        assert_dark(stain);
        for anchor in stain.anchors {
            assert!(chroma(anchor) < 0.01, "{anchor:?}");
        }
    }
}

#[test]
fn unusable_covers_are_refused() {
    let clear = halves([200, 30, 40, 0], [0, 0, 0, 0]);
    assert_eq!(Stain::read(SIDE, SIDE, &clear), None);

    let cover = halves(RED, BLUE);
    assert_eq!(Stain::read(SIDE, SIDE + 1, &cover), None);
    assert_eq!(Stain::read(SIDE, SIDE - 1, &cover), None);
    assert_eq!(Stain::read(0, 0, &[]), None);
    assert_eq!(
        Stain::read(u32::MAX, u32::MAX, &cover),
        None
    );
}

#[test]
fn a_tiny_cover_is_readable() {
    let stain =
        Stain::read(1, 1, &RED).expect("一个像素也是封面");
    assert_dark(stain);
    assert!(chroma(stain.anchors[0]) > 0.1);
}
