//! 服务端排好的次序怎么换上(`docs/adr/0051`)。

use similar_asserts::assert_eq;

use super::super::*;
use super::{batch, id_of, track};

/// 开着随机、播放次序摆成原序的一批:期望值因此能手写。
fn dealt(n: usize) -> Queue {
    let mut queue = Queue::new(batch(n), 0);
    assert!(queue.restore_order((0..n).collect(), true));
    queue
}

/// 只换当前这首之后的:答案是问过去那一段的下标。
#[test]
fn the_answer_reorders_what_is_still_ahead() {
    let mut queue = dealt(4);
    let asked = queue.unplayed();
    assert_eq!(asked.indices, vec![1, 2, 3]);

    assert!(queue.arrange(&asked, &[2, 0, 1]));

    assert_eq!(queue.order(), &[0, 3, 1, 2]);
    assert_eq!(id_of(&queue), Some("0".to_owned()));
}

/// 重排的一种办法与它的名字。
type Redeal = (&'static str, fn(&mut Queue));

/// 问出去之后重排过(洗、关、换批、移除、照别处摆、回卷),迟到的答案丢掉。
#[test]
fn an_answer_for_an_older_deal_is_dropped() {
    let redeals: [Redeal; 6] = [
        ("重洗", |queue| queue.shuffle(5)),
        ("关随机", |queue| queue.unshuffle()),
        ("换批", |queue| queue.replace(batch(4), 0, 5)),
        ("移除条目", |queue| {
            queue.retain(|track| track.id != "3");
        }),
        ("照别处摆", |queue| {
            queue.restore_order(vec![0, 1, 2, 3], true);
        }),
        ("回卷", |queue| {
            queue.set_loop_mode(LoopMode::All);
            for _ in 0..4 {
                queue.next(5);
            }
        }),
    ];
    for (what, redeal) in redeals {
        let mut queue = dealt(4);
        let asked = queue.unplayed();
        redeal(&mut queue);
        let before = queue.order().to_vec();

        assert!(
            !queue.arrange(&asked, &[2, 1, 0]),
            "{what}"
        );
        assert_eq!(queue.order(), before, "{what}");
    }
}

/// 回来的不是那一段的排列(缺、重、越界、多)就不动。
#[test]
fn an_answer_that_is_not_a_permutation_is_dropped() {
    let broken: [&[u32]; 5] = [
        &[],
        &[0, 1],
        &[0, 0, 1],
        &[0, 1, 3],
        &[0, 1, 2, 3],
    ];
    for answer in broken {
        let mut queue = dealt(4);
        let asked = queue.unplayed();

        assert!(
            !queue.arrange(&asked, answer),
            "{answer:?}"
        );
        assert_eq!(queue.order(), &[0, 1, 2, 3]);
    }
}

/// 问的时候切到了下一首:那一首正在放,不动它,其余照答案。
#[test]
fn a_track_change_while_asking_keeps_the_current_one() {
    let mut queue = dealt(5);
    let asked = queue.unplayed();
    queue.next(0);

    assert!(queue.arrange(&asked, &[3, 2, 1, 0]));

    assert_eq!(queue.order(), &[0, 1, 4, 3, 2]);
    assert_eq!(id_of(&queue), Some("1".to_owned()));
}

/// 往后跳过的位置算过去了,不拉回来。
#[test]
fn a_jump_forward_while_asking_pulls_nothing_back() {
    let mut queue = dealt(6);
    let asked = queue.unplayed();
    queue.jump_to(3);

    assert!(queue.arrange(&asked, &[4, 3, 2, 1, 0]));

    assert_eq!(queue.order(), &[0, 1, 2, 3, 5, 4]);
    assert_eq!(id_of(&queue), Some("3".to_owned()));
}

/// 往前跳回去:当前这首不动,没问过的留在原位,问过的换进次序,每首仍恰好一次。
#[test]
fn a_jump_back_while_asking_keeps_every_track_once() {
    let mut queue = dealt(5);
    queue.next(0);
    queue.next(0);
    let asked = queue.unplayed();
    assert_eq!(asked.indices, vec![3, 4]);
    queue.jump_to(0);

    assert!(queue.arrange(&asked, &[1, 0]));

    assert_eq!(queue.order(), &[0, 1, 2, 4, 3]);
    assert_eq!(id_of(&queue), Some("0".to_owned()));
}

/// 问的时候电台续上了新歌:它们留在队尾。
#[test]
fn tracks_appended_while_asking_stay_at_the_end() {
    let mut queue = dealt(3);
    let asked = queue.unplayed();
    queue.append(vec![track(7)]);

    assert!(queue.arrange(&asked, &[1, 0]));

    assert_eq!(queue.order(), &[0, 2, 1, 3]);
}

/// 同一首歌出现两次,认的是条目:两条都还在,各一次。
#[test]
fn duplicate_tracks_are_told_apart_by_index() {
    let mut queue = Queue::new(
        vec![track(1), track(2), track(1), track(3)],
        0,
    );
    assert!(queue.restore_order(vec![0, 1, 2, 3], true));
    let asked = queue.unplayed();

    assert!(queue.arrange(&asked, &[1, 2, 0]));

    assert_eq!(queue.order(), &[0, 2, 3, 1]);
}

/// 单首与空队列:没有可问的,空答案也不出错。
#[test]
fn a_single_track_or_empty_queue_has_nothing_ahead() {
    for n in [0, 1] {
        let mut queue = Queue::new(batch(n), 0);
        queue.shuffle(3);
        let asked = queue.unplayed();
        assert_eq!(asked.indices, Vec::<usize>::new());

        assert!(queue.arrange(&asked, &[]));

        assert_eq!(queue.order().len(), n);
    }
}

/// 移除条目之后再问,问到的是剩下的。
#[test]
fn asking_after_removal_covers_what_is_left() {
    let mut queue = dealt(4);
    queue.retain(|track| track.id != "2");
    let asked = queue.unplayed();
    assert_eq!(asked.indices, vec![1, 2]);

    assert!(queue.arrange(&asked, &[1, 0]));

    assert_eq!(queue.order(), &[0, 2, 1]);
}

/// 走完一轮停在最后一首上,回卷一次,交出新一轮的第一首。
fn first_of_next_round(
    mut queue: Queue,
    seed: u64,
) -> Option<String> {
    queue.set_loop_mode(LoopMode::All);
    queue.next(seed);
    id_of(&queue)
}

/// 新一轮的第一首不是上一轮最后放的那首。
#[test]
fn a_new_round_does_not_open_with_the_last_track() {
    for seed in 0..64 {
        let mut queue = dealt(3);
        queue.jump_to(2);

        let first = first_of_next_round(queue, seed);

        assert_ne!(first.as_deref(), Some("2"), "{seed}");
    }
}

/// 队尾几首被跳过时,「最后放的」是实际放过的那首,不是被跳过的。
#[test]
fn a_new_round_avoids_the_last_played_not_the_skipped_tail()
{
    for seed in 0..64 {
        let mut queue = dealt(3);
        queue.set_loop_mode(LoopMode::All);
        queue.jump_to(1);

        queue.next_skipping(seed, |track| track.id == "2");

        assert_ne!(
            id_of(&queue).as_deref(),
            Some("1"),
            "{seed}"
        );
    }
}

/// 批里只有同一首歌时没得换,照放。
#[test]
fn a_new_round_of_one_song_still_plays_it() {
    for tracks in [vec![track(1)], vec![track(1), track(1)]]
    {
        let mut queue = Queue::new(tracks, 0);
        queue.shuffle(1);
        queue.set_loop_mode(LoopMode::All);
        queue.next(1);
        queue.next(1);

        assert_eq!(id_of(&queue), Some("1".to_owned()));
    }
}
