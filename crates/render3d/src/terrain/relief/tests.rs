use similar_asserts::assert_eq;

use super::*;

/// 只有第 `bins` 段响着的频谱。
fn tone(bins: std::ops::Range<usize>) -> Vec<u8> {
    let mut audio = vec![0; SPECTRUM];
    audio[bins].fill(255);
    audio
}

/// 最响的那一点离谷底几个点。
fn loudest(bands: &Bands) -> usize {
    (0..SIDE)
        .max_by(|&i, &j| bands[i].total_cmp(&bands[j]))
        .expect("一侧总有点")
}

fn heights(bands: &Bands, along: f32) -> Vec<f32> {
    (0..COLUMNS).map(|c| height(bands, c, along)).collect()
}

/// 左右对称,一路往外,正中是谷底,边上伸到头。
#[test]
fn columns_spread_evenly_to_both_sides() {
    assert_eq!(across(SIDE - 1), 0.0);
    assert!((across(COLUMNS - 1) - REACH).abs() < 1e-3);
    for column in 1..COLUMNS {
        assert!(across(column) > across(column - 1));
        let mirrored = across(COLUMNS - 1 - column);
        assert!((across(column) + mirrored).abs() < 1e-3);
    }
}

/// 频率越高的声音,山离谷底越远。
#[test]
fn higher_sounds_rise_further_out() {
    let places = [1..5, 20..30, 80..110, 250..330]
        .map(|bins| loudest(&bands(&tone(bins))));
    assert!(places.is_sorted(), "{places:?}");
    assert!(places[0] < places[1], "{places:?}");
    assert!(places[2] < places[3], "{places:?}");
}

/// 一个 bin 独响也不会立起一根刺:相邻两点差不到自己的一半。
#[test]
fn a_lone_bin_is_not_a_spike() {
    let bands = bands(&tone(60..61));
    let top = bands[loudest(&bands)];
    assert!(top > 0.0);
    for pair in bands.windows(2) {
        assert!((pair[0] - pair[1]).abs() < top * 0.5);
    }
}

/// 坏载荷与静音一样,不 panic。
#[test]
fn a_short_payload_is_silence() {
    for audio in [&[][..], &[255; 10]] {
        assert_eq!(bands(audio), [0.0; SIDE]);
    }
    assert_eq!(bands(&[0; SPECTRUM]), [0.0; SIDE]);
}

/// 越响越高,谁也不会反而矮下去;谷底不管多响都还是谷底。
#[test]
fn sound_raises_the_hills_and_spares_the_valley() {
    for along in [0.0, 3.7, 250.0] {
        let quiet = heights(&[0.0; SIDE], along);
        let some = heights(&[0.4; SIDE], along);
        let loud = heights(&[0.9; SIDE], along);
        for column in 0..COLUMNS {
            assert!(some[column] >= quiet[column]);
            assert!(loud[column] >= some[column]);
            assert!(loud[column] <= TOP);
        }
        assert_eq!(loud[SIDE - 1], quiet[SIDE - 1]);
        let raised: f32 = loud
            .iter()
            .zip(&quiet)
            .map(|(l, q)| l - q)
            .sum();
        assert!(raised > COLUMNS as f32 * 0.5, "{raised}");
    }
}

/// 安静时低,但不是一块平板:横着、顺着都有起伏。
#[test]
fn silence_still_rolls_gently() {
    let quiet = [0.0; SIDE];
    let row = heights(&quiet, 5.0);
    let top = row.iter().copied().fold(0.0, f32::max);
    let low = row.iter().copied().fold(TOP, f32::min);
    assert!(top < TOP * 0.25, "{top}");
    assert!(top - low > 0.1, "{low}..{top}");
    let ahead = heights(&quiet, 8.0);
    let moved = row
        .iter()
        .zip(&ahead)
        .map(|(a, b)| (a - b).abs())
        .fold(0.0, f32::max);
    assert!(moved > 0.1, "{moved}");
}
