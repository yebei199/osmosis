//! 把任意采样率的单声道变成 [`RATE`]。逐块过 FFT:低通与变率在频域里一次做完。

use std::num::NonZero;
use std::sync::Arc;

use rustfft::num_complex::Complex;
use rustfft::{Fft, FftPlanner};

/// 模型训练时用的采样率。
pub(super) const RATE: u32 = 22_050;

/// 一块至少几个输入采样。低通的冲激响应也不超过一块。
const LEAST_BLOCK: usize = 2048;

/// 通带到奈奎斯特频率的几成为止,与训练时用的重采样器同一档;过渡带就是剩下那一截。
const PASSBAND: f64 = 0.913;
/// 阻带衰减,分贝。
const REJECTION: f64 = 100.0;

pub(super) struct Resampler {
    forward: Arc<dyn Fft<f32>>,
    inverse: Arc<dyn Fft<f32>>,
    /// 低通的频谱,只留输出用得上的那些频点。
    lowpass: Vec<Complex<f32>>,
    input: Vec<f32>,
    spectrum: Vec<Complex<f32>>,
    narrow: Vec<Complex<f32>>,
    /// 上一块拖出来的尾巴,要加到下一块开头。
    tail: Vec<f32>,
    /// 开头还有几个输出是滤波器的延迟,要丢掉。
    late: usize,
    /// 收到与该交出的采样数。
    taken: u64,
    given: u64,
    rate: u32,
}

impl Resampler {
    pub(super) fn new(rate: NonZero<u32>) -> Self {
        let rate = rate.get();
        let common = gcd(rate, RATE);
        let (from, to) = (
            (rate / common) as usize,
            (RATE / common) as usize,
        );
        // 延迟是半块,块长取偶数倍才两边都是整数个采样
        let times =
            LEAST_BLOCK.div_ceil(from).next_multiple_of(2);
        let (input, output) = (from * times, to * times);
        let mut planner = FftPlanner::new();
        let forward = planner.plan_fft_forward(2 * input);
        let mut lowpass = impulse(input, f64::from(rate));
        forward.process(&mut lowpass);
        lowpass.truncate(input.min(output));
        Self {
            forward,
            inverse: planner.plan_fft_inverse(2 * output),
            lowpass,
            input: Vec::with_capacity(input),
            spectrum: vec![Complex::ZERO; 2 * input],
            narrow: vec![Complex::ZERO; 2 * output],
            tail: vec![0.0; output],
            late: output / 2,
            taken: 0,
            given: 0,
            rate,
        }
    }

    /// 收一段,变好的追加到 `out`。
    pub(super) fn push(
        &mut self,
        mut samples: &[f32],
        out: &mut Vec<f32>,
    ) {
        self.taken += samples.len() as u64;
        while !samples.is_empty() {
            let room =
                self.input.capacity() - self.input.len();
            let (now, rest) =
                samples.split_at(room.min(samples.len()));
            self.input.extend_from_slice(now);
            samples = rest;
            if self.input.len() == self.block() {
                self.turn(out);
            }
        }
    }

    /// 没有了:把滤波器里剩下的推出来,补足到与输入一样长。
    pub(super) fn finish(mut self, out: &mut Vec<f32>) {
        let due = (self.taken * u64::from(RATE))
            .div_ceil(u64::from(self.rate));
        while self.given < due {
            self.input.resize(self.block(), 0.0);
            self.turn(out);
        }
        out.truncate(
            out.len() - (self.given - due) as usize,
        );
    }

    fn block(&self) -> usize {
        self.spectrum.len() / 2
    }

    /// 变一整块:重叠相加。
    fn turn(&mut self, out: &mut Vec<f32>) {
        self.spectrum.fill(Complex::ZERO);
        for (slot, sample) in
            self.spectrum.iter_mut().zip(&self.input)
        {
            slot.re = *sample;
        }
        self.input.clear();
        self.forward.process(&mut self.spectrum);
        self.narrow.fill(Complex::ZERO);
        let size = self.narrow.len();
        for (bin, gain) in self.lowpass.iter().enumerate() {
            let value = self.spectrum[bin] * gain;
            self.narrow[bin] = value;
            // 输出是实数,负频率是正频率的共轭
            if bin > 0 {
                self.narrow[size - bin] = value.conj();
            }
        }
        self.inverse.process(&mut self.narrow);
        let (now, next) = self.narrow.split_at(size / 2);
        let before = out.len();
        out.extend(
            now.iter()
                .zip(&self.tail)
                .map(|(sample, tail)| sample.re + tail)
                .skip(self.late),
        );
        self.late = 0;
        self.given += (out.len() - before) as u64;
        for (tail, sample) in self.tail.iter_mut().zip(next)
        {
            *tail = sample.re;
        }
    }
}

/// 低通的冲激响应,正中在第 `block / 2` 个采样上,后一半补零。
fn impulse(block: usize, rate: f64) -> Vec<Complex<f32>> {
    let nyquist = f64::from(RATE).min(rate) / 2.0;
    let transition = (1.0 - PASSBAND) * nyquist / rate;
    let cutoff =
        f64::midpoint(PASSBAND, 1.0) * nyquist / rate;
    // Kaiser 窗的两条经验公式
    let reach = ((REJECTION - 7.95)
        / (2.285 * std::f64::consts::TAU * transition)
        / 2.0)
        .min(block as f64 / 2.0);
    let beta = 0.1102 * (REJECTION - 8.7);
    let mut out = vec![Complex::ZERO; 2 * block];
    for (index, slot) in
        out.iter_mut().take(block).enumerate()
    {
        let at = index as f64 - block as f64 / 2.0;
        let edge = at / reach;
        if edge.abs() < 1.0 {
            let window =
                bessel(beta * (1.0 - edge * edge).sqrt())
                    / bessel(beta);
            let value =
                2.0 * cutoff * sinc(2.0 * cutoff * at);
            // 变换往返会放大「输入那一侧的点数」倍,在这里一并除掉
            slot.re = (value * window / (2 * block) as f64)
                as f32;
        }
    }
    out
}

fn sinc(x: f64) -> f64 {
    let x = x * std::f64::consts::PI;
    if x == 0.0 { 1.0 } else { x.sin() / x }
}

/// 第一类零阶修正贝塞尔函数。
fn bessel(x: f64) -> f64 {
    let mut term = 1.0;
    let mut sum = 1.0;
    let mut k = 1.0;
    while term > sum * 1e-12 {
        term *= (x / (2.0 * k)).powi(2);
        sum += term;
        k += 1.0;
    }
    sum
}

fn gcd(a: u32, b: u32) -> u32 {
    if b == 0 { a } else { gcd(b, a % b) }
}

#[cfg(test)]
mod tests;
