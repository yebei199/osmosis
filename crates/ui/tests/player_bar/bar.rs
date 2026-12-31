//! 主条本身:一根条到处一样、窄了让位的是曲名、封面兼任播放页的进出口,
//! 以及播放页那根与页内同尺寸。

use super::*;

// ============ 一根条到处一样(#85)============

/// 五处页面都摆同一根条:首页、个人主页、设置、音乐页,以及播放页覆层。
/// 改版前非音乐页那颗是另一套内容(少上一曲、少时间),换页就换了根条。
#[test]
fn every_page_carries_the_same_bar() {
    let ui = playing_app();

    for tab in PAGE_TABS {
        ui.global::<Shell>().set_destination(tab);
        assert!(
            present(&ui, "PlayerBar::capsule"),
            "tab {tab} 上该有控制条"
        );
    }

    ui.global::<Shell>().set_play_page_open(true);
    assert!(
        !ids(&ui, "PlayerBar::capsule").is_empty(),
        "播放页覆层上也该有同一根条"
    );
}

/// 条高、圆环直径、按键直径、封面尺寸在所有页面上完全相同。
/// 此前是六档条高、五档圆环 —— 这条把「不统一」钉成可回归的数字。
#[test]
fn the_bar_geometry_is_identical_everywhere() {
    let ui = playing_app();
    let mut seen: Vec<(i32, f32, f32, f32, f32)> = vec![];

    for tab in PAGE_TABS {
        ui.global::<Shell>().set_destination(tab);
        let (_, _, _, h) = bar_box(&ui).expect("该有条");
        seen.push((
            tab,
            h,
            ring_width(&ui),
            key_width(&ui, "上一首"),
            key_width(&ui, "下一首"),
        ));
    }

    let first = seen[0];
    for row in &seen[1..] {
        assert_eq!(
            (row.1, row.2, row.3, row.4),
            (first.1, first.2, first.3, first.4),
            "tab {} 的条高/环径/键径与 tab {} 不一致:{row:?} vs {first:?}",
            row.0,
            first.0
        );
    }
}

/// 条身左右内缩在所有调用点相同。此前三处 16 / 24 / 32px,切页时边沿在跳。
#[test]
fn the_bar_inset_is_identical_everywhere() {
    let ui = playing_app();
    let window_w = ui.window().size().width as f32
        / ui.window().scale_factor();
    let mut insets: Vec<(i32, f32)> = vec![];

    for tab in PAGE_TABS {
        ui.global::<Shell>().set_destination(tab);
        let (x, _, w, _) = bar_box(&ui).expect("该有条");
        // 右内缩;左内缩由居中保证与它相等。
        insets.push((tab, window_w - (x + w)));
    }

    let first = insets[0].1;
    for (tab, inset) in &insets[1..] {
        assert!(
            (inset - first).abs() < 0.5,
            "tab {tab} 的内缩 {inset} 与 tab {} 的 {first} 不一致",
            insets[0].0
        );
    }
}

/// 每一页都能切上一首。改版前迷你形态压根没有这颗键,
/// 在设置页想切回上一首是做不到的。
#[test]
fn previous_track_is_reachable_from_every_page() {
    let ui = playing_app();

    for tab in PAGE_TABS {
        ui.global::<Shell>().set_destination(tab);
        assert!(
            key(&ui, "上一首").is_some(),
            "tab {tab} 上该能切上一首"
        );
    }
}

/// 手机的主条上没有上一首,它在抽屉里:真按一下就切。
#[test]
fn a_phone_reaches_the_previous_track_through_the_drawer() {
    let ui = phone_with_drawer();
    let (asked, count) = tally();
    ui.global::<Player>().on_prev_track(count);

    let previous =
        key(&ui, "上一首").expect("抽屉里该有上一首");
    click_at(&ui, &previous);

    assert_eq!(asked.get(), 1);
}

/// 窄容器下条不溢出,让位的是曲名那一列而不是按键。
/// 钉 #68 那次挤爆回归:一行塞不下时按钮会被推出屏外。
#[test]
fn a_narrow_container_shrinks_the_title_not_the_keys() {
    let ui = playing_app();
    ui.global::<Shell>().set_destination(0);
    narrow(&ui);

    let window_w = ui.window().size().width as f32
        / ui.window().scale_factor();
    for label in ["播放", "下一首", "更多"] {
        let k = key(&ui, label)
            .unwrap_or_else(|| panic!("找不到「{label}」"));
        let right =
            k.absolute_position().x + k.size().width;
        assert!(
            right <= window_w,
            "紧凑版式里「{label}」右缘 {right} 超出窗宽 {window_w}"
        );
    }
}

/// 窄到只放得下一样时,留下的是曲名而不是时间读数。
/// 位置本来就有进度轨在报,而「在放哪首」没有第二个出处。
/// 两次实拍才试出这个顺序:时间跟歌手串一行会被末尾吃掉,
/// 给时间一个不让位的槽又会把曲名压成一个省略号。
#[test]
fn a_narrow_bar_keeps_the_title_and_drops_the_clock() {
    let ui = playing_app();
    ui.global::<Shell>().set_destination(0);
    narrow(&ui);

    let title = ids(&ui, "PlayerBar::title")
        .into_iter()
        .next()
        .expect("找不到曲名");
    assert!(
        title.size().width > 60.0,
        "窄档下曲名该还剩得下几个字,实得 {}",
        title.size().width
    );
    assert!(
        !present(&ui, "PlayerBar::clock"),
        "窄到放不下时时间该整格收起,而不是留个被切断的读数"
    );
}

/// 条贴着窗口右边与底边,没有缝;封面从条的左上角起,上下顶满。
#[test]
fn the_bar_is_flush_with_the_window_and_its_cover() {
    let ui = playing_app();
    for width in [1440.0, 860.0, 420.0] {
        resize(&ui, width);
        let (x, y, w, h) = bar_box(&ui).expect("该有条");
        assert!((x + w - width).abs() < 0.5, "{width}");
        let floor = if width < 600.0 {
            crate::element(&ui, "MainWindow::bottom-bar")
                .absolute_position()
                .y
        } else {
            900.0
        };
        assert!((y + h - floor).abs() < 0.5, "{width}");

        let cover = crate::element(&ui, "PlayerBar::cover");
        let at = cover.absolute_position();
        assert_eq!((at.x, at.y), (x, y), "{width}");
        assert_eq!(cover.size().height, h, "{width}");
        assert_eq!(cover.size().width, h, "{width}");
    }
}

/// 歌名再长也不压到按键,按键之间、按键与窗口边也不相压;宽窄各种版式都量一遍。
/// 播放页里的条比页面上的宽,也一样。
#[test]
fn a_long_title_never_reaches_the_keys() {
    let ui = playing_app();
    let long =
        "とても長い曲名 A Very Long Title ".repeat(12);
    ui.global::<ui::Viz>()
        .set_now_title(long.as_str().into());
    ui.global::<ui::Viz>()
        .set_now_artists(long.as_str().into());
    for open in [false, true] {
        ui.global::<Shell>().set_play_page_open(open);
        for width in [
            360.0, 420.0, 610.0, 760.0, 830.0, 1000.0,
            1280.0, 1440.0, 2200.0,
        ] {
            resize(&ui, width);
            assert_row_is_clear(
                &ui,
                &format!("宽 {width} 播放页={open}"),
            );
        }
    }
}

/// 从歌名起,上排的东西一个挨一个往右排,都在窗口里,都在波形上面。
#[track_caller]
fn assert_row_is_clear(ui: &MainWindow, what: &str) {
    let mut row = vec![(
        "歌名",
        crate::element(ui, "PlayerBar::title"),
    )];
    for label in [
        "上一首",
        "播放",
        "下一首",
        "喜欢",
        "随机播放",
        "循环: 关",
        "在哪放",
        "更多",
    ] {
        row.extend(key(ui, label).map(|key| (label, key)));
    }
    assert!(row.len() >= 4, "{what}: 键不齐");
    let wave = crate::element(ui, "ProgressBar::groove")
        .absolute_position()
        .y;
    let mut edge = 0.0;
    for (label, item) in &row {
        let at = item.absolute_position();
        assert!(
            at.x >= edge - 0.5,
            "{what}: {label} 从 {} 起,前一个到 {edge}",
            at.x
        );
        edge = at.x + item.size().width;
        assert!(
            at.y + item.size().height <= wave,
            "{what}: {label} 压到了波形"
        );
    }
    let window = ui.window().size().width as f32;
    assert!(edge <= window, "{what}: 出了窗口");
    let title = row[0].1.size().width;
    assert!(title > 90.0, "{what}: 歌名只剩 {title}");
}

/// 等着的时候,放到哪的那一格说在等什么;手机上没有那一格,歌手那一行让出来。
#[test]
fn waiting_is_said_where_the_clock_is() {
    let ui = playing_at(1000.0);
    let player = ui.global::<Player>();
    player.set_elapsed_text("1:23".into());
    player.set_total_text("3:41".into());
    let says = |text: &str| {
        testing::ElementHandle::find_by_accessible_label(
            &ui, text,
        )
        .count()
            > 0
    };
    assert!(says("1:23") && says("3:41"));

    player.set_now_loading(true);
    assert!(says("加载中…") && !says("1:23"));
    assert!(says("3:41"), "总长不该跟着没了");
    player.set_now_loading(false);
    player.set_buffering(true);
    assert!(says("缓冲中…"));
    player.set_download_percent(42);
    assert!(says("缓冲 42%"));

    ui.global::<ui::Viz>().set_now_artists("歌手".into());
    narrow(&ui);
    assert!(says("缓冲 42%") && !says("歌手"));
    player.set_download_percent(-1);
    player.set_buffering(false);
    assert!(says("歌手"));
}

/// 随机、循环开着时多一颗点:开没开不只差颜色(docs/adr/0029)。
#[test]
fn a_lit_key_differs_by_shape() {
    let ui = playing_at(1440.0);
    let dots = || ids(&ui, "BarKey::lit-dot").len();
    assert_eq!(dots(), 0);
    ui.global::<Player>().set_shuffle_on(true);
    assert_eq!(dots(), 1);
    ui.global::<Player>().set_loop_mode(1);
    assert_eq!(dots(), 2);
}

/// 宽到放得下时,时间读数在场。
#[test]
fn a_wide_bar_shows_the_clock() {
    let ui = playing_app();
    ui.global::<Shell>().set_destination(0);
    ui.window()
        .set_size(slint::LogicalSize::new(1440.0, 900.0));
    assert!(
        present(&ui, "PlayerBar::clock"),
        "宽版式下该看得见时间读数"
    );
}

/// 没歌时哪一页都不摆条。空壳会让人以为点它能开始放。
#[test]
fn no_bar_anywhere_without_a_track() {
    let ui = playing_app();
    ui.global::<Player>().set_has_track(false);

    for tab in PAGE_TABS {
        ui.global::<Shell>().set_destination(tab);
        assert!(
            !present(&ui, "PlayerBar::capsule"),
            "tab {tab} 上没歌不该摆条"
        );
    }
}

/// 三面轮换退场:面号、指示点、翻面手势都不该还在。
/// 留着任何一个,就还有第二种「条现在长什么样」。
#[test]
fn the_three_face_rotation_is_gone() {
    let ui = playing_app();
    ui.global::<Shell>().set_destination(0);

    for label in ["翻到播放", "翻到模式", "翻到同播"]
    {
        assert!(
            key(&ui, label).is_none(),
            "指示点「{label}」该随三面轮换一起退场"
        );
    }
    assert!(
        !present(&ui, "PlayerBar::flip-touch"),
        "翻面手势该退场"
    );
}

// ============ 封面兼任播放页进出口(#85)============

/// 条外点封面展开播放页,播放页里点封面收起。一个入口管两个方向,
/// 专用的 ▲/▼ 键随之退场。
#[test]
fn the_cover_toggles_the_play_page() {
    let ui = playing_app();
    ui.global::<Shell>().set_destination(0);

    // 钉到封面元素本身:此前有一颗专用箭头键也叫这个标签,
    // 只按标签找会匹配到它,测不出「封面兼任入口」。
    assert!(
        present(&ui, "PlayerBar::cover"),
        "封面该是个具名元素,它就是播放页的进出口"
    );
    let cover = ids(&ui, "PlayerBar::cover")
        .into_iter()
        .next()
        .expect("找不到封面");
    assert_eq!(
        cover.accessible_label().as_deref(),
        Some("展开播放页"),
        "条外时封面该报成展开播放页"
    );
    cover.invoke_accessible_default_action();
    assert!(
        ui.global::<Shell>().get_play_page_open(),
        "点封面该展开播放页"
    );

    let cover = ids(&ui, "PlayerBar::cover")
        .into_iter()
        .next()
        .expect("找不到封面");
    assert_eq!(
        cover.accessible_label().as_deref(),
        Some("收起播放页"),
        "播放页里同一个封面该翻成收起"
    );
    cover.invoke_accessible_default_action();
    assert!(
        !ui.global::<Shell>().get_play_page_open(),
        "再点该收起"
    );
}

/// 播放页上只剩一套 seek 面。此前条上的横轨与右缘竖向滑条并存,
/// 两套槽宽、颜色、把手规则,而只有竖的那条报 slider 角色。
#[test]
fn the_play_page_has_exactly_one_seek_surface() {
    let ui = playing_app();
    ui.global::<Shell>().set_destination(0);
    ui.global::<Shell>().set_play_page_open(true);

    assert!(
        !present(&ui, "PlayPage::seek-slider"),
        "竖向进度条该退场,seek 只归条上那道轨"
    );
}

/// 时间读数全应用只剩一份。播放页此前在条上和右缘各显示一次,
/// 两种字体两种颜色。
#[test]
fn the_time_readout_appears_once() {
    let ui = playing_app();
    ui.global::<Shell>().set_destination(0);
    ui.global::<Shell>().set_play_page_open(true);

    assert!(
        !present(&ui, "PlayPage::play-time-readout"),
        "播放页右缘那份时间读数该退场"
    );
}

// ============ 播放页那根条与页内同尺寸 ============

/// 播放页覆层上的条与页内那根同高:两处读同一份 `BarMetrics`。条身的 GPU 背景
/// 随环形极光一起退役(docs/adr/0038),尺寸回写的两个槽也就没了,这里钉的是
/// 两处仍是同一个数。
#[test]
fn the_play_page_bar_matches_the_page_bar() {
    let ui = playing_app();
    ui.global::<Shell>().set_destination(0);
    let (_, _, _, page_h) =
        bar_box(&ui).expect("页内该有条");

    ui.global::<Shell>().set_play_page_open(true);
    let heights: Vec<f32> = ids(&ui, "PlayerBar::capsule")
        .iter()
        .map(|h| h.size().height)
        .collect();
    assert!(!heights.is_empty(), "播放页覆层上该有条");
    assert!(
        heights.iter().all(|h| *h == page_h),
        "播放页的条高 {heights:?} 与页内 {page_h} 不一致"
    );
}

/// 列表从条底下过去,点条上没有键的地方不能点到底下那一行。
#[test]
fn a_click_on_the_bar_never_reaches_the_row_beneath() {
    let ui = playing_app();
    ui.window()
        .set_size(slint::LogicalSize::new(1000.0, 700.0));
    ui.global::<Shell>().set_destination(3);
    crate::show_tracks(
        &ui,
        (0..40)
            .map(|i| crate::track_row(&i.to_string()))
            .collect(),
    );
    let (played, count) = tally();
    ui.global::<Player>().on_play(move |_| count());

    let title = ids(&ui, "PlayerBar::title")
        .into_iter()
        .next()
        .expect("找不到曲名");
    let at = title.absolute_position().y;
    assert!(
        ids(&ui, "TrackList::touch").iter().any(|row| {
            let top = row.absolute_position().y;
            (top..top + row.size().height).contains(&at)
        }),
        "条底下该有一行歌,否则这条测试什么也没测"
    );
    click_at(&ui, &title);

    assert_eq!(played.get(), 0, "点条点到了底下那一行");
}
