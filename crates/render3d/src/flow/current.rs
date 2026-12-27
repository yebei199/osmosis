//! 流动背景走到哪了:相位、低频涌起、换封面的渐变。
//! 不碰 GPU,时间只由 `delta` 推进。
//!
//! 移植自 Twilight Echo 的 `fluid_backdrop.rs`
//! (Apache-2.0,见 NOTICE)。原版暂停后还慢慢呼吸;
//! 这里停就是真停,手机不为一张静图发热。

use std::f32::consts::PI;

/// 放歌时相位每秒走多少。
const SPEED: f32 = 0.36;
/// 涌起给速度的加成。
const SWELL_PUSH: f32 = 1.18;
/// 起步与停下的时间常数,秒。
const PACE_TAU: f32 = 0.62;
/// 低频底噪的跟踪:跌得快、涨得慢,鼓点才冒得出来。
const FLOOR_FALL_TAU: f32 = 0.28;
const FLOOR_RISE_TAU: f32 = 1.85;
/// 涌起:起得急、落得缓。
const SWELL_RISE_TAU: f32 = 0.048;
const SWELL_FALL_TAU: f32 = 0.34;
/// 暂停中低于它的量归零,指数衰减自己到不了零。
const REST: f32 = 0.005;
/// 换封面渐变多长,秒。
const TURN_SECONDS: f32 = 1.1;
/// 单步至多走多少秒。
const MAX_DELTA: f32 = 0.1;
/// `flow.wgsl` 里相位的系数都是 0.01 的整数倍,
/// 走满它画面原样重复;绕回去,`f32` 不随时长丢精度。
const PERIOD: f32 = 200.0 * PI;

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Current {
    phase: f32,
    /// 速度的份额:0 停,1 全速。
    pace: f32,
    floor: f32,
    swell: f32,
    /// 渐变走过的时间份额,缓动之前。
    turned: f32,
    playing: bool,
}

impl Default for Current {
    fn default() -> Self {
        Self {
            phase: 0.0,
            pace: 0.0,
            floor: 0.0,
            swell: 0.0,
            turned: 1.0,
            playing: false,
        }
    }
}

impl Current {
    /// 走一步。`bass` 是低频电平 0..=1。
    pub(crate) fn step(
        &mut self,
        delta: f32,
        playing: bool,
        bass: f32,
    ) {
        self.playing = playing;
        if delta.is_nan() || delta <= 0.0 {
            return;
        }
        let delta = delta.min(MAX_DELTA);

        let target = if playing { 1.0 } else { 0.0 };
        approach(&mut self.pace, target, delta, PACE_TAU);

        let bass = if playing {
            bass.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let tau = if bass < self.floor {
            FLOOR_FALL_TAU
        } else {
            FLOOR_RISE_TAU
        };
        approach(&mut self.floor, bass, delta, tau);
        let hit = ((bass - self.floor * 0.72) * 1.65)
            .clamp(0.0, 1.0);
        let tau = if hit > self.swell {
            SWELL_RISE_TAU
        } else {
            SWELL_FALL_TAU
        };
        approach(&mut self.swell, hit, delta, tau);

        if !playing {
            for value in [
                &mut self.pace,
                &mut self.floor,
                &mut self.swell,
            ] {
                if *value < REST {
                    *value = 0.0;
                }
            }
        }

        let velocity =
            SPEED * (self.pace + SWELL_PUSH * self.swell);
        self.phase =
            (self.phase + velocity * delta) % PERIOD;
        self.turned =
            (self.turned + delta / TURN_SECONDS).min(1.0);
    }

    /// 封面换了,渐变从头走。
    pub(crate) fn turn_over(&mut self) {
        self.turned = 0.0;
    }

    /// 渐变直接走到头。
    pub(crate) fn settle(&mut self) {
        self.turned = 1.0;
    }

    pub(crate) fn phase(&self) -> f32 {
        self.phase
    }

    pub(crate) fn swell(&self) -> f32 {
        self.swell
    }

    /// 渐变走到哪了,0..=1,正弦缓动。
    pub(crate) fn turn(&self) -> f32 {
        0.5 - 0.5 * (PI * self.turned).cos()
    }

    /// 没放歌,画面也还没停稳。
    pub(crate) fn settling(&self) -> bool {
        !self.playing
            && (self.pace > 0.0
                || self.swell > 0.0
                || self.turned < 1.0)
    }
}

/// 指数逼近,与帧率无关。
fn approach(
    value: &mut f32,
    target: f32,
    delta: f32,
    tau: f32,
) {
    *value +=
        (target - *value) * (1.0 - (-delta / tau).exp());
}

#[cfg(test)]
mod tests;
