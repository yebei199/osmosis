use std::f64::consts::TAU;

use super::*;

fn tone(rate: u32, hertz: f64, count: usize) -> Vec<f32> {
    (0..count)
        .map(|i| {
            (TAU * hertz * i as f64 / f64::from(rate)).sin()
                as f32
        })
        .collect()
}

fn resampled(
    rate: u32,
    samples: &[f32],
    piece: usize,
) -> Vec<f32> {
    let rate = NonZero::new(rate).expect("非零");
    let mut resampler = Resampler::new(rate);
    let mut out = Vec::new();
    for piece in samples.chunks(piece) {
        resampler.push(piece, &mut out);
    }
    resampler.finish(&mut out);
    out
}

/// 可闻的音原样留下,连相位都不动;长度按比例。
#[test]
fn an_audible_tone_keeps_its_shape_and_place() {
    for rate in [8_000, 22_050, 44_100, 48_000, 96_000] {
        let input = tone(rate, 1_000.0, rate as usize + 7);
        let output = resampled(rate, &input, 1_024);
        assert_eq!(
            output.len(),
            (input.len() * 22_050).div_ceil(rate as usize),
            "{rate}"
        );
        let expected = tone(RATE, 1_000.0, output.len());
        // 两头半个冲激响应之内,歌外的静音也搅了进来
        for at in 600..output.len() - 600 {
            assert!(
                (output[at] - expected[at]).abs() < 1e-3,
                "{rate} 的第 {at} 个: {} 该是 {}",
                output[at],
                expected[at]
            );
        }
    }
}

/// 新采样率装不下的音要滤干净,不能折回来冒充低音。
#[test]
fn a_tone_beyond_the_new_range_is_gone() {
    let input = tone(48_000, 15_000.0, 48_000);
    let output = resampled(48_000, &input, 1_024);
    for sample in &output[600..output.len() - 600] {
        assert!(sample.abs() < 1e-4, "{sample}");
    }
}

/// 一次给多少不影响结果。
#[test]
fn the_size_of_each_piece_does_not_matter() {
    let input = tone(48_000, 700.0, 20_000);
    assert_eq!(
        resampled(48_000, &input, 1),
        resampled(48_000, &input, input.len())
    );
}
