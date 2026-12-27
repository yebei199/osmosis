//! 化字、声音地形与走进封面里跟着时间走的那些量:时钟、鼓点、响度、拖动。不碰 GPU。

use crate::drag::Drag;
use crate::levels::{Levels, band_levels};
use crate::seam::{Pointer, WordsFrame};
use crate::sleeve::beat::{Onset, RIPPLE_ONSET};
use crate::sleeve::motion::{Glow, Tilt};

/// 记几下鼓:再早的那圈波已经淡得看不见了。
const KICKS: usize = 3;

/// 镜头自己绕着封面挪的幅度(弧度)与快慢(弧度每秒):左右、前后。很慢:快了就和拍子抢。
const SWAY: [(f32, f32); 2] = [(0.31, 0.12), (0.05, 0.09)];

/// 静音时的响度,与响度满了再加多少。飘散与光晕在静音时也留着一点。
const QUIET: f32 = 0.45;
const LOUD: f32 = 0.55;

/// 一下鼓。`strength` 为 0 是空槽。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Kick {
    pub age: f32,
    pub strength: f32,
}

/// 走一帧要知道的。
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Tick<'a> {
    /// 播放页时钟,秒。
    pub time: f32,
    /// 动效停着。
    pub still: bool,
    pub audio: &'a [u8],
    pub pointer: Pointer,
    /// 窗口的物理像素尺寸。
    pub size: (u32, u32),
}

impl<'a> From<&WordsFrame<'a>> for Tick<'a> {
    fn from(frame: &WordsFrame<'a>) -> Self {
        Self {
            time: frame.time,
            still: frame.still,
            audio: frame.audio,
            pointer: frame.pointer,
            size: (frame.width, frame.height),
        }
    }
}

pub(crate) struct Motion {
    /// 上一帧的播放页时钟。
    last: Option<f32>,
    /// 画面照着走的时钟:动效停着时停在原处。
    clock: f32,
    onset: Onset,
    kicks: [Kick; KICKS],
    loudness: Glow,
    tilt: Tilt,
    drag: Drag,
}

impl Default for Motion {
    fn default() -> Self {
        Self {
            last: None,
            clock: 0.0,
            onset: Onset::new(RIPPLE_ONSET),
            kicks: Default::default(),
            loudness: Glow::default(),
            tilt: Tilt::default(),
            drag: Drag::default(),
        }
    }
}

impl Motion {
    /// 走一帧,交回离上一帧几秒。
    pub(crate) fn step(&mut self, tick: &Tick<'_>) -> f32 {
        let delta = self
            .last
            .replace(tick.time)
            .map_or(0.0, |last| tick.time - last);
        if tick.still {
            self.fall_silent();
        } else {
            self.clock = tick.time;
            self.listen(band_levels(tick.audio), delta);
        }
        match self.drag.pull(&tick.pointer, tick.size) {
            Some((dx, dy)) => self.tilt.drag(dx, dy, delta),
            None => self.tilt.release(),
        }
        self.tilt.step(delta);
        delta
    }

    fn listen(&mut self, levels: Levels, delta: f32) {
        self.loudness.follow(levels.loudness(), delta);
        for kick in &mut self.kicks {
            kick.age += delta.max(0.0);
        }
        let strength =
            self.onset.detect(levels.bass, delta);
        if strength > 0.0 {
            self.kicks.rotate_right(1);
            self.kicks[0] = Kick { age: 0.0, strength };
        }
    }

    /// 不听了:波纹收掉,平均重新立。拿过期的平均比,再听的第一帧是假鼓。
    fn fall_silent(&mut self) {
        self.onset.reset();
        self.kicks = Default::default();
        self.loudness = Glow::default();
    }

    /// 没在显示:下次从那一刻接着走,中间的不补。
    pub(crate) fn rest(&mut self) {
        self.last = None;
        self.tilt = Tilt::default();
        self.drag = Drag::default();
        self.fall_silent();
    }

    pub(crate) fn clock(&self) -> f32 {
        self.clock
    }

    pub(crate) fn kicks(&self) -> [Kick; KICKS] {
        self.kicks
    }

    /// 响度,0..=1。
    pub(crate) fn energy(&self) -> f32 {
        QUIET + LOUD * self.loudness.level()
    }

    /// 封面的朝向 (yaw, pitch),弧度:自己晃的叠上拖出来的。
    pub(crate) fn turn(&self) -> (f32, f32) {
        let [yaw, pitch] = SWAY.map(|(reach, pace)| {
            reach * (self.clock * pace).sin()
        });
        let (drag_yaw, drag_pitch) = self.pulled();
        (yaw + drag_yaw, pitch + drag_pitch)
    }

    /// 拖出来的偏转 (yaw, pitch),弧度,不含自己晃的。
    pub(crate) fn pulled(&self) -> (f32, f32) {
        let (pitch, yaw) = self.tilt.angles();
        (yaw, pitch)
    }

    /// 拖出来的偏转还没弹回去。
    pub(crate) fn swinging(&self) -> bool {
        self.tilt.angles() != (0.0, 0.0)
    }
}

#[cfg(test)]
mod tests;
