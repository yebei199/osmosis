//! 目录侧的线上格式:曲目、歌手、搜索结果、播放源与歌词。

use serde::{Deserialize, Serialize};

use crate::PlaylistDto;

/// 一首可播放的歌曲。
///
/// 只保留客户端此刻用得上的字段。上游(bang-dream)的 `Track` 还有音质规格、
/// 付费等级等等 —— 用到时再加,新增可选字段是兼容变更,不必动 [`PROTOCOL_VERSION`]。
#[derive(
    Debug, Clone, PartialEq, Eq, Serialize, Deserialize,
)]
pub struct TrackDto {
    /// 歌曲所属的平台,如 `"netease"`。
    ///
    /// 只有一个平台时它恒为同一个值,看着多余 —— 但歌曲的身份**本来就是**
    /// `(平台, 平台内 id)`,少了它,接第二个平台时两边的 id 会静默撞车。
    pub platform: String,
    /// 平台内的歌曲 id。与 [`Self::platform`] 合起来才唯一。
    pub id: String,
    pub title: String,
    /// 别名或副标题,常见于日文原名。平台没给就是 `None`。
    pub alias: Option<String>,
    /// 歌手名。保持列表形态 —— 怎么拼接是显示问题,属于 UI。
    pub artists: Vec<String>,
    /// 平台身份供规则匹配；旧响应缺失时回退到名字。
    #[serde(
        default,
        skip_serializing_if = "Vec::is_empty"
    )]
    pub artist_identities: Vec<crate::ArtistIdentityDto>,
    /// 封面图地址。平台没给就是 `None`,不用空串冒充。
    pub cover: Option<String>,
    /// 时长,毫秒。与上游同单位,不做换算。
    pub duration_ms: i64,
    /// 所属专辑。平台没给(单曲、下架)就是 `None`。
    ///
    /// `serde(default)`:老服务端的响应里没有这个字段,新客户端照样解得开。
    #[serde(default)]
    pub album: Option<AlbumRefDto>,
    /// 这个账号对这首歌的聚合:听过几次、赞踩、喜爱度、跳过率、歌词标记、标签(#160)。
    ///
    /// 只有歌单类接口填它,其余路径(搜索、队列、信令)给默认值,且默认值不上线 ——
    /// 信令有大小上限,没意义的零不该占那份额度。
    #[serde(
        default,
        skip_serializing_if = "TrackFacetsDto::is_empty"
    )]
    pub facets: TrackFacetsDto,
}

/// 歌单视图分组与筛选要的那几样(#160)。都是这个账号自己的,不是平台的。
#[derive(
    Debug,
    Clone,
    Default,
    PartialEq,
    Eq,
    Serialize,
    Deserialize,
)]
#[serde(default)]
pub struct TrackFacetsDto {
    /// 起播过几次。
    pub play_count: u32,
    /// `-1` 踩,`1` 赞,`2` 特别喜欢,没表态是 `None`。抽屉里那几块按它画高亮。
    pub verdict: Option<i16>,
    /// 喜爱度 ×1000,`-1000..=1000`(ADR 0042):赞踩那一档作锚,播放行为在 ±200 以内
    /// 修正。没表态也没听过就是 0 —— 那正是「一般」的中点,不必另设「未知」。
    /// 公式在服务端 `score` 模块,客户端只拿它分档。老服务端不给,读成 0。
    pub score: i16,
    /// 跳过率,百分数取整。没有一次记下了听多久的播放就是 `None` ——
    /// 算不出来不等于 0%。口径在服务端 `store::facets`。
    pub skip_rate: Option<u8>,
    /// 有没有歌词。还没探过是 `None`。
    pub lyric_kind: Option<LyricKindDto>,
    /// 打上的标签名。
    pub tags: Vec<String>,
    /// 这个账号的红心,平台没有音源、我们也没存到:放不出来,列表标「暂无音源」,
    /// 队列跳过它(用户 2026-12-27 定)。服务端存到了就自己变回 `false`。
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub no_source: bool,
    /// 日推里这一首是哪一天推的(`YYYY-MM-DD`,推荐日按北京时间 6 点换)。只有
    /// `/daily` 与 `/daily/heard` 填,列表据此分出「今天」「昨天」。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub picked_on: Option<String>,
}

impl TrackFacetsDto {
    pub fn is_empty(&self) -> bool {
        self == &Self::default()
    }
}

/// `GET /radio/list` 与 `POST /radio/more` 的响应体(#186):这个账号那一份共享电台歌单,
/// 所有设备读到的都一样。先加进来的在前。
#[derive(
    Debug,
    Clone,
    Default,
    PartialEq,
    Eq,
    Serialize,
    Deserialize,
)]
pub struct RadioListDto {
    /// 还没听过的。
    pub tracks: Vec<TrackDto>,
    /// 听过的,电台区「已听过」摆它们。
    pub heard: Vec<TrackDto>,
}

/// 电台续歌带的一个筛选条件(#166):歌单视图里选中的一个 chip。
///
/// `label` 就是 chip 上那几个字(「有歌词」「3 分钟以内」……),同一维度内是或、
/// 跨维度是且。分段口径两侧各算一遍:客户端 `app_core::facets`,服务端
/// `routes::catalog::radio::filter`,服务端有一条对拍测试钉住两边一致。
#[derive(
    Debug,
    Clone,
    PartialEq,
    Eq,
    Hash,
    Serialize,
    Deserialize,
)]
pub struct FacetPickDto {
    pub facet: FacetDto,
    pub label: String,
}

/// 能当筛选条件的维度。歌手与专辑只分组、不当 chip,不在这里。
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Hash,
    Serialize,
    Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum FacetDto {
    Duration,
    Lyric,
    Plays,
    SkipRate,
    /// 喜爱度分档(ADR 0042)。线上从前叫 `verdict`(赞 / 踩 / 未表态),老客户端还会
    /// 这么发,认作同一维;它们带的老 chip 文字对不上新分档,那一维筛不出歌。
    #[serde(alias = "verdict")]
    Score,
    Tag,
}

/// 歌单类列表的排序键(`GET /liked?sort=`、`GET /playlists/local/{id}/tracks?sort=`)。
/// 次序由服务端排好(`docs/adr/0021`),客户端照摆。不带就是加入时间。
#[derive(
    Debug,
    Clone,
    Copy,
    Default,
    PartialEq,
    Eq,
    Hash,
    Serialize,
    Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum TrackSortDto {
    /// 加入时间,最近加的在前。
    #[default]
    Added,
    /// 喜爱度高的在前,同分保持加入时间的次序。
    Score,
    /// 起播次数多的在前,同样稳定。
    Plays,
}

impl TrackSortDto {
    /// 查询串里的写法,与 serde 的名字一致。
    pub fn as_query(self) -> &'static str {
        match self {
            Self::Added => "added",
            Self::Score => "score",
            Self::Plays => "plays",
        }
    }
}

/// 一首歌有没有歌词(#156 探出来的标记)。
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Hash,
    Serialize,
    Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum LyricKindDto {
    /// 平台没有歌词。
    #[serde(rename = "none")]
    Missing,
    /// 平台标了纯音乐。
    Instrumental,
    /// 有原文歌词。
    Lyric,
    /// 有歌词,还带翻译。
    Translated,
}

/// 曲目里内嵌的专辑:只有身份与名字,够分组、够点进去。
///
/// 封面、年份这些是专辑详情,曲目上不带 —— 曲目已有自己的封面。
#[derive(
    Debug, Clone, PartialEq, Eq, Serialize, Deserialize,
)]
pub struct AlbumRefDto {
    pub id: String,
    pub name: String,
}

/// `GET /search/tracks` 的响应体。
///
/// 三类搜索各有一条路由、各有一个响应类型,而不是一条路由带 `?type=`:
/// URL 与响应形状因此是**同一个决定**,不是两个必须彼此对上的决定。
#[derive(
    Debug, Clone, PartialEq, Eq, Serialize, Deserialize,
)]
pub struct SearchDto {
    pub tracks: Vec<TrackDto>,
    /// 还有没有下一页。翻页由客户端持有 offset 自行推进。
    pub has_more: bool,
    /// 这一页里命中屏蔽规则、没给出来的有几首(#161)。
    #[serde(default)]
    pub hidden: usize,
}

/// 一个歌手。
///
/// 内嵌在 [`TrackDto`] 里的歌手只是个名字(那里 `artists` 是 `Vec<String>`) ——
/// 那是显示用的;这里是搜索结果里的歌手**实体**,能点进去。
#[derive(
    Debug, Clone, PartialEq, Eq, Serialize, Deserialize,
)]
pub struct ArtistDto {
    pub id: String,
    pub name: String,
    /// 头像。平台没给就是 `None`,不用空串冒充。
    pub avatar: Option<String>,
    /// 专辑数,取自平台。
    pub album_count: i32,
}

/// `GET /search/artists` 的响应体。
#[derive(
    Debug, Clone, PartialEq, Eq, Serialize, Deserialize,
)]
pub struct ArtistSearchDto {
    pub artists: Vec<ArtistDto>,
    pub has_more: bool,
}

/// `GET /search/playlists` 的响应体。
///
/// 不复用 [`PlaylistsDto`]:那是「我的歌单」那张合并列表,没有翻页;
/// 搜索结果有。硬塞一个恒为 false 的字段等于让客户端解读一个没有意义的信号。
#[derive(
    Debug, Clone, PartialEq, Eq, Serialize, Deserialize,
)]
pub struct PlaylistSearchDto {
    pub playlists: Vec<PlaylistDto>,
    pub has_more: bool,
}

/// 一批曲目。`GET /daily` 与 `GET /liked` 的响应体。
///
/// 不复用 [`SearchDto`]:它带 `has_more`,而每日推荐本来就只有固定一批,
/// 硬塞一个恒为 false 的字段等于让客户端去解读一个没有意义的信号。
#[derive(
    Debug, Clone, PartialEq, Eq, Serialize, Deserialize,
)]
pub struct TracksDto {
    pub tracks: Vec<TrackDto>,
    /// 平台给不出详情、因此没能出现在 `tracks` 里的曲目有几首。
    ///
    /// 它们的成员关系写不进缓存(外键要求先有详情),所以只能不给 —— 但要报出
    /// 数目,否则歌单静默变短,用户分不清「我少点了一个红心」和「平台不给这首歌
    /// 的详情」。常态是 0。
    ///
    /// `serde(default)` 是必需的:服务端与客户端不同时上线,旧的那一半发出来的
    /// 报文没有这个字段,不能因此整条解不出来。
    #[serde(default)]
    pub unavailable: usize,
    /// 命中屏蔽规则、因此没给出来的有几首(#161)。报出来的理由同上:
    /// 不说一声,用户会以为歌单对不上网易云、或者搜不到。
    #[serde(default)]
    pub hidden: usize,
}

/// `GET /play/{track_id}` 的响应体:一次取到的可播放源。
///
/// 这些字段属于"这次取到的源"而非歌曲本身 —— 换个音质档位再取会得到不同的值。
#[derive(
    Debug, Clone, PartialEq, Eq, Serialize, Deserialize,
)]
pub struct PlaySourceDto {
    /// True for an archived copy. Older servers omit this field.
    #[serde(default)]
    pub archived: bool,
    /// 平台签发的临时直链。带签名、会过期,**不要缓存**。
    pub url: String,
    /// 音频容器格式,如 `"mp3"`、`"flac"`。
    pub format: String,
    /// 码率,bit/s。
    pub bit_rate: i32,
    /// 是否只是试听片段(通常 30 秒)。
    ///
    /// 必须送到客户端:不告诉用户的话,一首歌放到 30 秒就停会被当成播放器坏了。
    pub trial: bool,
    /// 实际拿到的音质(#147)。旧服务端不给,所以可空。
    #[serde(
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub quality: Option<QualityDto>,
}

/// 一次取到的源实际是什么音质,与音源无关(#147,`docs/adr/0034`)。
#[derive(
    Debug, Clone, PartialEq, Eq, Serialize, Deserialize,
)]
pub struct QualityDto {
    /// 档位:`low`、`standard`、`high`、`lossless`、`hi_res`。
    pub tier: String,
    /// 容器格式,小写,如 `"flac"`。
    pub format: String,
    /// 码率,bit/s。
    pub bit_rate: i32,
    /// 位深。音源不报、也没看过文件头时是 `None`。
    pub bits_per_sample: Option<i32>,
    /// 采样率,Hz。同上。
    pub sample_rate: Option<i32>,
}

/// 歌词的一行。
///
/// 时间轴取**行级**:上游同时提供逐字(`LyricWord`),但那一档要等行级链路
/// 跑通后另议(见 issue #16)。届时加一个可空的 `words` 字段即可,是兼容变更。
#[derive(
    Debug, Clone, PartialEq, Eq, Serialize, Deserialize,
)]
pub struct LyricLineDto {
    /// 本行开始的时刻,毫秒,相对歌曲开头。与上游同单位,不做换算。
    pub start_ms: i64,
    /// 本行结束的时刻,毫秒。上游没给时与 `start_ms` 相同 ——
    /// 「当前是第几行」由下一行的开始时刻决定,不依赖这个字段。
    pub end_ms: i64,
    pub text: String,
    /// 译文。没有翻译的歌就是 `None`,不用空串冒充。
    pub translation: Option<String>,
}

/// `GET /lyric/{track_id}` 的响应体。
///
/// **空行表不是失败**:纯音乐、上游未收录都会给出空表,客户端据此隐藏歌词区,
/// 而不是弹一个错误 —— 「这首歌没有歌词」是正常状态,不是故障。
#[derive(
    Debug, Clone, PartialEq, Eq, Serialize, Deserialize,
)]
pub struct LyricDto {
    pub lines: Vec<LyricLineDto>,
}

/// `GET /liked/ids` 的响应体:红心的**全量标识**。
///
/// 与 [`TracksDto`] 是两件事:那个是一页曲目,这个是一个集合。界面每一行都要问
/// 「这一首红心没有」,而分页的曲目回答不了这个问题。
#[derive(
    Debug, Clone, PartialEq, Eq, Serialize, Deserialize,
)]
pub struct TrackIdsDto {
    /// 平台内的曲目 id。目前只有网易云一个平台,故不带平台名 ——
    /// 接第二个平台时这里要变成 `(平台, id)` 对,那是不兼容变更。
    pub track_ids: Vec<String>,
}

/// `POST /shuffle` 的响应体:请求里那些曲目([`TrackIdsDto`])排好的播放次序
/// (`docs/adr/0051`)。
///
/// 给的是**请求里的下标**而不是曲目 id:队列里同一首歌可以出现多次,id 分不清是哪一条。
#[derive(
    Debug, Clone, PartialEq, Eq, Serialize, Deserialize,
)]
pub struct ShuffledDto {
    /// 请求下标的一个排列,先放的在前。
    pub order: Vec<u32>,
}
