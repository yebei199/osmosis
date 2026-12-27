//! 预取队列:该以无损存进桶的曲目排在这里,等后台 worker 去取(#147)。
//!
//! 一首一行,主键是 `(平台, 曲目)`,重复入队只会撞在主键上(见迁移 0013)。
//! 取完就删行;留下的行要么在排队,要么是没办成的(只给试听、超出上限、
//! 重试用尽),等下一次入队再试。平台没有音源的标成 `no_source`,不等入队,
//! 自己隔 [`NO_SOURCE_RETRY`] 再问一次,标记留到哪次取到为止。worker 的编排在 `routes::play::prefetch`。

use std::collections::HashSet;
use std::time::Duration;

use sqlx::PgConnection;

use crate::error::AppError;
use crate::store::liked;
use crate::store::playlist::TrackRef;

/// 平台没有音源的那些隔多久再问一次(用户 2026-12-27 定:一天一次)。
pub const NO_SOURCE_RETRY: Duration =
    Duration::from_secs(24 * 60 * 60);

/// 一个被领走的任务。
#[derive(Debug, Clone, PartialEq, Eq, sqlx::FromRow)]
pub struct Job {
    pub platform: String,
    pub track_id: String,
    /// 以谁的音源凭据去取。
    pub account_id: i64,
    /// 连这一次在内领过几次。
    pub attempts: i32,
}

impl Job {
    pub fn track(&self) -> TrackRef {
        TrackRef {
            platform: self.platform.clone(),
            track_id: self.track_id.clone(),
        }
    }
}

/// 没办成的那几种,各自是 `state` 列的一个取值。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unfinished {
    /// 音源只给试听片段。给得出整首的不论档位都存了(#152),不落在这里。
    NoLossless,
    /// 超出空间上限,没存。
    OverCap,
}

impl Unfinished {
    fn state(self) -> &'static str {
        match self {
            Self::NoLossless => "no_lossless",
            Self::OverCap => "over_cap",
        }
    }
}

/// 入队的共同尾巴:已在排队的不动(包括正被领着的),没办成的重新排上。
/// `no_source` 有自己的重试钟点,入队与重启都不清标记、不提前。
const REQUEUE: &str =
    "ON CONFLICT (platform, track_id) DO UPDATE
     SET state = 'queued', attempts = 0, run_after = now()
     WHERE prefetch_jobs.state NOT IN ('queued', 'no_source')";

/// 已经按 `$1` 那一档存进桶、且存的是无损的不必入队。存的是非无损的
/// (音源当时给不出无损)照样入队,之后给得出无损时换掉它(#152)。
const NOT_STORED: &str = "NOT EXISTS (
         SELECT 1 FROM stored_tracks s
         WHERE s.platform = t.platform AND s.track_id = t.track_id
           AND s.quality = $1 AND s.tier IN ('lossless', 'hi_res')
     )";

/// 以这个账号的凭据把这些曲目排上。返回新排上(或重新排上)的条数。
pub async fn enqueue(
    conn: &mut PgConnection,
    account_id: i64,
    tracks: &[TrackRef],
    quality: &str,
) -> Result<u64, AppError> {
    let (platforms, ids): (Vec<&str>, Vec<&str>) = tracks
        .iter()
        .map(|track| {
            (
                track.platform.as_str(),
                track.track_id.as_str(),
            )
        })
        .unzip();

    Ok(sqlx::query(sqlx::AssertSqlSafe(format!(
        "INSERT INTO prefetch_jobs (platform, track_id, account_id)
         SELECT DISTINCT t.platform, t.track_id, $2::bigint
         FROM unnest($3::text[], $4::text[]) AS t (platform, track_id)
         WHERE {NOT_STORED}
         {REQUEUE}"
    )))
    .bind(quality)
    .bind(account_id)
    .bind(platforms)
    .bind(ids)
    .execute(conn)
    .await?
    .rows_affected())
}

/// 所有账号「我的喜欢」里的曲目都排上。启动时跑一次。普通歌单不排:
/// 不是红心的听过当天就清掉,预先存它们只是白下一遍。
///
/// 同一首几个账号都红心了,以其中 id 最小的那个账号的凭据去取。
pub async fn enqueue_all_liked(
    conn: &mut PgConnection,
    quality: &str,
) -> Result<u64, AppError> {
    // 启动时丢弃旧版为推荐列表、播放记录等留下的任务，包含已失败的条目。
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "DELETE FROM prefetch_jobs WHERE NOT {}",
        liked::any_account_sql("prefetch_jobs")
    )))
    .execute(&mut *conn)
    .await?;
    Ok(sqlx::query(sqlx::AssertSqlSafe(format!(
        "INSERT INTO prefetch_jobs (platform, track_id, account_id)
         SELECT DISTINCT ON (t.platform, t.track_id)
                t.platform, t.track_id, p.account_id
         FROM local_playlist_tracks t
         JOIN local_playlists p ON p.id = t.playlist_id
         WHERE p.system = $2 AND {NOT_STORED}
         ORDER BY t.platform, t.track_id, p.account_id
         {REQUEUE}"
    )))
    .bind(quality)
    .bind(liked::SYSTEM)
    .execute(conn)
    .await?
    .rows_affected())
}

/// 领这个音源的一个到点的任务,并把它推到 `lease` 之后 —— 领的人半路死掉,
/// 租约一过别人能再领。没有到点的就是 `None`。
///
/// 按音源领:每个音源有自己的 worker 与限速。`SKIP LOCKED`:几个 worker 同时
/// 来领,各拿各的,不排队等同一行。
///
/// 按入队顺序领取，推荐列表不参与归档。到点重问的 `no_source` 排在新任务后面，
/// 领走时标记不动。
pub async fn claim(
    conn: &mut PgConnection,
    platform: &str,
    lease: Duration,
) -> Result<Option<Job>, AppError> {
    Ok(sqlx::query_as(
        "UPDATE prefetch_jobs
         SET run_after = now() + $1::bigint * interval '1 second',
             attempts = attempts + 1
         WHERE (platform, track_id) = (
             SELECT platform, track_id FROM prefetch_jobs
             WHERE platform = $2 AND state IN ('queued', 'no_source')
               AND run_after <= now()
             ORDER BY state = 'no_source', enqueued_at, track_id
             LIMIT 1
             FOR UPDATE SKIP LOCKED
         )
         RETURNING platform, track_id, account_id, attempts",
    )
    .bind(seconds(lease))
    .bind(platform)
    .fetch_optional(conn)
    .await?)
}

/// 这首不必再取了(屏蔽):不管排着还是领着,行删掉。
pub async fn cancel(
    conn: &mut PgConnection,
    track: &TrackRef,
) -> Result<(), AppError> {
    sqlx::query(
        "DELETE FROM prefetch_jobs
         WHERE platform = $1 AND track_id = $2",
    )
    .bind(&track.platform)
    .bind(&track.track_id)
    .execute(conn)
    .await?;

    Ok(())
}

/// 办成了:删掉这一行。
pub async fn finish(
    conn: &mut PgConnection,
    job: &Job,
) -> Result<(), AppError> {
    sqlx::query(
        "DELETE FROM prefetch_jobs
         WHERE platform = $1 AND track_id = $2",
    )
    .bind(&job.platform)
    .bind(&job.track_id)
    .execute(conn)
    .await?;

    Ok(())
}

/// 没办成、也不必重试:记下原因,留着给统计数,等下一次入队。
pub async fn settle(
    conn: &mut PgConnection,
    job: &Job,
    why: Unfinished,
) -> Result<(), AppError> {
    sqlx::query(
        "UPDATE prefetch_jobs SET state = $3
         WHERE platform = $1 AND track_id = $2",
    )
    .bind(&job.platform)
    .bind(&job.track_id)
    .bind(why.state())
    .execute(conn)
    .await?;

    Ok(())
}

/// 平台明说没有这首的音源:标成 `no_source`,隔 [`NO_SOURCE_RETRY`] 再问。
/// 没排过队的(点播时当场遇到)补一行。
pub async fn mark_no_source(
    conn: &mut PgConnection,
    account_id: i64,
    track: &TrackRef,
) -> Result<(), AppError> {
    sqlx::query(
        "INSERT INTO prefetch_jobs
             (platform, track_id, account_id, state, run_after)
         VALUES ($1, $2, $3, 'no_source',
                 now() + $4::bigint * interval '1 second')
         ON CONFLICT (platform, track_id) DO UPDATE
         SET state = excluded.state, run_after = excluded.run_after",
    )
    .bind(&track.platform)
    .bind(&track.track_id)
    .bind(account_id)
    .bind(seconds(NO_SOURCE_RETRY))
    .execute(conn)
    .await?;

    Ok(())
}

/// 这个账号「暂无音源」的那几首:红心、没有归档、平台明说没有音源。
pub async fn no_source_of(
    conn: &mut PgConnection,
    account_id: i64,
) -> Result<HashSet<TrackRef>, AppError> {
    let rows: Vec<(String, String)> =
        sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT j.platform, j.track_id
             FROM prefetch_jobs j
             WHERE j.state = 'no_source' AND {}
               AND NOT EXISTS (
                   SELECT 1 FROM stored_tracks s
                   WHERE s.platform = j.platform
                     AND s.track_id = j.track_id
               )",
            liked::liked_by_sql("$1", "j")
        )))
        .bind(account_id)
        .fetch_all(conn)
        .await?;

    Ok(rows
        .into_iter()
        .map(|(platform, track_id)| TrackRef {
            platform,
            track_id,
        })
        .collect())
}

/// 这一次失败了:领过 `max_attempts` 次的记 failed,否则退避
/// `backoff × 次数` 之后再领。`no_source` 的重试没问成(断网、风控)时标记留着,
/// 照旧隔 [`NO_SOURCE_RETRY`] 再来。
pub async fn retry_later(
    conn: &mut PgConnection,
    job: &Job,
    backoff: Duration,
    max_attempts: i32,
) -> Result<(), AppError> {
    sqlx::query(
        "UPDATE prefetch_jobs
         SET state = CASE WHEN state = 'no_source' THEN state
                          WHEN attempts >= $3 THEN 'failed'
                          ELSE 'queued' END,
             run_after = now() + interval '1 second' * CASE
                 WHEN state = 'no_source' THEN $5::bigint
                 ELSE $4::bigint * attempts END
         WHERE platform = $1 AND track_id = $2",
    )
    .bind(&job.platform)
    .bind(&job.track_id)
    .bind(max_attempts)
    .bind(seconds(backoff))
    .bind(seconds(NO_SOURCE_RETRY))
    .execute(conn)
    .await?;

    Ok(())
}

/// 各个状态各有几条,如 `[("queued", 12), ("over_cap", 3)]`。
pub async fn counts(
    conn: &mut PgConnection,
) -> Result<Vec<(String, i64)>, AppError> {
    Ok(sqlx::query_as(
        "SELECT state, count(*) FROM prefetch_jobs
         GROUP BY state ORDER BY state",
    )
    .fetch_all(conn)
    .await?)
}

fn seconds(duration: Duration) -> i64 {
    i64::try_from(duration.as_secs()).unwrap_or(i64::MAX)
}
