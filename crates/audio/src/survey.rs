//! 整首歌通读一遍:另起一个低优先级线程从头解码,一遍解码同时量出响度([`crate::loudness`])与
//! 节奏([`crate::rhythm`]),不留 PCM。读过的存在磁盘上([`Saved`]),先问那里。
//!
//! 只有两个位子:在放的那首,与接下来那首。同一时刻只读一首,在放的那首永远先读;
//! 它来了,下一首读到一半也先放下,之后从头再读。
//!
//! 读到哪、读出了什么都记在台子上,别处不另存一份([`Surveyor::found`])。同一首歌的同一份音频
//! 只有一份活,两个位子可以都坐着它;没有位子坐着的,连同读出来的一起扔掉。

use std::fs::File;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering::SeqCst};
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::task::{Wake, Waker};
use std::time::Duration;

use crate::StreamHealth;
use crate::loudness::Energy;
use crate::rhythm::{Ear, Reading, Rhythm, Saved};

/// 一次从解码器取几帧。
pub(crate) const BLOCK_FRAMES: usize = 1024;

/// 听到某处为止的节奏。
#[derive(Clone, Debug, PartialEq)]
pub struct Heard {
    pub rhythm: Arc<Rhythm>,
    /// 听到第几秒。
    pub until: f64,
    /// 整首都听完了,不会再有下一版。
    pub whole: bool,
    /// 从磁盘上拿的,不是现听的。
    pub saved: bool,
}

/// 刚读出来的一样东西。
#[derive(Clone, Debug, PartialEq)]
pub enum Finding {
    /// [`crate::loudness::PARTS`] 份响度,`0..=1`。解码一结束就有,不等节奏。
    Levels(Arc<[f32]>),
    /// 太长、太短、没编进权重的没有。
    Rhythm(Heard),
}

/// 一首歌到此刻为止读出来的全部。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Found {
    pub levels: Option<Arc<[f32]>>,
    pub rhythm: Option<Heard>,
}

impl Found {
    /// 记下新读出来的,交回它是不是新东西。从头重读时会再读出更短的一版,不算。
    fn take(&mut self, finding: Finding) -> bool {
        match finding {
            Finding::Levels(levels) => {
                let news = self.levels.is_none();
                self.levels.get_or_insert(levels);
                news
            }
            Finding::Rhythm(heard) => {
                let news = self.rhythm.as_ref().is_none_or(
                    |was| {
                        !was.whole
                            && (heard.whole
                                || heard.until > was.until)
                    },
                );
                if news {
                    self.rhythm = Some(heard);
                }
                news
            }
        }
    }
}

/// 要读的一首。
pub struct Song {
    pub id: String,
    /// 进度条用的那个总长,第 i 份响度说的是它的第 i 段;零表示不知道,按解出来的算。
    pub duration: Duration,
    /// 读过的存在哪。`None` 就不存。
    pub saved: Option<Saved>,
    /// 又读出一样新的,已经记在台子上了。在后台线程上叫。
    pub report: Box<dyn Fn(&Finding) + Send + Sync>,
}

/// 一首歌的一份音频,与读它读到哪了。
struct Task {
    ticket: u64,
    song: Arc<Song>,
    /// 整首有多少字节。认得出是不是同一份音频。
    length: Option<u64>,
    /// 磁盘上问过了,没有。
    looked: bool,
    done: bool,
    found: Found,
}

/// 一个位子:坐着哪份活,与放它的那一路流。
struct Seat {
    ticket: u64,
    stream: StreamHealth,
    /// 流下来的那个文件已经没了。
    gone: bool,
}

impl Seat {
    /// 整首下完了,文件也还在。
    fn readable(&self) -> bool {
        !self.gone && self.stream.whole_file().is_some()
    }
}

/// 一趟活。
struct Job {
    ticket: u64,
    song: Arc<Song>,
    step: Step,
}

enum Step {
    /// 问磁盘上有没有从这么多字节的那份音频读出来的。
    Recall(Option<u64>),
    /// 从这一路流下来的文件里听。
    Listen(StreamHealth),
}

#[derive(Default)]
struct Bench {
    playing: Option<Seat>,
    next: Option<Seat>,
    /// 位子上坐着的那几份活,最多两份。
    tasks: Vec<Task>,
    tickets: u64,
    working: bool,
}

impl Bench {
    /// 在放的在前。
    fn seats(&self) -> impl Iterator<Item = &Seat> {
        [&self.playing, &self.next].into_iter().flatten()
    }

    fn task(&self, ticket: u64) -> Option<&Task> {
        self.tasks.iter().find(|it| it.ticket == ticket)
    }

    fn task_mut(
        &mut self,
        ticket: u64,
    ) -> Option<&mut Task> {
        self.tasks.iter_mut().find(|it| it.ticket == ticket)
    }

    fn song(&self, seat: &Seat) -> Option<&str> {
        Some(self.task(seat.ticket)?.song.id.as_str())
    }

    /// 接下来该干的那一趟。
    fn pick(&self) -> Option<Job> {
        self.seats().find_map(|seat| {
            let task = self.task(seat.ticket)?;
            let step = if task.done {
                return None;
            } else if task.looked {
                // 两个位子坐着同一份的话,哪一路先下完就听哪一路
                let ready = self.seats().find(|it| {
                    it.ticket == task.ticket
                        && it.readable()
                })?;
                Step::Listen(ready.stream.clone())
            } else {
                Step::Recall(task.length)
            };
            Some(Job {
                ticket: task.ticket,
                song: task.song.clone(),
                step,
            })
        })
    }

    /// 给 `song` 的这一路流安排一个位子。同一份音频已经有活了就坐到那份上。
    fn seat(
        &mut self,
        song: Song,
        stream: StreamHealth,
    ) -> Seat {
        let length = stream.length();
        let same = |task: &&Task| {
            task.song.id == song.id
                && (length.is_some()
                    && task.length == length
                    || self.seats().any(|seat| {
                        seat.ticket == task.ticket
                            && seat.stream.is(&stream)
                    }))
        };
        let known = self
            .tasks
            .iter()
            .find(same)
            .map(|it| it.ticket);
        let ticket = known.unwrap_or_else(|| {
            self.tickets += 1;
            self.tasks.push(Task {
                ticket: self.tickets,
                song: Arc::new(song),
                length,
                looked: false,
                done: false,
                found: Found::default(),
            });
            self.tickets
        });
        Seat {
            ticket,
            stream,
            gone: false,
        }
    }

    fn play(&mut self, song: Song, stream: StreamHealth) {
        self.arrive(&song.id);
        self.playing = Some(self.seat(song, stream));
        self.tidy();
    }

    fn prepare(
        &mut self,
        song: Song,
        stream: StreamHealth,
    ) {
        self.next = Some(self.seat(song, stream));
        self.tidy();
    }

    /// 备着的是 `id` 就挪到在放的位子上。
    fn arrive(&mut self, id: &str) {
        if self
            .next
            .as_ref()
            .is_some_and(|seat| self.song(seat) == Some(id))
        {
            self.playing = self.next.take();
            self.tidy();
        }
    }

    fn forget_next(&mut self) {
        self.next = None;
        self.tidy();
    }

    /// 没有位子坐着的活都扔掉。
    fn tidy(&mut self) {
        let seated: Vec<u64> =
            self.seats().map(|seat| seat.ticket).collect();
        self.tasks
            .retain(|task| seated.contains(&task.ticket));
    }

    /// 干完了一趟。
    fn settle(&mut self, job: &Job, outcome: Outcome) {
        if let (Outcome::Gone, Step::Listen(stream)) =
            (outcome, &job.step)
        {
            [&mut self.playing, &mut self.next]
                .into_iter()
                .flatten()
                .filter(|seat| seat.stream.is(stream))
                .for_each(|seat| seat.gone = true);
        }
        if let Some(task) = self.task_mut(job.ticket) {
            task.looked |= outcome == Outcome::Missed;
            task.done |= outcome == Outcome::Done;
        }
    }
}

/// 干完一趟的结果。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Outcome {
    /// 磁盘上没有,等整首下完再听。
    Missed,
    /// 要听的文件没了。换一路流来还能听。
    Gone,
    /// 读完了;解不开、听不出来的也算,不再读第二遍。
    Done,
}

/// 干一趟活:干什么、还要不要、读出来的交给谁。
type Work<'a> = &'a dyn Fn(
    &Job,
    &dyn Fn() -> bool,
    &dyn Fn(Finding),
) -> Outcome;

#[derive(Default)]
struct Desk {
    /// 此刻该干的是哪一张票。手上那张对不上就放下。
    wanted: AtomicU64,
    bench: Mutex<Bench>,
}

/// 通读用的那张台子。克隆出来的是同一张。
#[derive(Clone, Default)]
pub struct Surveyor(Arc<Desk>);

/// 不让台子活得更久的一个把手。交给 [`Song::report`] 用:它自己就坐在台子上。
#[derive(Clone)]
pub struct WeakSurveyor(Weak<Desk>);

impl WeakSurveyor {
    pub fn upgrade(&self) -> Option<Surveyor> {
        self.0.upgrade().map(Surveyor)
    }
}

impl Surveyor {
    pub fn downgrade(&self) -> WeakSurveyor {
        WeakSurveyor(Arc::downgrade(&self.0))
    }

    /// 在放的换成 `song`,`stream` 是放它的那一路流。它要是正备着,接着读,不重来。
    pub fn play(&self, song: Song, stream: StreamHealth) {
        self.0.bench().play(song, stream.clone());
        self.follow(&stream);
    }

    /// 接下来要放的是 `song`:等在放的那首读完再读它。
    pub fn prepare(
        &self,
        song: Song,
        stream: StreamHealth,
    ) {
        self.0.bench().prepare(song, stream.clone());
        self.follow(&stream);
    }

    /// 换到 `id` 了,还没出声。备着的是它就算在放的了;不是就作废。
    pub fn arrive(&self, id: &str) {
        {
            let mut bench = self.0.bench();
            bench.arrive(id);
            bench.forget_next();
        }
        self.0.stir();
    }

    /// 接下来不放备着的那首了。
    pub fn forget_next(&self) {
        self.0.bench().forget_next();
        self.0.stir();
    }

    /// 备着的是哪一首。
    pub fn preparing(&self) -> Option<String> {
        let bench = self.0.bench();
        let seat = bench.next.as_ref()?;
        bench.song(seat).map(str::to_owned)
    }

    /// `id` 到此刻为止读出来的。不在位子上的什么都没有。
    pub fn found(&self, id: &str) -> Found {
        let bench = self.0.bench();
        bench
            .seats()
            .filter_map(|seat| bench.task(seat.ticket))
            .find(|task| task.song.id == id)
            .map(|task| task.found.clone())
            .unwrap_or_default()
    }

    /// 眼下能干的先干起来,整首下完时再看一眼。
    fn follow(&self, stream: &StreamHealth) {
        self.0.stir();
        let nudge = Nudge(Arc::downgrade(&self.0));
        stream
            .wake_when_whole(Waker::from(Arc::new(nudge)));
    }
}

/// 有一首下完了。弱引用:流没下完就放弃的话没人来叫,不能让它把台子留住。
struct Nudge(Weak<Desk>);

impl Wake for Nudge {
    fn wake(self: Arc<Self>) {
        if let Some(desk) = self.0.upgrade() {
            desk.stir();
        }
    }
}

impl Desk {
    fn bench(&self) -> std::sync::MutexGuard<'_, Bench> {
        self.bench
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// 位子上变了:定下该干哪首,没人在干就起一个线程。
    fn stir(self: &Arc<Self>) {
        let mut bench = self.bench();
        let best = bench.pick().map(|job| job.ticket);
        self.wanted.store(best.unwrap_or(0), SeqCst);
        if best.is_none() || bench.working {
            return;
        }
        let desk = self.clone();
        match std::thread::Builder::new()
            .name("survey".to_owned())
            .spawn(move || {
                step_back();
                desk.work(&read);
            }) {
            Ok(_) => bench.working = true,
            Err(error) => {
                log::warn!("通读的线程起不来: {error}");
            }
        }
    }

    /// 取下一趟活。没有就收工,与「在不在干活」同一把锁,不会漏掉刚坐下的。
    fn next(&self) -> Option<Job> {
        let mut bench = self.bench();
        let job = bench.pick();
        bench.working = job.is_some();
        if let Some(job) = &job {
            self.wanted.store(job.ticket, SeqCst);
        }
        job
    }

    fn work(&self, read: Work<'_>) {
        while let Some(job) = self.next() {
            // 中途放下过就一直算放下:位子转一圈又回来时,手上这一趟已经断了
            let dropped = std::cell::Cell::new(false);
            let wanted = || {
                if self.wanted.load(SeqCst) != job.ticket {
                    dropped.set(true);
                }
                !dropped.get()
            };
            let outcome = read(&job, &wanted, &|finding| {
                self.note(&job, finding);
            });
            if !dropped.get() {
                self.bench().settle(&job, outcome);
            }
        }
    }

    /// 先记在台子上,再说一声。活已经被扔掉了的不记,没有新东西的不说。
    fn note(&self, job: &Job, finding: Finding) {
        let news =
            self.bench().task_mut(job.ticket).is_some_and(
                |task| task.found.take(finding.clone()),
            );
        if news {
            (job.song.report)(&finding);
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

/// 干一趟:问磁盘,或者听。交不出来的原因已进日志。
fn read(
    job: &Job,
    wanted: &dyn Fn() -> bool,
    tell: &dyn Fn(Finding),
) -> Outcome {
    let stream = match &job.step {
        Step::Recall(length) => {
            return match recall(&job.song, *length, tell) {
                Some(()) => Outcome::Done,
                None => Outcome::Missed,
            };
        }
        Step::Listen(stream) => stream,
    };
    let Some(path) = stream.whole_file() else {
        return Outcome::Gone;
    };
    let (file, length) = match open(path) {
        Ok(opened) => opened,
        Err(error) => {
            log::warn!(
                "通读时打不开 {}: {error}",
                path.display()
            );
            return Outcome::Gone;
        }
    };
    match crate::loader::decode(
        std::io::BufReader::new(file),
        Some(length),
    ) {
        Ok(source) => {
            listen_through(
                &job.song, source, length, wanted, tell,
            );
        }
        Err(error) => {
            log::warn!("通读时解不开: {error}");
        }
    }
    Outcome::Done
}

/// 磁盘上有就交出去。
fn recall(
    song: &Song,
    length: Option<u64>,
    tell: &dyn Fn(Finding),
) -> Option<()> {
    let Reading { levels, rhythm } =
        song.saved.as_ref()?.load(length?)?;
    tell(Finding::Levels(levels.into()));
    tell(Finding::Rhythm(entire(rhythm, true)));
    Some(())
}

/// 整首的。
fn entire(rhythm: Rhythm, saved: bool) -> Heard {
    Heard {
        until: rhythm
            .passages
            .last()
            .map_or(0.0, |last| last.end),
        rhythm: Arc::new(rhythm),
        whole: true,
        saved,
    }
}

/// 从头听到尾,能交的都交掉;整首听完才存。
fn listen_through(
    song: &Song,
    source: impl rodio::Source,
    length: u64,
    wanted: &dyn Fn() -> bool,
    tell: &dyn Fn(Finding),
) -> Option<()> {
    let clock = Stopwatch::start();
    let rate = source.sample_rate();
    let mut energy = Energy::default();
    let mut ear = Ear::new(rate, song.duration);
    listen(source, wanted, |power, mono| {
        energy.push(power);
        ear = ear.take().and_then(|e| e.hear(power, mono));
    })?;
    let frames =
        song.duration.as_secs_f64() * f64::from(rate.get());
    let levels = energy.levels(frames)?;
    tell(Finding::Levels(levels.clone().into()));
    clock.log("响度");
    let mut first = true;
    let rhythm = ear?.finish(wanted, |rhythm, until| {
        if std::mem::take(&mut first) {
            clock.log("第一版节奏");
        }
        tell(Finding::Rhythm(Heard {
            rhythm: Arc::new(rhythm),
            until,
            whole: false,
            saved: false,
        }));
    })?;
    clock.log("节奏");
    tell(Finding::Rhythm(entire(rhythm.clone(), false)));
    if let Some(saved) = &song.saved {
        saved.save(length, &Reading { levels, rhythm });
    }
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

/// 文件,与它有多少字节。
fn open(path: &Path) -> std::io::Result<(File, u64)> {
    let file = File::open(path)?;
    let length = file.metadata()?.len();
    Ok((file, length))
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
