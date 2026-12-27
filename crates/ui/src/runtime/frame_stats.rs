//! 一帧耗时的记账,以及可选的 FPS 读数定时器。

use std::time::Duration;

use web_time::Instant;

use crate::Shell;

/// 多久汇总打一行。
const REPORT_EVERY: Duration = Duration::from_secs(60);

/// 超过它算一帧慢帧(60Hz 下丢了至少一拍)。
const SLOW_FRAME: Duration = Duration::from_millis(33);

/// 要了下一帧却隔了这么久才来,是平台停了派发(最小化、切后台),不算一帧。
const PAUSE_GAP: Duration = Duration::from_secs(1);

/// 一帧的三段。空等是整帧减去前两段。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Split {
    /// 整帧:本帧进回调到下一帧进回调。
    period: Duration,
    callback: Duration,
    /// Slint 渲染:回调返回到画完。
    render: Duration,
}

impl Split {
    fn idle(self) -> Duration {
        self.period
            .saturating_sub(self.callback + self.render)
    }
}

/// 还没等到下一帧、整帧时长未知的那一帧。
#[derive(Debug)]
struct Pending {
    start: Instant,
    callback: Duration,
    /// 回调进入到画完;没画完的帧不记。
    drawn: Option<Duration>,
    /// 回调有没有要下一帧:没要的话,到下一帧的间隔是停着,不是掉帧。
    asked_next: bool,
}

/// 一个汇总窗口里的累计。
#[derive(Debug, Default)]
struct Tally {
    /// 窗口里第一帧的起点。
    since: Option<Instant>,
    frames: u32,
    slow: u32,
    sum: Split,
    worst: Split,
}

impl Tally {
    /// 记一帧,`next` 是下一帧进回调的时刻。
    fn add(&mut self, frame: &Pending, next: Instant) {
        let period = next.duration_since(frame.start);
        let Some(drawn) = frame.drawn else { return };
        if !frame.asked_next || period > PAUSE_GAP {
            return;
        }
        let split = Split {
            period,
            callback: frame.callback,
            render: drawn.saturating_sub(frame.callback),
        };
        self.since.get_or_insert(frame.start);
        self.frames += 1;
        self.slow += u32::from(period > SLOW_FRAME);
        self.sum.period += split.period;
        self.sum.callback += split.callback;
        self.sum.render += split.render;
        if period > self.worst.period {
            self.worst = split;
        }
    }

    /// 窗口满了就连同跨度交出来,从空的重新攒。
    fn take_due(
        &mut self,
        now: Instant,
    ) -> Option<(Duration, Self)> {
        let span = now.duration_since(self.since?);
        (span >= REPORT_EVERY)
            .then(|| (span, std::mem::take(self)))
    }

    /// 各段均值。只在记过帧之后调用。
    fn mean(&self) -> Split {
        Split {
            period: self.sum.period / self.frames,
            callback: self.sum.callback / self.frames,
            render: self.sum.render / self.frames,
        }
    }
}

/// 记账本体:时刻全由调用方传进来。
#[derive(Debug, Default)]
struct Ledger {
    pending: Option<Pending>,
    tally: Tally,
}

impl Ledger {
    /// 一帧进回调。上一帧到此才知道整帧多长;窗口满了交出汇总。
    fn begin(
        &mut self,
        now: Instant,
    ) -> Option<(Duration, Tally)> {
        let next = Pending {
            start: now,
            callback: Duration::ZERO,
            drawn: None,
            asked_next: false,
        };
        if let Some(last) = self.pending.replace(next) {
            self.tally.add(&last, now);
        }
        self.tally.take_due(now)
    }

    fn callback_done(
        &mut self,
        now: Instant,
        asked_next: bool,
    ) {
        if let Some(frame) = &mut self.pending {
            frame.callback =
                now.duration_since(frame.start);
            frame.asked_next = asked_next;
        }
    }

    fn drawn(&mut self, now: Instant) {
        if let Some(frame) = &mut self.pending {
            frame.drawn =
                Some(now.duration_since(frame.start));
        }
    }
}

fn millis(duration: Duration) -> f64 {
    duration.as_secs_f64() * 1000.0
}

/// 把一帧切成三段:我们的回调、Slint 的渲染、以及空等,每分钟汇总一行。
///
/// 时间轴:`BeforeRendering` → 回调(组装参数 + 驱动渲染器)→ Slint 画整个界面 →
/// `AfterRendering` → 空等下一次 vsync → 下一个 `BeforeRendering`。
///
/// 「在画」和「干等」的优化方向相反,`AfterRendering` 正好落在二者的分界上。
#[derive(Default)]
pub(crate) struct FrameAccounting(Ledger);

impl FrameAccounting {
    /// 记录本帧起点;满一分钟就打一行汇总。
    pub(crate) fn begin_frame(&mut self) {
        let Some((span, tally)) =
            self.0.begin(Instant::now())
        else {
            return;
        };
        let (mean, worst) = (tally.mean(), tally.worst);
        log::info!(
            "ui: 近 {}s 连续出帧 {} 帧 —— 均值:整帧 {:.2}ms = 回调 {:.2}ms + Slint 渲染 {:.2}ms + 空等 {:.2}ms;超过 {}ms 的 {} 帧;最慢 {:.2}ms = 回调 {:.2}ms + Slint 渲染 {:.2}ms + 空等 {:.2}ms",
            span.as_secs(),
            tally.frames,
            millis(mean.period),
            millis(mean.callback),
            millis(mean.render),
            millis(mean.idle()),
            SLOW_FRAME.as_millis(),
            tally.slow,
            millis(worst.period),
            millis(worst.callback),
            millis(worst.render),
            millis(worst.idle()),
        );
    }

    /// 回调返回时调用;`asked_next` 是这一帧有没有要下一帧。
    pub(crate) fn end_callback(
        &mut self,
        asked_next: bool,
    ) {
        self.0.callback_done(Instant::now(), asked_next);
    }

    /// Slint 画完时调用(`AfterRendering`)。
    pub(crate) fn end_rendering(&mut self) {
        self.0.drawn(Instant::now());
    }
}

/// 帧率计。恒编译,开关在运行期([`fps_enabled`])—— 关掉时调用方不建定时器,这里零成本。
///
/// 帧数由调用方在渲染通知回调里累加**真实发生的**帧,每个采样周期算出帧率推给 UI。
/// 计数器不在这里接进渲染通知:一个窗口只能装一个通知回调,而 3D 路径要拿它当帧驱动
/// (见 [`run_with_renderer`](crate::run_with_renderer))—— 两边都装的话后者会顶掉前者,
/// 读数静默归零。故本模块只出计数器和采样定时器,由谁装通知、在哪儿 `bump` 交给调用方。
///
/// 刻意不主动请求重绘 —— Slint 是惰性渲染,空闲时本就不重绘,读数会自动趴到
/// ~1(交互/动画时才飙高),这正是诚实的即时帧率,也不会白耗电。3D 页每帧自请求重绘,
/// 这里自然就读到满帧。
pub(crate) mod fps {
    use super::Shell;
    use std::cell::Cell;
    use std::rc::Rc;
    use std::time::Duration;

    use slint::{ComponentHandle, Timer, TimerMode};

    use crate::MainWindow;

    /// 采样周期。帧率 = 本周期内累计的帧数 / 周期秒数。
    const SAMPLE_PERIOD: Duration =
        Duration::from_millis(500);

    /// 启动帧率计,返回(待调用方每帧累加的计数器, 采样定时器)。
    ///
    /// [`Timer`] 必须由调用方持有到事件循环结束,否则会被立即析构、不再触发。
    pub(crate) fn start(
        ui: &MainWindow,
    ) -> (Rc<Cell<u32>>, Timer) {
        let frames = Rc::new(Cell::new(0u32));

        let weak_fps = ui.as_weak();
        let timer = Timer::default();
        let frames_sample = frames.clone();
        timer.start(
            TimerMode::Repeated,
            SAMPLE_PERIOD,
            move || {
                let counted = frames_sample.replace(0);
                if let Some(ui) = weak_fps.upgrade() {
                    ui.global::<Shell>().set_fps(
                        counted as f32
                            / SAMPLE_PERIOD.as_secs_f32(),
                    );
                }
            },
        );
        (frames, timer)
    }
}

/// 主线程卡顿探针。开关是 `OSMOSIS_STALL`,两条路同 [`crate::fps_enabled`]。
///
/// 帧记账只看连续出帧的时候,一分钟才报一行最慢的;这里量的是**每一次**:一个 10ms 的重复定时器,两次触发之间隔得太久,
/// 就说明中间主线程被别的活占住了,把那段间隔记一行。点一下之后的几行
/// 加起来就是这一下冻了多久(#117 量封面解码前后就靠它)。
pub(crate) mod stall {
    use std::cell::Cell;
    use std::time::Duration;

    use slint::{Timer, TimerMode};

    const TICK: Duration = Duration::from_millis(10);

    /// 超过它才记。一帧 16ms,再加定时器本身的抖动,50ms 以下不算冻。
    const REPORT_OVER: Duration = Duration::from_millis(50);

    /// [`Timer`] 必须由调用方持有到事件循环结束。
    pub(crate) fn start() -> Timer {
        let last = Cell::new(web_time::Instant::now());
        let timer = Timer::default();
        timer.start(TimerMode::Repeated, TICK, move || {
            let now = web_time::Instant::now();
            let gap = now - last.replace(now);
            if gap > REPORT_OVER {
                log::info!(
                    "ui: 主线程卡了 {}ms",
                    gap.as_millis()
                );
            }
        });
        timer
    }
}

#[cfg(test)]
mod tests;
