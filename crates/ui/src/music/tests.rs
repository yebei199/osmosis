use similar_asserts::assert_eq;

#[cfg(not(target_arch = "wasm32"))]
mod daily;
mod dispatch;
#[cfg(not(target_arch = "wasm32"))]
mod downloads;
mod feed;
mod group;
#[cfg(not(target_arch = "wasm32"))]
mod grouping;
#[cfg(not(target_arch = "wasm32"))]
mod lyrics;
#[cfg(not(target_arch = "wasm32"))]
mod no_source;
#[cfg(not(target_arch = "wasm32"))]
mod radio;
#[cfg(not(target_arch = "wasm32"))]
mod restore;
#[cfg(not(target_arch = "wasm32"))]
mod roster;
#[cfg(not(target_arch = "wasm32"))]
mod shuffle;
mod views;

use super::fixtures::*;
use super::*;
use crate::{Shell, Viz};
#[cfg(not(target_arch = "wasm32"))]
use grouping::{faceted_batch, faceted_window};

/// 边长 `side` 的纯色封面像素,只用来分辨是哪一张。
fn pixels(side: u32) -> crate::viz::CoverPixels {
    crate::viz::CoverPixels {
        width: side,
        height: side,
        rgba: vec![0; (side * side * 4) as usize],
    }
}

/// 界面上已经摆着一句歌词的样子。
#[cfg(not(target_arch = "wasm32"))]
fn show_lyric(ui: &MainWindow, text: &str) {
    ui.global::<Viz>().set_lyric_rows(slint::ModelRc::new(
        slint::VecModel::from(vec![crate::LyricRow {
            text: text.into(),
            ..Default::default()
        }]),
    ));
}

#[cfg(not(target_arch = "wasm32"))]
fn shown_lyric_rows(ui: &MainWindow) -> usize {
    use slint::Model;
    ui.global::<Viz>().get_lyric_rows().row_count()
}

/// 听了多久只累加正常走过的那几段:往前拖、往回拖的那一下都不算。
#[test]
fn the_listen_clock_skips_seeks() {
    use core::time::Duration;
    let secs = Duration::from_secs;

    let clock = [1, 2, 3, 150, 151, 20, 21]
        .into_iter()
        .fold(ListenClock::default(), |clock, at| {
            clock.observe(secs(at))
        });

    // 0→1→2→3 记 3 秒,3→150 是往前拖,150→151 记 1 秒,151→20 往回拖,20→21 记 1 秒
    assert_eq!(clock.listened_ms(), 5_000);
}

/// 出声那一刻报一次,之后放着的每一秒都不再报。
///
/// 轮询每秒经过这里一次,不去重的话一首三分钟的歌会报出一百八十次播放。
#[test]
fn a_start_is_reported_once_and_not_every_tick() {
    let mut last = None;
    assert_eq!(
        play_to_report(
            &PlaybackState::Loading(track_with_id("1")),
            &mut last
        ),
        None,
        "还在取流,不算一次播放"
    );

    let started = play_to_report(
        &PlaybackState::Playing(track_with_id("1")),
        &mut last,
    );
    assert_eq!(
        started,
        Some(("netease".to_owned(), "1".to_owned())),
        "出声了就报,身份是 (平台, 平台内 id)"
    );

    assert_eq!(
        play_to_report(
            &PlaybackState::Playing(track_with_id("1")),
            &mut last
        ),
        None,
        "同一首还在放,不重复报"
    );
}

/// 换一首就再报一次。
#[test]
fn each_track_is_reported_on_its_own() {
    let mut last = None;
    play_to_report(
        &PlaybackState::Playing(track_with_id("1")),
        &mut last,
    );
    assert_eq!(
        play_to_report(
            &PlaybackState::Playing(track_with_id("2")),
            &mut last
        ),
        Some(("netease".to_owned(), "2".to_owned()))
    );
}

/// 重放同一首要能再报一次:重新点会先经过 Loading,记忆在那时清掉。
///
/// 不清的话「单曲循环」整晚只记一次播放,而它确实放了一整晚。
#[test]
fn replaying_the_same_track_is_a_second_play() {
    let mut last = None;
    play_to_report(
        &PlaybackState::Playing(track_with_id("1")),
        &mut last,
    );
    play_to_report(
        &PlaybackState::Loading(track_with_id("1")),
        &mut last,
    );
    assert_eq!(
        play_to_report(
            &PlaybackState::Playing(track_with_id("1")),
            &mut last
        ),
        Some(("netease".to_owned(), "1".to_owned()))
    );
}

/// 没放成的不算播放:取流失败停在 Failed,报出去就是假数字。
#[test]
fn a_failed_start_is_not_a_play() {
    let mut last = None;
    assert_eq!(
        play_to_report(
            &PlaybackState::Failed("取流失败".into()),
            &mut last
        ),
        None
    );
    assert_eq!(
        play_to_report(&PlaybackState::Idle, &mut last),
        None
    );
}

/// **备好的那一份只认它自己那一首。**
///
/// 备下一首的时候用户可能改主意:点了列表里别的歌,或者洗了牌。认错了会放出
/// 一首根本没点过的歌 —— 而且界面显示的还是对的那一首,查起来极其别扭。
#[test]
fn a_prefetched_track_is_only_used_for_its_own_track() {
    let slot =
        RefCell::new(Some(("2".to_owned(), "备好的源")));

    assert!(
        take_prefetched(&slot, "7").is_none(),
        "id 对不上,不许拿来用"
    );
    assert!(
        slot.borrow().is_none(),
        "对不上的那一份要就地丢掉,不能留着占一条下载"
    );

    let slot =
        RefCell::new(Some(("2".to_owned(), "备好的源")));
    assert_eq!(
        take_prefetched(&slot, "2"),
        Some("备好的源")
    );
    assert!(
        take_prefetched(&slot, "2").is_none(),
        "同一份不该被交出两次"
    );
}

/// 九个编号各自认出自己的目的地,认不出的落回每日推荐 ——
/// 那是开局那一页,总比留在原地什么都不发生强。
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn each_section_knows_what_to_load() {
    use super::Section;

    assert_eq!(Section::from_index(0), Section::Daily);
    assert_eq!(Section::from_index(1), Section::Playlists);
    assert_eq!(Section::from_index(2), Section::Search);
    assert_eq!(Section::from_index(3), Section::Recent);
    assert_eq!(Section::from_index(4), Section::Radio);
    assert_eq!(Section::from_index(5), Section::Downloads);
    assert_eq!(Section::from_index(6), Section::Liked);
    assert_eq!(Section::from_index(7), Section::Profile);
    assert_eq!(Section::from_index(8), Section::Settings);
    assert_eq!(Section::from_index(9), Section::Blocked);
    assert_eq!(Section::from_index(99), Section::Daily);
    assert_eq!(Section::from_index(-1), Section::Daily);
}

/// 只有推荐分区会戳上「今天拉过了」。
///
/// 这个日期是「进 Music 页要不要替用户拉一次」的唯一判据(见 `daily_is_due`)。
/// 别的分区顺手把它戳上的话,当天的推荐就再也拉不起来了 —— 页面一直空着,
/// 而没有任何东西会报错。
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn only_the_daily_section_stamps_the_day() {
    let (ui, deck) = deck_window();
    let weak = ui.as_weak();

    for section in [1, 2, 3, 6, 7, 8, 9] {
        load_section(&weak, &deck, section);
        assert!(
            deck.last_daily.get().is_none(),
            "第 {section} 个分区不该戳「今天拉过推荐了」"
        );
    }

    load_section(&weak, &deck, 0);
    assert_eq!(
        deck.last_daily.get(),
        Some(daily_day(chrono::Utc::now())),
        "推荐分区要戳上今天,否则一失败就会每次进页面都重打一次"
    );
}

/// 认不出的编号落回推荐,而不是留在原地什么都不发生。
///
/// 编号是 `musicnav.slint` 里那份列表的下标,两处手工对齐 —— 那边加一项、
/// 这里漏了一个分支时,用户点下去看到的是一片空白。
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn an_unknown_section_falls_back_to_the_daily_one() {
    let (ui, deck) = deck_window();

    load_section(&ui.as_weak(), &deck, 99);

    assert_eq!(
        deck.last_daily.get(),
        Some(daily_day(chrono::Utc::now())),
        "认不出的编号该当推荐处理"
    );
}

// ── 起播那一刻的界面([`play_current`])──
//
// 取直链、解码、出声全在 spawn 出去的协程里,测试里那一段不进来。这里钉的是
// 它**同步**做完的那一段:界面在等待的那几百毫秒里长什么样。上一首的残留
// (封面、歌词、场景、极光)若没在这一刻清掉,新歌会顶着旧图放完整首。

/// 带封面的一首歌 —— 起播时那条取封面的支线要靠它才走得到。
#[cfg(not(target_arch = "wasm32"))]
fn track_with_cover(id: &str) -> TrackDto {
    TrackDto {
        cover: Some(format!("https://cdn/{id}.jpg")),
        ..track_with_id(id)
    }
}

/// 一批歌摆进眼前的列表,也当作在放的那一批,停在第 `at` 首。
///
/// 经 show 摆上去:列表的行由分组状态投影(#160),只写 deck.tracks 不上屏。
#[cfg(not(target_arch = "wasm32"))]
fn show_and_queue(
    ui: &MainWindow,
    deck: &Deck,
    tracks: Vec<TrackDto>,
    at: usize,
) {
    show(
        ui,
        deck,
        TracksDto {
            tracks: tracks.clone(),
            unavailable: 0,
            hidden: 0,
        },
    );
    deck.queue.borrow_mut().replace(tracks, at, 0);
}

/// 点下去那一刻就得看见「加载中」,而不是等网络回来才动。
///
/// `spawn_local` 的 future 要到下一轮事件循环才跑,而列表那一行的加载态是
/// 用户手指底下唯一看得见的反馈 —— 晚一帧就等于没有。
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn starting_a_track_shows_it_as_loading_right_away() {
    let (ui, deck) = deck_window();
    let batch =
        vec![track_with_id("a"), track_with_id("b")];
    show_and_queue(&ui, &deck, batch, 0);
    ui.global::<Player>().set_is_playing(true);

    play_current(&ui, &deck);

    let player = ui.global::<Player>();
    assert!(player.get_now_loading(), "该立刻显示加载中");
    assert!(
        !player.get_is_playing(),
        "旧歌已经停了,这一刻没有任何声音在走"
    );
    assert_eq!(player.get_now_id(), "a");
    assert_eq!(
        player.get_playback_text(),
        describe_playback(&PlaybackState::Loading(
            track_with_id("a")
        ))
        .as_str()
    );

    let rows = player.get_tracks();
    assert!(
        rows.row_data(0).expect("第一行该在").loading,
        "点的那一行该标上加载态"
    );
    assert!(
        !rows.row_data(1).expect("第二行该在").loading,
        "别的行不该跟着一起转圈"
    );
}

/// 换歌那一刻把上一首的残留全部清掉。
///
/// 封面要过一趟网络,常常根本取不到(CDN 会过期)。留着旧的那份,新歌就会
/// 顶着上一首的封面、歌词、场景与极光色放完整首 —— 而没有任何东西会去收它。
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn starting_a_track_wipes_what_the_previous_one_left_behind()
 {
    let (ui, deck) = deck_window();
    let batch = vec![track_with_cover("a")];
    show_and_queue(&ui, &deck, batch, 0);

    // 上一首留下的那一摊。
    deck.media.set_art(Arc::new(pixels(2)));
    deck.lyrics.settle(vec![app_core::LyricLineDto {
        start_ms: 0,
        end_ms: 1_000,
        text: "上一首的词".to_owned(),
        translation: None,
    }]);
    show_lyric(&ui, "上一首的词");

    play_current(&ui, &deck);

    assert!(
        deck.media.art().is_none(),
        "锁屏上挂着上一首的封面,比空着更误导"
    );
    assert!(
        deck.lyrics.lines.borrow().is_empty(),
        "旧歌词配新歌,比没有歌词更误导"
    );
    assert_eq!(shown_lyric_rows(&ui), 0);
    assert_eq!(
        ui.global::<Viz>().get_cover_art().size().width,
        0,
        "封面卡该先空着,等新图到了再摆"
    );
    assert_eq!(
        ui.global::<Viz>().get_cover_blur().size().width,
        0,
        "播放页的糊封面背景也该先空着,旧色配新歌一样是误导"
    );
    assert!(
        matches!(
            deck.cover.take(),
            crate::viz::CoverUpdate::Clear
        ),
        "场景该先撤下旧图,而不是挂着上一首"
    );
}

/// 队列是空的就什么都不做。
///
/// 队列放完之后再按播放会走到这里(见 `toggle_play`)。不早退的话,界面会
/// 停在一个永远不会结束的「加载中」上,而根本没有歌在装。
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn an_empty_queue_starts_nothing() {
    let (ui, deck) = deck_window();
    ui.global::<Player>().set_now_loading(false);

    play_current(&ui, &deck);

    assert!(
        !ui.global::<Player>().get_now_loading(),
        "没歌可放,不该摆出一个永远转下去的加载态"
    );
    assert_eq!(ui.global::<Player>().get_now_id(), "");
}

/// 起不来的那一首,加载态要收掉,状态行要说出是为什么。
///
/// 无声卡时 `prepare` 当场认输,整条协程一口气跑到收尾。少了那一段,行上的
/// 转圈会一直转下去 —— 而根本没有东西在装,人只能靠重启才发现。
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn a_track_that_fails_to_start_clears_the_loading_state() {
    let (ui, deck) = deck_window_pumped();
    let batch = vec![track_with_id("a")];
    show_and_queue(&ui, &deck, batch, 0);

    play_current(&ui, &deck);

    let player = ui.global::<Player>();
    assert!(
        !player.get_now_loading(),
        "这一首已经失败了,加载态该收掉"
    );
    assert!(!player.get_is_playing());
    assert_eq!(
        player.get_playback_text(),
        describe_playback(&PlaybackState::Failed(
            "音频设备错误: 测试里没有声卡".to_owned()
        ))
        .as_str(),
        "状态行得说出是为什么起不来"
    );
    assert!(
        !player
            .get_tracks()
            .row_data(0)
            .expect("第一行该在")
            .loading,
        "行上的转圈也该跟着收"
    );
}

/// 三首里放第二首,交回列表的模型;它必须还是起播前的那一个。
#[cfg(not(target_arch = "wasm32"))]
#[track_caller]
fn play_second_of_three(
    ui: &MainWindow,
    deck: &Deck,
    why: &str,
) -> slint::ModelRc<crate::TrackRow> {
    let tracks = batch(&["a", "b", "c"]).tracks;
    show_and_queue(ui, deck, tracks, 1);
    let model = ui.global::<Player>().get_tracks();

    play_current(ui, deck);

    let now = ui.global::<Player>().get_tracks();
    assert!(now == model, "{why}");
    now
}

/// 起播时标加载态只改那一行,不整表重建(#137 ⑥)。
///
/// 整表重建一次要把近千行重新格式化、重标红心、重摆封面,而起播一首要建两次
/// (标上、收掉)。模型换掉还会让行元素整批重建 —— 手指底下那一行正被按着时,
/// 那一下点击就没了。
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn marking_the_loading_row_keeps_the_list_model() {
    let (ui, deck) = deck_window();
    let now = play_second_of_three(
        &ui,
        &deck,
        "标加载态把整张列表的模型换掉了",
    );
    assert!(now.row_data(1).expect("第二行该在").loading);
    assert!(!now.row_data(0).expect("第一行该在").loading);
}

/// 收加载态同样只改那一行。
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn clearing_the_loading_row_keeps_the_list_model() {
    let (ui, deck) = deck_window_pumped();
    // 测试里没有声卡,起播当场失败,标上与收掉在这一步里都走完
    let now = play_second_of_three(
        &ui,
        &deck,
        "收加载态把整张列表的模型换掉了",
    );
    assert!(!now.row_data(1).expect("第二行该在").loading);
}

// ── 先画缓存里上次那份,新的回来再换(#123)──
//
// 协程在 pumped 窗口里当场跑完,网络那个 future 被 poll 的那一刻,就是
// 「缓存已经摆上、网络还没回来」的那一刻 —— 探针就插在那里。

#[cfg(not(target_arch = "wasm32"))]
fn batch(ids: &[&str]) -> TracksDto {
    TracksDto {
        tracks: ids
            .iter()
            .map(|id| track_with_id(id))
            .collect(),
        unavailable: 0,
        hidden: 0,
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn shown_ids(ui: &MainWindow) -> Vec<String> {
    ui.global::<Player>()
        .get_tracks()
        .iter()
        .map(|row| row.id.to_string())
        .collect()
}

/// 网络还没回来时列表里已经是上次那份,回来之后换成新的。
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn the_cached_list_is_shown_before_the_network_answers() {
    let (ui, deck) = deck_window_pumped();
    let seen = Rc::new(RefCell::new(Vec::new()));
    let probe = seen.clone();
    let weak = ui.as_weak();

    fetch_cached_into(
        &ui.as_weak(),
        &deck,
        crate::runtime::trace::Action::begin("test-cached"),
        ViewSource::Daily,
        async { Some(batch(&["a"])) },
        async move {
            if let Some(ui) = weak.upgrade() {
                *probe.borrow_mut() = shown_ids(&ui);
            }
            Ok(batch(&["a", "b"]))
        },
    );

    assert_eq!(
        *seen.borrow(),
        vec!["a".to_owned()],
        "等网络的那段时间里,该摆着缓存里上次那份"
    );
    assert_eq!(
        shown_ids(&ui),
        vec!["a".to_owned(), "b".to_owned()],
        "新的回来之后换成新的"
    );
}

/// 新的与上次那份一样就不重建模型:整表重建会把封面与加载态刷一遍。
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn an_unchanged_answer_keeps_the_shown_model() {
    let (ui, deck) = deck_window_pumped();
    let seen = Rc::new(RefCell::new(None));
    let probe = seen.clone();
    let weak = ui.as_weak();

    fetch_cached_into(
        &ui.as_weak(),
        &deck,
        crate::runtime::trace::Action::begin(
            "test-unchanged",
        ),
        ViewSource::Daily,
        async { Some(batch(&["a"])) },
        async move {
            if let Some(ui) = weak.upgrade() {
                *probe.borrow_mut() = Some(
                    ui.global::<Player>().get_tracks(),
                );
            }
            Ok(batch(&["a"]))
        },
    );

    let cached_model =
        seen.borrow().clone().expect("网络那一步没被走到");
    assert!(
        ui.global::<Player>().get_tracks() == cached_model,
        "内容没变,摆着的还该是缓存那一份模型"
    );
}

/// 断网:刷新失败,缓存里那份留在列表里。
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn a_failed_refresh_keeps_the_cached_list() {
    let (ui, deck) = deck_window_pumped();

    fetch_cached_into(
        &ui.as_weak(),
        &deck,
        crate::runtime::trace::Action::begin(
            "test-offline",
        ),
        ViewSource::Daily,
        async { Some(batch(&["a"])) },
        async {
            Err(api::ApiError::Transport(
                "断网了".to_owned(),
            ))
        },
    );

    assert_eq!(
        shown_ids(&ui),
        vec!["a".to_owned()],
        "取不到新的,上次那份得还在"
    );
}

// ── 屏蔽之后重取当前视图(#161)──

/// 屏蔽后重投影电台缓存,保留当前批次与视图,撤销后原曲重新可见。
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn block_refresh_reprojects_the_cached_radio_batch() {
    let (ui, deck) = faceted_window(ViewSource::Radio);
    let (ticket, _) = deck.views.begin(ViewSource::Radio);
    deck.views.accept(&ticket, faceted_batch(), true);
    let rule = app_core::BlockRuleDto {
        id: "blocked-a".into(),
        kind: app_core::BlockKind::Track,
        value: "a".into(),
        label: "歌 a".into(),
    };
    deck.blocks.borrow_mut().push(rule);
    reload_view(&ui, &deck);
    assert_eq!(shown_ids(&ui), vec!["b", "c"]);
    assert_eq!(
        deck.views.current_source(),
        Some(ViewSource::Radio)
    );

    deck.blocks.borrow_mut().clear();
    reload_view(&ui, &deck);
    assert_eq!(shown_ids(&ui), vec!["a", "b", "c"]);
}

/// 屏蔽后各取数视图仍刷新自己的来源,空视图与未缓存电台不伪造曲目。
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn block_refresh_keeps_each_catalog_source() {
    let (ui, deck) = deck_window();
    reload_view(&ui, &deck);
    assert!(deck.views.current_source().is_none());
    for source in [
        ViewSource::Daily,
        ViewSource::Recent,
        ViewSource::Playlist(
            crate::library::playlist::Source::Local,
            "7".into(),
        ),
        ViewSource::Artist("artist".into()),
        ViewSource::Search("song".into()),
        ViewSource::Radio,
    ] {
        deck.views.show(source.clone());
        reload_view(&ui, &deck);
        assert_eq!(
            deck.views.current_source(),
            Some(source)
        );
        assert!(deck.tracks.borrow().is_empty());
    }
}

// ── 自动续播跳过别处听过的(用户 2026-11-10 的 5)──

#[cfg(not(target_arch = "wasm32"))]
fn queue_now(deck: &Deck) -> Option<String> {
    deck.queue
        .borrow()
        .current()
        .map(|track| track.id.clone())
}

/// 在眼前这个视图里点 a、b、c 这一批的第 `index` 首。
#[cfg(not(target_arch = "wasm32"))]
fn tap_of_three(
    ui: &MainWindow,
    deck: &Deck,
    index: usize,
) {
    dispatch(
        ui,
        deck,
        Intent::Play {
            tracks: ["a", "b", "c"]
                .map(track_with_id)
                .to_vec(),
            index,
            order: None,
            from: deck.views.current_source(),
        },
    );
}

/// 开个窗口,从 `source` 这个视图点了 a、b、c 的第一首。
#[cfg(not(target_arch = "wasm32"))]
fn playing_from(source: ViewSource) -> (MainWindow, Deck) {
    let (ui, deck) = deck_window();
    deck.views.show(source);
    tap_of_three(&ui, &deck, 0);
    (ui, deck)
}

/// 日推那一批里 b 在别的设备上听过了:放完 a 自动接 c。点名 b 照样放。
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn auto_advance_skips_a_daily_track_heard_elsewhere() {
    let (ui, deck) = playing_from(ViewSource::Daily);
    deck.heard.learn(["b".to_owned()]);

    super::advance_auto(&ui, &deck);
    assert_eq!(queue_now(&deck).as_deref(), Some("c"));

    tap_of_three(&ui, &deck, 1);
    assert_eq!(queue_now(&deck).as_deref(), Some("b"));
}

/// 循环开着不跳听过的:列表循环里每首都会重听,单曲循环放的就是点名那首。
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn heard_tracks_are_not_skipped_while_looping() {
    let (ui, deck) = playing_from(ViewSource::Daily);
    deck.heard.learn(["b".to_owned(), "a".to_owned()]);
    deck.queue
        .borrow_mut()
        .set_loop_mode(app_core::LoopMode::All);
    super::advance_auto(&ui, &deck);
    assert_eq!(queue_now(&deck).as_deref(), Some("b"));

    deck.queue
        .borrow_mut()
        .set_loop_mode(app_core::LoopMode::One);
    super::advance_auto(&ui, &deck);
    assert_eq!(queue_now(&deck).as_deref(), Some("b"));
}

/// 不是日推、电台起播的那一批(歌单、搜索):听过的照放。
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn heard_tracks_still_play_in_other_batches() {
    let (ui, deck) = playing_from(ViewSource::Recent);
    deck.heard.learn(["b".to_owned()]);

    super::advance_auto(&ui, &deck);
    assert_eq!(queue_now(&deck).as_deref(), Some("b"));
}

/// 声卡打不开挂横幅,打开了自己收;用户关掉的那次不再弹,别的横幅不动。
#[test]
fn the_output_fault_banner_lasts_as_long_as_the_fault() {
    let (ui, _deck) = deck_window();
    let shell = ui.global::<Shell>();
    let banner = OutputFaultBanner::default();
    let broken = || Some("no card".to_owned());

    banner.update(&ui, broken());
    assert_eq!(
        shell.get_banner_text(),
        "声卡打不开,正在重试: no card"
    );
    banner.update(&ui, None);
    assert_eq!(shell.get_banner_text(), "");

    banner.update(&ui, broken());
    shell.set_banner_text("".into());
    banner.update(&ui, broken());
    assert_eq!(shell.get_banner_text(), "");

    shell.set_banner_text("别的提示".into());
    banner.update(&ui, None);
    assert_eq!(shell.get_banner_text(), "别的提示");
}
