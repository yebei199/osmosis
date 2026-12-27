//! 预取:把该存的曲目存进桶(要无损,给不出存最高可得,#152),不等谁去播它(#147)。
//!
//! 队列在 Postgres(`server::store::prefetch`),这里是入队的入口与后台 worker。
//! 只有红心入队。点红心、首次导入、启动补存和发现归档缺失时排队。
//!
//! 每个音源一组 worker、一个限速器:worker 数管同时下几首(边下边传,每首只占
//! 路上那几块的内存,但与正在播放的那首抢出口带宽),限速器管多久问一次音源。
//! 问得慢是有意的:网易云会随机回「网络环境存在风险」,歌靠提前存,不靠问得快。

use std::num::NonZeroU32;
use std::sync::Arc;
use std::time::Duration;

use governor::{
    DefaultDirectRateLimiter, Quota, RateLimiter,
};
use tokio_util::sync::CancellationToken;

use server::store::account;
use server::store::playlist::TrackRef;
use server::store::prefetch::{self, Job, Unfinished};

use crate::AppState;
use crate::routes::play::archive::{self, NETEASE, Stored};

#[cfg(test)]
mod tests;

/// 领走一个任务后多久没办完算领的人死了,别人可以再领。一首无损几十 MB,
/// 十分钟足够下完;过了还没完多半是进程没了。
const LEASE: Duration = Duration::from_secs(600);

/// 失败后的退避单位:第 n 次失败等 n 个它。
const BACKOFF: Duration = Duration::from_secs(600);

/// 领过几次还失败就记 failed,等下一次入队再试。
const MAX_ATTEMPTS: i32 = 5;

/// 没任务时隔多久再看一眼。入队不叫醒 worker,最多晚这么久开工。
const IDLE: Duration = Duration::from_secs(30);

/// worker 的上限:每个音源几个 worker、多久问一次。
#[derive(Debug, Clone, Copy)]
pub(crate) struct Limits {
    pub(crate) workers: usize,
    /// 两次问音源之间至少隔多久。
    pub(crate) interval: Duration,
}

impl Limits {
    /// 三分钟一次,差不多一首歌的长度,一个 worker 足够。
    pub(crate) const DEFAULT: Self = Self {
        workers: 1,
        interval: Duration::from_secs(180),
    };

    /// 由环境变量 `PREFETCH_WORKERS`、`PREFETCH_NETEASE_INTERVAL_SECS` 覆盖默认值。
    /// 写成零或不是数的,用默认值并记一行。
    pub(crate) fn from_env() -> Self {
        let workers = env_number("PREFETCH_WORKERS")
            .and_then(|n| usize::try_from(n.get()).ok())
            .unwrap_or(Self::DEFAULT.workers);
        let interval =
            env_number("PREFETCH_NETEASE_INTERVAL_SECS")
                .map_or(Self::DEFAULT.interval, |secs| {
                    Duration::from_secs(secs.get().into())
                });
        Self { workers, interval }
    }
}

fn env_number(name: &str) -> Option<NonZeroU32> {
    let raw = std::env::var(name).ok()?;
    let parsed = raw.trim().parse().ok();
    if parsed.is_none() {
        tracing::warn!(name, raw, "不是正整数,用默认值");
    }
    parsed
}

/// 以这个账号的凭据把这些曲目排进队列。没配对象存储就什么都不做。
///
/// 归档失败不影响收藏和播放。
pub(crate) async fn enqueue(
    state: &AppState,
    account_id: i64,
    tracks: &[TrackRef],
) {
    if state.archive.is_none() || tracks.is_empty() {
        return;
    }
    let queued = match state.pool.acquire().await {
        Ok(mut conn) => prefetch::enqueue(
            &mut conn,
            account_id,
            tracks,
            &archive::quality(),
        )
        .await
        .map_err(|err| format!("{err:?}")),
        Err(err) => Err(err.to_string()),
    };
    match queued {
        Ok(0) => {}
        Ok(queued) => {
            tracing::info!(queued, "排进预取队列")
        }
        Err(err) => {
            tracing::warn!(%err, "排不进预取队列")
        }
    }
}

/// 红心点播时上游当场说没有音源:记下来,之后不再问(见 `play`)。记不上只写日志,
/// 下次点播再问一遍上游。
pub(crate) async fn mark_no_source(
    state: &AppState,
    account_id: i64,
    track: &TrackRef,
) {
    let marked = match state.pool.acquire().await {
        Ok(mut conn) => prefetch::mark_no_source(
            &mut conn, account_id, track,
        )
        .await
        .map_err(|err| format!("{err:?}")),
        Err(err) => Err(err.to_string()),
    };
    if let Err(err) = marked {
        tracing::warn!(track_id = %track.track_id, %err, "记不上暂无音源");
    }
}

/// 起 worker,并把「我的喜欢」排一遍(首次上线时就是全部存量)。没配对象存储就不起。
pub(crate) fn spawn(
    state: &AppState,
    limits: Limits,
    stop: &CancellationToken,
) {
    if state.archive.is_none() {
        return;
    }
    let seed = state.clone();
    tokio::spawn(async move {
        let queued = match seed.pool.acquire().await {
            Ok(mut conn) => prefetch::enqueue_all_liked(
                &mut conn,
                &archive::quality(),
            )
            .await
            .map_err(|err| format!("{err:?}")),
            Err(err) => Err(err.to_string()),
        };
        match queued {
            Ok(queued) => tracing::info!(
                queued,
                "红心的曲目排进预取队列"
            ),
            Err(err) => {
                tracing::warn!(%err, "红心排不进预取队列")
            }
        }
    });

    tracing::info!(
        workers = limits.workers,
        interval_secs = limits.interval.as_secs(),
        "预取 worker 起来了"
    );
    let limiter: Arc<DefaultDirectRateLimiter> =
        Arc::new(RateLimiter::direct(
            Quota::with_period(limits.interval)
                .expect("间隔不为零"),
        ));
    for _ in 0..limits.workers {
        let state = state.clone();
        let limiter = limiter.clone();
        let stop = stop.clone();
        tokio::spawn(async move {
            work(&state, NETEASE, &limiter, &stop).await;
        });
    }
}

/// 一个 worker:领一个办一个,没有就歇一会儿。`stop` 一到就不再领,歇着的立刻
/// 醒来;办到一半的随之放弃,租约到期别人会再领。
///
/// 滚动部署时旧进程还要活几十秒,它接着领就会按旧规则办掉新进程刚排上的任务
/// (#152:31 首被旧代码判成 no_lossless)。
pub(crate) async fn work(
    state: &AppState,
    platform: &str,
    limiter: &DefaultDirectRateLimiter,
    stop: &CancellationToken,
) {
    while let Some(busy) = stop
        .run_until_cancelled(step(state, platform, limiter))
        .await
    {
        if !busy
            && stop
                .run_until_cancelled(tokio::time::sleep(
                    IDLE,
                ))
                .await
                .is_none()
        {
            return;
        }
    }
}

/// 领一个任务办掉。没领到(或领的时候出错)返回 `false`,调用方歇一会儿。
async fn step(
    state: &AppState,
    platform: &str,
    limiter: &DefaultDirectRateLimiter,
) -> bool {
    let claimed = match state.pool.acquire().await {
        Ok(mut conn) => {
            prefetch::claim(&mut conn, platform, LEASE)
                .await
                .map_err(|err| format!("{err:?}"))
        }
        Err(err) => Err(err.to_string()),
    };
    match claimed {
        Ok(Some(job)) => {
            limiter.until_ready().await;
            run(state, &job).await;
            true
        }
        Ok(None) => false,
        Err(err) => {
            tracing::warn!(%err, "领不了预取任务");
            false
        }
    }
}

/// 旧版任务和等待期间被取消的红心都可能没有收藏者。取源前重新选凭据，
/// 账号已取消收藏时不能再用它下载别人的歌。
async fn collector(
    state: &AppState,
    job: &Job,
) -> Result<Option<account::Account>, server::error::AppError>
{
    let mut conn = state.pool.acquire().await?;
    let Some(id) = server::store::liked::collector(
        &mut conn,
        job.account_id,
        &job.platform,
        &job.track_id,
    )
    .await?
    else {
        return Ok(None);
    };
    if !crate::routes::library::blocks::hits(
        &mut conn,
        id,
        &[job.track()],
    )
    .await?
    .is_empty()
    {
        return Ok(None);
    }
    account::find(&mut conn, id).await
}

/// 办一个已经领到的任务:存,再按结果删行、记原因或退避。
pub(crate) async fn run(state: &AppState, job: &Job) {
    let outcome = match collector(state, job).await {
        Ok(None) => Ok(Stored::Already),
        Ok(Some(account)) => {
            archive::store_track(
                state,
                &account,
                &job.track(),
            )
            .await
        }
        Err(err) => Err(format!("{err:?}")),
    };

    let settled = match state.pool.acquire().await {
        Ok(mut conn) => match &outcome {
            Ok(Stored::Now | Stored::Already) => {
                prefetch::finish(&mut conn, job).await
            }
            Ok(Stored::NoLossless) => {
                prefetch::settle(
                    &mut conn,
                    job,
                    Unfinished::NoLossless,
                )
                .await
            }
            Ok(Stored::NoSource) => {
                tracing::info!(
                    track_id = %job.track_id,
                    "平台没有音源,明天再问"
                );
                prefetch::mark_no_source(
                    &mut conn,
                    job.account_id,
                    &job.track(),
                )
                .await
            }
            Ok(Stored::OverCap) => {
                prefetch::settle(
                    &mut conn,
                    job,
                    Unfinished::OverCap,
                )
                .await
            }
            Err(err) => {
                tracing::warn!(
                    track_id = %job.track_id,
                    attempts = job.attempts,
                    %err,
                    "预取失败,退避后再试"
                );
                prefetch::retry_later(
                    &mut conn,
                    job,
                    BACKOFF,
                    MAX_ATTEMPTS,
                )
                .await
            }
        }
        .map_err(|err| format!("{err:?}")),
        Err(err) => Err(err.to_string()),
    };
    // 记不上的话租约到期会再领一次,最多重办一遍
    if let Err(err) = settled {
        tracing::warn!(track_id = %job.track_id, %err, "预取任务的结果记不上");
    }
}
