use axum::{Json, Router, extract::State, routing::post};
use contract::TrackIdsDto;
use server::store::{feedback, playlist::TrackRef};

use super::shuffle;
use crate::routes::testing;

fn ids(ids: &[&str]) -> Json<TrackIdsDto> {
    Json(TrackIdsDto {
        track_ids: ids
            .iter()
            .map(|id| (*id).to_owned())
            .collect(),
    })
}

/// 没登录 401;登录了,同一首出现两次时两个下标都在;空列表答空排列。
#[tokio::test]
async fn the_route_wants_a_login_and_orders_every_index() {
    let pool = testing::pool().await;
    let account =
        testing::fresh_account(&pool, "shuffle").await;
    let state = testing::state(
        pool,
        testing::unreachable_upstream(),
    );
    let app = Router::new()
        .route("/shuffle", post(shuffle))
        .with_state(state.clone());
    let base = testing::listen(app).await;

    let anonymous = reqwest::Client::new()
        .post(format!("{base}/shuffle"))
        .header("content-type", "application/json")
        .body(r#"{"track_ids":["1"]}"#)
        .send()
        .await
        .expect("连不上被测服务");
    assert_eq!(anonymous.status().as_u16(), 401);

    let ask = |body| {
        shuffle(State(state.clone()), account.clone(), body)
    };
    let Ok(Json(shuffled)) =
        ask(ids(&["7", "8", "7"])).await
    else {
        panic!("排次序该成");
    };
    let mut order = shuffled.order;
    order.sort_unstable();
    assert_eq!(order, vec![0, 1, 2]);

    let Ok(Json(empty)) = ask(ids(&[])).await else {
        panic!("空列表该成");
    };
    assert!(empty.order.is_empty());
}

/// 次序真的看这个账号的喜爱度:踩过的写在前面,特别喜欢的仍几乎总是先放(每次约 98%;
/// 等概率时 40 次里到不了 32 次)。
#[tokio::test]
async fn what_you_love_comes_before_what_you_dislike() {
    let pool = testing::pool().await;
    let account =
        testing::fresh_account(&pool, "shuffle-love").await;
    let state = testing::state(
        pool,
        testing::unreachable_upstream(),
    );
    let mut conn =
        state.pool.acquire().await.expect("取不到连接");
    for (id, verdict) in [("disliked", -1), ("loved", 2)] {
        let track = TrackRef {
            platform: "netease".to_owned(),
            track_id: id.to_owned(),
        };
        feedback::set(
            &mut conn, account.id, &track, verdict,
        )
        .await
        .expect("记不上评价");
    }
    drop(conn);

    let mut loved_first = 0;
    for _ in 0..40 {
        let Ok(Json(shuffled)) = shuffle(
            State(state.clone()),
            account.clone(),
            ids(&["disliked", "loved"]),
        )
        .await
        else {
            panic!("排次序该成");
        };
        loved_first += u32::from(shuffled.order[0] == 1);
    }

    assert!(
        loved_first >= 32,
        "40 次里只有 {loved_first} 次"
    );
}
