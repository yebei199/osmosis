use similar_asserts::assert_eq;

use super::*;

/// 一排静音里点上几帧:(第几帧, 是拍点, 是首拍)。
fn logits(marks: &[(usize, f32, f32)]) -> Vec<Logits> {
    let mut out = vec![[-5.0; 2]; 200];
    for &(frame, beat, down) in marks {
        out[frame] = [beat, down];
    }
    out
}

#[test]
fn only_likely_local_peaks_count() {
    let heard = pick(&logits(&[
        (0, 1.0, -5.0),
        // 同一个拍点旁边矮一点的那帧不算
        (50, 3.0, -5.0),
        (53, 2.0, -5.0),
        // 隔开四帧就是另一个
        (57, 1.0, -5.0),
        // 不到一半把握
        (100, -0.1, -5.0),
        (199, 1.0, -5.0),
    ]));
    assert_eq!(heard.beats, [0.0, 1.0, 1.14, 3.98]);
    assert!(heard.downs.is_empty());
}

#[test]
fn equal_neighbours_are_one_beat_between_them() {
    let heard =
        pick(&logits(&[(50, 2.0, -5.0), (51, 2.0, -5.0)]));
    assert_eq!(heard.beats, [1.01]);
}

/// 首拍一定落在某个拍点上;两个挪到一处就是一个。
#[test]
fn downbeats_move_onto_beats() {
    let heard = pick(&logits(&[
        (50, 2.0, -5.0),
        (52, -5.0, 1.0),
        (75, 2.0, -5.0),
        (100, 2.0, -5.0),
        (110, -5.0, 1.0),
        (95, -5.0, 1.0),
    ]));
    assert_eq!(heard.beats, [1.0, 1.5, 2.0]);
    assert_eq!(heard.downs, [1.0, 2.0]);
    assert_eq!(pick(&[]), Heard::default());
}
