//! 对数梅尔谱,模型的输入。每一步都要与训练时一模一样,差一点模型就听岔:
//! 22.05 kHz、1024 点周期 Hann 窗、每 20 毫秒一帧、两端镜像补齐、幅度谱、128 个 Slaney 梅尔频带。

use std::num::NonZero;
use std::sync::Arc;
use std::time::Duration;

use rustfft::num_complex::Complex;
use rustfft::{Fft, FftPlanner};

use super::resampler::{RATE, Resampler};

/// 一帧几个频带。
pub(super) const BANDS: usize = 128;
/// 一秒几帧。
pub(super) const FPS: usize = 50;

const WINDOW: usize = 1024;
const HOP: usize = RATE as usize / FPS;
const LOWEST: f64 = 30.0;
const HIGHEST: f64 = 11_000.0;
/// 取对数之前乘上它。
const GAIN: f32 = 1000.0;

pub(super) type Frame = [f32; BANDS];

pub(super) struct Mel {
    resampler: Resampler,
    framer: Framer,
}

impl Mel {
    pub(super) fn new(
        rate: NonZero<u32>,
        duration: Duration,
    ) -> Self {
        let seconds = duration.as_secs() as usize + 1;
        Self {
            resampler: Resampler::new(rate),
            framer: Framer {
                samples: Vec::new(),
                mirrored: false,
                frames: Vec::with_capacity(seconds * FPS),
                spectrum: Spectrum::new(),
            },
        }
    }

    pub(super) fn push(&mut self, mono: &[f32]) {
        self.resampler.push(mono, &mut self.framer.samples);
        self.framer.advance();
    }

    /// 不到一窗长的歌没有谱,交回 `None`。
    pub(super) fn finish(self) -> Option<Vec<Frame>> {
        let Self {
            resampler,
            mut framer,
        } = self;
        resampler.finish(&mut framer.samples);
        framer.advance();
        framer.mirrored.then(|| framer.finish())
    }
}

/// 把采样切成一窗一窗的,各变成一帧。
struct Framer {
    /// 还没用完的采样,第一个是下一帧的开头。补上开头那半窗之前,它就是歌的开头。
    samples: Vec<f32>,
    mirrored: bool,
    frames: Vec<Frame>,
    spectrum: Spectrum,
}

impl Framer {
    fn advance(&mut self) {
        if !self.mirrored {
            if self.samples.len() < WINDOW {
                return;
            }
            let mut ahead =
                self.samples[1..=WINDOW / 2].to_vec();
            ahead.reverse();
            self.samples.splice(..0, ahead);
            self.mirrored = true;
        }
        let mut start = 0;
        while let Some(window) =
            self.samples.get(start..start + WINDOW)
        {
            self.frames.push(self.spectrum.frame(window));
            start += HOP;
        }
        self.samples.drain(..start);
    }

    /// 结尾同样补上半窗,把最后几帧也变出来。
    fn finish(mut self) -> Vec<Frame> {
        let last = self.samples.len() - 1;
        self.samples
            .extend_from_within(last - WINDOW / 2..last);
        self.samples[last + 1..].reverse();
        self.advance();
        self.frames
    }
}

/// 一窗采样变一帧。
struct Spectrum {
    fft: Arc<dyn Fft<f32>>,
    window: Vec<f32>,
    /// 每个频带从第几个频点起,各乘多少。
    filters: Vec<(usize, Vec<f32>)>,
    buffer: Vec<Complex<f32>>,
}

impl Spectrum {
    fn new() -> Self {
        // 幅度按窗长的平方根归一,并进窗里省一遍乘法
        let scale = (WINDOW as f64).sqrt().recip();
        let window = (0..WINDOW)
            .map(|i| {
                let turn = std::f64::consts::TAU * i as f64
                    / WINDOW as f64;
                (scale * (0.5 - 0.5 * turn.cos())) as f32
            })
            .collect();
        Self {
            fft: FftPlanner::new().plan_fft_forward(WINDOW),
            window,
            filters: filters(),
            buffer: vec![Complex::ZERO; WINDOW],
        }
    }

    fn frame(&mut self, samples: &[f32]) -> Frame {
        for ((slot, sample), gain) in self
            .buffer
            .iter_mut()
            .zip(samples)
            .zip(&self.window)
        {
            *slot = Complex::new(sample * gain, 0.0);
        }
        self.fft.process(&mut self.buffer);
        let mut frame = [0.0; BANDS];
        for (band, (first, gains)) in
            frame.iter_mut().zip(&self.filters)
        {
            let sum: f32 = self.buffer[*first..]
                .iter()
                .zip(gains)
                .map(|(bin, gain)| bin.norm() * gain)
                .sum();
            *band = (GAIN * sum).ln_1p();
        }
        frame
    }
}

/// 三角滤波器组:中心在梅尔刻度上等距,每个从前一个中心升起、到后一个中心落完,峰值是 1。
fn filters() -> Vec<(usize, Vec<f32>)> {
    let (low, high) = (to_mel(LOWEST), to_mel(HIGHEST));
    let corner = |index: usize| {
        to_hertz(
            low + (high - low) * index as f64
                / (BANDS + 1) as f64,
        )
    };
    let bin = f64::from(RATE) / WINDOW as f64;
    (0..BANDS)
        .map(|band| {
            let (left, middle, right) = (
                corner(band),
                corner(band + 1),
                corner(band + 2),
            );
            let first = (left / bin).ceil() as usize;
            let last = (right / bin).floor() as usize;
            let gains = (first..=last)
                .map(|index| {
                    let at = index as f64 * bin;
                    let rise =
                        (at - left) / (middle - left);
                    let fall =
                        (right - at) / (right - middle);
                    rise.min(fall).max(0.0) as f32
                })
                .collect();
            (first, gains)
        })
        .collect()
}

/// Slaney 梅尔刻度:1 kHz 以下是直线,以上是对数。
const LINEAR: f64 = 200.0 / 3.0;
const BEND: f64 = 1000.0;

fn log_step() -> f64 {
    6.4_f64.ln() / 27.0
}

fn to_mel(hertz: f64) -> f64 {
    if hertz < BEND {
        hertz / LINEAR
    } else {
        BEND / LINEAR + (hertz / BEND).ln() / log_step()
    }
}

fn to_hertz(mel: f64) -> f64 {
    let bend = BEND / LINEAR;
    if mel < bend {
        mel * LINEAR
    } else {
        BEND * ((mel - bend) * log_step()).exp()
    }
}

#[cfg(test)]
mod tests;
