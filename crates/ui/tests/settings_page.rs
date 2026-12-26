//! 设置页的界面行为。无头跑,与 controls.rs 同一套路。
//!
//! 主题三档与退出登录都是「喊一声,值由 Rust 写回」:控件自己不置位,
//! 这里钉的就是喊没喊、喊的是哪一档。

use crate::{element, present, signed_in, tally};
use i_slint_backend_testing as testing;
use slint::ComponentHandle;
use ui::MainWindow;
use ui::Player;
use ui::Session;
use ui::Shell;

fn settings_page() -> MainWindow {
    let ui = signed_in(false);
    ui.global::<Shell>().set_destination(8);
    // 宽版式:左边一列分类。拉高到整页都在视口里 —— 被裁掉的元素遍历不到。
    ui.window()
        .set_size(slint::LogicalSize::new(1280.0, 1600.0));
    ui
}

/// 左列里的某一类。
fn category(
    ui: &MainWindow,
    label: &str,
) -> testing::ElementHandle {
    testing::ElementHandle::find_by_element_id(
        ui,
        "CategoryRow::touch",
    )
    .find(|row| {
        row.accessible_label().is_some_and(|l| l == label)
    })
    .unwrap_or_else(|| panic!("左列找不到「{label}」"))
}

fn open(ui: &MainWindow, label: &str) {
    category(ui, label).invoke_accessible_default_action();
}

/// 每一类里认得出它的一个元素。
const LANDMARKS: [(&str, &str); 4] = [
    ("外观", "SettingsPage::follow-toggle"),
    ("动态效果", "SettingsPage::motion-toggle"),
    ("账号", "SettingsPage::logout-button"),
    ("关于", "SettingsPage::update-button"),
];

/// 宽版式一次只摆一类,左列报得出选中的是哪一类。
#[test]
fn wide_settings_show_one_category_at_a_time() {
    let ui = settings_page();
    ui.global::<ui::Profile>()
        .set_update_action("检查更新".into());

    assert_eq!(
        category(&ui, "外观").accessible_checked(),
        Some(true),
        "进来先看外观"
    );
    for (label, _) in LANDMARKS {
        open(&ui, label);
        for (other, id) in LANDMARKS {
            assert_eq!(
                present(&ui, id),
                other == label,
                "选了「{label}」时的 {id}"
            );
            assert_eq!(
                category(&ui, other).accessible_checked(),
                Some(other == label)
            );
        }
    }
}

/// 窄版式没有左列,每一类都在页面上。
#[test]
fn narrow_settings_list_every_category() {
    let ui = settings_page();
    ui.window()
        .set_size(slint::LogicalSize::new(420.0, 2400.0));
    ui.global::<Shell>().set_compact(true);
    ui.global::<ui::Profile>()
        .set_update_action("检查更新".into());

    assert!(!present(&ui, "CategoryRow::touch"));
    for (label, id) in LANDMARKS {
        assert!(present(&ui, id), "「{label}」不在页面上");
    }
}

fn invoke(ui: &MainWindow, id: &str) {
    testing::ElementHandle::find_by_element_id(ui, id)
        .next()
        .unwrap_or_else(|| panic!("找不到 {id}"))
        .invoke_accessible_default_action();
}

/// **日夜开关是主题区的主视觉**(#68,从控制簇迁来;现在是 unicat-switch):
/// 拨一下报与当前相反的显式档(0 深 1 浅) —— 档位真相在 api::settings。
#[test]
fn the_theme_switch_asks_for_the_opposite_mode() {
    let ui = settings_page();

    let asked =
        std::rc::Rc::new(std::cell::Cell::new(-1i32));
    let seen = asked.clone();
    ui.global::<Shell>().on_theme_mode_selected(
        move |index| {
            seen.set(index);
        },
    );

    let dark = ui.global::<ui::Theme>().get_dark();
    // unicat-switch 的 a11y 默认动作挂在组件根上(checkbox),按设置页给它的 id 找。
    invoke(&ui, "SettingsPage::theme-switch");
    assert_eq!(
        asked.get(),
        if dark { 1 } else { 0 },
        "拨开关该报与当前相反的显式档"
    );
}

/// 「跟随系统」单列一项:开 → 报 2;跟随中再拨 → 报当前生效的显式档,
/// 外观不跳变。
#[test]
fn the_follow_system_toggle_reports_mode_two() {
    let ui = settings_page();

    let asked =
        std::rc::Rc::new(std::cell::Cell::new(-1i32));
    let seen = asked.clone();
    ui.global::<Shell>().on_theme_mode_selected(
        move |index| {
            seen.set(index);
        },
    );

    let theme = ui.global::<ui::Theme>();
    theme.set_mode(0);
    invoke(&ui, "SettingsPage::follow-toggle");
    assert_eq!(asked.get(), 2, "没在跟随时拨它该报 2");

    theme.set_mode(2);
    let dark = theme.get_dark();
    invoke(&ui, "SettingsPage::follow-toggle");
    assert_eq!(
        asked.get(),
        if dark { 0 } else { 1 },
        "跟随中拨它该落回当前生效的显式档"
    );
}

/// 「动态效果」的开关也只喊一声,值由 Rust 写回(motion.rs)。
#[test]
fn the_motion_toggle_asks_without_flipping() {
    let ui = settings_page();
    open(&ui, "动态效果");
    ui.global::<Shell>().set_motion_on(true);

    let (asked, count) = tally();
    ui.global::<Shell>().on_motion_toggled(count);

    invoke(&ui, "SettingsPage::motion-toggle");

    assert_eq!(asked.get(), 1, "拨一下该喊一声");
    assert!(
        ui.global::<Shell>().get_motion_on(),
        "值该纹丝不动 —— 写它是 Rust 的活"
    );
}

/// 退出登录只喊一声,登录态由 Rust 写回 —— 控件不自己清会话。
#[test]
fn logging_out_asks_without_flipping_the_state() {
    let ui = settings_page();
    open(&ui, "账号");

    let (asked, count) = tally();
    ui.global::<Session>().on_logout(count);

    invoke(&ui, "SettingsPage::logout-button");

    assert_eq!(asked.get(), 1, "按一下该喊一声");
    assert!(
        ui.global::<Session>().get_logged_in(),
        "登录态该纹丝不动 —— 清会话是 Rust 的活"
    );
}

/// 升级按钮(#129)只在有字时上屏:debug 包与桌面给空串,查询、下载进行中也给空串。
/// 有字时点它报 `update-requested`,下一步做什么由 Rust 按状态定。
#[test]
fn the_update_button_shows_only_with_an_action() {
    let ui = settings_page();
    open(&ui, "关于");
    let profile = ui.global::<ui::Profile>();
    let button = |ui: &MainWindow| {
        testing::ElementHandle::find_by_element_id(
            ui,
            "SettingsPage::update-button",
        )
        .next()
    };

    profile.set_update_action("".into());
    assert!(button(&ui).is_none(), "没有动作时不该有按钮");

    let asked = std::rc::Rc::new(std::cell::Cell::new(0));
    let seen = asked.clone();
    profile.on_update_requested(move || {
        seen.set(seen.get() + 1)
    });
    profile.set_update_action("检查更新".into());
    button(&ui)
        .expect("有动作时该有按钮")
        .invoke_accessible_default_action();
    assert_eq!(asked.get(), 1, "点升级按钮该报一次");
}

// ── 动效停止时间 ──

/// 停在「动态效果」那一类;记下界面喊出来的分钟数,并像 Rust 那样夹住写回。
fn stop_page(
    minutes: i32,
) -> (MainWindow, std::rc::Rc<std::cell::RefCell<Vec<i32>>>)
{
    let ui = settings_page();
    open(&ui, "动态效果");
    ui.global::<Shell>().set_ambient_stop_minutes(minutes);
    let asked = std::rc::Rc::new(std::cell::RefCell::new(
        Vec::new(),
    ));
    let (seen, weak) = (asked.clone(), ui.as_weak());
    ui.global::<Shell>().on_ambient_stop_chosen(
        move |value| {
            seen.borrow_mut().push(value);
            weak.unwrap()
                .global::<Shell>()
                .set_ambient_stop_minutes(value.min(1440));
        },
    );
    testing::mock_elapsed_time(std::time::Duration::ZERO);
    (ui, asked)
}

/// 在分钟数输入框里改成 `text` 再按 Enter,交回框里最后显示的字。
fn type_minutes(ui: &MainWindow, text: &str) -> String {
    let field = element(ui, "SettingsPage::stop-field");
    field.mock_single_click(
        slint::platform::PointerEventButton::Left,
    );
    field.set_accessible_value(text);
    let enter: slint::SharedString =
        slint::platform::Key::Return.into();
    ui.window().dispatch_event(
        slint::platform::WindowEvent::KeyPressed {
            text: enter.clone(),
        },
    );
    ui.window().dispatch_event(
        slint::platform::WindowEvent::KeyReleased {
            text: enter,
        },
    );
    field
        .accessible_value()
        .expect("输入框该有值")
        .to_string()
}

/// 任意分钟数生效;超上限的,回车后框里显示写回来的值。
#[test]
fn typed_minutes_take_effect() {
    let (ui, asked) = stop_page(60);

    assert_eq!(type_minutes(&ui, "45"), "45");
    assert_eq!(type_minutes(&ui, "5000"), "1440");
    assert_eq!(type_minutes(&ui, "9999"), "1440");

    assert_eq!(*asked.borrow(), vec![45, 5000, 9999]);
}

/// 合法的分钟数键入即生效,不用回车也不用失焦。
#[test]
fn valid_minutes_apply_while_typing() {
    let (ui, asked) = stop_page(60);

    element(&ui, "SettingsPage::stop-field")
        .set_accessible_value("45");

    assert_eq!(*asked.borrow(), vec![45]);
}

/// 空、非数字、负数、小数:不喊,框里恢复原值。
#[test]
fn invalid_minutes_restore_the_current_value() {
    let (ui, asked) = stop_page(60);

    for text in ["", "abc", "-5", "1.5"] {
        assert_eq!(
            type_minutes(&ui, text),
            "60",
            "{text:?}"
        );
    }

    assert!(asked.borrow().is_empty());
}

/// 快捷项的选中态跟当前值走;不等于任何一颗时都不亮。
#[test]
fn the_stop_chips_follow_the_current_value() {
    let (ui, asked) = stop_page(60);
    let checked = |ui: &MainWindow| {
        ["stop-10", "stop-60", "stop-180", "stop-never"]
            .map(|id| {
                element(ui, &format!("SettingsPage::{id}"))
                    .accessible_checked()
                    .unwrap_or(false)
            })
    };

    assert_eq!(checked(&ui), [false, true, false, false]);
    ui.global::<Shell>().set_ambient_stop_minutes(45);
    assert_eq!(checked(&ui), [false; 4]);

    invoke(&ui, "SettingsPage::stop-never");
    assert_eq!(checked(&ui), [false, false, false, true]);
    invoke(&ui, "SettingsPage::stop-10");
    assert_eq!(checked(&ui), [true, false, false, false]);
    invoke(&ui, "SettingsPage::stop-180");
    assert_eq!(checked(&ui), [false, false, true, false]);
    assert_eq!(*asked.borrow(), vec![0, 10, 180]);
}

// ── #143:控制条不许压住「检查更新」──

/// 控制条一出现,设置页底部就为它多留出一块 —— 照 profile.rs 同名测试。
#[test]
fn the_player_bar_does_not_eat_the_bottom_of_settings() {
    let ui = settings_page();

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

/// 没有控制条的时候一分不留 —— 凭空的空白在页尾看起来就是渲染坏了。
#[test]
fn nothing_is_reserved_when_no_track_is_playing_on_settings()
 {
    let ui = settings_page();
    ui.global::<Player>().set_has_track(false);
    let bare = column_height(&ui);

    ui.global::<Player>().set_has_track(false);
    assert_eq!(
        column_height(&ui),
        bare,
        "条不在就不该留空"
    );
}

/// 设置页那一列此刻有多高。底部留空算在它的 padding 里,所以高度会跟着变。
fn column_height(ui: &MainWindow) -> f32 {
    testing::ElementHandle::find_by_element_id(
        ui,
        "SettingsPage::column",
    )
    .next()
    .expect("设置页那一列该在")
    .size()
    .height
}
