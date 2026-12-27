//! 本机单调时钟的原始读数。
//!
//! 同步播放里所有「某一刻」都用它:输出后端报的呈现时刻、时间线的锚点、校时换算出来的本机时刻。
//! 不用 `std::time::Instant`:它不给出纪元,而安卓 AAudio 的时间戳是 `CLOCK_MONOTONIC`
//! 的绝对读数,得在同一个钟上比。

/// `CLOCK_MONOTONIC`,纳秒。
pub fn monotonic_ns() -> i64 {
    read(libc::CLOCK_MONOTONIC)
}

/// 本线程到此刻用掉的 CPU 时间,纳秒。读不出来给 0。
pub(crate) fn thread_cpu_ns() -> u64 {
    read(libc::CLOCK_THREAD_CPUTIME_ID).max(0) as u64
}

// 64 位目标上 `time_t` 就是 i64,32 位(armv7)上是 i32:转换得留着。
#[allow(clippy::useless_conversion)]
fn read(clock: libc::clockid_t) -> i64 {
    let mut ts = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: 传入的是栈上一个有效的 timespec,clock_gettime 只往里写。
    unsafe { libc::clock_gettime(clock, &mut ts) };
    i64::from(ts.tv_sec) * 1_000_000_000
        + i64::from(ts.tv_nsec)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 单调:后读的不小于先读的,而且真的在走。
    #[test]
    fn it_moves_forward() {
        let first = monotonic_ns();
        std::thread::sleep(
            std::time::Duration::from_millis(2),
        );
        let second = monotonic_ns();
        assert!(
            second - first >= 1_000_000,
            "{first} → {second}"
        );
    }
}
