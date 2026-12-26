use similar_asserts::assert_eq;

use super::*;

const SILENCE: [u8; 512] = [0; 512];

/// 滚了多少行,连零头。
fn rolled(strata: &Strata) -> f32 {
    (strata.made - (ROWS - 1)) as f32 + strata.since
}

/// 一行里最高的那点,贴图里的数。
fn summit(layer: &Layer) -> u16 {
    layer
        .bytes
        .as_chunks()
        .0
        .iter()
        .copied()
        .map(u16::from_be_bytes)
        .max()
        .expect("一行总有点")
}

/// 照 60 帧放 `secs` 秒,交回定下来的各行。
fn play(
    strata: &mut Strata,
    audio: &[u8],
    secs: f32,
) -> Vec<Layer> {
    (0..(secs * 60.0) as usize)
        .filter_map(|_| strata.step(audio, 1.0 / 60.0))
        .collect()
}

/// 滚多快只看时间,不看帧率;每一帧都往前走一点,不一格一格跳。
#[test]
fn the_ground_rolls_at_the_same_pace_at_any_frame_rate() {
    for rate in [30u16, 60, 144] {
        let mut strata = Strata::default();
        let mut last = 0.0;
        for _ in 0..rate * 2 {
            strata.step(&SILENCE, 1.0 / f32::from(rate));
            let now = rolled(&strata);
            assert!(now > last && now - last < 0.6);
            last = now;
        }
        assert!((last - 2.0 * RATE).abs() < 0.01, "{last}");
    }
}

/// 时钟没走、倒着走、坏值:地面原地不动。
#[test]
fn a_stopped_clock_holds_the_ground_still() {
    let mut strata = Strata::default();
    for delta in [0.0, -1.0, f32::NAN, f32::INFINITY] {
        assert_eq!(strata.step(&SILENCE, delta), None);
    }
    assert_eq!(rolled(&strata), 0.0);
}

/// 卡了三秒也只定一行,不往前跳。
#[test]
fn a_stall_lays_a_single_row() {
    let mut strata = Strata::default();
    assert!(strata.step(&SILENCE, 3.0).is_some());
    assert_eq!(rolled(&strata), 1.0);
}

/// 新的一行接在上一行后面,到头绕回去;每行都填满贴图的一行。
#[test]
fn rows_follow_each_other_around_the_ring() {
    let mut strata = Strata::default();
    let layers = play(&mut strata, &SILENCE, 10.0);
    assert!(layers.len() > ROWS);
    for (i, layer) in layers.iter().enumerate() {
        assert_eq!(layer.row, i % ROWS);
        assert_eq!(layer.bytes.len(), COLUMNS * 2);
    }
    assert_eq!(Strata::bed().len(), ROWS * COLUMNS * 2);
}

/// 响起来山就高,停下来又落回去。
#[test]
fn a_loud_moment_is_a_ridge_between_plains() {
    let mut strata = Strata::default();
    let highest = |layers: &[Layer]| {
        layers.iter().map(summit).max().expect("放了几行")
    };
    let before = highest(&play(&mut strata, &SILENCE, 1.0));
    let loud =
        highest(&play(&mut strata, &[200; 512], 1.0));
    play(&mut strata, &SILENCE, 1.0);
    let after = highest(&play(&mut strata, &SILENCE, 1.0));
    assert!(loud > before * 2, "{before} {loud}");
    assert!(after < loud / 2, "{loud} {after}");
}

/// 小声的歌也立得起山;几乎听不见的不放大。
#[test]
fn soft_songs_are_lifted_but_silence_is_not() {
    let level = |volume: u8| {
        let mut strata = Strata::default();
        play(&mut strata, &[volume; 512], 2.0);
        let gain = FULL / strata.peak.max(QUIET_PEAK);
        strata.soft[1].iter().copied().fold(0.0, f32::max)
            * gain
    };
    assert!((level(80) - level(200)).abs() < 0.05);
    assert!(level(5) < 0.2);
}
