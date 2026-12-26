use super::*;

const FRAME: f32 = 1.0 / 60.0;

/// 放 `secs` 秒。
fn run(
    pulse: &mut Pulse,
    secs: f32,
    playing: bool,
    audio: &[u8],
    pointer: Option<[f32; 2]>,
) {
    for _ in 0..(secs / FRAME).ceil() as usize {
        pulse.step(FRAME, playing, audio, pointer);
    }
}

/// 第 `from..to` 个 bin 有能量、其余静音的载荷。
fn tone(from: usize, to: usize) -> Vec<u8> {
    let mut audio = vec![0; 512];
    audio[from..to].fill(200);
    audio
}

fn solid(v: f32) -> PressColors {
    PressColors {
        field: [v; 3],
        deep: [v; 3],
        glow: [v; 3],
        print: [v; 3],
        bright: [v; 3],
    }
}

fn drums(pulse: &Pulse) -> usize {
    pulse
        .shown()
        .beats
        .iter()
        .filter(|beat| beat.strength > 0.0)
        .count()
}

fn lit(audio: &[u8]) -> Vec<usize> {
    let mut pulse = Pulse::new();
    run(&mut pulse, 0.2, true, audio, None);
    let bands = pulse.shown().bands;
    (0..bands.len()).filter(|i| bands[*i] > 0.0).collect()
}

/// 不变量:不放歌、走完之后不再要求重画,状态一点不变
/// (一直重画手机会发热)。
#[test]
fn comes_to_a_full_rest() {
    let mut pulse = Pulse::new();
    let audio = tone(0, 512);
    pulse.reprint(solid(0.2), true);
    run(&mut pulse, 2.0, true, &audio, Some([3.0, 4.0]));
    pulse.reprint(solid(0.8), true);

    pulse.step(FRAME, false, &audio, None);
    assert!(pulse.settling());
    run(&mut pulse, 5.0, false, &audio, None);
    assert!(!pulse.settling());

    let rest = *pulse.shown();
    let colors = pulse.colors();
    pulse.step(FRAME, false, &audio, None);
    assert_eq!(*pulse.shown(), rest);
    assert_eq!(pulse.colors(), colors);
}

/// 不变量:指针停在原处不动也算停稳。
#[test]
fn a_resting_pointer_settles() {
    let mut pulse = Pulse::new();
    run(&mut pulse, 1.0, false, &[], Some([5.0, 5.0]));
    assert!(!pulse.settling());
}

/// 不变量:坏的 `delta` 不推进任何随时间走的状态。
#[test]
fn bad_delta_changes_nothing() {
    let mut pulse = Pulse::new();
    let audio = tone(0, 512);
    pulse.reprint(solid(0.2), true);
    run(&mut pulse, 0.3, true, &audio, None);
    let before = *pulse.shown();
    for delta in [0.0, -1.0, f32::NAN, f32::INFINITY] {
        pulse.step(delta, true, &[], None);
        assert_eq!(*pulse.shown(), before);
    }
}

/// 不变量:一步再长也不会让动画跳完。
#[test]
fn a_long_stall_does_not_skip_the_reprint() {
    let mut pulse = Pulse::new();
    pulse.reprint(solid(0.2), true);
    pulse.step(60.0, false, &[], None);
    assert!(pulse.shown().print < 1.0);
}

/// 不变量:时钟放歌时走,暂停后最终完全停住。
#[test]
fn pausing_stops_the_clock() {
    let mut pulse = Pulse::new();
    run(&mut pulse, 1.0, true, &[], None);
    let playing = pulse.shown().time;
    assert!(playing > 0.0);

    run(&mut pulse, 2.0, false, &[], None);
    let stopped = pulse.shown().time;
    assert!(stopped > playing, "停下是减速不是急停");
    assert_eq!(pulse.shown().motion, 0.0);
    run(&mut pulse, 2.0, false, &[], None);
    assert_eq!(pulse.shown().time, stopped);
}

/// 不变量:静音里没有鼓。
#[test]
fn silence_has_no_drums() {
    let mut pulse = Pulse::new();
    run(&mut pulse, 2.0, true, &[0; 512], None);
    run(&mut pulse, 1.0, true, &[], None);
    assert_eq!(drums(&pulse), 0);
}

/// 不变量:一下突起只记一个鼓,年龄随时间长。
#[test]
fn one_burst_is_one_drum() {
    let mut pulse = Pulse::new();
    run(&mut pulse, 1.0, true, &[0; 512], None);
    let burst = tone(0, 32);
    run(&mut pulse, 0.5, true, &burst, None);
    assert_eq!(drums(&pulse), 1);
    let age = pulse.shown().beats[0].age;
    assert!((0.4..0.6).contains(&age), "{age}");
}

/// 不变量:鼓再多只留最近四下,每下记在自己的槽里。
#[test]
fn keeps_the_last_four_drums() {
    let mut pulse = Pulse::new();
    let burst = tone(0, 32);
    for _ in 0..6 {
        run(&mut pulse, 0.3, true, &[0; 512], None);
        run(&mut pulse, 0.05, true, &burst, None);
    }
    assert_eq!(drums(&pulse), 4);
    assert!(
        pulse.shown().beats.iter().all(|b| b.age < 1.4)
    );
}

/// 不变量:第一次给封面从空白印出来,颜色直接到位。
#[test]
fn the_first_cover_is_printed_in() {
    let mut pulse = Pulse::new();
    assert!(pulse.reprint(solid(0.5), true));
    assert_eq!(pulse.shown().print, 0.0);
    assert_eq!(pulse.colors(), solid(0.5));
    assert!(pulse.settling());
    run(&mut pulse, 1.0, false, &[], None);
    assert_eq!(pulse.shown().print, 1.0);
}

/// 不变量:停着时只换颜色也走一遍重印;原样再报不走。
#[test]
fn new_colors_alone_reprint() {
    let mut pulse = Pulse::new();
    assert!(!pulse.reprint(solid(0.2), false));
    assert!(!pulse.reprint(solid(0.2), false));
    assert!(pulse.reprint(solid(0.8), false));
    assert_eq!(pulse.colors(), solid(0.2));
    run(&mut pulse, 1.0, false, &[], None);
    assert_eq!(pulse.colors(), solid(0.8));
}

/// 不变量:重印途中换色,颜色不跳变,进度不倒带。
#[test]
fn recoloring_midway_does_not_jump() {
    let mut pulse = Pulse::new();
    pulse.reprint(solid(0.0), false);
    pulse.reprint(solid(1.0), false);
    run(&mut pulse, 0.45, false, &[], None);
    let midway = pulse.colors();
    let print = pulse.shown().print;
    assert!(midway.field[0] > 0.0);
    assert!(midway.field[0] < 1.0);

    assert!(!pulse.reprint(solid(0.2), false));
    assert_eq!(pulse.colors(), midway);
    assert_eq!(pulse.shown().print, print);
    run(&mut pulse, 1.0, false, &[], None);
    assert_eq!(pulse.colors(), solid(0.2));
}

/// 不变量:指针淡入淡出,离开后停在最后的位置。
#[test]
fn the_pointer_fades_where_it_left() {
    let mut pulse = Pulse::new();
    let at = Some([30.0, 40.0]);
    pulse.step(FRAME, false, &[], at);
    let entering = pulse.shown().hover;
    assert!(entering > 0.0 && entering < 1.0);
    run(&mut pulse, 0.5, false, &[], at);
    assert_eq!(pulse.shown().hover, 1.0);

    pulse.step(FRAME, false, &[], None);
    assert!(pulse.settling());
    assert_eq!(pulse.shown().pointer, [30.0, 40.0]);
    run(&mut pulse, 0.5, false, &[], None);
    assert_eq!(pulse.shown().hover, 0.0);
    assert_eq!(pulse.shown().pointer, [30.0, 40.0]);
}

/// 不变量:段从低到高排,只有低 bin 有能量时只亮前面。
#[test]
fn low_bins_light_only_low_bands() {
    let low = lit(&tone(1, 4));
    assert!(low.contains(&0));
    assert!(low.iter().all(|i| *i < 3), "{low:?}");
}

/// 不变量:第 1 到 320 个 bin 个个有归属,越高的 bin
/// 落在越靠后的段,每段都分得到,越往后越宽。
#[test]
fn bands_partition_the_bins_in_order() {
    let owners: Vec<usize> = (1..=320)
        .map(|bin| {
            let bands = lit(&tone(bin, bin + 1));
            assert_eq!(bands.len(), 1, "bin {bin}");
            bands[0]
        })
        .collect();
    assert!(owners.is_sorted());
    let widths: Vec<usize> = (0..32)
        .map(|band| {
            owners.iter().filter(|o| **o == band).count()
        })
        .collect();
    assert!(widths.iter().all(|w| *w > 0), "{widths:?}");
    assert!(widths[31] > widths[0] * 4, "{widths:?}");
    assert!(lit(&tone(0, 1)).is_empty());
    assert!(lit(&tone(321, 512)).is_empty());
}

/// 不变量:载荷长度不对不 panic,不足一行当静音。
#[test]
fn odd_payload_lengths_are_safe() {
    for len in [0, 1, 320, 511, 513, 4096] {
        let mut pulse = Pulse::new();
        let audio = vec![255; len];
        run(&mut pulse, 0.2, true, &audio, None);
        let heard = pulse.shown().bands[0] > 0.0;
        assert_eq!(heard, len >= 512, "{len}");
    }
}

/// 贝斯一直垫着,底鼓只把低频抬高三成多:每一下仍该认出来,又不多认。
/// 电平照实录的一段:每 0.48 秒从 0.16 跳到 0.26,再慢慢落回去。
#[test]
fn a_kick_over_a_steady_bass_line_counts() {
    const BEAT: f32 = 0.48;
    let mut pulse = Pulse::new();
    let mut heard = 0;
    let mut before = [Beat::default(); 4];
    for frame in 0..(BEAT * 20.0 / FRAME) as usize {
        let into = (frame as f32 * FRAME) % BEAT;
        let bass = 0.15 + 0.11 * (-5.5 * into).exp();
        let mut audio = vec![0; 512];
        audio[..32].fill((bass * 255.0) as u8);
        pulse.step(FRAME, true, &audio, None);
        let now = pulse.shown().beats;
        heard += now
            .iter()
            .zip(before)
            .filter(|(now, before)| {
                now.strength > 0.0
                    && (before.strength == 0.0
                        || now.age < before.age)
            })
            .count();
        before = now;
    }
    // 头一下用来立平均
    assert!((18..=20).contains(&heard), "认出 {heard} 下");
}
