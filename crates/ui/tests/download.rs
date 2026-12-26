//! 下载的两个界面事实:长按菜单出不出现,以及进度那条带子出不出现。
//!
//! Rust 侧的纯函数证明的是**该说哪句话**(`music::download` 里那几条),
//! `.slint` 里那两个 `if` 决定的是**用户到底看不看得见** —— 后者写错的话,
//! 前面整条链路一路正确,而屏幕上什么都没有(与横幅同一条理由,见 banner.rs)。

use i_slint_backend_testing as testing;
use slint::ComponentHandle as _;
use ui::Library;
use ui::MainWindow;
use ui::Shell;

/// 当前树里的长按菜单。`None` = 它压根不在。
fn menu(ui: &MainWindow) -> Option<testing::ElementHandle> {
    testing::ElementHandle::find_by_element_id(
        ui,
        "MainWindow::track-menu",
    )
    .next()
}

/// 菜单里那颗下载键,按无障碍标签找 —— 无头后端只认得动作,点不了裸 TouchArea。
fn download_button(
    ui: &MainWindow,
) -> Option<testing::ElementHandle> {
    // 播放抽屉也有同名按钮，只操作此次打开的曲目菜单。
    menu(ui)?
        .query_descendants()
        .match_predicate(|item| {
            item.accessible_role()
                == Some(testing::AccessibleRole::Button)
                && item.accessible_label().as_deref()
                    == Some("下载")
        })
        .find_first()
}

/// 菜单**按住了才出现,收了就消失**。
///
/// 两个方向都要钉:只钉"出现"的话,一个永远挡在界面上的菜单照样通过 ——
/// 而它铺满整块、底下什么都点不动。
#[test]
fn the_track_menu_shows_up_only_for_a_track() {
    testing::init_no_event_loop();
    let ui = MainWindow::new().expect("建不出主窗口");

    assert!(
        menu(&ui).is_none(),
        "没按住任何一行,菜单不该在树里"
    );

    ui.global::<Library>()
        .set_track_menu_id("1375305989".into());
    ui.global::<Library>()
        .set_track_menu_title("残響散歌".into());
    assert!(menu(&ui).is_some(), "按住了某一行,菜单该出现");

    ui.global::<Library>()
        .set_track_menu_id(slint::SharedString::new());
    assert!(
        menu(&ui).is_none(),
        "点别处之后菜单该收掉,否则界面就此卡住"
    );
}

/// 点下载:回调带着**那一行的 id**,并且菜单自己收掉。
///
/// id 传错的现象是下回来一首别的歌,而文件名还是对的 —— 没有任何一步会报错。
#[test]
fn the_download_button_reports_the_track_it_was_opened_for()
{
    testing::init_no_event_loop();
    let ui = MainWindow::new().expect("建不出主窗口");

    let asked =
        std::rc::Rc::new(std::cell::RefCell::new(None));
    let sink = asked.clone();
    ui.global::<Library>().on_download_track(move |id| {
        *sink.borrow_mut() = Some(id.to_string());
    });

    ui.global::<Library>()
        .set_track_menu_id("1375305989".into());
    ui.global::<Library>()
        .set_track_menu_title("残響散歌".into());

    download_button(&ui)
        .expect(
            "菜单里没有下载键 —— 读屏念不出的键等于没有",
        )
        .invoke_accessible_default_action();

    assert_eq!(
        asked.borrow().as_deref(),
        Some("1375305989"),
        "回调没带上按住的那一行"
    );
    assert!(
        menu(&ui).is_none(),
        "点完该收掉 —— 否则用户会对着菜单再点一次"
    );
}

/// 进度那条带子同样是**有话说才出现**。
///
/// 它是投影不是一次性提示:下载结束时由 Rust 清空(见 ui/src/music/download.rs),
/// 没有计时器会来替它收。
#[test]
fn the_progress_strip_follows_the_download_text() {
    testing::init_no_event_loop();
    let ui = MainWindow::new().expect("建不出主窗口");

    let strip = || {
        testing::ElementHandle::find_by_element_id(
            &ui,
            "MainWindow::download-strip",
        )
        .next()
    };

    assert!(
        strip().is_none(),
        "没有下载在进行,带子不该在树里"
    );

    ui.global::<Shell>()
        .set_download_text("下载中 42%".into());
    assert!(
        strip().is_some(),
        "下载起来了,带子该出现 —— 进度算对而看不见等于没算"
    );

    ui.global::<Shell>()
        .set_download_text(slint::SharedString::new());
    assert!(strip().is_none(), "下载结束,带子该收掉");
}

// ── 已下载页空着的两种原因 ──

fn downloads_page() -> MainWindow {
    let ui = crate::signed_in(false);
    ui.window()
        .set_size(slint::LogicalSize::new(1200.0, 800.0));
    ui.global::<Shell>().set_destination(5);
    ui
}

/// 已下载页此刻空着的样子:没下载过,还是搜索没搜到。
fn blanks(ui: &MainWindow) -> [bool; 2] {
    ["no-downloads", "no-match"].map(|id| {
        crate::present(
            ui,
            &format!("DownloadManager::{id}"),
        )
    })
}

/// 一首都没下载过:说清从哪下载,也不摆「已选择 0 首」。有歌、只是没搜到,是另一句话。
#[test]
fn an_empty_download_page_says_which_kind_of_empty() {
    let ui = downloads_page();
    let downloads = ui.global::<ui::Downloads>();
    assert_eq!(blanks(&ui), [true, false]);
    assert!(!crate::present(
        &ui,
        "DownloadManager::selection-row"
    ));

    // 总数算的是整份目录,搜索不改它
    downloads.set_totals(slint::ModelRc::new(
        slint::VecModel::from(vec![ui::PosterStat {
            value: "2".into(),
            unit: "首".into(),
        }]),
    ));
    assert_eq!(blanks(&ui), [false, true]);
    assert!(crate::present(
        &ui,
        "DownloadManager::selection-row"
    ));

    downloads.set_rows(slint::ModelRc::new(
        slint::VecModel::from(vec![
            ui::DownloadRow::default(),
        ]),
    ));
    assert_eq!(blanks(&ui), [false, false]);
}

/// 没授权、目录打不开时没有读到,不说成「还没有下载过」。
#[test]
fn an_unreadable_folder_is_not_called_empty() {
    let ui = downloads_page();
    ui.global::<ui::Downloads>()
        .set_note("无法读取已下载歌曲: 没有权限".into());
    let title = |text: &str| {
        testing::ElementHandle::find_by_accessible_label(
            &ui, text,
        )
        .next()
        .is_some()
    };
    assert!(title("没有读到已下载的歌"));
    assert!(!title("还没有下载过歌"));
}
