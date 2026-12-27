use similar_asserts::assert_eq;

use super::*;

/// 走 `seconds` 秒,一帧 10 毫秒。
fn run(relief: &mut Relief<u8>, seconds: f32) {
    for _ in 0..(seconds * 100.0).round() as usize {
        relief.step(0.01);
    }
}

fn risen_with(map: u8) -> Relief<u8> {
    let mut relief = Relief::default();
    relief.arrive(map);
    run(&mut relief, 2.0);
    relief
}

/// 没图是平的,也不用为它要帧。
#[test]
fn no_map_stays_flat() {
    let mut relief = Relief::<u8>::default();
    run(&mut relief, 1.0);
    assert_eq!(relief.map(), None);
    assert_eq!(relief.risen(), 0.0);
    assert!(!relief.moving());
}

/// 图到了用 1.6 秒升起来,两头缓,走完停下。
#[test]
fn a_map_rises_over_its_time() {
    let mut relief = Relief::default();
    relief.arrive(1);
    assert!(relief.moving());
    relief.step(0.0);
    assert_eq!(relief.map(), Some(&1));
    assert_eq!(relief.risen(), 0.0);

    run(&mut relief, 0.8);
    assert!((relief.risen() - 0.5).abs() < 0.01);
    assert!(relief.moving());
    run(&mut relief, 0.9);
    assert_eq!(relief.risen(), 1.0);
    assert!(!relief.moving());
}

/// 换封面:旧图 0.3 秒收平就扔掉。
#[test]
fn a_new_cover_flattens_the_old_map() {
    let mut relief = risen_with(1);
    relief.clear();
    run(&mut relief, 0.15);
    assert!(relief.risen() < 1.0 && relief.risen() > 0.0);
    run(&mut relief, 0.2);
    assert_eq!(relief.map(), None);
    assert_eq!(relief.risen(), 0.0);
    assert!(!relief.moving());
}

/// 新图到得早:等旧的收平才换上,换上那一刻是平的。
#[test]
fn a_new_map_waits_until_the_old_one_is_flat() {
    let mut relief = risen_with(1);
    relief.clear();
    relief.arrive(2);
    for _ in 0..100 {
        let before = relief.risen();
        relief.step(0.01);
        if relief.map() == Some(&2) {
            assert!(before < 0.05, "{before}");
            assert!(relief.risen() < 0.05);
            return;
        }
        assert_eq!(relief.map(), Some(&1));
    }
    panic!("新图没换上");
}

/// 路上的图在换封面时作废,不会用到新封面上。
#[test]
fn a_waiting_map_is_dropped_with_its_cover() {
    let mut relief = risen_with(1);
    relief.arrive(2);
    relief.clear();
    run(&mut relief, 3.0);
    assert_eq!(relief.map(), None);
}

/// 没在显示、动效停着:直接落到终态。
#[test]
fn settling_jumps_to_the_end() {
    let mut relief = risen_with(1);
    relief.clear();
    relief.settle();
    assert_eq!((relief.map(), relief.risen()), (None, 0.0));

    relief.arrive(2);
    relief.settle();
    assert_eq!(
        (relief.map(), relief.risen()),
        (Some(&2), 1.0)
    );

    relief.clear();
    relief.arrive(3);
    relief.settle();
    assert_eq!(
        (relief.map(), relief.risen()),
        (Some(&3), 1.0)
    );
    assert!(!relief.moving());
}

#[test]
fn a_broken_step_does_not_move() {
    let mut relief = risen_with(1);
    relief.clear();
    relief.step(f32::NAN);
    relief.step(-1.0);
    assert_eq!(relief.risen(), 1.0);
}
