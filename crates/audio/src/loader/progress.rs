//! 下载线程估计还需多久才能下载完，声卡只在起播或播空时读取估计值。
//! 正在播放时不因瞬时降速停下，也不让等待下载的时间推进媒体位置。

use std::path::{Path, PathBuf};
use std::sync::atomic::{
    AtomicBool, AtomicU64, Ordering::Relaxed,
};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::task::Waker;
use std::time::Duration;

use stream_download::StreamState;

/// Shared download status for one playback attempt.
#[derive(Clone, Debug, Default)]
pub struct StreamHealth(Arc<Progress>);

#[derive(Debug, Default)]
struct Progress {
    duration_ms: AtomicU64,
    failed: AtomicBool,
    complete: AtomicBool,
    percent: AtomicU64,
    remaining_ms: AtomicU64,
    buffering: AtomicBool,
    file: OnceLock<PathBuf>,
    /// 整首有多少字节。开流时就知道,不必等下完。
    length: OnceLock<u64>,
    /// 等着整首下完的。
    waiting: Mutex<Vec<Waker>>,
}

impl StreamHealth {
    /// Start monitoring a track of the given duration.
    pub fn for_track(duration_ms: i64) -> Self {
        let health = Self::default();
        health
            .0
            .duration_ms
            .store(duration_ms.max(0) as u64, Relaxed);
        health
    }

    pub(crate) fn duration_ms(&self) -> u64 {
        self.0.duration_ms.load(Relaxed)
    }

    /// True after exhausting consecutive reconnect attempts.
    pub fn gave_up(&self) -> bool {
        self.0.failed.load(Relaxed)
    }

    pub(super) fn fail(&self) {
        self.0.failed.store(true, Relaxed);
    }

    /// Percentage of the file received while waiting for more audio.
    pub fn buffering_percent(&self) -> Option<u64> {
        self.0
            .buffering
            .load(Relaxed)
            .then(|| self.0.percent.load(Relaxed))
    }

    pub(crate) fn buffering(&self, waiting: bool) {
        self.0.buffering.store(waiting, Relaxed);
    }

    pub(crate) fn needs_more(
        &self,
        remaining_ms: u64,
    ) -> bool {
        remaining_ms > 0
            && self.0.remaining_ms.load(Relaxed)
                > remaining_ms
    }

    /// 整首都在里面的那个文件。没下完、或中途跳过留下空洞时没有。
    /// 它可能是播放用的临时文件,放完就没了。
    pub fn whole_file(&self) -> Option<&Path> {
        self.0.file.get().map(PathBuf::as_path)
    }

    pub(crate) fn keep_file(&self, path: PathBuf) {
        self.0.file.get_or_init(|| path);
        self.rouse();
    }

    /// 整首下完时叫醒 `waker`;已经下完了就当场叫。没下完就放弃的永远不叫。
    pub(crate) fn wake_when_whole(&self, waker: Waker) {
        self.waiting().push(waker);
        // 先挂上再看:刚好在这中间下完的话,两边至少有一边看得见
        if self.whole_file().is_some() {
            self.rouse();
        }
    }

    fn rouse(&self) {
        let waiting = std::mem::take(&mut *self.waiting());
        for waker in waiting {
            waker.wake();
        }
    }

    fn waiting(
        &self,
    ) -> std::sync::MutexGuard<'_, Vec<Waker>> {
        self.0
            .waiting
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// 流开出来了,整首有 `length` 字节。
    pub(crate) fn opened(&self, length: u64) {
        self.0.length.get_or_init(|| length);
    }

    /// 整首有多少字节。流还没开、或上游没说长度时没有。
    pub(crate) fn length(&self) -> Option<u64> {
        self.0.length.get().copied()
    }

    /// 说的是不是同一路流。
    pub(crate) fn is(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }

    pub(super) fn finished(&self) {
        self.0.remaining_ms.store(0, Relaxed);
    }

    pub(super) fn complete(&self) -> bool {
        self.0.complete.load(Relaxed)
    }
}

/// 每秒更新一次速率。短时提速不立刻放行，持续恢复也不必等整首下完。
#[derive(Default)]
pub(super) struct Throughput {
    at: Duration,
    bytes: u64,
    rate: f64,
}

impl Throughput {
    pub(super) fn observe(
        &mut self,
        health: &StreamHealth,
        state: &StreamState,
        length: Option<u64>,
    ) {
        let Some(total) = length.filter(|&n| n > 0) else {
            return;
        };
        let range = &state.current_chunk;
        // seek 可能从中间续传，文件长度不能证明前面没有空洞。
        if range.start != 0 {
            health.finished();
            *self = Self::default();
            return;
        }
        self.update(
            health,
            range.end,
            total,
            state.elapsed,
        );
    }

    fn update(
        &mut self,
        health: &StreamHealth,
        bytes: u64,
        total: u64,
        elapsed: Duration,
    ) {
        let progress = &health.0;
        progress.percent.store(
            bytes.saturating_mul(100) / total,
            Relaxed,
        );
        if bytes == total {
            progress.complete.store(true, Relaxed);
            health.finished();
            return;
        }
        let interval = elapsed.saturating_sub(self.at);
        if interval >= Duration::from_secs(1) {
            let rate = bytes.saturating_sub(self.bytes)
                as f64
                / interval.as_secs_f64();
            self.rate = if self.rate == 0.0 {
                rate
            } else {
                (self.rate + rate) / 2.0
            };
            self.at = elapsed;
            self.bytes = bytes;
        }
        if self.rate > 0.0 {
            // 只把实测速率的八成算进预算，给变码率和网络抖动留余量。
            let ms = total.saturating_sub(bytes) as f64
                * 1000.0
                / (self.rate * 0.8);
            progress
                .remaining_ms
                .store(ms.ceil() as u64, Relaxed);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Duration, StreamHealth, Throughput};
    use similar_asserts::assert_eq;

    #[test]
    fn slow_link_waits_until_the_rest_can_arrive_in_time() {
        let health = StreamHealth::default();
        let mut link = Throughput::default();
        // 歌长 100 秒，下载要 400 秒。估算会留出 20% 的速率余量。
        for seconds in 1..=400 {
            link.update(
                &health,
                seconds,
                400,
                Duration::from_secs(seconds),
            );
            assert_eq!(
                health.needs_more(100_000),
                seconds < 320
            );
            assert_eq!(
                health.needs_more(50_000),
                seconds < 360
            );
        }
        assert!(health.complete());
    }

    #[test]
    fn recovery_releases_a_wait_without_reaching_eof() {
        let health = StreamHealth::default();
        let mut link = Throughput::default();
        link.update(
            &health,
            1,
            400,
            Duration::from_secs(1),
        );
        assert!(health.needs_more(100_000));
        link.update(
            &health,
            31,
            400,
            Duration::from_secs(2),
        );
        assert!(!health.needs_more(100_000));
        assert!(!health.complete());
    }
}
