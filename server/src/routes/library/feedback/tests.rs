//! 赞踩路由的测试(#157)。不问网易云 —— 这张表独立于红心与目录。

use axum::extract::{Path, State};
use axum::http::StatusCode;
use contract::{FeedbackDto, SetFeedbackDto};
use server::error::Failure;
use server::store::account::Account;
use similar_asserts::assert_eq;

use crate::AppState;
use crate::routes::testing::{self, track_id};

use super::{clear_feedback, get_feedback, set_feedback};

/// 一个账号与一首还没表过态的歌。
struct Fixture {
    state: AppState,
    account: Account,
    song: String,
}

impl Fixture {
    async fn new(case: &str) -> Self {
        let pool = testing::pool().await;
        let account =
            testing::fresh_account(&pool, case).await;
        Self {
            state: testing::state(
                pool,
                testing::unreachable_upstream(),
            ),
            account,
            song: track_id(case, 1),
        }
    }

    async fn set(
        &self,
        verdict: i16,
    ) -> Result<StatusCode, Failure> {
        set_feedback(
            State(self.state.clone()),
            self.account.clone(),
            Path(self.song.clone()),
            axum::Json(SetFeedbackDto { verdict }),
        )
        .await
    }

    async fn clear(&self) -> StatusCode {
        clear_feedback(
            State(self.state.clone()),
            self.account.clone(),
            Path(self.song.clone()),
        )
        .await
        .expect("取消该成功")
    }

    async fn read(&self) -> FeedbackDto {
        get_feedback(
            State(self.state.clone()),
            self.account.clone(),
            Path(self.song.clone()),
        )
        .await
        .expect("该读得到")
        .0
    }
}

/// 点赞 → 再点踩(覆盖成 -1)→ 再点一次踩(取消,行消失)。
/// 与 issue #157 的验收步骤同形。
#[tokio::test]
async fn like_then_dislike_then_cancel() {
    let f = Fixture::new("fb_toggle").await;

    f.set(1).await.expect("点赞该成功");
    assert_eq!(f.read().await.verdict, Some(1));

    f.set(-1).await.expect("点踩该覆盖成 -1");
    assert_eq!(f.read().await.verdict, Some(-1));

    assert_eq!(f.clear().await, StatusCode::NO_CONTENT);
    assert_eq!(f.read().await.verdict, None);
}

/// 取消一首本来就没表过态的歌不报错 —— 与红心同一个理由(两次的意图是同一个)。
#[tokio::test]
async fn cancelling_untouched_track_is_a_noop() {
    let f = Fixture::new("fb_noop_cancel").await;

    assert_eq!(f.clear().await, StatusCode::NO_CONTENT);
}

/// 特别喜欢(ADR 0042):设得上、读得回;再点赞就覆盖成 1,与赞踩同一套覆盖语义。
#[tokio::test]
async fn love_is_a_level_that_other_levels_replace() {
    let f = Fixture::new("fb_love").await;

    f.set(2).await.expect("特别喜欢该成功");
    assert_eq!(f.read().await.verdict, Some(2));

    f.set(1).await.expect("改成赞该成功");
    assert_eq!(f.read().await.verdict, Some(1));
}

/// 值域之外的(0、3)拒掉:未表态走 `DELETE`,不靠一个特殊值。
#[tokio::test]
async fn verdicts_outside_the_levels_are_rejected() {
    let f = Fixture::new("fb_out_of_range").await;

    for verdict in [0, 3, -2] {
        assert!(
            f.set(verdict).await.is_err(),
            "{verdict} 不该设得上"
        );
    }
}

/// 表态之后读回来的喜爱度就是那一档的锚(ADR 0042),取消了回到 0。
#[tokio::test]
async fn the_score_follows_the_verdict() {
    let f = Fixture::new("fb_score").await;

    assert_eq!(f.read().await.score, Some(0));
    for (verdict, score) in [(1, 400), (2, 800), (-1, -600)]
    {
        f.set(verdict).await.expect("表态该成功");
        assert_eq!(f.read().await.score, Some(score));
    }
    f.clear().await;
    assert_eq!(f.read().await.score, Some(0));
}
