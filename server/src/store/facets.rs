//! 歌单视图的分组与筛选要的聚合(#160):听过几次、赞踩、喜爱度、跳过率、歌词标记、标签。
//!
//! 全部查询时从原始表聚合,不存统计表 —— 与 `history` 同一条规矩,口径想改就改。
//!
//! **跳过**的口径是 #157 定的、也告诉过用户的那一条:前 30 秒内切走(见
//! [`SKIP_WITHIN_MS`])。没记下听了多久的播放(进程被杀、老客户端)不进分母;
//! 一次都没记下时跳过率是 `None`。
//!
//! **喜爱度**(ADR 0042)的公式在 [`crate::score`];这里只把每首歌记下了听多久的
//! 那几次播放按列取成数组、数出连着切掉的一串有几首([`heard_ctes`]),交给它在
//! Rust 里算 —— 公式只有一份、能单测,SQL 里不再抄一遍。还在放的那一次此刻只有检查点的
//! 累计,暂时读成没听完,放完补记后自己改正;进程被杀的那一次停在最后一个检查点,接受。
//!
//! 洗牌权重(ADR 0051)也从同几列来,公式在 [`crate::shuffle`]。

use std::collections::HashMap;

use contract::{LyricKindDto, TrackDto, TrackFacetsDto};
use sqlx::PgConnection;

use crate::error::AppError;
use crate::score::{
    self, CUT_BEFORE, Listen, RUN_GAP_MINUTES,
};
use crate::shuffle;
use crate::store::playlist::TrackRef;
use crate::store::{liked, prefetch};

/// `$2`、`$3` 两列(平台、曲目 id)里不重复的那些曲目。
const ASKED_LIST: &str = "SELECT DISTINCT platform, track_id
     FROM unnest($2::text[], $3::text[]) AS a (platform, track_id)";

/// 一串 CTE,最后的 `heard` 是 `asked` 里每首歌算喜爱度要的四列:听了多久、时长、
/// 离现在几天、这一串切掉几首。要求 `$1` 是账号、前面已有 `asked`。
///
/// 串要在整个账号的播放上数,之后才能按 `asked` 过滤;耗时随账号的播放总数涨。
/// 没记下听了多久、时长不明的播放不进来,所以既不参与也不打断。
fn heard_ctes() -> String {
    format!(
        "marked AS (
             SELECT id, platform, track_id, listened_ms, duration_ms, played_at,
                    listened_ms < duration_ms * {CUT_BEFORE} AS cut,
                    played_at - lag(played_at) OVER (ORDER BY id)
                        > make_interval(mins => {RUN_GAP_MINUTES}) AS apart
             FROM play_events
             WHERE account_id = $1 AND listened_ms >= 0 AND duration_ms > 0
         ),
         stretches AS (
             SELECT *,
                    count(*) FILTER (WHERE NOT cut OR apart)
                        OVER (ORDER BY id) AS stretch
             FROM marked
         ),
         listens AS (
             SELECT *,
                    CASE WHEN cut
                         THEN count(*) FILTER (WHERE cut)
                                  OVER (PARTITION BY stretch)
                         ELSE 1
                    END AS run
             FROM stretches
         ),
         heard AS (
             SELECT platform, track_id,
                    array_agg(listened_ms ORDER BY id) AS listened,
                    array_agg(duration_ms ORDER BY id) AS lengths,
                    array_agg(
                        extract(epoch FROM now() - played_at)::float8 / 86400
                        ORDER BY id
                    ) AS ages,
                    array_agg(run ORDER BY id) AS runs
             FROM listens
             JOIN asked USING (platform, track_id)
             GROUP BY platform, track_id
         )"
    )
}

/// [`heard_ctes`] 那四列读回来的样子。
#[derive(sqlx::FromRow)]
struct Listens {
    listened: Vec<i64>,
    lengths: Vec<i64>,
    ages: Vec<f64>,
    runs: Vec<i64>,
}

impl Listens {
    fn score(&self, verdict: Option<i16>) -> i16 {
        score::score(
            verdict,
            self.listened
                .iter()
                .zip(&self.lengths)
                .zip(&self.ages)
                .zip(&self.runs)
                .map(
                    |(
                        (
                            (&listened_ms, &duration_ms),
                            &age_days,
                        ),
                        &run,
                    )| {
                        Listen {
                            listened_ms,
                            duration_ms,
                            age_days,
                            run,
                        }
                    },
                ),
        )
    }

    /// 距上次听进去(没切掉,见 [`score::listen_value`])几天。
    fn heard_days(&self) -> Option<f64> {
        self.listened
            .iter()
            .zip(&self.lengths)
            .zip(&self.ages)
            .filter(|((listened, length), _)| {
                score::listen_value(**listened, **length)
                    .is_some_and(|value| value >= 0.0)
            })
            .map(|(_, age)| *age)
            .min_by(f64::total_cmp)
    }
}

/// 听不到这么久就切走,算一次跳过(#157 的口径,毫秒)。全仓只此一处;
/// `test/feedback-e2e.sh skip` 按同一个数断言。
pub const SKIP_WITHIN_MS: i64 = 30_000;

/// 给这批曲目填上这个账号的聚合。两条查询,与歌单多长无关。交回各首此刻的洗牌权重,
/// 次序与 `tracks` 对应。
///
/// 覆盖原有的 `facets`:它只从这里来,别处给的都是默认值。
pub async fn fill(
    conn: &mut PgConnection,
    account_id: i64,
    tracks: &mut [TrackDto],
) -> Result<Vec<f64>, AppError> {
    if tracks.is_empty() {
        return Ok(Vec::new());
    }
    let asked: Vec<TrackRef> =
        tracks.iter().map(TrackRef::of).collect();
    let (platforms, ids) = TrackRef::columns(&asked);

    let heard = heard_ctes();
    let rows: Vec<Row> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "WITH asked AS ({ASKED_LIST}),
         plays AS (
             SELECT pe.platform, pe.track_id,
                    count(*) AS plays,
                    count(*) FILTER (
                        WHERE pe.listened_ms IS NOT NULL AND pe.duration_ms > 0
                    ) AS measured,
                    count(*) FILTER (
                        WHERE pe.duration_ms > 0 AND pe.listened_ms < $4
                    ) AS skips
             FROM play_events pe
             JOIN asked USING (platform, track_id)
             WHERE pe.account_id = $1
             GROUP BY pe.platform, pe.track_id
         ),
         {heard},
         labels AS (
             SELECT tt.platform, tt.track_id,
                    array_agg(t.name ORDER BY t.id) AS tags
             FROM track_tags tt
             JOIN asked USING (platform, track_id)
             JOIN tags t ON t.id = tt.tag_id
             WHERE tt.account_id = $1
             GROUP BY tt.platform, tt.track_id
         )
         SELECT a.platform, a.track_id, d.lyric_kind,
                coalesce(p.plays, 0) AS plays,
                coalesce(p.measured, 0) AS measured,
                coalesce(p.skips, 0) AS skips,
                f.verdict,
                coalesce(l.tags, '{{}}') AS tags,
                coalesce(h.listened, '{{}}') AS listened,
                coalesce(h.lengths, '{{}}') AS lengths,
                coalesce(h.ages, '{{}}') AS ages,
                coalesce(h.runs, '{{}}') AS runs
         FROM asked a
         LEFT JOIN platform_tracks d USING (platform, track_id)
         LEFT JOIN plays p USING (platform, track_id)
         LEFT JOIN heard h USING (platform, track_id)
         LEFT JOIN labels l USING (platform, track_id)
         LEFT JOIN track_feedback f
           ON f.account_id = $1
          AND f.platform = a.platform AND f.track_id = a.track_id",
    )))
    .bind(account_id)
    .bind(platforms)
    .bind(ids)
    .bind(SKIP_WITHIN_MS)
    .fetch_all(&mut *conn)
    .await?;
    let no_source =
        prefetch::no_source_of(conn, account_id).await?;

    let found: HashMap<TrackRef, (TrackFacetsDto, f64)> =
        rows.into_iter()
            .map(|row| {
                let key = TrackRef {
                    platform: row.platform.clone(),
                    track_id: row.track_id.clone(),
                };
                let heard = row.listens.heard_days();
                let facets = row.into_facets();
                let weight =
                    shuffle::weight(facets.score, heard);
                (key, (facets, weight))
            })
            .collect();
    let mut weights = Vec::with_capacity(tracks.len());
    for (track, key) in tracks.iter_mut().zip(&asked) {
        // `asked` 里每首都有一行,查不到的分支走不到
        let (facets, weight) = found
            .get(key)
            .cloned()
            .unwrap_or_else(|| (Default::default(), 1.0));
        track.facets = facets;
        track.facets.no_source = no_source.contains(key);
        weights.push(weight);
    }
    Ok(weights)
}

/// 这批曲目此刻的洗牌权重,次序与 `tracks` 对应,重复的各给各的。一条查询。
pub async fn weights(
    conn: &mut PgConnection,
    account_id: i64,
    tracks: &[TrackRef],
) -> Result<Vec<f64>, AppError> {
    if tracks.is_empty() {
        return Ok(Vec::new());
    }
    let (platforms, ids) = TrackRef::columns(tracks);
    let rows: Vec<Scored> = sqlx::query_as(
        sqlx::AssertSqlSafe(scored_sql(ASKED_LIST)),
    )
    .bind(account_id)
    .bind(platforms)
    .bind(ids)
    .fetch_all(conn)
    .await?;
    let found: HashMap<TrackRef, f64> = rows
        .into_iter()
        .map(|row| {
            let weight = shuffle::weight(
                row.listens.score(row.verdict),
                row.listens.heard_days(),
            );
            let key = TrackRef {
                platform: row.platform,
                track_id: row.track_id,
            };
            (key, weight)
        })
        .collect();
    Ok(tracks
        .iter()
        .map(|track| {
            found.get(track).copied().unwrap_or(1.0)
        })
        .collect())
}

/// 这个账号喜爱度最高的至多 `limit` 首,高的在前;只要喜爱度为正的。电台补歌拿它们
/// 当心动模式的种子(ADR 0042)。
///
/// 候选只看红心与赞过、特别喜欢过的:修正碰不到 ±0.2,没表态的歌喜爱度为正也只是
/// 「一般」那一档里靠前,不该挤掉说过喜欢的。同分按曲目标识排,次序稳定。
pub async fn top_scored(
    conn: &mut PgConnection,
    account_id: i64,
    limit: usize,
) -> Result<Vec<TrackRef>, AppError> {
    let rows: Vec<Scored> =
        sqlx::query_as(sqlx::AssertSqlSafe(scored_sql(
            "SELECT lt.platform, lt.track_id
         FROM local_playlist_tracks lt
         JOIN local_playlists lp ON lp.id = lt.playlist_id
         WHERE lp.account_id = $1 AND lp.system = $2
         UNION
         SELECT platform, track_id
         FROM track_feedback
         WHERE account_id = $1 AND verdict > 0",
        )))
        .bind(account_id)
        .bind(liked::SYSTEM)
        .fetch_all(conn)
        .await?;

    let mut scored: Vec<(i16, TrackRef)> = rows
        .into_iter()
        .map(|row| {
            (
                row.listens.score(row.verdict),
                TrackRef {
                    platform: row.platform,
                    track_id: row.track_id,
                },
            )
        })
        .filter(|(score, _)| *score > 0)
        .collect();
    scored.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then_with(|| a.1.platform.cmp(&b.1.platform))
            .then_with(|| a.1.track_id.cmp(&b.1.track_id))
    });
    scored.truncate(limit);
    Ok(scored.into_iter().map(|(_, track)| track).collect())
}

/// 这个账号对这一首此刻的喜爱度。
pub async fn score_of(
    conn: &mut PgConnection,
    account_id: i64,
    track: &TrackRef,
) -> Result<i16, AppError> {
    let row: Scored =
        sqlx::query_as(sqlx::AssertSqlSafe(scored_sql(
            "SELECT $2::text AS platform, $3::text AS track_id",
        )))
        .bind(account_id)
        .bind(&track.platform)
        .bind(&track.track_id)
        .fetch_one(conn)
        .await?;
    Ok(row.listens.score(row.verdict))
}

/// `asked` 这条查询给出的每首歌,算喜爱度要的那几样([`Scored`])。`$1` 是账号。
fn scored_sql(asked: &str) -> String {
    let heard = heard_ctes();
    format!(
        "WITH asked AS ({asked}),
         {heard}
         SELECT a.platform, a.track_id, f.verdict,
                coalesce(h.listened, '{{}}') AS listened,
                coalesce(h.lengths, '{{}}') AS lengths,
                coalesce(h.ages, '{{}}') AS ages,
                coalesce(h.runs, '{{}}') AS runs
         FROM asked a
         LEFT JOIN heard h USING (platform, track_id)
         LEFT JOIN track_feedback f
           ON f.account_id = $1
          AND f.platform = a.platform AND f.track_id = a.track_id"
    )
}

/// [`scored_sql`] 读回来的一行。
#[derive(sqlx::FromRow)]
struct Scored {
    platform: String,
    track_id: String,
    verdict: Option<i16>,
    #[sqlx(flatten)]
    listens: Listens,
}

#[derive(sqlx::FromRow)]
struct Row {
    platform: String,
    track_id: String,
    /// 曲目不在缓存里时是 NULL。
    lyric_kind: Option<String>,
    plays: i64,
    measured: i64,
    skips: i64,
    verdict: Option<i16>,
    tags: Vec<String>,
    #[sqlx(flatten)]
    listens: Listens,
}

impl Row {
    fn into_facets(self) -> TrackFacetsDto {
        TrackFacetsDto {
            play_count: u32::try_from(self.plays)
                .unwrap_or(u32::MAX),
            verdict: self.verdict,
            score: self.listens.score(self.verdict),
            skip_rate: skip_rate(self.skips, self.measured),
            lyric_kind: self
                .lyric_kind
                .as_deref()
                .and_then(lyric_kind),
            tags: self.tags,
            // 有没有音源要看归档与补存队列,[`fill`] 另查
            no_source: false,
            // 推荐日不是聚合,日推的出口自己挂
            picked_on: None,
        }
    }
}

/// 百分数取整;分母为 0 是「算不出来」。
fn skip_rate(skips: i64, measured: i64) -> Option<u8> {
    (measured > 0).then(|| {
        u8::try_from(skips * 100 / measured).unwrap_or(100)
    })
}

/// 库里的取值翻成线上的;`unknown`(还没探)与认不出的都是 `None`。
fn lyric_kind(stored: &str) -> Option<LyricKindDto> {
    match stored {
        "none" => Some(LyricKindDto::Missing),
        "instrumental" => Some(LyricKindDto::Instrumental),
        "lyric" => Some(LyricKindDto::Lyric),
        "translated" => Some(LyricKindDto::Translated),
        _ => None,
    }
}

#[cfg(test)]
mod tests;
