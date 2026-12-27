//! 屏蔽规则(#161):按歌手 / 标签 / 单曲,命中的歌在所有列表里隐藏。
//!
//! 每个函数都收 `account_id` 并把它写进 WHERE,与 [`crate::store::tags`]
//! 同一条规矩。规则一个账号至多几十条,匹配在内存里做,不下推进 SQL。

use std::collections::HashSet;

use contract::{BlockKind, BlockRuleDto, TrackDto};
use sqlx::PgConnection;

use crate::error::AppError;
use crate::store::playlist::TrackRef;

/// 建一条规则。同一条已存在就直接交回它,不报错也不建第二条。
pub async fn create(
    conn: &mut PgConnection,
    account_id: i64,
    kind: BlockKind,
    value: &str,
    label: Option<&str>,
) -> Result<BlockRuleDto, AppError> {
    let value = value.trim();
    if value.is_empty() {
        return Err(AppError::Invalid(
            "屏蔽的对象不能为空",
        ));
    }
    if matches!(
        kind,
        BlockKind::Song | BlockKind::SongVersions
    ) {
        let song = serde_json::from_str::<
            contract::SongBlockDto,
        >(value)
        .map_err(|_| {
            AppError::Invalid("歌曲屏蔽规则格式无效")
        })?;
        if song.title.trim().is_empty()
            || song.artists.is_empty()
            || song
                .artists
                .iter()
                .any(|artist| artist.name.trim().is_empty())
        {
            return Err(AppError::Invalid(
                "歌曲屏蔽规则缺少歌名或歌手",
            ));
        }
    }
    let label = label
        .map(str::trim)
        .filter(|label| !label.is_empty())
        .unwrap_or(value);

    let (id, label): (i64, String) = sqlx::query_as(
        "INSERT INTO block_rules (account_id, kind, value, label)
         VALUES ($1, $2, $3, $4)
         ON CONFLICT (account_id, kind, value) DO UPDATE SET label = block_rules.label
         RETURNING id, label",
    )
    .bind(account_id)
    .bind(kind_name(kind))
    .bind(value)
    .bind(label)
    .fetch_one(conn)
    .await?;

    Ok(BlockRuleDto {
        id: id.to_string(),
        kind,
        value: value.to_owned(),
        label,
    })
}

/// 这个账号的全部规则,先建的在前。
pub async fn list(
    conn: &mut PgConnection,
    account_id: i64,
) -> Result<Vec<BlockRuleDto>, AppError> {
    let rows: Vec<(i64, String, String, String)> =
        sqlx::query_as(
            "SELECT id, kind, value, label FROM block_rules
             WHERE account_id = $1
             ORDER BY id",
        )
        .bind(account_id)
        .fetch_all(conn)
        .await?;

    Ok(rows
        .into_iter()
        .filter_map(|(id, kind, value, label)| {
            Some(BlockRuleDto {
                id: id.to_string(),
                kind: parse_kind(&kind)?,
                value,
                label,
            })
        })
        .collect())
}

/// 删一条规则。不是自己的一律 [`AppError::NotFound`]。
pub async fn delete(
    conn: &mut PgConnection,
    account_id: i64,
    rule_id: i64,
) -> Result<(), AppError> {
    let done = sqlx::query(
        "DELETE FROM block_rules WHERE id = $2 AND account_id = $1",
    )
    .bind(account_id)
    .bind(rule_id)
    .execute(conn)
    .await?;

    if done.rows_affected() == 0 {
        Err(AppError::NotFound)
    } else {
        Ok(())
    }
}

/// 这首歌命不命中任一条规则。标签认的是 `facets.tags`,调用方得先填好聚合。
///
/// `liked` 是这个账号的全部红心([`crate::store::liked::members`]):歌手规则不管它们。
/// 客户端与这里都调用 contract 的纯匹配，口径共用。
pub fn hits(
    rules: &[BlockRuleDto],
    liked: &HashSet<TrackRef>,
    track: &TrackDto,
) -> bool {
    contract::block_hits(
        rules,
        track,
        liked.contains(&TrackRef::of(track)),
    )
}

/// 滤掉命中规则的,返回滤掉了几首。
pub fn drop_hits(
    rules: &[BlockRuleDto],
    liked: &HashSet<TrackRef>,
    tracks: &mut Vec<TrackDto>,
) -> usize {
    let before = tracks.len();
    tracks.retain(|track| !hits(rules, liked, track));
    before - tracks.len()
}

fn kind_name(kind: BlockKind) -> &'static str {
    match kind {
        BlockKind::Artist => "artist",
        BlockKind::Tag => "tag",
        BlockKind::Track => "track",
        BlockKind::Song => "song",
        BlockKind::SongVersions => "song_versions",
    }
}

fn parse_kind(stored: &str) -> Option<BlockKind> {
    match stored {
        "artist" => Some(BlockKind::Artist),
        "tag" => Some(BlockKind::Tag),
        "track" => Some(BlockKind::Track),
        "song" => Some(BlockKind::Song),
        "song_versions" => Some(BlockKind::SongVersions),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 匹配本身在 contract 里测;这里看的是红心按「平台 + id」认,以及交回滤掉的首数。
    #[test]
    fn likes_are_told_apart_by_platform_and_id() {
        let rules = [BlockRuleDto {
            id: "1".to_owned(),
            kind: BlockKind::Artist,
            value: "甲".to_owned(),
            label: "甲".to_owned(),
        }];
        let mut tracks: Vec<TrackDto> =
            [("netease", "1"), ("other", "1"), ("netease", "2")]
                .map(|(platform, id)| {
                    serde_json::from_value(serde_json::json!({
                        "platform": platform, "id": id, "title": "歌",
                        "artists": ["甲"], "duration_ms": 1,
                    }))
                    .expect("曲目")
                })
                .to_vec();
        let liked =
            HashSet::from([TrackRef::of(&tracks[0])]);

        assert_eq!(drop_hits(&[], &liked, &mut tracks), 0);
        assert_eq!(
            drop_hits(&rules, &liked, &mut tracks),
            2
        );
        assert_eq!(tracks.len(), 1);
        assert_eq!(
            TrackRef::of(&tracks[0]),
            TrackRef {
                platform: "netease".to_owned(),
                track_id: "1".to_owned(),
            }
        );
    }
}
