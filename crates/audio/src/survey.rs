//! 整首歌通读一遍:下完之后另起一个低优先级线程从头解码,一遍解码同时量出响度
//! ([`crate::loudness`])与节奏([`crate::rhythm`]),不留 PCM。
//! 同一时刻只读一首;又来一首,手上那首当场放下。

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering::SeqCst};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use rodio::Source;

use crate::StreamHealth;
use crate::loudness::Energy;
use crate::rhythm::{Ear, Passage};

/// 一次从解码器取几帧。
pub(crate) const BLOCK_FRAMES: usize = 1024;

type Report<T> = Box<dyn FnOnce(T) + Send>;

/// 读完要交什么、交给谁,都在后台线程上叫。解不开、或中途又来了一首,就不会被叫到。
pub struct Findings {
    levels: Report<Vec<f32>>,
    rhythm: Option<Report<Vec<Passage>>>,
}

impl Findings {
    /// [`crate::loudness::PARTS`] 份响度,`0..=1`。解码一结束就交,不等节奏。
    pub fn levels(
        done: impl FnOnce(Vec<f32>) + Send + 'static,
    ) -> Self {
        Self {
            levels: Box::new(done),
            rhythm: None,
        }
    }

    /// 还要节奏,从头到尾一段接一段。它晚响度十几秒;太长、太短、没编进权重的不交。
    pub fn and_rhythm(
        self,
        done: impl FnOnce(Vec<Passage>) + Send + 'static,
    ) -> Self {
        Self {
            rhythm: Some(Box::new(done)),
            ..self
        }
    }
}

struct Job {
    turn: u64,
    path: PathBuf,
    duration: Duration,
    findings: Findings,
}

#[derive(Default)]
struct Bench {
    waiting: Option<Job>,
    working: bool,
}

#[derive(Default)]
struct Desk {
    /// 最近一次要读的是第几首。手上那首对不上就不必读完。
    turn: AtomicU64,
    bench: Mutex<Bench>,
}

/// 通读用的那张台子。克隆出来的是同一张。
#[derive(Clone, Default)]
pub struct Surveyor(Arc<Desk>);

impl Surveyor {
    /// 通读 `health` 这一路放的那首。整首还没下完时不读,交回 `false`。
    ///
    /// `duration` 是进度条用的那个总长,第 i 份响度说的是它的第 i 段;零表示不知道,按解出来的算。
    pub fn survey(
        &self,
        health: &StreamHealth,
        duration: Duration,
        findings: Findings,
    ) -> bool {
        let Some(path) = health.whole_file() else {
            return false;
        };
        let mut bench = self.0.bench();
        bench.waiting = Some(Job {
            turn: self.0.turn.fetch_add(1, SeqCst) + 1,
            path: path.to_owned(),
            duration,
            findings,
        });
        if !bench.working {
            let desk = self.0.clone();
            match std::thread::Builder::new()
                .name("survey".to_owned())
                .spawn(move || desk.work())
            {
                Ok(_) => bench.working = true,
                Err(error) => {
                    log::warn!("通读的线程起不来: {error}");
                }
            }
        }
        true
    }
}

impl Desk {
    fn bench(&self) -> std::sync::MutexGuard<'_, Bench> {
        self.bench
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// 取下一首。没有就收工,与「在不在干活」同一把锁,不会漏掉刚放上来的。
    fn next(&self) -> Option<Job> {
        let mut bench = self.bench();
        let job = bench.waiting.take();
        bench.working = job.is_some();
        job
    }

    fn work(&self) {
        step_back();
        while let Some(job) = self.next() {
            let turn = job.turn;
            let wanted = || self.turn.load(SeqCst) == turn;
            read(job, &wanted);
        }
    }
}

/// 让出 CPU:别的线程都不要它时才轮到这一个。Linux 与安卓上优先级按线程算。
fn step_back() {
    #[cfg(any(target_os = "linux", target_os = "android"))]
    // SAFETY: 只改调用线程自己的 nice 值,参数都是常量。
    unsafe {
        libc::setpriority(libc::PRIO_PROCESS, 0, 19);
    }
}

/// 读一首,能交的都交掉。交不出来的原因已进日志。
fn read(job: Job, wanted: &dyn Fn() -> bool) -> Option<()> {
    let clock = Stopwatch::start();
    let Findings { levels, rhythm } = job.findings;
    let source = open(&job.path)?;
    let rate = source.sample_rate();
    let mut energy = Energy::default();
    let mut ear = rhythm
        .is_some()
        .then(|| Ear::new(rate, job.duration))
        .flatten();
    listen(source, wanted, |power, mono| {
        energy.push(power);
        ear = ear.take().and_then(|e| e.hear(power, mono));
    })?;
    let frames =
        job.duration.as_secs_f64() * f64::from(rate.get());
    levels(energy.levels(frames)?);
    clock.log("响度");
    let found = ear?.finish(wanted)?;
    clock.log("节奏");
    rhythm?(found);
    Some(())
}

/// 从这首开读起,本线程用掉的 CPU。
struct Stopwatch(u64);

impl Stopwatch {
    fn start() -> Self {
        Self(crate::clock::thread_cpu_ns())
    }

    fn log(&self, what: &str) {
        log::info!(
            "{what}量好了,到此用了 {} 毫秒 CPU",
            (crate::clock::thread_cpu_ns() - self.0)
                / 1_000_000
        );
    }
}

fn open(path: &Path) -> Option<impl rodio::Source + use<>> {
    let file = std::fs::File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    crate::loader::decode(
        std::io::BufReader::new(file),
        Some(len),
    )
    .inspect_err(|error| {
        log::warn!("通读时解不开: {error}");
    })
    .ok()
}

/// 从头放到尾,逐块交出「各声道合在一起的平均能量」与「折成单声道的采样」。
/// 中途不要了就是 `None`。
pub(crate) fn listen(
    mut source: impl rodio::Source,
    wanted: &dyn Fn() -> bool,
    mut each: impl FnMut(f64, &[f32]),
) -> Option<()> {
    let channels = usize::from(source.channels().get());
    let mut block =
        Vec::with_capacity(BLOCK_FRAMES * channels);
    let mut mono = Vec::with_capacity(BLOCK_FRAMES);
    while wanted() {
        block.clear();
        block.extend(
            source.by_ref().take(BLOCK_FRAMES * channels),
        );
        if block.is_empty() {
            return Some(());
        }
        let sum: f64 = block
            .iter()
            .map(|&sample| f64::from(sample).powi(2))
            .sum();
        mono.clear();
        mono.extend(block.chunks(channels).map(|frame| {
            frame.iter().sum::<f32>() / channels as f32
        }));
        each(sum / (BLOCK_FRAMES * channels) as f64, &mono);
    }
    None
}

#[cfg(test)]
mod tests;
