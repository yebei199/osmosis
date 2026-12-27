//! 把一首歌的节奏排成画面的动作:每一拍鼓多高、放下多少沙、镜头什么时候切近。纯计算,
//! 只看歌放到哪,跳到哪都接得上。依据见 docs/adr/0047 的「跟着拍子动」。

use crate::curve::smoothstep;
use crate::seam::Stretch;

/// 空中最多同时有几批沙。与 `words.wgsl` 的 `POURS` 一致。
pub(crate) const POURS: usize = 8;

/// 四拍子里各拍的轻重,一小节八拍的当两轮四拍;别的拍号首拍为重,其余一样轻。
const FOUR: [f32; 4] = [1.0, 0.48, 0.74, 0.45];
const OFFBEAT: f32 = 0.5;
/// 鼓起来要走几分之一拍才到顶,提前这么多拍出发,最快的那一下正好踩在拍上。
const LEAD: f64 = 0.055;
/// 几拍落完。段落进入的那一下更重,落得也慢。
const FALL: f32 = 0.5;
const ARRIVING_FALL: f32 = 0.65;
const ARRIVING: f32 = 1.5;
/// 响的段落里每两小节的头一拍再重一点。
const PAIRED: f32 = 1.15;

/// 比最响的那些小节低这么多分贝,就算最轻。
const RANGE_DB: f32 = 12.0;
/// 最轻的小节里拍子还剩几成力。
const SOFTEST: f32 = 0.25;
/// 比前两小节响这么多分贝、自己也够响、离上次够远,才算进了新段落。
const ARRIVAL_DB: f32 = 3.0;
const LOUD: f32 = 0.6;
const APART: usize = 3;
/// 镜头切近之后停几秒开始退,第几秒退完。
const HOLD_CLOSE: f32 = 2.0;
const BACK_BY: f32 = 15.0;

/// 没有拍子的地方隔多久、放多少沙。
const TRICKLE_SECS: f64 = 0.6;
const TRICKLE: f32 = 0.16;
/// 一批沙最多飘多久,秒。
const AIRBORNE_SECS: f64 = 4.0;

/// 一拍。
#[derive(Clone, Copy, Debug, PartialEq)]
struct Beat {
    /// 从歌的第几秒开始鼓。
    at: f64,
    secs: f64,
    power: f32,
    fall: f32,
}

/// 一批沙从第几秒放下来,放多少(`0..=1`)。
#[derive(Clone, Copy, Debug, PartialEq)]
struct Pour {
    at: f64,
    much: f32,
}

/// 此刻这一拍走到哪了。
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Pulse {
    /// 开始鼓之后过了几拍。
    pub beats: f32,
    pub power: f32,
    /// 几拍落完。
    pub fall: f32,
}

impl Default for Pulse {
    /// 静着。
    fn default() -> Self {
        Self {
            beats: 0.0,
            power: 0.0,
            fall: FALL,
        }
    }
}

/// 空中的一批沙。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Sand {
    /// 放下来几秒了。
    pub age: f32,
    /// 多少;0 是没有这一批。
    pub much: f32,
    /// 全曲第几批。
    pub nth: usize,
}

/// 整首歌排好的动作,各自按时刻排好。没有节奏时三样都是空的。
#[derive(Default)]
pub(crate) struct Score {
    beats: Vec<Beat>,
    pours: Vec<Pour>,
    arrivals: Vec<f64>,
}

impl Score {
    pub(crate) fn arrange(stretches: &[Stretch]) -> Self {
        let mut score = Self::default();
        let peak = peak_db(stretches);
        let mut last: Option<usize> = None;
        for (i, stretch) in stretches.iter().enumerate() {
            if stretch.beats == 0 {
                score.trickle(stretch);
                continue;
            }
            let loud = (1.0
                - (peak - stretch.loudness) / RANGE_DB)
                .clamp(0.0, 1.0);
            let since = i - last.unwrap_or_default().min(i);
            let arrives = loud > LOUD
                && last.is_none_or(|_| since > APART)
                && step_up(stretches, i) > ARRIVAL_DB;
            if arrives {
                last = Some(i);
                score.arrivals.push(stretch.start);
            }
            let opening = if arrives {
                ARRIVING
            } else if loud > LOUD && since % 2 == 0 {
                PAIRED
            } else {
                1.0
            };
            score.bar(
                stretch,
                SOFTEST + (1.0 - SOFTEST) * loud,
                opening,
            );
        }
        score
    }

    /// 一个小节:`strength` 是整小节的力道,`opening` 是首拍另加的倍数。
    fn bar(
        &mut self,
        bar: &Stretch,
        strength: f32,
        opening: f32,
    ) {
        let count = usize::from(bar.beats);
        let secs = (bar.end - bar.start) / count as f64;
        for i in 0..count {
            let first = i == 0;
            let weight = match (count, first) {
                (_, _) if count % 4 == 0 => FOUR[i % 4],
                (_, true) => 1.0,
                (_, false) => OFFBEAT,
            };
            let power = weight
                * strength
                * if first { opening } else { 1.0 };
            let at = bar.start + secs * i as f64;
            self.beats.push(Beat {
                at: at - LEAD * secs,
                secs,
                power,
                fall: if first && opening >= ARRIVING {
                    ARRIVING_FALL
                } else {
                    FALL
                },
            });
            self.pours.push(Pour {
                at,
                much: (0.12 + 0.62 * power).min(1.0),
            });
        }
    }

    /// 没有稳定拍子的一段:细细地一直漏。
    fn trickle(&mut self, free: &Stretch) {
        let count = ((free.end - free.start) / TRICKLE_SECS)
            .ceil() as usize;
        self.pours.extend((0..count).map(|i| Pour {
            at: free.start + i as f64 * TRICKLE_SECS,
            much: TRICKLE,
        }));
    }

    /// 歌放到第 `now` 秒时的这一拍。
    pub(crate) fn pulse(&self, now: f64) -> Pulse {
        let begun =
            self.beats.partition_point(|b| b.at <= now);
        let Some(beat) = begun
            .checked_sub(1)
            .and_then(|i| self.beats.get(i))
        else {
            return Pulse::default();
        };
        Pulse {
            beats: ((now - beat.at) / beat.secs) as f32,
            power: beat.power,
            fall: beat.fall,
        }
    }

    /// 此刻空中的沙。同一批始终在同一个位置上。
    pub(crate) fn sands(&self, now: f64) -> [Sand; POURS] {
        let begun = if self.pours.is_empty() {
            (now.max(0.0) / TRICKLE_SECS) as usize + 1
        } else {
            self.pours.partition_point(|p| p.at <= now)
        };
        let mut sands = [Sand::default(); POURS];
        for nth in begun.saturating_sub(POURS)..begun {
            let pour = self.pour(nth);
            let age = now - pour.at;
            if (0.0..AIRBORNE_SECS).contains(&age) {
                sands[nth % POURS] = Sand {
                    age: age as f32,
                    much: pour.much,
                    nth,
                };
            }
        }
        sands
    }

    /// 全曲第 `nth` 批。没有节奏的歌从头到尾细细地漏。
    fn pour(&self, nth: usize) -> Pour {
        self.pours.get(nth).copied().unwrap_or(Pour {
            at: nth as f64 * TRICKLE_SECS,
            much: TRICKLE,
        })
    }

    /// 镜头切近了几成:进新段落的那一下切到最近,停一会儿,再慢慢退回原处。
    pub(crate) fn close(&self, now: f64) -> f32 {
        let begun =
            self.arrivals.partition_point(|at| *at <= now);
        let Some(at) = begun
            .checked_sub(1)
            .and_then(|i| self.arrivals.get(i))
        else {
            return 0.0;
        };
        let since = (now - at) as f32;
        1.0 - smoothstep(HOLD_CLOSE, BACK_BY, since)
    }
}

/// 最响的那些小节有多响:第 90 百分位,一两处爆音不算数。
fn peak_db(stretches: &[Stretch]) -> f32 {
    let mut levels: Vec<f32> = stretches
        .iter()
        .filter(|stretch| stretch.beats > 0)
        .map(|stretch| stretch.loudness)
        .collect();
    levels.sort_by(f32::total_cmp);
    levels
        .get(levels.len() * 9 / 10)
        .copied()
        .unwrap_or_default()
}

/// 从第 `i` 段起的两段比它前面的两段平均响多少分贝。前面不够两段的不算变响;
/// 已经响起来了的也不算:要切就切在变响的那一小节上,不能晚一小节。
fn step_up(stretches: &[Stretch], i: usize) -> f32 {
    let mean = |some: &[Stretch]| {
        some.iter().map(|s| s.loudness).sum::<f32>()
            / some.len() as f32
    };
    let Some(before) = i
        .checked_sub(2)
        .and_then(|from| stretches.get(from..i))
    else {
        return 0.0;
    };
    let jump =
        stretches[i].loudness - stretches[i - 1].loudness;
    if jump < ARRIVAL_DB * 0.5 {
        return 0.0;
    }
    let after = &stretches[i..(i + 2).min(stretches.len())];
    mean(after) - mean(before)
}

#[cfg(test)]
mod tests;
