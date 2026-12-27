//! 播放上报:一次真的出了声的播放,报给服务端记进历史。

use super::*;

/// 挂在哪一条服务端事件行上、这首歌多长(#157)。
///
/// 起播上报成功后记住,换歌或停下时用它补记听了多久 —— 见
/// `playback::transport` 的 `report_previous_listened`。
#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct CurrentPlay {
    pub(super) id: i64,
    pub(super) duration_ms: i64,
    /// 这一行是重启前那个进程记的,恢复时接了过来(见 `playback::restore`):
    /// 按下播放出声时不另记一次起播,接着往这一行上累计。出过一次声就放下。
    pub(super) continued: bool,
}

/// 这一段播放**累计**听了多久(还在放的一次听满一半或 240 秒就算听过,算的是
/// 真听的时间;结束了的不论多久都算,见 `CONTEXT.md`「听过」)。播放器只给位置,而位置被跳转改写过就不再是听了多久 —— 往后拖到
/// 结尾再切走,位置说「听完了」,耳朵只听了几秒。
///
/// 所以每次轮询只把**正常走过**的那一小段累加进来:位置往回走(往回拖、重放)
/// 或一下跳得比 [`ListenClock::MAX_STEP`] 还远(往前拖)的那一下不算,只把起点挪过去。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct ListenClock {
    listened: core::time::Duration,
    last: core::time::Duration,
}

impl ListenClock {
    /// 两次读位置之间,正常播放最多能走多远。轮询一秒一次,留出主线程卡顿的余量。
    const MAX_STEP: core::time::Duration =
        core::time::Duration::from_secs(3);

    /// 接着重启前那一段:已经听了 `listened_ms`,位置从 `at` 起算。
    pub(super) fn resumed(
        listened_ms: i64,
        at: core::time::Duration,
    ) -> Self {
        Self {
            listened: core::time::Duration::from_millis(
                u64::try_from(listened_ms).unwrap_or(0),
            ),
            last: at,
        }
    }

    /// 读到此刻的位置,把正常走过的那一段记上。
    #[must_use]
    pub(super) fn observe(
        self,
        position: core::time::Duration,
    ) -> Self {
        let walked = position.saturating_sub(self.last);
        let listened = if position > self.last
            && walked <= Self::MAX_STEP
        {
            self.listened + walked
        } else {
            self.listened
        };
        Self {
            listened,
            last: position,
        }
    }

    /// 累计听了多少毫秒。
    pub(super) fn listened_ms(self) -> i64 {
        i64::try_from(self.listened.as_millis())
            .unwrap_or(i64::MAX)
    }
}

/// 起播上报的判据:声音真的出来那一刻报一次,同一次播放不重复报。
///
/// `last` 是上一次记住的身份,由调用方跨帧持有。返回 `Some` 就是这一帧要报的
/// 那一首,身份取 (平台, 平台内 id) —— 歌曲的身份本来就是这一对(contract)。
///
/// - `Playing` 且与 `last` 不同:报,并记住它;
/// - `Playing` 且与 `last` 相同:不报。轮询每秒经过一次,不去重的话一首三分钟
///   的歌会报出一百八十次播放;
/// - 其余状态:不报,并把 `last` 清掉。清掉是为了「重放同一首」—— 重新点会先
///   经过 `Loading`,不清的话单曲循环整晚只记一次,而它确实放了一整晚。
///
/// 只认 `Playing` 就等于只认「出声了」:取流失败停在 `Failed`,准备期间被顶掉的
/// 那次连状态都没换(`app_core::play` 的代际校验),两者都到不了这里。
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn play_to_report(
    state: &PlaybackState,
    last: &mut Option<(String, String)>,
) -> Option<(String, String)> {
    let PlaybackState::Playing(track) = state else {
        *last = None;
        return None;
    };
    let now = (track.platform.clone(), track.id.clone());
    if last.as_ref() == Some(&now) {
        return None;
    }
    *last = Some(now.clone());
    Some(now)
}

/// 把一首歌准备到「随时能出声」为止:取直链 → 开流 → 解码。**慢**的那一半。
///
/// 这是注入给 `app_core::play` 的 `prepare`。`app-core` 只看到"一个返回 Result
/// 的 future",看不到 HTTP,也看不到 alsa。
///
/// 停在解码,不往下走:再往下就是把源塞进播放器,那一步不可撤销。中间隔着
/// 一次代际校验 —— 准备期间被顶掉的这一份就地丢掉(见 `app_core::play`)。
#[cfg(not(target_arch = "wasm32"))]
///
/// `notice` 是要不要把失败说给用户听:点播给一个窗口句柄,预取给 `None`
/// —— 预取失败不声张(见 [`super::playback::advance::start_prefetch`])。
pub(super) async fn prepare(
    player: Arc<Result<audio::Player, audio::AudioError>>,
    notice: Option<slint::Weak<MainWindow>>,
    track: TrackDto,
    health: audio::StreamHealth,
) -> Result<(audio::Loaded, audio::StreamHealth), String> {
    // 没声卡就在这里认输,别等下载完才发现放不了。
    if let Err(error) = player.as_ref() {
        return Err(error.to_string());
    }

    // 声学验收(#137 ⑤):debug 档里配了测试媒体就改放它,见 `api::test_media_url`。
    if let Some(template) = api::test_media_url() {
        // 标记音频的长度跟曲目元数据一致:主端按元数据时长预告下一首,长短不一就会让
        // 各台在不同时刻换歌。
        let url = template.replace(
            "{duration_ms}",
            &track.duration_ms.to_string(),
        );
        log::warn!(
            "测试媒体钩子生效: {} 改从 {url} 取",
            track.id
        );
        return audio::load(&url)
            .await
            .map_err(|error| error.to_string());
    }
    let entry = cache_entry(&track);
    if let Some(entry) = &entry
        && let Some(decoded) = entry.open(&health).await
    {
        return Ok((decoded, health));
    }
    let source = api::play_source(&track.id)
        .await
        .map_err(|error| source_failure(notice, &error))?;
    open_source(&track, source, entry, health).await
}

#[cfg(not(target_arch = "wasm32"))]
fn source_failure(
    notice: Option<slint::Weak<MainWindow>>,
    error: &api::ApiError,
) -> String {
    if let Some(ui) = notice.and_then(|weak| weak.upgrade())
    {
        crate::pages::account::report_failure(
            &ui,
            "点播失败",
            error,
        );
    }
    crate::pages::account::request_failure_text(error)
}

#[cfg(not(target_arch = "wasm32"))]
async fn open_source(
    track: &TrackDto,
    source: api::PlaySourceDto,
    entry: Option<audio::CacheEntry>,
    health: audio::StreamHealth,
) -> Result<(audio::Loaded, audio::StreamHealth), String> {
    let archived = source.archived;
    let primary =
        open_audio(source, entry.clone(), health).await;
    match primary {
        Err(error) if archived => {
            log::warn!("归档开流失败，尝试网易云直链");
            let direct = api::direct_source(&track.id).await
                .map_err(|fallback| format!("{error}，取直链也失败了: {fallback}"))?;
            open_audio(
                direct,
                entry,
                audio::StreamHealth::for_track(
                    track.duration_ms,
                ),
            )
            .await
        }
        result => result,
    }
}

#[cfg(not(target_arch = "wasm32"))]
async fn open_audio(
    source: api::PlaySourceDto,
    entry: Option<audio::CacheEntry>,
    health: audio::StreamHealth,
) -> Result<(audio::Loaded, audio::StreamHealth), String> {
    let cache = entry.filter(|_| !source.trial);
    audio::load_track(&source.url, cache, health)
        .await
        .map_err(|error| error.to_string())
}

#[cfg(not(target_arch = "wasm32"))]
fn cache_entry(
    track: &TrackDto,
) -> Option<audio::CacheEntry> {
    let dir = api::state_file("track-cache")?;
    let token = api::session::token()?;
    let mut key = blake3::Hasher::new();
    for part in [&token, &track.platform, &track.id] {
        key.update(&(part.len() as u64).to_le_bytes());
        key.update(part.as_bytes());
    }
    Some(audio::CacheEntry::new(
        &dir,
        key.finalize().as_bytes(),
    ))
}

/// 把备好的源交给播放器。**不可撤销**的那一半,同步、立刻生效。
///
/// 无声卡时这里什么都不做 —— 那种情况 [`prepare`] 已经先报了错,走不到这里。
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn emit(
    player: &Arc<Result<audio::Player, audio::AudioError>>,
    stream: &Rc<RefCell<Option<audio::StreamHealth>>>,
    seeking: &Rc<RefCell<Option<audio::SeekState>>>,
    decoded: audio::Loaded,
    health: audio::StreamHealth,
    start: Option<Start>,
) {
    use audio::buffered;
    use audio::pcm::normalize;

    let Ok(player) = player.as_ref() else { return };
    // 换歌即换证据。上一首的死亡证明留着的话,新歌一放空就会被误报成断流。
    stream.borrow_mut().replace(health.clone());
    // 先归一再缓冲,顺序是硬的:`buffered` 交出的源对外声称 48kHz 立体声,
    // 格式得先对上;缓冲把解码挪到自己的线程,声卡回调从此不碰网络(见
    // `audio::buffered`)。少了这一层,网络抖一下就是设备欠载。
    let source =
        buffered(normalize(decoded)).with_download(health);
    // 跳转状态得在源被交出去之前取走:此后它归 rodio,外面再也够不着。
    seeking.borrow_mut().replace(source.seek_state());
    match start {
        None => player.play_feed(source),
        // 迁移过来的那一首从锚点接着放(#137 ③)。跳不动就停在暂停上、说一句,
        // 不从 0:00 放起来 —— 那会让用户把整首从头再听一遍,还以为是迁移成功了。
        Some(start) => {
            if let Err(error) = player.play_from(
                source,
                start.at,
                start.playing,
            ) {
                log::warn!(
                    "迁移过来的那一首跳不到 {:?}: {error}",
                    start.at
                );
            }
        }
    }
}

/// 一首歌不从头放时,从哪、放不放。迁移过来的那一首用它(#137 ③)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Start {
    pub(super) at: core::time::Duration,
    pub(super) playing: bool,
}
