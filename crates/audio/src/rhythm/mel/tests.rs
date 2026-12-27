use std::f64::consts::TAU;

use super::*;

fn mel_of(samples: &[f32]) -> Option<Vec<Frame>> {
    let rate = NonZero::new(RATE).expect("非零");
    let mut mel = Mel::new(rate, Duration::ZERO);
    for piece in samples.chunks(1_024) {
        mel.push(piece);
    }
    mel.finish()
}

/// 准绳取自训练时用的那份前端(torchaudio),喂的是同一段两个音的信号:
/// 首帧与末帧验两端的镜像补齐,中间那帧验窗、幅度与频带。
#[test]
fn it_matches_the_front_end_used_in_training() {
    let song: Vec<f32> = (0..RATE)
        .map(|i| {
            let at = TAU * f64::from(i) / f64::from(RATE);
            (0.5 * (440.0 * at + 1.0).sin()
                + 0.25 * (3_000.0 * at).sin())
                as f32
        })
        .collect();
    let frames = mel_of(&song).expect("够长");
    assert_eq!(frames.len(), 51);
    let bands = [0, 10, 16, 17, 77, 80, 81];
    for (frame, expected) in [
        (
            0,
            [
                5.1890, 5.8281, 7.2397, 6.6107, 6.6915,
                7.0738, 6.3783,
            ],
        ),
        (
            25,
            [
                0.2798, 2.1136, 7.6282, 5.6070, 2.6902,
                3.9827, 1.5843,
            ],
        ),
        (
            50,
            [
                5.3082, 5.9666, 8.0330, 7.0305, 6.2615,
                6.6466, 5.9727,
            ],
        ),
    ] {
        for (band, expected) in
            bands.into_iter().zip(expected)
        {
            let got = frames[frame][band];
            assert!(
                (got - expected).abs() < 0.01,
                "第 {frame} 帧第 {band} 带是 {got},该是 {expected}"
            );
        }
    }
}

#[test]
fn silence_is_zero_and_a_blip_has_no_spectrum() {
    let frames = mel_of(&[0.0; 44_100]).expect("够长");
    assert_eq!(frames.len(), 101);
    assert!(
        frames.as_flattened().iter().all(|v| *v == 0.0)
    );
    assert!(mel_of(&[0.5; 500]).is_none());
    assert!(mel_of(&[]).is_none());
}
