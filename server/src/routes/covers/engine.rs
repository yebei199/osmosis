//! 起 `osmosis-depth` 子进程算一张远近图(仓库的 `depth/`)。
//!
//! 模型不进服务进程:载进来就是两百多 MiB,再也还不回去。上限都由这一侧设、由内核执行,
//! 子进程里的代码全错也越不过去。

use std::ffi::OsString;
use std::io;
use std::path::PathBuf;
use std::process::{ExitStatus, Stdio};
use std::time::Duration;

use rustix::process::{
    Pid, Resource, Rlimit, getpriority_process, prlimit,
    setpriority_process,
};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};
use tokio::process::{Child, Command};
use tokio::sync::OwnedSemaphorePermit;
use tokio_util::sync::CancellationToken;

/// 镜像里的位置(`server/Dockerfile`)。
const DEFAULT_PROGRAM: &str =
    "/usr/local/bin/osmosis-depth";
const DEFAULT_MODEL: &str =
    "/usr/local/share/osmosis-depth/model.onnx";

/// 「图不对」的退出码,与 `depth/src/main.rs` 的约定。别的非零都是它自己出错。
const UNFIT_PICTURE: i32 = 65;

/// 一张远近图最多多大。518×518 的灰度不压缩也只有 268 KB。
pub(super) const MAX_MAP: usize = 1024 * 1024;

/// stderr 留多少进日志。报错都在开头。
const MAX_COMPLAINT: u64 = 2048;

const PNG_MAGIC: &[u8] = b"\x89PNG\r\n\x1a\n";

/// 让 glibc 用完就把内存还给系统。实测峰值从约 300 MiB 降到约 225 MiB。
const FRUGAL_MALLOC: [(&str, &str); 3] = [
    ("MALLOC_ARENA_MAX", "1"),
    ("MALLOC_MMAP_THRESHOLD_", "131072"),
    ("MALLOC_TRIM_THRESHOLD_", "131072"),
];

/// 比服务进程低十档:同一个容器里抢 CPU 时,它分到约十分之一。
const NICENESS: i32 = 10;

/// 内核挑谁杀时的最高分:容器或整机内存不够,先死的是它。
const OOM_SCORE_ADJ: &str = "1000";

#[derive(Clone, Copy)]
pub(super) struct Bounds {
    /// 数据段上限(RLIMIT_DATA),字节。
    pub(super) memory: u64,
    /// 从起来到退出最多多久。
    pub(super) run: Duration,
}

impl Bounds {
    /// 内存:x86 上 220 MiB 算得完、200 MiB 不够,给到 320 MiB。生产容器一共 512 MiB,
    /// 余下 192 MiB 够服务进程自己用,两边加起来到不了容器的上限。
    ///
    /// 时限:x86 实测 1.3 秒的二十多倍。生产那台没量过,先放宽;它挂住也只占一个位子半分钟。
    const TUNED: Self = Self {
        memory: 320 * 1024 * 1024,
        run: Duration::from_secs(30),
    };
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Ran {
    Map(Vec<u8>),
    /// 图解不开或太大。
    Unfit,
    /// 没算成,原因已进日志。
    Failed,
}

#[derive(Clone)]
pub(super) struct Engine {
    program: PathBuf,
    model: PathBuf,
    bounds: Bounds,
}

/// 子进程说完了的话。
struct Said {
    status: ExitStatus,
    map: Vec<u8>,
    complaint: String,
}

impl Engine {
    /// 程序或模型不在就是 `None`。
    pub(super) fn from_env() -> Option<Self> {
        let path = |name: &str, default: &str| {
            std::env::var_os(name).map_or_else(
                || PathBuf::from(default),
                PathBuf::from,
            )
        };
        let program =
            path("DEPTH_PROGRAM", DEFAULT_PROGRAM);
        let model = path("DEPTH_MODEL", DEFAULT_MODEL);
        if program.is_file() && model.is_file() {
            tracing::info!(
                ?program,
                ?model,
                "封面远近图可以现算"
            );
            return Some(Self::new(
                program,
                model,
                Bounds::TUNED,
            ));
        }
        tracing::warn!(
            ?program,
            ?model,
            "程序或模型不在,封面远近图只交付已经存着的"
        );
        None
    }

    pub(super) fn new(
        program: PathBuf,
        model: PathBuf,
        bounds: Bounds,
    ) -> Self {
        Self {
            program,
            model,
            bounds,
        }
    }

    /// 算一张。`slot` 由看着子进程的那个任务拿着,到它收完尸才放:
    /// 调用方中途走了,下一个也要等这个死透才起。
    pub(super) async fn run(
        &self,
        picture: Vec<u8>,
        slot: OwnedSemaphorePermit,
    ) -> Ran {
        let abandoned = CancellationToken::new();
        let _on_drop = abandoned.clone().drop_guard();
        let engine = self.clone();
        tokio::spawn(async move {
            let ran =
                engine.supervise(picture, abandoned).await;
            drop(slot);
            ran
        })
        .await
        .unwrap_or(Ran::Failed)
    }

    async fn supervise(
        &self,
        picture: Vec<u8>,
        abandoned: CancellationToken,
    ) -> Ran {
        let mut child = match self.spawn() {
            Ok(child) => child,
            Err(err) => {
                tracing::error!(%err, "起不了算远近图的程序");
                return Ran::Failed;
            }
        };
        match self
            .hear_out(&mut child, picture, abandoned)
            .await
        {
            Ok(said) => judge(said),
            Err(why) => {
                put_down(&mut child, &why).await;
                Ran::Failed
            }
        }
    }

    /// 听它说完。超时、没人等了都算没说完,子进程留给调用方杀。
    async fn hear_out(
        &self,
        child: &mut Child,
        picture: Vec<u8>,
        abandoned: CancellationToken,
    ) -> io::Result<Said> {
        tokio::select! {
            said = confined(child, self.bounds.memory, picture) => said,
            () = tokio::time::sleep(self.bounds.run) => Err(io::Error::other("超时")),
            () = abandoned.cancelled() => Err(io::Error::other("没人等了")),
        }
    }

    /// 环境清空再给:它解的是外面来的图,不该看见数据库与对象存储的凭据。
    fn spawn(&self) -> io::Result<Child> {
        let path: Option<(&str, OsString)> =
            std::env::var_os("PATH").map(|v| ("PATH", v));
        Command::new(&self.program)
            .arg(&self.model)
            .env_clear()
            .envs(path)
            .envs(FRUGAL_MALLOC)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
    }
}

/// 杀掉并收尸。
async fn put_down(child: &mut Child, why: &io::Error) {
    tracing::warn!(%why, "算远近图没算完,杀掉");
    if let Err(err) = child.kill().await {
        tracing::error!(%err, "杀不掉算远近图的程序");
    }
}

/// 先设好上限再喂图:它要读完 stdin 才开始干活。上限设不上就不让它干。
async fn confined(
    child: &mut Child,
    memory: u64,
    picture: Vec<u8>,
) -> io::Result<Said> {
    confine(child, memory)?;
    converse(child, picture).await
}

fn confine(child: &Child, memory: u64) -> io::Result<()> {
    let pid = child
        .id()
        .and_then(|id| i32::try_from(id).ok())
        .and_then(Pid::from_raw)
        .ok_or_else(|| io::Error::other("已经退出"))?;
    let limit = Rlimit {
        current: Some(memory),
        maximum: Some(memory),
    };
    prlimit(Some(pid), Resource::Data, limit)?;
    // 服务进程自己已经更低时不动:往回调要特权,会失败
    if getpriority_process(Some(pid))? < NICENESS {
        setpriority_process(Some(pid), NICENESS)?;
    }
    std::fs::write(
        format!(
            "/proc/{}/oom_score_adj",
            pid.as_raw_nonzero()
        ),
        OOM_SCORE_ADJ,
    )
}

/// 三根管子同时伺候:只顾一根,另一根写满了就互相等死。
async fn converse(
    child: &mut Child,
    picture: Vec<u8>,
) -> io::Result<Said> {
    let mut stdin =
        child.stdin.take().expect("stdin 刚设成 piped");
    let stdout =
        child.stdout.take().expect("stdout 刚设成 piped");
    let stderr =
        child.stderr.take().expect("stderr 刚设成 piped");
    let feed = async move {
        // 没读完就退了也会写失败,那由退出码说清
        let _ = stdin.write_all(&picture).await;
        drop(stdin);
    };
    let ((), map, complaint) = tokio::join!(
        feed,
        head(stdout, MAX_MAP as u64 + 1),
        complaint(stderr)
    );
    Ok(Said {
        map: map?,
        complaint: complaint?,
        status: child.wait().await?,
    })
}

/// 开头 `limit` 字节。读够就关上这头,对方再写会出错退出。
async fn head(
    pipe: impl AsyncRead + Unpin,
    limit: u64,
) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    pipe.take(limit).read_to_end(&mut bytes).await?;
    Ok(bytes)
}

/// 留下开头一截,其余读掉扔了:不读的话,话多的子进程会卡在写 stderr 上。
async fn complaint(
    mut pipe: impl AsyncRead + Unpin,
) -> io::Result<String> {
    let bytes = head(&mut pipe, MAX_COMPLAINT).await?;
    tokio::io::copy(&mut pipe, &mut tokio::io::sink())
        .await?;
    Ok(String::from_utf8_lossy(&bytes).trim().to_owned())
}

fn judge(said: Said) -> Ran {
    let Said {
        status,
        map,
        complaint,
    } = said;
    if status.code() == Some(UNFIT_PICTURE) {
        tracing::info!(%complaint, "这张封面算不了远近图");
        return Ran::Unfit;
    }
    // 存进去就一直用它,所以不只信退出码
    let sound = status.success()
        && map.starts_with(PNG_MAGIC)
        && map.len() <= MAX_MAP;
    if !sound {
        tracing::error!(%status, bytes = map.len(), %complaint, "算远近图的程序出错");
        return Ran::Failed;
    }
    Ran::Map(map)
}
