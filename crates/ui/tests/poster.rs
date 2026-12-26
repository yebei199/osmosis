//! 海报把自己摆成什么样报给渲染循环(`Poster.layout`):显卡照着它画底,报错了网点就和
//! 封面、标题对不上。无头跑,拿界面上真实的元素当尺子。

use core::time::Duration;

use crate::{element, present, tally};
use i_slint_backend_testing as testing;
use slint::{ComponentHandle as _, ModelRc, VecModel};
use ui::{
    Library, MainWindow, Player, Poster, PosterFavourite,
    PosterStat, Shell,
};

fn liked_page(compact: bool, width: f32) -> MainWindow {
    testing::init_no_event_loop();
    liked_window(compact, width)
}

/// 同上,后端已经装好:一条测试里要开几个窗口时用它,后端一个线程只装得了一次。
fn liked_window(compact: bool, width: f32) -> MainWindow {
    let ui = crate::another_signed_in(compact);
    ui.window()
        .set_size(slint::LogicalSize::new(width, 800.0));
    ui.global::<Shell>().set_destination(6);
    ui
}

#[track_caller]
fn assert_near(got: f32, want: f32, what: &str) {
    assert!(
        (got - want).abs() < 0.5,
        "{what}: 报的是 {got},摆在 {want}"
    );
}

/// 报出来的封面、字的右缘与海报尺寸,都和真摆出来的一致。
#[track_caller]
fn assert_layout_matches(compact: bool, width: f32) {
    let ui = liked_page(compact, width);
    let hero = element(&ui, "MusicPage::hero");
    let cover = element(&ui, "PageHero::cover");
    let title = element(&ui, "PageHero::title");
    // `changed` 在时钟走一步时才派发:摆定之后改过的几何由它补报。
    testing::mock_elapsed_time(Duration::ZERO);
    let at = ui.global::<Poster>().get_layout();
    let (origin, size) =
        (hero.absolute_position(), hero.size());

    assert_near(at.width, size.width, "海报宽");
    assert_near(at.height, size.height, "海报高");
    let half = cover.size().width / 2.0;
    let corner = cover.absolute_position();
    assert_near(at.art_half, half, "封面半边长");
    assert_near(
        at.art_x,
        corner.x - origin.x + half,
        "封面中心 x",
    );
    assert_near(
        at.art_y,
        corner.y - origin.y + half,
        "封面中心 y",
    );
    assert_near(
        at.text_edge,
        title.absolute_position().x - origin.x
            + title.size().width,
        "字的右缘",
    );
    assert_near(
        at.sheet_width,
        at.sheet_height * 2.0,
        "网点那张纸 2:1",
    );
}

#[test]
fn the_wide_layout_matches_what_is_on_screen() {
    assert_layout_matches(false, 1200.0);
}

#[test]
fn the_compact_layout_matches_what_is_on_screen() {
    assert_layout_matches(true, 420.0);
}

/// 只有展开的海报算在屏上:收起、换到没有海报的页、播放页盖住,都不算。
#[test]
fn only_an_unfolded_uncovered_poster_is_on_screen() {
    let ui = liked_page(false, 1200.0);
    assert!(present(&ui, "MusicPage::hero"));
    let (poster, shell) =
        (ui.global::<Poster>(), ui.global::<Shell>());
    assert!(poster.get_on_screen());

    poster.set_folded(true);
    assert!(!poster.get_on_screen());
    poster.set_folded(false);

    shell.set_play_page_open(true);
    assert!(!poster.get_on_screen());
    shell.set_play_page_open(false);

    poster.set_scrolled_away(true);
    assert!(!poster.get_on_screen());
    poster.set_scrolled_away(false);

    // 搜索页的页头是搜索框。
    shell.set_destination(2);
    assert!(!poster.get_on_screen());
    assert!(!present(&ui, "MusicPage::hero"));
}

/// 搜索之外的每个目的地都有海报,个人、设置、已屏蔽也在内:离开音乐页显卡照画。
#[test]
fn every_page_but_search_has_a_poster() {
    let ui = liked_page(false, 1200.0);
    for destination in 0..10 {
        ui.global::<Shell>().set_destination(destination);
        assert_eq!(
            ui.global::<Poster>().get_on_screen(),
            destination != 2,
            "目的地 {destination}"
        );
        if destination < 7 {
            assert_eq!(
                present(&ui, "MusicPage::hero"),
                destination != 2,
                "目的地 {destination}"
            );
        }
    }
}

/// 印图形的页:不叠封面;报出去的圆心落在网点那张纸上图形的正中(第 49 格,共 64 格),
/// 整个图形在海报里面,字让在它左边。
#[track_caller]
fn assert_figure_fits(compact: bool, width: f32) {
    let ui = liked_window(compact, width);
    // 真跑时由 music/poster.rs 按目的地写;后三页自己就不叠
    ui.global::<Poster>().set_sleeved(false);
    for (destination, hero) in [
        (0, "MusicPage::hero"),
        (4, "MusicPage::hero"),
        (5, "MusicPage::hero"),
        (7, "ProfilePage::hero"),
        (8, "SettingsPage::hero"),
        (9, "BlockedPage::hero"),
    ] {
        ui.global::<Shell>().set_destination(destination);
        let hero = element(&ui, hero);
        assert!(!present(&ui, "PageHero::cover"));
        testing::mock_elapsed_time(Duration::ZERO);
        let at = ui.global::<Poster>().get_layout();

        assert_near(at.width, hero.size().width, "海报宽");
        assert_near(
            at.art_x,
            at.sheet_x + at.sheet_width * 49.0 / 64.0,
            "图形中心 x",
        );
        assert_near(
            at.art_y,
            at.sheet_y + at.sheet_height / 2.0,
            "图形中心 y",
        );
        // 图形半宽至多 12 格
        let reach = at.sheet_width * 12.0 / 64.0;
        assert!(
            at.art_x + reach <= at.width,
            "图形被右缘切掉了"
        );
        assert!(
            at.text_edge < at.art_x - reach,
            "字压到了图形上"
        );
    }
}

#[test]
fn figures_fit_beside_the_text_when_wide() {
    testing::init_no_event_loop();
    assert_figure_fits(false, 1200.0);
    assert_figure_fits(false, 1000.0);
}

#[test]
fn figures_fit_beside_the_text_when_compact() {
    testing::init_no_event_loop();
    assert_figure_fits(true, 420.0);
    assert_figure_fits(true, 360.0);
}

/// 每日推荐的标题是今天的日子;日子还没给到时先叫页名。
#[test]
fn the_daily_poster_is_titled_with_the_day() {
    let ui = liked_page(false, 1200.0);
    ui.global::<Shell>().set_destination(0);
    let title = || {
        element(&ui, "PageHero::title")
            .accessible_label()
            .map(|label| label.to_string())
    };
    assert_eq!(title().as_deref(), Some("每日推荐"));

    ui.global::<Poster>()
        .set_day("12 月 26 日 星期六".into());
    assert_eq!(
        title().as_deref(),
        Some("12 月 26 日 星期六")
    );
    ui.global::<Shell>().set_destination(6);
    assert_eq!(title().as_deref(), Some("我喜欢"));
}

/// 通向电台的卡只在每日推荐上,宽窄各一种摆法,点了就去电台。
#[test]
fn the_radio_card_leads_to_the_radio() {
    testing::init_no_event_loop();
    for (compact, width, id, other) in [
        (
            false,
            1280.0,
            "MusicPage::radio-card",
            "MusicPage::radio-strip",
        ),
        (
            true,
            420.0,
            "MusicPage::radio-strip",
            "MusicPage::radio-card",
        ),
    ] {
        let ui = liked_window(compact, width);
        assert!(!present(&ui, id));
        ui.global::<Shell>().set_destination(0);
        assert!(!present(&ui, other));
        let card = element(&ui, id);
        assert!(card.size().height >= 44.0);
        card.invoke_accessible_default_action();
        assert_eq!(
            ui.global::<Shell>().get_destination(),
            4
        );
        assert!(!present(&ui, id));
    }
}

/// 主键照现在这样放,副键是另一种;字与做的事对得上。
#[test]
fn the_play_keys_say_which_order_they_use() {
    let ui = liked_page(false, 1200.0);
    crate::show_tracks(&ui, vec![crate::track_row("a")]);
    let player = ui.global::<Player>();
    let asked = std::rc::Rc::new(std::cell::RefCell::new(
        Vec::new(),
    ));
    let seen = asked.clone();
    player.on_play_all(move |shuffled| {
        seen.borrow_mut().push(shuffled);
    });
    for (on, main, other) in [
        (true, "随机播放", "顺序播放"),
        (false, "播放", "随机播放"),
    ] {
        player.set_shuffle_on(on);
        for (id, label) in [
            ("PageHero::play-all", main),
            ("PageHero::play-other", other),
        ] {
            let key = element(&ui, id);
            assert_eq!(
                key.accessible_label().as_deref(),
                Some(label)
            );
            key.invoke_accessible_default_action();
        }
        assert_eq!(asked.take(), vec![on, !on]);
    }
}

/// 翻到电台,数「加载新歌」喊了几次。
fn radio_loads(
    ui: &MainWindow,
) -> std::rc::Rc<std::cell::Cell<i32>> {
    ui.global::<Shell>().set_destination(4);
    let (asked, count) = tally();
    ui.global::<Player>().on_radio_load_more(count);
    asked
}

/// 电台一首歌都没有时,「加载新歌」与「已听过」也在;正在取时按不动。
#[test]
fn the_radio_keys_survive_an_empty_list() {
    testing::init_no_event_loop();
    for (compact, width) in [(false, 1200.0), (true, 420.0)]
    {
        let ui = liked_window(compact, width);
        let asked = radio_loads(&ui);
        let player = ui.global::<Player>();
        assert!(!present(&ui, "PageHero::play-all"));

        let more =
            element(&ui, "MusicPage::radio-load-more");
        assert!(more.size().height >= 44.0);
        more.invoke_accessible_default_action();
        assert_eq!(asked.get(), 1);
        player.set_radio_loading(true);
        assert_eq!(
            more.accessible_label().as_deref(),
            Some("加载中")
        );
        more.invoke_accessible_default_action();
        assert_eq!(asked.get(), 1);

        let heard = element(&ui, "MusicPage::radio-heard");
        assert!(heard.size().width >= 44.0);
        assert_eq!(heard.accessible_checked(), Some(false));
        player.set_radio_heard(true);
        assert_eq!(heard.accessible_checked(), Some(true));
    }
}

/// 一批歌收着海报,换到下一页时重新展开:旧列表滚到哪与新的一页无关。
#[test]
fn a_new_page_starts_unfolded() {
    let ui = liked_page(false, 1200.0);
    let poster = ui.global::<Poster>();
    for destination in [0, 1, 3, 5] {
        ui.global::<Shell>().set_destination(6);
        let _ = element(&ui, "MusicPage::hero");
        testing::mock_elapsed_time(Duration::ZERO);
        poster.set_folded(true);

        ui.global::<Shell>().set_destination(destination);
        let _ = element(&ui, "MusicPage::hero");
        testing::mock_elapsed_time(Duration::ZERO);
        assert!(
            !poster.get_folded(),
            "目的地 {destination}"
        );
    }
}

/// 海报上写几个数、哪一句说明,与真跑时 music/poster.rs 写的同一套字段。
fn write_facts(
    ui: &MainWindow,
    stats: &[(&str, &str)],
    note: &str,
    favourite: bool,
) {
    let poster = ui.global::<Poster>();
    let stats: Vec<PosterStat> = stats
        .iter()
        .map(|(value, unit)| PosterStat {
            value: (*value).into(),
            unit: (*unit).into(),
        })
        .collect();
    poster.set_stats(ModelRc::new(VecModel::from(stats)));
    poster.set_note(note.into());
    poster.set_favourite(if favourite {
        PosterFavourite {
            title: "歌".into(),
            artists: "人".into(),
            plays: "75 次".into(),
        }
    } else {
        PosterFavourite::default()
    });
}

/// 说明跟着标题和数,不掉到底下贴着按钮:离按钮至少 14px,离上面那一行不超过 30px。
/// 有没有数、标题一行还是两行、海报高矮宽窄,都一样。
#[test]
fn the_line_under_the_title_stays_off_the_buttons() {
    testing::init_no_event_loop();
    let numbers = [("30", "首"), ("2.0", "小时")];
    let long = "一个长到一行无论如何也放不下、只好折成两行的歌单名字";
    for (compact, width, height) in [
        (false, 1200.0, 1000.0),
        (false, 1200.0, 800.0),
        (false, 1000.0, 600.0),
        (true, 420.0, 900.0),
        (true, 360.0, 640.0),
    ] {
        let ui = liked_window(compact, width);
        ui.window().set_size(slint::LogicalSize::new(
            width, height,
        ));
        for (stats, title) in [
            (&numbers[..], ""),
            (&[][..], ""),
            (&numbers[..], long),
        ] {
            ui.global::<Library>()
                .set_open_playlist_name(title.into());
            write_facts(
                &ui,
                stats,
                "早上 6 点换一批",
                false,
            );
            let top = |id: &str| {
                element(&ui, id).absolute_position().y
            };
            let bottom = |id: &str| {
                top(id) + element(&ui, id).size().height
            };
            let what = format!(
                "{width}×{height} {} 个数 {title}",
                stats.len()
            );

            let gap = top("PageHero::buttons")
                - bottom("PageHero::note");
            assert!(gap >= 13.5, "{what}: 离按钮 {gap}px");
            // 数那一行宽版式 44px、窄版式 24px
            let row = match (stats.len(), compact) {
                (0, _) => 0.0,
                (_, true) => 24.0,
                (_, false) => 44.0,
            };
            let slack = top("PageHero::note")
                - bottom("PageHero::title")
                - row;
            assert!(
                (0.0..=30.0).contains(&slack),
                "{what}: 离上面 {slack}px"
            );
        }
    }
}

/// 听得最多的那首与说明占同一行的位置,一样不贴按钮;窄版式不写它。
#[test]
fn the_favourite_stays_off_the_buttons_too() {
    testing::init_no_event_loop();
    let ui = liked_window(false, 1200.0);
    write_facts(&ui, &[("977", "首")], "", true);
    let favourite = element(&ui, "PageHero::favourite");
    let buttons = element(&ui, "PageHero::buttons");
    let gap = buttons.absolute_position().y
        - favourite.absolute_position().y
        - favourite.size().height;
    assert!(gap >= 13.5, "离按钮 {gap}px");

    let ui = liked_window(true, 420.0);
    write_facts(&ui, &[("977", "首")], "", true);
    assert!(!present(&ui, "PageHero::favourite"));
}

/// 个人、设置、已屏蔽没有数也没有按钮,海报比音乐页的矮一截。
#[test]
fn pages_without_numbers_have_a_shorter_poster() {
    testing::init_no_event_loop();
    for (compact, width) in [(false, 1200.0), (true, 420.0)]
    {
        let ui = liked_window(compact, width);
        let height =
            |id: &str| element(&ui, id).size().height;
        let music = height("MusicPage::hero");
        for (destination, id) in [
            (7, "ProfilePage::hero"),
            (8, "SettingsPage::hero"),
            (9, "BlockedPage::hero"),
        ] {
            ui.global::<Shell>()
                .set_destination(destination);
            let plain = height(id);
            assert!(
                plain <= music - 24.0,
                "{id}: {plain} 对 {music}"
            );
        }
    }
}

// ── 电台一首都没有时 ──

/// 空状态说清怎么填上它,给一颗「加载新歌」;正在取时只说正在取。
#[test]
fn an_empty_radio_says_how_to_fill_it() {
    let ui = liked_page(false, 1200.0);
    let asked = radio_loads(&ui);
    let player = ui.global::<Player>();

    let act = || {
        assert!(present(&ui, "MusicPage::no-tracks"));
        element(&ui, "EmptyState::empty-action")
    };
    assert_eq!(
        act().accessible_label().as_deref(),
        Some("加载新歌")
    );
    act().invoke_accessible_default_action();
    assert_eq!(asked.get(), 1);

    let waiting = || {
        assert!(!present(&ui, "MusicPage::no-tracks"));
        element(&ui, "MusicPage::empty-loading")
            .accessible_label()
    };
    player.set_radio_loading(true);
    assert_eq!(waiting().as_deref(), Some("正在取新歌…"));
    player.set_radio_loading(false);
    player.set_tracks_loading(true);
    assert_eq!(waiting().as_deref(), Some("正在取新歌…"));
}

/// 「已听过」那一面空着是另一回事:那里加载不出听过的歌,给的是回到新歌那一面。
#[test]
fn an_empty_heard_radio_leads_back_to_new_songs() {
    let ui = liked_page(false, 1200.0);
    let loads = radio_loads(&ui);
    let player = ui.global::<Player>();
    player.set_radio_heard(true);
    // 新歌在路上与这一面无关
    player.set_radio_loading(true);
    let (turns, count) = tally();
    player.on_radio_toggle_heard(count);

    let back = element(&ui, "EmptyState::empty-action");
    assert_eq!(
        back.accessible_label().as_deref(),
        Some("回到新歌")
    );
    back.invoke_accessible_default_action();
    assert_eq!((loads.get(), turns.get()), (0, 1));
}

/// 打开每日推荐滚到在放的那首:海报仍展开着,人自己往下滚才收。
#[test]
fn only_a_hand_scroll_folds_the_poster() {
    testing::init_no_event_loop();
    let ui = crate::another_signed_in(false);
    ui.window()
        .set_size(slint::LogicalSize::new(1280.0, 800.0));
    ui.global::<Shell>().set_destination(0);
    let rows: Vec<_> = (0..40)
        .map(|n| crate::track_row(&n.to_string()))
        .collect();
    ui.global::<Player>()
        .set_tracks(ModelRc::new(VecModel::from(rows)));
    let _ = present(&ui, "MusicPage::track-list");

    let player = ui.global::<Player>();
    player.set_list_scroll_to(560.0);
    player.set_list_scroll_seq(
        player.get_list_scroll_done() + 1,
    );
    testing::mock_elapsed_time(Duration::from_millis(100));
    let _ = present(&ui, "MusicPage::track-list");
    assert_near(
        player.get_list_scroll_y(),
        -560.0,
        "滚到在放的那首",
    );
    assert!(!ui.global::<Poster>().get_folded());

    let at = element(&ui, "MusicPage::track-list")
        .absolute_position();
    let wheel = |delta_y| {
        ui.window().dispatch_event(
            slint::platform::WindowEvent::PointerScrolled {
                position: slint::LogicalPosition::new(
                    at.x + 40.0,
                    at.y + 40.0,
                ),
                delta_x: 0.0,
                delta_y,
            },
        );
        for _ in 0..10 {
            testing::mock_elapsed_time(
                Duration::from_millis(100),
            );
            let _ = present(&ui, "MusicPage::track-list");
        }
    };
    wheel(120.0);
    assert!(
        !ui.global::<Poster>().get_folded(),
        "往回滚不该收"
    );
    wheel(-200.0);
    assert!(ui.global::<Poster>().get_folded());
}
