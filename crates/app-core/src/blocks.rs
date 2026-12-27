//! 客户端已有队列与视图的屏蔽匹配入口(#181)。
//!
//! 服务端过滤未来响应，客户端保存成功后清理已有批次。
//! 两端共同调用 contract 的纯匹配。

use contract::{BlockRuleDto, TrackDto};

/// 这首歌命不命中任一条规则。标签认的是曲目带着的 `facets.tags` ——
/// 那是装进队列那一刻的,之后才打的标签认不出来。
/// `liked`:这首在不在本机手上的红心集合里,歌手规则不管红心。
// ponytail: 标签用的是入队时的快照;真要认后打的标签,得在前进时问一次服务端
pub fn hits(
    rules: &[BlockRuleDto],
    track: &TrackDto,
    liked: bool,
) -> bool {
    contract::block_hits(rules, track, liked)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    /// 匹配本身在 contract 里测;这里只看「是不是红心」原样传了过去。
    #[test]
    fn whether_it_is_liked_reaches_the_matcher() {
        let rules = [serde_json::from_value(json!({
            "id": "1", "kind": "artist", "value": "甲", "label": "甲",
        }))
        .expect("歌手规则")];
        let track = serde_json::from_value(json!({
            "platform": "netease", "id": "1", "title": "歌",
            "artists": ["甲"], "duration_ms": 1,
        }))
        .expect("曲目");

        assert!(super::hits(&rules, &track, false));
        assert!(!super::hits(&rules, &track, true));
    }
}
