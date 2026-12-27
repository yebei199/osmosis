//! 日志落盘(#145):装机版的 stdout/stderr 接的是 /dev/null,所以另写一份进带上限的 [`RollingFile`]。
//! 打日志的线程只把记录放进有界队列,写盘归单独的线程:磁盘忙时画面线程不许跟着等。

use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Duration;

/// 单个日志文件的上限。
const MAX_BYTES: u64 = 5 * 1024 * 1024;

/// 留几个旧文件。
const KEEP: usize = 2;

/// 日志文件名，放在状态目录里(与会话、设置同一处)。
const FILE_NAME: &str = "osmosis.log";

/// 队列里最多攒几条记录,满了就丢新来的。
const QUEUE_CAPACITY: usize = 1024;

/// 退出时最多等队列写这么久:磁盘卡死也要走得掉。
const DRAIN_LIMIT: Duration = Duration::from_secs(1);

/// 装好全局 logger:级别默认 `info`,认 `RUST_LOG`;写 stderr,另写一份进状态目录。
/// 文件开不了、线程起不来都只退一步,不因为日志起不来而不让应用起。
#[must_use = "丢掉它就收尾了,之后的日志不再写"]
pub fn init() -> LogWriter {
    let mut builder = env_logger::Builder::from_env(
        env_logger::Env::default()
            .default_filter_or("info"),
    );
    let (file, no_file) = match open_state_log() {
        Ok(file) => (Some(file), None),
        Err(why) => (None, Some(why)),
    };
    let (pipe, writer, no_thread) =
        start(Tee(file), QUEUE_CAPACITY, spawn_writer);
    builder
        .target(env_logger::Target::Pipe(Box::new(pipe)));
    builder.init();
    greet(no_file, no_thread);
    writer
}

/// 每次启动开头的几行:哪一版、哪一次运行,以及日志自己哪里退了一步。
fn greet(
    no_file: Option<String>,
    no_thread: Option<io::Error>,
) {
    log::info!(
        "osmosis-desktop {} 启动,pid {}",
        env!("CARGO_PKG_VERSION"),
        std::process::id()
    );
    if let Some(why) = no_file {
        log::warn!("日志文件开不了，只写 stderr:{why}");
    }
    if let Some(error) = no_thread {
        log::warn!("日志写线程起不来,改为当场写:{error}");
    }
}

fn open_state_log() -> Result<RollingFile, String> {
    let path = api::state_file(FILE_NAME)
        .ok_or("找不到状态目录")?;
    RollingFile::open(path.clone(), MAX_BYTES, KEEP)
        .map_err(|error| {
            format!("{}: {error}", path.display())
        })
}

/// 写两份:stderr 与日志文件。stderr 那份写不出去(没接终端)不影响文件。
struct Tee(Option<RollingFile>);

impl Write for Tee {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let _ = io::stderr().write_all(buf);
        if let Some(file) = &mut self.0 {
            file.write_all(buf)?;
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.0.as_mut().map_or(Ok(()), Write::flush)
    }
}

/// 队列的发送端。收尾时取走它,写线程写完剩下的就退出。
type Queue = Arc<Mutex<Option<SyncSender<Vec<u8>>>>>;

/// 写线程要跑的活。
type Job = Box<dyn FnOnce() + Send>;

/// env_logger 那头:每次写收一整条记录。
enum LogPipe<W> {
    /// 只入队,绝不等;队列满了丢掉并记数。
    Queued {
        queue: Queue,
        dropped: Arc<AtomicU64>,
    },
    /// 写线程没起来,当场写。
    Direct(Arc<Mutex<W>>),
}

impl<W: Write> Write for LogPipe<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match self {
            Self::Queued { queue, dropped } => {
                if let Some(records) = lock(queue).as_ref()
                    && records
                        .try_send(buf.to_vec())
                        .is_err()
                {
                    dropped.fetch_add(1, Ordering::Relaxed);
                }
            }
            Self::Direct(sink) => {
                lock(sink).write_all(buf)?;
            }
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        match self {
            Self::Queued { .. } => Ok(()),
            Self::Direct(sink) => lock(sink).flush(),
        }
    }
}

/// 收尾句柄:丢掉它时等队列写完,最多等 [`DRAIN_LIMIT`]。
/// `_exit` 与 `process::exit` 都不跑析构,走那两条路之前要显式 `drop`。
pub struct LogWriter {
    queue: Queue,
    /// 写线程退出时断开。
    done: Receiver<()>,
}

impl LogWriter {
    /// 停止收新记录,等已入队的写完;超过 `limit` 交回 `false`。
    fn drain_within(&mut self, limit: Duration) -> bool {
        lock(&self.queue).take();
        self.done.recv_timeout(limit)
            != Err(mpsc::RecvTimeoutError::Timeout)
    }
}

impl Drop for LogWriter {
    fn drop(&mut self) {
        self.drain_within(DRAIN_LIMIT);
    }
}

fn spawn_writer(job: Job) -> io::Result<()> {
    thread::Builder::new()
        .name("log-writer".into())
        .spawn(job)
        .map(drop)
}

/// 接好写端:`spawn` 起得来就经队列写 `sink`,起不来就当场写并交回原因。
fn start<W: Write + Send + 'static>(
    sink: W,
    capacity: usize,
    spawn: impl FnOnce(Job) -> io::Result<()>,
) -> (LogPipe<W>, LogWriter, Option<io::Error>) {
    let sink = Arc::new(Mutex::new(sink));
    let (records_tx, records) =
        mpsc::sync_channel(capacity);
    let (done_tx, done) = mpsc::channel();
    let queue: Queue =
        Arc::new(Mutex::new(Some(records_tx)));
    let dropped = Arc::new(AtomicU64::new(0));
    let job: Job = {
        let (sink, dropped) =
            (sink.clone(), dropped.clone());
        Box::new(move || {
            write_queued(&records, &sink, &dropped);
            drop(done_tx);
        })
    };
    let (pipe, failed) = match spawn(job) {
        Ok(()) => (
            LogPipe::Queued {
                queue: queue.clone(),
                dropped,
            },
            None,
        ),
        Err(error) => (LogPipe::Direct(sink), Some(error)),
    };
    (pipe, LogWriter { queue, done }, failed)
}

/// 写线程:按入队次序写,丢过记录就在腾出手后补写一行条数。
fn write_queued<W: Write>(
    records: &Receiver<Vec<u8>>,
    sink: &Mutex<W>,
    dropped: &AtomicU64,
) {
    for record in records {
        let mut sink = lock(sink);
        // 写不出去也没有别处可报,接着写下一条
        let _ = sink.write_all(&record);
        let lost = dropped.swap(0, Ordering::Relaxed);
        if lost > 0 {
            // 先拼成一整条再写:分段写会被滚动拆到两个文件里
            let notice =
                format!("磁盘跟不上，丢了 {lost} 条日志\n");
            let _ = sink.write_all(notice.as_bytes());
        }
        let _ = sink.flush();
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// 带大小上限的日志文件。
///
/// 写满 `max_bytes` 就滚:`path` 改名成 `path.1`,原来的 `path.1` 改成 `path.2`,
/// 依此类推，最多留 `keep` 个旧文件。打开时接着往后写，不清空。
pub struct RollingFile {
    path: PathBuf,
    max_bytes: u64,
    keep: usize,
    file: File,
    written: u64,
}

impl RollingFile {
    pub fn open(
        path: PathBuf,
        max_bytes: u64,
        keep: usize,
    ) -> io::Result<Self> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let file = append(&path)?;
        let written = file.metadata()?.len();
        Ok(Self {
            path,
            max_bytes,
            keep,
            file,
            written,
        })
    }

    fn roll(&mut self) -> io::Result<()> {
        // 最老的先腾位置：Windows 上 rename 不覆盖已有文件
        let _ = std::fs::remove_file(numbered(
            &self.path, self.keep,
        ));
        for n in (1..self.keep).rev() {
            let _ = std::fs::rename(
                numbered(&self.path, n),
                numbered(&self.path, n + 1),
            );
        }
        if self.keep > 0 {
            std::fs::rename(
                &self.path,
                numbered(&self.path, 1),
            )?;
        } else {
            std::fs::remove_file(&self.path)?;
        }
        self.file = append(&self.path)?;
        self.written = 0;
        Ok(())
    }
}

fn append(path: &Path) -> io::Result<File> {
    OpenOptions::new().create(true).append(true).open(path)
}

/// `path` 后面接 `.n`。
fn numbered(path: &Path, n: usize) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(format!(".{n}"));
    PathBuf::from(name)
}

impl Write for RollingFile {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        // 空文件不滚：单条比上限还大时照样写进去，不换出一串空文件
        if self.written > 0
            && self.written + buf.len() as u64
                > self.max_bytes
        {
            self.roll()?;
        }
        self.file.write_all(buf)?;
        self.written += buf.len() as u64;
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use super::*;

    fn read(path: &Path) -> String {
        std::fs::read_to_string(path).unwrap_or_default()
    }

    fn old(path: &Path, n: usize) -> PathBuf {
        let mut name = path.as_os_str().to_owned();
        name.push(format!(".{n}"));
        PathBuf::from(name)
    }

    /// 写满上限就换新文件，旧的往后挪一格;旧文件最多留 `keep` 个，更老的丢掉。
    #[test]
    fn a_full_file_rolls_over_and_old_files_stay_within_keep()
     {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("osmosis.log");
        let mut file =
            RollingFile::open(path.clone(), 10, 2).unwrap();
        for line in [
            "aaaa\n", "bbbb\n", "cccc\n", "dddd\n",
            "eeee\n", "ffff\n", "gggg\n",
        ] {
            file.write_all(line.as_bytes()).unwrap();
        }

        assert_eq!(
            read(&path),
            "gggg\n",
            "当前文件只有最新的"
        );
        assert_eq!(read(&old(&path, 1)), "eeee\nffff\n");
        assert_eq!(read(&old(&path, 2)), "cccc\ndddd\n");
        assert!(
            !old(&path, 3).exists(),
            "超出 keep 的旧文件不该留下"
        );
    }

    /// 单条比上限还大时照样写进去：空文件不再滚，免得一条长日志换出一串空文件。
    #[test]
    fn one_oversized_record_still_lands_in_a_fresh_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("osmosis.log");
        let mut file =
            RollingFile::open(path.clone(), 4, 1).unwrap();
        file.write_all(b"0123456789\n").unwrap();

        assert_eq!(read(&path), "0123456789\n");
        assert!(!old(&path, 1).exists());
    }

    /// 重启不清空：出事之后用户重开应用，上一次运行的日志还在。
    #[test]
    fn reopening_appends_to_what_the_last_run_wrote() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("osmosis.log");
        RollingFile::open(path.clone(), 1_000, 1)
            .unwrap()
            .write_all(b"first run\n")
            .unwrap();
        RollingFile::open(path.clone(), 1_000, 1)
            .unwrap()
            .write_all(b"second run\n")
            .unwrap();

        assert_eq!(read(&path), "first run\nsecond run\n");
    }

    /// 接着上一次写时，上一次留下的大小也算进上限。
    #[test]
    fn the_size_left_by_the_last_run_counts_toward_the_cap()
    {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("osmosis.log");
        RollingFile::open(path.clone(), 10, 1)
            .unwrap()
            .write_all(b"12345678\n")
            .unwrap();
        RollingFile::open(path.clone(), 10, 1)
            .unwrap()
            .write_all(b"abcd\n")
            .unwrap();

        assert_eq!(read(&path), "abcd\n");
        assert_eq!(read(&old(&path, 1)), "12345678\n");
    }

    /// 内存里的写入端。
    #[derive(Clone, Default)]
    struct Seen(Arc<Mutex<Vec<u8>>>);

    impl Seen {
        fn text(&self) -> String {
            String::from_utf8(lock(&self.0).clone())
                .unwrap()
        }
    }

    impl Write for Seen {
        fn write(
            &mut self,
            buf: &[u8],
        ) -> io::Result<usize> {
            lock(&self.0).extend_from_slice(buf);
            Ok(buf.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    /// 堵住的磁盘:每次写先报一声到了,再等放行(丢掉放行端)。
    struct Stuck {
        entered: mpsc::Sender<()>,
        release: Receiver<()>,
        seen: Seen,
    }

    impl Write for Stuck {
        fn write(
            &mut self,
            buf: &[u8],
        ) -> io::Result<usize> {
            let _ = self.entered.send(());
            let _ = self.release.recv();
            self.seen.write(buf)
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    /// 只防测试挂死,不参与判对错。
    const HANG_GUARD: Duration = Duration::from_secs(10);

    struct Jammed {
        pipe: LogPipe<Stuck>,
        writer: LogWriter,
        release: mpsc::Sender<()>,
        seen: Seen,
    }

    /// 写线程已经卡在第 0 条上、队列空着的现场。
    fn jammed(capacity: usize) -> Jammed {
        let (entered_tx, entered) = mpsc::channel();
        let (release, release_rx) = mpsc::channel();
        let seen = Seen::default();
        let sink = Stuck {
            entered: entered_tx,
            release: release_rx,
            seen: seen.clone(),
        };
        let (mut pipe, writer, failed) =
            start(sink, capacity, spawn_writer);
        assert!(failed.is_none());
        pipe.write_all(b"0\n").unwrap();
        entered.recv_timeout(HANG_GUARD).unwrap();
        Jammed {
            pipe,
            writer,
            release,
            seen,
        }
    }

    /// 在另一个线程上跑 `work`,它回不来就让测试失败而不是挂住。
    fn returns<T: Send + 'static>(
        work: impl FnOnce() -> T + Send + 'static,
    ) -> T {
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || tx.send(work()));
        rx.recv_timeout(HANG_GUARD).expect("被写入端堵住了")
    }

    /// 写入端堵死时打日志的一方不等;丢掉的条数在放行后写得出来。
    #[test]
    fn a_stuck_disk_drops_records_and_reports_how_many() {
        let Jammed {
            mut pipe,
            mut writer,
            release,
            seen,
        } = jammed(2);

        let _pipe = returns(move || {
            for n in 1..=5 {
                let line = format!("{n}\n");
                pipe.write_all(line.as_bytes()).unwrap();
            }
            pipe
        });
        drop(release);
        assert!(writer.drain_within(HANG_GUARD));

        assert_eq!(
            seen.text(),
            "0\n磁盘跟不上，丢了 3 条日志\n1\n2\n"
        );
    }

    /// 跟得上时一条不丢、次序不变,收尾返回时内容都已在文件里。
    #[test]
    fn draining_leaves_every_record_in_the_file_in_order() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("osmosis.log");
        let file = RollingFile::open(
            path.clone(),
            MAX_BYTES,
            KEEP,
        )
        .unwrap();
        let (mut pipe, mut writer, _) =
            start(file, QUEUE_CAPACITY, spawn_writer);
        let lines: Vec<String> = (0..QUEUE_CAPACITY)
            .map(|n| format!("{n}\n"))
            .collect();

        for line in &lines {
            pipe.write_all(line.as_bytes()).unwrap();
        }
        assert!(writer.drain_within(HANG_GUARD));

        assert_eq!(read(&path), lines.concat());
    }

    /// 磁盘卡死时收尾到点就放弃,不陪着等。
    #[test]
    fn draining_a_stuck_disk_gives_up_at_the_limit() {
        let Jammed {
            pipe: _pipe,
            mut writer,
            release,
            seen,
        } = jammed(2);

        let (finished, mut writer) = returns(move || {
            let limit = Duration::from_millis(20);
            (writer.drain_within(limit), writer)
        });

        assert!(!finished);
        assert_eq!(seen.text(), "");
        drop(release);
        assert!(writer.drain_within(HANG_GUARD));
    }

    /// 写线程起不来时退回当场写,并交回原因。
    #[test]
    fn without_a_writer_thread_records_are_written_at_once()
    {
        let seen = Seen::default();
        let (mut pipe, _writer, failed) =
            start(seen.clone(), 1, |_| {
                Err(io::Error::other("没有线程"))
            });

        pipe.write_all(b"a\nb\n").unwrap();

        assert!(failed.is_some());
        assert_eq!(seen.text(), "a\nb\n");
    }
}
