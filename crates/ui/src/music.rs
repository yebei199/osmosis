//! 音乐页:搜歌、点一首出声、控制条(播放/暂停、上一首/下一首、随机)。
//!
//! 本模块是**组装点**的一部分:它把 `api` 的请求函数、`audio` 的播放器和
//! `app_core::Queue` 接到 `app_core::Playback` 上,几者互不相识。
//!
//! 显示层面的决定都落在这里,而不是服务端:歌手用什么符号拼、时长写成什么样,
//! 换个界面就该换个写法,不该固化进线上格式。

use std::cell::RefCell;
use std::rc::Rc;
#[cfg(not(target_arch = "wasm32"))]
use std::sync::Arc;

use app_core::{
    Playback, PlaybackState, TrackDto, TracksDto,
};

use slint::{
    ComponentHandle, Model as _, ModelRc, VecModel,
};

use crate::{MainWindow, TrackRow};

#[cfg(not(target_arch = "wasm32"))]
use app_core::Queue;

// 下一首除了声音还要备好什么:节奏、封面、远近图。
#[cfg(not(target_arch = "wasm32"))]
mod ahead;
mod debut;
#[cfg(not(target_arch = "wasm32"))]
mod download;
#[cfg(not(target_arch = "wasm32"))]
mod downloads;
// 歌单视图的分组条与筛选(#160)。
#[cfg(not(target_arch = "wasm32"))]
mod facets;
mod feed;
// 日推、电台那一批里已经听过的:自动续播跳过(用户 2026-11-10)。
#[cfg(not(target_arch = "wasm32"))]
mod heard;
mod list;
mod notice;
mod queuepage;
#[cfg(not(target_arch = "wasm32"))]
mod radio;
mod report;
mod rhythm;
mod rules;
#[cfg(not(target_arch = "wasm32"))]
mod scroll;
// 随机的次序问服务端要(docs/adr/0051)。
#[cfg(not(target_arch = "wasm32"))]
mod shuffle;
#[cfg(not(target_arch = "wasm32"))]
mod views;
// 播放条上那排网点波形的数据(docs/adr/0050)。
#[cfg(not(target_arch = "wasm32"))]
mod waveform;
// 放哪一首:控制条、传输层、自动续播。
mod playback;
// 当前页的海报:封面、颜色、网点浓度与统计(docs/adr/0044)。
#[cfg(not(target_arch = "wasm32"))]
mod poster;

pub(crate) use debut::Debut;
pub(crate) use feed::{
    CoverFeed, Feeds, InkFeed, LyricFeed, VerseEdition,
};
pub(crate) use rhythm::RhythmFeed;
pub use rules::{describe_playback, join_artists};

#[cfg(not(target_arch = "wasm32"))]
pub use download::{
    DownloadCommit, DownloadDeletion, DownloadEntry,
    DownloadListing, DownloadStore, install_download_store,
};

// 各子模块的条目都引进这一层,子模块的 `use super::*` 因此能互相看见 ——
// 拆分前它们本就在同一个作用域里,这几行是把那个作用域重新拼起来。
use crate::Player;
#[cfg(not(target_arch = "wasm32"))]
use download::bind_download;
use list::*;
use notice::*;
use playback::*;
use report::*;
use rules::*;
#[cfg(not(target_arch = "wasm32"))]
use views::*;

/// 洗牌与循环回卷重洗的种子。`app-core` 不引 `rand`(要编到 wasm),
/// 种子由这里造:`RandomState` 每次实例化都带进程级随机,当种子够用。
#[cfg(not(target_arch = "wasm32"))]
fn shuffle_seed() -> u64 {
    use std::hash::{BuildHasher, Hasher};
    std::collections::hash_map::RandomState::new()
        .build_hasher()
        .finish()
}

/// 备好的下一首:它是哪一首,以及备好的那一份(解码器 + 那条流的健康句柄)。
///
/// 抽成别名是 clippy 的要求 —— 三层嵌套写在字段上确实读不出是什么。
#[cfg(not(target_arch = "wasm32"))]
type Prefetched = Rc<
    RefCell<
        Option<(
            String,
            (audio::Loaded, audio::StreamHealth),
        )>,
    >,
>;

/// 播放侧所有回调共享的一组把手。
///
/// 五个绑定函数各 clone 各的这几样东西,签名会长到看不出谁在用什么 ——
/// 打包起来,clone 一次传一份。
#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone)]
struct Deck {
    playback: Rc<RefCell<Playback>>,
    queue: Rc<RefCell<Queue>>,
    player: Arc<Result<audio::Player, audio::AudioError>>,
    /// 播放组:服务端全局播放状态的这一侧(#142,见 `crate::sync::group`)。不在组里时
    /// 它一概不插手,独奏路径一个字节不变。
    group: crate::sync::group::Group,
    /// 系统媒体控件的把手。后端由平台入口给,这里只管往里推(见 `crate::media`)。
    media: Rc<crate::media::Bridge>,
    lyrics: LyricFeed,
    cover: CoverFeed,
    /// 列表里那一批歌的权威副本。Slint 的 model 只存格式化后的字符串,
    /// 点击时要靠它把 id 换回完整的 `TrackDto`;重推行(标加载态)也从它来。
    tracks: Rc<RefCell<Vec<TrackDto>>>,
    /// 各个浏览视图自己那份曲目,以及此刻摆的是哪一个(见 `views`)。
    /// `tracks` 永远是其中当前那一份的投影 —— 筛过、按分组排过的(见 `facets`)。
    views: Views,
    /// 当前那一份的整批,与分组条的状态(#160)。
    facets: facets::Facets,
    /// 哪些歌在红心里。服务端给的曲目不带这个字段(那要让每个列表接口都多问
    /// 一次上游),所以取一次全量标识存成集合,推行时本地比对(见 crate::library::liked)。
    liked: crate::library::liked::LikedSet,
    /// 屏蔽规则(#161)。列表的隐藏在服务端,这份只管已经装进队列的歌:
    /// 前进到命中的那首时跳过(见 `playback::advance`)。
    blocks: crate::library::block::BlockSet,
    /// 正在编辑哪个歌单,以及打开它之前列表里摆的那一批歌。
    /// 后者是「把刚才那批加进来」的唯一来源 —— 进歌单那一刻 `tracks`
    /// 就被换掉了(见 crate::library::playlist::Editing)。
    editing: crate::library::playlist::Editing,
    /// 「我的歌单」那一页手上的东西:列表本身,与每个歌单的封面
    /// (见 crate::library::playlist::Shelf)。
    shelf: crate::library::playlist::Shelf,
    /// 曲目行的缩略图。与歌单封面是两套:那边按歌单记,这边按封面 URL 记
    /// (见 crate::imagery::thumbnail)。
    thumbnails: crate::imagery::thumbnail::Thumbnails,
    /// 上次拉当日推荐的推荐日。跨过换批的时刻就过期(见 [`daily_day`]、[`daily_is_due`])。
    /// 只活在进程里 —— 重启重拉一次,不落盘。
    last_daily:
        Rc<std::cell::Cell<Option<chrono::NaiveDate>>>,
    /// 当前这一路流的死亡证明。源结束时问它:放弃过就是断流,没放弃就是放完了。
    /// 两者在播放器那头长得一模一样(见 `docs/adr/0013`)。
    stream: Rc<RefCell<Option<audio::StreamHealth>>>,
    /// 已经备好的下一首:(它是哪一首, 解码器, 健康句柄)。
    ///
    /// 带着 id 是必须的:用户中途点了别的歌、或洗了牌,备的就不是要放的那一首了。
    /// 认错了会放出一首根本没点过的歌([`take_prefetched`] 负责这道校验)。
    prefetched: Prefetched,
    /// 预取是不是正在路上。少了它,轮询每秒都会再起一条下载。
    prefetching: Rc<std::cell::Cell<bool>>,
    /// 上一次预取没成的那一首。少了它,取不到地址(如网易风控)时轮询每秒都会再问
    /// 一遍,一首歌能刷出上百次请求。只拦预取:真放到这首时照常再取一次。
    prefetch_failed: Rc<RefCell<Option<String>>>,
    /// 当前这一路的跳转状态。跳转是异步的 —— `player.seek()` 只把请求送出去,
    /// 真正取字节在解码线程上,成没成要问这里(见 `audio::SeekState`)。
    /// 每首歌一个,换歌时跟着换。
    seeking: Rc<RefCell<Option<audio::SeekState>>>,
    /// 手上这份执行副本是服务端哪个队列的哪一版(见 `playback::execution`)。
    ///
    /// 与 `queue` 并排而不是塞进它:`app_core::Queue` 管的是「放哪一首、
    /// 下一首是谁」,它一个字节都不该知道服务端的存在 —— 断网时自动续播
    /// 照样要走(`docs/adr/0031` 四)。
    execution: Execution,
    /// 遥控时拉下来的那份**只读**队列缓存(见 `queuepage`)。
    ///
    /// 遥控器持有的不是第二份队列真相:它不拿这份决定下一首,只用来画
    /// 那一页(`docs/adr/0031` 三)。
    queue_mirror: queuepage::QueueMirror,
    /// 等下一帧画出来的用户动作(见 `crate::runtime::trace`)。渲染循环也拿着
    /// 同一份,画完一帧就给它们打 `drawn`。
    frames: crate::runtime::trace::Frames,
    /// 下一次起播不从头放:从哪、放不放。跟着组状态起播的那一首用它,起播时取走
    /// (见 `playback::group`)。
    start_at: Rc<std::cell::Cell<Option<report::Start>>>,
    /// 本机作为播放组成员的那份账:跟没跟着时间线、为哪一条起的播、报出去的故障
    /// (见 `playback::group`)。
    alignment: Alignment,
    /// 音量的节流存盘(见 `playback::dispatch::VolumeSave`)。
    volume_save: VolumeSave,
    /// 换过几次歌。封面在后台线程上排队解码时拿它判断「还是不是这一首」——
    /// `playback` 是 `Rc`,过不了线程(见 `imagery::cover::decode_off_thread`)。
    cover_turn: Arc<std::sync::atomic::AtomicU64>,
    /// 正在计的这一段播放挂在哪条服务端事件行上(#157)。换歌或停下时
    /// 取走它去补记听了多久,取不到(还没报上起播、或已经报过)就不补。
    current_play: Rc<RefCell<Option<CurrentPlay>>>,
    /// 这一段播放累计听了多久,补记时报给服务端判「听过」(见 [`report::ListenClock`])。
    /// 起播时清零,自动续播的轮询每秒记一次。
    listen_clock: Rc<std::cell::Cell<ListenClock>>,
    /// 日推刚被打开:下一次摆出日推的行时,滚到在放的那一首(见 `list::push_rows`)。
    reveal_now: Rc<std::cell::Cell<bool>>,
    /// 日推、电台那一批里服务端说已经听过的(见 [`heard`])。
    heard: heard::Heard,
    /// 这个进程已经试过(或正在)找回上次的队列(见 `playback::restore`)。
    restored: Rc<std::cell::Cell<bool>>,
    /// 用户点过几次歌。随机播放键等次序的那一下据此判自己有没有被顶掉(见 `shuffle`)。
    presses: Rc<std::cell::Cell<u64>>,
    /// 电台起播的是哪一批、续取在不在路上(见 `radio`,#159)。
    radio: radio::Radio,
    /// 当前页那张海报的封面,与最近几张的缓存(见 `poster`)。
    poster: poster::PosterDesk,
    /// 通读整首歌的那张台子,读出来的节奏与响度也只在这里(见 `waveform`、`rhythm`)。
    surveyor: audio::survey::Surveyor,
    /// 下一首提前备好的(见 `ahead`)。
    ahead: ahead::Ahead,
    /// 每首歌多久跳起来的账(见 `debut`)。
    debut: Debut,
}

#[cfg(not(target_arch = "wasm32"))]
impl Deck {
    /// 刚开机的一副:什么都没放、没摆、没取过。只有接到外面去的这三样由调用者给。
    fn new(
        group: crate::sync::group::Group,
        media: Rc<crate::media::Bridge>,
        player: Arc<
            Result<audio::Player, audio::AudioError>,
        >,
    ) -> Self {
        Self {
            playback: Rc::new(RefCell::new(
                Playback::default(),
            )),
            queue: Rc::new(RefCell::new(Queue::default())),
            group,
            media,
            lyrics: LyricFeed::new(player.clone()),
            player,
            cover: CoverFeed::default(),
            tracks: Rc::new(RefCell::new(Vec::new())),
            views: Views::default(),
            facets: Default::default(),
            liked: Default::default(),
            blocks: Default::default(),
            editing: Default::default(),
            shelf: Default::default(),
            thumbnails: Default::default(),
            last_daily: Rc::new(std::cell::Cell::new(None)),
            stream: Rc::new(RefCell::new(None)),
            prefetched: Rc::new(RefCell::new(None)),
            prefetching: Rc::new(std::cell::Cell::new(
                false,
            )),
            prefetch_failed: Rc::new(RefCell::new(None)),
            seeking: Rc::new(RefCell::new(None)),
            execution: Execution::default(),
            queue_mirror: Default::default(),
            frames: Default::default(),
            start_at: Rc::new(std::cell::Cell::new(None)),
            alignment: Alignment::default(),
            volume_save: Default::default(),
            cover_turn: Default::default(),
            current_play: Rc::new(RefCell::new(None)),
            listen_clock: Rc::default(),
            reveal_now: Rc::default(),
            heard: heard::Heard::default(),
            restored: Rc::default(),
            presses: Rc::default(),
            radio: radio::Radio::default(),
            poster: poster::PosterDesk::default(),
            surveyor: Default::default(),
            ahead: ahead::Ahead::default(),
            debut: Debut::default(),
        }
    }

    /// 这首被屏蔽了:列表里不摆它。
    fn hides(&self, track: &TrackDto) -> bool {
        crate::library::block::hits(
            &self.blocks,
            &self.liked,
            track,
        )
    }

    /// 队列往前走、往回退、备下一首时跳过这首:被屏蔽的,与暂无音源的红心。
    fn skips(&self, track: &TrackDto) -> bool {
        track.facets.no_source || self.hides(track)
    }
}

/// 把搜索与播放接到音乐页上。
///
/// 音频设备只开一次并常驻:每次播放都重开设备的话,alsa 上会听到明显的咔哒声,
/// 而且第二次开可能因设备被自己占着而失败。启动时开不出来(音频服务还没起来、
/// 没有声卡)不是致命错误:要出声时接着开,开不了挂横幅(见 `OutputFaultBanner`)。
#[cfg(not(target_arch = "wasm32"))]
pub fn bind(
    ui: &MainWindow,
    media: impl FnOnce(
        crate::media::MediaHooks,
    )
        -> Box<dyn crate::media::MediaControls>,
) -> (Feeds, crate::runtime::trace::Frames) {
    let player = Arc::new(audio::Player::new());
    // 第一次开流前把 CDN 的 DNS 暖好,冷开流不再撞 500ms 的解析(#139)
    audio::warm_cdn_dns();
    let media =
        Rc::new(crate::media::bind(ui, &player, media));

    let group = crate::sync::link::bind(ui);

    let deck = Deck::new(group, media, player);

    // 红心先接上再拉:拉回来那一刻会重标列表,而列表这时还是空的,
    // 真正生效的是之后每次 push_rows 里的那次重标。
    crate::library::liked::bind(ui, &deck.liked);
    crate::library::liked::refresh(&deck.liked, ui);
    crate::library::tag::bind(ui);
    // 屏蔽规则(#161):建、删之后重取当前视图,隐藏在服务端出口生效
    let reviewing = deck.clone();
    crate::library::block::bind(
        ui,
        &deck.blocks,
        move |ui| {
            apply_blocks(ui, &reviewing);
        },
    );
    let (looking, updating) = (deck.clone(), deck.clone());
    crate::library::block::bind_dislike(
        ui,
        &deck.blocks,
        move |id| dislike_track(&looking, id),
        move |ui| apply_blocks(ui, &updating),
    );
    // 赞踩(#157):独立于红心,只投影当前这一首。
    crate::library::feedback::bind(ui);

    // 本地歌单的写操作。改完要把当前歌单的曲目重取一遍,而那要用播放队列 ——
    // 队列归这里,所以重取那一步由这边交出去。
    let (reloading, leaving) = (deck.clone(), deck.clone());
    crate::library::playlist::bind_edit(
        ui,
        &deck.editing,
        &deck.shelf,
        move |ui| reload_open_playlist(ui, &reloading),
        move |ui| poster::publish(ui, &leaving),
    );
    crate::library::playlist::bind_shelf(ui, &deck.shelf);
    poster::bind(ui, &deck);
    crate::imagery::wave::bind(ui);

    // 缩略图目录削一次。放在这里而不是写入路径上:几百个文件的 metadata()
    // 是毫秒级,而挂在每次写入后面会让滚一次列表 stat 整个目录几十遍。
    api::sweep_track_artwork();
    bind_needs_cover(ui, &deck);

    bind_volume(ui, &deck);
    bind_seek(ui, &deck);

    bind_search(ui, &deck);
    bind_list(ui, &deck);
    facets::bind(ui, &deck);
    bind_play(ui, &deck);
    bind_controls(ui, &deck);
    bind_outputs(ui, &deck);
    bind_group(ui, &deck);
    queuepage::bind(ui, &deck);
    radio::bind(ui, &deck);
    bind_download(ui, &deck);
    downloads::bind(ui);
    start_auto_advance(ui, &deck);
    start_progress_tick(ui, &deck);
    startup_check(ui);

    ui.global::<Player>().set_playback_text(
        describe_playback(&PlaybackState::Idle).into(),
    );

    // 显卡画面的声音来源。无声卡时没有播放器,自然也没有频谱可看。
    let audio = deck
        .player
        .as_ref()
        .as_ref()
        .ok()
        .map(audio::Player::visualizer);
    let feeds = Feeds {
        audio,
        lyrics: deck.lyrics.clone(),
        cover: deck.cover.clone(),
        ink: deck.poster.ink(),
        rhythm: RhythmFeed::new(deck.surveyor.clone()),
        debut: deck.debut.clone(),
    };
    (feeds, deck.frames.clone())
}

/// wasm 上没有原生音频栈(见 `Cargo.toml` 的条件依赖)。界面照常在,
/// 只是这一页不接任何行为 —— 「余端 graceful 缺省」,不写平台判断到 `.slint` 里。
#[cfg(target_arch = "wasm32")]
pub fn bind(
    ui: &MainWindow,
    _media: impl FnOnce(
        crate::media::MediaHooks,
    )
        -> Box<dyn crate::media::MediaControls>,
) -> (Feeds, crate::runtime::trace::Frames) {
    // 状态行而不是提示:wasm 上这句永远为真,它就是这一端的播放状态。
    ui.global::<Player>()
        .set_playback_text("Web 端暂不支持播放".into());

    // 下载键在这一端点得动却什么都不会发生 —— 那是「界面上不放假东西」
    // (docs/design.md 硬规则 8)最典型的样子。接一句实话上去。
    let weak = ui.as_weak();
    ui.global::<crate::Library>().on_download_track(
        move |_id| {
            if let Some(ui) = weak.upgrade() {
                crate::notice::show(
                    &ui,
                    "Web 端暂不支持下载".to_owned(),
                );
            }
        },
    );

    let feeds = Feeds {
        audio: None,
        lyrics: LyricFeed,
        cover: CoverFeed::default(),
        ink: InkFeed::default(),
        rhythm: RhythmFeed::default(),
        debut: Debut::default(),
    };
    (feeds, crate::runtime::trace::Frames::default())
}

/// 「Web 端暂不支持播放」里的中文也得在子集字体里 —— 但它只在 wasm 上出现,
/// [`playback_copy_only_uses_subset_glyphs`] 那条守不到。这个常量把它摆到
/// 原生也能看见的地方,好让同一个测试覆盖。
#[cfg(test)]
const WASM_NOTICE: &str = "Web 端暂不支持播放";

#[cfg(test)]
mod fixtures;
#[cfg(test)]
mod tests;

#[cfg(not(target_arch = "wasm32"))]
fn dislike_track(
    deck: &Deck,
    id: &str,
) -> Option<TrackDto> {
    if let Some(now) =
        deck.group.now().filter(|now| now.track.id == id)
    {
        return Some(now.track);
    }
    deck.queue
        .borrow()
        .tracks()
        .iter()
        .chain(deck.tracks.borrow().iter())
        .find(|track| track.id == id)
        .cloned()
}

/// 保存规则成功后先走同一条 Next 分派，再移除本机快照里的命中条目。
///
/// 组里只切歌、不动本机那份队列:它是服务端某一版的**执行副本**,与
/// `deck.execution` 的条目号逐位对齐,`group::align` 按条目号找位置、再按位置取歌。
/// 在这里删掉一首,后面每一首就错开一位 —— 线上出过:屏蔽一个歌手之后,组状态在放
/// 第 4 条,本机放的却是第 5 条,再点「不喜欢」就落到了耳朵听到的那首上,而切歌判据
/// 看的是组状态那首,于是屏蔽了也不切。命中的歌在组里由服务端推进时跳过(`skipping_playlist`)。
#[cfg(not(target_arch = "wasm32"))]
fn apply_blocks(ui: &MainWindow, deck: &Deck) {
    let current = if deck.group.is_member() {
        deck.group.now().map(|now| now.track)
    } else {
        deck.queue.borrow().current().cloned()
    };
    if current
        .as_ref()
        .is_some_and(|track| deck.hides(track))
    {
        dispatch(ui, deck, Intent::Next);
    }
    let changed = !deck.group.is_member()
        && deck
            .queue
            .borrow_mut()
            .retain(|track| !deck.hides(track));
    if changed {
        let queue = deck.queue.borrow();
        let (tracks, index) =
            (queue.tracks().to_vec(), queue.index());
        drop(queue);
        publish_local_queue(ui, deck, tracks, index);
    }
    deck.queue_mirror.invalidate_rows();
    queuepage::refresh(ui, deck);
    reload_view(ui, deck);
}
