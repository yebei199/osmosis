//! `GET /covers/depth?url=` —— 一张网易云封面的远近图,8 位灰度 PNG,255 最近(ADR 0049)。
//!
//! 算过的在对象存储里;没算过的取来封面,起一个子进程现算。这条路宁可答「忙」,也不拖累
//! 别的请求:全进程同一时刻只算一张,排队有上限,内存与时限由 [`engine`] 从外面卡住。

mod cover;
mod engine;
mod refused;
#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use axum::Json;
use axum::extract::{Query, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use bytes::Bytes;
use contract::ErrorDto;
use futures_util::FutureExt;
use futures_util::future::{BoxFuture, Shared, WeakShared};
use serde::Deserialize;
use tokio::sync::Semaphore;
use tokio::time::timeout;

use server::error::{AppError, Failure, map_error};
use server::objects::{Objects, whole};
use server::store::account::Account;

use crate::AppState;
use cover::{Cover, Fetched, Source};
use engine::{Engine, MAX_MAP, Ran};
use refused::Refused;

/// 存一张远近图最多等多久。没存上只是下次重算,不值得让人多等。
const KEEP_WITHIN: Duration = Duration::from_secs(5);

/// 排队与等待的几个上限。
#[derive(Clone, Copy)]
struct Patience {
    /// 除了正在算的那张,最多还有几张在等。
    waiting: usize,
    /// 一张最多等多久轮到它。
    queue: Duration,
    /// 一个请求最多等多久才答。
    answer: Duration,
}

impl Patience {
    const TUNED: Self = Self {
        // 五秒里轮得到的就这么几张(x86 上一张 1.3 秒),再多也是白等。
        waiting: 4,
        queue: Duration::from_secs(5),
        // 客户端 10 秒收不到字节就断开,而且当成「没有」、这首不再问。
        // 赶在那之前答忙,它 4 秒后会再来(crates/ui 的 RETRY_AFTER)。
        answer: Duration::from_secs(8),
    };
}

/// 没给出远近图的原因。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Refusal {
    /// 这张算不了。
    Unfit,
    /// 眼下忙,过一会儿再问。
    Busy,
    /// 封面没取到。
    Upstream,
    /// 算的那一步自己坏了。
    Broken,
}

type Outcome = Result<Bytes, Refusal>;
type Flight = BoxFuture<'static, Outcome>;

/// 现算一张要的两样:从哪取封面、用什么算。
struct Workshop {
    source: Source,
    engine: Engine,
}

struct Inner {
    /// 没有就只交付已经存着的。
    workshop: Option<Workshop>,
    objects: Option<Arc<dyn Objects>>,
    patience: Patience,
    /// 正在算的与在等的,一共几张。
    admission: Semaphore,
    /// 只有一个:拿到它的那张才能起子进程。
    slot: Arc<Semaphore>,
    refused: Mutex<Refused>,
    /// 正在办的,按对象键。只留弱引用:等的人都走了,那件事就停下。
    flights: Mutex<HashMap<String, WeakShared<Flight>>>,
}

#[derive(Clone)]
pub(crate) struct DepthMaps(Arc<Inner>);

/// 不能现算、也没有存处。测试用不到远近图时就是它。
impl Default for DepthMaps {
    fn default() -> Self {
        Self::new(None, None, Patience::TUNED)
    }
}

impl DepthMaps {
    /// 程序与模型的位置由环境变量给,默认是镜像里的位置。缺一样就不现算,服务照常启动。
    pub(crate) fn from_env(
        objects: Option<Arc<dyn Objects>>,
    ) -> Self {
        let workshop =
            Engine::from_env().map(|engine| Workshop {
                source: Source::netease(),
                engine,
            });
        Self::new(workshop, objects, Patience::TUNED)
    }

    fn new(
        workshop: Option<Workshop>,
        objects: Option<Arc<dyn Objects>>,
        patience: Patience,
    ) -> Self {
        Self(Arc::new(Inner {
            workshop,
            objects,
            patience,
            admission: Semaphore::new(1 + patience.waiting),
            slot: Arc::new(Semaphore::new(1)),
            refused: Mutex::default(),
            flights: Mutex::default(),
        }))
    }

    async fn map(&self, cover: Cover) -> Outcome {
        let key = cover.key();
        if self.is_refused(&key) {
            return Err(Refusal::Unfit);
        }
        let flight = self.join(key, cover);
        let answer = self.0.patience.answer;
        match timeout(answer, flight.clone()).await {
            Ok(outcome) => outcome,
            Err(_) => {
                // 已经等了这么久,让它算完存起来,客户端再来就有。它自己每一步都有时限。
                tokio::spawn(flight);
                Err(Refusal::Busy)
            }
        }
    }

    fn is_refused(&self, key: &str) -> bool {
        self.0
            .refused
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .contains(key, Instant::now())
    }

    fn refuse(&self, key: &str) -> Refusal {
        self.0
            .refused
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(key.to_owned(), Instant::now());
        Refusal::Unfit
    }

    /// 同一张图正有人在问就搭他的,没有才新起一趟。
    fn join(
        &self,
        key: String,
        cover: Cover,
    ) -> Shared<Flight> {
        let mut flights = self
            .0
            .flights
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(flight) =
            flights.get(&key).and_then(WeakShared::upgrade)
        {
            return flight;
        }
        flights.retain(|_, weak| weak.upgrade().is_some());

        let this = self.clone();
        let name = key.clone();
        let flight =
            async move { this.produce(&key, &cover).await }
                .boxed()
                .shared();
        if let Some(weak) = flight.downgrade() {
            flights.insert(name, weak);
        }
        flight
    }

    async fn produce(
        &self,
        key: &str,
        cover: &Cover,
    ) -> Outcome {
        if let Some(map) = self.stored(key).await {
            return Ok(map);
        }
        let map = self.compute(key, cover).await?;
        self.keep(key, &map).await;
        Ok(map)
    }

    async fn stored(&self, key: &str) -> Option<Bytes> {
        let objects = self.0.objects.as_ref()?;
        objects
            .get(key, MAX_MAP)
            .await
            .inspect_err(|err| {
                tracing::warn!(%err, "读不了存着的远近图,重算");
            })
            .ok()?
            .map(Bytes::from)
    }

    /// 先占位再取封面:排队的人手里各有一张封面,占位的数目就是这份内存的上限。
    async fn compute(
        &self,
        key: &str,
        cover: &Cover,
    ) -> Outcome {
        let workshop = self
            .0
            .workshop
            .as_ref()
            .ok_or(Refusal::Unfit)?;
        let _admitted = self
            .0
            .admission
            .try_acquire()
            .map_err(|_| Refusal::Busy)?;
        let picture =
            match workshop.source.fetch(cover).await {
                Fetched::Picture(picture) => picture,
                Fetched::TooLarge => {
                    return Err(self.refuse(key));
                }
                Fetched::Failed => {
                    return Err(Refusal::Upstream);
                }
            };
        let slot = timeout(
            self.0.patience.queue,
            self.0.slot.clone().acquire_owned(),
        )
        .await
        .map_err(|_| Refusal::Busy)?
        .map_err(|_| Refusal::Broken)?;
        match workshop.engine.run(picture, slot).await {
            Ran::Map(map) => Ok(map.into()),
            Ran::Unfit => Err(self.refuse(key)),
            Ran::Failed => Err(Refusal::Broken),
        }
    }

    async fn keep(&self, key: &str, map: &Bytes) {
        let Some(objects) = &self.0.objects else {
            return;
        };
        let put = objects.put(
            key,
            whole(map.clone()),
            map.len() as u64,
            "image/png",
        );
        let kept = timeout(KEEP_WITHIN, put)
            .await
            .unwrap_or_else(|_| Err("超时".to_owned()));
        if let Err(err) = kept {
            tracing::warn!(%err, "远近图没存上,下次重算");
        }
    }
}

#[derive(Deserialize)]
pub(crate) struct Ask {
    url: String,
}

/// 要登录,与别的目录类路由一样。
pub(crate) async fn depth(
    State(state): State<AppState>,
    _account: Account,
    Query(ask): Query<Ask>,
) -> Result<Response, Failure> {
    let cover =
        Cover::parse(&ask.url).ok_or_else(|| {
            map_error(&AppError::Invalid(
                "只认网易云的封面",
            ))
        })?;
    let map =
        state.depth.map(cover).await.map_err(answer)?;
    Ok(([(header::CONTENT_TYPE, "image/png")], map)
        .into_response())
}

/// 客户端只认两样:503 的 `depth_busy` 过一会儿再问,其余都当成没有。
fn answer(refusal: Refusal) -> Failure {
    let (status, code, message) = match refusal {
        Refusal::Unfit => (
            StatusCode::NOT_FOUND,
            "not_found",
            "这张封面没有远近图",
        ),
        Refusal::Busy => (
            StatusCode::SERVICE_UNAVAILABLE,
            "depth_busy",
            "正在算别的封面,过一会儿再问",
        ),
        Refusal::Upstream => (
            StatusCode::BAD_GATEWAY,
            "upstream_failed",
            "取不到这张封面",
        ),
        Refusal::Broken => (
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal",
            "内部错误",
        ),
    };
    (
        status,
        Json(ErrorDto {
            code: code.to_owned(),
            message: message.to_owned(),
        }),
    )
}
