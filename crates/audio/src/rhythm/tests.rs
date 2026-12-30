use super::*;

const RATE: u32 = 48_000;

fn ear() -> Ear {
    let rate = NonZero::new(RATE).expect("非零");
    Ear {
        weights: b"no model",
        rate: f64::from(RATE),
        mel: mel::Mel::new(rate, Duration::ZERO),
        power: Vec::new(),
    }
}

/// 一声咔嗒:30 毫秒、很快落下去的 2 kHz。
fn click(song: &mut [f32], at: f64, loud: f32) {
    let start = (at * f64::from(RATE)) as usize;
    for (i, sample) in
        song[start..][..1_440].iter_mut().enumerate()
    {
        let age = i as f32 / RATE as f32;
        *sample += loud
            * (-age * 150.0).exp()
            * (std::f32::consts::TAU * 2_000.0 * age).sin();
    }
}

/// 一首节拍器:一拍半秒,每小节第一拍响一倍,第七拍没响;后一半整体轻一半。
/// 模型的那份几率按听到的咔嗒给,别的每一步都走真的。
#[test]
fn a_metronome_reads_as_even_bars() {
    let mut song = vec![0.0; RATE as usize * 16];
    let mut logits = vec![[-5.0_f32; 2]; 801];
    for beat in (0..32).filter(|&beat| beat != 7) {
        let down = beat % 4 == 0;
        let loud = if down { 0.8 } else { 0.4 };
        let half = if beat < 16 { 1.0 } else { 0.5 };
        click(
            &mut song,
            f64::from(beat) * 0.5,
            loud * half,
        );
        logits[beat as usize * 25] =
            [5.0, if down { 5.0 } else { -5.0 }];
    }
    let mut ear = Some(ear());
    for block in song.chunks(BLOCK_FRAMES) {
        let power = block
            .iter()
            .map(|sample| f64::from(sample * sample))
            .sum::<f64>()
            / BLOCK_FRAMES as f64;
        ear = ear.and_then(|ear| ear.hear(power, block));
    }
    let ear = ear.expect("不长");
    let passages =
        passages(&logits, &ear.power, ear.length());

    assert_eq!(passages.len(), 8, "{passages:#?}");
    let mut levels = Vec::new();
    for (bar, passage) in passages.into_iter().enumerate() {
        let Passage {
            start,
            end,
            level,
            beats,
        } = passage;
        assert_eq!(start, bar as f64 * 2.0);
        // 歌的结尾按整块算,比 16 秒多出不到一块
        assert!((end - start - 2.0).abs() < 0.03);
        assert_eq!(beats, NonZeroU8::new(4));
        levels.push(level);
    }
    let quieter = levels[2] - levels[5];
    assert!((quieter - 6.02).abs() < 0.1, "{quieter}");
}

/// 每一帧的几率:一拍半秒,四拍一个首拍,从 0 到 `seconds` 秒。
fn steady(seconds: usize) -> Vec<model::Logits> {
    (0..=seconds * mel::FPS)
        .map(|frame| {
            [mel::FPS / 2, mel::FPS * 2].map(|every| {
                if frame % every == 0 { 5.0 } else { -5.0 }
            })
        })
        .collect()
}

/// 只听到开头三十秒时:听到的小节已经与整首的一样,没听到的如实说没有拍子,照样铺到结尾。
/// 拍子是合成的,每个小节该在哪算得出来。
#[test]
fn the_opening_alone_already_reads_right() {
    let power = [0.01; 900];
    let logits = steady(90);
    let read = |heard: usize| {
        let bars = passages(&logits[..heard], &power, 90.0);
        let last = bars.last().expect("铺满了").end;
        assert_eq!(last, 90.0);
        bars
    };
    let bar =
        |bar: usize| (bar as f64 * 2.0, NonZeroU8::new(4));
    let opening = read(30 * mel::FPS - 12);
    let bars: Vec<_> = opening
        .iter()
        .map(|passage| (passage.start, passage.beats))
        .collect();
    let mut expected: Vec<_> = (0..15).map(bar).collect();
    expected.push((30.0, None));
    assert_eq!(bars, expected);

    let whole: Vec<_> = read(logits.len())
        .iter()
        .map(|passage| (passage.start, passage.beats))
        .collect();
    assert_eq!(whole, (0..45).map(bar).collect::<Vec<_>>());
}

/// 响起来有多响看整首:安静的长前奏、一处爆音都不算数。
#[test]
fn the_loud_level_ignores_intros_and_bursts() {
    // 一秒十块,共 100 秒:前 40 秒 -40 分贝,后面 -10 分贝,中间爆一下
    let mut power = vec![1e-4; 400];
    power.extend([0.1; 600]);
    power[700] = 1.0;
    let heard = loud(&power, 100.0);
    assert!((heard + 10.0).abs() < 1e-3, "{heard}");
    assert_eq!(loud(&[], 1.0), SILENCE_DB);
}

/// 满幅方波是 0 分贝,十分之一是 -20;静音与歌外不是负无穷。
#[test]
fn loudness_is_in_decibels_with_a_floor() {
    let power = [1.0, 1.0, 0.01, 0.01, 0.0];
    assert_eq!(decibels(&power, 0.0, 2.0), 0.0);
    assert!(
        (decibels(&power, 2.0, 4.0) + 20.0).abs() < 1e-4
    );
    assert_eq!(decibels(&power, 4.0, 5.0), SILENCE_DB);
    assert_eq!(decibels(&power, 5.0, 9.0), SILENCE_DB);
}

/// 太长的不听:先看报的总长,报得不准就听到头为止。
#[test]
fn a_very_long_song_is_not_listened_to() {
    let rate = NonZero::new(RATE).expect("非零");
    let long = LONGEST + Duration::from_secs(1);
    assert!(Ear::new(rate, long).is_none());

    let mut ear = Some(ear());
    let mut blocks = 0_u32;
    while let Some(now) = ear {
        // 只数长度,不必真算那么长的谱
        ear = now.hear(0.0, &[]);
        blocks += 1;
    }
    let heard = f64::from(blocks) * BLOCK_FRAMES as f64
        / f64::from(RATE);
    assert!((heard - LONGEST.as_secs_f64()).abs() < 0.1);
}
