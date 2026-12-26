//! 声音一行行地攒成地面:每隔一小段时间定下一行山,旧的往人这边滚。不碰 GPU。
//!
//! 贴图是个环,新的一行盖掉最老的那行;行与行之间滚了几成由 [`Strata::since`] 给着色器,
//! 画面因此是连着走的。

use super::relief::{self, Bands, COLUMNS, SIDE, TOP};

/// 环里存多少行。
pub(super) const ROWS: usize = 104;
/// 一秒定下几行。
const RATE: f32 = 16.0;
/// 一秒往前飞多远,与由此而来的一行多深。
const SPEED: f32 = 3.0;
pub(super) const STRIDE: f32 = SPEED / RATE;

/// 电平先后过两道同样的平滑,每道的时间常数,秒。只过一道,鼓的迎面是一堵直墙。
const SOFT_SECS: f32 = 0.07;
/// 记着最近最响有多响,忘得这么慢,秒:小声的歌山也立得起来,一首歌里的轻重还在。
const PEAK_SECS: f32 = 12.0;
/// 比这还轻就是真的安静,不再放大。
const QUIET_PEAK: f32 = 0.4;
/// 最响处抬到这儿。
const FULL: f32 = 0.9;

/// 定下来的一行:放进环里第几行,两个字节一个高度,高位在前。
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Layer {
    pub row: usize,
    pub bytes: Vec<u8>,
}

pub(super) struct Strata {
    /// 定到第几行了。
    made: usize,
    /// 离上一行又走了几成行。
    since: f32,
    /// 两道平滑各自走到哪。
    soft: [Bands; 2],
    peak: f32,
}

impl Default for Strata {
    /// 开头脚下就有地:整环都是安静的缓坡。
    fn default() -> Self {
        Self {
            made: ROWS - 1,
            since: 0.0,
            soft: [[0.0; SIDE]; 2],
            peak: 0.0,
        }
    }
}

impl Strata {
    /// 开头的整个环,逐行紧排。
    pub(super) fn bed() -> Vec<u8> {
        (0..ROWS)
            .flat_map(|made| packed(&[0.0; SIDE], made))
            .collect()
    }

    /// 走 `delta` 秒,走满一行时交回那一行。坏的 `delta` 当作没走。
    ///
    /// 一帧最多走一行:卡住的那几帧地面滚慢一点,不往前跳,也不一次传好几行。
    pub(super) fn step(
        &mut self,
        audio: &[u8],
        delta: f32,
    ) -> Option<Layer> {
        if !delta.is_finite() || delta <= 0.0 {
            return None;
        }
        let delta = delta.min(1.0 / RATE);
        self.listen(&relief::bands(audio), delta);
        self.since += delta * RATE;
        if self.since < 1.0 {
            return None;
        }
        self.since -= 1.0;
        self.made += 1;
        let gain = FULL / self.peak.max(QUIET_PEAK);
        let bands = self.soft[1].map(|level| level * gain);
        Some(Layer {
            row: self.row(),
            bytes: packed(&bands, self.made),
        })
    }

    fn listen(&mut self, heard: &Bands, delta: f32) {
        let top = heard.iter().copied().fold(0.0, f32::max);
        let kept = self.peak * (-delta / PEAK_SECS).exp();
        self.peak = kept.max(top);
        let part = 1.0 - (-delta / SOFT_SECS).exp();
        let mut target = *heard;
        for soft in &mut self.soft {
            for (level, goal) in soft.iter_mut().zip(target)
            {
                *level += (goal - *level) * part;
            }
            target = *soft;
        }
    }

    /// 没在显示:忘掉刚才听到的,再来时不接着旧的那一下。
    pub(super) fn rest(&mut self) {
        self.soft = [[0.0; SIDE]; 2];
    }

    /// 最新一行在环里的第几行。
    pub(super) fn row(&self) -> usize {
        self.made % ROWS
    }

    pub(super) fn since(&self) -> f32 {
        self.since
    }
}

/// 第 `made` 行的山,一个高度两个字节:八位的一格有一条等高线的四分之一高,近处的线会成锯齿。
fn packed(bands: &Bands, made: usize) -> Vec<u8> {
    let along = made as f32 * STRIDE;
    (0..COLUMNS)
        .flat_map(|column| {
            let height =
                relief::height(bands, column, along);
            let share = height / TOP * f32::from(u16::MAX);
            (share.round() as u16).to_be_bytes()
        })
        .collect()
}

#[cfg(test)]
mod tests;
