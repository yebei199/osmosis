//! 独奏的随机次序:规则在 `server::shuffle`,权重从 `server::store::facets` 取。

use std::time::{SystemTime, UNIX_EPOCH};

use axum::{Json, extract::State};
use contract::{ShuffledDto, TrackIdsDto};
use server::error::{self, Failure};
use server::shuffle::order;
use server::store::account::Account;
use server::store::facets;
use server::store::playlist::TrackRef;

use crate::{AppState, conn};

/// `POST /shuffle` —— 给的这些曲目按喜爱度与多久没听排出播放次序(ADR 0051),
/// 交回请求里的下标。只有网易云一个平台,与 `/heard` 同一处待办。
pub(crate) async fn shuffle(
    State(state): State<AppState>,
    account: Account,
    Json(body): Json<TrackIdsDto>,
) -> Result<Json<ShuffledDto>, Failure> {
    let tracks: Vec<TrackRef> = body
        .track_ids
        .into_iter()
        .map(|track_id| TrackRef {
            platform: "netease".to_owned(),
            track_id,
        })
        .collect();
    let mut conn = conn(&state.pool).await?;
    let weights =
        facets::weights(&mut conn, account.id, &tracks)
            .await
            .map_err(|err| error::map_error(&err))?;
    let seed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_nanos() as u64);
    Ok(Json(ShuffledDto {
        order: order(&weights, seed)
            .into_iter()
            .map(|index| index as u32)
            .collect(),
    }))
}

#[cfg(test)]
mod tests;
