//! 整首歌各处有多响:播放条上那排网点波形的数据(docs/adr/0050)。
//!
//! 整首下完之后另起一个低优先级线程从头解码一遍,边解边累计,不留 PCM。
//! 同一时刻只量一首;又来一首,手上那首当场放下。

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering::SeqCst};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use crate::StreamHealth;

/// 一首歌量成几份。1920 宽的窗口里波形约 1450px,一列 6px,正好一列一份;再细也画不出来。
pub const PARTS: usize = 240;

/// 如今的歌压得响,大半首都在最响处的六成以上,照原样画是平平的一条;拉开了主歌副歌才分得出高低。
const CONTRAST: f64 = 1.5;

/// 累计时一块最少几帧,与手上最多留几块:满了就两两合并,占用与歌长无关。
const BLOCK_FRAMES: usize = 1024;
const MAX_BLOCKS: usize = PARTS * 20;

type Done = Box<dyn FnOnce(Vec<f32>) + Send>;

struct Job {
    turn: u64,
    path: PathBuf,
    duration: Duration,
    done: Done,
}

#[derive(Default)]
struct Bench {
    waiting: Option<Job>,
    working: bool,
}

#[derive(Default)]
struct Desk {
    /// 最近一次要量的是第几首。手上那首对不上就不必量完。
    turn: AtomicU64,
    bench: Mutex<Bench>,
}

/// 量响度的那张台子。克隆出来的是同一张。
#[derive(Clone, Default)]
pub struct Meter(Arc<Desk>);

impl Meter {
    /// 量 `health` 这一路放的那首,量好了在后台线程上交给 `done`;解不开、或中途又来了一首,
    /// `done` 就不会被叫到。整首还没下完时不量,交回 `false`。
    ///
    /// `duration` 是进度条用的那个总长,第 i 份说的是它的第 i 段;零表示不知道,按解出来的算。
    pub fn measure(
        &self,
        health: &StreamHealth,
        duration: Duration,
        done: impl FnOnce(Vec<f32>) + Send + 'static,
    ) -> bool {
        let Some(path) = health.whole_file() else {
            return false;
        };
        let mut bench = self.0.bench();
        bench.waiting = Some(Job {
            turn: self.0.turn.fetch_add(1, SeqCst) + 1,
            path: path.to_owned(),
            duration,
            done: Box::new(done),
        });
        if !bench.working {
            let desk = self.0.clone();
            match std::thread::Builder::new()
                .name("loudness".to_owned())
                .spawn(move || desk.work())
            {
                Ok(_) => bench.working = true,
                Err(error) => {
                    log::warn!(
                        "量响度的线程起不来: {error}"
                    );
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
            let before = crate::clock::thread_cpu_ns();
            let wanted =
                || self.turn.load(SeqCst) == job.turn;
            let Some(levels) =
                read(&job.path, job.duration, &wanted)
            else {
                continue;
            };
            log::info!(
                "响度量好了,用了 {} 毫秒 CPU",
                (crate::clock::thread_cpu_ns() - before)
                    / 1_000_000
            );
            (job.done)(levels);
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

fn read(
    path: &Path,
    duration: Duration,
    wanted: &dyn Fn() -> bool,
) -> Option<Vec<f32>> {
    let file = std::fs::File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    let decoder = crate::loader::decode(
        std::io::BufReader::new(file),
        Some(len),
    )
    .inspect_err(|error| {
        log::warn!("量响度时解不开: {error}");
    })
    .ok()?;
    levels_of(decoder, duration, wanted)
}

/// 从头放到尾,量成 [`PARTS`] 份,`0..=1`。一帧都没有、或中途不要了,就是 `None`。
fn levels_of(
    mut source: impl rodio::Source,
    duration: Duration,
    wanted: &dyn Fn() -> bool,
) -> Option<Vec<f32>> {
    let channels = usize::from(source.channels().get());
    let rate = f64::from(source.sample_rate().get());
    let mut energy = Energy::default();
    while wanted() {
        let mut heard = 0;
        let mut sum = 0.0;
        for sample in
            source.by_ref().take(BLOCK_FRAMES * channels)
        {
            sum += f64::from(sample) * f64::from(sample);
            heard += 1;
        }
        if heard == 0 {
            return energy
                .levels(duration.as_secs_f64() * rate);
        }
        energy.push(sum / (BLOCK_FRAMES * channels) as f64);
    }
    None
}

/// 逐块的平均能量。块数满了就两两合并,所以一块等于几个 [`BLOCK_FRAMES`] 会翻倍。
struct Energy {
    blocks: Vec<f64>,
    /// 一块由几次 `push` 合成,与正在攒的这一块攒了几次。
    merged: usize,
    pending: (f64, usize),
}

impl Default for Energy {
    fn default() -> Self {
        Self {
            blocks: Vec::with_capacity(MAX_BLOCKS),
            merged: 1,
            pending: (0.0, 0),
        }
    }
}

impl Energy {
    fn push(&mut self, energy: f64) {
        self.pending.0 += energy;
        self.pending.1 += 1;
        if self.pending.1 < self.merged {
            return;
        }
        self.blocks
            .push(self.pending.0 / self.merged as f64);
        self.pending = (0.0, 0);
        if self.blocks.len() == MAX_BLOCKS {
            self.blocks = self
                .blocks
                .chunks(2)
                .map(|pair| pair.iter().sum::<f64>() / 2.0)
                .collect();
            self.merged *= 2;
        }
    }

    /// 收成 [`PARTS`] 份:均方根,按最响的那份归一,再取 [`CONTRAST`] 次方。`frames` 是整首该有多少帧。
    fn levels(mut self, frames: f64) -> Option<Vec<f32>> {
        if self.pending.1 > 0 {
            self.blocks
                .push(self.pending.0 / self.merged as f64);
        }
        if self.blocks.is_empty() {
            return None;
        }
        let length = if frames > 0.0 {
            frames / (self.merged * BLOCK_FRAMES) as f64
        } else {
            self.blocks.len() as f64
        };
        let loud: Vec<f64> =
            averaged(&self.blocks, length, PARTS)
                .into_iter()
                .map(f64::sqrt)
                .collect();
        let top = loud.iter().copied().fold(0.0, f64::max);
        Some(
            loud.iter()
                .map(|loud| {
                    (loud / top.max(f64::MIN_POSITIVE))
                        .powf(CONTRAST)
                        as f32
                })
                .collect(),
        )
    }
}

/// 把一排数匀成 `count` 份:每份是它盖住的那一段的平均,跨在边上的按盖住几成算。
/// 份数比原来多也成立,那时相邻几份取自同一个数。
pub fn resample(levels: &[f32], count: usize) -> Vec<f32> {
    let wide: Vec<f64> =
        levels.iter().copied().map(f64::from).collect();
    averaged(&wide, wide.len() as f64, count)
        .into_iter()
        .map(|level| level as f32)
        .collect()
}

/// [`resample`] 的本体。`length` 是这一排该有多长,比手上的长,缺的那截按 0 算。
fn averaged(
    values: &[f64],
    length: f64,
    count: usize,
) -> Vec<f64> {
    let share = length / count as f64;
    (0..count)
        .map(|part| {
            let from = part as f64 * share;
            let to = from + share;
            let last =
                (to.ceil() as usize).clamp(0, values.len());
            let first = (from as usize).min(last);
            let sum: f64 = values[first..last]
                .iter()
                .enumerate()
                .map(|(offset, value)| {
                    let at = (first + offset) as f64;
                    let covered =
                        to.min(at + 1.0) - from.max(at);
                    value * covered.max(0.0)
                })
                .sum();
            sum / share
        })
        .collect()
}

#[cfg(test)]
mod tests;
