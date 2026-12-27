//! 平台没有音源的红心(用户 2026-12-27):补存时标成 `no_source`,点播时当场说「暂无音源」、
//! 不再问上游,哪天取到了标记自己消失。

use axum::http::StatusCode;
use similar_asserts::assert_eq;
use tonic::Code;

use super::*;

/// 同一副夹具,上游改成以 `code` 拒绝取源。
async fn refusing(f: &Fixture, code: Code) -> AppState {
    testing::with_upstream(
        &f.state,
        testing::serve(FakeUpstream {
            play_refusal: Some(code),
            ..f.fake.clone()
        })
        .await,
    )
}

/// 排上这首,由 worker 对着以 `code` 拒绝的上游办一次。交回那个任务与那个上游。
async fn run_refused(
    f: &Fixture,
    id: &str,
    code: Code,
) -> (server::store::prefetch::Job, AppState) {
    let job = queued(f, id).await;
    let refused = refusing(f, code).await;
    crate::routes::play::prefetch::run(&refused, &job)
        .await;
    (job, refused)
}

/// 点播这首,被拒时交回状态码与那句话。
async fn play_refused(
    state: &AppState,
    account: &Account,
    id: &str,
) -> (StatusCode, String) {
    let (status, Json(body)) = crate::routes::play::play(
        State(state.clone()),
        account.clone(),
        axum::extract::Path(id.to_owned()),
    )
    .await
    .expect_err("放不出来的歌");
    (status, body.message)
}

#[tokio::test]
async fn a_job_without_a_source_is_marked_until_one_appears()
 {
    let f = fixture("ns_job", false).await;
    let id = testing::track_id("ns_job", 1);
    let (job, _) =
        run_refused(&f, &id, Code::NotFound).await;
    assert_eq!(
        job_state(&f, &id).await.as_deref(),
        Some("no_source")
    );
    let stats = super::super::stats(
        State(f.state.clone()),
        f.account.clone(),
    )
    .await
    .expect("统计应当取得到")
    .0;
    assert!(stats.no_source >= 1);

    crate::routes::play::prefetch::run(&f.state, &job)
        .await;
    assert_eq!(job_state(&f, &id).await, None);
    assert!(row(&f.state, &id).await.is_some());
}

/// 风控(400、502)与断网不是「没有音源」,照旧退避重试。
#[tokio::test]
async fn other_refusals_are_ordinary_failures() {
    let f = fixture("ns_other", false).await;
    for (n, code) in [
        Code::InvalidArgument,
        Code::Internal,
        Code::Unavailable,
        Code::Unauthenticated,
    ]
    .into_iter()
    .enumerate()
    {
        let id = testing::track_id("ns_other", n);
        run_refused(&f, &id, code).await;
        assert_eq!(
            job_state(&f, &id).await.as_deref(),
            Some("queued"),
            "{code:?}"
        );
    }
}

/// 手上有一份有损的归档:平台后来没了音源也不标,那首照样从归档放。
#[tokio::test]
async fn an_archived_track_is_never_marked() {
    let f = fixture_with("ns_kept", audio(), lossy()).await;
    let id = testing::track_id("ns_kept", 1);
    archive_liked(&f, &id).await;

    let (_, none) =
        run_refused(&f, &id, Code::NotFound).await;

    assert_eq!(job_state(&f, &id).await, None);
    assert!(
        play_url(&none, &f.account, &id)
            .await
            .starts_with("memory://")
    );
}

/// 红心第一次点就遇到没有音源:当场记下,第二次不问上游。
#[tokio::test]
async fn a_liked_track_without_a_source_is_asked_once() {
    let f = fixture("ns_play", false).await;
    let id = testing::track_id("ns_play", 1);
    like(&f, &id).await;
    let none = refusing(&f, Code::NotFound).await;
    let refusal =
        (StatusCode::NOT_FOUND, "暂无音源".to_owned());

    assert_eq!(
        play_refused(&none, &f.account, &id).await,
        refusal
    );
    assert_eq!(
        job_state(&f, &id).await.as_deref(),
        Some("no_source")
    );
    assert_eq!(
        play_refused(&none, &f.account, &id).await,
        refusal
    );
    assert_eq!(f.fake.play_asks(), 1);
}

/// 同一首在没点红心的账号那里一切照旧:每次都问上游,交回上游那句话。
#[tokio::test]
async fn an_unliked_track_still_asks_upstream() {
    let f = fixture("ns_plain", false).await;
    let other = testing::fresh_account(
        &f.state.pool,
        "ns_plain_other",
    )
    .await;
    let id = testing::track_id("ns_plain", 1);
    like(&f, &id).await;
    let none = refusing(&f, Code::NotFound).await;
    play_refused(&none, &f.account, &id).await;

    for asked in [2, 3] {
        assert_eq!(
            play_refused(&none, &other, &id).await,
            (
                StatusCode::NOT_FOUND,
                "netease: 无可播放源".to_owned()
            )
        );
        assert_eq!(f.fake.play_asks(), asked);
    }
}
