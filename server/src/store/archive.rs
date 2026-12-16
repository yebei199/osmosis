//! 存进对象存储的曲目:桶里有什么、什么时候该删(#126)。
//!
//! 红心归档在平台授权变化后可能无法重新获取，清理必须检查所有账号。
//! 字节在桶里,这里只记账 —— 对象的增删由 `routes::play::archive` 编排,
//! 这一层不认识 S3。

use sqlx::PgConnection;

use crate::error::AppError;
use crate::store::liked;

/// 一个存进桶里的对象。
#[derive(Debug, Clone, PartialEq, Eq, sqlx::FromRow)]
pub struct StoredTrack {
    pub platform: String,
    pub track_id: String,
    /// 向音源要的档位,键的一部分。
    pub quality: String,
    pub object_key: String,
    pub format: String,
    pub bit_rate: i32,
    pub bytes: i64,
    /// 音源实际给的档位(#147)。
    pub tier: String,
    pub bits_per_sample: Option<i32>,
    pub sample_rate: Option<i32>,
}

/// [`StoredTrack`] 的列,几条 SELECT 共用。
const COLUMNS: &str = "platform, track_id, quality, object_key, format, bit_rate, bytes,
     tier, bits_per_sample, sample_rate";

/// 按「曲目 + 档位」找那一行。
pub async fn find(
    conn: &mut PgConnection,
    platform: &str,
    track_id: &str,
    quality: &str,
) -> Result<Option<StoredTrack>, AppError> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM stored_tracks
         WHERE platform = $1 AND track_id = $2 AND quality = $3"
    )))
    .bind(platform)
    .bind(track_id)
    .bind(quality)
    .fetch_optional(conn)
    .await?)
}

/// 把「最后一次播放」拨到现在。返回这首存没存过 —— 存过就不必再下载一遍。
///
/// 播放与取消红心都走这里:取消红心那一刻起重新数保留期,而不是按很久以前那次
/// 播放算、当场就删。
pub async fn touch(
    conn: &mut PgConnection,
    platform: &str,
    track_id: &str,
    quality: &str,
) -> Result<bool, AppError> {
    let done = sqlx::query(
        "UPDATE stored_tracks SET last_played_at = now()
         WHERE platform = $1 AND track_id = $2 AND quality = $3",
    )
    .bind(platform)
    .bind(track_id)
    .bind(quality)
    .execute(conn)
    .await?;

    Ok(done.rows_affected() > 0)
}

/// 对象进了桶之后记一笔。已有同一行就覆盖 —— 那是对象被重新存过一次。
pub async fn record(
    conn: &mut PgConnection,
    track: &StoredTrack,
) -> Result<(), AppError> {
    sqlx::query(
        "INSERT INTO stored_tracks
             (platform, track_id, quality, object_key, format, bit_rate, bytes,
              tier, bits_per_sample, sample_rate)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)
         ON CONFLICT (platform, track_id, quality) DO UPDATE SET
             object_key = EXCLUDED.object_key,
             format = EXCLUDED.format,
             bit_rate = EXCLUDED.bit_rate,
             bytes = EXCLUDED.bytes,
             tier = EXCLUDED.tier,
             bits_per_sample = EXCLUDED.bits_per_sample,
             sample_rate = EXCLUDED.sample_rate,
             stored_at = now(),
             last_played_at = now()",
    )
    .bind(&track.platform)
    .bind(&track.track_id)
    .bind(&track.quality)
    .bind(&track.object_key)
    .bind(&track.format)
    .bind(track.bit_rate)
    .bind(track.bytes)
    .bind(&track.tier)
    .bind(track.bits_per_sample)
    .bind(track.sample_rate)
    .execute(conn)
    .await?;

    Ok(())
}

/// 删掉那一行,不问条件。对象已经不在桶里时用 —— 留着它,这首就永远不会重新存。
pub async fn forget(
    conn: &mut PgConnection,
    track: &StoredTrack,
) -> Result<(), AppError> {
    sqlx::query(
        "DELETE FROM stored_tracks
         WHERE platform = $1 AND track_id = $2 AND quality = $3",
    )
    .bind(&track.platform)
    .bind(&track.track_id)
    .bind(&track.quality)
    .execute(conn)
    .await?;

    Ok(())
}

/// 「过期」的判定,[`expired`] 与 [`forget_if_expired`] 共用同一句 ——
/// 两处各写一遍的话,挑出来的与真删的迟早是两拨。
///
/// 规则见 ADR 0037。不是按 `$1` 那一档要来的(#147 之前的 320k)一律过期。其余的:
/// 红心永久留着，其他的最后一次播放早于北京时间今天零点就过期。
fn expired_sql() -> String {
    format!(
        "(quality <> $1 OR (
             NOT {liked}
             AND last_played_at < date_trunc(
                 'day', now() AT TIME ZONE 'Asia/Shanghai'
             ) AT TIME ZONE 'Asia/Shanghai'
         ))",
        liked = liked::any_account_sql("stored_tracks"),
    )
}

/// 该删的那些,判定见 [`expired_sql`]。
pub async fn expired(
    conn: &mut PgConnection,
    quality: &str,
) -> Result<Vec<StoredTrack>, AppError> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM stored_tracks WHERE {}",
        expired_sql()
    )))
    .bind(quality)
    .fetch_all(conn)
    .await?)
}

/// 桶里这首的那一份,但别的账号红心了它就不算 —— 那是别人永久留着的。
/// `account_id` 自己的红心不拦:屏蔽了它的人红心还留着(只是藏起来),音频照删。
pub async fn copy_unliked_by_others(
    conn: &mut PgConnection,
    account_id: i64,
    platform: &str,
    track_id: &str,
    quality: &str,
) -> Result<Option<StoredTrack>, AppError> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM stored_tracks
         WHERE platform = $1 AND track_id = $2 AND quality = $3
           AND NOT EXISTS (
               SELECT 1 FROM local_playlist_tracks lt
               JOIN local_playlists lp ON lp.id = lt.playlist_id
               WHERE lp.system = '{liked}' AND lp.account_id <> $4
                 AND lt.platform = $1 AND lt.track_id = $2
           )",
        liked = liked::SYSTEM,
    )))
    .bind(platform)
    .bind(track_id)
    .bind(quality)
    .bind(account_id)
    .fetch_optional(conn)
    .await?)
}

/// 对象删掉之后删那一行 —— **再判一次**过期。
///
/// 再次收藏的曲目不能按旧状态删账。
pub async fn forget_if_expired(
    conn: &mut PgConnection,
    track: &StoredTrack,
    quality: &str,
) -> Result<(), AppError> {
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "DELETE FROM stored_tracks
         WHERE platform = $2 AND track_id = $3 AND quality = $4 AND {}",
        expired_sql()
    )))
    .bind(quality)
    .bind(&track.platform)
    .bind(&track.track_id)
    .bind(&track.quality)
    .execute(conn)
    .await?;

    Ok(())
}

/// 空间不足时只淘汰无人收藏的归档，最久未播的先让位。
pub async fn unliked(
    conn: &mut PgConnection,
) -> Result<Vec<StoredTrack>, AppError> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM stored_tracks WHERE NOT {}
         ORDER BY last_played_at, track_id",
        liked::any_account_sql("stored_tracks")
    )))
    .fetch_all(conn)
    .await?)
}

/// 桶里一共占了多少字节,不分档位 —— 空间上限管的是整个桶。
pub async fn total_bytes(
    conn: &mut PgConnection,
) -> Result<i64, AppError> {
    Ok(sqlx::query_scalar(
        "SELECT coalesce(sum(bytes), 0)::bigint FROM stored_tracks",
    )
    .fetch_one(conn)
    .await?)
}

/// 按 `quality` 那一档存了几首、占多少字节。
pub async fn usage(
    conn: &mut PgConnection,
    quality: &str,
) -> Result<(i64, i64), AppError> {
    Ok(sqlx::query_as(
        "SELECT count(*), coalesce(sum(bytes), 0)::bigint
         FROM stored_tracks WHERE quality = $1",
    )
    .bind(quality)
    .fetch_one(conn)
    .await?)
}

/// 桶里一共存了几首、占多少字节,不分档位。
pub async fn count(
    conn: &mut PgConnection,
) -> Result<(i64, i64), AppError> {
    Ok(sqlx::query_as(
        "SELECT count(*), coalesce(sum(bytes), 0)::bigint FROM stored_tracks",
    )
    .fetch_one(conn)
    .await?)
}
