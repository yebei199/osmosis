//! 化字下播放页怎么分地方(docs/adr/0047)。无头跑。
//!
//! 封面与字都画在 render3d 里,这里拿报给它的摆法(`Viz.placement`、`Viz.word-stage`)当尺子。

use i_slint_backend_testing as testing;
use slint::platform::PointerEventButton;
use slint::{ComponentHandle, LogicalPosition};
use testing::ElementHandle;
use ui::{MainWindow, Shell, Viz};

use crate::lyrics_page::{
    Area, NARROW, WIDE, area_of, click, cover, elapse,
    press_back, put, resize, settle, sheet, words,
};
use crate::{element, playback_window, present};

/// 播放页展开、停着一首带译文的歌,唱到第 5 句。
pub(crate) fn singing(
    (width, height): (f32, f32),
    compact: bool,
) -> MainWindow {
    let ui = playback_window(width, height, compact);
    ui.global::<Viz>().set_now_title("歌词测试曲".into());
    ui.global::<Viz>().set_now_artists("某人".into());
    put(&ui, sheet(40, true), 5);
    settle(&ui);
    ui
}

/// 字占着的那一块:当前句的第一行起,到挂着的下一句(0.6 倍大,原文、译文各一行)的底。
/// 行高 1.3 倍字号,原文与译文之间空 0.2 个字号。
fn word_block(ui: &MainWindow, (w, h): (f32, f32)) -> Area {
    let at = ui.global::<Viz>().get_word_stage();
    let top = (at.line_y - at.size * 0.65) * h;
    let hung = 0.6 * (at.size * 0.85 + at.gloss_size * 1.3);
    Area {
        left: (1.0 - at.width) / 2.0 * w,
        top,
        right: (1.0 + at.width) / 2.0 * w,
        bottom: (at.next_y + hung) * h,
    }
}

fn presence(ui: &MainWindow) -> f32 {
    ui.global::<Viz>().get_word_stage().presence
}

fn open(ui: &MainWindow) -> f32 {
    ui.global::<Viz>().get_word_stage().open
}

pub(crate) fn expanded(ui: &MainWindow) -> bool {
    ui.global::<Viz>().get_lyrics_expanded()
}

/// 整栏歌词读得到:有一行是满亮的。
fn column_lit(ui: &MainWindow) -> bool {
    words(ui)
        .iter()
        .any(|(_, line)| line.computed_opacity() > 0.9)
}

fn sizes() -> impl Iterator<Item = ((f32, f32), bool)> {
    WIDE.map(|size| (size, false))
        .into_iter()
        .chain(NARROW.map(|size| (size, true)))
}

/// 宽窄都一样:封面居中,当前句与挂着的下一句都不压顶上那行、不压播放条;歌名只在播放条上。
#[test]
fn the_cover_is_centred_and_the_lines_clear_the_bars() {
    let ui = singing(WIDE[0], false);
    for (size, compact) in sizes() {
        resize(&ui, size, compact);
        let cover = cover(&ui, size);
        let line = word_block(&ui, size);
        let entry = area_of(&ui, "PlayPage::effect-entry");
        let bar = area_of(&ui, "PlayPage::player-bar");

        let centre = (cover.left + cover.right) / 2.0;
        assert!((centre - size.0 / 2.0).abs() < 1.0);
        assert!(
            line.top > entry.bottom
                && line.bottom <= bar.top,
            "{size:?}:字 {line:?} 播放条 {bar:?}"
        );
        for title in ["solo-title", "play-title"] {
            assert!(!present(
                &ui,
                &format!("PlayPage::{title}")
            ));
        }
        assert_eq!(presence(&ui), 1.0);
        assert_eq!(open(&ui), 1.0);
        assert!(!present(&ui, "PlayPage::lyrics"));
    }
}

/// 用户点过头的原型的比例:封面边长与中心、两句字的中线。
#[test]
fn the_proportions_match_the_approved_sample() {
    let ui = singing(WIDE[0], false);
    let near = |got: f32, want: f32| {
        assert!((got - want).abs() < 1e-3, "{got} {want}");
    };
    for (size, compact, side, line_y) in [
        ((1280.0, 800.0), false, 0.86, 0.62),
        // 边长是窗宽的 0.95。
        ((420.0, 900.0), true, 0.95 * 420.0 / 900.0, 0.62),
    ] {
        resize(&ui, size, compact);
        let cover = ui.global::<Viz>().get_placement();
        let line = ui.global::<Viz>().get_word_stage();
        near(cover.side, side);
        near(cover.y, 0.46);
        near(line.line_y, line_y);
        near(line.next_y - line.line_y, 2.35 * line.size);
        near(line.width, 0.88);
    }
}

/// 点一下画面展开整栏:字收起、歌词看得见、封面让开;再点一下歌词收回原样。宽窄都有。
#[test]
fn tapping_the_picture_opens_the_whole_sheet() {
    let ui = singing(WIDE[0], false);
    for (size, compact) in
        [(WIDE[0], false), (NARROW[0], true)]
    {
        resize(&ui, size, compact);
        let before = cover(&ui, size);

        click(&ui, "PlayPage::picture");
        settle(&ui);
        assert!(expanded(&ui), "{size:?}:没展开");
        assert_eq!(presence(&ui), 0.0, "字没收起");
        assert_eq!(open(&ui), 0.0, "场景没收起");
        assert!(column_lit(&ui), "{size:?}:看不见歌词");
        let aside = cover(&ui, size);
        let title = area_of(&ui, "PlayPage::play-title");
        let lyrics = area_of(&ui, "PlayPage::lyrics");
        assert!(
            aside.right < title.left,
            "{size:?}:封面 {aside:?} 压到歌名 {title:?}"
        );
        assert!(
            aside.right < lyrics.left
                || aside.bottom < lyrics.top,
            "{size:?}:封面 {aside:?} 压到歌词 {lyrics:?}"
        );

        click(&ui, "PlayPage::lyrics");
        settle(&ui);
        assert!(!expanded(&ui));
        assert_eq!(presence(&ui), 1.0);
        let back = cover(&ui, size);
        assert!((back.left - before.left).abs() < 1.0);
        assert!(!present(&ui, "PlayPage::lyrics"));
    }
}

/// 展开时字先往封面上收,歌词栏随后才淡入。
#[test]
fn the_line_leaves_before_the_sheet_arrives() {
    let ui = singing(WIDE[0], false);
    ui.global::<Viz>().set_lyrics_expanded(true);
    elapse(&ui, 60);
    let midway = presence(&ui);
    assert!(midway > 0.0 && midway < 1.0, "{midway}");
    assert!(
        words(&ui).iter().all(|(_, line)| line
            .computed_opacity()
            < 0.01),
        "字还没收完,歌词栏已经亮了"
    );
}

/// 拖动是在拨弄封面,不是点。
#[test]
fn dragging_the_picture_does_not_open_the_sheet() {
    let ui = singing(WIDE[0], false);
    element(&ui, "PlayPage::picture").mock_drag(
        LogicalPosition::new(700.0, 440.0),
        PointerEventButton::Left,
    );
    assert!(!expanded(&ui));
}

/// 不点画面也展得开、收得回:顶上那颗按钮,读屏按标签找得到。
#[test]
fn the_sheet_has_an_accessible_switch() {
    let ui = singing(NARROW[0], true);
    let press = |label: &str| {
        ElementHandle::find_by_accessible_label(&ui, label)
            .next()
            .unwrap_or_else(|| panic!("找不到「{label}」"))
            .invoke_accessible_default_action();
        settle(&ui);
    };
    press("展开歌词");
    assert!(expanded(&ui));
    press("收起歌词");
    assert!(!expanded(&ui));
}

/// 返回键先收回歌词,再收起播放页。宽版式也一样。
#[test]
fn back_collapses_the_sheet_before_closing_the_page() {
    let ui = singing(WIDE[0], false);
    ui.global::<Viz>().set_lyrics_expanded(true);
    settle(&ui);

    press_back(&ui);
    assert!(!expanded(&ui));
    assert!(ui.global::<Shell>().get_play_page_open());

    press_back(&ui);
    assert!(!ui.global::<Shell>().get_play_page_open());
}

/// 粒子拼的字读屏读不到,界面另念一份当前这句;前奏时没有可念的。
#[test]
fn the_sung_line_is_readable_by_a_screen_reader() {
    let ui = singing(WIDE[0], false);
    let sung = || {
        element(&ui, "PlayPage::sung-line")
            .accessible_label()
            .map(|label| label.to_string())
    };
    assert_eq!(
        sung().as_deref(),
        Some("line 5 in between")
    );

    ui.global::<Viz>().set_lyric_current(6);
    assert_eq!(sung().as_deref(), Some("line 6"));

    ui.global::<Viz>().set_lyric_current(-1);
    assert!(!present(&ui, "PlayPage::sung-line"));
}

/// 没有歌词:没有字可拼,也没有可展开的;歌名居中排在封面下面。
#[test]
fn a_song_without_lyrics_has_nothing_to_open() {
    let ui = singing(WIDE[0], false);
    put(&ui, Vec::new(), -1);
    settle(&ui);

    assert_eq!(presence(&ui), 0.0);
    assert_eq!(open(&ui), 1.0, "没有歌词时场景照样铺开");
    assert!(present(&ui, "PlayPage::solo-title"));
    assert!(!present(&ui, "PlayPage::lyrics-entry"));
    click(&ui, "PlayPage::picture");
    assert!(!expanded(&ui));
}

/// 队列页盖上来时字让位:它的底是半透明的,两层字会叠在一起。
#[test]
fn the_line_steps_aside_for_the_queue() {
    let ui = singing(WIDE[0], false);
    ui.global::<Viz>().set_queue_page_open(true);
    settle(&ui);
    assert_eq!(presence(&ui), 0.0);
}

/// 有译文时「翻译」在顶上那排、「歌词」的左边,点一下就关;展开之后它在歌手那一行,这里不再摆一颗。
#[test]
fn the_translation_switch_sits_beside_the_lyrics_entry() {
    const SWITCH: &str = "PlayPage::translation-entry";
    let ui = singing(WIDE[0], false);
    let on = || ui.global::<Viz>().get_translation_on();
    let at = area_of(&ui, SWITCH);
    let lyrics = area_of(&ui, "PlayPage::lyrics-entry");
    assert!(at.right <= lyrics.left);
    assert_eq!(at.top, lyrics.top);
    assert_eq!(
        element(&ui, SWITCH).accessible_checked(),
        Some(true)
    );

    click(&ui, SWITCH);
    assert!(!on());
    assert!(!expanded(&ui));
    assert_eq!(
        element(&ui, SWITCH).accessible_checked(),
        Some(false)
    );

    ui.global::<Viz>().set_lyrics_expanded(true);
    settle(&ui);
    assert!(!present(&ui, SWITCH));
    assert!(present(&ui, "PlayPage::translation-toggle"));

    ui.global::<Viz>().set_lyrics_expanded(false);
    put(&ui, sheet(3, false), 0);
    settle(&ui);
    assert!(!present(&ui, SWITCH), "没有译文还摆着开关");
}

/// 最窄的手机上,三颗药丸加上名字最长的效果,也不压到左边的队列入口。
#[test]
fn the_top_row_fits_the_narrowest_phone() {
    let ui = singing(NARROW[2], true);
    ui.global::<Viz>().set_queue_total(999);
    ui.global::<Viz>().set_viz_effect(3);
    settle(&ui);
    let queue = area_of(&ui, "PlayPage::queue-entry");
    let first = area_of(&ui, "PlayPage::translation-entry");
    assert!(
        queue.right <= first.left,
        "队列入口 {queue:?} 压到 {first:?}"
    );
}
