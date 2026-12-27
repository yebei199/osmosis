use similar_asserts::assert_eq;

use super::*;

const FRAME: f32 = 1.0 / 60.0;

/// 走到不动为止,交回这一路上的打散程度。
fn run(turnover: &mut Turnover<&str>) -> Vec<f32> {
    let mut seen = vec![turnover.scatter()];
    for _ in 0..600 {
        if !turnover.moving() {
            return seen;
        }
        turnover.step(FRAME);
        seen.push(turnover.scatter());
    }
    panic!("十秒还没走完");
}

fn holding(cover: &'static str) -> Turnover<&'static str> {
    let mut turnover = Turnover::default();
    turnover.show(cover);
    turnover
}

/// 第一张封面直接就位,不打散。
#[test]
fn the_first_cover_is_already_in_place() {
    let turnover = holding("一");
    assert_eq!(turnover.sides()[1], Some(&"一"));
    assert_eq!(turnover.scatter(), 0.0);
    assert_eq!(turnover.swap(), 1.0);
    assert!(!turnover.moving());
}

/// 换歌:整片打散,停在散着的样子等封面,上一首的图已经放掉。
#[test]
fn clearing_scatters_and_waits_without_the_old_cover() {
    let mut turnover = holding("一");
    turnover.clear();
    assert_eq!(turnover.sides(), [Some(&"一"), None]);
    run(&mut turnover);
    assert_eq!(turnover.scatter(), 1.0);
    assert_eq!(turnover.sides(), [None, None]);

    turnover.step(1.0);
    assert_eq!(turnover.scatter(), 1.0, "等着时不该动");
}

/// 封面一直不来:当这首没有封面,拼成中性色的一块,不永远散着。
#[test]
fn a_song_without_a_cover_still_gathers() {
    let mut turnover = holding("一");
    turnover.clear();
    run(&mut turnover);
    turnover.step(PATIENCE);
    run(&mut turnover);
    assert_eq!(turnover.scatter(), 0.0);
    assert_eq!(turnover.sides(), [None, None]);
}

/// 封面到了才拼回去,拼好就停。
#[test]
fn a_late_cover_gathers_the_pieces() {
    let mut turnover = holding("一");
    turnover.clear();
    run(&mut turnover);
    turnover.show("二");
    assert!(turnover.moving());
    assert_eq!(turnover.sides(), [None, Some(&"二")]);
    let seen = run(&mut turnover);
    assert_eq!(seen.first(), Some(&1.0));
    assert_eq!(seen.last(), Some(&0.0));
}

/// 旧封面还没散完新的就到了、或者根本没有「清空」这一步:都先散开再拼,
/// 打散的程度一路连着,没有一帧跳过去。
#[test]
fn an_early_cover_still_scatters_first() {
    for cleared in [true, false] {
        let mut turnover = holding("一");
        if cleared {
            turnover.clear();
            turnover.step(FRAME * 5.0);
        }
        turnover.show("二");
        assert_ne!(turnover.sides()[1], Some(&"二"));
        let seen = run(&mut turnover);
        assert!(seen.contains(&1.0), "没有整片散开");
        for pair in seen.windows(2) {
            assert!((pair[1] - pair[0]).abs() < 0.05);
        }
        assert_eq!(turnover.sides()[1], Some(&"二"));
        assert_eq!(turnover.scatter(), 0.0);
    }
}

/// 拼到一半又换歌:从那个程度往回散,不跳。
#[test]
fn changing_again_midway_does_not_jump() {
    let mut turnover = holding("一");
    turnover.clear();
    run(&mut turnover);
    turnover.show("二");
    turnover.step(FRAME * 20.0);
    let before = turnover.scatter();
    turnover.clear();
    assert!((turnover.scatter() - before).abs() < 1e-3);
    run(&mut turnover);
    assert_eq!(turnover.sides(), [None, None]);
}

/// 连着换两首,只拼最后那张;等封面时又换歌,前一首晚到的不作数。
#[test]
fn only_the_latest_cover_counts() {
    let mut turnover = holding("一");
    turnover.show("二");
    turnover.show("三");
    run(&mut turnover);
    assert_eq!(turnover.sides()[1], Some(&"三"));

    turnover.show("四");
    turnover.clear();
    run(&mut turnover);
    assert_eq!(turnover.sides()[1], None);
}

/// 不动画时直接到位:有新封面就是它,没有就是中性色,都不散着。
#[test]
fn settling_goes_straight_to_the_end() {
    let mut turnover = holding("一");
    turnover.show("二");
    turnover.settle();
    assert_eq!(turnover.sides()[1], Some(&"二"));
    assert_eq!(turnover.scatter(), 0.0);

    turnover.clear();
    turnover.settle();
    assert_eq!(turnover.sides(), [None, None]);
    assert_eq!(turnover.scatter(), 0.0);
}

/// 一直没有封面:换歌也没有东西可打散。
#[test]
fn a_bare_ground_stays_put() {
    let mut turnover = Turnover::<&str>::default();
    turnover.clear();
    assert!(!turnover.moving());
    assert_eq!(turnover.scatter(), 0.0);
}

/// 坏的时间当作没走。
#[test]
fn bad_time_does_not_move_it() {
    let mut turnover = holding("一");
    turnover.clear();
    turnover.step(FRAME);
    let before = turnover.scatter();
    for delta in [0.0, -1.0, f32::NAN, f32::INFINITY] {
        turnover.step(delta);
    }
    assert_eq!(turnover.scatter(), before);
}

/// 像素全是 0 的封面当作用不了的,其余的用首个字节当贴图。
fn usable(_: (u32, u32), rgba: &[u8]) -> Option<u8> {
    rgba.first().copied().filter(|byte| *byte > 0)
}

/// 照界面的消息走:没消息不动,换歌散开,封面到了拼回去。
#[test]
fn it_follows_the_messages_about_the_cover() {
    let mut turnover = Turnover::default();
    turnover.follow(CoverUpdate::Show(1, 1, &[7]), usable);
    assert_eq!(turnover.sides(), [None, Some(&7)]);
    turnover.follow(CoverUpdate::Unchanged, usable);
    assert!(!turnover.moving());
    turnover.follow(CoverUpdate::Clear, usable);
    assert!(turnover.moving());
    assert_eq!(turnover.sides(), [Some(&7), None]);
    turnover.follow(CoverUpdate::Show(1, 1, &[8]), usable);
    turnover.settle();
    assert_eq!(turnover.sides(), [None, Some(&8)]);
}

/// 用不了的封面当没来过:挂着的那张不散。
#[test]
fn an_unusable_cover_changes_nothing() {
    let mut turnover = Turnover::default();
    turnover.follow(CoverUpdate::Show(1, 1, &[7]), usable);
    turnover.follow(CoverUpdate::Show(1, 1, &[0]), usable);
    assert_eq!(turnover.sides(), [None, Some(&7)]);
    assert!(!turnover.moving());
}

/// 接替别的效果:手上这张当作早已散着,从散着拼起来;手上没有就悬着,到了再拼。
#[test]
fn taking_over_gathers_from_the_pieces() {
    let mut held = holding("一");
    held.regather();
    let seen = run(&mut held);
    assert_eq!(seen.first(), Some(&1.0));
    assert_eq!(seen.last(), Some(&0.0));
    assert_eq!(held.sides(), [None, Some(&"一")]);

    let mut empty = Turnover::default();
    empty.regather();
    assert_eq!(empty.scatter(), 1.0);
    empty.show("二");
    assert!(empty.moving());
}
