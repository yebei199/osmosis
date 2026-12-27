//! 播放与下载:同一条上游源的两种交付方式。
//!
//! [`play`] 交出一条客户端自己去取的临时直链;[`download`](download::download)
//! 把字节从上游拉过来、必要时转成 mp3 再交出去。三条路各要各的档位
//! (`docs/adr/0034`):播放要最高,缓存要无损,下载要 320k。

use std::time::Instant;

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use contract::PlaySourceDto;

use server::bangdream::{
    self,
    proto::{GetPlaySourceRequest, Platform},
};
use server::error::{AppError, Failure, map_error};
use server::quality::{Tier, netease};
use server::store::account::Account;
use server::store::playlist::TrackRef;

use crate::{AppState, fail};

pub(crate) mod archive;
pub(crate) mod download;
pub(crate) mod links;
pub(crate) mod prefetch;

#[cfg(test)]
mod tests;

/// 现取时要的档位:音源能给的最好那一档(#147)。
const PLAY_TIER: Tier = Tier::HIGHEST;

/// `GET /play/{track_id}` —— 取一条临时直链。
///
/// 只为当前账号收藏的歌查归档。桶里可能还有别人的收藏或旧版留下的未听歌曲。
pub(crate) async fn play(
    State(state): State<AppState>,
    account: Account,
    Path(track_id): Path<String>,
) -> Result<Json<PlaySourceDto>, Failure> {
    if state.archive.is_some() {
        let collector = {
            let mut conn = crate::conn(&state.pool).await?;
            server::store::liked::collector(
                &mut conn,
                account.id,
                archive::NETEASE,
                &track_id,
            )
            .await
            .map_err(|err| map_error(&err))?
        };
        if collector == Some(account.id) {
            if let Some(stored) =
                archive::stored_source(&state, &track_id)
                    .await
            {
                return Ok(Json(stored));
            }
            return unarchived_liked(
                state, account, track_id,
            )
            .await;
        }
    }
    direct(State(state), account, Path(track_id)).await
}

/// 红心、手上没有归档:已知平台没有音源的当场说「暂无音源」,不去问;其余的照常取直链,
/// 并让队列补存。这一次才发现没有音源的,当场记下(用户 2026-12-27 定)。
async fn unarchived_liked(
    state: AppState,
    account: Account,
    track_id: String,
) -> Result<Json<PlaySourceDto>, Failure> {
    let track = TrackRef {
        platform: archive::NETEASE.to_owned(),
        track_id: track_id.clone(),
    };
    let known = {
        let mut conn = crate::conn(&state.pool).await?;
        server::store::prefetch::no_source_of(
            &mut conn, account.id,
        )
        .await
        .map_err(|err| map_error(&err))?
        .contains(&track)
    };
    if known {
        return Err(map_error(&AppError::NoSource));
    }
    let account_id = account.id;
    prefetch::enqueue(
        &state,
        account_id,
        std::slice::from_ref(&track),
    )
    .await;
    match direct(
        State(state.clone()),
        account,
        Path(track_id),
    )
    .await
    {
        Err((StatusCode::NOT_FOUND, _)) => {
            prefetch::mark_no_source(
                &state, account_id, &track,
            )
            .await;
            Err(map_error(&AppError::NoSource))
        }
        answered => answered,
    }
}

/// Fetch a platform URL when the client cannot open the archived object.
pub(crate) async fn direct(
    State(state): State<AppState>,
    account: Account,
    Path(track_id): Path<String>,
) -> Result<Json<PlaySourceDto>, Failure> {
    let level = netease::level_of(PLAY_TIER) as i32;
    let key = (account.id, track_id, level);
    if let Some(cached) =
        state.links.get(&key, Instant::now())
    {
        return Ok(Json(cached));
    }

    let issued_at = Instant::now();
    let mut catalog = state.upstream.catalog;
    let response = catalog
        .get_play_source(bangdream::as_user(
            &account,
            GetPlaySourceRequest {
                platform: Platform::Netease as i32,
                track_id: key.1.clone(),
                level,
            },
        ))
        .await
        .map_err(|status| fail(&status))?
        .into_inner();

    // source 缺席意味着上游认为拿到了、却没给内容 —— 当成上游失败,不静默返回空。
    let source = response.source.ok_or_else(|| {
        fail(&tonic::Status::internal("上游没有返回播放源"))
    })?;

    let dto = bangdream::play_source_to_dto(source.clone());
    state.links.record(
        key,
        &source,
        dto.clone(),
        issued_at,
    );

    Ok(Json(dto))
}
