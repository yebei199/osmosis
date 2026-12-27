//! 每首歌的赞踩(#157,ADR 0042 多了「特别喜欢」),与一次播放听了多久。

use serde::{Deserialize, Serialize};

/// `PUT /feedback/{track_id}` 的请求体。
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Serialize,
    Deserialize,
)]
pub struct SetFeedbackDto {
    /// `-1` 踩,`1` 赞,`2` 特别喜欢(ADR 0042)。取消改发 `DELETE`,不是把这个字段
    /// 传成 0 —— 未表态用"有没有这一行"表达,值域里没有它。
    pub verdict: i16,
}

/// `GET /feedback/{track_id}` 的响应体:这首歌此刻的赞踩(`-1`/`1`/`2`),没表态过是 `None`。
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Serialize,
    Deserialize,
)]
pub struct FeedbackDto {
    pub verdict: Option<i16>,
    /// 此刻的喜爱度,口径同 [`crate::TrackFacetsDto::score`]。老服务端不给。
    #[serde(
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub score: Option<i16>,
}

/// `POST /played` 的响应体:这一行播放事件的 id。
///
/// 客户端拿它去 `PATCH /played/{id}/listened` 补听了多久 —— 起播与补记
/// 分两次请求,补记那次可能因为进程被杀而永远不发生,所以两者不能合成一次。
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Serialize,
    Deserialize,
)]
pub struct PlayedAckDto {
    pub id: i64,
}

/// `PATCH /played/{id}/listened` 的请求体。
///
/// 只报原始数字,完播/跳过的口径由服务端查询时判定 —— 与事件流「口径想改就改」
/// 同一个理由(见服务端 `history` 模块)。跳过口径在服务端 `store::facets::SKIP_WITHIN_MS`。
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Serialize,
    Deserialize,
)]
pub struct ListenedDto {
    pub listened_ms: i64,
    pub duration_ms: i64,
    /// 这一次播放到此结束了(切走、放完、停下),不是放着时的检查点。
    /// 结束了的播放不管听了多久都算听过(用户 2026-11-11)。旧客户端不带它,按检查点算。
    #[serde(default)]
    pub ended: bool,
}
