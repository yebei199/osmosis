use similar_asserts::assert_eq;

use super::*;

/// 一小节两秒、四拍,各小节比这首歌响起来时低多少分贝依次给。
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
    let score = Score::arrange(&song(&[0.0; 8]));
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
    let four = song(&[0.0; 8]);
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
    let mut levels = [0.0; 20];
    levels[4] = -30.0;
    let score = Score::arrange(&song(&levels));
    let loud = score.pulse(6.0);
    let quiet = score.pulse(8.0);
    assert!(quiet.power < 0.6 * loud.power);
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
    let mut levels = vec![-12.0; 4];
    levels.extend([0.0; 6]);
    levels.extend([-12.0; 4]);
    levels.extend([0.0; 6]);
    let score = Score::arrange(&song(&levels));
    assert_eq!(score.close(7.9), 0.0);
    assert_eq!(score.close(8.0), 1.0);
    assert_eq!(score.close(27.9), 0.0, "变轻不切");
    assert_eq!(score.close(28.0), 1.0);

    let (arriving, settled) =
        (score.pulse(8.0), score.pulse(10.0));
    assert!(arriving.power > settled.power * 1.2);
    assert!(arriving.fall > settled.fall);

    let mut nervous = vec![-12.0; 4];
    nervous.extend([0.0, -12.0, -12.0, 0.0, 0.0]);
    let score = Score::arrange(&song(&nervous));
    let (before, after) =
        (score.close(13.9), score.close(14.0));
    assert!(before < 1.0 && after <= before);
}

/// 切近之后先停两秒,再连续地退,第 15 秒退完,之后一直在原处。
#[test]
fn the_camera_drifts_back_after_the_cut() {
    let mut levels = vec![-12.0; 4];
    levels.extend([0.0; 16]);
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
    stretches.extend(song(&[0.0; 4]).into_iter().map(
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
    let score = Score::arrange(&song(&[0.0; 8]));
    let (now, later) =
        (score.sands(6.05), score.sands(6.15));
    for (slot, sand) in now.into_iter().enumerate() {
        let next = later[slot];
        assert_eq!(sand.nth, next.nth);
        assert!((next.age - sand.age - 0.1).abs() < 1e-4);
        assert_eq!(sand.nth % POURS, slot);
    }
}

/// 同一首歌只听出两拍一小节的一份:小节一样长,拍子少一半。
fn halved(bars: usize) -> Vec<Stretch> {
    let mut song = song(&vec![0.0; bars]);
    song.iter_mut().for_each(|bar| bar.beats = 2);
    song
}

/// 第 `from` 到第 `to` 秒之间的每一帧。
fn frames(from: f64, to: f64) -> impl Iterator<Item = f64> {
    (0..)
        .map(move |frame| from + f64::from(frame) / 60.0)
        .take_while(move |now| *now < to)
}

/// 听得更全的来了:这一小节照旧,从下一小节的第一拍起与整份照新的排的一样。
#[test]
fn a_refined_score_waits_for_the_next_bar() {
    let old = Score::arrange(&halved(8));
    let new = Score::arrange(&song(&[0.0; 8]));
    // 小节中间;还有刚好已经为下一小节鼓起来的那一瞬
    for (now, turn) in [(4.7, 6.0), (5.99, 8.0)] {
        let mut score = Score::arrange(&halved(8));
        score.refine(&song(&[0.0; 8]), now);
        for at in frames(now, turn - 0.06) {
            assert_eq!(score.pulse(at), old.pulse(at));
        }
        for at in frames(turn, 15.9) {
            assert_eq!(score.pulse(at), new.pulse(at));
        }
    }
}

/// 还没有节奏时来的:从下一拍起鼓,不从一拍的半路鼓起。
#[test]
fn the_first_rhythm_starts_on_the_next_beat() {
    for (now, first) in
        [(0.0, 0.5), (3.2, 3.5), (3.49, 4.0)]
    {
        let mut score = Score::arrange(&[]);
        score.refine(&song(&[0.0; 8]), now);
        for at in frames(now, first - 0.03) {
            assert_eq!(score.pulse(at), Pulse::default());
        }
        assert!(score.pulse(first).power > 0.0, "{now}");
    }
}

/// 换了几回,空中的沙还是那几批:号接着数,岁数连着长,位置不换。
#[test]
fn refining_never_disturbs_the_sand() {
    let mut score = Score::arrange(&[]);
    let mut last = score.sands(0.0);
    let mut newest = 0;
    let steps = [
        (3.2, halved(8)),
        (6.7, song(&[0.0; 8])),
        (9.9, halved(8)),
    ];
    let mut steps = steps.into_iter().peekable();
    for now in frames(1.0 / 60.0, 15.9) {
        if let Some((_, heard)) =
            steps.next_if(|(at, _)| *at <= now)
        {
            score.refine(&heard, now);
        }
        let sands = score.sands(now);
        for (slot, (was, is)) in
            last.iter().zip(&sands).enumerate()
        {
            if is.much == 0.0 {
                continue;
            }
            assert_eq!(is.nth % POURS, slot);
            if was.much > 0.0 && was.nth == is.nth {
                let aged = is.age - was.age;
                assert!((aged - 1.0 / 60.0).abs() < 1e-3);
                assert_eq!(was.much, is.much);
            } else {
                assert_eq!(is.nth, newest + 1, "{now}");
                assert!(is.age < 0.02, "半路冒出来的");
                newest = is.nth;
            }
        }
        last = sands;
    }
    assert!(steps.next().is_none());
}

/// 从头再放:一开始没听全的那几秒也照听全的来。
#[test]
fn a_rewound_song_plays_the_whole_score() {
    let whole = Score::arrange(&song(&[0.0; 8]));
    let mut score = Score::arrange(&[]);
    score.refine(&song(&[0.0; 8]), 5.1);
    score.follow(5.0);
    assert_eq!(score.pulse(1.0), Pulse::default());
    score.follow(0.0);
    for at in frames(0.0, 15.9) {
        assert_eq!(score.pulse(at), whole.pulse(at));
    }
}

/// 换歌的整份换上;补来的在显示时等下一个小节,没在显示时也整份换上;没给就不动。
#[test]
fn what_arrives_decides_how_it_takes_over() {
    let (old, new) = (halved(8), song(&[0.0; 8]));
    // 小节中间,新旧两份在这一拍上鼓得不一样
    let (now, at) = (4.7, 5.5);
    let after = |update, now| {
        let mut score = Score::arrange(&old);
        score.receive(update, now);
        score.pulse(at)
    };
    let kept = Score::arrange(&old).pulse(at);
    let taken = Score::arrange(&new).pulse(at);
    assert!(kept != taken, "这一刻分不出新旧");

    use RhythmUpdate::{Refine, Show, Unchanged};
    assert_eq!(after(Unchanged, Some(now)), kept);
    assert_eq!(after(Refine(&new), Some(now)), kept);
    assert_eq!(after(Refine(&new), None), taken);
    assert_eq!(after(Show(&new), Some(now)), taken);
}
