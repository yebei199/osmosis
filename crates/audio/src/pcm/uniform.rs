//! [`Uniform`]:把任意来源统一成播放链路的格式。声道在前、采样率在后。

use std::time::Duration;

use rodio::source::SeekError;
use rodio::{ChannelCount, Sample, SampleRate, Source};

use super::resampler::Resampler;
use super::{Frame, OUTPUT_CHANNELS, OUTPUT_SAMPLE_RATE};

/// 48kHz 立体声的一路。由 [`super::normalize`] 建。
///
/// 来源已经是 48kHz 时一帧一帧原样放过,不预读、不改一个比特:声卡回调里那一路
/// (`player/deck.rs`)靠的就是这条。
pub struct Uniform<S> {
    inner: S,
    /// 来源不是 48kHz 时才有。
    resampler: Option<Resampler>,
    /// 变好还没交出去的采样,`at` 之前的已经交了。
    ready: Vec<Sample>,
    at: usize,
    ended: bool,
}

impl<S: Source> Uniform<S> {
    pub(super) fn new(inner: S) -> Self {
        Self {
            inner,
            resampler: None,
            ready: Vec::with_capacity(usize::from(
                OUTPUT_CHANNELS,
            )),
            at: 0,
            ended: false,
        }
    }

    /// 从来源取一帧,折成立体声:单声道两边一样,多出来的声道不要。
    ///
    /// 声道数取到第一个采样之后才问:解码器换到新的一段时,新格式要等那一段解出来才报得出。
    /// 空了再问一次才算完:解码器遇到一个坏包也报 `None`,下一个包可能是好的。
    fn frame(&mut self) -> Option<Frame> {
        let left = self
            .inner
            .next()
            .or_else(|| self.inner.next())?;
        let channels = self.inner.channels().get();
        let right = if channels == 1 {
            left
        } else {
            self.inner.next().unwrap_or(0.0)
        };
        for _ in OUTPUT_CHANNELS..channels {
            self.inner.next();
        }
        Some([left, right])
    }

    /// 再取一帧来变。中途换了采样率,先把旧的那一段放完。
    fn refill(&mut self) {
        let Some(frame) = self.frame() else {
            self.finish();
            self.ended = true;
            return;
        };
        let rate = self.inner.sample_rate();
        let current = self
            .resampler
            .as_ref()
            .map_or(OUTPUT_SAMPLE_RATE, |resampler| {
                resampler.rate().get()
            });
        if rate.get() != current {
            self.finish();
            self.resampler = (rate.get()
                != OUTPUT_SAMPLE_RATE)
                .then(|| Resampler::new(rate));
        }
        match &mut self.resampler {
            Some(resampler) => {
                resampler.push(frame, &mut self.ready);
            }
            None => self.ready.extend_from_slice(&frame),
        }
    }

    /// 手上这一段到头了:推出滤波器里的尾巴。
    fn finish(&mut self) {
        if let Some(resampler) = self.resampler.take() {
            resampler.finish(&mut self.ready);
        }
    }
}

impl<S: Source> Iterator for Uniform<S> {
    type Item = Sample;

    fn next(&mut self) -> Option<Sample> {
        while self.at == self.ready.len() {
            if self.ended {
                return None;
            }
            self.ready.clear();
            self.at = 0;
            self.refill();
        }
        let sample = self.ready[self.at];
        self.at += 1;
        Some(sample)
    }
}

impl<S: Source> Source for Uniform<S> {
    fn current_span_len(&self) -> Option<usize> {
        None
    }

    fn channels(&self) -> ChannelCount {
        super::channels()
    }

    fn sample_rate(&self) -> SampleRate {
        super::sample_rate()
    }

    fn total_duration(&self) -> Option<Duration> {
        self.inner.total_duration()
    }

    /// 跳成了,预读的与滤波器里的旧声音一起作废,下一个采样是新位置的左声道。
    /// 跳不成就什么都不动,接着原来的放。
    fn try_seek(
        &mut self,
        pos: Duration,
    ) -> Result<(), SeekError> {
        self.inner.try_seek(pos)?;
        self.ready.clear();
        self.at = 0;
        self.ended = false;
        if let Some(resampler) = &mut self.resampler {
            resampler.reset();
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
