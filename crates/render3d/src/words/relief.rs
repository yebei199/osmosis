//! 化字封面的远近:手上是哪张封面的立体、立起来几成。不碰 GPU,`T` 是传上显卡的那一份。
//!
//! 换封面时旧图先收平;新图到了、且已经收平,才换上并升起来。没图时是平的。

use crate::curve::smoothstep;

/// 收平、升起各要多久,秒。
const FALL_SECS: f32 = 0.3;
const RISE_SECS: f32 = 1.6;

pub(crate) struct Relief<T> {
    /// 正在用的那张。
    map: Option<T>,
    /// 到了、等着收平之后换上的。
    next: Option<T>,
    /// 正在用的那张已经作废,要收平。
    stale: bool,
    /// 升到几成,匀速走;显出来几成见 [`Self::risen`]。
    raised: f32,
}

impl<T> Default for Relief<T> {
    fn default() -> Self {
        Self {
            map: None,
            next: None,
            stale: false,
            raised: 0.0,
        }
    }
}

impl<T> Relief<T> {
    /// 换了封面:手上与路上的图都作废。
    pub(crate) fn clear(&mut self) {
        self.next = None;
        self.stale = self.map.is_some();
    }

    /// 眼下这张封面的立体算好了。
    pub(crate) fn arrive(&mut self, map: T) {
        self.next = Some(map);
        self.stale = self.map.is_some();
    }

    /// 推进 `delta` 秒。坏的当作没走。
    pub(crate) fn step(&mut self, delta: f32) {
        let delta = if delta.is_finite() {
            delta.max(0.0)
        } else {
            0.0
        };
        if self.stale {
            self.raised -= delta / FALL_SECS;
            if self.raised > 0.0 {
                return;
            }
            self.raised = 0.0;
            self.map = None;
            self.stale = false;
        } else if self.map.is_some() {
            self.raised =
                (self.raised + delta / RISE_SECS).min(1.0);
        }
        if self.map.is_none() {
            self.map = self.next.take();
        }
    }

    /// 直接落到终态,不补放中间。
    pub(crate) fn settle(&mut self) {
        if std::mem::take(&mut self.stale) {
            self.map = None;
        }
        if let Some(next) = self.next.take() {
            self.map = Some(next);
        }
        self.raised =
            if self.map.is_some() { 1.0 } else { 0.0 };
    }

    pub(crate) fn map(&self) -> Option<&T> {
        self.map.as_ref()
    }

    /// 远近显出来几成,两头缓。
    pub(crate) fn risen(&self) -> f32 {
        smoothstep(0.0, 1.0, self.raised)
    }

    /// 还在动。
    pub(crate) fn moving(&self) -> bool {
        self.stale
            || self.next.is_some()
            || (self.map.is_some() && self.raised < 1.0)
    }
}

#[cfg(test)]
mod tests;
