//! 化字、声音地形与走进封面的换封面:旧的整片打散、退回中性色,悬着等新的;新的到了再拼回去(docs/adr/0047 规则 5)。
//! 不碰 GPU,`T` 是一张封面的贴图。

use std::f32::consts::FRAC_PI_2;

use crate::seam::CoverUpdate;

/// 打散、拼回各要多久,秒。
const HALF_SECS: f32 = 0.95;
/// 散着等封面最多等这么久,秒。还不来就当这首没有封面,拼成中性色的一块。
const PATIENCE: f32 = 4.0;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Phase {
    /// 拼好了,不动。
    Settled,
    /// 正在打散,走到几成。
    Scattering(f32),
    /// 散着,等封面,等了几秒。
    Hanging(f32),
    /// 正在拼回去,走到几成。
    Gathering(f32),
}

/// 颜色从 `was` 换到 `now`。`None` 是没有封面的中性色。
pub(crate) struct Turnover<T> {
    was: Option<T>,
    now: Option<T>,
    /// 还没散开就到了的封面,散开之后再拼它。
    next: Option<T>,
    phase: Phase,
}

impl<T> Default for Turnover<T> {
    fn default() -> Self {
        Self {
            was: None,
            now: None,
            next: None,
            phase: Phase::Settled,
        }
    }
}

impl<T> Turnover<T> {
    /// 照界面的消息换。`make` 把宽高与像素变成贴图;用不了的封面是 `None`,当没来过。
    pub(crate) fn follow(
        &mut self,
        cover: CoverUpdate<'_>,
        make: impl FnOnce((u32, u32), &[u8]) -> Option<T>,
    ) {
        match cover {
            CoverUpdate::Unchanged => {}
            CoverUpdate::Clear => self.clear(),
            CoverUpdate::Show(width, height, rgba) => {
                if let Some(next) =
                    make((width, height), rgba)
                {
                    self.show(next);
                }
            }
        }
    }

    /// 换歌了,封面还没到。本来就没有封面的,没有东西可打散。
    pub(crate) fn clear(&mut self) {
        self.next = None;
        let from = match self.phase {
            Phase::Settled if self.now.is_some() => 0.0,
            // 拼到一半又换:从散着的这个程度接着往外散。
            Phase::Gathering(part) => 1.0 - part,
            _ => return,
        };
        self.was = self.now.take();
        self.phase = Phase::Scattering(from);
    }

    /// 封面到了。第一张直接就位;正挂着一张时先把它打散。
    pub(crate) fn show(&mut self, cover: T) {
        match self.phase {
            Phase::Settled if self.now.is_none() => {
                self.now = Some(cover);
            }
            Phase::Hanging(_) => self.gather(Some(cover)),
            _ => {
                self.clear();
                self.next = Some(cover);
            }
        }
    }

    fn gather(&mut self, cover: Option<T>) {
        self.now = cover;
        self.phase = Phase::Gathering(0.0);
    }

    /// 当作早已打散,把手上这张拼起来;手上没有就悬着等。
    pub(crate) fn regather(&mut self) {
        self.settle();
        self.phase = Phase::Hanging(0.0);
        if self.now.is_some() {
            let now = self.now.take();
            self.gather(now);
        }
    }

    /// 推进 `delta` 秒。坏的当作没走。
    pub(crate) fn step(&mut self, delta: f32) {
        if !delta.is_finite() || delta <= 0.0 {
            return;
        }
        let on = |part: f32| part + delta / HALF_SECS;
        match self.phase {
            Phase::Scattering(part) if on(part) < 1.0 => {
                self.phase = Phase::Scattering(on(part));
            }
            Phase::Scattering(_) => {
                // 旧封面到这儿就看不见了,放掉。
                self.was = None;
                self.phase = Phase::Hanging(0.0);
                if self.next.is_some() {
                    let next = self.next.take();
                    self.gather(next);
                }
            }
            Phase::Hanging(waited)
                if waited + delta < PATIENCE =>
            {
                self.phase = Phase::Hanging(waited + delta);
            }
            Phase::Hanging(_) => self.gather(None),
            Phase::Gathering(part) => {
                self.phase = if on(part) < 1.0 {
                    Phase::Gathering(on(part))
                } else {
                    Phase::Settled
                };
            }
            Phase::Settled => {}
        }
    }

    /// 直接落到终态,不补放中间。
    pub(crate) fn settle(&mut self) {
        if let Some(next) = self.next.take() {
            self.now = Some(next);
        }
        self.was = None;
        self.phase = Phase::Settled;
    }

    /// 颜色从哪张换到哪张。
    pub(crate) fn sides(&self) -> [Option<&T>; 2] {
        [self.was.as_ref(), self.now.as_ref()]
    }

    /// 颜色换到几成。
    pub(crate) fn swap(&self) -> f32 {
        match self.phase {
            Phase::Scattering(part)
            | Phase::Gathering(part) => part,
            Phase::Settled | Phase::Hanging(_) => 1.0,
        }
    }

    /// 打散到什么程度:0 拼好,1 全散开。
    pub(crate) fn scatter(&self) -> f32 {
        match self.phase {
            Phase::Settled => 0.0,
            Phase::Scattering(part) => {
                (part * FRAC_PI_2).sin()
            }
            Phase::Hanging(_) => 1.0,
            Phase::Gathering(part) => {
                (part * FRAC_PI_2).cos()
            }
        }
    }

    /// 旧的正在打散。
    pub(crate) fn leaving(&self) -> bool {
        matches!(self.phase, Phase::Scattering(_))
    }

    /// 还在动。悬着等封面不算:等的时候样子不变,不值得为它一直要帧。
    pub(crate) fn moving(&self) -> bool {
        matches!(
            self.phase,
            Phase::Scattering(_) | Phase::Gathering(_)
        )
    }
}

#[cfg(test)]
mod tests;
