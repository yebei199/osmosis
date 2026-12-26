use similar_asserts::assert_eq;

use super::*;

fn verse(start_ms: i64, end_ms: i64) -> Verse {
    Verse {
        start_ms,
        end_ms,
        text: "歌词".to_owned(),
        gloss: None,
    }
}

/// 三句连着唱,每句四秒,从第十秒开始。
fn song() -> [Verse; 3] {
    [
        verse(10_000, 14_000),
        verse(14_000, 18_000),
        verse(18_000, 22_000),
    ]
}

fn at(position_ms: i64, still: bool) -> Cue {
    let frame = WordsFrame {
        position_ms,
        still,
        ..Default::default()
    };
    Cue::read(&song(), &frame)
}

/// 换句之前,下一句已经备好:起飞那一帧台上不缺谁。
#[test]
fn the_next_verse_is_ready_before_it_flies() {
    let mut held: Vec<usize> = Vec::new();
    let mut flew = Vec::new();
    for position in (5_000..20_000).step_by(16) {
        let cue = at(position, false);
        let starting =
            cue.stage[1].filter(|_| cue.since < 0.016);
        if let Some(verse) = starting {
            assert!(held.contains(&verse), "{position}");
            flew.push(verse);
        }
        held.extend(cue.missing(&held));
    }
    assert_eq!(flew, [0, 1, 2]);
}

/// 任何时刻要留的至多三句。
#[test]
fn at_most_three_verses_are_wanted() {
    for position in (0..30_000).step_by(16) {
        let cue = at(position, false);
        let wanted = (0..song().len())
            .filter(|verse| {
                cue.plays(*verse)
                    || cue.ahead == Some(*verse)
            })
            .count();
        assert!(wanted <= 3);
    }
}

/// 跳到半句中间:先备台上的,一帧之后再备下一句。
#[test]
fn the_stage_comes_before_the_next_verse() {
    let cue = at(16_700, false);
    assert_eq!(cue.stage, [None, Some(1)]);
    assert_eq!(cue.missing(&[]), [1]);
    assert_eq!(cue.missing(&[1]), [2]);
    assert_eq!(cue.missing(&[1, 2]), [0; 0]);
}

/// 动效停着:换句照常,但当前句直接就位,不从上一句飞来。
#[test]
fn stillness_lands_the_verse_at_once() {
    let flying = at(13_600, false);
    assert_eq!(flying.stage, [Some(0), Some(1)]);
    let still = at(13_600, true);
    assert_eq!(still.stage, [None, Some(1)]);
    assert!(still.since > FLIGHT);
}
