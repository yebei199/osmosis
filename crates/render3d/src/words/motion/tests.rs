use similar_asserts::assert_eq;

use super::*;
use crate::seam::Pointer;

const FRAME: f32 = 1.0 / 60.0;
const QUIET_ROW: [u8; 512] = [20; 512];
const LOUD_ROW: [u8; 512] = [200; 512];

fn frame(time: f32, audio: &[u8]) -> WordsFrame<'_> {
    WordsFrame {
        time,
        audio,
        width: 1000,
        height: 500,
        ..Default::default()
    }
}

/// 安静一阵,来一下鼓。交回那一刻的时钟。
fn struck(motion: &mut Motion) -> f32 {
    for i in 0..30 {
        motion.step(&frame(i as f32 * FRAME, &QUIET_ROW));
    }
    let now = 30.0 * FRAME;
    motion.step(&frame(now, &LOUD_ROW));
    now
}

/// 鼓从安静里冒出来才记一下,之后跟着时钟变老。
#[test]
fn a_kick_is_remembered_and_ages() {
    let mut motion = Motion::default();
    let now = struck(&mut motion);
    let [first, second, _] = motion.kicks();
    assert!(first.strength > 0.0);
    assert_eq!(first.age, 0.0);
    assert_eq!(second.strength, 0.0);

    motion.step(&frame(now + 0.5, &LOUD_ROW));
    let aged = motion.kicks()[0];
    assert!((aged.age - 0.5).abs() < 1e-3, "{aged:?}");
}

/// 暂停就定格:时钟不走,波纹、朝向都不变。
#[test]
fn a_stopped_clock_freezes_everything() {
    let mut motion = Motion::default();
    let now = struck(&mut motion);
    motion.step(&frame(now + 0.1, &LOUD_ROW));
    let seen = (motion.kicks(), motion.turn());
    for _ in 0..10 {
        motion.step(&frame(now + 0.1, &QUIET_ROW));
    }
    assert_eq!((motion.kicks(), motion.turn()), seen);
}

/// 动效停着:时间照走,飘散与晃动停在原处,没有波纹;响度也不跟着音乐。
#[test]
fn stillness_holds_the_clock_and_drops_the_kicks() {
    let mut motion = Motion::default();
    let now = struck(&mut motion);
    let turn = motion.turn();
    motion.step(&WordsFrame {
        still: true,
        ..frame(now + 5.0, &LOUD_ROW)
    });
    assert_eq!(motion.clock(), now);
    assert_eq!(motion.turn(), turn);
    assert!(
        motion.kicks().iter().all(|k| k.strength == 0.0)
    );
    assert_eq!(motion.energy(), Motion::default().energy());
}

/// 响的时候响度高,始终在 0..=1 里。
#[test]
fn energy_follows_loudness() {
    let mut motion = Motion::default();
    let rest = motion.energy();
    for i in 0..120 {
        motion.step(&frame(i as f32 * FRAME, &[255; 512]));
    }
    assert!(motion.energy() > rest);
    assert!(rest > 0.0 && motion.energy() <= 1.0);
}

/// 往右拖就往右转,松手弹回原位,弹回去之前都算没收住。
#[test]
fn dragging_turns_and_springs_back() {
    let still = |time, x, down| WordsFrame {
        still: true,
        pointer: Pointer {
            x,
            y: 0.5,
            down,
            active: true,
        },
        ..frame(time, &[])
    };
    let mut motion = Motion::default();
    motion.step(&still(0.0, 0.5, true));
    motion.step(&still(FRAME, 0.6, true));
    assert!(motion.turn().0 > 0.1);
    assert!(motion.swinging());

    for i in 2..400 {
        motion.step(&still(i as f32 * FRAME, 0.6, false));
    }
    assert!(!motion.swinging());
    assert_eq!(motion.turn(), (0.0, 0.0));
}

/// 离开一阵再回来:中间的时间不补,也没有假鼓。
#[test]
fn coming_back_does_not_catch_up() {
    let mut motion = Motion::default();
    let now = struck(&mut motion);
    motion.rest();
    let delta = motion.step(&frame(now + 60.0, &LOUD_ROW));
    assert_eq!(delta, 0.0);
    assert!(
        motion.kicks().iter().all(|k| k.strength == 0.0)
    );
}
