//! 全局播放状态的纯规则,以及在独立 schema 中验证周期入口的持久事务。

use contract::LoopModeDto;

use super::timeline::*;

const SEC: i64 = 1_000_000;
const TRACK: u64 = 100 * SEC as u64;

/// 三首,各 100 秒。
fn list() -> Playlist {
    Playlist {
        entries: vec![
            (1, TRACK, false),
            (2, TRACK, false),
            (3, TRACK, false),
        ],
    }
}

/// `list()` 的三首里,把 `entry_id` 那一条标成命中屏蔽规则。
fn blocking(entry_id: i64) -> Playlist {
    let mut list = list();
    for entry in &mut list.entries {
        if entry.0 == entry_id {
            entry.2 = true;
        }
    }
    list
}

/// pc 在放第 1 条,手机只当遥控器。
fn group() -> Group {
    let mut group = Group {
        version: 1,
        ..Group::default()
    };
    group.set_outputs("phone", vec!["pc".to_owned()]);
    group
        .jump("phone", (7, 1), &list(), 1, 0, 42)
        .expect("成员点歌该成");
    // 多数规则与次序无关,按原序说得清楚;随机另有测试。
    group
        .shuffle("phone", &list(), false, 0)
        .expect("成员拨随机该成");
    group
}

/// 组里头一次放歌就是随机的:点中的那首先放,其余都在。
#[test]
fn a_group_starts_out_shuffled() {
    let mut group = Group::default();
    group.set_outputs("pc", vec!["pc".to_owned()]);

    group
        .jump("pc", (7, 1), &list(), 2, 0, 42)
        .expect("成员点歌该成");

    let now = now(&group);
    assert!(now.shuffled);
    assert_eq!(now.order[0], 2);
    let mut all = now.order.clone();
    all.sort_unstable();
    assert_eq!(all, vec![1, 2, 3]);
}

fn now(group: &Group) -> &Now {
    group.now.as_ref().expect("该有在放的")
}

/// 发意图的一台与出声设备都成为成员,出声设备是成员的子集。
#[test]
fn choosing_outputs_makes_everyone_involved_a_member() {
    let group = group();

    assert_eq!(group.members, vec!["phone", "pc"]);
    assert_eq!(group.outputs, vec!["pc"]);
}

/// 组外设备的意图一律被拒:组外点歌走本机。
#[test]
fn a_non_member_cannot_steer_the_group() {
    let mut group = group();

    assert_eq!(
        group.pause("stranger", &list(), SEC),
        Err(Refusal::NotMember)
    );
}

/// 点歌先锚在「现在 + START_WAIT」:等出声设备取流(#154),到点谁没好也照常开播。
#[test]
fn a_jump_starts_together_a_moment_from_now() {
    let group = group();

    assert_eq!(now(&group).anchor_wall_us, START_WAIT_US);
    assert_eq!(
        now(&group).position_at(START_WAIT_US - 1, TRACK),
        0,
        "没人报就绪,到上限之前一直停在开头"
    );
    assert_eq!(
        now(&group)
            .position_at(START_WAIT_US + 2 * SEC, TRACK),
        2 * SEC as u64
    );
}

/// 暂停停在那一刻的位置,继续从那里接着放。
#[test]
fn pause_and_resume_keep_the_position() {
    let mut group = group();

    group
        .pause("pc", &list(), START_WAIT_US + 10 * SEC)
        .unwrap();
    assert!(!now(&group).playing);
    assert_eq!(now(&group).position_us, 10 * SEC as u64);

    group.resume("phone", &list(), 60 * SEC).unwrap();
    assert_eq!(
        now(&group).anchor_wall_us,
        60 * SEC + LEAD_US
    );
    assert_eq!(now(&group).position_us, 10 * SEC as u64);
}

/// 下一首照次序;不循环时队尾的下一首不动,上一首总是退一首。
#[test]
fn next_and_prev_follow_the_order() {
    let mut group = group();
    group.step("phone", &list(), 1, SEC).unwrap();
    assert_eq!(now(&group).entry_id, 2);

    group.step("phone", &list(), 1, 2 * SEC).unwrap();
    group.step("phone", &list(), 1, 3 * SEC).unwrap();
    assert_eq!(
        now(&group).entry_id,
        3,
        "队尾不循环就停在这里"
    );

    group
        .step(
            "phone",
            &list(),
            -1,
            3 * SEC + START_WAIT_US + SEC,
        )
        .unwrap();
    assert_eq!(
        now(&group).entry_id,
        2,
        "刚放一秒,上一首就是前一首"
    );

    let later = 3 * SEC + 2 * START_WAIT_US + 10 * SEC;
    group.step("phone", &list(), -1, later).unwrap();
    assert_eq!(
        now(&group).entry_id,
        1,
        "新歌已经播了几秒，仍能一次退回去点喜欢"
    );
    assert_eq!(
        now(&group).anchor_wall_us,
        later + START_WAIT_US
    );
}

/// 队尾刚放完，先找回可以补点红心的最后一首，再按才退到它前面。
#[test]
fn previous_after_the_queue_finishes_replays_the_last_track()
 {
    let mut group = group();
    group.step("phone", &list(), 1, SEC).unwrap();
    group.step("phone", &list(), 1, 2 * SEC).unwrap();
    let version = group.version;
    group
        .advance("pc", &list(), 3, version, 110 * SEC)
        .unwrap();
    assert!(!now(&group).playing);
    group.step("phone", &list(), -1, 111 * SEC).unwrap();
    assert_eq!(now(&group).entry_id, 3);
    assert!(now(&group).playing);
    group.step("phone", &list(), -1, 112 * SEC).unwrap();
    assert_eq!(now(&group).entry_id, 2);
}

/// 列表循环时队尾接回队头。
#[test]
fn looping_all_wraps_around() {
    let mut group = group();
    group.set_loop("pc", LoopModeDto::All).unwrap();
    group.jump("pc", (7, 1), &list(), 3, 0, 1).unwrap();

    group.step("pc", &list(), 1, SEC).unwrap();

    assert_eq!(now(&group).entry_id, 1);
}

/// 线上末尾标记按实际顺序计算,与循环预告独立;随机末尾可在原序中间。
#[test]
fn wire_sequence_end_is_independent_of_loop_and_shuffle() {
    let entries: Vec<super::Entry> = (1..=3)
        .map(|id| super::Entry {
            entry_id: id,
            artist_identities: Vec::new(),
            position: id - 1,
            platform: "netease".to_owned(),
            track_id: id.to_string(),
            title: id.to_string(),
            alias: None,
            artists: vec![],
            cover: None,
            duration_ms: 100_000,
        })
        .collect();
    for mode in [
        LoopModeDto::Off,
        LoopModeDto::All,
        LoopModeDto::One,
    ] {
        for shuffled in [false, true] {
            let mut group = group();
            let now =
                group.now.as_mut().expect("playing group");
            now.loop_mode = mode;
            now.shuffled = shuffled;
            now.order = vec![3, 1, 2];
            for (entry, expected) in [
                (1, false),
                (if shuffled { 2 } else { 3 }, true),
            ] {
                group
                    .now
                    .as_mut()
                    .expect("playing group")
                    .entry_id = entry;
                let dto =
                    super::dto(&group, &entries, &list())
                        .expect("group state");
                let wire = serde_json::to_value(dto)
                    .expect("wire JSON");
                assert_eq!(
                    wire["now"]["at_end"],
                    serde_json::json!(expected),
                    "{mode:?}, shuffled={shuffled}, entry={entry}"
                );
            }
        }
    }
}

/// 新客户端读取旧状态缺少末尾字段时,按 false 解码并保留旧预告。
#[test]
fn legacy_group_wire_defaults_sequence_end_to_false() {
    let wire = serde_json::json!({
        "queue_id": 7, "revision": 1, "entry_id": 3,
        "track": {"platform": "netease", "id": "3", "title": "3", "artists": [], "duration_ms": 100000},
        "anchor_us": 0, "position_us": 0, "playing": true,
        "next": null, "shuffled": false, "loop_mode": "all"
    });
    let now: contract::GroupNowDto =
        serde_json::from_value(wire).expect("legacy wire");
    let encoded =
        serde_json::to_value(now).expect("current wire");
    assert_eq!(encoded["at_end"], serde_json::json!(false));
}

/// 下一首命中屏蔽规则就再跳一首;上一首同理(#167)。
#[test]
fn next_and_prev_skip_a_blocked_entry() {
    let mut group = group();
    group.step("phone", &blocking(2), 1, SEC).unwrap();
    assert_eq!(
        now(&group).entry_id,
        3,
        "2 被屏蔽,下一首该是 3"
    );

    group
        .step(
            "phone",
            &blocking(2),
            -1,
            SEC + START_WAIT_US + SEC,
        )
        .unwrap();
    assert_eq!(
        now(&group).entry_id,
        1,
        "上一首同样跳过被屏蔽的 2"
    );
}

/// 自然放完(`roll`/`advance` 走的都是 `follower`)同样跳过被屏蔽的下一首。
#[test]
fn a_natural_finish_skips_a_blocked_entry() {
    let mut group = group();
    let list = blocking(2);
    let version = group.version;
    group
        .advance(
            "pc",
            &list,
            1,
            version,
            START_WAIT_US + 100 * SEC,
        )
        .unwrap();
    assert_eq!(now(&group).entry_id, 3);
}

/// 除了在放这一首,其余全被屏蔽:停在这一首末尾,与放到队尾一致。
#[test]
fn everything_else_blocked_stops_at_the_tail() {
    let mut group = group();
    let mut list = list();
    for entry in &mut list.entries {
        if entry.0 != 1 {
            entry.2 = true;
        }
    }
    group.step("phone", &list, 1, SEC).unwrap();
    assert_eq!(
        now(&group).entry_id,
        1,
        "没有可跳的下一首,不动"
    );
}

/// 单曲循环重放的是这一首自己,即便它命中了屏蔽规则也不跳(#167)。
#[test]
fn looping_one_does_not_skip_the_blocked_current_track() {
    let mut group = group_with_loop(LoopModeDto::One);
    group.roll(
        &blocking(1),
        START_WAIT_US + 100 * SEC + ADVANCE_GRACE_US,
    );
    assert_eq!(now(&group).entry_id, 1);
    assert!(now(&group).playing);
}

/// 最先真正放完的出声设备报上来就推进,下一首稍后一起开始;同一份报告第二次到(另一台
/// 也放完了、或者重发)因为版本已经变了而作废(AC-9)。
#[test]
fn the_first_output_to_finish_advances_once() {
    let mut group = group();
    let version = group.version;
    let end = START_WAIT_US + 100 * SEC;

    assert_eq!(
        group.advance("pc", &list(), 1, version, end),
        Ok(true)
    );
    assert_eq!(now(&group).entry_id, 2);
    assert_eq!(
        now(&group).anchor_wall_us,
        end + START_WAIT_US
    );

    group.version += 1;
    assert_eq!(
        group.advance("pc", &list(), 1, version, end + 1),
        Ok(false),
        "迟到的同一份报告不再推进"
    );
    assert_eq!(now(&group).entry_id, 2);
}

/// 报的不是此刻那一条(别处已经切了歌),什么都不动;只当遥控器的不算数。
#[test]
fn a_stale_or_silent_report_does_not_advance() {
    let mut group = group();
    let version = group.version;

    assert_eq!(
        group.advance("pc", &list(), 2, version, SEC),
        Ok(false)
    );
    assert_eq!(
        group.advance("phone", &list(), 1, version, SEC),
        Err(Refusal::NotMember)
    );
    assert_eq!(now(&group).entry_id, 1);
}

/// 兜底:元数据时长到了不推(不截歌尾),再过宽限还没人报放完才推。
#[test]
fn the_server_only_rolls_after_the_grace() {
    let mut group = group();
    let end = START_WAIT_US + 100 * SEC;

    assert!(!group.roll(&list(), end));
    assert!(
        !group.roll(&list(), end + ADVANCE_GRACE_US - 1)
    );
    assert!(group.roll(&list(), end + ADVANCE_GRACE_US));

    assert_eq!(now(&group).entry_id, 2);
    assert_eq!(
        now(&group).anchor_wall_us,
        end + ADVANCE_GRACE_US + START_WAIT_US
    );
}

/// 不循环放到队尾就停在最后一首的末尾;停在队尾后继续从这一首开头放;单曲循环一直放同一首。
#[test]
fn advancing_stops_at_the_tail_or_repeats_one() {
    let mut group = group();
    group.jump("pc", (7, 1), &list(), 3, 0, 1).unwrap();
    let version = group.version;
    group
        .advance(
            "pc",
            &list(),
            3,
            version,
            START_WAIT_US + 100 * SEC,
        )
        .unwrap();
    assert!(!now(&group).playing);
    assert_eq!(now(&group).position_us, TRACK);
    group.resume("pc", &list(), 200 * SEC).unwrap();
    assert_eq!(now(&group).position_us, 0);

    let mut group = group_with_loop(LoopModeDto::One);
    group.roll(
        &list(),
        START_WAIT_US + 100 * SEC + ADVANCE_GRACE_US,
    );
    assert_eq!(now(&group).entry_id, 1);
    assert!(now(&group).playing);
}

fn group_with_loop(mode: LoopModeDto) -> Group {
    let mut group = group();
    group.set_loop("pc", mode).unwrap();
    group
}

/// 最后一台出声设备掉线:立刻暂停,位置记在那一刻。只当遥控器的掉线不影响。
#[test]
fn the_last_output_going_offline_pauses_the_group() {
    let mut group = group();

    assert!(
        !group.pause_if_silent(
            &list(),
            |id| id == "pc",
            10 * SEC
        ),
        "遥控器掉线,出声设备还在"
    );
    assert!(group.pause_if_silent(
        &list(),
        |_| false,
        START_WAIT_US + 10 * SEC
    ));
    assert!(!now(&group).playing);
    assert_eq!(now(&group).position_us, 10 * SEC as u64);
}

/// 出声设备退出组:它离开成员与出声设备;最后一个成员也走了,组就散了。
#[test]
fn leaving_drops_the_device_and_the_last_one_dissolves_the_group()
 {
    let mut group = group();

    group.leave("pc");
    assert_eq!(group.outputs, Vec::<String>::new());
    assert_eq!(group.members, vec!["phone"]);

    group.leave("phone");
    assert!(group.is_vacant());
    assert_eq!(group.now, None);
}

/// 随机从当前这一首起重洗,其余每一条都在、不重复;关上回到原序。
#[test]
fn shuffling_keeps_the_current_track_first_and_everything_once()
 {
    let mut group = group();

    group.shuffle("pc", &list(), true, 12345).unwrap();

    let order = &now(&group).order;
    assert_eq!(order[0], 1);
    let mut sorted = order.clone();
    sorted.sort_unstable();
    assert_eq!(sorted, vec![1, 2, 3]);

    group.shuffle("pc", &list(), false, 0).unwrap();
    assert!(now(&group).order.is_empty());
}

/// 点的那一条不在这一版里:拒掉,不瞎放。
#[test]
fn jumping_to_a_missing_entry_is_refused() {
    let mut group = group();

    assert_eq!(
        group.jump("pc", (7, 1), &list(), 99, 0, 1),
        Err(Refusal::NoSuchEntry)
    );
}

/// 电台续歌(#165):组队列换到续上的那一版,在放的这一条与时间线不动,
/// 随机时新条目排在次序末尾。
#[test]
fn extending_moves_to_the_new_revision_and_leaves_the_timeline()
 {
    let mut group = group();
    group.shuffle("pc", &list(), true, 7).unwrap();
    let before = now(&group).clone();

    group.extend("phone", (7, 1), (7, 2), &[4, 5]).unwrap();

    let after = now(&group);
    assert_eq!((after.queue_id, after.revision), (7, 2));
    assert_eq!(after.entry_id, before.entry_id);
    assert_eq!(after.anchor_wall_us, before.anchor_wall_us);
    assert_eq!(after.position_us, before.position_us);
    assert_eq!(after.order[..3], before.order[..]);
    assert_eq!(after.order[3..], [4, 5]);
}

/// 续的不是组此刻那一版(期间有人点了别的歌),或者发的不是成员:拒掉,不往别人的队列里续。
#[test]
fn extending_a_stale_revision_is_refused() {
    let mut group = group();

    assert_eq!(
        group.extend("phone", (7, 0), (7, 2), &[4]),
        Err(Refusal::Stale)
    );
    assert_eq!(
        group.extend("stranger", (7, 1), (7, 2), &[4]),
        Err(Refusal::NotMember)
    );
    assert_eq!(now(&group).revision, 1);
    assert!(
        now(&group).order.is_empty(),
        "不随机时次序仍是原序"
    );
}

/// 从本机正在放的那一份接着:位置、在不在放照原样,锚在「现在」,不另加 LEAD。
#[test]
fn a_seed_carries_on_from_the_local_playback() {
    let mut group = Group::default();
    group.set_outputs("pc", vec!["pc".to_owned()]);

    group
        .seed(
            (7, 1),
            &list(),
            2,
            (30 * SEC as u64, true),
            5 * SEC,
            None,
        )
        .unwrap();

    let now = now(&group);
    assert_eq!(now.entry_id, 2);
    assert_eq!(now.anchor_wall_us, 5 * SEC);
    assert_eq!(
        now.position_at(6 * SEC, TRACK),
        31 * SEC as u64
    );
}

/// pc 与 tab 一起出声,在放第 1 条(还没开走)。
fn two_outputs() -> Group {
    let mut group = group();
    group.set_outputs(
        "phone",
        vec!["pc".to_owned(), "tab".to_owned()],
    );
    group
}

fn ids(ids: &[&str]) -> Vec<String> {
    ids.iter().map(|id| (*id).to_owned()).collect()
}

/// 在线的出声设备都报了就绪,起播提前到「那一刻 + LEAD」;缺一台就接着等(#154)。
/// 已经提前过的,再报一遍不再挪。
#[test]
fn the_start_moves_up_once_every_online_output_is_ready() {
    let mut group = two_outputs();
    let version = group.version;
    let online = |_: &str| true;

    assert_eq!(
        group.ready(
            "pc",
            &ids(&["pc"]),
            1,
            version,
            online,
            SEC / 10
        ),
        Ok(false),
        "tab 还没好"
    );
    assert_eq!(now(&group).anchor_wall_us, START_WAIT_US);

    assert_eq!(
        group.ready(
            "tab",
            &ids(&["pc", "tab"]),
            1,
            version,
            online,
            SEC / 5
        ),
        Ok(true)
    );
    assert_eq!(
        now(&group).anchor_wall_us,
        SEC / 5 + LEAD_US
    );
    assert_eq!(now(&group).position_us, 0);

    assert_eq!(
        group.ready(
            "tab",
            &ids(&["pc", "tab"]),
            1,
            version,
            online,
            SEC / 5 + 1
        ),
        Ok(false),
        "已经提前过"
    );
}

/// 掉线的出声设备不等;报的不是此刻那一版、那一条不算数;只当遥控器的报不算数。
#[test]
fn an_offline_output_does_not_hold_the_start() {
    let mut group = two_outputs();
    let version = group.version;
    let only_pc = |id: &str| id == "pc";

    assert_eq!(
        group.ready(
            "pc",
            &ids(&["pc"]),
            2,
            version,
            only_pc,
            SEC / 10
        ),
        Ok(false),
        "不是此刻那一条"
    );
    assert_eq!(
        group.ready(
            "pc",
            &ids(&["pc"]),
            1,
            version - 1,
            only_pc,
            SEC / 10
        ),
        Ok(false),
        "不是此刻那一版"
    );
    assert_eq!(
        group.ready(
            "phone",
            &ids(&["phone"]),
            1,
            version,
            only_pc,
            SEC / 10
        ),
        Err(Refusal::NotMember)
    );
    assert_eq!(now(&group).anchor_wall_us, START_WAIT_US);

    assert_eq!(
        group.ready(
            "pc",
            &ids(&["pc"]),
            1,
            version,
            only_pc,
            SEC / 10
        ),
        Ok(true),
        "tab 掉线了,不等它"
    );
    assert_eq!(
        now(&group).anchor_wall_us,
        SEC / 10 + LEAD_US
    );
}

/// 一台卡住、一直不报:到上限照常开播,不永远等(#154)。
#[test]
fn a_stuck_output_only_delays_the_start_up_to_the_cap() {
    let group = two_outputs();

    assert_eq!(
        now(&group).position_at(START_WAIT_US + SEC, TRACK),
        SEC as u64
    );
}

/// 一段播放什么时候算结束(交给服务端判听过):换歌、从头重起、放到末尾停下算,
/// 暂停、跳转不算;结束时交出听到的位置。
#[test]
fn a_play_ends_on_a_change_of_track_or_a_restart_not_on_pause_or_seek()
 {
    // jump 锚在 0 + START_WAIT_US;从那之后 60 秒
    let start = START_WAIT_US;
    let at = start + 60 * SEC;
    let playing = group();
    let before = now(&playing).clone();

    let mut paused = playing.clone();
    paused.pause("pc", &list(), at).unwrap();
    let mut sought = playing.clone();
    sought.seek("pc", 10 * SEC as u64, at).unwrap();
    let mut next = playing.clone();
    next.step("pc", &list(), 1, at).unwrap();
    let mut restarted = playing.clone();
    restarted.step("pc", &list(), -1, at).unwrap();
    let mut left = playing.clone();
    left.leave("phone");
    left.leave("pc");

    let ended = |after: &Group| {
        ended(&before, TRACK, after.now.as_ref(), at)
    };
    assert_eq!(ended(&paused), None);
    assert_eq!(ended(&sought), None);
    assert_eq!(ended(&next), Some(60 * SEC as u64));
    assert_eq!(ended(&restarted), Some(60 * SEC as u64));
    assert_eq!(ended(&left), Some(60 * SEC as u64));
}

/// 放到队尾停在末尾也是结束,听到的是整首。
#[test]
fn halting_at_the_tail_ends_the_play() {
    let mut group = group();
    group.jump("phone", (7, 1), &list(), 3, 0, 42).unwrap();
    let before = now(&group).clone();
    let at =
        START_WAIT_US + TRACK as i64 + ADVANCE_GRACE_US;

    assert!(group.roll(&list(), at));

    assert_eq!(
        ended(&before, TRACK, group.now.as_ref(), at),
        Some(TRACK)
    );
}

/// 「上一首」两边各写一份(ADR 0001):组里是这里的 `step`,独奏是 `app_core::Queue::back`。
/// 拿客户端那份当标尺,所有位置、循环、屏蔽、放了多久的组合都对一遍,漂了就红。
#[test]
fn prev_matches_the_solo_rule_in_app_core() {
    let track = |id: i64| app_core::TrackDto {
        artist_identities: Vec::new(),
        platform: "netease".to_owned(),
        id: id.to_string(),
        title: String::new(),
        alias: None,
        artists: Vec::new(),
        cover: None,
        duration_ms: 100_000,
        album: None,
        facets: Default::default(),
    };
    for at in 1..=3 {
        for mode in [
            LoopModeDto::Off,
            LoopModeDto::All,
            LoopModeDto::One,
        ] {
            for blocked in [None, Some(1), Some(2), Some(3)]
            {
                for played in [SEC, 5 * SEC] {
                    let list =
                        blocked.map_or_else(list, blocking);
                    let mut group = group();
                    group
                        .jump(
                            "phone",
                            (7, 1),
                            &list,
                            at,
                            0,
                            42,
                        )
                        .unwrap();
                    group.set_loop("phone", mode).unwrap();
                    group
                        .step(
                            "phone",
                            &list,
                            -1,
                            START_WAIT_US + played,
                        )
                        .unwrap();

                    let mut queue = app_core::Queue::new(
                        (1..=3).map(track).collect(),
                        (at - 1) as usize,
                    );
                    queue.set_loop_mode(match mode {
                        LoopModeDto::Off => {
                            app_core::LoopMode::Off
                        }
                        LoopModeDto::All => {
                            app_core::LoopMode::All
                        }
                        LoopModeDto::One => {
                            app_core::LoopMode::One
                        }
                    });
                    let solo = queue
                        .back(|track| {
                            Some(track.id.parse().unwrap())
                                == blocked
                        })
                        .map(|track| {
                            track.id.parse::<i64>().unwrap()
                        });

                    assert_eq!(
                        Some(now(&group).entry_id),
                        solo,
                        "在第 {at} 条,{mode:?},屏蔽 {blocked:?},放了 {played}us"
                    );
                }
            }
        }
    }
}

/// 私有周期入口扫描整个池,因此每条真库测试使用自己的 schema 和全部连接。
mod persistence {
    use std::future::Future;
    use std::panic::AssertUnwindSafe;
    use std::str::FromStr;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use contract::{
        DeviceDto, GroupSeedDto, GroupStateDto,
        ServerSignal,
    };
    use futures_util::FutureExt;
    use similar_asserts::assert_eq;
    use sqlx::PgPool;
    use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
    use tokio::sync::mpsc;

    use super::super::timeline::ADVANCE_GRACE_US;
    use super::super::{
        Intent, apply, roll_due, wall_now_us,
    };
    use crate::store::group as rows;
    use crate::store::queue::{self, EntryInput};
    use crate::syncplay::roster::Roster;
    use crate::syncplay::signaling::SharedRoster;

    /// 与已有真库集成测试使用相同开发数据库默认值。
    const DEFAULT_DATABASE_URL: &str =
        "postgres://slint:devonly@127.0.0.1:5432/osmosis";

    /// 测试全部连接只看本次 schema;迁移、断言或超时失败也先清理再传播 panic。
    async fn isolated<F, Fut>(run: F)
    where
        F: FnOnce(PgPool) -> Fut,
        Fut: Future<Output = ()>,
    {
        let url = std::env::var("DATABASE_URL")
            .unwrap_or_else(|_| {
                DEFAULT_DATABASE_URL.to_owned()
            });
        let options = PgConnectOptions::from_str(&url)
            .expect("解析真库连接")
            .options([("statement_timeout", "10000")]);
        let admin = PgPoolOptions::new()
            .max_connections(1)
            .connect_with(options.clone())
            .await
            .expect("schema管理连接");
        let token: String =
            std::env::var("RADIO_OUTPUT_TEST_RUN")
                .unwrap_or_default()
                .chars()
                .filter(char::is_ascii_alphanumeric)
                .take(12)
                .collect();
        // 同一进程的并行测试能落在同一微秒;存活的临时目录提供原子唯一名称。
        let unique = tempfile::tempdir()
            .expect("本次schema的唯一名称资源");
        // 完整basename按字节无损编码,PG折小写也不会合并大小写不同的目录名。
        let suffix: String = unique
            .path()
            .file_name()
            .expect("临时目录名")
            .as_encoded_bytes()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        let schema = format!(
            "radio_roller_{token}_{}_{suffix}",
            std::process::id()
        );
        assert!(schema.len() <= 63, "schema不得被PG截断");
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "CREATE SCHEMA {schema}"
        )))
        .execute(&admin)
        .await
        .expect("创建本次独有schema");
        let pool = PgPoolOptions::new()
            .max_connections(3)
            .connect_lazy_with(options.options([(
                "search_path",
                schema.as_str(),
            )]));
        let outcome = AssertUnwindSafe(async {
            sqlx::migrate!()
                .run(&pool)
                .await
                .expect("迁移本次schema");
            tokio::time::timeout(
                Duration::from_secs(30),
                run(pool.clone()),
            )
            .await
            .expect("周期测试有界结束");
        })
        .catch_unwind()
        .await;
        pool.close().await;
        let cleaned = sqlx::query(sqlx::AssertSqlSafe(
            format!("DROP SCHEMA {schema} CASCADE"),
        ))
        .execute(&admin)
        .await;
        admin.close().await;
        cleaned.expect("只清理本次schema");
        if let Err(panic) = outcome {
            std::panic::resume_unwind(panic);
        }
    }

    /// 两首真队列通过公开输出入口建组;保留接收端检验周期广播。
    async fn playing_group(
        pool: &PgPool,
        tag: &str,
    ) -> (
        i64,
        SharedRoster,
        mpsc::Receiver<ServerSignal>,
        GroupStateDto,
    ) {
        let account: i64 = sqlx::query_scalar(
            "INSERT INTO accounts (username, password_hash) VALUES ($1, 'test-only') RETURNING id"
        ).bind(tag).fetch_one(pool).await.expect("建立本schema账号");
        let mut roster = Roster::default();
        let (sink, inbox) = mpsc::channel(16);
        roster.join(
            account,
            DeviceDto {
                id: "pc".to_owned(),
                name: "pc".to_owned(),
            },
            sink,
        );
        let roster = Arc::new(Mutex::new(roster));
        let mut tx =
            pool.begin().await.expect("建队列事务");
        let inputs: Vec<EntryInput> = ["first", "second"]
            .into_iter()
            .map(|id| EntryInput {
                artist_identities: Vec::new(),
                platform: "netease".to_owned(),
                track_id: id.to_owned(),
                title: id.to_owned(),
                alias: None,
                artists: Vec::new(),
                cover: None,
                duration_ms: 200_000,
            })
            .collect();
        let queue = queue::create(
            &mut tx, account, "phone", &inputs,
        )
        .await
        .expect("真实队列");
        tx.commit().await.expect("提交队列");
        let state = apply(
            pool,
            &roster,
            account,
            "phone",
            Intent::Outputs {
                outputs: vec!["pc".to_owned()],
                seed: Some(GroupSeedDto {
                    queue_id: queue.queue_id,
                    revision: queue.revision,
                    entry_id: queue.entry_ids[0],
                    position_ms: 0,
                    playing: true,
                    shuffled: false,
                    play_event_id: None,
                }),
            },
        )
        .await
        .expect("输出采用种子")
        .expect("组已建立");
        // 兜底时刻含元数据时长后的宽限,从真实曲目时长构造已经过期的完整前提。
        let duration_us = state
            .now
            .as_ref()
            .expect("种子播放在")
            .track
            .duration_ms
            * 1_000;
        assert!(duration_us > 0);
        let anchor = wall_now_us()
            - duration_us
            - ADVANCE_GRACE_US
            - 1_000_000;
        let deadline =
            anchor + duration_us + ADVANCE_GRACE_US;
        sqlx::query("UPDATE play_groups SET anchor_wall_us = $2, boundary_wall_us = $3 WHERE account_id = $1")
            .bind(account).bind(anchor).bind(deadline).execute(pool).await.expect("固定真实兜底到期前提");
        let mut conn =
            pool.acquire().await.expect("检查到期前提连接");
        let held = rows::load(&mut conn, account)
            .await
            .expect("读取持久前提")
            .expect("组在");
        assert_eq!(
            held.now
                .expect("持久播放在")
                .deadline(duration_us as u64),
            Some(deadline)
        );
        let stored_deadline: i64 = sqlx::query_scalar("SELECT boundary_wall_us FROM play_groups WHERE account_id = $1")
            .bind(account).fetch_one(&mut *conn).await.expect("读取持久兜底时刻");
        assert_eq!(stored_deadline, deadline);
        let sampled_at = wall_now_us();
        assert!(deadline <= sampled_at, "真实宽限已经过去");
        assert!(
            rows::due(&mut conn, sampled_at)
                .await
                .expect("真实due查询")
                .contains(&account)
        );
        (account, roster, inbox, state)
    }

    /// GET 与意图广播都按账号规则预告;唯一剩余条目被屏蔽时已到有效队尾。
    #[tokio::test]
    async fn wire_tail_and_next_use_account_blocks() {
        isolated(|pool| async move {
            for kind in ["track", "song", "song_versions"] {
                let (account, roster, mut inbox, _) = playing_group(&pool, kind).await;
                inbox.try_recv().expect("建组广播正对照");
                sqlx::query("UPDATE play_groups SET anchor_wall_us = $2, boundary_wall_us = $2 + 205000000 WHERE account_id = $1")
                    .bind(account).bind(wall_now_us()).execute(&pool).await.expect("当前首曲尚未结束");
                sqlx::query("UPDATE play_queue_entries SET artists = ARRAY['Artist'] WHERE track_id = 'second'")
                    .execute(&pool).await.expect("本schema队尾歌手前提");
                let before = super::super::current(&pool, account).await.expect("真实GET入口").expect("组在");
                let now = before.now.expect("首曲在放");
                assert!(!now.at_end, "未屏蔽时仍有下一首");
                assert_eq!(now.next.expect("未屏蔽预告").track.id, "second");
                let value = if kind == "track" {
                    "second".to_owned()
                } else {
                    serde_json::json!({"title": "second", "artists": [{"platform": "netease", "name": "Artist"}]}).to_string()
                };
                sqlx::query("INSERT INTO block_rules (account_id, kind, value, label) VALUES ($1, $2, $3, 'tail')")
                    .bind(account).bind(kind).bind(value).execute(&pool).await.expect("本账号真实屏蔽行");
                let read = super::super::current(&pool, account).await.expect("屏蔽后GET").expect("组仍在");
                let now = read.now.expect("首曲不变");
                assert_eq!(now.track.id, "first");
                assert!(now.at_end, "{kind}: 有效队尾排除屏蔽条目");
                assert!(now.next.is_none(), "{kind}: 不预告屏蔽条目");
                let changed = apply(&pool, &roster, account, "phone", Intent::Transport(contract::TransportOpDto::Pause))
                    .await.expect("真实暂停入口").expect("组保持");
                let now = changed.now.expect("暂停首曲");
                assert!(now.at_end);
                assert!(now.next.is_none());
                let ServerSignal::GroupState { state: Some(state) } = inbox.try_recv().expect("暂停广播") else {
                    panic!("必须广播组状态");
                };
                assert!(state.now.expect("广播首曲").at_end);
            }
        }).await;
    }

    /// 空集合不造组;健康到期组推进精确条目,持久提交并广播相同新版本。
    #[tokio::test]
    async fn rolling_due_advances_healthy_groups_and_broadcasts()
     {
        isolated(|pool| async move {
            let empty: SharedRoster =
                Arc::new(Mutex::new(Roster::default()));
            roll_due(&pool, &empty)
                .await
                .expect("空due集合成功");
            let count: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM play_groups",
            )
            .fetch_one(&pool)
            .await
            .expect("空周期后计数组");
            assert_eq!(count, 0);
            let (account, roster, mut inbox, before) =
                playing_group(&pool, "healthy").await;
            let expected_version =
                i64::try_from(before.version)
                    .expect("测试版本可持久存储")
                    + 1;
            inbox.try_recv().expect("建组广播正对照");
            let prior = before.now.expect("起播前提");
            roll_due(&pool, &roster)
                .await
                .expect("真实周期推进");
            let mut conn = pool
                .acquire()
                .await
                .expect("原始持久读取连接");
            let stored = rows::load(&mut conn, account)
                .await
                .expect("读组原始行")
                .expect("组仍在");
            let now = stored.now.expect("健康播放仍在");
            assert_eq!(stored.version, expected_version);
            assert_eq!(
                (now.queue_id, now.revision),
                (prior.queue_id, prior.revision)
            );
            assert_ne!(now.entry_id, prior.entry_id);
            assert!(now.playing);
            let entries = queue::whole(
                &mut conn,
                account,
                now.queue_id,
                now.revision,
            )
            .await
            .expect("精确版仍可读");
            assert_eq!(now.entry_id, entries[1].entry_id);
            let signal =
                inbox.try_recv().expect("周期提交后的广播");
            let ServerSignal::GroupState {
                state: Some(state),
            } = signal
            else {
                panic!("周期应广播播放组状态: {signal:?}");
            };
            assert_eq!(
                i64::try_from(state.version)
                    .expect("广播版本可持久存储"),
                stored.version
            );
            assert_eq!(
                state.now.expect("广播带播放").entry_id,
                now.entry_id
            );
        })
        .await;
    }

    /// 缺队列、版、条目的到期组走真实周期入口,无推进时也提交完整恢复并保持关系。
    #[tokio::test]
    async fn rolling_due_persists_recovery_without_advancing()
     {
        isolated(|pool| async move {
            for damage in ["revision", "entry", "queue"] {
                let (account, roster, _inbox, before) = playing_group(&pool, damage).await;
                let expected_version = i64::try_from(before.version).expect("测试版本可持久存储") + 1;
                let prior = before.now.expect("损坏前播放引用");
                let sql = match damage {
                    "revision" => "DELETE FROM play_queue_entries WHERE queue_id = $1 AND revision = $2",
                    "entry" => "DELETE FROM play_queue_entries WHERE queue_id = $1 AND entry_id = $2",
                    "queue" => "DELETE FROM play_queues WHERE id = $1 AND revision = $2",
                    _ => unreachable!("测试矩阵固定"),
                };
                let id = if damage == "entry" { prior.entry_id } else { prior.revision };
                sqlx::query(sql).bind(prior.queue_id).bind(id).execute(&pool)
                    .await.expect("仅损坏本次组精确引用");
                roll_due(&pool, &roster).await.expect("真实周期恢复成功");
                let cleared: bool = sqlx::query_scalar(
                    "SELECT version = $2 AND members = $3 AND outputs = $4
                     AND queue_id IS NULL AND revision IS NULL AND entry_id IS NULL
                     AND NOT playing AND position_us = 0 AND anchor_wall_us = 0
                     AND boundary_wall_us IS NULL AND alive_wall_us IS NULL
                     AND NOT shuffled AND loop_mode = 'off' AND cardinality(play_order) = 0
                     FROM play_groups WHERE account_id = $1"
                ).bind(account).bind(expected_version).bind(&before.members).bind(&before.outputs)
                    .fetch_one(&pool).await.expect("直接核对恢复持久行");
                assert!(cleared, "周期恢复应完整提交并保留关系: {damage}");
                roll_due(&pool, &roster).await.expect("重复周期幂等");
                let version: i64 = sqlx::query_scalar("SELECT version FROM play_groups WHERE account_id = $1")
                    .bind(account).fetch_one(&pool).await.expect("读重复周期版本");
                assert_eq!(version, expected_version);
            }
        }).await;
    }
}
