//! 分组条与筛选(#160)。

use similar_asserts::assert_eq;

use super::super::fixtures::*;
use super::super::*;
use super::shown_ids;

/// 一批带歌手与标签的歌:a 甲+乙、b 甲、c 丙(标签「夜」)。
pub(super) fn faceted_batch() -> TracksDto {
    let mut a = track_with_id("a");
    a.artists = vec!["甲".into(), "乙".into()];
    let mut b = track_with_id("b");
    b.artists = vec!["甲".into()];
    let mut c = track_with_id("c");
    c.artists = vec!["丙".into()];
    c.facets.tags = vec!["夜".into()];
    TracksDto {
        tracks: vec![a, b, c],
        unavailable: 0,
        hidden: 0,
    }
}

/// 摆进一个视图,并接上分组条。
pub(super) fn faceted_window(
    source: ViewSource,
) -> (MainWindow, Deck) {
    let (ui, deck) = deck_window();
    facets::bind(&ui, &deck);
    let (_ticket, shown) = deck.views.begin(source);
    project(&ui, &deck, shown);
    show(&ui, &deck, faceted_batch());
    (ui, deck)
}

pub(super) fn headers(ui: &MainWindow) -> Vec<String> {
    ui.global::<Player>()
        .get_tracks()
        .iter()
        .filter(|row| row.header)
        .map(|row| {
            format!("{} {}", row.title, row.duration)
        })
        .collect()
}

pub(super) fn queue_ids(deck: &Deck) -> Vec<String> {
    deck.tracks
        .borrow()
        .iter()
        .map(|track| track.id.clone())
        .collect()
}

pub(super) fn chip_index(
    ui: &MainWindow,
    text: &str,
) -> i32 {
    ui.global::<Player>()
        .get_chips()
        .iter()
        .position(|chip| {
            format!("{} {}", chip.text, chip.count) == text
        })
        .map(|at| at as i32)
        .unwrap_or_else(|| {
            panic!("没有「{text}」这个 chip")
        })
}

fn group_by_artist(ui: &MainWindow) {
    ui.global::<Player>().invoke_set_grouping(
        app_core::facets::Facet::Artist.index(),
    );
}

/// 按歌手分:堆数等于歌手去重数,多歌手的歌进每一堆,队列里只排一次。
#[test]
fn grouping_by_artist_makes_one_pile_per_artist() {
    let (ui, deck) = faceted_window(ViewSource::Daily);
    assert!(ui.global::<Player>().get_facets_enabled());

    group_by_artist(&ui);

    assert_eq!(
        headers(&ui),
        vec!["甲 2 首", "丙 1 首", "乙 1 首"],
        "三位歌手就是三堆,按堆大小排"
    );
    assert_eq!(ui.global::<Player>().get_pile_count(), 3);
    assert_eq!(queue_ids(&deck), vec!["a", "b", "c"]);
}

/// chip 筛掉的歌既不在列表上、也不进队列;换了视图,选中的 chip 清掉。
#[test]
fn a_chip_filters_the_rows_and_the_queue() {
    let (ui, deck) = faceted_window(ViewSource::Daily);

    ui.global::<Player>()
        .invoke_toggle_chip(chip_index(&ui, "夜 1"));

    assert_eq!(shown_ids(&ui), vec!["c"]);
    assert_eq!(queue_ids(&deck), vec!["c"]);
    assert_eq!(ui.global::<Player>().get_chosen_count(), 1);

    let (_ticket, shown) =
        deck.views.begin(ViewSource::Recent);
    project(&ui, &deck, shown);
    show(&ui, &deck, faceted_batch());
    assert_eq!(ui.global::<Player>().get_chosen_count(), 0);
    assert_eq!(shown_ids(&ui), vec!["a", "b", "c"]);
}

/// 折起来的堆只剩堆头;再点一次展开。
#[test]
fn a_collapsed_pile_keeps_only_its_header() {
    let (ui, _deck) = faceted_window(ViewSource::Daily);
    group_by_artist(&ui);

    ui.global::<Player>().invoke_toggle_pile("甲".into());
    assert_eq!(shown_ids(&ui), vec!["", "", "c", "", "a"]);

    ui.global::<Player>().invoke_toggle_pile("甲".into());
    assert_eq!(
        shown_ids(&ui),
        vec!["", "a", "b", "", "c", "", "a"]
    );
}

/// 搜索结果不是歌单:不挂分组条,选着的分组也不作用在它上面。
#[test]
fn search_results_are_not_grouped() {
    let (ui, deck) = faceted_window(ViewSource::Daily);
    group_by_artist(&ui);

    let (_ticket, shown) =
        deck.views.begin(ViewSource::Search("x".into()));
    project(&ui, &deck, shown);
    show(&ui, &deck, faceted_batch());

    assert!(!ui.global::<Player>().get_facets_enabled());
    assert_eq!(shown_ids(&ui), vec!["a", "b", "c"]);
}

/// 电台区也是歌单视图(主路由确认):挂分组条,分组作用在它上面。
#[test]
fn the_radio_list_is_grouped_too() {
    let (ui, _deck) = faceted_window(ViewSource::Radio);

    assert!(ui.global::<Player>().get_facets_enabled());
    group_by_artist(&ui);
    assert_eq!(ui.global::<Player>().get_pile_count(), 3);
}

/// 喜爱度那一格:正的往右、负的往左,长短是千分之几开方;没表态也没听过的留空,
/// 听过而正好是 0 的写 0。
#[test]
fn the_affinity_cell_leans_by_the_square_root() {
    for (verdict, skip_rate, score, lean, text) in [
        (Some(1), None, 250, 0.5, "+250"),
        (Some(-1), None, -640, -0.8, "\u{2212}640"),
        (None, Some(0), 90, 0.3, "+90"),
        (None, Some(100), -10, -0.1, "\u{2212}10"),
        (None, Some(0), 0, 0.0, "0"),
        (None, None, 0, 0.0, ""),
    ] {
        let (leaned, said) = facets::affinity_cell(
            &app_core::TrackFacetsDto {
                verdict,
                skip_rate,
                score,
                ..Default::default()
            },
        );
        assert_eq!(said, text);
        assert!(
            (leaned - lean).abs() < 1e-6,
            "{text}: {leaned}"
        );
    }
}

/// 表态之后只有这一首的行跟着变,那一列随之摆出来;切走再回来还是新的。
#[test]
fn a_new_score_updates_its_rows_and_every_view() {
    let (ui, deck) = faceted_window(ViewSource::Recent);
    let (ticket, _) = deck.views.begin(ViewSource::Recent);
    deck.views.accept(&ticket, faceted_batch(), true);
    group_by_artist(&ui);
    let player = ui.global::<Player>();
    assert!(!player.get_affinity_known());

    // a 有两位歌手,分在两堆里
    player.invoke_affinity_changed("a".into(), 1, 400);

    let scores = || -> Vec<(String, String)> {
        player
            .get_tracks()
            .iter()
            .filter(|row| !row.affinity_text.is_empty())
            .map(|row| {
                (row.id.into(), row.affinity_text.into())
            })
            .collect()
    };
    let twice: Vec<(String, String)> =
        vec![("a".into(), "+400".into()); 2];
    assert!(player.get_affinity_known());
    assert_eq!(scores(), twice);

    let shown = deck.views.show(ViewSource::Recent);
    project(&ui, &deck, shown);
    assert_eq!(scores(), twice);
}
