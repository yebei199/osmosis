//! 整首歌各处有多响:播放条上那排网点波形的数据(docs/adr/0050)。
//!
//! 通读整首歌时([`crate::survey`])逐块累计,不留 PCM。

use crate::survey::BLOCK_FRAMES;

/// 一首歌量成几份。1920 宽的窗口里波形约 1450px,一列 6px,正好一列一份;再细也画不出来。
pub const PARTS: usize = 240;

/// 如今的歌压得响,大半首都在最响处的六成以上,照原样画是平平的一条;拉开了主歌副歌才分得出高低。
const CONTRAST: f64 = 1.5;

/// 手上最多留几块:满了就两两合并,占用与歌长无关。
const MAX_BLOCKS: usize = PARTS * 20;

/// 逐块的平均能量。块数满了就两两合并,所以一块等于几个 [`BLOCK_FRAMES`] 会翻倍。
pub(crate) struct Energy {
    blocks: Vec<f64>,
    /// 一块由几次 `push` 合成,与正在攒的这一块攒了几次。
    merged: usize,
    pending: (f64, usize),
}

impl Default for Energy {
    fn default() -> Self {
        Self {
            blocks: Vec::with_capacity(MAX_BLOCKS),
            merged: 1,
            pending: (0.0, 0),
        }
    }
}

impl Energy {
    pub(crate) fn push(&mut self, energy: f64) {
        self.pending.0 += energy;
        self.pending.1 += 1;
        if self.pending.1 < self.merged {
            return;
        }
        self.blocks
            .push(self.pending.0 / self.merged as f64);
        self.pending = (0.0, 0);
        if self.blocks.len() == MAX_BLOCKS {
            self.blocks = self
                .blocks
                .chunks(2)
                .map(|pair| pair.iter().sum::<f64>() / 2.0)
                .collect();
            self.merged *= 2;
        }
    }

    /// 收成 [`PARTS`] 份:均方根,按最响的那份归一,再取 [`CONTRAST`] 次方。`frames` 是整首该有多少帧。
    pub(crate) fn levels(
        mut self,
        frames: f64,
    ) -> Option<Vec<f32>> {
        if self.pending.1 > 0 {
            self.blocks
                .push(self.pending.0 / self.merged as f64);
        }
        if self.blocks.is_empty() {
            return None;
        }
        let length = if frames > 0.0 {
            frames / (self.merged * BLOCK_FRAMES) as f64
        } else {
            self.blocks.len() as f64
        };
        let loud: Vec<f64> =
            averaged(&self.blocks, length, PARTS)
                .into_iter()
                .map(f64::sqrt)
                .collect();
        let top = loud.iter().copied().fold(0.0, f64::max);
        Some(
            loud.iter()
                .map(|loud| {
                    (loud / top.max(f64::MIN_POSITIVE))
                        .powf(CONTRAST)
                        as f32
                })
                .collect(),
        )
    }
}

/// 把一排数匀成 `count` 份:每份是它盖住的那一段的平均,跨在边上的按盖住几成算。
/// 份数比原来多也成立,那时相邻几份取自同一个数。
pub fn resample(levels: &[f32], count: usize) -> Vec<f32> {
    let wide: Vec<f64> =
        levels.iter().copied().map(f64::from).collect();
    averaged(&wide, wide.len() as f64, count)
        .into_iter()
        .map(|level| level as f32)
        .collect()
}

/// [`resample`] 的本体。`length` 是这一排该有多长,比手上的长,缺的那截按 0 算。
fn averaged(
    values: &[f64],
    length: f64,
    count: usize,
) -> Vec<f64> {
    let share = length / count as f64;
    (0..count)
        .map(|part| {
            let from = part as f64 * share;
            let to = from + share;
            let last =
                (to.ceil() as usize).clamp(0, values.len());
            let first = (from as usize).min(last);
            let sum: f64 = values[first..last]
                .iter()
                .enumerate()
                .map(|(offset, value)| {
                    let at = (first + offset) as f64;
                    let covered =
                        to.min(at + 1.0) - from.max(at);
                    value * covered.max(0.0)
                })
                .sum();
            sum / share
        })
        .collect()
}

#[cfg(test)]
mod tests;
