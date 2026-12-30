use similar_asserts::assert_eq;
use tract_onnx::prelude::{
    DatumExt as _, SpecialOps as _, TypedModel,
};
use tract_onnx::tract_core::ops::array::Slice;

use super::*;

/// 每段掐掉两头之后要盖住每一帧,一段也不能读到歌外超过那几帧。
#[test]
fn the_pieces_cover_the_whole_song() {
    assert_eq!(starts(100), [-6]);
    assert_eq!(starts(STEP), [-6]);
    assert_eq!(starts(STEP + 1), [-6, -5]);
    assert_eq!(starts(3_000), [-6, 1_482, 1_506]);
    assert!(starts(0).is_empty());
    for frames in [1, 1_488, 1_489, 2_976, 2_977, 45_000] {
        let mut covered = 0;
        for start in starts(frames) {
            let from = start + BORDER as isize;
            assert!(from >= 0 && from as usize <= covered);
            covered = from as usize + STEP;
        }
        assert!(covered >= frames);
        assert!(covered == frames || frames < STEP);
    }
}

/// 歌外是静音,歌里的帧各在原位。
#[test]
fn a_piece_is_silent_outside_the_song() {
    let mel: Vec<Frame> = (1..=1_600)
        .map(|frame| [frame as f32; BANDS])
        .collect();
    let first = |piece: Vec<f32>| -> Vec<f32> {
        assert_eq!(piece.len(), CHUNK * BANDS);
        piece.iter().step_by(BANDS).copied().collect()
    };
    let head = first(cut(&mel, -6));
    assert_eq!(
        head[..7],
        [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0]
    );
    assert_eq!(head[1_499], 1_494.0);
    let tail = first(cut(&mel, 106));
    assert_eq!(tail[0], 107.0);
    assert_eq!(tail[1_493], 1_600.0);
    assert_eq!(tail[1_494..], [0.0; 6]);
    assert_eq!(
        first(cut(&mel[..10], -6))[16..],
        [0.0; 1_484]
    );
}

/// 权重是坏的只是没有节奏,不能带倒线程。
#[test]
fn broken_weights_mean_no_answer() {
    let mel = vec![[0.0; BANDS]; 100];
    assert_eq!(
        infer(b"<html>", &mel, &|| true, &mut |_| ()),
        None
    );
}

/// 顶替真模型的一个:每帧的答复就是它自己头两个频带的数。
fn echo() -> Arc<TypedRunnableModel> {
    let mut model = TypedModel::default();
    let mel = model
        .add_source("mel", f32::fact([CHUNK, BANDS]))
        .expect("加输入");
    let first_two = model
        .wire_node("first two", Slice::new(1, 0, 2), &[mel])
        .expect("加一步");
    model
        .select_output_outlets(&first_two)
        .expect("定输出");
    model.into_runnable().expect("跑得起来")
}

/// 一段段听完接起来,第几帧的答复还是第几帧的,不多不少;长短都一样。
#[test]
fn the_answers_line_up_with_the_frames() {
    let model = echo();
    for frames in [1_usize, 100, STEP, STEP + 1, 4_000] {
        let mel: Vec<Frame> = (0..frames)
            .map(|frame| {
                let mut bands = [0.0; BANDS];
                bands[0] = frame as f32;
                bands[1] = -(frame as f32);
                bands
            })
            .collect();
        let heard =
            hear(&model, &mel, &|| true, &mut |_| ())
                .expect("听完");
        assert_eq!(heard.len(), frames);
        for (frame, logits) in heard.iter().enumerate() {
            let at = frame as f32;
            assert_eq!(*logits, [at, -at], "{frames}");
        }
    }
}

/// 每多听一段就交一版,都从歌开头起;末一段不另交,从返回值里拿。
#[test]
fn every_piece_is_handed_over_as_it_is_heard() {
    let mel: Vec<Frame> = (0..4_000)
        .map(|frame| [frame as f32; BANDS])
        .collect();
    let mut stages = Vec::new();
    hear(&echo(), &mel, &|| true, &mut |heard| {
        let last = heard.last().expect("听到了")[0];
        stages.push((heard.len(), heard[0][0], last));
    })
    .expect("听完");
    assert_eq!(
        stages,
        [(1_488, 0.0, 1_487.0), (2_976, 0.0, 2_975.0)]
    );

    hear(&echo(), &mel[..1_488], &|| true, &mut |_| {
        panic!("只有一段还先交了一版")
    })
    .expect("听完");
}

/// 听到一半不要了,当场放下。
#[test]
fn an_unwanted_song_is_dropped_at_once() {
    let mel = vec![[0.0; BANDS]; 4_000];
    assert!(
        hear(&echo(), &mel, &|| false, &mut |_| ())
            .is_err()
    );
}
