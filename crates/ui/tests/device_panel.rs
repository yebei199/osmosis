//! 在哪放:条上的音箱键、点开的面板,以及组变化时那条四秒的提示。

use std::{
    cell::{OnceCell, RefCell},
    rc::Rc,
    time::Duration,
};

use i_slint_backend_testing as testing;
use similar_asserts::assert_eq;
use slint::platform::{PointerEventButton, WindowEvent};
use slint::{ComponentHandle, ModelRc, VecModel};
use ui::{
    DeviceRow, MainWindow, Player, Session, Shell,
    SoundPlace, Theme,
};

/// 宽窄两种版式各量一遍。
const WIDTHS: [f32; 2] = [420.0, 1000.0];

fn device(id: &str, member: bool) -> DeviceRow {
    DeviceRow {
        id: id.into(),
        name: id.into(),
        member,
        ..Default::default()
    }
}

thread_local! {
    /// 后端一条线程只能装一次,而这里一条测试会开几个窗口。
    static BACKEND: OnceCell<()> = const { OnceCell::new() };
}

/// 登录、有歌、名册上有两台别的设备。
fn window(width: f32) -> MainWindow {
    BACKEND.with(|ready| {
        ready.get_or_init(testing::init_no_event_loop);
    });
    let ui = MainWindow::new().expect("建不出主窗口");
    ui.window()
        .set_size(slint::LogicalSize::new(width, 800.0));
    ui.global::<Shell>().set_compact(width < 600.0);
    ui.global::<Session>().set_logged_in(true);
    ui.global::<Player>().set_has_track(true);
    show(
        &ui,
        vec![device("pc1", true), device("pc2", false)],
    );
    advance(0);
    ui
}

fn show(ui: &MainWindow, devices: Vec<DeviceRow>) {
    ui.global::<Shell>()
        .set_devices(ModelRc::new(VecModel::from(devices)));
}

/// 按组件id找真实元素，缺失直接失败。
fn element(
    ui: &MainWindow,
    id: &str,
) -> testing::ElementHandle {
    advance(0);
    testing::ElementHandle::find_by_element_id(ui, id)
        .next()
        .unwrap_or_else(|| panic!("找不到 {id}"))
}

/// 可见树决定当前形态，隐藏的旧元素不能冒充胶囊。
fn present(ui: &MainWindow, id: &str) -> bool {
    advance(0);
    testing::ElementHandle::find_by_element_id(ui, id)
        .next()
        .is_some()
}

/// 推模拟时钟，Timer和过渡动画仍由真实Slint执行。
fn advance(milliseconds: u64) {
    testing::mock_elapsed_time(Duration::from_millis(
        milliseconds,
    ));
}

/// 原生指针事件走命中测试，不能绕过覆层。
fn click(
    ui: &MainWindow,
    position: slint::LogicalPosition,
) {
    ui.window().dispatch_event(WindowEvent::PointerMoved {
        position,
    });
    ui.window().dispatch_event(
        WindowEvent::PointerPressed {
            position,
            button: PointerEventButton::Left,
        },
    );
    ui.window().dispatch_event(
        WindowEvent::PointerReleased {
            position,
            button: PointerEventButton::Left,
        },
    );
}

/// 点击元素中心，坐标从本轮真实布局读取。
fn click_element(
    ui: &MainWindow,
    handle: &testing::ElementHandle,
) {
    let p = handle.absolute_position();
    let size = handle.size();
    click(
        ui,
        slint::LogicalPosition::new(
            p.x + size.width / 2.0,
            p.y + size.height / 2.0,
        ),
    );
}

fn labelled(
    ui: &MainWindow,
    label: &str,
) -> Option<testing::ElementHandle> {
    testing::ElementHandle::find_by_accessible_label(
        ui, label,
    )
    .next()
}

/// 条上的音箱键。面板的标题与它同名,所以按 id 找。
fn key(ui: &MainWindow) -> testing::ElementHandle {
    element(ui, "DeviceKey::touch")
}

/// 真按一下音箱键,打开面板。
fn open(ui: &MainWindow) {
    click_element(ui, &key(ui));
    advance(0);
    assert!(present(ui, "PlayerBar::device-panel"));
}

const STRIP: &str = "MainWindow::group-strip";

/// 键在两种版式里都点得到;再点一下、点面板外都收起,点面板里的空白不收。
#[test]
fn the_key_opens_the_panel_and_a_click_outside_closes_it() {
    for width in WIDTHS {
        let ui = window(width);
        open(&ui);
        let panel = element(&ui, "PlayerBar::device-panel");
        let at = panel.absolute_position();
        let size = panel.size();
        let bar = element(&ui, "PlayerBar::capsule");
        assert!(at.x >= 0.0 && at.x + size.width <= width);
        assert!(
            at.y >= 0.0
                && at.y + size.height
                    <= bar.absolute_position().y,
            "面板该整个浮在条上方"
        );

        click(
            &ui,
            slint::LogicalPosition::new(
                at.x + 20.0,
                at.y + 20.0,
            ),
        );
        assert!(present(&ui, "PlayerBar::device-panel"));
        click(
            &ui,
            slint::LogicalPosition::new(
                width / 2.0,
                at.y / 2.0,
            ),
        );
        assert!(!present(&ui, "PlayerBar::device-panel"));

        open(&ui);
        click_element(&ui, &key(&ui));
        assert!(!present(&ui, "PlayerBar::device-panel"));
    }
}

/// 面板与抽屉共用条上方那块地方:开一个就收另一个。
#[test]
fn the_panel_and_the_drawer_take_turns() {
    let ui = window(1000.0);
    open(&ui);
    labelled(&ui, "更多")
        .unwrap()
        .invoke_accessible_default_action();
    advance(0);
    assert!(present(&ui, "PlayerBar::drawer"));
    assert!(!present(&ui, "PlayerBar::device-panel"));

    key(&ui).invoke_accessible_default_action();
    advance(0);
    assert!(!present(&ui, "PlayerBar::drawer"));
    assert!(present(&ui, "PlayerBar::device-panel"));
}

/// 点名字是换过去,点右边的圆是一起放,各走各的,真指针分得开。
#[test]
fn the_name_moves_the_sound_and_the_circle_adds_to_it() {
    for width in WIDTHS {
        let ui = window(width);
        let asked = Rc::new(RefCell::new(Vec::new()));
        let sink = asked.clone();
        ui.global::<Shell>().on_set_output(move |id| {
            sink.borrow_mut().push(format!("only {id}"))
        });
        let sink = asked.clone();
        ui.global::<Shell>().on_toggle_member(move |id| {
            sink.borrow_mut().push(format!("toggle {id}"))
        });
        open(&ui);

        let row = labelled(&ui, "输出到 pc2").unwrap();
        let at = row.absolute_position();
        click(
            &ui,
            slint::LogicalPosition::new(
                at.x + 40.0,
                at.y + row.size().height / 2.0,
            ),
        );
        for circle in ["加入 pc2", "移出 pc1", "移出 本机"]
        {
            let circle = labelled(&ui, circle).unwrap();
            assert!(
                circle.size().width >= 44.0
                    && circle.size().height >= 44.0
            );
            click_element(&ui, &circle);
        }

        assert_eq!(
            *asked.borrow(),
            [
                "only pc2",
                "toggle pc2",
                "toggle pc1",
                "toggle "
            ]
        );
    }
}

/// 每台自己那一行说自己的事:出不了声的原因、在不在响;暂停着不说「正在出声」。
#[test]
fn each_row_says_what_is_going_on_with_that_device() {
    let ui = window(1000.0);
    show(
        &ui,
        vec![
            DeviceRow {
                note: "取不到媒体: 403".into(),
                faulty: true,
                ..device("pc1", true)
            },
            device("pc2", false),
        ],
    );
    ui.global::<Player>().set_is_playing(true);
    open(&ui);
    assert!(labelled(&ui, "取不到媒体: 403").is_some());
    assert!(labelled(&ui, "在线").is_some());
    assert!(labelled(&ui, "正在出声").is_some(), "本机");

    ui.global::<Player>().set_is_playing(false);
    advance(0);
    assert!(labelled(&ui, "正在出声").is_none());
    assert!(labelled(&ui, "在这里放").is_some());
}

/// 组里给「退出」,别人在放时给「加入」,独奏时两样都没有;按下去各发各的,面板收起。
#[test]
fn the_foot_joins_or_leaves_the_group() {
    let ui = window(420.0);
    open(&ui);
    assert!(labelled(&ui, "退出组").is_none());
    assert!(labelled(&ui, "加入播放组").is_none());

    for (joinable, label, sent) in [
        (false, "退出组", "leave"),
        (true, "加入播放组", "join"),
    ] {
        let ui = window(420.0);
        let asked = Rc::new(RefCell::new(Vec::new()));
        let sink = asked.clone();
        ui.global::<Shell>().on_join_group(move || {
            sink.borrow_mut().push("join")
        });
        let sink = asked.clone();
        ui.global::<Shell>().on_leave_group(move || {
            sink.borrow_mut().push("leave")
        });
        enter(&ui, joinable);
        advance(4000);
        advance(200);
        open(&ui);
        click_element(&ui, &labelled(&ui, label).unwrap());
        assert_eq!(*asked.borrow(), [sent]);
        advance(0);
        assert!(!present(&ui, "PlayerBar::device-panel"));
    }
}

/// 设备多到放不下时面板不再长高,留在窗口里滚。
#[test]
fn many_devices_scroll_inside_the_panel() {
    let ui = window(420.0);
    let many = |count: usize| {
        (0..count)
            .map(|i| device(&format!("d{i}"), false))
            .collect::<Vec<_>>()
    };
    show(&ui, many(4));
    open(&ui);
    let height = || {
        element(&ui, "PlayerBar::device-panel")
            .size()
            .height
    };
    let full = height();
    show(&ui, many(12));
    advance(0);
    assert_eq!(height(), full);
    show(&ui, Vec::new());
    advance(0);
    assert!(height() < full);
    assert!(labelled(&ui, "没有其他设备在线").is_some());
}

/// 宽条写得下字才写;窄的只剩图标。字长字短都不挪右边那颗抽屉键。
#[test]
fn the_key_spells_out_the_place_only_where_it_fits() {
    let ui = window(1440.0);
    let more = |ui: &MainWindow| {
        labelled(ui, "更多").unwrap().absolute_position().x
    };
    let place = |ui: &MainWindow, place, label: &str| {
        ui.global::<Shell>().set_sound_place(place);
        ui.global::<Shell>().set_sound_label(label.into());
        advance(0);
        key(ui).size().width
    };
    let edge = more(&ui);
    let plain = place(&ui, SoundPlace::Here, "");
    let named =
        place(&ui, SoundPlace::Elsewhere, "客厅的播放器");
    assert!(named > plain);
    assert_eq!(more(&ui), edge);

    let ui = window(420.0);
    let plain = place(&ui, SoundPlace::Here, "");
    let named =
        place(&ui, SoundPlace::Elsewhere, "客厅的播放器");
    assert_eq!(named, plain);
    assert!(named >= 44.0);
}

/// 别的设备在放时键上亮一颗点,别的时候没有。
#[test]
fn an_invitation_shows_as_a_dot() {
    let ui = window(1000.0);
    let dot = "DeviceKey::invite-dot";
    assert!(!present(&ui, dot));
    ui.global::<Shell>()
        .set_sound_place(SoundPlace::Invited);
    assert!(present(&ui, dot));
}

/// 摆进一个组。
fn enter(ui: &MainWindow, joinable: bool) {
    ui.global::<Shell>().set_group_joinable(joinable);
    ui.global::<Shell>().set_group_banner(
        if joinable {
            "组里正在播放: x"
        } else {
            "与 pc1 一起播放"
        }
        .into(),
    );
    advance(0);
}

/// 组变了给四秒的提示,收起后页面回到原位;同样的话再来一遍不重新计时。
#[test]
fn a_group_change_shows_a_notice_for_four_seconds() {
    for width in WIDTHS {
        let ui = window(width);
        let page = element(&ui, "MainWindow::page-stack");
        let baseline = page.absolute_position().y;
        enter(&ui, false);
        assert!(page.absolute_position().y > baseline);
        advance(3000);
        ui.global::<Shell>()
            .set_group_banner("与 pc1 一起播放".into());
        advance(900);
        assert!(present(&ui, STRIP));
        advance(100);
        advance(200);
        assert!(!present(&ui, STRIP));
        assert_eq!(page.absolute_position().y, baseline);

        ui.global::<Shell>()
            .set_group_banner("正在遥控 pc1".into());
        assert!(present(&ui, STRIP));
        ui.global::<Shell>().set_group_banner("".into());
        advance(200);
        assert!(!present(&ui, STRIP));
    }
}

/// 还没放过歌就没有条、没有音箱键:「加入」只有这条提示给得了,它不自己收;
/// 一有歌就照常四秒收起。
#[test]
fn an_invitation_stays_while_there_is_no_bar() {
    let ui = window(420.0);
    ui.global::<Player>().set_has_track(false);
    enter(&ui, true);
    advance(20_000);
    assert!(present(&ui, STRIP));
    assert!(labelled(&ui, "加入播放组").is_some());

    ui.global::<Player>().set_has_track(true);
    advance(0);
    advance(4000);
    advance(200);
    assert!(!present(&ui, STRIP));
}

/// 提示上的键正按着时不收走,松手后再给四秒。
#[test]
fn a_pressed_notice_action_survives_the_deadline() {
    let ui = window(420.0);
    enter(&ui, false);
    let action =
        labelled(&ui, "退出").expect("提示上有退出");
    let (at, size) =
        (action.absolute_position(), action.size());
    let position = slint::LogicalPosition::new(
        at.x + size.width / 2.0,
        at.y + size.height / 2.0,
    );
    let button = PointerEventButton::Left;
    let win = ui.window();
    win.dispatch_event(WindowEvent::PointerMoved {
        position,
    });
    win.dispatch_event(WindowEvent::PointerPressed {
        position,
        button,
    });
    advance(0);
    advance(5000);
    assert!(present(&ui, STRIP));
    win.dispatch_event(WindowEvent::PointerReleased {
        position,
        button,
    });
    advance(0);
    advance(3900);
    assert!(present(&ui, STRIP));
    advance(100);
    advance(200);
    assert!(!present(&ui, STRIP));
}

/// 面板在深浅两种主题下都是条那一套深色,打得开。
#[test]
fn the_panel_opens_in_both_themes() {
    for dark in [false, true] {
        let ui = window(420.0);
        ui.global::<Theme>().set_dark(dark);
        open(&ui);
    }
}
