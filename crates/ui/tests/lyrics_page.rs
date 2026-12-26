//! 封面实物下播放页怎么分地方,与歌词栏怎么动(docs/adr/0046)。无头跑。化字的在 `words_page.rs`。
//!
//! 「现在唱到第几行」归 `app_core::current_line`,推送的去重归 `runtime::lyric_push`,各有自己的
//! 单测。这里钉的是界面这一半:封面与字谁也不盖谁,当前句停在那条线上,换句是滚过去的,
//! 翻看不碰播放、三秒后回来。封面画在 render3d 里,这里拿报给它的摆法(`Viz.placement`)当尺子。

use core::time::Duration;

use i_slint_backend_testing as testing;
use slint::platform::{
    Key, PointerEventButton, WindowEvent,
};
use slint::{
    ComponentHandle, LogicalPosition, ModelRc, VecModel,
};
use testing::ElementHandle;
use ui::{LyricRow, MainWindow, Player, Shell, Viz};

use crate::{element, playback_window, present};

pub(crate) const WIDE: [(f32, f32); 3] =
    [(1280.0, 800.0), (1000.0, 700.0), (640.0, 540.0)];
pub(crate) const NARROW: [(f32, f32); 3] =
    [(420.0, 900.0), (393.0, 852.0), (360.0, 640.0)];

/// 每一行的样子各不相同:短的、会折行的、带译文的,行高因此都不一样。
pub(crate) fn sheet(
    count: usize,
    translated: bool,
) -> Vec<LyricRow> {
    (0..count)
        .map(|index| LyricRow {
            text: match index % 3 {
                0 => format!("line {index}"),
                1 => format!(
                    "line {index} goes on and on until it \
                     has to wrap onto another line or two"
                ),
                _ => format!("line {index} in between"),
            }
            .into(),
            translation: if translated && index % 2 == 0 {
                format!("translation {index}").into()
            } else {
                Default::default()
            },
        })
        .collect()
}

pub(crate) fn put(
    ui: &MainWindow,
    rows: Vec<LyricRow>,
    current: i32,
) {
    let viz = ui.global::<Viz>();
    viz.set_lyric_has_translation(
        rows.iter().any(|row| !row.translation.is_empty()),
    );
    viz.set_lyric_rows(ModelRc::new(VecModel::from(rows)));
    viz.set_lyric_current(current);
}

fn handles(
    ui: &MainWindow,
    id: &str,
) -> Vec<ElementHandle> {
    ElementHandle::find_by_element_id(ui, id).collect()
}

/// 露在栏里的行:行号与原文那一块。
///
/// 元素树只交得出看得见的行,第几个因此不等于第几行,行号从字里认(见 [`sheet`])。
pub(crate) fn words(
    ui: &MainWindow,
) -> Vec<(usize, ElementHandle)> {
    handles(ui, "LyricsColumn::words")
        .into_iter()
        .map(|line| (number(&line), line))
        .collect()
}

/// 「line 12 …」「translation 12」→ 12。
fn number(of: &ElementHandle) -> usize {
    let text = of.accessible_label().expect("字该读得出来");
    text.split(' ')
        .nth(1)
        .and_then(|word| word.parse().ok())
        .unwrap_or_else(|| panic!("认不出行号:{text}"))
}

fn line(ui: &MainWindow, index: usize) -> ElementHandle {
    let shown = words(ui);
    let all: Vec<usize> =
        shown.iter().map(|(at, _)| *at).collect();
    shown
        .into_iter()
        .find(|(at, _)| *at == index)
        .unwrap_or_else(|| {
            panic!("第 {index} 行不在栏里,露着的是 {all:?}")
        })
        .1
}

/// 走 `ms` 毫秒。动画从第一次被读到那一刻起算,所以走之前先读一遍。
pub(crate) fn elapse(ui: &MainWindow, ms: u64) {
    testing::mock_elapsed_time(Duration::ZERO);
    for (_, line) in words(ui) {
        line.absolute_position();
        line.computed_opacity();
    }
    // 几份歌名同一时刻只露一份,看是哪种分法。
    for id in [
        "PlayPage::play-title",
        "PlayPage::solo-title",
        "PlayPage::single-title",
    ] {
        for title in handles(ui, id) {
            title.absolute_position();
        }
    }
    testing::mock_elapsed_time(Duration::from_millis(ms));
}

/// 等所有过渡走完。
pub(crate) fn settle(ui: &MainWindow) {
    for _ in 0..3 {
        elapse(ui, 700);
    }
}

/// 选了封面实物的播放页。
fn sleeve_window(
    (width, height): (f32, f32),
    compact: bool,
) -> MainWindow {
    let ui = playback_window(width, height, compact);
    ui.global::<Viz>().set_viz_effect(1);
    ui
}

/// 播放页展开、摆着一首唱到第 `current` 行的歌。
fn singing(
    size: (f32, f32),
    compact: bool,
    current: i32,
) -> MainWindow {
    let ui = sleeve_window(size, compact);
    ui.global::<Viz>().set_now_title("歌词测试曲".into());
    ui.global::<Viz>().set_now_artists("某人".into());
    put(&ui, sheet(40, false), current);
    settle(&ui);
    ui
}

/// 换窗口大小与版式。一个进程只能开一次测试平台,要试几种大小就在同一扇窗上换。
pub(crate) fn resize(
    ui: &MainWindow,
    (width, height): (f32, f32),
    compact: bool,
) {
    ui.window()
        .set_size(slint::LogicalSize::new(width, height));
    testing::mock_elapsed_time(Duration::ZERO);
    ui.global::<Shell>().set_compact(compact);
    settle(ui);
}

/// 换到第 `current` 行并等它滚到位。
fn sing(ui: &MainWindow, current: usize) {
    ui.global::<Viz>().set_lyric_current(
        i32::try_from(current).expect("行号不会这么大"),
    );
    settle(ui);
}

/// 这一行的中点在栏高的几分之几处。
fn resting_at(ui: &MainWindow, index: usize) -> f32 {
    let column = area_of(ui, "PlayPage::lyrics");
    (middle(&line(ui, index)) - column.top)
        / (column.bottom - column.top)
}

/// 一块矩形:左、上、右、下。
#[derive(Clone, Copy, Debug)]
pub(crate) struct Area {
    pub(crate) left: f32,
    pub(crate) top: f32,
    pub(crate) right: f32,
    pub(crate) bottom: f32,
}

pub(crate) fn area(of: &ElementHandle) -> Area {
    let at = of.absolute_position();
    let size = of.size();
    Area {
        left: at.x,
        top: at.y,
        right: at.x + size.width,
        bottom: at.y + size.height,
    }
}

pub(crate) fn area_of(ui: &MainWindow, id: &str) -> Area {
    area(&element(ui, id))
}

/// 封面此刻占着窗口的哪一块。边长以窗口高为单位。
pub(crate) fn cover(
    ui: &MainWindow,
    (w, h): (f32, f32),
) -> Area {
    let at = ui.global::<Viz>().get_placement();
    let half = at.side * h / 2.0;
    Area {
        left: at.x * w - half,
        top: at.y * h - half,
        right: at.x * w + half,
        bottom: at.y * h + half,
    }
}

/// 量到的位置算了缩放、大小没算,所以远处的行有两三个像素的出入。
fn middle(line: &ElementHandle) -> f32 {
    let at = area(line);
    (at.top + at.bottom) / 2.0
}

pub(crate) fn click(ui: &MainWindow, id: &str) {
    element(ui, id)
        .mock_single_click(PointerEventButton::Left);
}

/// 按一下返回(桌面的 Esc)。
pub(crate) fn press_back(ui: &MainWindow) {
    ui.window().dispatch_event(WindowEvent::KeyPressed {
        text: Key::Escape.into(),
    });
}

// ── 分地方 ────────────────────────────────────────────────────────

/// 歌名、歌词、播放条从上到下互不相叠,歌词高过 `least`。返回歌名与歌词各占的那一块。
#[track_caller]
fn text_above_the_bar(
    ui: &MainWindow,
    size: (f32, f32),
    least: f32,
) -> (Area, Area) {
    let title = area_of(ui, "PlayPage::play-title");
    let lyrics = area_of(ui, "PlayPage::lyrics");
    let bar = area_of(ui, "PlayPage::player-bar");
    assert!(title.bottom <= lyrics.top, "{size:?}");
    assert!(lyrics.bottom <= bar.top, "{size:?}");
    assert!(
        lyrics.bottom - lyrics.top > least,
        "{size:?}:歌词只剩 {lyrics:?}"
    );
    (title, lyrics)
}

/// 封面实物摆在哪、多大,一个数一个数钉住:别的效果换版式不许带着它动。
#[test]
fn the_sleeve_keeps_its_places() {
    let ui = singing(WIDE[0], false, 5);
    let check = |size: (f32, f32),
                 compact,
                 at: [f32; 3]| {
        resize(&ui, size, compact);
        let placed = ui.global::<Viz>().get_placement();
        for (got, want) in
            [placed.x, placed.y, placed.side].iter().zip(at)
        {
            assert!(
                (got - want).abs() < 1e-3,
                "{size:?}:{placed:?} 不是 {at:?}"
            );
        }
    };
    check((1280.0, 800.0), false, [0.27, 0.44, 0.5]);
    check((640.0, 540.0), false, [0.27, 0.44, 0.403]);
    // 封面上沿在 62px,边长是窗宽的 0.74。
    check((420.0, 900.0), true, [0.5, 0.2416, 0.3453]);
    ui.global::<Viz>().set_lyrics_expanded(true);
    // 72px 的一张,左上角在 (20, 62)。
    check((420.0, 900.0), true, [0.1333, 0.1089, 0.08]);
}

/// 宽版式:封面在左,歌名与歌词在右,一直到播放条上沿。
#[test]
fn the_wide_layout_puts_the_cover_beside_the_lyrics() {
    let ui = singing(WIDE[0], false, 5);
    for size in WIDE {
        resize(&ui, size, false);
        let cover = cover(&ui, size);
        let (title, lyrics) =
            text_above_the_bar(&ui, size, 100.0);
        let bar = area_of(&ui, "PlayPage::player-bar");

        assert!(
            cover.left >= 0.0 && cover.top >= 0.0,
            "{size:?}:封面出画了 {cover:?}"
        );
        assert!(
            cover.right < title.left
                && cover.right < lyrics.left,
            "{size:?}:封面 {cover:?} 压到了字 {lyrics:?}"
        );
        assert!(cover.bottom < bar.top, "{size:?}");
        assert!(lyrics.right <= size.0, "{size:?}");
    }
}

/// 紧凑版式:从上到下是封面、歌名、当前几行、播放条。
#[test]
fn the_compact_layout_stacks_the_cover_over_the_lyrics() {
    let ui = singing(NARROW[0], true, 5);
    for size in NARROW {
        resize(&ui, size, true);
        let cover = cover(&ui, size);
        let (title, _) =
            text_above_the_bar(&ui, size, 80.0);

        assert!(
            cover.left >= 0.0 && cover.right <= size.0,
            "{size:?}:封面出画了 {cover:?}"
        );
        assert!(cover.bottom < title.top, "{size:?}");
    }
}

/// 没有歌词:封面居中,歌名在它下面,都不碰播放条。
#[test]
fn a_song_without_lyrics_centres_the_cover() {
    let sizes = WIDE
        .map(|size| (size, false))
        .into_iter()
        .chain(NARROW.map(|size| (size, true)));
    let ui = sleeve_window(WIDE[0], false);
    ui.global::<Viz>()
        .set_now_title("一首没有词的曲子".into());
    for (size, compact) in sizes {
        resize(&ui, size, compact);

        let cover = cover(&ui, size);
        let title = area_of(&ui, "PlayPage::solo-title");
        let bar = area_of(&ui, "PlayPage::player-bar");
        let centre = (cover.left + cover.right) / 2.0;
        assert!(
            (centre - size.0 / 2.0).abs() < 1.0,
            "{size:?}:封面没居中 {cover:?}"
        );
        assert!(
            cover.bottom - cover.top > 60.0
                && cover.top >= 0.0,
            "{size:?}:{cover:?}"
        );
        assert!(
            cover.bottom < title.top
                && title.bottom <= bar.top,
            "{size:?}:封面 {cover:?} 歌名 {title:?} 播放条 {bar:?}"
        );
        assert!(!present(&ui, "PlayPage::lyrics"));
    }
}

/// 紧凑版式点歌词:封面缩到左上角,歌名挪到它右边,歌词占满其余;再点一下收回。
#[test]
fn tapping_the_lyrics_trades_places_with_the_cover() {
    let size = NARROW[0];
    let ui = singing(size, true, 5);
    let before = cover(&ui, size);
    let few = area_of(&ui, "PlayPage::lyrics");

    click(&ui, "PlayPage::lyrics");
    settle(&ui);

    assert!(ui.global::<Viz>().get_lyrics_expanded());
    let small = cover(&ui, size);
    let title = area_of(&ui, "PlayPage::play-title");
    let many = area_of(&ui, "PlayPage::lyrics");
    assert!(
        small.right - small.left
            < (before.right - before.left) / 2.0
    );
    assert!(small.left >= 0.0 && small.top >= 0.0);
    assert!(small.right < title.left);
    assert!(small.bottom < many.top);
    assert!(title.bottom <= many.top);
    assert!(
        many.bottom - many.top
            > 1.5 * (few.bottom - few.top)
    );
    assert!(
        ui.global::<Shell>().get_play_page_open(),
        "这是同一页的另一种分法"
    );

    click(&ui, "PlayPage::lyrics");
    settle(&ui);
    assert!(!ui.global::<Viz>().get_lyrics_expanded());
    let back = cover(&ui, size);
    assert!((back.left - before.left).abs() < 1.0);
}

/// 封面是移过去的,不是跳过去的:半路上它在两处之间。
#[test]
fn the_cover_travels_between_layouts() {
    let size = NARROW[0];
    let ui = singing(size, true, 5);
    let from = ui.global::<Viz>().get_placement();
    ui.global::<Viz>().set_lyrics_expanded(true);
    elapse(&ui, 100);
    let midway = ui.global::<Viz>().get_placement();
    settle(&ui);
    let to = ui.global::<Viz>().get_placement();

    assert!(from.x > midway.x && midway.x > to.x);
    assert!(
        from.side > midway.side && midway.side > to.side
    );
}

/// 宽版式没有「展开」这回事:点歌词什么也不变。
#[test]
fn the_wide_layout_has_nothing_to_expand() {
    let ui = singing(WIDE[0], false, 5);
    click(&ui, "PlayPage::lyrics");
    assert!(!ui.global::<Viz>().get_lyrics_expanded());
}

/// 返回键先收回歌词,再收起播放页。
#[test]
fn back_collapses_the_lyrics_before_closing_the_page() {
    let ui = singing(NARROW[0], true, 5);
    ui.global::<Viz>().set_lyrics_expanded(true);
    settle(&ui);

    press_back(&ui);
    assert!(!ui.global::<Viz>().get_lyrics_expanded());
    assert!(ui.global::<Shell>().get_play_page_open());

    press_back(&ui);
    assert!(!ui.global::<Shell>().get_play_page_open());
}

/// 换歌后新歌词还在路上:封面留在原地等,不先挪到中间再挪回来。确定没有歌词了才挪。
#[test]
fn the_cover_waits_for_the_next_songs_lyrics() {
    let ui = singing(WIDE[0], false, 5);
    let viz = ui.global::<Viz>();
    let before = viz.get_placement().x;

    viz.set_lyric_pending(true);
    put(&ui, Vec::new(), -1);
    settle(&ui);
    assert_eq!(viz.get_placement().x, before);

    viz.set_lyric_pending(false);
    settle(&ui);
    assert!((viz.get_placement().x - 0.5).abs() < 1e-3);
}

// ── 歌词栏 ────────────────────────────────────────────────────────

/// 当前句的中点落在栏高约 38% 的那条线上,不管前面的行折没折。
#[test]
fn the_sung_line_rests_on_the_focus_line() {
    let ui = singing(WIDE[0], false, 0);
    for current in [0, 1, 7, 20, 39] {
        sing(&ui, current);
        let at = resting_at(&ui, current);
        assert!(
            (at - 0.38).abs() < 0.01,
            "第 {current} 行停在 {at}"
        );
    }
}

/// 当前句最亮,往两头一行比一行淡;还在栏里的都看得见轮廓。
#[test]
fn lines_fade_with_distance_from_the_sung_one() {
    let ui = singing(WIDE[0], false, 12);
    let ink = |index| line(&ui, index).computed_opacity();
    assert!(ink(12) > 0.99);
    // 上面那一段矮,第三行可能已经整个淡在栏外,只比到第二行。
    for (near, far) in
        [(12, 11), (11, 10), (12, 13), (13, 14), (14, 15)]
    {
        assert!(
            ink(far) < ink(near),
            "第 {far} 行不比第 {near} 行淡"
        );
    }
    for near in [11, 13, 14] {
        assert!(ink(near) > 0.1);
    }
}

/// 上下两端淡尽:被栏的边切到的行已经看不见,没有半个字的硬边。
#[test]
fn no_line_is_cut_by_the_column_edge() {
    let ui = singing(WIDE[0], false, 5);
    let mut cut = 0;
    for current in 5..12 {
        sing(&ui, current);
        let column = area_of(&ui, "PlayPage::lyrics");
        for (index, line) in words(&ui) {
            let at = area(&line);
            // 字最多缩到 0.88,量到的高没算缩放(见 `middle`),多出来的那截不是字。
            let bottom =
                at.bottom - 0.12 * (at.bottom - at.top);
            if at.top >= column.top - 0.5
                && bottom <= column.bottom + 0.5
            {
                continue;
            }
            cut += 1;
            assert!(
                line.computed_opacity() < 0.03,
                "唱到第 {current} 行时,第 {index} 行被切了一半还看得见"
            );
        }
    }
    assert!(cut > 0, "没有一行碰到边,这条等于没测");
}

/// 换句是整栏滚过去:半路上新的一句在两处之间,最后停在上一句停过的地方。
#[test]
fn the_next_line_scrolls_into_place() {
    let ui = singing(WIDE[0], false, 6);
    let rest = middle(&line(&ui, 6));
    let below = middle(&line(&ui, 7));

    ui.global::<Viz>().set_lyric_current(7);
    elapse(&ui, 80);
    let midway = middle(&line(&ui, 7));
    assert!(
        midway < below && midway > rest,
        "{below} → {midway} → {rest}"
    );

    settle(&ui);
    assert!((middle(&line(&ui, 7)) - rest).abs() < 1.0);
    assert!(
        line(&ui, 7).computed_opacity()
            > line(&ui, 6).computed_opacity()
    );
}

/// 半路展开播放页:一打开就停在当前句,不从第一句滚过来。
#[test]
fn opening_mid_song_does_not_scroll_from_the_top() {
    let ui = sleeve_window(WIDE[0], false);
    put(&ui, sheet(40, false), 30);
    elapse(&ui, 1);
    let at = resting_at(&ui, 30);
    assert!((at - 0.38).abs() < 0.01, "停在 {at}");
}

/// 前奏:第一句已经在那条线上,但没有点亮;唱到了才亮。
#[test]
fn the_first_line_waits_unlit_during_the_intro() {
    let ui = singing(WIDE[0], false, -1);
    let waiting = line(&ui, 0).computed_opacity();
    let at = middle(&line(&ui, 0));
    assert!(waiting < 0.6 && waiting > 0.2, "{waiting}");

    sing(&ui, 0);
    assert!((middle(&line(&ui, 0)) - at).abs() < 1.0);
    assert!(line(&ui, 0).computed_opacity() > 0.99);
}

/// 模糊按句算:上下第一句连译文都清楚,从第二句起整句都糊。行高差多少、有没有译文都一样。
#[test]
fn haze_covers_whole_lines_and_spares_the_nearest() {
    let ui = singing(WIDE[0], false, 12);
    assert!(
        !present(&ui, "LyricsColumn::veil"),
        "画不出模糊的端不该盖这一层"
    );
    ui.global::<ui::Glass>().set_available(true);

    for (size, compact) in
        [(WIDE[0], false), (NARROW[0], true)]
    {
        ui.global::<Viz>().set_lyrics_expanded(compact);
        resize(&ui, size, compact);
        for translated in [false, true] {
            put(&ui, sheet(40, translated), 12);
            for current in [12, 13, 14] {
                sing(&ui, current);
                assert_haze(&ui, current);
            }
        }
    }
}

#[track_caller]
fn assert_haze(ui: &MainWindow, current: usize) {
    let veils: Vec<Area> =
        handles(ui, "LyricsColumn::veil")
            .iter()
            .map(area)
            .collect();
    let blocks = words(ui).into_iter().chain(
        handles(ui, "LyricsColumn::translation")
            .into_iter()
            .map(|block| (number(&block), block)),
    );
    let mut hazy = 0;
    for (index, block) in blocks {
        // 淡尽了的行看不见,盖不盖都一样。
        if block.computed_opacity() < 0.01 {
            continue;
        }
        let at = area(&block);
        let touched = veils.iter().any(|veil| {
            veil.top < at.bottom && at.top < veil.bottom
        });
        let covered = veils.iter().any(|veil| {
            veil.top <= at.top && at.bottom <= veil.bottom
        });
        if index.abs_diff(current) <= 1 {
            assert!(
                !touched,
                "唱到第 {current} 行,第 {index} 行该是清楚的:{at:?}"
            );
        } else {
            hazy += 1;
            assert!(
                covered,
                "唱到第 {current} 行,第 {index} 行没有整句糊住:{at:?} {veils:?}"
            );
        }
    }
    assert!(hazy > 0, "没有一行该糊,这条等于没测");
}

// ── 翻看 ──────────────────────────────────────────────────────────

/// 往上拖一段。
fn drag_up(ui: &MainWindow, by: f32) {
    let column = element(ui, "PlayPage::lyrics");
    let at = area(&column);
    column.mock_drag(
        LogicalPosition::new(
            (at.left + at.right) / 2.0,
            (at.top + at.bottom) / 2.0 - by,
        ),
        PointerEventButton::Left,
    );
}

/// 拖动翻看:字跟着手走,不碰播放进度;翻着的时候换句不把人带走;松手三秒回到当前句。
#[test]
fn dragging_browses_and_returns_after_three_seconds() {
    let ui = singing(WIDE[0], false, 6);
    let player = ui.global::<Player>();
    player.set_progress_ratio(0.3);
    let (sought, count) = crate::tally();
    player.on_seek(move |_| count());
    let rest = middle(&line(&ui, 6));
    // 盯下面的第 8 行:往上拖之后它还在栏里。
    let from = middle(&line(&ui, 8));

    drag_up(&ui, 180.0);
    let moved = middle(&line(&ui, 8));
    // 判定成拖动之前的那几个像素不算。
    assert!(
        (165.0..=184.0).contains(&(from - moved)),
        "手走了 180,字走了 {}",
        from - moved
    );

    ui.global::<Viz>().set_lyric_current(7);
    elapse(&ui, 1000);
    assert!(
        (middle(&line(&ui, 8)) - moved).abs() < 1.0,
        "翻看途中被换句带走了"
    );

    testing::mock_elapsed_time(Duration::from_millis(1500));
    assert!(
        (middle(&line(&ui, 8)) - moved).abs() < 1.0,
        "不到三秒就回去了"
    );
    testing::mock_elapsed_time(Duration::from_millis(1000));
    settle(&ui);
    assert!((middle(&line(&ui, 7)) - rest).abs() < 1.0);

    assert_eq!(sought.get(), 0, "翻歌词不该 seek");
    assert!(
        (player.get_progress_ratio() - 0.3).abs()
            < f32::EPSILON
    );
}

/// 紧凑版式里拖动是翻看,不是点:松手不展开。
#[test]
fn a_drag_is_not_a_tap() {
    let ui = singing(NARROW[0], true, 6);
    drag_up(&ui, 60.0);
    assert!(!ui.global::<Viz>().get_lyrics_expanded());
}

/// 滚轮也能翻。
#[test]
fn the_wheel_browses_too() {
    let ui = singing(WIDE[0], false, 6);
    let from = middle(&line(&ui, 8));
    element(&ui, "PlayPage::lyrics").scroll(0.0, -120.0);
    elapse(&ui, 400);
    let moved = middle(&line(&ui, 8));
    assert!(
        (from - moved - 120.0).abs() < 4.0,
        "滚了 120,字走了 {}",
        from - moved
    );
}

/// 翻看时整屏都要读得清:远处的行比跟随时亮得多。
#[test]
fn browsing_makes_the_far_lines_readable() {
    let ui = singing(WIDE[0], false, 12);
    let far = line(&ui, 15).computed_opacity();
    // 过了阈值就算翻看,位置几乎没动。
    drag_up(&ui, 10.0);
    elapse(&ui, 400);
    let lifted = line(&ui, 15).computed_opacity();
    assert!(lifted > far + 0.2, "{far} → {lifted}");
}

// ── 译文 ──────────────────────────────────────────────────────────

/// 译文开关只在有译文时存在;关掉后译文行不实例化,当前句仍停在那条线上。
#[test]
fn the_translation_toggle_exists_only_with_translations() {
    const TOGGLE: &str = "PlayPage::translation-toggle";
    let translated = |ui: &MainWindow| -> Vec<usize> {
        handles(ui, "LyricsColumn::translation")
            .iter()
            .map(number)
            .collect()
    };
    let ui = singing(WIDE[0], false, 6);
    assert!(!present(&ui, TOGGLE));
    assert!(translated(&ui).is_empty());

    // 三行都露在栏里;双数行有译文。
    put(&ui, sheet(3, true), 1);
    settle(&ui);
    assert_eq!(words(&ui).len(), 3);
    assert_eq!(translated(&ui), [0, 2]);
    let switch = ElementHandle::find_by_accessible_label(
        &ui, "翻译",
    )
    .next()
    .expect("有译文该有开关");
    assert!(switch.size().height >= 44.0);
    assert_eq!(switch.accessible_checked(), Some(true));

    click(&ui, TOGGLE);
    settle(&ui);
    assert!(translated(&ui).is_empty());
    let at = resting_at(&ui, 1);
    assert!((at - 0.38).abs() < 0.01, "停在 {at}");
}

/// 队列页的底是半透明的:它盖上来时歌名与歌词让位,两层字不叠在一起。
#[test]
fn the_words_step_aside_for_the_queue() {
    let ui = singing(WIDE[0], false, 6);
    assert!(present(&ui, "PlayPage::play-title"));
    assert!(!words(&ui).is_empty());

    ui.global::<Viz>().set_queue_page_open(true);
    settle(&ui);
    assert!(!present(&ui, "PlayPage::play-title"));
    assert!(words(&ui).is_empty());
}
