//! 歌单视图聚合的集成测试(#160),对着真实 Postgres 跑。

use std::time::{Duration, Instant};

use contract::{LyricKindDto, TrackDto, TrackFacetsDto};
use server::store::account::{Account, register};
use server::store::playlist::TrackRef;
use server::store::{
    cache, db, facets, feedback, history, tags,
};
use sqlx::{PgPool, Postgres, Transaction};

const DEFAULT_DATABASE_URL: &str =
    "postgres://slint:devonly@127.0.0.1:5432/osmosis";

const INVITE: &str = "let-me-in";

async fn pool() -> PgPool {
    let url = std::env::var("DATABASE_URL").unwrap_or_else(
        |_| DEFAULT_DATABASE_URL.to_owned(),
    );

    db::connect(&url).await.unwrap_or_else(|err| {
        panic!(
            "连不上数据库({url}): {err}\n\
             起一个:just pg"
        )
    })
}

async fn tx() -> Transaction<'static, Postgres> {
    pool().await.begin().await.expect("开事务失败")
}

async fn make_account(
    tx: &mut Transaction<'static, Postgres>,
    username: &str,
) -> Account {
    register(tx, username, "correct horse", INVITE, INVITE)
        .await
        .expect("注册应该成功")
}

fn track(id: &str) -> TrackDto {
    TrackDto {
        artist_identities: Vec::new(),
        platform: "netease".to_owned(),
        id: id.to_owned(),
        title: format!("曲 {id}"),
        alias: None,
        artists: vec!["某人".to_owned()],
        cover: None,
        duration_ms: 200_000,
        album: None,
        facets: TrackFacetsDto::default(),
    }
}

fn key(id: &str) -> TrackRef {
    TrackRef {
        platform: "netease".to_owned(),
        track_id: id.to_owned(),
    }
}

/// 播一次,`listened` 给了就补记听了多久(时长 200 秒)。
async fn play(
    tx: &mut Transaction<'static, Postgres>,
    account: &Account,
    id: &str,
    listened_ms: Option<i64>,
) {
    let event = history::record(tx, account.id, &key(id))
        .await
        .expect("记起播");
    if let Some(listened_ms) = listened_ms {
        history::settle(
            tx,
            account.id,
            event,
            listened_ms,
            200_000,
            false,
        )
        .await
        .expect("补记听了多久");
    }
}

/// 每一样都从各自的表里聚合回来。
#[tokio::test]
async fn every_facet_is_aggregated() {
    let mut tx = tx().await;
    let account = make_account(&mut tx, "fc_all").await;
    let id = "fc_all_1";
    cache::put_details(&mut tx, &[track(id)])
        .await
        .expect("写详情");
    sqlx::query(
        "UPDATE platform_tracks SET lyric_kind = 'translated'
         WHERE track_id = $1",
    )
    .bind(id)
    .execute(&mut *tx)
    .await
    .expect("标歌词");
    // 四次:30 秒整不算跳过、29.999 秒算、听了一大半也不算、一次没补记
    // (不进跳过率的分母)。口径见 facets::SKIP_WITHIN_MS
    play(
        &mut tx,
        &account,
        id,
        Some(facets::SKIP_WITHIN_MS),
    )
    .await;
    play(
        &mut tx,
        &account,
        id,
        Some(facets::SKIP_WITHIN_MS - 1),
    )
    .await;
    play(&mut tx, &account, id, Some(90_000)).await;
    play(&mut tx, &account, id, None).await;
    feedback::set(&mut tx, account.id, &key(id), -1)
        .await
        .expect("点踩");
    for name in ["夜", "雨"] {
        let tag = tags::create(&mut tx, account.id, name)
            .await
            .expect("建标签");
        tags::tag_track(
            &mut tx, account.id, tag.id, "netease", id,
        )
        .await
        .expect("打标签");
    }

    let mut tracks = vec![track(id)];
    facets::fill(&mut tx, account.id, &mut tracks)
        .await
        .expect("聚合");

    assert_eq!(
        tracks[0].facets,
        TrackFacetsDto {
            play_count: 4,
            verdict: Some(-1),
            // 踩的锚 -600;前两次是连着切掉的一串、合起来压 29,90 秒正好值 0
            score: -629,
            skip_rate: Some(33),
            lyric_kind: Some(LyricKindDto::Translated),
            tags: vec!["夜".to_owned(), "雨".to_owned()],
            picked_on: None,
            no_source: false,
        }
    );
}

/// 暂无音源要三样都占:自己的红心、队列里标着 `no_source`、没有归档。
#[tokio::test]
async fn only_an_unarchived_like_reads_no_source() {
    use server::store::{archive, liked, prefetch};

    let mut tx = tx().await;
    let me = make_account(&mut tx, "fc_src").await;
    let other = make_account(&mut tx, "fc_src_other").await;
    let ids =
        ["fc_src_1", "fc_src_2", "fc_src_3", "fc_src_4"];
    let [missing, foreign, stored, waiting] = ids.map(key);
    for (account, track) in [
        (&me, &missing),
        (&other, &foreign),
        (&me, &stored),
        (&me, &waiting),
    ] {
        liked::set(&mut tx, account.id, track, true)
            .await
            .expect("点红心");
    }
    for track in [&missing, &foreign, &stored] {
        prefetch::mark_no_source(&mut tx, me.id, track)
            .await
            .expect("记暂无音源");
    }
    prefetch::enqueue(
        &mut tx,
        me.id,
        &[waiting],
        "lossless",
    )
    .await
    .expect("排队");
    archive::record(
        &mut tx,
        &archive::StoredTrack {
            platform: stored.platform,
            track_id: stored.track_id,
            quality: "lossless".to_owned(),
            object_key: "fc_src_3".to_owned(),
            format: "mp3".to_owned(),
            bit_rate: 320_000,
            bytes: 1,
            tier: "high".to_owned(),
            bits_per_sample: None,
            sample_rate: None,
        },
    )
    .await
    .expect("记归档");

    let mut tracks: Vec<TrackDto> =
        ids.into_iter().map(track).collect();
    facets::fill(&mut tx, me.id, &mut tracks)
        .await
        .expect("聚合");

    let marked: Vec<bool> = tracks
        .iter()
        .map(|track| track.facets.no_source)
        .collect();
    assert_eq!(marked, [true, false, false, false]);
}

/// 什么都没有的歌给默认值;别的账号的播放、赞踩、标签不算进来。
#[tokio::test]
async fn untouched_and_foreign_tracks_read_default() {
    let mut tx = tx().await;
    let me = make_account(&mut tx, "fc_me").await;
    let other = make_account(&mut tx, "fc_other").await;
    let id = "fc_foreign_1";
    play(&mut tx, &other, id, Some(1_000)).await;
    feedback::set(&mut tx, other.id, &key(id), 1)
        .await
        .expect("别人点赞");

    // 不在缓存里的那首:歌手页、最近播放的旧数据就是这样
    let mut tracks = vec![track(id), track(id)];
    facets::fill(&mut tx, me.id, &mut tracks)
        .await
        .expect("聚合");

    assert!(tracks.iter().all(|t| t.facets.is_empty()));
}

/// 这几首歌此刻的喜爱度,次序照 `ids`。
async fn scores(
    tx: &mut Transaction<'static, Postgres>,
    account: &Account,
    ids: &[&str],
) -> Vec<i16> {
    let mut tracks: Vec<TrackDto> =
        ids.iter().map(|id| track(id)).collect();
    facets::fill(tx, account.id, &mut tracks)
        .await
        .expect("聚合");
    tracks.iter().map(|t| t.facets.score).collect()
}

/// 把这个账号已有的播放都往前挪这么多分钟。事务里 `now()` 不走,只能这样造间隔。
async fn age_plays(
    tx: &mut Transaction<'static, Postgres>,
    account: &Account,
    minutes: i32,
) {
    sqlx::query(
        "UPDATE play_events
         SET played_at = played_at - make_interval(mins => $2)
         WHERE account_id = $1",
    )
    .bind(account.id)
    .bind(minutes)
    .execute(&mut **tx)
    .await
    .expect("挪起播时间");
}

/// 同一阵里连着切掉三首,各扣单独一首的三分之一;没补记的那次和别的账号的
/// 播放既不参与也不打断(ADR 0042)。
#[tokio::test]
async fn cuts_in_a_row_share_one_penalty() {
    let mut tx = tx().await;
    let me = make_account(&mut tx, "fc_run").await;
    let other = make_account(&mut tx, "fc_run_other").await;
    let ids = ["fc_run_1", "fc_run_2", "fc_run_3"];
    play(&mut tx, &me, ids[0], Some(2_000)).await;
    play(&mut tx, &other, ids[0], Some(200_000)).await;
    play(&mut tx, &me, "fc_run_4", None).await;
    play(&mut tx, &me, ids[1], Some(2_000)).await;
    play(&mut tx, &other, ids[1], Some(2_000)).await;
    // 相隔正好 30 分钟仍是一串
    age_plays(&mut tx, &me, 30).await;
    play(&mut tx, &me, ids[2], Some(2_000)).await;

    assert_eq!(
        scores(&mut tx, &me, &ids).await,
        [-21, -21, -21]
    );
}

/// 中间听进去一首就断成两串。
#[tokio::test]
async fn a_finished_track_breaks_a_run() {
    let mut tx = tx().await;
    let account = make_account(&mut tx, "fc_break").await;
    let ids = [
        "fc_break_1",
        "fc_break_2",
        "fc_break_3",
        "fc_break_4",
    ];
    play(&mut tx, &account, ids[0], Some(2_000)).await;
    play(&mut tx, &account, ids[1], Some(2_000)).await;
    play(&mut tx, &account, ids[2], Some(200_000)).await;
    play(&mut tx, &account, ids[3], Some(2_000)).await;

    assert_eq!(
        scores(&mut tx, &account, &ids).await,
        [-32, -32, 64, -62]
    );
}

/// 隔了 31 分钟才切的那一首不算在前一串里。
#[tokio::test]
async fn a_long_pause_breaks_a_run() {
    let mut tx = tx().await;
    let account = make_account(&mut tx, "fc_pause").await;
    let ids = ["fc_pause_1", "fc_pause_2", "fc_pause_3"];
    play(&mut tx, &account, ids[0], Some(2_000)).await;
    play(&mut tx, &account, ids[1], Some(2_000)).await;
    age_plays(&mut tx, &account, 31).await;
    play(&mut tx, &account, ids[2], Some(2_000)).await;

    assert_eq!(
        scores(&mut tx, &account, &ids).await,
        [-32, -32, -62]
    );
}

/// 千首的歌单一次聚合完,不随歌单变长而一首一查(#160 的风险项)。
#[tokio::test]
async fn a_thousand_tracks_fill_quickly() {
    const SIZE: usize = 1000;
    let mut tx = tx().await;
    let account = make_account(&mut tx, "fc_big").await;
    let tracks: Vec<TrackDto> = (0..SIZE)
        .map(|i| track(&format!("fc_big_{i}")))
        .collect();
    cache::put_details(&mut tx, &tracks)
        .await
        .expect("写详情");
    for i in (0..SIZE).step_by(3) {
        play(
            &mut tx,
            &account,
            &format!("fc_big_{i}"),
            Some(1_000),
        )
        .await;
    }

    let mut filled = tracks.clone();
    let started = Instant::now();
    facets::fill(&mut tx, account.id, &mut filled)
        .await
        .expect("聚合");
    let took = started.elapsed();
    println!("千首聚合耗时 {took:?}");

    assert_eq!(filled[0].facets.play_count, 1);
    assert_eq!(filled[1].facets.play_count, 0);
    assert!(
        took < Duration::from_millis(500),
        "千首聚合用了 {took:?}"
    );
}

/// 特别喜欢是锚里最高的一档;听完的播放只在档内往上推(ADR 0042)。
#[tokio::test]
async fn a_loved_track_scores_above_a_liked_one() {
    let mut tx = tx().await;
    let account = make_account(&mut tx, "fc_love").await;
    let (loved, liked) = ("fc_love_1", "fc_love_2");
    feedback::set(&mut tx, account.id, &key(loved), 2)
        .await
        .expect("特别喜欢");
    feedback::set(&mut tx, account.id, &key(liked), 1)
        .await
        .expect("点赞");
    play(&mut tx, &account, liked, Some(200_000)).await;

    let mut tracks = vec![track(loved), track(liked)];
    facets::fill(&mut tx, account.id, &mut tracks)
        .await
        .expect("聚合");

    assert_eq!(tracks[0].facets.verdict, Some(2));
    assert_eq!(tracks[0].facets.score, 800);
    // 一次听完:0.2·tanh(1/3) ≈ 0.064
    assert_eq!(tracks[1].facets.score, 464);
}

/// 心动种子的候选:红心与赞过、特别喜欢过的,喜爱度为正的才要,高的在前。
#[tokio::test]
async fn top_scored_prefers_loved_and_skips_the_rest() {
    let mut tx = tx().await;
    let account = make_account(&mut tx, "fc_top").await;
    let id = |n: u32| format!("fc_top_{n}");
    feedback::set(&mut tx, account.id, &key(&id(1)), 1)
        .await
        .expect("点赞");
    feedback::set(&mut tx, account.id, &key(&id(2)), 2)
        .await
        .expect("特别喜欢");
    feedback::set(&mut tx, account.id, &key(&id(3)), -1)
        .await
        .expect("点踩");
    // 没表态、听完了好几遍:喜爱度为正,但不是候选
    for _ in 0..5 {
        play(&mut tx, &account, &id(4), Some(200_000))
            .await;
    }

    let top = facets::top_scored(&mut tx, account.id, 10)
        .await
        .expect("取种子");

    assert_eq!(top, vec![key(&id(2)), key(&id(1))]);
}

/// 洗牌权重与请求一一对应,重复的各给各的;今天听完的退一档,开头切掉的只按喜爱度降,
/// 没听过的是 1。`fill` 交出的是同一组数。
#[tokio::test]
async fn shuffle_weights_follow_the_request_order() {
    let mut tx = tx().await;
    let account = make_account(&mut tx, "fc_weight").await;
    let [heard, cut, fresh] =
        ["fc_weight_1", "fc_weight_2", "fc_weight_3"];
    play(&mut tx, &account, heard, Some(200_000)).await;
    play(&mut tx, &account, cut, Some(2_000)).await;
    let asked = [heard, fresh, cut, heard];

    let refs: Vec<TrackRef> =
        asked.iter().map(|id| key(id)).collect();
    let weights =
        facets::weights(&mut tx, account.id, &refs)
            .await
            .expect("取权重");

    // 听完一次:喜爱度 +64,3^0.16 ≈ 1.192,再乘 1/3
    assert!((weights[0] - 0.397).abs() < 0.002);
    assert_eq!(weights[1], 1.0);
    // 开头切掉一次:喜爱度 -62,3^-0.155 ≈ 0.843,不另打近期折扣
    assert!((weights[2] - 0.843).abs() < 0.002);
    assert_eq!(weights[3], weights[0]);
    let mut tracks: Vec<TrackDto> =
        asked.iter().map(|id| track(id)).collect();
    let filled =
        facets::fill(&mut tx, account.id, &mut tracks)
            .await
            .expect("聚合");
    assert_eq!(filled, weights);
}
