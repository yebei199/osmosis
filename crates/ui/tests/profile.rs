//! 个人主页的界面行为。无头跑,与 controls.rs 同一套路。
//!
//! 统计数字是 Rust 推的字符串,视觉断言不了;这里钉的是取数的时机与
//! 「没数不摆卡」。

use crate::{present, signed_in, tally};
use i_slint_backend_testing as testing;
use slint::ComponentHandle as _;
use ui::MainWindow;
use ui::Player;
use ui::Profile;
use ui::Shell;

/// 拉高到整页都在视口里:被裁掉的元素遍历不到。
fn window() -> MainWindow {
    let ui = signed_in(false);
    ui.window()
        .set_size(slint::LogicalSize::new(1280.0, 2000.0));
    ui
}

/// 进个人主页就喊 profile-shown:取不取、取几次的判断在 Rust 侧。
#[test]
fn entering_the_profile_asks_for_stats() {
    let ui = window();

    let (asked, count) = tally();
    ui.global::<Profile>().on_shown(count);

    ui.global::<Shell>().set_destination(7);
    // 无头下条件元素惰性实例化,init 在第一次元素查询时才触发;
    // 查一下页面里的任意元素,把实例化逼出来。
    let _ = present(&ui, "ProfilePage::stats-row");

    assert_eq!(asked.get(), 1, "进页该喊一声");
}

/// 统计没回来之前不摆卡:空数字的卡是摆设(docs/design.md 硬规则 8)。
#[test]
fn stat_cards_wait_for_the_data() {
    let ui = window();
    ui.global::<Shell>().set_destination(7);

    ui.global::<Profile>().set_loaded(false);
    assert!(!present(&ui, "ProfilePage::stats-row"));

    ui.global::<Profile>().set_loaded(true);
    assert!(present(&ui, "ProfilePage::stats-row"));
}

/// 还在取、没取到、一首都没听过,三种样子互不混;没取到时给得出重试。
#[test]
fn the_ranking_says_why_it_is_empty() {
    let ui = window();
    ui.global::<Shell>().set_destination(7);
    let profile = ui.global::<Profile>();
    let shown = |ui: &MainWindow| {
        ["stats-pending", "stats-failed", "no-plays"].map(
            |id| present(ui, &format!("ProfilePage::{id}")),
        )
    };
    let retry = |ui: &MainWindow| {
        testing::ElementHandle::find_by_accessible_label(
            ui, "重试",
        )
        .next()
    };

    assert_eq!(shown(&ui), [true, false, false]);
    assert!(retry(&ui).is_none());

    profile.set_error("查询失败".into());
    assert_eq!(shown(&ui), [false, true, false]);
    let (asked, count) = tally();
    profile.on_shown(count);
    retry(&ui)
        .expect("没取到该能重试")
        .invoke_accessible_default_action();
    assert_eq!(asked.get(), 1, "重试就是重新取一次");

    profile.set_error("".into());
    profile.set_loaded(true);
    assert_eq!(shown(&ui), [false, false, true]);

    profile.set_artists(slint::ModelRc::new(
        slint::VecModel::from(vec![ui::ArtistRankRow {
            name: "某人".into(),
            plays_text: "3 次".into(),
            ratio: 1.0,
        }]),
    ));
    assert_eq!(shown(&ui), [false; 3]);
}

/// 三张数字卡对读屏念得出说明、数字与单位。
#[test]
fn stat_cards_read_out_number_and_unit() {
    let ui = window();
    ui.global::<Shell>().set_destination(7);
    let profile = ui.global::<Profile>();
    profile.set_month_plays("128".into());
    profile.set_distinct_tracks("977".into());
    profile.set_streak_days("6".into());
    profile.set_loaded(true);

    for label in
        ["本月播放 128 次", "听过 977 首", "连续在听 6 天"]
    {
        assert!(
            testing::ElementHandle::find_by_accessible_label(
                &ui, label
            )
            .next()
            .is_some(),
            "找不到「{label}」"
        );
    }
}

/// 够宽时绑定与设备排在歌手榜右边,不够宽就排在下面。
#[test]
fn the_ranking_sits_beside_the_rest_only_when_wide() {
    let ui = window();
    ui.global::<Shell>().set_destination(7);
    let place = |ui: &MainWindow, id: &str| {
        let _ = present(ui, "ProfilePage::output-strip");
        testing::ElementHandle::find_by_element_id(ui, id)
            .next()
            .unwrap_or_else(|| panic!("找不到 {id}"))
            .absolute_position()
    };
    let pair = |ui: &MainWindow| {
        (
            place(ui, "ProfilePage::ranking"),
            place(ui, "ProfilePage::services"),
        )
    };

    let (ranking, services) = pair(&ui);
    assert!(services.x > ranking.x);
    assert_eq!(services.y, ranking.y);

    ui.window()
        .set_size(slint::LogicalSize::new(420.0, 2400.0));
    ui.global::<Shell>().set_compact(true);
    let (ranking, services) = pair(&ui);
    assert_eq!(services.x, ranking.x);
    assert!(services.y > ranking.y);
}

/// 网易云一节:没绑摆码,绑了摆昵称。
///
/// 两个方向都要钉。只钉「没绑摆码」的话,一个永远摆着码的页面照样通过 ——
/// 而那意味着绑好之后用户还在对着一张已经没用的码。
#[test]
fn the_netease_section_swaps_the_code_for_the_nickname() {
    let ui = window();
    ui.global::<Shell>().set_destination(7);
    ui.global::<Profile>().set_netease_qr(qr_image());

    assert!(
        present(&ui, "ProfilePage::netease-code"),
        "没绑的时候该摆出二维码"
    );
    assert!(
        !present(&ui, "ProfilePage::netease-name"),
        "没绑哪来的昵称"
    );

    ui.global::<Profile>().set_netease_bound(true);
    ui.global::<Profile>()
        .set_netease_nickname("某人".into());

    assert!(
        present(&ui, "ProfilePage::netease-name"),
        "绑上了该报昵称"
    );
    assert!(
        !present(&ui, "ProfilePage::netease-code"),
        "绑上了就别再摆码 —— 那张码已经没用了"
    );
}

/// 一张二维码大小的图(内容无所谓,只要宽不为 0)。
fn qr_image() -> slint::Image {
    slint::Image::from_rgba8(slint::SharedPixelBuffer::new(
        4, 4,
    ))
}

/// 没绑、码也还没取到(或取失败):不留 180px 的空方块(MEO-1878)。
#[test]
fn the_netease_section_leaves_no_hole_without_a_code() {
    let ui = window();
    ui.global::<Shell>().set_destination(7);

    assert!(
        !present(&ui, "ProfilePage::netease-code"),
        "没有码就别占一块空方块"
    );
}

/// 「解绑」真的接到了 Rust 那一侧。
///
/// 接空了的现象是按下去什么都不发生,而那与「请求发出去了但失败了」
/// 在屏幕上长得一模一样。
#[test]
fn the_unbind_button_reaches_rust() {
    let ui = window();
    ui.global::<Shell>().set_destination(7);
    ui.global::<Profile>().set_netease_bound(true);

    let (asked, count) = tally();
    ui.global::<Profile>().on_unbind_netease(count);

    testing::ElementHandle::find_by_accessible_label(
        &ui, "解绑",
    )
    .next()
    .expect("绑上了该有一颗解绑键")
    .invoke_accessible_default_action();

    assert_eq!(asked.get(), 1, "按一下该发一次解绑");
}

/// 没放过歌也能选输出设备。
///
/// 控制条挂在 `Player.has-track` 上,抽屉跟着它一起不存在 —— 冷启动时
/// 「点歌之前先选被控设备」这条产品规则在界面上无路可走(#102 之五)。
/// 个人主页那张名册卡因此摆同一个选择器。
#[test]
fn the_output_device_can_be_picked_without_a_track() {
    let ui = window();
    ui.global::<Player>().set_has_track(false);
    ui.global::<Shell>().set_destination(7);

    assert!(
        present(&ui, "ProfilePage::output-strip"),
        "没曲目时也得有一条选输出设备的路"
    );

    // 哨兵值:回调没被叫到时留在这里,否则空串与「选回本机」分不开。
    let picked = std::rc::Rc::new(std::cell::RefCell::new(
        "没点过".to_owned(),
    ));
    let sink = picked.clone();
    ui.global::<Shell>().on_set_output(move |id| {
        *sink.borrow_mut() = id.to_string();
    });

    testing::ElementHandle::find_by_accessible_label(
        &ui,
        "输出到 本机",
    )
    .next()
    .expect("本机那颗芯片该在")
    .invoke_accessible_default_action();

    assert_eq!(
        picked.borrow().as_str(),
        "",
        "点本机就是把输出选回本机,id 是空串"
    );
}

/// 设备多了换行,不画出卡外;芯片与旁边那颗小键的热区都有 44px。
#[test]
fn many_output_devices_wrap_inside_the_card() {
    let ui = window();
    ui.window()
        .set_size(slint::LogicalSize::new(1280.0, 800.0));
    ui.global::<Shell>().set_destination(7);
    let devices: Vec<ui::DeviceRow> = (0..6)
        .map(|i| ui::DeviceRow {
            id: i.to_string().into(),
            name: format!("客厅的播放器 {i}").into(),
            has_volume: i % 2 == 0,
            ..Default::default()
        })
        .collect();
    ui.global::<Shell>().set_devices(slint::ModelRc::new(
        slint::VecModel::from(devices),
    ));
    testing::mock_elapsed_time(std::time::Duration::ZERO);

    let strip =
        crate::element(&ui, "ProfilePage::output-strip");
    let edge =
        strip.absolute_position().x + strip.size().width;
    let mut tops = std::collections::BTreeSet::new();
    for id in ["OutputChip::touch", "MemberToggle::touch"] {
        let found: Vec<_> =
            testing::ElementHandle::find_by_element_id(
                &ui, id,
            )
            .collect();
        assert_eq!(found.len(), 7, "本机加六台:{id}");
        for hit in found {
            let (at, size) =
                (hit.absolute_position(), hit.size());
            assert!(
                at.x + size.width <= edge + 0.5,
                "{id} 右缘 {} 画出了 {edge}",
                at.x + size.width
            );
            assert!(
                size.width >= 44.0 && size.height >= 44.0,
                "{id} 的热区只有 {size:?}"
            );
            tops.insert(at.y as i32);
        }
    }
    assert!(tops.len() > 1, "六台该排不进一行");
}

// ── AC-8:输出芯片不许被控制条压住 ──

/// 控制条一出现,个人页底部就为它多留出一块。
///
/// 一列排时「输出设备」是这一页的最后一行,而那两颗芯片是**进遥控器模式的唯一入口**。
/// 不留空的话它们压在条底下:看得见、点不着,而 Flickable 也救不回来 ——
/// 可滚的余量比条身还矮时,那一段永远滚不出来。真机上为此只能绕道控制条的
/// 抽屉,而一首歌都没放过的时候连抽屉都不存在(#108 F-002)。
#[test]
fn the_player_bar_does_not_eat_the_bottom_of_the_profile() {
    let ui = window();
    ui.global::<Shell>().set_destination(7);
    ui.global::<Profile>().set_loaded(true);

    ui.global::<Player>().set_has_track(false);
    let without = column_height(&ui);

    ui.global::<Player>().set_has_track(true);
    let with = column_height(&ui);

    let reserved = with - without;
    assert!(
        reserved >= 72.0,
        "控制条 72px 高,底部至少要为它留这么多,实留 {reserved}"
    );
}

/// 留空还要盖住**条底到页面底那段间隙** —— 那一段同样压着内容。
///
/// 只按条身高度留的话,最后一行仍有一截在条下面。
#[test]
fn the_reserved_space_clears_the_gap_under_the_bar_too() {
    let ui = window();
    ui.global::<Shell>().set_destination(7);
    ui.global::<Profile>().set_loaded(true);

    ui.global::<Player>().set_has_track(false);
    let without = column_height(&ui);
    ui.global::<Player>().set_has_track(true);
    let reserved = column_height(&ui) - without;

    assert!(
        reserved > 72.0,
        "条底到页面底那段间隙也压着内容,留空要比条身高,实留 {reserved}"
    );
}

/// 没有控制条的时候一分不留 —— 凭空的空白在页尾看起来就是渲染坏了。
#[test]
fn nothing_is_reserved_when_no_track_is_playing() {
    let ui = window();
    ui.global::<Shell>().set_destination(7);
    ui.global::<Profile>().set_loaded(true);
    ui.global::<Player>().set_has_track(false);

    let bare = column_height(&ui);
    ui.global::<Player>().set_has_track(false);

    assert_eq!(
        column_height(&ui),
        bare,
        "条不在就不该留空"
    );
}

/// 个人页那一列此刻有多高。底部留空算在它的 padding 里,所以高度会跟着变。
fn column_height(ui: &MainWindow) -> f32 {
    // 查一次把条件元素逼出来 —— 无头下它们惰性实例化。
    let _ = present(ui, "ProfilePage::output-strip");
    testing::ElementHandle::find_by_element_id(
        ui,
        "ProfilePage::column",
    )
    .next()
    .expect("个人页那一列该在")
    .size()
    .height
}
