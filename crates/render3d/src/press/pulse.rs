//! 海报跟着时间走的那些状态:播放时钟、频谱、鼓、指针、重印。
//! 不碰 GPU,时间只由 `delta` 推进。

use crate::cloud::band_levels;
use crate::sleeve::beat::{Onset, OnsetTuning};

use super::PressColors;

/// 单步至多走多久,秒:切后台回来不让动画一步跳完。
const MAX_STEP: f32 = 0.1;
/// `motion` 从 0 升到 1、从 1 降到 0 各要多久,秒。
const START_SECS: f32 = 0.4;
const STOP_SECS: f32 = 0.8;
/// 电平快起慢落的时间常数,秒。
const ATTACK_SECS: f32 = 0.03;
const RELEASE_SECS: f32 = 0.22;
/// 落到这么低就算没有了,指数衰减自己到不了 0。
const SILENT: f32 = 1e-3;
/// 指针进出各要多久,秒。
const HOVER_IN_SECS: f32 = 0.15;
const HOVER_OUT_SECS: f32 = 0.35;
/// 一次重印要多久,秒。
const PRINT_SECS: f32 = 0.9;
/// 一圈波纹活多久,秒:再往后淡得看不见了。
const BEAT_SECS: f32 = 2.5;

/// 海报认鼓比封面实物(`BASS_ONSET`)灵敏:贝斯一直垫着的时候,底鼓只把低频抬高三成,
/// 而那边要四成。波纹推错一圈无妨,漏掉一半的鼓就看不出是跟着音乐的。
const KICK: OnsetTuning = OnsetTuning {
    average_secs: 0.4,
    ratio: 1.15,
    rise: 0.03,
    floor: 0.08,
    refractory: 0.16,
    full_rise: 0.10,
};

const BANDS: usize = 32;
/// 频谱行的长度;分段覆盖第 1 到第 320 个 bin。
const BINS: usize = 512;
const FIRST_BIN: usize = 1;
const END_BIN: usize = 321;
/// 最高一段比最低一段多放大几倍(高频能量天生少)。
const TILT: f32 = 0.8;

/// 一下鼓。`strength` 为 0 是空槽。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Beat {
    pub age: f32,
    pub strength: f32,
}

/// 画面看得到的状态。
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Shown {
    /// 播放时钟,秒。`f64`:放上几天也不丢步。
    pub time: f64,
    pub motion: f32,
    pub bands: [f32; BANDS],
    /// 低、中、高。
    pub levels: [f32; 3],
    pub beats: [Beat; 4],
    pub pointer: [f32; 2],
    pub hover: f32,
    /// 重印走到哪了,`0..=1`。
    pub print: f32,
}

pub(super) struct Pulse {
    shown: Shown,
    edges: [usize; BANDS + 1],
    onset: Onset,
    /// 下一下鼓记进哪个槽。
    slot: usize,
    /// 颜色从哪混到哪;还没给过是 `None`。
    colors: Option<(PressColors, PressColors)>,
    mix: f32,
    playing: bool,
    hovering: bool,
}

impl Pulse {
    pub(super) fn new() -> Self {
        Self {
            shown: Shown {
                time: 0.0,
                motion: 0.0,
                bands: [0.0; BANDS],
                levels: [0.0; 3],
                beats: [Beat::default(); 4],
                pointer: [0.0; 2],
                hover: 0.0,
                print: 1.0,
            },
            edges: band_edges(),
            onset: Onset::new(KICK),
            slot: 0,
            colors: None,
            mix: 1.0,
            playing: false,
            hovering: false,
        }
    }

    pub(super) fn shown(&self) -> &Shown {
        &self.shown
    }

    /// 此刻该用的颜色。
    pub(super) fn colors(&self) -> PressColors {
        self.colors.map_or_else(
            PressColors::default,
            |(from, to)| blend(from, to, self.mix),
        )
    }

    /// 报告这一帧的颜色、封面换没换。返回是否从头重印:
    /// 为真而封面没换时,重印前后该是同一份浓度。
    pub(super) fn reprint(
        &mut self,
        colors: PressColors,
        new_ink: bool,
    ) -> bool {
        let mut recolored = false;
        match self.colors {
            None => self.colors = Some((colors, colors)),
            Some((_, to)) if to != colors => {
                self.colors = Some((self.colors(), colors));
                self.mix = 0.0;
                recolored = true;
            }
            Some(_) => {}
        }
        // 重印到一半只换色时不倒带,否则点会跳回旧封面。
        let restart = new_ink
            || (recolored && self.shown.print >= 1.0);
        if restart {
            self.shown.print = 0.0;
        }
        restart
    }

    pub(super) fn step(
        &mut self,
        delta: f32,
        playing: bool,
        audio: &[u8],
        pointer: Option<[f32; 2]>,
    ) {
        let pointer = pointer
            .filter(|at| at.iter().all(|v| v.is_finite()));
        // 这几样是现状不是时间,坏 `delta` 那一帧也要记。
        self.playing = playing;
        self.hovering = pointer.is_some();
        if let Some(at) = pointer {
            self.shown.pointer = at;
        }
        if !delta.is_finite() || delta <= 0.0 {
            return;
        }
        let delta = delta.min(MAX_STEP);
        self.clock(delta);
        let audio = if playing { audio } else { &[] };
        self.listen(delta, audio);
        self.drum(delta, audio);
        let shown = &mut self.shown;
        shown.hover = if self.hovering {
            (shown.hover + delta / HOVER_IN_SECS).min(1.0)
        } else {
            (shown.hover - delta / HOVER_OUT_SECS).max(0.0)
        };
        shown.print =
            (shown.print + delta / PRINT_SECS).min(1.0);
        self.mix = (self.mix + delta / PRINT_SECS).min(1.0);
    }

    /// 没放歌也还没停稳,要接着画。
    pub(super) fn settling(&self) -> bool {
        let shown = &self.shown;
        let hover = if self.hovering { 1.0 } else { 0.0 };
        !self.playing
            && (shown.motion > 0.0
                || shown.bands.iter().any(|v| *v > 0.0)
                || shown.levels.iter().any(|v| *v > 0.0)
                || shown
                    .beats
                    .iter()
                    .any(|beat| beat.strength > 0.0)
                || shown.hover != hover
                || shown.print < 1.0
                || self.mix < 1.0)
    }

    fn clock(&mut self, delta: f32) {
        let shown = &mut self.shown;
        shown.motion = if self.playing {
            (shown.motion + delta / START_SECS).min(1.0)
        } else {
            (shown.motion - delta / STOP_SECS).max(0.0)
        };
        shown.time += f64::from(delta * shown.motion);
    }

    fn listen(&mut self, delta: f32, audio: &[u8]) {
        let targets = spectrum(&self.edges, audio);
        for (band, target) in
            self.shown.bands.iter_mut().zip(targets)
        {
            follow(band, target, delta);
        }
        let heard = band_levels(audio);
        let targets = [heard.bass, heard.mid, heard.treble];
        for (level, target) in
            self.shown.levels.iter_mut().zip(targets)
        {
            follow(level, target, delta);
        }
    }

    fn drum(&mut self, delta: f32, audio: &[u8]) {
        for beat in &mut self.shown.beats {
            if beat.strength > 0.0 {
                beat.age += delta;
                if beat.age >= BEAT_SECS {
                    *beat = Beat::default();
                }
            }
        }
        // 停着时清掉平均:拿过期的平均比,续播第一帧是假鼓。
        if !self.playing {
            self.onset.reset();
            return;
        }
        let bass = band_levels(audio).bass;
        let strength = self.onset.detect(bass, delta);
        if strength > 0.0 {
            self.shown.beats[self.slot] =
                Beat { age: 0.0, strength };
            self.slot =
                (self.slot + 1) % self.shown.beats.len();
        }
    }
}

/// 各段的起止 bin:按对数分,每段至少一个。
fn band_edges() -> [usize; BANDS + 1] {
    let mut edges = [FIRST_BIN; BANDS + 1];
    for i in 1..=BANDS {
        let last = edges[i - 1] as f32;
        // 每步按剩下的段数重新求公比,尾端正好落在终点。
        let left = (BANDS + 1 - i) as f32;
        let ratio =
            (END_BIN as f32 / last).powf(left.recip());
        edges[i] = ((last * ratio).round() as usize)
            .max(edges[i - 1] + 1);
    }
    edges
}

/// 一帧载荷各段的响度,`0..=1`。长度不足当静音。
fn spectrum(
    edges: &[usize; BANDS + 1],
    audio: &[u8],
) -> [f32; BANDS] {
    if audio.len() < BINS {
        return [0.0; BANDS];
    }
    std::array::from_fn(|i| {
        let bins = &audio[edges[i]..edges[i + 1]];
        let sum: f32 =
            bins.iter().map(|v| f32::from(*v)).sum();
        let mean = sum / (bins.len() as f32 * 255.0);
        let gain =
            1.0 + TILT * i as f32 / (BANDS - 1) as f32;
        (mean * gain).min(1.0)
    })
}

/// 快起慢落地跟向目标。
fn follow(value: &mut f32, target: f32, delta: f32) {
    let secs = if target > *value {
        ATTACK_SECS
    } else {
        RELEASE_SECS
    };
    *value +=
        (target - *value) * (1.0 - (-delta / secs).exp());
    if target == 0.0 && *value < SILENT {
        *value = 0.0;
    }
}

/// 两套颜色之间缓入缓出地混。
fn blend(
    from: PressColors,
    to: PressColors,
    progress: f32,
) -> PressColors {
    let t = progress * progress * (3.0 - 2.0 * progress);
    let mix = |a: [f32; 3], b: [f32; 3]| {
        // 两头乘权重:走完时正好是目标色,没有舍入差。
        std::array::from_fn(|i| a[i] * (1.0 - t) + b[i] * t)
    };
    PressColors {
        field: mix(from.field, to.field),
        deep: mix(from.deep, to.deep),
        glow: mix(from.glow, to.glow),
        print: mix(from.print, to.print),
        bright: mix(from.bright, to.bright),
    }
}

#[cfg(test)]
mod tests;
