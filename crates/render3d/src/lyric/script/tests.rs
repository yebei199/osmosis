use similar_asserts::assert_eq;

use super::*;

fn verse(start_ms: i64, end_ms: i64) -> Verse {
    Verse {
        start_ms,
        end_ms,
        text: format!("第 {start_ms} 句"),
        gloss: None,
    }
}

fn blank(start_ms: i64) -> Verse {
    Verse {
        start_ms,
        end_ms: start_ms,
        text: " ".into(),
        gloss: None,
    }
}

fn path(
    verses: &[Verse],
    position_ms: i64,
) -> (Option<usize>, Option<usize>) {
    let stage = stage(verses, position_ms);
    (stage.from, stage.to)
}

/// 没有歌词、前奏里:粒子都在封面上,而且早已停稳。
#[test]
fn particles_rest_on_the_cover_before_the_first_verse() {
    for verses in [vec![], vec![verse(10_000, 14_000)]] {
        let stage = stage(&verses, 0);
        assert_eq!((stage.from, stage.to), (None, None));
        assert!(stage.since.is_finite());
        assert!(stage.since > FLY + SPAN);
    }
}

#[test]
fn a_verse_takes_off_before_it_is_sung() {
    let verses = [verse(10_000, 14_000)];
    assert_eq!(path(&verses, 9_449), (None, None));
    assert_eq!(
        stage(&verses, 9_450),
        Stage {
            from: None,
            to: Some(0),
            since: 0.0
        }
    );
    assert_eq!(stage(&verses, 10_450).since, 1.0);
}

/// 2.5 秒之内开始的下一句直接接过去,中间一直留着上一句。
#[test]
fn a_close_verse_takes_over_directly() {
    let verses =
        [verse(10_000, 14_000), verse(16_500, 20_000)];
    assert_eq!(path(&verses, 15_900), (None, Some(0)));
    assert_eq!(path(&verses, 15_950), (Some(0), Some(1)));
}

/// 快歌里两句挨得比一趟飞行还近:照样赶在下一句起飞前到齐。
#[test]
fn a_hurried_verse_lands_before_the_next_takes_off() {
    let verses =
        [verse(10_000, 10_800), verse(10_800, 14_000)];
    let last_moment = stage(&verses, 10_249);
    assert_eq!(last_moment.to, Some(0));
    assert!(last_moment.since > FLIGHT * 0.99);
}

/// 再晚一点就是间奏:先飞回封面,下一句从封面起飞。
#[test]
fn particles_go_home_during_an_interlude() {
    let verses =
        [verse(10_000, 14_000), verse(16_501, 20_000)];
    assert_eq!(path(&verses, 13_999), (None, Some(0)));
    assert_eq!(
        stage(&verses, 14_500),
        Stage {
            from: Some(0),
            to: None,
            since: 0.5
        }
    );
    assert_eq!(path(&verses, 16_000), (None, Some(1)));
    assert_eq!(path(&verses, 30_000), (Some(1), None));
}

/// 结束时刻缺席(等于开始)或比开始还早:留到下一句。
#[test]
fn a_verse_without_an_end_stays_until_the_next() {
    let verses =
        [verse(10_000, 10_000), verse(60_000, 3_000)];
    assert_eq!(path(&verses, 59_000), (None, Some(0)));
    assert_eq!(path(&verses, 60_000), (Some(0), Some(1)));
    assert_eq!(path(&verses, 900_000), (Some(0), Some(1)));
}

/// 结束时刻早得不可信:也要等字拼齐了才散。
#[test]
fn a_verse_is_written_out_before_it_leaves() {
    let verses = [verse(10_000, 10_050)];
    let mut position = 9_450;
    while path(&verses, position).1.is_some() {
        position += 1;
    }
    let stayed = (position - 9_450) as f32 / 1_000.0;
    assert!(stayed >= FLY + SPAN - 0.002, "{stayed}");
    assert!(stayed < 3.0, "{stayed}");
}

/// 空行是平台标「唱完了」的办法,自己不拼字。
#[test]
fn a_blank_verse_only_ends_the_one_before() {
    let verses = [
        verse(10_000, 10_000),
        blank(14_000),
        verse(60_000, 64_000),
    ];
    assert_eq!(path(&verses, 13_999), (None, Some(0)));
    assert_eq!(path(&verses, 14_000), (Some(0), None));
    assert_eq!(path(&verses, 60_000), (None, Some(2)));
    assert_eq!(path(&[blank(0)], 5_000), (None, None));
}

/// 后开始的那句说了算,它唱完不退回前一句。
#[test]
fn an_overlapping_verse_takes_over_and_does_not_give_back()
{
    let verses =
        [verse(10_000, 30_000), verse(20_000, 24_000)];
    assert_eq!(path(&verses, 21_000), (Some(0), Some(1)));
    assert_eq!(path(&verses, 25_000), (Some(1), None));
}

/// 行表的次序不影响画面。
#[test]
fn order_in_the_table_does_not_matter() {
    let sorted = [
        verse(1_000, 4_000),
        verse(5_000, 8_000),
        verse(20_000, 24_000),
    ];
    let shuffled = [2, 0, 1].map(|i| sorted[i].clone());
    let starts = |verses: &[Verse], position| {
        let stage = stage(verses, position);
        [stage.from, stage.to].map(|at: Option<usize>| {
            at.map(|i| verses[i].start_ms)
        })
    };
    for position in (0..30_000).step_by(250) {
        assert_eq!(
            starts(&sorted, position),
            starts(&shuffled, position),
            "{position}"
        );
    }
}

#[test]
fn absurd_times_still_give_an_answer() {
    let verses = [
        verse(i64::MIN, i64::MAX),
        verse(i64::MAX, i64::MIN),
        verse(0, i64::MIN),
        blank(i64::MIN),
    ];
    for position in [i64::MIN, -1, 0, 5_000, i64::MAX] {
        assert!(stage(&verses, position).since >= 0.0);
    }
}

/// 一段里各句的 (下标, 起, 止)。
fn stays(section: &Section) -> Vec<(usize, f32, f32)> {
    section
        .stays
        .iter()
        .map(|stay| (stay.verse, stay.from, stay.to))
        .collect()
}

/// 间奏把歌分成几段;段内每句唱到下一句开口,末句唱到散场。
#[test]
fn an_interlude_splits_the_song_into_sections() {
    let verses = [
        verse(10_000, 14_000),
        verse(15_000, 19_000),
        verse(40_000, 44_000),
    ];
    let sections = sections(&verses);
    assert_eq!(sections.len(), 2);
    assert_eq!(
        stays(&sections[0]),
        [(0, 10.0, 15.0), (1, 15.0, 19.0)]
    );
    assert_eq!(stays(&sections[1]), [(2, 40.0, 44.0)]);
    assert!(sections.iter().all(|section| section.ends));
}

/// 台上哪一刻有字,那一刻就在某一段里;段与段之间台上是空的。
#[test]
fn sections_agree_with_who_is_on_stage() {
    let verses = [
        verse(10_000, 14_000),
        verse(16_400, 20_000),
        verse(22_600, 22_600),
        blank(30_000),
        verse(50_000, 52_000),
        verse(50_000, 53_000),
    ];
    let sections = sections(&verses);
    for ms in (9_000..70_000).step_by(100) {
        let t = ms as f32 / 1_000.0;
        let singing = sections.iter().any(|section| {
            let stays = &section.stays;
            let from = stays[0].from - LEAD;
            let to = stays[stays.len() - 1].to;
            (from + 0.05..to - 0.05).contains(&t)
        });
        if singing {
            assert!(path(&verses, ms).1.is_some(), "{ms}");
        }
    }
    let sung: Vec<usize> = sections
        .iter()
        .flat_map(|section| &section.stays)
        .map(|stay| stay.verse)
        .collect();
    assert_eq!(sung, [0, 1, 2, 5]);
}

/// 表里没说末句什么时候唱完:它不散场。没有字的歌一段也没有。
#[test]
fn a_last_verse_without_an_end_never_leaves() {
    let open = sections(&[verse(10_000, 10_000)]);
    assert!(!open[0].ends);
    assert!(open[0].stays[0].to > 10.0);
    assert!(sections(&[]).is_empty());
    assert!(sections(&[blank(1_000)]).is_empty());
}

/// 十句 1.2 秒一句的快歌。
fn fast_song() -> Vec<Verse> {
    (0..10)
        .map(|i| {
            let start = 10_000 + i * 1_200;
            verse(start, start + 1_200)
        })
        .collect()
}

/// 中间有 20 秒间奏的歌。
fn broken_song() -> Vec<Verse> {
    vec![
        verse(10_000, 14_000),
        verse(14_000, 18_000),
        verse(38_000, 42_000),
    ]
}

/// 第 `at` 句挂着时有多浓;没挂着是 0。
fn hanging(verses: &[Verse], at: usize, ms: i64) -> f32 {
    hung(verses, ms)
        .filter(|(next, _)| *next == at)
        .map_or(0.0, |(_, shown)| shown)
}

/// 开口前 5 秒才挂;台上空着时用 0.6 秒淡入,没有下一句什么也不挂。
#[test]
fn the_next_verse_hangs_shortly_before_it_is_sung() {
    let verses = [verse(20_000, 24_000)];
    assert_eq!(hung(&verses, 14_999), None);
    assert_eq!(hung(&verses, 15_000), Some((0, 0.0)));
    let half = hanging(&verses, 0, 15_300);
    assert!((half - 0.5).abs() < 1e-3, "{half}");
    assert_eq!(hanging(&verses, 0, 15_600), 1.0);
    assert_eq!(hung(&verses, 19_450), None);
    assert_eq!(hung(&[], 0), None);
    assert_eq!(hung(&[blank(3_000)], 0), None);
}

/// 台上换句时,下一句要等换场走过 0.25 秒才淡入,0.9 秒满。
#[test]
fn the_next_verse_waits_for_the_change_to_clear() {
    let verses =
        [verse(10_000, 14_000), verse(14_000, 18_000)];
    // 第一句 9450 起飞。
    assert_eq!(hanging(&verses, 1, 9_700), 0.0);
    let half = hanging(&verses, 1, 10_025);
    assert!((half - 0.5).abs() < 1e-3, "{half}");
    assert_eq!(hanging(&verses, 1, 10_350), 1.0);
}

/// 挂着的一定还没唱,浓度连续:只有换场上台的那一刻整个拿走。
#[test]
fn the_hung_verse_is_unsung_and_never_jumps() {
    for verses in [fast_song(), broken_song()] {
        for ms in 0..45_000 {
            if let Some((next, _)) = hung(&verses, ms) {
                assert!(verses[next].start_ms > ms);
            }
            for at in 0..verses.len() {
                if stage(&verses, ms + 1).to == Some(at) {
                    continue;
                }
                let step = hanging(&verses, at, ms + 1)
                    - hanging(&verses, at, ms);
                assert!(step.abs() < 0.01, "{at} {ms}");
            }
        }
    }
}

/// 每句唱完之前读得到的时间:至少是上一句加自己再少 0.6 秒,够 5 秒就行。
#[test]
fn every_verse_can_be_read_long_enough() {
    for verses in [fast_song(), broken_song()] {
        let mut before = 0;
        for (at, verse) in verses.iter().enumerate() {
            let readable = (0..verse.end_ms)
                .filter(|ms| {
                    stage(&verses, *ms).to == Some(at)
                        || hanging(&verses, at, *ms) >= 0.5
                })
                .count() as i64;
            let own = verse.end_ms - verse.start_ms;
            let wanted = (before + own - 600).min(5_000);
            assert!(
                readable >= wanted,
                "{at}: {readable} < {wanted}"
            );
            before = own;
        }
    }
}

fn assert_whirl(verses: &[Verse], ms: i64, expected: f32) {
    let got = whirl(verses, ms);
    assert!(
        (got - expected).abs() < 1e-3,
        "{ms}: {got},该是 {expected}"
    );
}

/// 间奏:空当开始 1 秒后用 3 秒旋开,下一句起飞前 4 秒开始用 3 秒收回。
#[test]
fn a_long_interlude_whirls_the_cover_open() {
    let verses = broken_song();
    // 18000 散场,37450 起飞。
    for (ms, expected) in [
        (18_000, 0.0),
        (19_000, 0.0),
        (20_500, 0.5),
        (22_000, 1.0),
        (33_450, 1.0),
        (34_950, 0.5),
        (36_450, 0.0),
    ] {
        assert_whirl(&verses, ms, expected);
    }
}

/// 开头从第 3 秒起旋;末句之后一直开着。
#[test]
fn the_intro_and_the_outro_whirl_too() {
    let verses = [verse(20_000, 24_000)];
    assert_whirl(&verses, 3_000, 0.0);
    assert_whirl(&verses, 4_500, 0.5);
    assert_whirl(&verses, 10_000, 1.0);
    assert_whirl(&verses, 25_000, 0.0);
    assert_whirl(&verses, 26_500, 0.5);
    assert_whirl(&verses, i64::MAX, 1.0);
}

/// 空当不到 8 秒不旋;没有能唱的句子不旋。
#[test]
fn a_short_gap_or_an_instrumental_never_whirls() {
    // 开头 7.9 秒;两句之间 14000 到 21899。
    let short =
        [verse(8_450, 14_000), verse(22_449, 26_000)];
    for ms in (0..26_000).step_by(50) {
        assert_eq!(whirl(&short, ms), 0.0, "{ms}");
    }
    for ms in [0, 20_000, 900_000] {
        assert_eq!(whirl(&[], ms), 0.0);
        assert_eq!(whirl(&[blank(1_000)], ms), 0.0);
    }
}

/// 任何一句起飞时都收回去了,全程在 0..=1、连续。
#[test]
fn the_whirl_is_closed_at_every_takeoff() {
    for verses in [fast_song(), broken_song()] {
        for verse in &verses {
            let takeoff = verse.start_ms - 550;
            assert_eq!(whirl(&verses, takeoff), 0.0);
        }
        let mut last = whirl(&verses, 0);
        for ms in 1..60_000 {
            let now = whirl(&verses, ms);
            assert!((0.0..=1.0).contains(&now));
            assert!((now - last).abs() < 0.002, "{ms}");
            last = now;
        }
    }
}

/// 次序只数有字的句子,按开唱先后,与表里怎么排无关。
#[test]
fn ordinals_count_sung_verses_in_singing_order() {
    let verses = [
        verse(30_000, 34_000),
        blank(20_000),
        verse(10_000, 14_000),
        verse(21_000, 24_000),
    ];
    assert_eq!(
        [0, 2, 3].map(|at| ordinal(&verses, at)),
        [2, 0, 1]
    );
}
