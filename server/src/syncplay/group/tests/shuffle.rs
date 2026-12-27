//! 组的随机次序(ADR 0051):中途开、按权重、列表循环开新一轮。

use super::*;

/// 三条路走到「下一首」:出声设备报放完、按下一首、兜底推进。
const WAYS: [fn(&mut Group, &Playlist, i64); 3] = [
    |group, list, at| {
        let (entry, version) =
            (now(group).entry_id, group.version);
        group
            .advance("pc", list, entry, version, at)
            .expect("出声设备报放完该成");
    },
    |group, list, at| {
        group.step("pc", list, 1, at).expect("下一首该成");
    },
    |group, list, at| {
        assert!(group.roll(list, at + ADVANCE_GRACE_US));
    },
];

/// 这一首放完的那一刻。
const END: i64 = START_WAIT_US + TRACK as i64;

/// 随机的列表循环,次序 1、2、3,正在放这一轮的最后一首,晚 `offset` 微秒开走。
fn at_round_end(offset: i64) -> Group {
    let mut group = group_with_loop(LoopModeDto::All);
    let now = group.now.as_mut().expect("该有在放的");
    now.shuffled = true;
    now.order = vec![1, 2, 3];
    now.entry_id = 3;
    now.anchor_wall_us += offset;
    group
}

fn sorted(order: &[i64]) -> Vec<i64> {
    let mut all = order.to_vec();
    all.sort_unstable();
    all
}

/// 从关到开:次序是队列原序,只洗当前这首之后的;关上回到原序。
#[test]
fn turning_shuffle_on_keeps_what_already_played() {
    for seed in 0..20 {
        let mut group = group();
        group
            .jump("pc", (7, 1), &entries(5), 3, 0, 1)
            .unwrap();

        group
            .shuffle("pc", &entries(5), true, seed)
            .unwrap();

        let order = now(&group).order.clone();
        assert_eq!(order[..3], [1, 2, 3]);
        assert_eq!(sorted(&order), vec![1, 2, 3, 4, 5]);

        group.shuffle("pc", &entries(5), false, 0).unwrap();
        assert!(now(&group).order.is_empty());
    }
}

/// 已经开着时再开一次:照此刻的次序留下放过的,只重洗后面的。
#[test]
fn reshuffling_keeps_the_played_part_of_the_current_order()
{
    let mut group = group();
    let held = group.now.as_mut().expect("该有在放的");
    held.shuffled = true;
    held.order = vec![4, 2, 1, 3, 5];
    held.entry_id = 2;

    group.shuffle("pc", &entries(5), true, 9).unwrap();

    let order = &now(&group).order;
    assert_eq!(order[..2], [4, 2]);
    assert_eq!(sorted(order), vec![1, 2, 3, 4, 5]);
}

/// 洗牌看权重:重得多的那一条紧跟在当前这首后面。
#[test]
fn the_group_order_leans_on_the_weights() {
    let mut list = entries(5);
    list.entries[3].weight = 1e12;
    for seed in 0..20 {
        let mut group = group();

        group.shuffle("pc", &list, true, seed).unwrap();

        assert_eq!(now(&group).order[..2], [1, 4]);
    }
}

/// 放完、下一首、兜底三条路走到这一轮末尾都重洗开新一轮,第一首不是刚放完的那首。
#[test]
fn a_finished_round_is_reshuffled_on_every_way_forward() {
    for way in WAYS {
        let mut orders = std::collections::HashSet::new();
        for offset in 0..40 {
            let mut group = at_round_end(offset);

            way(&mut group, &list(), END + offset);

            let now = now(&group);
            assert_ne!(now.entry_id, 3);
            assert_eq!(now.entry_id, now.order[0]);
            assert_eq!(sorted(&now.order), vec![1, 2, 3]);
            assert!(now.playing);
            orders.insert(now.order.clone());
        }
        assert!(orders.len() > 1, "新一轮不沿用固定的次序");
    }
}

/// 跳过的不能当新一轮的第一首;别的都放不了时重放刚放完的那首。
#[test]
fn a_new_round_never_opens_on_a_skipped_entry() {
    for way in WAYS {
        for offset in 0..20 {
            let mut group = at_round_end(offset);
            way(&mut group, &blocking(1), END + offset);
            assert_eq!(now(&group).entry_id, 2);

            let mut only = blocking(1);
            only.entries[1].skipped = true;
            let mut group = at_round_end(offset);
            way(&mut group, &only, END + offset);
            assert_eq!(now(&group).entry_id, 3);
            assert!(now(&group).playing);
        }
    }
}

/// 同一个到期的组,不同时刻读两次(GET 不落库)推出同一版次序。
#[test]
fn rolling_the_same_group_later_draws_the_same_round() {
    let mut first = at_round_end(0);
    let mut later = first.clone();

    first.roll(&list(), END + ADVANCE_GRACE_US);
    later.roll(&list(), END + ADVANCE_GRACE_US + SEC);

    assert_eq!(now(&first).order, now(&later).order);
}

/// 这一轮最后一首放着时没有「接下来」,但末尾标记照给;单曲循环与不随机的列表循环
/// 仍有预告。
#[test]
fn the_last_of_a_shuffled_round_announces_no_next() {
    let wire = |group: &Group| {
        super::super::dto(group, &queued(), &list())
            .and_then(|state| state.now)
            .expect("该在放")
    };
    let mut group = at_round_end(0);

    assert!(wire(&group).next.is_none());
    assert!(wire(&group).at_end);

    group.set_loop("pc", LoopModeDto::One).unwrap();
    assert_eq!(
        wire(&group).next.map(|next| next.entry_id),
        Some(3)
    );

    group.set_loop("pc", LoopModeDto::All).unwrap();
    group.shuffle("pc", &list(), false, 0).unwrap();
    assert_eq!(
        wire(&group).next.map(|next| next.entry_id),
        Some(1)
    );
}

/// 往回走不开新一轮:随机的列表循环在队首退一步,回卷到这一份次序的末尾。
#[test]
fn previous_at_the_head_wraps_within_the_same_order() {
    let mut group = at_round_end(0);
    group.now.as_mut().expect("该有在放的").entry_id = 1;

    group.step("pc", &list(), -1, SEC).unwrap();

    assert_eq!(now(&group).entry_id, 3);
    assert_eq!(now(&group).order, vec![1, 2, 3]);
}
