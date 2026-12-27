//! 波形那一排:点哪跳哪、拖的时候手指说了算、松手才跳;网点只在尺寸与数据变了时重画。

use std::cell::RefCell;
use std::rc::Rc;

use slint::platform::{PointerEventButton, WindowEvent};
use slint::{LogicalPosition, Model as _, ModelRc};
use testing::ElementHandle;

use super::*;

/// 每次松手交出去的位置。
fn seeks(ui: &MainWindow) -> Rc<RefCell<Vec<f32>>> {
    let asked = Rc::new(RefCell::new(Vec::new()));
    let log = asked.clone();
    ui.global::<Player>()
        .on_seek(move |at| log.borrow_mut().push(at));
    asked
}

fn track(ui: &MainWindow) -> ElementHandle {
    crate::element(ui, "PlayerBar::track")
}

/// 波形上从左数 `along` 成、从拖动区顶上往下 `down` 成处的一点。
fn spot(
    ui: &MainWindow,
    along: f32,
    down: f32,
) -> LogicalPosition {
    let groove = crate::element(ui, "ProgressBar::groove");
    let track = track(ui);
    LogicalPosition::new(
        groove.absolute_position().x
            + groove.size().width * along,
        track.absolute_position().y
            + track.size().height * down,
    )
}

fn press(ui: &MainWindow, position: LogicalPosition) {
    ui.window().dispatch_event(WindowEvent::PointerMoved {
        position,
    });
    ui.window().dispatch_event(
        WindowEvent::PointerPressed {
            position,
            button: PointerEventButton::Left,
        },
    );
}

fn drag(ui: &MainWindow, position: LogicalPosition) {
    ui.window().dispatch_event(WindowEvent::PointerMoved {
        position,
    });
}

fn release(ui: &MainWindow, position: LogicalPosition) {
    ui.window().dispatch_event(
        WindowEvent::PointerReleased {
            position,
            button: PointerEventButton::Left,
        },
    );
}

/// 亮着的那截占整排的几成:没放到的那截从哪里起。
fn shown(ui: &MainWindow) -> f32 {
    let groove = crate::element(ui, "ProgressBar::groove");
    let rest = crate::element(ui, "ProgressBar::rest");
    (rest.absolute_position().x
        - groove.absolute_position().x)
        / groove.size().width
}

#[track_caller]
fn assert_close(got: f32, expected: f32, slack: f32) {
    assert!(
        (got - expected).abs() <= slack,
        "是 {got},该是 {expected}"
    );
}

/// 点哪跳哪,宽窄两种版式都是;画出来的网点上下沿以外也点得到。
#[test]
fn a_click_seeks_to_where_it_lands() {
    let ui = playing_app();
    let asked = seeks(&ui);
    for width in [1440.0, 420.0] {
        resize(&ui, width);
        let groove =
            crate::element(&ui, "ProgressBar::groove");
        assert!(
            track(&ui).size().height
                >= groove.size().height + 6.0,
            "拖动区没有比网点高"
        );
        for (along, down) in
            [(0.25, 0.5), (0.8, 0.02), (0.5, 0.98)]
        {
            let at = spot(&ui, along, down);
            press(&ui, at);
            release(&ui, at);
            let got = asked.borrow_mut().pop();
            assert_close(
                got.expect("点了该跳"),
                along,
                0.002,
            );
            assert!(asked.borrow().is_empty());
        }
    }
}

/// 拖的时候交界跟着手指走,每秒推来的位置拽不动它;松手才跳,只跳一次。
#[test]
fn a_drag_follows_the_finger_and_seeks_once_on_release() {
    let ui = playing_at(1440.0);
    let asked = seeks(&ui);
    ui.global::<Player>().set_progress_ratio(0.1);
    // 交界停在两列之间:至多差半列
    let column = 0.5 / 180.0;
    assert_close(shown(&ui), 0.1, column);

    press(&ui, spot(&ui, 0.2, 0.5));
    for along in [0.3, 0.55, 0.7] {
        drag(&ui, spot(&ui, along, 0.5));
        assert_close(shown(&ui), along, column);
        ui.global::<Player>().set_progress_ratio(0.11);
        assert_close(shown(&ui), along, column);
    }
    assert!(asked.borrow().is_empty(), "没松手就跳了");

    // 拖出窗口外也夹在曲子里
    drag(&ui, spot(&ui, 1.5, 0.5));
    assert_close(shown(&ui), 1.0, 0.0001);
    release(&ui, spot(&ui, 0.7, 0.5));
    assert_eq!(asked.borrow().len(), 1);
    assert_close(asked.borrow()[0], 0.7, 0.002);
    assert_close(shown(&ui), 0.11, column);
}

/// 指过来才有那根竖线,就在指针底下;挪开就没了。
#[test]
fn hovering_points_at_where_a_click_would_land() {
    let ui = playing_at(1440.0);
    let line = "ProgressBar::pointer-line";
    assert!(!present(&ui, line));
    let at = spot(&ui, 0.6, 0.5);
    drag(&ui, at);
    let shown = crate::element(&ui, line);
    assert_close(
        shown.absolute_position().x
            + shown.size().width / 2.0,
        at.x,
        0.6,
    );
    drag(&ui, LogicalPosition::new(600.0, 200.0));
    assert!(!present(&ui, line));
}

/// 界面来要图时给的那几样。
#[derive(Debug, Clone, PartialEq)]
struct Asked {
    levels: Vec<f32>,
    columns: i32,
    rows: i32,
    cell: i32,
    played: bool,
    growth: f32,
}

/// 记下界面每次来要的图,不真画。放到一半,两张图都露着。
fn asks(ui: &MainWindow) -> Rc<RefCell<Vec<Asked>>> {
    ui.global::<Player>().set_progress_ratio(0.5);
    let asked = Rc::new(RefCell::new(Vec::new()));
    let log = asked.clone();
    ui.global::<ui::Waveform>().on_dots(
        move |levels,
              columns,
              rows,
              cell,
              played,
              growth| {
            log.borrow_mut().push(Asked {
                levels: levels.iter().collect(),
                columns,
                rows,
                cell,
                played,
                growth,
            });
            let side = |cells: i32| (cells * cell) as u32;
            slint::Image::from_rgba8(
                slint::SharedPixelBuffer::new(
                    side(columns),
                    side(rows),
                ),
            )
        },
    );
    asked
}

/// 摆在条上的两张图,各多大。
fn pictures(ui: &MainWindow) -> [(f32, f32); 2] {
    ["played", "ahead"].map(|which| {
        let size = crate::element(
            ui,
            &format!("ProgressBar::{which}-dots"),
        )
        .size();
        (size.width, size.height)
    })
}

/// 这一下界面来要了哪些图。绑定是惰性的,量一量那两张图,该重画的才来要。
fn redraw(
    ui: &MainWindow,
    asked: &RefCell<Vec<Asked>>,
) -> Vec<Asked> {
    asked.borrow_mut().clear();
    pictures(ui);
    asked.borrow().clone()
}

fn measured(ui: &MainWindow, track: &str, levels: &[f32]) {
    ui.global::<ui::Waveform>().set_measured(
        ui::SongLevels {
            track: track.into(),
            levels: ModelRc::from(levels),
        },
    );
}

/// 列数由宽度除以一格定,一格占整数个像素,整排正好是那么多格;放过与没放到的两张一样大。
#[test]
fn the_wave_is_as_many_whole_columns_as_fit() {
    let ui = playing_app();
    let asked = asks(&ui);
    for width in [420.0, 860.0, 1000.0, 1440.0] {
        resize(&ui, width);
        let drawn = redraw(&ui, &asked);
        assert_eq!(drawn.len(), 2, "{drawn:?}");
        assert!(drawn[0].played != drawn[1].played);
        let Asked {
            columns,
            rows,
            cell,
            ..
        } = drawn[0].clone();
        assert_eq!(
            (columns, rows, cell),
            (
                drawn[1].columns,
                drawn[1].rows,
                drawn[1].cell
            )
        );
        assert_eq!(rows % 2, 1, "正中该有一行");

        let groove =
            crate::element(&ui, "ProgressBar::groove");
        let track = track(&ui).size().width;
        let drawn = (columns * cell) as f32;
        let whole = (drawn, (rows * cell) as f32);
        assert_eq!(
            (groove.size().width, groove.size().height),
            whole
        );
        assert_eq!(pictures(&ui), [whole; 2]);
        assert!(
            drawn <= track && track - drawn < cell as f32,
            "宽 {track} 只画了 {drawn}"
        );
    }
}

/// 量好了从平的长起,四百毫秒长成;换了歌当场变回平的,上一首的响度不给新歌。
#[test]
fn the_wave_grows_for_the_song_it_was_measured_on() {
    let ui = playing_at(1000.0);
    let asked = asks(&ui);
    let song = [0.25, 1.0, 0.5];
    ui.global::<Player>().set_now_id("a".into());
    let flat = |drawn: &[Asked]| {
        drawn.iter().all(|asked| {
            asked.levels.is_empty() && asked.growth == 0.0
        })
    };
    let drawn = redraw(&ui, &asked);
    assert!(!drawn.is_empty() && flat(&drawn));

    // 别的歌的结果这时才到:不理
    measured(&ui, "z", &song);
    assert!(flat(&redraw(&ui, &asked)));

    measured(&ui, "a", &song);
    let begun = redraw(&ui, &asked);
    assert!(begun.iter().all(|asked| asked.levels == song));
    assert!(begun[0].growth < 0.1, "{begun:?}");
    settle(200);
    let halfway = redraw(&ui, &asked)[0].growth;
    assert!((0.1..1.0).contains(&halfway), "{halfway}");
    settle(250);
    assert_eq!(redraw(&ui, &asked)[0].growth, 1.0);

    // 长成之后只有进度在走:不再来要图,也没有动画要帧
    assert!(!ui.window().has_active_animations());
    for ratio in [0.2, 0.4, 0.9] {
        ui.global::<Player>().set_progress_ratio(ratio);
        assert_eq!(redraw(&ui, &asked), []);
    }

    ui.global::<Player>().set_now_id("b".into());
    let next = redraw(&ui, &asked);
    assert!(next.iter().all(|a| a.levels.is_empty()));
}

/// 动态效果关着:不长,直接换。
#[test]
fn without_motion_the_wave_just_appears() {
    let ui = playing_at(1000.0);
    ui.global::<Shell>().set_motion_on(false);
    let asked = asks(&ui);
    ui.global::<Player>().set_now_id("a".into());
    redraw(&ui, &asked);
    measured(&ui, "a", &[0.5, 1.0]);
    assert_eq!(redraw(&ui, &asked)[0].growth, 1.0);
}
