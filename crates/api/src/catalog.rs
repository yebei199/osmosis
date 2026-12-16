//! 目录侧的只读请求:健康检查、搜索、播放直链、每日推荐、红心与歌词。

use contract::{
    ArtistSearchDto, FacetPickDto, HealthDto, LyricDto,
    PROTOCOL_VERSION, PlaySourceDto, PlaylistSearchDto,
    RadioListDto, SearchDto, TrackSortDto, TracksDto,
};

use crate::url::{
    artist_tracks_url, lyric_url, play_url, search_url,
    sorted_url,
};
use crate::{ApiError, base_url, cache, platform};

/// `GET /health`。
///
/// 校验协议版本是 `contract` 存在的意义所在:服务端换了线上格式而客户端没跟上时,
/// 这里立刻报错,而不是让某个字段静默地变成默认值。
pub async fn health() -> Result<HealthDto, ApiError> {
    let dto: HealthDto = platform::get_json(format!(
        "{}/health",
        base_url()
    ))
    .await?;

    check_version(dto)
}

/// 版本校验本身。从 [`health`] 里抽出来,好让它离开网络单独被测 ——
/// `base_url()` 是编译期常量,同一进程内无法把请求指向一个版本不同的假服务端。
///
/// 这条分支在本仓库里是**可达的**:手机上装着的旧 APK 焊死了它编译那一刻的
/// [`PROTOCOL_VERSION`],而开发机上的 server 每次都从当前源码重新编译。
fn check_version(
    dto: HealthDto,
) -> Result<HealthDto, ApiError> {
    if dto.protocol_version != PROTOCOL_VERSION {
        return Err(ApiError::VersionMismatch {
            expected: PROTOCOL_VERSION,
            actual: dto.protocol_version,
        });
    }
    Ok(dto)
}

/// `GET /search/tracks?q=…`。
pub async fn search_tracks(
    keyword: &str,
) -> Result<SearchDto, ApiError> {
    platform::get_json(search_url("tracks", keyword)).await
}

/// `GET /search/artists?q=…`。
pub async fn search_artists(
    keyword: &str,
) -> Result<ArtistSearchDto, ApiError> {
    platform::get_json(search_url("artists", keyword)).await
}

/// `GET /search/playlists?q=…`。
///
/// 只搜平台的歌单。本地歌单已经在手上,过滤是界面的事。
pub async fn search_playlists(
    keyword: &str,
) -> Result<PlaylistSearchDto, ApiError> {
    platform::get_json(search_url("playlists", keyword))
        .await
}

/// `GET /artists/{id}/tracks` —— 某个歌手的热门曲目。
///
/// 搜到的歌手点下去听什么。不是这个歌手的全部作品 —— 平台给的就是「此刻热门」
/// 那几首,要全部得另开一条路。
pub async fn artist_tracks(
    artist_id: &str,
) -> Result<TracksDto, ApiError> {
    platform::get_json(artist_tracks_url(artist_id)).await
}

/// `GET /play/{track_id}`。
///
/// 拿到的是一条**临时**直链,带签名会过期。别缓存 —— 过期后服务端返回的
/// 是一个 HTML 错误页,解码那头会报"这不是音频",症状离病因很远。
pub async fn play_source(
    track_id: &str,
) -> Result<PlaySourceDto, ApiError> {
    platform::get_json(play_url(track_id)).await
}

/// Request a direct platform URL when an archived copy fails to open.
pub async fn direct_source(
    track_id: &str,
) -> Result<PlaySourceDto, ApiError> {
    platform::get_json(format!(
        "{}/direct",
        play_url(track_id)
    ))
    .await
}

/// 本地缓存里的日推,连同它是哪一天的。推荐隔天就是另一批,不认日子的话
/// 每天第一次进来先摆的都是昨天那份。旧版存的裸列表解不出来,当没有。
#[derive(serde::Serialize, serde::Deserialize)]
struct DailySnapshot {
    day: String,
    tracks: TracksDto,
}

/// `GET /daily` —— 今日推荐。成功的那份连同 `day` 记进本地缓存。
pub async fn daily(
    day: String,
) -> Result<TracksDto, ApiError> {
    let tracks: TracksDto =
        platform::get_json(daily_url()).await?;
    let kept = cache::keep(
        daily_url(),
        DailySnapshot { day, tracks },
    )
    .await?;
    Ok(kept.tracks)
}

/// [`daily`] 记下的 `day` 那一天的推荐,别的日子是 `None`。不碰网络。
pub async fn cached_daily(
    day: String,
) -> Option<TracksDto> {
    let kept: DailySnapshot =
        cache::recall(daily_url()).await?;
    (kept.day == day).then_some(kept.tracks)
}

/// 最近一次记下的推荐,不管哪一天。断网时才拿它顶。不碰网络。
pub async fn last_daily() -> Option<TracksDto> {
    let kept: DailySnapshot =
        cache::recall(daily_url()).await?;
    Some(kept.tracks)
}

fn daily_url() -> String {
    format!("{}/daily", base_url())
}

/// 电台的两种模式(#159)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RadioMode {
    /// 私人 FM。
    Fm,
    /// 心动模式:以 `seed` 这首为起点。
    Heart { seed: String },
}

/// `GET /radio` —— 一批没听过的新歌。每次都是新的一批,不进缓存。
/// `filter` 不空就只要过得了这些筛选的(#166)。
///
/// 可能是空的:服务端把听过的都丢掉,问满上限仍凑不出就交空批。
pub async fn radio(
    mode: &RadioMode,
    filter: &[FacetPickDto],
) -> Result<TracksDto, ApiError> {
    let mut url = match mode {
        RadioMode::Fm => {
            format!("{}/radio?mode=fm", base_url())
        }
        RadioMode::Heart { seed } => format!(
            "{}/radio?mode=heart&seed={}",
            base_url(),
            crate::url::encode_component(seed)
        ),
    };
    if !filter.is_empty() {
        let json = serde_json::to_string(filter)
            .expect("筛选条件总能序列化");
        url.push_str("&filter=");
        url.push_str(&crate::url::encode_component(&json));
    }
    platform::get_json(url).await
}

/// `GET /daily/heard` —— 日推里听过的,日推页「已听过」摆它们。
pub async fn daily_heard() -> Result<TracksDto, ApiError> {
    platform::get_json(format!(
        "{}/daily/heard",
        base_url()
    ))
    .await
}

/// `GET /radio/list` —— 账号那一份共享电台歌单(#186),各台读到的一样。
pub async fn radio_list() -> Result<RadioListDto, ApiError>
{
    platform::get_json(format!("{}/radio/list", base_url()))
        .await
}

/// `POST /radio/more` —— 服务端从私人 FM 拉一批新歌追加进共享歌单,交回追加后的整份。
/// `filter` 不空就只加过得了这些筛选的(#166)。
pub async fn radio_more(
    filter: &[FacetPickDto],
) -> Result<RadioListDto, ApiError> {
    let mut url = format!("{}/radio/more", base_url());
    if !filter.is_empty() {
        let json = serde_json::to_string(filter)
            .expect("筛选条件总能序列化");
        url.push_str("?filter=");
        url.push_str(&crate::url::encode_component(&json));
    }
    platform::send_json::<(), RadioListDto>(
        reqwest::Method::POST,
        url,
        None,
    )
    .await
}

/// `GET /liked?sort=` —— 我喜欢的音乐,全量,按 `sort` 排好(服务端排,ADR 0021)。
/// 成功的那份记进本地缓存,每种排序各一份。
pub async fn liked(
    sort: TrackSortDto,
) -> Result<TracksDto, ApiError> {
    cache::fetch(liked_page_url(sort)).await
}

/// 上一次 [`liked`] 按同一种排序取到的那份。不碰网络。
pub async fn cached_liked(
    sort: TrackSortDto,
) -> Option<TracksDto> {
    cache::recall(liked_page_url(sort)).await
}

fn liked_page_url(sort: TrackSortDto) -> String {
    sorted_url(format!("{}/liked", base_url()), sort)
}

/// `GET /lyric/{track_id}`。
///
/// 没有歌词(纯音乐、上游未收录)时给**空行表**而不是错误 —— 这条语义从
/// 服务端一路保持到这里,客户端据此隐藏歌词区,不必把它当故障处理。
pub async fn lyric(
    track_id: &str,
) -> Result<LyricDto, ApiError> {
    platform::get_json(lyric_url(track_id)).await
}

#[cfg(test)]
mod tests;
