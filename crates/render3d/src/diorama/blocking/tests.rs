use similar_asserts::assert_eq;

use super::super::blocked::Blocked;
use super::super::staging::span;
use super::*;
use crate::lyric::script::sections;
use crate::seam::WordStage;

const BLOCK: Block = Block {
    half: Vec2::new(0.6, 0.1),
    low: 0.1,
};

/// 十句连着唱,每句四秒。
fn song() -> Vec<Verse> {
    (0..10)
        .map(|i| Verse {
            start_ms: 10_000 + i * 4_000,
            end_ms: 14_000 + i * 4_000,
            text: "六个字的歌词".to_owned(),
            gloss: None,
        })
        .collect()
}

fn facts() -> Facts {
    Facts {
        line: 0.5,
        solid: true,
        focus: Vec2::ZERO,
        bright: 0.5,
        blocked: Blocked::of(&[0.1; 64], 8, 0.5),
    }
}

fn room() -> Room {
    Room {
        turn: 1,
        aspect: 1.6,
        tall: 1000.0,
        span: span(&WordStage::default()),
        spec: TypeSpec {
            width_px: 1400.0,
            size_px: 100.0,
            gloss_px: 30.0,
        },
    }
}

fn arranged() -> Blocking {
    let mut blocking = Blocking::default();
    blocking.rehearse(sections(&song()));
    blocking.arrange(room(), &facts(), &song());
    blocking
}

/// 整首歌相邻两句都不挨着。问哪句、先问后问都是同一个地方:跳转过去与唱过去一样。
#[test]
fn neighbours_stand_apart_whatever_the_order() {
    let blocking = arranged();
    let facts = facts();
    let height = |verse| {
        let (_, spot) = blocking
            .find(verse, BLOCK, &facts)
            .expect("排过的句子");
        spot.at.y
    };
    let forwards: Vec<f32> = (0..10).map(height).collect();
    let mut backwards: Vec<f32> =
        (0..10).rev().map(height).collect();
    backwards.reverse();
    assert_eq!(forwards, backwards);
    for pair in forwards.windows(2) {
        assert!((pair[0] - pair[1]).abs() > 0.2);
    }
}

/// 窗口、封面变了就重排;换了歌词,重排之前没有地方可站。
#[test]
fn a_new_room_or_song_is_rearranged() {
    let mut blocking = arranged();
    let before = blocking.heights.clone();
    let low = Room {
        span: [0.0, -0.9],
        ..room()
    };
    blocking.arrange(low, &facts(), &song());
    assert_ne!(blocking.heights, before);

    blocking.rehearse(sections(&song()[..2]));
    assert_eq!(blocking.find(0, BLOCK, &facts()), None);
    blocking.arrange(low, &facts(), &song());
    assert_eq!(blocking.heights.len(), 2);
    assert_eq!(blocking.find(7, BLOCK, &facts()), None);
}
