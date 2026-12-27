use super::Current;

const FRAME: f32 = 1.0 / 60.0;

fn run(
    current: &mut Current,
    seconds: f32,
    playing: bool,
    bass: f32,
) {
    for _ in 0..(seconds / FRAME).ceil() as u32 {
        current.step(FRAME, playing, bass);
    }
}

#[test]
fn pausing_comes_to_a_full_stop() {
    let mut current = Current::default();
    run(&mut current, 3.0, true, 0.2);
    run(&mut current, 0.5, true, 1.0);

    current.step(FRAME, false, 1.0);
    assert!(current.settling());
    run(&mut current, 10.0, false, 1.0);
    assert!(!current.settling());

    let rest = current.clone();
    run(&mut current, 2.0, false, 1.0);
    assert_eq!(current, rest);
}

#[test]
fn playing_is_never_settling() {
    let mut current = Current::default();
    current.turn_over();
    current.step(FRAME, true, 0.0);
    assert!(!current.settling());
}

#[test]
fn a_bad_delta_changes_nothing() {
    let mut current = Current::default();
    run(&mut current, 1.0, true, 0.5);
    current.turn_over();
    let before = current.clone();
    for delta in [f32::NAN, -1.0, 0.0, f32::NEG_INFINITY] {
        current.step(delta, true, 1.0);
        assert_eq!(current, before);
    }
}

#[test]
fn a_long_stall_counts_as_one_short_step() {
    let mut stalled = Current::default();
    stalled.turn_over();
    let mut steady = stalled.clone();
    stalled.step(30.0, true, 0.5);
    steady.step(0.1, true, 0.5);
    assert_eq!(stalled, steady);
}

#[test]
fn bass_drives_the_phase_faster_than_silence() {
    let mut quiet = Current::default();
    let mut loud = Current::default();
    run(&mut quiet, 1.0, true, 0.0);
    run(&mut loud, 1.0, true, 1.0);
    assert!(quiet.phase() > 0.0);
    assert!(loud.phase() > quiet.phase());
}

#[test]
fn a_turn_rises_from_zero_to_one() {
    let mut current = Current::default();
    current.turn_over();
    assert_eq!(current.turn(), 0.0);
    let mut last = 0.0;
    for _ in 0..90 {
        current.step(FRAME, true, 0.0);
        assert!(current.turn() >= last);
        last = current.turn();
    }
    assert_eq!(last, 1.0);
}

/// 停画期间换的封面:一回来就是新的颜色。
#[test]
fn a_settled_turn_is_already_over() {
    let mut current = Current::default();
    current.turn_over();
    current.settle();
    assert_eq!(current.turn(), 1.0);
    assert!(!current.settling());
}

#[test]
fn a_cover_change_while_paused_is_painted_out() {
    let mut current = Current::default();
    current.turn_over();
    current.step(FRAME, false, 0.0);
    assert!(current.settling());
    run(&mut current, 2.0, false, 0.0);
    assert!(!current.settling());
    assert_eq!(current.turn(), 1.0);
    assert_eq!(current.phase(), 0.0);
}
