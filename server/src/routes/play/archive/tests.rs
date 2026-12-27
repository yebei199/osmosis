//! 存进对象存储:存、不重复存、试听不存、给不出无损存最高可得并在有了无损时换掉、`/played` 不触发归档。
//! 红心优先使用归档，其他歌曲直连网易云;清理规则见 ADR 0037。

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use axum::Json;
use axum::extract::State;
use contract::PlayedDto;
use similar_asserts::assert_eq;

use server::bangdream::proto::{PlaySource, QualityLevel};
use server::store::account::Account;
use server::store::archive as ledger;
use server::store::playlist::TrackRef;

use crate::AppState;
use crate::routes::testing::{
    self, FakeUpstream, MemoryObjects,
};

use super::{Archive, Stored, quality, store_track};

mod no_source;
mod retention;
mod streaming;

/// 在随机端口上摆一段字节,并数它被取了几次。
async fn serve_counted(
    body: Vec<u8>,
) -> (String, Arc<AtomicUsize>) {
    let hits = Arc::new(AtomicUsize::new(0));
    let counter = hits.clone();
    let listener =
        tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("绑不上回环端口");
    let addr = listener.local_addr().expect("取不到端口");
    let app = axum::Router::new().route(
        "/audio",
        axum::routing::get(move || {
            counter.fetch_add(1, Ordering::SeqCst);
            let body = body.clone();
            async move { body }
        }),
    );
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });

    (format!("http://{addr}/audio"), hits)
}

/// 一段最小的 FLAC 头:STREAMINFO 里给定采样率、双声道、给定位深。
fn flac_header(sample_rate: u64, bits: u64) -> Vec<u8> {
    let mut bytes = b"fLaC".to_vec();
    bytes.extend([0x80, 0, 0, 34]);
    bytes.extend([0; 10]);
    let packed = (sample_rate << 44)
        | (1 << 41)
        | ((bits - 1) << 36);
    bytes.extend(packed.to_be_bytes());
    bytes.extend([0; 16]);
    bytes
}

/// 一首歌的字节,够认得出来就行。
fn audio() -> Vec<u8> {
    (0..4096u32).map(|i| i as u8).collect()
}

struct Fixture {
    state: AppState,
    account: Account,
    objects: Arc<MemoryObjects>,
    hits: Arc<AtomicUsize>,
    fake: FakeUpstream,
}

/// 摆好假上游、内存对象存储与账号;同一测试名留下的账目按 id 前缀清掉。
async fn fixture(case: &str, trial: bool) -> Fixture {
    fixture_with(
        case,
        audio(),
        PlaySource {
            format: "FLAC".to_owned(),
            bit_rate: 999_000,
            trial,
            ..PlaySource::default()
        },
    )
    .await
}

/// 同上,上游摆出 `body` 这段字节,源的其余字段由 `source` 给(`url` 会被换掉)。
async fn fixture_with(
    case: &str,
    body: Vec<u8>,
    source: PlaySource,
) -> Fixture {
    let pool = testing::pool().await;
    let account = testing::fresh_account(&pool, case).await;
    sqlx::query(
        "DELETE FROM stored_tracks WHERE track_id LIKE $1",
    )
    .bind(format!("{}-%", testing::scoped(case)))
    .execute(&pool)
    .await
    .expect("清账目失败");

    let (url, hits) = serve_counted(body).await;
    let fake = FakeUpstream {
        play_source: Some(PlaySource { url, ..source }),
        ..FakeUpstream::logged_in_with("42", vec![])
    };
    let objects = Arc::new(MemoryObjects::default());
    let state = AppState {
        archive: Some(Archive::new(objects.clone())),
        ..testing::state(
            pool,
            testing::serve(fake.clone()).await,
        )
    };

    Fixture {
        state,
        account,
        objects,
        hits,
        fake,
    }
}

fn netease(track_id: &str) -> TrackRef {
    TrackRef {
        platform: "netease".to_owned(),
        track_id: track_id.to_owned(),
    }
}

async fn row(
    state: &AppState,
    track_id: &str,
) -> Option<ledger::StoredTrack> {
    let mut conn = state.pool.acquire().await.unwrap();
    ledger::find(&mut conn, "netease", track_id, &quality())
        .await
        .expect("查账目失败")
}

/// 存进去的是上游的原始字节与格式,键按「曲目/档位.格式」,账目记着字节数。
#[tokio::test]
async fn an_archived_track_is_stored_as_is() {
    let f = fixture("ar_store", false).await;
    let id = testing::track_id("ar_store", 1);

    let _ =
        store_track(&f.state, &f.account, &netease(&id))
            .await;

    let key = format!("tracks/{id}/lossless.flac");
    assert_eq!(f.objects.get(&key), Some(audio()));
    assert_eq!(
        f.fake.play_levels(),
        vec![
            server::bangdream::proto::QualityLevel::Lossless
                as i32
        ],
        "缓存向上游要的是无损"
    );
    assert_eq!(
        row(&f.state, &id).await,
        Some(ledger::StoredTrack {
            platform: "netease".to_owned(),
            track_id: id.clone(),
            quality: "lossless".to_owned(),
            object_key: key,
            format: "flac".to_owned(),
            bit_rate: 999_000,
            bytes: 4096,
            tier: "lossless".to_owned(),
            bits_per_sample: None,
            sample_rate: None,
        })
    );
}

/// FLAC 的位深与采样率从文件头读出来记进账,`/play` 交出去时带着。
#[tokio::test]
async fn a_stored_flac_records_depth_and_rate() {
    let f = fixture_with(
        "ar_hires",
        flac_header(96_000, 24),
        PlaySource {
            format: "flac".to_owned(),
            bit_rate: 2_000_000,
            level: QualityLevel::Lossless as i32,
            ..PlaySource::default()
        },
    )
    .await;
    let id = testing::track_id("ar_hires", 1);

    let _ =
        store_track(&f.state, &f.account, &netease(&id))
            .await;

    let stored =
        row(&f.state, &id).await.expect("应当存进去了");
    assert_eq!(
        (stored.bits_per_sample, stored.sample_rate),
        (Some(24), Some(96_000))
    );
    like(&f, &id).await;
    let quality = crate::routes::play::play(
        State(f.state.clone()),
        f.account.clone(),
        axum::extract::Path(id),
    )
    .await
    .expect("存过的歌应当放得出来")
    .0
    .quality
    .expect("应当带着音质");
    assert_eq!(
        (quality.bits_per_sample, quality.sample_rate),
        (Some(24), Some(96_000))
    );
}

/// 只给得出 320k 的源。
fn lossy() -> PlaySource {
    PlaySource {
        format: "mp3".to_owned(),
        bit_rate: 320_000,
        level: QualityLevel::High as i32,
        ..PlaySource::default()
    }
}

/// 音源给不出无损(只给 320k):存它能给的最高那档,账上如实记 high;
/// 清理不删它,再播从桶里交付,不回源(#152)。
#[tokio::test]
async fn a_lossy_source_is_stored_as_the_best_available() {
    let f =
        fixture_with("ar_lossy", audio(), lossy()).await;
    let id = testing::track_id("ar_lossy", 1);

    let outcome =
        store_track(&f.state, &f.account, &netease(&id))
            .await;

    assert_eq!(outcome, Ok(Stored::Now));
    let key = format!("tracks/{id}/high.mp3");
    assert_eq!(f.objects.get(&key), Some(audio()));
    let stored =
        row(&f.state, &id).await.expect("应当存进去了");
    assert_eq!(
        (stored.tier.as_str(), stored.object_key.as_str()),
        ("high", key.as_str())
    );

    like(&f, &id).await;
    let mut tx = f.state.pool.begin().await.unwrap();
    super::sweep(&mut tx, f.objects.as_ref())
        .await
        .expect("清理应当成功");
    tx.commit().await.unwrap();
    assert!(f.objects.get(&key).is_some(), "清理删了它");

    let offline = testing::with_upstream(
        &f.state,
        testing::unreachable_upstream(),
    );
    assert_eq!(
        play_url(&offline, &f.account, &id).await,
        format!("memory://{key}")
    );
}

/// 存过 320k、音源仍只给 320k:问一次音源,不再下载。
#[tokio::test]
async fn a_lossy_copy_is_not_downloaded_again() {
    let f =
        fixture_with("ar_lossy_twice", audio(), lossy())
            .await;
    let id = testing::track_id("ar_lossy_twice", 1);

    let first =
        store_track(&f.state, &f.account, &netease(&id))
            .await;
    let second =
        store_track(&f.state, &f.account, &netease(&id))
            .await;

    assert_eq!(
        (first, second),
        (Ok(Stored::Now), Ok(Stored::Already))
    );
    assert_eq!(f.hits.load(Ordering::SeqCst), 1);
}

/// 先只有 320k,之后音源给得出无损:换成无损,旧的 320k 对象随之删掉(#152)。
#[tokio::test]
async fn a_lossless_version_replaces_the_lossy_copy() {
    let f =
        fixture_with("ar_upgrade", audio(), lossy()).await;
    let id = testing::track_id("ar_upgrade", 1);
    let _ =
        store_track(&f.state, &f.account, &netease(&id))
            .await;
    let lossy_key = format!("tracks/{id}/high.mp3");
    assert!(f.objects.get(&lossy_key).is_some());
    let (url, _) = serve_counted(audio()).await;
    let upgraded = testing::with_upstream(
        &f.state,
        testing::serve(FakeUpstream {
            play_source: Some(PlaySource {
                url,
                format: "flac".to_owned(),
                bit_rate: 900_000,
                level: QualityLevel::Lossless as i32,
                ..PlaySource::default()
            }),
            ..f.fake.clone()
        })
        .await,
    );

    let outcome =
        store_track(&upgraded, &f.account, &netease(&id))
            .await;

    assert_eq!(outcome, Ok(Stored::Now));
    let key = format!("tracks/{id}/lossless.flac");
    assert!(f.objects.get(&key).is_some());
    assert_eq!(
        f.objects.get(&lossy_key),
        None,
        "旧的 320k 应当删掉"
    );
    let stored =
        row(&f.state, &id).await.expect("应当还在账上");
    assert_eq!(
        (stored.tier.as_str(), stored.object_key.as_str()),
        ("lossless", key.as_str())
    );
}

/// 同一首第二次不再下载。
#[tokio::test]
async fn a_stored_track_is_not_downloaded_again() {
    let f = fixture("ar_twice", false).await;
    let id = testing::track_id("ar_twice", 1);

    let first =
        store_track(&f.state, &f.account, &netease(&id))
            .await;
    let second =
        store_track(&f.state, &f.account, &netease(&id))
            .await;

    assert_eq!(
        (first, second),
        (Ok(Stored::Now), Ok(Stored::Already))
    );
    assert_eq!(f.hits.load(Ordering::SeqCst), 1);
}

/// 试听片段不存:存下来交出去就是一首放三十秒就停的歌。
#[tokio::test]
async fn a_trial_clip_is_not_stored() {
    let f = fixture("ar_trial", true).await;
    let id = testing::track_id("ar_trial", 1);

    let _ =
        store_track(&f.state, &f.account, &netease(&id))
            .await;

    assert_eq!(f.hits.load(Ordering::SeqCst), 0);
    assert_eq!(row(&f.state, &id).await, None);
}

/// 播放上报不触发归档。
#[tokio::test]
async fn reporting_a_play_does_not_queue_the_track() {
    let f = fixture("ar_played", false).await;
    let id = testing::track_id("ar_played", 1);

    let ack = crate::routes::library::history::record_play(
        State(f.state.clone()),
        f.account.clone(),
        Json(PlayedDto {
            platform: "netease".to_owned(),
            track_id: id.clone(),
        }),
    )
    .await
    .expect("起播上报应当成功");
    assert!(ack.0.id > 0);

    assert_eq!(job_state(&f, &id).await, None);
}

/// 上游给不出源:什么都不存,也不 panic —— 用户那边照样在听。
#[tokio::test]
async fn an_upstream_failure_stores_nothing() {
    let f = fixture("ar_fail", false).await;
    let id = testing::track_id("ar_fail", 1);
    let state = testing::with_upstream(
        &f.state,
        testing::unreachable_upstream(),
    );

    let outcome =
        store_track(&state, &f.account, &netease(&id))
            .await;

    assert!(outcome.is_err(), "{outcome:?}");
    assert_eq!(row(&state, &id).await, None);
}

/// 一个此刻连不上的对象存储:每个动作都失败。
struct Unreachable;

impl server::objects::Objects for Unreachable {
    fn put(
        &self,
        _key: &str,
        _body: server::objects::ObjectBody,
        _length: u64,
        _content_type: &'static str,
    ) -> futures_util::future::BoxFuture<
        '_,
        server::objects::ObjectResult<()>,
    > {
        Box::pin(async { Err("连不上".to_owned()) })
    }

    fn exists(
        &self,
        _key: &str,
    ) -> futures_util::future::BoxFuture<
        '_,
        server::objects::ObjectResult<bool>,
    > {
        Box::pin(async { Err("连不上".to_owned()) })
    }

    fn delete(
        &self,
        _key: &str,
    ) -> futures_util::future::BoxFuture<
        '_,
        server::objects::ObjectResult<()>,
    > {
        Box::pin(async { Err("连不上".to_owned()) })
    }

    fn presign_get(&self, key: &str) -> String {
        format!("unreachable://{key}")
    }
}

async fn like(f: &Fixture, id: &str) {
    let mut conn =
        f.state.pool.acquire().await.expect("测试连接");
    retention::liked_by(&mut conn, &f.account, id).await;
}

/// `/play` 这首时交出的链接。
async fn play_url(
    state: &AppState,
    account: &Account,
    id: &str,
) -> String {
    crate::routes::play::play(
        State(state.clone()),
        account.clone(),
        axum::extract::Path(id.to_owned()),
    )
    .await
    .expect("取播放源应当成功")
    .0
    .url
}

/// 上游不可用时从对象存储交付。
#[tokio::test]
async fn a_stored_track_plays_from_the_store() {
    let f = fixture("ar_serve", false).await;
    let id = testing::track_id("ar_serve", 1);
    like(&f, &id).await;
    let _ =
        store_track(&f.state, &f.account, &netease(&id))
            .await;

    let offline = testing::with_upstream(
        &f.state,
        testing::unreachable_upstream(),
    );
    let source = crate::routes::play::play(
        State(offline),
        f.account.clone(),
        axum::extract::Path(id.clone()),
    )
    .await
    .expect("存过的歌不该需要上游")
    .0;

    assert_eq!(
        source,
        contract::PlaySourceDto {
            archived: true,
            url: format!(
                "memory://tracks/{id}/lossless.flac"
            ),
            format: "flac".to_owned(),
            bit_rate: 999_000,
            trial: false,
            quality: Some(contract::QualityDto {
                tier: "lossless".to_owned(),
                format: "flac".to_owned(),
                bit_rate: 999_000,
                bits_per_sample: None,
                sample_rate: None,
            }),
        }
    );
}

#[tokio::test]
async fn only_the_collector_gets_the_archived_url() {
    let f = fixture("ar_direct", false).await;
    let id = testing::track_id("ar_direct", 1);
    store_track(&f.state, &f.account, &netease(&id))
        .await
        .expect("归档成功");
    like(&f, &id).await;
    let url = play_url(&f.state, &f.account, &id).await;
    assert!(url.starts_with("memory://"), "{url}");
    let direct = crate::routes::play::direct(
        State(f.state.clone()),
        f.account.clone(),
        axum::extract::Path(id.clone()),
    )
    .await
    .expect("红心归档打不开时可以直连")
    .0;
    assert!(!direct.archived);
    let other =
        testing::fresh_account(&f.state.pool, "ar_other")
            .await;
    let url = play_url(&f.state, &other, &id).await;
    assert!(url.starts_with("http://127.0.0.1:"), "{url}");
}

/// 没存过的歌照旧拿网易云的直链。
#[tokio::test]
async fn an_unstored_track_plays_from_upstream() {
    let f = fixture("ar_fresh", false).await;
    let id = testing::track_id("ar_fresh", 1);

    let url = play_url(&f.state, &f.account, &id).await;

    assert!(url.starts_with("http://127.0.0.1:"), "{url}");
}

/// 账上有、桶里没有:退回网易云,并把那一行删掉,重新排队补存。
#[tokio::test]
async fn a_lost_object_falls_back_and_forgets_the_row() {
    let f = fixture("ar_lost", false).await;
    let id = testing::track_id("ar_lost", 1);
    let _ =
        store_track(&f.state, &f.account, &netease(&id))
            .await;
    like(&f, &id).await;
    f.objects.lose(&format!("tracks/{id}/lossless.flac"));

    let url = play_url(&f.state, &f.account, &id).await;

    assert!(url.starts_with("http://127.0.0.1:"), "{url}");
    assert_eq!(
        job_state(&f, &id).await.as_deref(),
        Some("queued")
    );
    assert_eq!(row(&f.state, &id).await, None);
}

/// 对象存储不可用:退回网易云,账留着 —— 它只是此刻问不到,不是丢了。
#[tokio::test]
async fn an_unreachable_store_falls_back_and_keeps_the_row()
{
    let f = fixture("ar_down", false).await;
    let id = testing::track_id("ar_down", 1);
    like(&f, &id).await;
    let _ =
        store_track(&f.state, &f.account, &netease(&id))
            .await;
    let down = AppState {
        archive: Some(Archive::new(Arc::new(Unreachable))),
        ..f.state.clone()
    };

    let url = play_url(&down, &f.account, &id).await;

    assert!(url.starts_with("http://127.0.0.1:"), "{url}");
    assert!(row(&down, &id).await.is_some());
}

#[tokio::test]
async fn unlike_before_download_discards_the_job() {
    let f = fixture("ar_cancel", false).await;
    let id = testing::track_id("ar_cancel", 1);
    let job = queued(&f, &id).await;
    let mut conn =
        f.state.pool.acquire().await.expect("测试连接");
    server::store::liked::set(
        &mut conn,
        f.account.id,
        &netease(&id),
        false,
    )
    .await
    .expect("取消收藏");
    drop(conn);
    crate::routes::play::prefetch::run(&f.state, &job)
        .await;
    assert!(f.fake.play_levels().is_empty());
    assert_eq!(job_state(&f, &id).await, None);
    assert!(row(&f.state, &id).await.is_none());
}

/// 排进队列的这首,worker 办一次:存进桶,队列里那一行随之删掉。
#[tokio::test]
async fn a_queued_job_is_stored_and_leaves_the_queue() {
    let f = fixture("ar_job", false).await;
    let id = testing::track_id("ar_job", 1);
    archive_liked(&f, &id).await;

    assert!(
        f.objects
            .get(&format!("tracks/{id}/lossless.flac"))
            .is_some()
    );
    assert_eq!(job_state(&f, &id).await, None);
}

#[tokio::test]
async fn a_trial_job_records_why_it_could_not_archive() {
    let f = fixture("ar_job_trial", true).await;
    let id = testing::track_id("ar_job_trial", 1);
    archive_liked(&f, &id).await;
    assert_eq!(
        job_state(&f, &id).await.as_deref(),
        Some("no_lossless")
    );
    assert!(row(&f.state, &id).await.is_none());
}

#[tokio::test]
async fn an_unavailable_platform_keeps_the_job_for_retry() {
    let f = fixture("ar_job_retry", false).await;
    let id = testing::track_id("ar_job_retry", 1);
    let job = queued(&f, &id).await;
    let offline = testing::with_upstream(
        &f.state,
        testing::unreachable_upstream(),
    );
    crate::routes::play::prefetch::run(&offline, &job)
        .await;
    assert_eq!(
        job_state(&f, &id).await.as_deref(),
        Some("queued")
    );
    assert!(row(&f.state, &id).await.is_none());
}

/// 给不出无损的这首:存最高可得的那档,队列里那一行照样删掉(#152)。
#[tokio::test]
async fn a_job_without_lossless_stores_the_best_available()
{
    let f = fixture_with("ar_job_lossy", audio(), lossy())
        .await;
    let id = testing::track_id("ar_job_lossy", 1);
    archive_liked(&f, &id).await;

    assert_eq!(job_state(&f, &id).await, None);
    assert_eq!(
        row(&f.state, &id).await.map(|stored| stored.tier),
        Some("high".to_owned())
    );
}

async fn archive_liked(f: &Fixture, id: &str) {
    let job = queued(f, id).await;
    crate::routes::play::prefetch::run(&f.state, &job)
        .await;
}

/// 把这首以夹具账号排进队列,返回 worker 领到它时拿到的那个任务。
async fn queued(
    f: &Fixture,
    id: &str,
) -> server::store::prefetch::Job {
    let mut conn = f.state.pool.acquire().await.unwrap();
    retention::liked_by(&mut conn, &f.account, id).await;
    server::store::prefetch::enqueue(
        &mut conn,
        f.account.id,
        &[netease(id)],
        &quality(),
    )
    .await
    .expect("入队失败");
    server::store::prefetch::Job {
        platform: "netease".to_owned(),
        track_id: id.to_owned(),
        account_id: f.account.id,
        attempts: 1,
    }
}

async fn job_state(
    f: &Fixture,
    id: &str,
) -> Option<String> {
    sqlx::query_scalar(
        "SELECT state FROM prefetch_jobs WHERE track_id = $1",
    )
    .bind(id)
    .fetch_optional(&f.state.pool)
    .await
    .expect("查队列失败")
}
