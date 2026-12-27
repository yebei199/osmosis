//! 随机播放的次序(`docs/adr/0051`):按喜爱度与多久没听加权,逐首抽、不放回。
//!
//! 纯函数,不碰库、不读钟:喜爱度与「上次听进去」归 [`crate::store::facets`] 取,
//! 种子由调用方给。独奏(`POST /shuffle`)与播放组的次序都从这里来。

use std::hash::{DefaultHasher, Hash, Hasher};

use crate::score;

/// 每差一档喜爱度([`score::LIKED`] 那么远),权重差几倍。
const TIER_RATIO: f64 = 3.0;

/// 刚听过的歌权重打到几折。
const FRESH_FACTOR: f64 = 1.0 / 3.0;

/// 听进去之后这么多天内一直打到底。
const FRESH_DAYS: f64 = 1.0;

/// 满这么多天回到不打折。
const RECOVERED_DAYS: f64 = 7.0;

/// 一首歌在这次洗牌里的权重,恒为正。`score` 是 ×1000 的喜爱度;`heard_days` 是距上次
/// 听进去几天,从没听进去过是 `None`。
#[must_use]
pub fn weight(score: i16, heard_days: Option<f64>) -> f64 {
    let tiers = f64::from(score) / f64::from(score::LIKED);
    let recency = heard_days.map_or(1.0, |days| {
        let back = ((days - FRESH_DAYS)
            / (RECOVERED_DAYS - FRESH_DAYS))
            .clamp(0.0, 1.0);
        FRESH_FACTOR + (1.0 - FRESH_FACTOR) * back
    });
    TIER_RATIO.powf(tiers) * recency
}

/// 按权重不放回抽完一轮:`weights` 下标的一个排列,先放的在前。权重须为正。
///
/// 指数竞赛:每首取 `-ln(u)/w` 从小到大排,与逐首按剩余权重抽同分布,O(n log n)。
#[must_use]
pub fn order(weights: &[f64], seed: u64) -> Vec<usize> {
    let mut race: Vec<(f64, usize)> = weights
        .iter()
        .enumerate()
        .map(|(index, weight)| {
            (-unit(seed, index).ln() / weight, index)
        })
        .collect();
    race.sort_by(|a, b| a.0.total_cmp(&b.0));
    race.into_iter().map(|(_, index)| index).collect()
}

/// 第 `index` 首在这次洗牌里的随机数:种子与下标的散列,取高 53 位落在 `(0, 1]` ——
/// 取不到 0,`ln` 因此有限。同一个种子总给同一份。
fn unit(seed: u64, index: usize) -> f64 {
    let mut hasher = DefaultHasher::new();
    (seed, index).hash(&mut hasher);
    ((hasher.finish() >> 11) + 1) as f64
        / (1u64 << 53) as f64
}

#[cfg(test)]
mod tests;
