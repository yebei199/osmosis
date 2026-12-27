use similar_asserts::assert_eq;

use super::*;

/// 一小节两秒、四拍,各小节的响度依次给。
fn song(levels: &[f32]) -> Vec<Stretch> {
    levels
        .iter()
        .enumerate()
        .map(|(i, loudness)| Stretch {
            start: i as f64 * 2.0,
            end: (i + 1) as f64 * 2.0,
            loudness: *loudness,
            beats: 4,
        })
        .collect()
}

fn free(start: f64, end: f64) -> Stretch {
    Stretch {
        start,
        end,
        loudness: -30.0,
        beats: 0,
    }
}

/// 每一拍各鼓一次:拍子到的那一刻刚好在鼓起的半路上,到下一拍之前早就落平了。
#[test]
fn every_beat_swells_once_and_rests() {
    let score = Score::arrange(&song(&[-10.0; 8]));
    for beat in 1..32 {
        let on = f64::from(beat) * 0.5;
        let pulse = score.pulse(on);
        assert!(
            (0.05..0.06).contains(&pulse.beats),
            "第 {beat} 拍:{pulse:?}"
        );
        assert!(pulse.power > 0.0);
        let late = score.pulse(on + 0.4);
        assert!(
            late.beats > 0.18 + late.fall,
            "第 {beat} 拍还没落完:{late:?}"
        );
    }
}

/// 首拍最重,第三拍其次,二四拍轻;三拍子只有首拍重。
#[test]
fn the_downbeat_is_the_heaviest() {
    let power = |song: &[Stretch], at| {
        Score::arrange(song).pulse(at).power
    };
    let four = song(&[-10.0; 8]);
    let [one, two, three, last] =
        [2.0, 2.5, 3.0, 3.5].map(|at| power(&four, at));
    assert!(one > three && three > two && two > last);
    assert!((1.5..=2.5).contains(&(one / two)));

    let mut waltz = four;
    waltz.iter_mut().for_each(|bar| bar.beats = 3);
    let step = 2.0 / 3.0;
    let [one, two, three] =
        [0.01, 0.01 + step, 0.01 + 2.0 * step]
            .map(|into| power(&waltz, 2.0 + into));
    assert_eq!(two, three);
    assert!(one > two);
}

/// 轻的段落鼓得低,沙也少。
#[test]
fn quiet_bars_move_less() {
    let mut levels = [-10.0; 20];
    levels[4] = -40.0;
    let score = Score::arrange(&song(&levels));
    let loud = score.pulse(6.0);
    let quiet = score.pulse(8.0);
    assert!(quiet.power < 0.4 * loud.power);
    assert!(quiet.power > 0.0);

    let newest = |now| {
        score
            .sands(now)
            .into_iter()
            .max_by_key(|sand| sand.nth)
            .expect("有沙")
            .much
    };
    assert!(newest(8.0) < newest(6.0));
}

/// 响起来的那一小节算进了新段落:那一下更重、落得慢,镜头切到最近;再进一次重新切近。
/// 变轻不切,紧跟着的一次不算。
#[test]
fn entering_a_section_cuts_the_camera() {
    let mut levels = vec![-22.0; 4];
    levels.extend([-10.0; 6]);
    levels.extend([-22.0; 4]);
    levels.extend([-10.0; 6]);
    let score = Score::arrange(&song(&levels));
    assert_eq!(score.close(7.9), 0.0);
    assert_eq!(score.close(8.0), 1.0);
    assert_eq!(score.close(27.9), 0.0, "变轻不切");
    assert_eq!(score.close(28.0), 1.0);

    let (arriving, settled) =
        (score.pulse(8.0), score.pulse(10.0));
    assert!(arriving.power > settled.power * 1.2);
    assert!(arriving.fall > settled.fall);

    let mut nervous = vec![-22.0; 4];
    nervous.extend([-10.0, -22.0, -22.0, -10.0, -10.0]);
    let score = Score::arrange(&song(&nervous));
    let (before, after) =
        (score.close(13.9), score.close(14.0));
    assert!(before < 1.0 && after <= before);
}

/// 切近之后先停两秒,再连续地退,第 15 秒退完,之后一直在原处。
#[test]
fn the_camera_drifts_back_after_the_cut() {
    let mut levels = vec![-22.0; 4];
    levels.extend([-10.0; 16]);
    let score = Score::arrange(&song(&levels));
    let close = |since: f64| score.close(8.0 + since);
    assert_eq!(close(2.0), 1.0);
    assert!((0.3..0.7).contains(&close(8.5)));
    assert_eq!(close(15.0), 0.0);
    assert_eq!(close(30.0), 0.0);

    let shots: Vec<f32> = (0..=900)
        .map(|frame| close(f64::from(frame) / 60.0))
        .collect();
    for pair in shots.windows(2) {
        let back = pair[0] - pair[1];
        assert!((0.0..0.003).contains(&back), "{back}");
    }
}

/// 没有稳定拍子的一段不鼓,只细细地漏;后面的拍子照常。
#[test]
fn a_free_passage_only_trickles() {
    let mut stretches = vec![free(0.0, 10.0)];
    stretches.extend(song(&[-10.0; 4]).into_iter().map(
        |bar| Stretch {
            start: bar.start + 10.0,
            end: bar.end + 10.0,
            ..bar
        },
    ));
    let score = Score::arrange(&stretches);
    assert_eq!(score.pulse(5.0).power, 0.0);
    assert!(score.pulse(10.0).power > 0.0);
    let falling: Vec<Sand> = score
        .sands(5.0)
        .into_iter()
        .filter(|sand| sand.much > 0.0)
        .collect();
    assert_eq!(falling.len(), 7);
    assert!(falling.iter().all(|s| s.much == TRICKLE));
}

/// 没有节奏的歌同样细细地漏,不鼓、不切镜头。
#[test]
fn a_song_without_rhythm_still_sheds_sand() {
    let score = Score::arrange(&[]);
    assert_eq!(score.pulse(100.0), Pulse::default());
    assert_eq!(score.close(100.0), 0.0);
    let falling = score.sands(100.5);
    assert_eq!(
        falling.iter().filter(|s| s.much > 0.0).count(),
        7
    );
    assert_eq!(
        score.sands(0.0).map(|sand| sand.much > 0.0),
        [
            true, false, false, false, false, false, false,
            false
        ]
    );
}

/// 一批沙从放下到落完都在同一个位置上,岁数连续地长;跳着放也是同一个样子。
#[test]
fn a_batch_of_sand_keeps_its_slot() {
    let score = Score::arrange(&song(&[-10.0; 8]));
    let (now, later) =
        (score.sands(6.05), score.sands(6.15));
    for (slot, sand) in now.into_iter().enumerate() {
        let next = later[slot];
        assert_eq!(sand.nth, next.nth);
        assert!((next.age - sand.age - 0.1).abs() < 1e-4);
        assert_eq!(sand.nth % POURS, slot);
    }
}
