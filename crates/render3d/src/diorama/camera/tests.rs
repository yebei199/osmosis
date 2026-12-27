use similar_asserts::assert_eq;

use super::*;
use crate::lyric::script::sections;
use crate::seam::Verse;

fn verse(start_ms: i64, end_ms: i64) -> Verse {
    Verse {
        start_ms,
        end_ms,
        text: "歌词".to_owned(),
        gloss: None,
    }
}

/// 两段:10 到 22 秒三句,60 到 64 秒一句。
fn song() -> Vec<Section> {
    sections(&[
        verse(10_000, 14_000),
        verse(14_000, 18_000),
        verse(18_000, 22_000),
        verse(60_000, 64_000),
    ])
}

fn at(t: f32) -> Walk {
    walk(&song(), t, false, 1.0)
}

fn assert_near(got: f32, expected: f32) {
    assert!(
        (got - expected).abs() < 1e-3,
        "{got},该是 {expected}"
    );
}

/// 开唱前走进去,开口时已经铺满;唱完退回来,间奏看着整张封面。
#[test]
fn the_camera_is_inside_only_while_singing() {
    for outside in [0.0, 7.6, 24.5, 40.0, 57.0, 90.0] {
        assert_eq!(at(outside), Walk::default());
    }
    for inside in [10.3, 15.0, 21.9, 60.3] {
        assert_near(at(inside).inside, 1.0);
    }
}

/// 每唱一句往里走一步,句与句之间停一停;一段唱完走到底。
#[test]
fn every_verse_is_a_step_inwards() {
    let resting = [11.0, 15.0, 19.0].map(|t| at(t).push);
    assert!(resting[0] < resting[1]);
    assert!(resting[1] < resting[2]);
    assert_near(resting[2], 0.4);
    assert_near(at(12.0).push, at(13.0).push);
}

/// 走得连着,没有一帧跳过去。
#[test]
fn the_walk_never_jumps() {
    let sections = sections(&[
        verse(10_000, 14_000),
        verse(17_000, 20_000),
        verse(20_000, 23_000),
    ]);
    let mut last = walk(&sections, 0.0, false, 1.0);
    for frame in 1..2_400 {
        let t = frame as f32 / 60.0;
        let now = walk(&sections, t, false, 1.0);
        assert!((now.inside - last.inside).abs() < 0.03);
        assert!((now.push - last.push).abs() < 0.02);
        last = now;
    }
}

/// 动效停着:停在走进去的位置,不管唱到哪。
#[test]
fn stillness_parks_the_camera_inside() {
    let parked = walk(&song(), 0.0, true, 1.0);
    assert_eq!(parked.inside, 1.0);
    for t in [12.0, 40.0, 62.0] {
        assert_eq!(walk(&song(), t, true, 1.0), parked);
    }
    assert_eq!(walk(&[], 30.0, true, 0.0), parked);
}

/// 展开整栏歌词:镜头退回来。
#[test]
fn hiding_the_words_brings_the_camera_back() {
    for still in [false, true] {
        let hidden = walk(&song(), 15.0, still, 0.0);
        assert_eq!(hidden, Walk::default());
    }
}

/// 末句没有结束时刻:字一直在台上,镜头也一直在里面。
#[test]
fn an_open_ended_verse_keeps_the_camera_in() {
    let sections = sections(&[verse(10_000, 10_000)]);
    let walk = walk(&sections, 500.0, false, 1.0);
    assert_near(walk.inside, 1.0);
}

/// 没有歌词的歌(界面那边字是收着的)也走进去再退出来,首尾接得上。
#[test]
fn a_song_without_lyrics_still_strolls() {
    let at = |t| walk(&[], t, false, 0.0);
    assert_eq!(at(0.0), Walk::default());
    assert_near(at(26.0).inside, 1.0);
    assert_eq!(at(47.0), Walk::default());
    assert_near(at(26.0 + 48.0).inside, 1.0);
}

const HOME: (Vec2, f32) = (Vec2::new(0.3, 0.1), 0.6);

/// 间奏时就是界面摆的那张封面。
#[test]
fn outside_the_cover_is_where_the_ui_put_it() {
    let pose = Pose::new(
        Walk::default(),
        1.6,
        HOME,
        Vec2::splat(0.9),
    );
    assert_eq!((pose.centre, pose.half), HOME);
    assert_eq!(pose.focus, Vec2::ZERO);
}

/// 走进去之后窗口四角都落在封面里,前景偏在哪边都一样。
#[test]
fn inside_the_cover_fills_the_window() {
    for aspect in [0.45, 1.0, 2.2] {
        for focus in
            [Vec2::ZERO, Vec2::ONE, Vec2::new(-1.0, 0.4)]
        {
            let pose = Pose::new(
                Walk {
                    inside: 1.0,
                    push: 0.0,
                },
                aspect,
                HOME,
                focus,
            );
            for corner in [
                Vec2::new(aspect, 1.0),
                Vec2::new(-aspect, 1.0),
                Vec2::new(-aspect, -1.0),
            ] {
                let at = pose.through(corner, 0.0);
                assert!(
                    at.abs().max_element() <= 1.0 + 1e-4,
                    "{aspect} {focus}: {at}"
                );
            }
        }
    }
}

/// 往里走时近处比远处挪得多:同一个窗口角,看到近处更靠中间的地方。
#[test]
fn near_things_grow_faster_than_far_ones() {
    let pose = Pose::new(
        Walk {
            inside: 1.0,
            push: 0.4,
        },
        1.6,
        HOME,
        Vec2::ZERO,
    );
    let corner = Vec2::new(1.6, 1.0);
    let far = pose.through(corner, 0.0);
    let near = pose.through(corner, 1.0);
    assert!(near.length() < far.length());
    // 最近处正好按镜头走的那么多放大。
    assert_near(near.y, corner.y / pose.half * 0.6);
}
