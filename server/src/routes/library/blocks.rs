//! 屏蔽规则的读与写(#161)。

use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
};
use contract::{
    BlockRuleDto, BlockRulesDto, CreatedBlockDto,
    NewBlockRuleDto, TrackDto,
};

use server::error;
use server::error::AppError;
use server::error::Failure;
use server::store::account::Account;
use server::store::playlist::TrackRef;
use server::store::{
    blocks, cache, daily, facets, liked, prefetch, radio,
};
use sqlx::PgConnection;

use crate::routes::catalog::radio::tell_radio_changed;
use crate::routes::play::archive;
use crate::{AppState, conn};

#[derive(Debug, Default, serde::Deserialize)]
pub(crate) struct BlockCapabilities {
    #[serde(default)]
    song_rules: bool,
}

/// `GET /blocks` —— 这个账号的全部屏蔽规则。
pub(crate) async fn list_blocks(
    State(state): State<AppState>,
    account: Account,
    Query(capabilities): Query<BlockCapabilities>,
) -> Result<Json<BlockRulesDto>, Failure> {
    let mut conn = conn(&state.pool).await?;

    let mut rules = blocks::list(&mut conn, account.id)
        .await
        .map_err(|err| error::map_error(&err))?;

    if !capabilities.song_rules {
        rules.retain(|rule| {
            matches!(
                rule.kind,
                contract::BlockKind::Artist
                    | contract::BlockKind::Tag
                    | contract::BlockKind::Track
            )
        });
        for rule in &mut rules {
            if rule.kind == contract::BlockKind::Artist
                && let Ok(artist) =
                    serde_json::from_str::<
                        contract::ArtistIdentityDto,
                    >(&rule.value)
            {
                rule.value = artist.name;
            }
        }
    }
    Ok(Json(BlockRulesDto { rules }))
}

/// `POST /blocks` —— 建一条屏蔽规则(同一条已存在就交回它),带上它放过了几首红心。
pub(crate) async fn create_block(
    State(state): State<AppState>,
    account: Account,
    Json(body): Json<NewBlockRuleDto>,
) -> Result<Json<CreatedBlockDto>, Failure> {
    if let Some(track) = &body.disliked_track
        && (body.kind != contract::BlockKind::Song
            || track.platform.trim().is_empty()
            || track.track_id.trim().is_empty())
    {
        return Err(error::map_error(
            &server::error::AppError::Invalid(
                "点踩必须对应歌曲规则与有效曲目",
            ),
        ));
    }
    let mut tx = state
        .pool
        .begin()
        .await
        .map_err(|err| error::map_error(&err.into()))?;
    let rule = blocks::create(
        &mut tx,
        account.id,
        body.kind,
        &body.value,
        body.label.as_deref(),
    )
    .await
    .map_err(|err| error::map_error(&err))?;
    if let Some(track) = body.disliked_track {
        server::store::feedback::set(
            &mut tx,
            account.id,
            &server::store::playlist::TrackRef {
                platform: track.platform,
                track_id: track.track_id,
            },
            -1,
        )
        .await
        .map_err(|err| error::map_error(&err))?;
    }
    tx.commit()
        .await
        .map_err(|err| error::map_error(&err.into()))?;

    let purging = state.clone();
    let account_id = account.id;
    tokio::spawn(async move {
        if let Err(err) = purge(&purging, account_id).await
        {
            tracing::warn!(%err, "屏蔽的歌没清干净");
        }
    });
    let kept_liked =
        match kept_liked(&state, account_id, &rule).await {
            Ok(kept) => kept,
            // 规则已经建成了,数不出来只是提示少半句
            Err(err) => {
                tracing::warn!(?err, "数不出留下几首红心");
                0
            }
        };
    Ok(Json(CreatedBlockDto { rule, kept_liked }))
}

/// 这条歌手规则因为红心放过了几首。同时命中别的规则的不算,它们照样被藏起来。
async fn kept_liked(
    state: &AppState,
    account_id: i64,
    rule: &BlockRuleDto,
) -> Result<usize, AppError> {
    if rule.kind != contract::BlockKind::Artist {
        return Ok(0);
    }
    let mut conn = state.pool.acquire().await?;
    let refs = liked::refs(&mut conn, account_id).await?;
    let mut tracks =
        described(&mut conn, account_id, &refs).await?;
    let rules = blocks::list(&mut conn, account_id).await?;
    blocks::drop_hits(
        &rules,
        &refs.into_iter().collect(),
        &mut tracks,
    );
    let only = std::slice::from_ref(rule);
    Ok(tracks
        .iter()
        .filter(|track| {
            contract::block_hits(only, track, false)
        })
        .count())
}

/// 这些曲目的详情,填好聚合(标签规则认它)。缓存里没有的不在其中。
async fn described(
    conn: &mut PgConnection,
    account_id: i64,
    tracks: &[TrackRef],
) -> Result<Vec<TrackDto>, AppError> {
    let Some(first) = tracks.first() else {
        return Ok(Vec::new());
    };
    let ids: Vec<String> = tracks
        .iter()
        .map(|track| track.track_id.clone())
        .collect();
    let mut details =
        cache::details_of(conn, &first.platform, &ids)
            .await?;
    facets::fill(conn, account_id, &mut details).await?;
    Ok(details)
}

/// `tracks` 里命中这个账号屏蔽规则的那些。缓存里没详情的判不了,不算命中。
pub(crate) async fn hits(
    conn: &mut PgConnection,
    account_id: i64,
    tracks: &[TrackRef],
) -> Result<Vec<TrackRef>, AppError> {
    let rules = blocks::list(conn, account_id).await?;
    if rules.is_empty() {
        return Ok(Vec::new());
    }
    let details =
        described(conn, account_id, tracks).await?;
    let liked = liked::members(conn, account_id).await?;
    Ok(details
        .iter()
        .filter(|track| blocks::hits(&rules, &liked, track))
        .map(TrackRef::of)
        .collect())
}

/// 屏蔽在服务端生效到底(ADR 0037):命中的从电台与日推拿掉、不再排预取、桶里那份删掉。
///
/// 歌手规则不命中红心,那些歌的归档、补存与推荐都不动(用户 2026-12-27)。被别的规则命中的,
/// **红心记录也不动**(用户 2026-11-10:屏蔽只是藏起来):「我喜欢」在出口按规则藏
/// ([`crate::routes::library::for_account`]),规则解除就原样回来。电台与日推里拿掉的
/// 不回来(ADR 0037)。
pub(crate) async fn purge(
    state: &AppState,
    account_id: i64,
) -> Result<(), String> {
    let mut conn = state
        .pool
        .acquire()
        .await
        .map_err(|err| err.to_string())?;
    let conn = &mut *conn;
    let text = |err: AppError| format!("{err:?}");

    let mut seen = liked::refs(conn, account_id)
        .await
        .map_err(text)?;
    let lists = radio::list_all(conn, account_id)
        .await
        .map_err(text)?;
    seen.extend(lists);
    seen.sort_by(|a, b| a.track_id.cmp(&b.track_id));
    seen.dedup();

    let blocked = hits(conn, account_id, &seen)
        .await
        .map_err(text)?;
    for track in &blocked {
        radio::remove(conn, account_id, track)
            .await
            .map_err(text)?;
        daily::remove(conn, account_id, track)
            .await
            .map_err(text)?;
        prefetch::cancel(conn, track)
            .await
            .map_err(text)?;
        archive::drop_blocked(
            state, conn, account_id, track,
        )
        .await?;
    }
    if !blocked.is_empty() {
        tell_radio_changed(state, account_id);
    }
    Ok(())
}

/// `DELETE /blocks/{id}` —— 删掉一条规则,被它藏起来的歌回来。
pub(crate) async fn delete_block(
    State(state): State<AppState>,
    account: Account,
    Path(id): Path<String>,
) -> Result<StatusCode, Failure> {
    let id: i64 = id.parse().map_err(|_| {
        error::map_error(&server::error::AppError::NotFound)
    })?;
    let mut conn = conn(&state.pool).await?;

    blocks::delete(&mut conn, account.id, id)
        .await
        .map_err(|err| error::map_error(&err))?;

    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests;
