//! 歌单、分区与搜索结果的装配:哪一批歌进列表,以及列表怎么刷新。

use super::*;
use crate::Library;
use crate::Player;
use crate::Shell;
use crate::runtime::trace::Action;

/// 歌单此刻选的排序(ADR 0042)。一份,「我的喜欢」与本地歌单共用,换视图留着 ——
/// 与分组方式同一个理由:按喜爱度翻几个歌单是常见用法。
#[cfg(not(target_arch = "wasm32"))]
fn playlist_sort(ui: &MainWindow) -> api::TrackSortDto {
    crate::library::playlist::sort_from_index(
        ui.global::<Player>().get_playlist_sort(),
    )
}

/// 当前视图能不能换排序:「我的喜欢」与本地歌单能,别的不能。
#[cfg(not(target_arch = "wasm32"))]
fn sortable(source: Option<ViewSource>) -> bool {
    matches!(
        source,
        Some(ViewSource::Playlist(source, _))
            if crate::library::playlist::is_sortable(source)
    )
}

/// 把当前打开的那个歌单的曲目重取一遍。
///
/// 加歌、删歌之后走这里:服务端已经变了,而界面上那一批还是改之前的。
/// 乐观更新在这里不划算 —— 加进来的那批要重新格式化、还要标红心,
/// 而这是一次本机往返。
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn reload_open_playlist(
    ui: &MainWindow,
    deck: &Deck,
) {
    let Some((source, id)) = deck.editing.current() else {
        return;
    };
    let weak = ui.as_weak();
    let sort = playlist_sort(ui);
    fetch_into(
        &weak,
        deck,
        Action::begin("reload"),
        ViewSource::Playlist(source, id.clone()),
        async move {
            crate::library::playlist::tracks_of(
                source, &id, sort,
            )
            .await
        },
    );
}

/// 某个歌单叫什么。先找「我的歌单」,再找搜索结果。
///
/// 两张列表都要找:搜到的歌单点开走的是同一条路,只是它不在「我的歌单」里 ——
/// 只找一张的现象是从搜索结果点进去,标题写着「歌单」。
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn playlist_name(
    ui: &MainWindow,
    id: &slint::SharedString,
    source: i32,
) -> slint::SharedString {
    let matches = |row: &crate::PlaylistRow| {
        row.id == id && row.source == source
    };

    ui.global::<Library>()
        .get_playlists()
        .iter()
        .find(matches)
        .or_else(|| {
            ui.global::<Library>()
                .get_found_playlists()
                .iter()
                .find(matches)
        })
        .map_or_else(
            || slint::SharedString::from("歌单"),
            |row| row.name.clone(),
        )
}

/// 搜索:关键词 → 三条路由之一 → 对应的一列结果。
///
/// 页签与关键词的记账在 [`crate::pages::search`],这里只交出「搜歌」那一路 ——
/// 它要往播放队列里塞东西,而队列归这个模块。
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn bind_search(ui: &MainWindow, deck: &Deck) {
    let deck = deck.clone();

    crate::pages::search::bind(ui, move |ui, keyword| {
        let weak = ui.as_weak();
        let keyword = keyword.to_owned();

        fetch_into(
            &weak,
            &deck,
            Action::begin("search"),
            ViewSource::Search(keyword.clone()),
            search_tracks(keyword),
        );
    });
}

/// 搜歌,翻成与其他视图同形的一批。
#[cfg(not(target_arch = "wasm32"))]
async fn search_tracks(
    keyword: String,
) -> Result<TracksDto, api::ApiError> {
    // 搜索结果没有「平台给不出详情」这回事:它给什么就是什么
    api::search_tracks(&keyword).await.map(|dto| {
        TracksDto {
            tracks: dto.tracks,
            unavailable: 0,
            hidden: dto.hidden,
        }
    })
}

/// 把此刻摆着的那个视图重取一遍。
///
/// 建、删屏蔽规则之后走这里(#161):隐藏在服务端出口做,界面上那一批是规则
/// 变之前拿的。电台重投影缓存批次并过滤，不重新取一批换歌。
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn reload_view(ui: &MainWindow, deck: &Deck) {
    let weak = ui.as_weak();
    let action = Action::begin("reload");
    match deck.views.current_source() {
        Some(
            ViewSource::Daily | ViewSource::DailyHeard,
        ) => fetch_daily(&weak, deck),
        Some(ViewSource::Recent) => fetch_into(
            &weak,
            deck,
            action,
            ViewSource::Recent,
            async { api::recent().await },
        ),
        Some(ViewSource::Playlist(source, id)) => {
            let sort = playlist_sort(ui);
            fetch_into(
                &weak,
                deck,
                action,
                ViewSource::Playlist(source, id.clone()),
                async move {
                    crate::library::playlist::tracks_of(
                        source, &id, sort,
                    )
                    .await
                },
            )
        }
        Some(ViewSource::Artist(id)) => fetch_into(
            &weak,
            deck,
            action,
            ViewSource::Artist(id.clone()),
            async move { api::artist_tracks(&id).await },
        ),
        Some(ViewSource::Search(keyword)) => fetch_into(
            &weak,
            deck,
            action,
            ViewSource::Search(keyword.clone()),
            search_tracks(keyword),
        ),
        Some(ViewSource::Radio) => {
            if let Some(found) =
                deck.views.show(ViewSource::Radio).tracks
            {
                show(ui, deck, found);
            }
        }
        None => {}
    }
}

/// 今日推荐、分区、歌单与歌手详情的取数入口。
///
/// 外加一个「进了 Music 页」的钩子:那时若当天还没拉过推荐,就替用户拉一次 ——
/// 空着一页只有一行「点一首歌开始」不是个好开局。
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn bind_list(ui: &MainWindow, deck: &Deck) {
    let daily = deck.clone();
    let weak = ui.as_weak();
    ui.global::<Player>()
        .on_daily(move || fetch_daily(&weak, &daily));
    let toggled = deck.clone();
    let weak = ui.as_weak();
    ui.global::<crate::Player>().on_daily_toggle_heard(
        move || {
            let Some(ui) = weak.upgrade() else { return };
            let player = ui.global::<crate::Player>();
            player
                .set_daily_heard(!player.get_daily_heard());
            fetch_daily(&weak, &toggled);
        },
    );

    // 歌单排序(ADR 0042):文案与编号都在 `library::playlist::SORTS`。换一种就把
    // 此刻这个歌单按新排序重取一遍 —— 次序是服务端排的(ADR 0021),本地不重排。
    let labels: Vec<slint::SharedString> =
        crate::library::playlist::SORTS
            .iter()
            .map(|(_, label)| (*label).into())
            .collect();
    ui.global::<Player>().set_sort_labels(
        slint::ModelRc::new(slint::VecModel::from(labels)),
    );
    let resorted = deck.clone();
    let weak = ui.as_weak();
    ui.global::<Player>().on_set_playlist_sort(
        move |index| {
            let Some(ui) = weak.upgrade() else { return };
            if ui.global::<Player>().get_playlist_sort()
                == index
            {
                return;
            }
            ui.global::<Player>().set_playlist_sort(index);
            if sortable(resorted.views.current_source()) {
                reload_view(&ui, &resorted);
            }
        },
    );

    // 换了目的地。各目的地对应的取数映射写在**一处**(load_section)——
    // 分散在各个回调里的话,加一个目的地时必然漏掉某一处。
    let sectioned = deck.clone();
    let weak = ui.as_weak();
    ui.global::<Shell>().on_select_section(
        move |section| {
            if let Some(ui) = weak.upgrade() {
                ui.global::<Shell>()
                    .set_destination(section);
                // 换分区回到歌单**列表**那一层。不清的话,从别处回到「我的歌单」
                // 看到的是上次点开的那个歌单 —— 这一节的入口行为就不稳定了。
                ui.global::<Library>()
                    .set_open_playlist_name(
                        slint::SharedString::new(),
                    );
            }
            load_section(&weak, &sectioned, section);
        },
    );

    // 打开一个歌单:记下来源与 id,再按来源取它的曲目。
    let opened = deck.clone();
    let weak = ui.as_weak();
    ui.global::<Library>().on_open_playlist(
        move |id, source| {
            let action = Action::begin("playlist");
            let Some(ui) = weak.upgrade() else { return };
            // 顺手把红心集合重拉一次:在手机官方 App 里改过的红心,这边只有
            // 重启才跟得上 —— 那个集合原本整个进程只拉一次。接口很轻(一次
            // 全量 id),而每次进歌单都要用它决定每行的心画哪一态。
            ui.global::<Library>().invoke_refresh_liked();
            // 标题从列表那一行取 —— 详情页要显示它,而 Rust 侧已经有这份数据了。
            // 两张列表都找:搜到的歌单点开走的是同一条路,只是它不在「我的歌单」里。
            let name = playlist_name(&ui, &id, source);
            ui.global::<Library>()
                .set_open_playlist_name(name);

            let source =
                crate::library::playlist::Source::from_index(source);
            let id = id.to_string();

            // 存下**现在**列表里那一批 —— 下一行就要把它换成这个歌单自己的歌了,
            // 而「把刚才那批加进来」要的正是它。
            let previous = opened.tracks.borrow().clone();
            let count = previous.len();
            opened.editing.opened(source, &id, previous);

            let editable =
                crate::library::playlist::is_editable(source);
            ui.global::<Library>()
                .set_open_playlist_local(editable);
            // 详情页那张封面按标识索引 —— 名字会重复,两个歌单可以同名
            ui.global::<Library>()
                .set_open_playlist_id(id.as_str().into());
            ui.global::<Library>().set_open_playlist_cover(
                opened.artwork.get(&id).unwrap_or_default(),
            );
            ui.global::<Library>().set_add_batch_text(
                if editable {
                    crate::library::playlist::add_batch_text(count)
                } else {
                    String::new()
                }
                .into(),
            );
            let cached_id = id.clone();
            let sort = playlist_sort(&ui);
            fetch_cached_into(
                &weak,
                &opened,
                action,
                ViewSource::Playlist(source, id.clone()),
                async move {
                    crate::library::playlist::cached_tracks_of(
                        source, &cached_id, sort,
                    )
                    .await
                },
                async move {
                    crate::library::playlist::tracks_of(
                        source, &id, sort,
                    )
                    .await
                },
            );
        },
    );

    let closing = deck.clone();
    let weak = ui.as_weak();
    ui.global::<Library>().on_close_playlist(move || {
        if let Some(ui) = weak.upgrade() {
            closing.editing.closed();
            ui.global::<Library>().set_open_playlist_name(
                slint::SharedString::new(),
            );
            ui.global::<Library>()
                .set_open_playlist_local(false);
            ui.global::<Library>().set_add_batch_text(
                slint::SharedString::new(),
            );
            show_section(
                &ui,
                &closing,
                ui.global::<Shell>().get_destination(),
            );
        }
    });

    // 打开一位歌手:摆他此刻的热门曲目。走的是与歌单详情完全相同的那一层 ——
    // 摊开之后两者都是「一批歌」,再造一套详情页只会让返回键有两种写法。
    let artist = deck.clone();
    let weak = ui.as_weak();
    ui.global::<Library>().on_open_artist(
        move |id, name| {
            let Some(ui) = weak.upgrade() else { return };
            // 「屏蔽该歌手」按名字认(#161):曲目上只带歌手名,不带 id
            ui.global::<Library>()
                .set_open_artist_name(name.clone());
            ui.global::<Library>()
                .set_open_playlist_name(name);

            let id = id.to_string();
            fetch_into(
                &weak,
                &artist,
                Action::begin("artist"),
                ViewSource::Artist(id.clone()),
                async move { api::artist_tracks(&id).await },
            );
        },
    );

    let shown = deck.clone();
    let weak = ui.as_weak();
    ui.global::<Player>().on_music_shown(move || {
        // 当天拉过就什么都不做 —— 搜完歌切出去再回来,搜索结果因此保得住。
        if daily_stale(&shown) {
            fetch_daily(&weak, &shown);
        }
        // 重启之后接着上次那一首(停着,不自己放)
        if let Some(ui) = weak.upgrade() {
            restore(&ui, &shown);
        }
    });

    // 进程可以活好几天,而进页才取的话,一直停在推荐页就永远是旧的那批:
    // 平板和桌面开着过夜、手机从后台切回来,都不会再进一次页。
    let watched = deck.clone();
    let weak = ui.as_weak();
    let timer = slint::Timer::default();
    timer.start(
        slint::TimerMode::Repeated,
        DAILY_POLL,
        move || {
            if watched.views.account() != 0
                && daily_stale(&watched)
            {
                fetch_daily(&weak, &watched);
            }
        },
    );
    // ponytail: 与自动续播那趟一样与进程同寿,leak 掉省一条回收通道。
    Box::leak(Box::new(timer));
}

/// 多久看一眼推荐换批了没有。只比一个日期,不碰网络。
#[cfg(not(target_arch = "wasm32"))]
const DAILY_POLL: core::time::Duration =
    core::time::Duration::from_secs(60);

/// 手上的推荐不是此刻这个推荐日的。
#[cfg(not(target_arch = "wasm32"))]
fn daily_stale(deck: &Deck) -> bool {
    daily_is_due(
        deck.last_daily.get().as_ref(),
        &daily_day(chrono::Utc::now()),
    )
}

/// 一级目的地。编号即 `musicnav.slint` 里 `Destinations` 各项的 `id`。
///
/// 两处手工对齐:那边加一项,这里就要多一个分支。做成枚举而不是散在各处的
/// 魔数,是为了让「漏了一个分区」变成编译错误而不是运行时的一片空白。
#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Section {
    Daily,
    Playlists,
    Search,
    Recent,
    /// 电台(#159)。编号 4 是后加的:摆在每日推荐之后,编号不插队,
    /// 已有四个分区的编号因此一个没动。
    Radio,
    /// 已下载:本机文件,由 `downloads` 模块自己列。
    Downloads,
    /// 我喜欢(MEO-1876):账号的红心,与歌单列表里那一行是同一份数据。
    Liked,
    /// 个人与设置:不摆曲目,进页时各页自己取数。
    Profile,
    Settings,
    /// 已屏蔽:规则列表,页面自己取数。
    Blocked,
}

// 门要加在 impl 上,不能只加在方法上:方法没了,`impl Section` 这行还在,
// 而 wasm 上根本没有 Section 这个类型(见上面枚举的同一道门)。
#[cfg(not(target_arch = "wasm32"))]
impl Section {
    /// 由界面给的编号认出目的地。认不出的编号当每日推荐 ——
    /// 那是开局那一页,总比留在原地什么都不发生强。
    pub fn from_index(index: i32) -> Self {
        match index {
            1 => Self::Playlists,
            2 => Self::Search,
            3 => Self::Recent,
            4 => Self::Radio,
            5 => Self::Downloads,
            6 => Self::Liked,
            7 => Self::Profile,
            8 => Self::Settings,
            9 => Self::Blocked,
            _ => Self::Daily,
        }
    }
}

/// 「我喜欢」这一视图。红心没有歌单 id(它是账号的属性),视图键用固定的一个。
#[cfg(not(target_arch = "wasm32"))]
fn liked_view() -> ViewSource {
    ViewSource::Playlist(
        crate::library::playlist::Source::Liked,
        "liked".to_owned(),
    )
}

/// 换到某个目的地时该取什么。
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn load_section(
    weak: &slint::Weak<MainWindow>,
    deck: &Deck,
    section: i32,
) {
    match Section::from_index(section) {
        Section::Daily => fetch_daily(weak, deck),
        // 什么都没放才开私人 FM;有歌在放(电台的或别的)就只摆出来,不打断
        Section::Radio => {
            if let Some(ui) = weak.upgrade() {
                radio::open(&ui, deck);
            }
        }
        Section::Recent => {
            fetch_into(
                weak,
                deck,
                Action::begin("recent"),
                ViewSource::Recent,
                async { api::recent().await },
            );
        }
        // 歌单分区摆的是歌单列表,不是一批歌 —— 曲目要等用户点开某一个。
        Section::Playlists => {
            if let Some(ui) = weak.upgrade() {
                crate::library::playlist::refresh(
                    &ui,
                    &deck.artwork,
                );
            }
        }
        Section::Liked => {
            let sort = weak
                .upgrade()
                .map_or(api::TrackSortDto::Added, |ui| {
                    playlist_sort(&ui)
                });
            fetch_cached_into(
                weak,
                deck,
                Action::begin("liked"),
                liked_view(),
                crate::library::playlist::cached_tracks_of(
                    crate::library::playlist::Source::Liked,
                    "",
                    sort,
                ),
                crate::library::playlist::tracks_of(
                    crate::library::playlist::Source::Liked,
                    "",
                    sort,
                ),
            );
        }
        Section::Downloads => {
            if let Some(ui) = weak.upgrade() {
                ui.global::<crate::Downloads>()
                    .invoke_show();
            }
        }
        // 个人页进页时自己取统计(pages/profile.rs),设置页没有要取的
        Section::Profile
        | Section::Settings
        | Section::Blocked => {}
        // 搜索不自动取:没有关键词,打一次空搜索只会得到一片空白。
        // 摆的是上一次搜到的那批(没搜过就是空的)。
        Section::Search => {
            if let Some(ui) = weak.upgrade() {
                show_section(&ui, deck, section);
            }
        }
    }
    // 有的目的地不摆曲目,有的回来时手上那份原样留着,都不经过 `show`
    if let Some(ui) = weak.upgrade() {
        poster::publish(&ui, deck);
    }
}

/// 拉当日推荐,并记下拉取的推荐日。
///
/// 日子在**发出**请求时就戳上,而不是等结果回来:失败了也算今天试过,
/// 否则请求一失败,此后每次进 Music 页都会再打一次。手动按 Daily 仍能重试。
///
/// 磁盘上只有今天那份才先上屏。断网取不到时才退回上次那份,并明说它是旧的 ——
/// 会话失效这类不是网络的错照常往外报。
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn fetch_daily(
    weak: &slint::Weak<MainWindow>,
    deck: &Deck,
) {
    if weak
        .upgrade()
        .is_some_and(|ui| showing_daily_heard(&ui))
    {
        // 已经摆着「已听过」:原地换内容,筛选与折叠留着(同下面的日推)
        if deck.views.current_source()
            == Some(ViewSource::DailyHeard)
            && deck.views.holds(&ViewSource::DailyHeard)
        {
            let ticket = deck.views.begin_in_background(
                ViewSource::DailyHeard,
            );
            land(
                weak,
                deck,
                Action::begin("daily"),
                ticket,
                async { None },
                api::daily_heard(),
            );
        } else {
            fetch_into(
                weak,
                deck,
                Action::begin("daily"),
                ViewSource::DailyHeard,
                api::daily_heard(),
            );
        }
        return;
    }
    let day = daily_day(chrono::Utc::now()).to_string();
    let notify = weak.clone();
    fetch_daily_from(
        weak,
        deck,
        api::cached_daily(day.clone()),
        async move {
            match api::daily(day).await {
                Err(
                    error @ api::ApiError::Transport(_),
                ) => {
                    let Some(old) = api::last_daily().await
                    else {
                        return Err(error);
                    };
                    log::warn!(
                        "日推取不到,摆上次那份: {error}"
                    );
                    if let Some(ui) = notify.upgrade() {
                        crate::notice::show(
                            &ui,
                            STALE_DAILY_NOTICE.to_owned(),
                        );
                    }
                    Ok(old)
                }
                found => found,
            }
        },
    );
}

/// 日推区正摆在眼前,且切到了「已听过」。别处的补拉不能把用户看的列表换掉。
#[cfg(not(target_arch = "wasm32"))]
fn showing_daily_heard(ui: &MainWindow) -> bool {
    ui.global::<crate::Player>().get_daily_heard()
        && Section::from_index(
            ui.global::<Shell>().get_destination(),
        ) == Section::Daily
        && ui
            .global::<Library>()
            .get_open_playlist_name()
            .is_empty()
}

/// 断网时拿旧推荐顶上时说的话。
#[cfg(not(target_arch = "wasm32"))]
const STALE_DAILY_NOTICE: &str =
    "今日推荐取不到,先摆上次那份";

/// [`fetch_daily`] 的本体,请求由调用方给(测试要自己决定它何时回来)。
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn fetch_daily_from<Cached, Fut>(
    weak: &slint::Weak<MainWindow>,
    deck: &Deck,
    cached: Cached,
    request: Fut,
) where
    Cached: core::future::Future<Output = Option<TracksDto>>
        + 'static,
    Fut: core::future::Future<
            Output = Result<TracksDto, api::ApiError>,
        > + 'static,
{
    let day = daily_day(chrono::Utc::now());
    // 换了推荐日:内存里那份是上一批,不再摆出来
    if deck.last_daily.replace(Some(day)) != Some(day) {
        deck.views.forget(ViewSource::Daily);
    }
    let action = Action::begin("daily");
    // 推荐正摆在眼前(推荐分区、没开详情)才切过去;否则是进 Music 页时的
    // 补拉,在后台进推荐自己那份,不把用户正在看的歌单换掉(#137 ④)。
    let on_screen = weak.upgrade().is_some_and(|ui| {
        Section::from_index(
            ui.global::<Shell>().get_destination(),
        ) == Section::Daily
            && ui
                .global::<Library>()
                .get_open_playlist_name()
                .is_empty()
    });
    // 内存里已经有今天这份(换了推荐日的那份上面已经扔了):磁盘上那份只会更旧,
    // 先摆它就是一闪旧行
    let held = deck.views.holds(&ViewSource::Daily);
    let cached = async move {
        if held { None } else { cached.await }
    };
    // 日推正摆着、又取一次(信令、定时、按钮):同一视图换内容,不是换视图。
    // 走 `show` 不走 `project`,选着的筛选与折叠不清(#160,与电台区同一个理由)
    let refreshing = on_screen
        && held
        && deck.views.current_source()
            == Some(ViewSource::Daily);
    if on_screen && !refreshing {
        // 打开日推:在放的那首还没听够就还在列表里,滚到它(听过的口径见 CONTEXT.md)
        deck.reveal_now.set(true);
        fetch_cached_into(
            weak,
            deck,
            action,
            ViewSource::Daily,
            cached,
            request,
        );
    } else {
        let ticket = deck
            .views
            .begin_in_background(ViewSource::Daily);
        land(weak, deck, action, ticket, cached, request);
    }
}

/// 跑一个返回曲目列表的请求,结果填进 `source` 那个视图,失败填进状态行。
///
/// 收的是 `Vec<TrackDto>` 而非线上的信封类型:`ui` 按分层不直接依赖 `contract`,
/// 剥壳在调用处一句 `.map(|dto| dto.tracks)` 完成。
///
/// `action` 是发起这次加载的那个用户动作,一路打 `request`(协程真正开跑)、
/// `response`、`model`,最后由渲染循环打 `drawn`(#121)。
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn fetch_into<Fut>(
    weak: &slint::Weak<MainWindow>,
    deck: &Deck,
    action: Rc<Action>,
    source: ViewSource,
    request: Fut,
) where
    Fut: core::future::Future<
            Output = Result<TracksDto, api::ApiError>,
        > + 'static,
{
    fetch_cached_into(
        weak,
        deck,
        action,
        source,
        async { None },
        request,
    );
}

/// 同 [`fetch_into`],但先摆 `cached` 给的上次那份,新的回来再换(#123)。
///
/// **同一步**先切到 `source` 那个视图(#137 ④):手上有它上次那份就摆出来,
/// 没有就是加载态 —— 别的视图的歌一帧都不出现。之后回来的每一份都凭这次的
/// 凭据落账:被更新的一次顶掉了、或者换了账号,就扔掉;用户已经去了别的视图,
/// 就只进自己的缓存(见 `views`)。
///
/// 打开「我喜欢的」要等四五秒网络,这段时间里列表不该是空的。新的与上次那份
/// 相同就不再换:整表重建会把行上的封面与加载态刷一遍,而多数时候什么都没变。
/// 网络失败时缓存那份留在列表里、照常报错 —— 断网时仍看得到上次的内容。
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn fetch_cached_into<Cached, Fut>(
    weak: &slint::Weak<MainWindow>,
    deck: &Deck,
    action: Rc<Action>,
    source: ViewSource,
    cached: Cached,
    request: Fut,
) where
    Cached: core::future::Future<Output = Option<TracksDto>>
        + 'static,
    Fut: core::future::Future<
            Output = Result<TracksDto, api::ApiError>,
        > + 'static,
{
    let (ticket, shown) = deck.views.begin(source);
    if let Some(ui) = weak.upgrade() {
        project(&ui, deck, shown);
    }
    land(weak, deck, action, ticket, cached, request);
}

/// 等这次取数回来,凭 `ticket` 落账:算数就写进它的视图,是当前视图才上屏。
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn land<Cached, Fut>(
    weak: &slint::Weak<MainWindow>,
    deck: &Deck,
    action: Rc<Action>,
    ticket: Ticket,
    cached: Cached,
    request: Fut,
) where
    Cached: core::future::Future<Output = Option<TracksDto>>
        + 'static,
    Fut: core::future::Future<
            Output = Result<TracksDto, api::ApiError>,
        > + 'static,
{
    let deck = deck.clone();
    let weak = weak.clone();
    slint::spawn_local(async move {
        action.mark("request");
        // ponytail: 先读缓存再发请求,网络晚出发几毫秒;要并行时换成 join
        let stale = cached.await;
        if let Some(stale) = &stale
            && let Some(ui) = weak.upgrade()
            && deck.views.accept(&ticket, stale.clone(), false)
                == Landing::Current
        {
            ui.global::<Player>().set_tracks_loading(false);
            show(&ui, &deck, stale.clone());
            action.mark("cached");
            deck.frames.after_next_frame(action.clone());
        }
        let found = request.await;
        action.mark("response");
        let Some(ui) = weak.upgrade() else { return };
        match found {
            Ok(found) => {
                let unchanged = stale.as_ref() == Some(&found);
                let landing =
                    deck.views.accept(&ticket, found.clone(), true);
                if landing != Landing::Current {
                    action.mark("elsewhere");
                } else if unchanged {
                    // 列表本身不必重建;缓存上屏时加载态已经撤了
                    action.mark("unchanged");
                } else {
                    ui.global::<Player>().set_tracks_loading(false);
                    show(&ui, &deck, found);
                    action.mark("model");
                    deck.frames.after_next_frame(action);
                }
            }
            // 会话失效要把人送回登录页,而不是在音乐页上写一句"失败" ——
            // 那句话解释不了为什么什么都拉不出来。已经送回去了就不再报错。
            Err(error)
                if crate::pages::account::handle_session_expiry(
                    &ui, &error,
                ) => {}
            // 用户已经不在这个视图上了:它失败与否,眼前这页不该冒一句错
            Err(_)
                if deck.views.fail(&ticket) != Landing::Current => {}
            // 网易云没绑那一种会走能点进个人页的通知 —— 那正是用户要去
            // 绑的地方(见 crate::pages::account::report_failure)。
            Err(error) => {
                ui.global::<Player>().set_tracks_loading(false);
                crate::pages::account::report_failure(
                    &ui,
                    failure_label(ticket.source()),
                    &error,
                );
            }
        }
    })
    .expect("event loop must be running");
}

/// 取数失败时横幅怎么开头。搜索有自己的说法,其余都是取曲目。
#[cfg(not(target_arch = "wasm32"))]
fn failure_label(source: &ViewSource) -> &'static str {
    match source {
        ViewSource::Search(_) => "搜索失败",
        _ => "取曲目失败",
    }
}

/// 摆出一个视图此刻的样子:手上那份,或者(一份都没有时)空列表加加载态。
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn project(
    ui: &MainWindow,
    deck: &Deck,
    shown: Shown,
) {
    ui.global::<Player>().set_tracks_loading(shown.loading);
    // 换了视图:上一批歌的 chip 与折叠不带过来(#160),也从顶上看起 ——
    // 上一个视图滚到哪与这一批无关
    deck.facets.borrow_mut().leave_view();
    scroll::scroll_to(ui, 0.0);
    // 等着滚到在放那首的是日推那一次打开;换去别的视图,这一次就作废
    if deck.views.current_source()
        != Some(ViewSource::Daily)
    {
        deck.reveal_now.set(false);
    }
    let empty = || TracksDto {
        tracks: Vec::new(),
        unavailable: 0,
        hidden: 0,
    };
    show(ui, deck, shown.tracks.unwrap_or_else(empty));
}

/// 切到某个分区的曲目视图,不发请求:回到分区时摆它手上那份。
///
/// 关掉歌单或歌手详情、换到搜索页时走这里 —— 那一刻列表区换成了分区自己的
/// 那一批,不能还摆着刚才那个详情页的歌。
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn show_section(
    ui: &MainWindow,
    deck: &Deck,
    section: i32,
) {
    let source = match Section::from_index(section) {
        Section::Daily if showing_daily_heard(ui) => {
            Some(ViewSource::DailyHeard)
        }
        Section::Daily => Some(ViewSource::Daily),
        Section::Recent => Some(ViewSource::Recent),
        Section::Radio => Some(ViewSource::Radio),
        Section::Search => deck.views.latest_search(),
        Section::Liked => Some(liked_view()),
        // 歌单分区摆的是歌单列表,曲目区不出现;另外三个不摆曲目
        Section::Playlists
        | Section::Downloads
        | Section::Profile
        | Section::Settings
        | Section::Blocked => {
            poster::publish(ui, deck);
            return;
        }
    };
    match source {
        Some(source) => {
            let shown = deck.views.show(source);
            project(ui, deck, shown);
        }
        None => {
            deck.views.leave();
            project(
                ui,
                deck,
                Shown {
                    tracks: None,
                    loading: false,
                },
            );
        }
    }
}

/// 把一批曲目同时装进 Slint 的 model 和 Rust 侧的权威副本。
///
/// 只投影,不落账:调用方负责确认这一批属于当前视图。
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn show(
    ui: &MainWindow,
    deck: &Deck,
    mut found: TracksDto,
) {
    let player = ui.global::<Player>();
    let heard_view = match deck.views.current_source() {
        Some(ViewSource::DailyHeard) => true,
        Some(ViewSource::Radio) => player.get_radio_heard(),
        _ => false,
    };
    player.set_heard_sort_visible(heard_view);
    if heard_view && player.get_heard_oldest_first() {
        found.tracks.reverse();
    }
    let before = found.tracks.len();
    found.tracks.retain(|track| {
        !crate::library::block::hits(&deck.blocks, track)
    });
    found.hidden += before - found.tracks.len();
    // 平台给不出详情的、命中屏蔽规则的都没能进这一批。说一声,否则歌单静默变短
    ui.global::<Library>().set_unavailable_note(
        crate::library::playlist::unavailable_text(
            found.unavailable,
            found.hidden,
        )
        .into(),
    );
    let enabled = deck
        .views
        .current_source()
        .is_some_and(|source| facets::supports(&source));
    ui.global::<Player>().set_sort_enabled(sortable(
        deck.views.current_source(),
    ));
    deck.facets.borrow_mut().load(found.tracks, enabled);
    // 筛过、排过的那一批进 `deck.tracks`,行连同堆头推上去(#160)
    facets::relayout(ui, deck);
    poster::publish(ui, deck);
}

/// 重推一遍列表,把 `loading` 那一行标成加载中。
///
/// 加载中的 id 由调用方给,而不是就地读 `playback`:点下去的那一刻状态还没
/// 写进去(`app_core::play` 在 spawn 出去的协程里才 `begin`),读它会标错行。
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn push_rows(
    ui: &MainWindow,
    deck: &Deck,
    loading: Option<&str>,
) {
    let mut rows = deck.facets.borrow().rows(loading);
    // 心在行还是 Vec 的时候就标好 —— 换上模型之后再整表重标,近千行的歌单
    // 就是近千次 row_data / set_row_data(#117)。
    crate::library::liked::mark(&deck.liked, &mut rows);
    // 模型整个换掉,视口的像素偏移却不变:上面多一行少一行,眼前的歌就跳一行。
    // 换之前记下眼前那一行,换完滚回它原来的位置(见 `scroll`)。
    let scrolled = scroll::current(ui);
    let before = (scrolled > 0.0).then(|| {
        scroll::lines(
            ui,
            ui.global::<Player>().get_tracks().iter(),
        )
    });
    let after = scroll::lines(ui, rows.iter().cloned());
    ui.global::<Player>()
        .set_tracks(ModelRc::new(VecModel::from(rows)));
    let target = match due_reveal(ui, deck, &after) {
        Some(reveal) => reveal,
        None => before.and_then(|before| {
            scroll::anchored(&before, scrolled, &after)
        }),
    };
    if let Some(to) = target
        && (to - scrolled).abs() >= 0.5
    {
        scroll::scroll_to(ui, to);
    }
    crate::library::liked::project_now(&deck.liked, ui);
    // 同理:模型是整个换掉的,新模型里每一行的图都是空的。手上已经有的
    // 那些立刻摆回去,不然标一次加载态就会让满屏封面闪一下。
    deck.thumbnails.apply(ui);
}

/// 日推刚打开、还等着滚到在放的那首:行摆出来了、在放的是哪首也知道了(重启后要等
/// 恢复)才算数 —— 两样谁后到谁触发。交回该滚到哪(不在列表里是 `None`,不动),并放下
/// 这个等待:一次打开只滚一次。还缺一样就交 `None`,接着等。
fn due_reveal(
    ui: &MainWindow,
    deck: &Deck,
    lines: &[scroll::Line],
) -> Option<Option<f32>> {
    let now = ui.global::<Player>().get_now_id();
    if !deck.reveal_now.get()
        || lines.is_empty()
        || now.is_empty()
        || deck.views.current_source()
            != Some(ViewSource::Daily)
    {
        return None;
    }
    deck.reveal_now.set(false);
    Some(scroll::reveal(lines, now.as_str()))
}

/// 在放的那首刚换了(或重启后刚恢复出来):日推正等着滚到它的话,现在滚。
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn reveal_now_playing(
    ui: &MainWindow,
    deck: &Deck,
) {
    let lines = scroll::lines(
        ui,
        ui.global::<Player>().get_tracks().iter(),
    );
    if let Some(Some(to)) = due_reveal(ui, deck, &lines)
        && (to - scroll::current(ui)).abs() >= 0.5
    {
        scroll::scroll_to(ui, to);
    }
}

/// 只改加载态变了的那一两行,不换模型(#137 ⑥)。
///
/// 起播一首要标一次、收一次,整表重建(见 [`push_rows`])两次就是近千行的
/// 格式化、重标红心、重摆封面;模型换掉还会让行元素整批重建,正被按着的
/// 那一行上的点击就没了。模型与权威副本对不上(还没摆过、行数不同)时才退回整表重建。
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn mark_loading(
    ui: &MainWindow,
    deck: &Deck,
    loading: Option<&str>,
) {
    let model = ui.global::<Player>().get_tracks();
    if model.row_count() != deck.facets.borrow().row_count()
        || model
            .as_any()
            .downcast_ref::<VecModel<TrackRow>>()
            .is_none()
    {
        push_rows(ui, deck, loading);
        return;
    }
    for index in 0..model.row_count() {
        let Some(mut row) = model.row_data(index) else {
            continue;
        };
        let wanted = loading == Some(row.id.as_str());
        if row.loading != wanted {
            row.loading = wanted;
            model.set_row_data(index, row);
        }
    }
}

/// 接上「这一行要封面」。
///
/// 行滑进可见区时由 `.slint` 那边报过来 —— 列表虚拟化之后,「哪一行现在是哪一
/// 首」只有界面知道(见 tracklist.slint 里 `changed wanted` 那一段)。
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn bind_needs_cover(
    ui: &MainWindow,
    deck: &Deck,
) {
    let thumbnails = deck.thumbnails.clone();
    let weak = ui.as_weak();

    ui.global::<Player>().on_needs_cover(move |url| {
        let Some(ui) = weak.upgrade() else { return };
        thumbnails.request(&ui, &url);
    });
}
