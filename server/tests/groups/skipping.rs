//! 组推进时跳过的歌:被屏蔽的(#167),与暂无音源的红心。

use similar_asserts::assert_eq;

use super::*;

/// 组里换歌与独奏一致,同样跳过命中屏蔽规则的歌(#167):自然放完与「下一首」都跳过
/// 屏蔽队列里的 "b",落到再下一首,`play_events` 里没有被屏蔽那首。
#[tokio::test]
async fn the_group_skips_a_blocked_track_on_advance_and_next()
 {
    assert_the_group_skips_b(
        "block-skip",
        async |conn, account| {
            server::store::blocks::create(
                conn,
                account,
                contract::BlockKind::Track,
                "b",
                None,
            )
            .await
            .expect("建屏蔽规则该成");
        },
    )
    .await;
}

/// 暂无音源的红心走同一条路跳过(用户 2026-12-27)。这个账号一条屏蔽规则都没有。
#[tokio::test]
async fn the_group_skips_a_liked_track_without_a_source() {
    use server::store::playlist::TrackRef;
    use server::store::{liked, prefetch};

    assert_the_group_skips_b(
        "source-skip",
        async |conn, account| {
            let b = TrackRef::of(&tracks()[1]);
            liked::set(conn, account, &b, true)
                .await
                .expect("点红心该成");
            prefetch::mark_no_source(conn, account, &b)
                .await
                .expect("记暂无音源该成");
        },
    )
    .await;
}

/// 队列 a、b、c 从 a 放起,`rule_out` 让 b 该被跳过:放完接 c,上一首回 a,b 没起播过。
async fn assert_the_group_skips_b(
    name: &str,
    rule_out: impl AsyncFnOnce(&mut sqlx::PgConnection, i64),
) {
    let pool = connect().await;
    let account = account(&pool, name).await;
    let (roster, _inboxes) =
        online(account, &["phone", "pc"]);

    let inputs: Vec<EntryInput> = tracks()
        .iter()
        .map(|track| EntryInput {
            artist_identities: Vec::new(),
            platform: track.platform.clone(),
            track_id: track.id.clone(),
            title: track.title.clone(),
            alias: None,
            artists: track.artists.clone(),
            cover: None,
            duration_ms: track.duration_ms,
        })
        .collect();
    let mut tx = pool.begin().await.expect("开事务失败");
    let seeded =
        queue::create(&mut tx, account, "pc", &inputs)
            .await
            .expect("建队列该成");
    tx.commit().await.expect("提交失败");

    {
        let mut conn =
            pool.acquire().await.expect("取不到连接");
        rule_out(&mut conn, account).await;
    }

    let before = group::apply(
        &pool,
        &roster,
        account,
        "phone",
        Intent::Outputs {
            outputs: vec!["pc".to_owned()],
            seed: Some(seed_at(&seeded, 0, 0)),
        },
    )
    .await
    .expect("建组该成")
    .expect("组该在");
    let entry =
        before.now.as_ref().expect("该有歌").entry_id;

    let advanced = group::advance(
        &pool,
        &roster,
        account,
        "pc",
        entry,
        before.version as i64,
    )
    .await
    .expect("报放完该成")
    .expect("组该在");
    assert_eq!(
        advanced
            .now
            .as_ref()
            .map(|now| now.track.id.clone()),
        Some("c".to_owned()),
        "自然放完该跳过 b,落到 c"
    );

    let stepped = group::apply(
        &pool,
        &roster,
        account,
        "phone",
        Intent::Transport(TransportOpDto::Prev),
    )
    .await
    .expect("上一首该成")
    .expect("组该在");
    assert_eq!(
        stepped.now.map(|now| now.track.id),
        Some("a".to_owned()),
        "上一首同样该跳过 b,落到 a"
    );

    let hits: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM play_events
         WHERE account_id = $1 AND track_id = 'b'",
    )
    .bind(account)
    .fetch_one(&pool)
    .await
    .expect("查 play_events 该成");
    assert_eq!(hits, 0, "跳过的 b 不该起播、不该留下记录");
    drop_account(&pool, account).await;
}
