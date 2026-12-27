use std::time::{Duration, Instant};

use similar_asserts::assert_eq;

use super::*;

fn print(width: u32) -> Print {
    Print {
        size: (width, 1),
        rgba: Vec::new(),
    }
}

fn depth() -> Depth {
    Depth {
        size: (1, 1),
        near: Vec::new(),
    }
}

/// 算起来要一会儿的一张:交回是哪一张。0 号算不成。
fn slow(print: &Print, _: &Depth) -> u32 {
    std::thread::sleep(Duration::from_millis(30));
    assert_ne!(print.size.0, 0, "这一张算不成");
    print.size.0
}

/// 一直问到没有要交的为止,交回收到过的。
fn drain(carver: &mut Carver<u32>) -> Vec<u32> {
    let until = Instant::now() + Duration::from_secs(20);
    let mut got = Vec::new();
    while carver.busy() {
        assert!(Instant::now() < until, "一直没算完");
        got.extend(carver.take());
        std::thread::sleep(Duration::from_millis(1));
    }
    got
}

#[test]
fn a_finished_cover_is_handed_over_once() {
    let mut carver = Carver::with(slow);
    assert!(!carver.busy());
    carver.ask(print(7), depth());
    assert!(carver.busy());
    assert_eq!(carver.take(), None, "还没算完");
    assert_eq!(drain(&mut carver), [7]);
    assert_eq!(carver.take(), None);
}

/// 连着换几张:只交最后一张。换掉之后没有新的,就什么都不交、也不用等。
#[test]
fn only_the_latest_cover_counts() {
    let mut carver = Carver::with(slow);
    for width in 1..=5 {
        carver.ask(print(width), depth());
    }
    assert_eq!(drain(&mut carver), [5]);

    carver.ask(print(6), depth());
    carver.forget();
    assert!(!carver.busy());
    std::thread::sleep(Duration::from_millis(60));
    assert_eq!(carver.take(), None);
}

/// 有一张算不成:不交它,下一张照算。
#[test]
fn a_failed_cover_does_not_block_the_next() {
    let mut carver = Carver::with(slow);
    carver.ask(print(0), depth());
    assert_eq!(drain(&mut carver), []);
    carver.ask(print(3), depth());
    assert_eq!(drain(&mut carver), [3]);
}
