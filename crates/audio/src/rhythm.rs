//! 一首歌的节奏:小节从哪开始、各有几拍、多响。只说事实,不管怎么画。
//!
//! 拍点与小节首拍由模型听出来([`model`]),听漏听乱的地方按整首歌的步子修([`grid`])。

use std::num::{NonZero, NonZeroU8};
use std::time::Duration;

use crate::survey::BLOCK_FRAMES;

mod grid;
mod mel;
mod model;
mod peaks;
mod resampler;

/// 比这长的不听:多半是合集或有声书,而内存与耗时都随长度涨。
const LONGEST: Duration = Duration::from_mins(15);

/// 静音记成多少分贝,也是 [`Passage::level`] 的下限。
pub const SILENCE_DB: f32 = -90.0;

/// 歌里的一段:有稳定拍子的一个小节,或没有拍子的一段(自由速度、间歇、开头与收尾,可以任意长)。
/// 一首歌的各段首尾相接,从 0 铺到结尾;时刻都是从歌开头算起的秒数。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Passage {
    pub start: f64,
    pub end: f64,
    /// 均方根响度,分贝,满幅(采样值 1)是 0,没有归一。
    pub level: f32,
    /// 从 `start` 起均分成几拍,`start` 就是首拍;没有稳定拍子的是 `None`。
    pub beats: Option<NonZeroU8>,
}

/// 解码时跟着听的那一半:只攒频谱与逐块能量,听完再交给模型。
pub(crate) struct Ear {
    weights: &'static [u8],
    rate: f64,
    mel: mel::Mel,
    /// 逐块的平均能量,一块 [`BLOCK_FRAMES`] 帧。
    power: Vec<f32>,
}

impl Ear {
    /// 没编进权重、或已知太长,就是 `None`。
    pub(crate) fn new(
        rate: NonZero<u32>,
        duration: Duration,
    ) -> Option<Self> {
        if duration > LONGEST {
            return None;
        }
        Some(Self {
            weights: model::weights()?,
            rate: f64::from(rate.get()),
            mel: mel::Mel::new(rate, duration),
            power: Vec::new(),
        })
    }

    /// 接着听一块。总长报得不准,听过了头就在这里放弃。
    pub(crate) fn hear(
        mut self,
        power: f64,
        mono: &[f32],
    ) -> Option<Self> {
        self.power.push(power as f32);
        self.mel.push(mono);
        (self.length() <= LONGEST.as_secs_f64())
            .then_some(self)
    }

    fn length(&self) -> f64 {
        (self.power.len() * BLOCK_FRAMES) as f64 / self.rate
    }

    /// 听完了,算出节奏。太短、模型跑不了、或中途不要了,就是 `None`。
    pub(crate) fn finish(
        self,
        wanted: &dyn Fn() -> bool,
    ) -> Option<Vec<Passage>> {
        let end = self.length();
        let mel = self.mel.finish()?;
        let logits =
            model::infer(self.weights, &mel, wanted)?;
        Some(passages(&logits, &self.power, end))
    }
}

/// 逐帧的几率修成一段一段,小节各配上响度。`power` 均匀地铺满 `0..end` 秒。
fn passages(
    logits: &[model::Logits],
    power: &[f32],
    end: f64,
) -> Vec<Passage> {
    let per_second = power.len() as f64 / end;
    grid::repair(&peaks::pick(logits), end)
        .into_iter()
        .map(|grid::Span { start, end, beats }| Passage {
            start,
            end,
            level: decibels(
                power,
                start * per_second,
                end * per_second,
            ),
            beats,
        })
        .collect()
}

/// 从第 `from` 块到第 `to` 块(都可以不是整数)的平均能量,换成分贝。
fn decibels(power: &[f32], from: f64, to: f64) -> f32 {
    let (from, to) = (from as usize, to.ceil() as usize);
    let to = to.min(power.len());
    let blocks = &power[from.min(to)..to];
    let mean = blocks.iter().sum::<f32>()
        / blocks.len().max(1) as f32;
    (10.0 * mean.log10()).max(SILENCE_DB)
}

#[cfg(test)]
mod tests;
