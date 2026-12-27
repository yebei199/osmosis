use super::*;

fn window() -> MainWindow {
    i_slint_backend_testing::init_no_event_loop();
    MainWindow::new().expect("建不出主窗口")
}

fn now_feedback(ui: &MainWindow) -> i32 {
    ui.global::<Player>().get_now_feedback()
}

/// 点赞 → 再点一次赞(取消)→ 改点踩(覆盖)。与服务端 #157 的验收步骤同形。
#[test]
fn toggling_sets_cancels_and_overwrites() {
    let ui = window();
    bind(&ui);
    ui.global::<Player>().set_now_id("1".into());

    ui.global::<Library>().invoke_toggle_feedback(1);
    assert_eq!(now_feedback(&ui), 1, "点赞该当场亮");

    ui.global::<Library>().invoke_toggle_feedback(1);
    assert_eq!(now_feedback(&ui), 0, "再点一次该取消");

    ui.global::<Library>().invoke_toggle_feedback(-1);
    assert_eq!(now_feedback(&ui), -1, "改点踩该覆盖");

    ui.global::<Library>().invoke_toggle_feedback(-1);
    assert_eq!(now_feedback(&ui), 0, "再点一次踩也该取消");
}

/// 特别喜欢(ADR 0042)与赞踩同一套点法:点它亮,点赞降回赞,再点赞取消。
#[test]
fn love_is_one_more_level_with_the_same_toggle() {
    let ui = window();
    bind(&ui);
    ui.global::<Player>().set_now_id("1".into());

    ui.global::<Library>().invoke_toggle_feedback(2);
    assert_eq!(now_feedback(&ui), 2, "特别喜欢该当场亮");

    ui.global::<Library>().invoke_toggle_feedback(1);
    assert_eq!(now_feedback(&ui), 1, "点赞该换成赞");

    ui.global::<Library>().invoke_toggle_feedback(2);
    ui.global::<Library>().invoke_toggle_feedback(2);
    assert_eq!(
        now_feedback(&ui),
        0,
        "再点一次特别喜欢该取消"
    );
}

/// 手上没有正在放的歌,点键不该动 `now-feedback`。
#[test]
fn toggling_without_a_track_is_a_noop() {
    let ui = window();
    bind(&ui);

    ui.global::<Library>().invoke_toggle_feedback(1);
    assert_eq!(now_feedback(&ui), 0);
}

/// 手上没歌时,`refresh` 直接清成 0,不发请求。
#[test]
fn refresh_with_an_empty_id_clears_without_asking() {
    let ui = window();
    ui.global::<Player>().set_now_feedback(1);

    refresh(&ui, "");

    assert_eq!(now_feedback(&ui), 0);
}

/// 问回来的喜爱度交给列表:答复里的赞踩与此刻亮着的对不上就是过期的,没给分的不动,
/// 已经换了歌的照样改那一行。
#[test]
fn a_fresh_score_reaches_the_list_and_a_stale_one_does_not()
{
    let ui = window();
    let player = ui.global::<Player>();
    let told = std::rc::Rc::new(std::cell::RefCell::new(
        Vec::new(),
    ));
    let heard = told.clone();
    player.on_affinity_changed(
        move |id, verdict, score| {
            heard.borrow_mut().push((
                id.to_string(),
                verdict,
                score,
            ));
        },
    );
    player.set_now_id("1".into());
    player.set_now_feedback(2);
    let answer = |id: &str, verdict, score| {
        show_score(&ui, id, verdict, score);
    };

    answer("1", Some(1), Some(400));
    answer("1", Some(2), None);
    assert!(told.borrow().is_empty());

    answer("1", Some(2), Some(900));
    answer("0", None, Some(-30));
    assert_eq!(
        *told.borrow(),
        [
            ("1".to_owned(), 2, 900),
            ("0".to_owned(), 0, -30)
        ]
    );
}
