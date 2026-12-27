//! 假封面主机加假程序。程序是 `/bin/sh`,「模型」就是脚本:真模型一次都不跑。

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use axum::Router;
use axum::response::Redirect;
use axum::routing::get;
use futures_util::future::join_all;
use similar_asserts::assert_eq;

use super::engine::Bounds;
use super::*;
use crate::routes::testing::{self, MemoryObjects};

const MIB: usize = 1024 * 1024;

/// 假程序交出来的图:只有文件头像 PNG。
const MAP: &[u8] = b"\x89PNG\r\n\x1a\nmap";

/// 读完图、记一笔、交出 [`MAP`]。
const DRAW: &str = r#"cat > /dev/null
echo run >> "$0.runs"
printf '\211PNG\r\n\032\nmap'
"#;

/// 读完图、记下进程号,然后一直不动。
const HANG: &str = r#"cat > /dev/null
echo $$ > "$0.tmp"
mv "$0.tmp" "$0.pid"
exec sleep 60
"#;

/// 宽松到碰不着的上限。要验哪一条,就只收紧那一条。
const LOOSE: Patience = Patience {
    waiting: 8,
    queue: Duration::from_secs(20),
    answer: Duration::from_secs(20),
};
const ROOMY: Bounds = Bounds {
    memory: 512 * MIB as u64,
    run: Duration::from_secs(20),
};

struct Desk {
    dir: tempfile::TempDir,
    objects: Arc<MemoryObjects>,
    /// 假主机被要过几次封面。
    asked: Arc<AtomicUsize>,
    maps: DepthMaps,
}

impl Desk {
    async fn open(
        script: &str,
        patience: Patience,
        bounds: Bounds,
    ) -> Self {
        let dir = tempfile::tempdir().expect("建临时目录");
        let asked = Arc::new(AtomicUsize::new(0));
        let objects = Arc::new(MemoryObjects::default());
        let workshop = Workshop {
            source: Source::at(cover_host(&asked).await),
            engine: Engine::new(
                PathBuf::from("/bin/sh"),
                dir.path().join("script"),
                bounds,
            ),
        };
        let desk = Self {
            maps: DepthMaps::new(
                Some(workshop),
                Some(objects.clone()),
                patience,
            ),
            dir,
            objects,
            asked,
        };
        desk.rewrite(script);
        desk
    }

    fn rewrite(&self, script: &str) {
        std::fs::write(
            self.dir.path().join("script"),
            script,
        )
        .expect("写脚本");
    }

    /// 脚本在自己旁边留下的 `script.<name>`。
    fn left(&self, name: &str) -> Option<String> {
        let path =
            self.dir.path().join(format!("script.{name}"));
        std::fs::read_to_string(path).ok()
    }

    fn runs(&self) -> usize {
        self.left("runs")
            .map_or(0, |runs| runs.lines().count())
    }

    fn asked(&self) -> usize {
        self.asked.load(Ordering::SeqCst)
    }

    async fn ask(&self, path: &str) -> Outcome {
        self.maps.map(cover(path)).await
    }

    /// 在后台问一张,交回可以中途放弃的把手。
    fn ask_aside(
        &self,
        path: &str,
    ) -> tokio::task::JoinHandle<Outcome> {
        let maps = self.maps.clone();
        let cover = cover(path);
        tokio::spawn(async move { maps.map(cover).await })
    }

    /// 等 [`HANG`] 起来,交回它的进程号。
    async fn hanging(&self) -> String {
        let pid = || self.left("pid");
        until("子进程起来", || pid().is_some()).await;
        pid().unwrap_or_default().trim().to_owned()
    }
}

fn cover(path: &str) -> Cover {
    Cover::parse(&format!(
        "https://p2.music.126.net{path}?param=300y300"
    ))
    .expect("是网易云的地址")
}

fn drawn() -> Outcome {
    Ok(Bytes::from_static(MAP))
}

fn alive(pid: &str) -> bool {
    std::path::Path::new("/proc").join(pid).exists()
}

/// 等到 `done`,最多十秒。
async fn until(what: &str, done: impl Fn() -> bool) {
    for _ in 0..1000 {
        if done() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("等不到:{what}");
}

/// 假的网易云图片主机:`/gone` 没有,`/moved` 跳走,`/huge` 太大,其余都给一张。
async fn cover_host(asked: &Arc<AtomicUsize>) -> String {
    let count = asked.clone();
    let app = Router::new()
        .route(
            "/gone",
            get(|| async { StatusCode::NOT_FOUND }),
        )
        .route(
            "/moved",
            get(|| async { Redirect::temporary("/a") }),
        )
        .route(
            "/huge",
            get(|| async { vec![0_u8; 2 * MIB + 1] }),
        )
        .fallback(|| async { "picture" })
        .layer(axum::middleware::from_fn(
            move |request: axum::extract::Request,
                  next: axum::middleware::Next| {
                count.fetch_add(1, Ordering::SeqCst);
                next.run(request)
            },
        ));
    testing::listen(app).await
}

/// 算过一次就存着:再问不起子进程,也不再取封面。
#[tokio::test]
async fn a_map_is_computed_once_and_then_kept() {
    let desk = Desk::open(DRAW, LOOSE, ROOMY).await;

    assert_eq!(desk.ask("/a").await, drawn());
    assert_eq!(
        desk.objects.get(&cover("/a").key()).as_deref(),
        Some(MAP)
    );
    assert_eq!(desk.ask("/a").await, drawn());
    assert_eq!((desk.runs(), desk.asked()), (1, 1));
}

/// 没配对象存储照样能算,只是每次都算。
#[tokio::test]
async fn without_a_store_it_still_computes() {
    let mut desk = Desk::open(DRAW, LOOSE, ROOMY).await;
    let inner = Arc::get_mut(&mut desk.maps.0)
        .expect("没有别人拿着");
    inner.objects = None;

    assert_eq!(desk.ask("/a").await, drawn());
    assert_eq!(desk.ask("/a").await, drawn());
    assert_eq!(desk.runs(), 2);
}

/// 没有程序或模型:存着的照给,别的一律「没有」。
#[tokio::test]
async fn without_a_model_only_kept_maps_are_served() {
    let desk = Desk::open(DRAW, LOOSE, ROOMY).await;
    assert_eq!(desk.ask("/a").await, drawn());

    let bare = DepthMaps::new(
        None,
        Some(desk.objects.clone()),
        LOOSE,
    );
    assert_eq!(bare.map(cover("/a")).await, drawn());
    assert_eq!(
        bare.map(cover("/b")).await,
        Err(Refusal::Unfit)
    );
}

#[tokio::test]
async fn the_same_cover_asked_together_is_computed_once() {
    let desk = Desk::open(
        &format!("sleep 0.3\n{DRAW}"),
        LOOSE,
        ROOMY,
    )
    .await;

    let answers =
        join_all((0..5).map(|_| desk.ask("/a"))).await;

    assert_eq!(answers, vec![drawn(); 5]);
    assert_eq!((desk.runs(), desk.asked()), (1, 1));
}

/// 不同的封面一张一张来。`mkdir` 是原子的:目录还在就说明上一个没走。
#[tokio::test]
async fn only_one_program_runs_at_a_time() {
    let script = format!(
        r#"mkdir "$0.busy" || echo overlap >> "$0.overlap"
sleep 0.1
rmdir "$0.busy"
{DRAW}"#
    );
    let desk = Desk::open(&script, LOOSE, ROOMY).await;

    let answers = join_all(
        ["/a", "/b", "/c", "/d"].map(|path| desk.ask(path)),
    )
    .await;

    assert_eq!(answers, vec![drawn(); 4]);
    assert_eq!(desk.runs(), 4);
    assert_eq!(desk.left("overlap"), None);
}

/// 队满了立刻答忙,连封面都不去取。
#[tokio::test]
async fn a_full_queue_answers_busy_at_once() {
    let patience = Patience {
        waiting: 0,
        ..LOOSE
    };
    let desk = Desk::open(HANG, patience, ROOMY).await;
    let running = desk.ask_aside("/a");
    desk.hanging().await;

    let started = Instant::now();
    assert_eq!(desk.ask("/b").await, Err(Refusal::Busy));
    assert!(started.elapsed() < Duration::from_secs(5));
    assert_eq!(desk.asked(), 1);
    running.abort();
}

/// 轮不到的不会一直等。
#[tokio::test]
async fn waiting_too_long_is_busy() {
    let patience = Patience {
        queue: Duration::from_millis(50),
        ..LOOSE
    };
    let desk = Desk::open(HANG, patience, ROOMY).await;
    let running = desk.ask_aside("/a");
    desk.hanging().await;

    assert_eq!(desk.ask("/b").await, Err(Refusal::Busy));
    running.abort();
}

/// 等的人走了就让出位子;正在算的人走了,子进程跟着死,下一张接着算。
#[tokio::test]
async fn leaving_gives_up_the_place_and_kills_the_program()
{
    let desk = Desk::open(HANG, LOOSE, ROOMY).await;
    let free = || desk.maps.0.admission.available_permits();
    let all = free();

    let running = desk.ask_aside("/a");
    let pid = desk.hanging().await;
    let waiting = desk.ask_aside("/b");
    until("第二张排上队", || free() == all - 2).await;

    waiting.abort();
    until("等的让出位子", || free() == all - 1).await;
    assert!(alive(&pid), "走的是等的那个,算的不该受牵连");

    desk.rewrite(DRAW);
    running.abort();
    until("子进程死透", || !alive(&pid)).await;
    assert_eq!(desk.ask("/c").await, drawn());
}

/// 一起问的几个人里走掉一个,剩下的照样等得到。
#[tokio::test]
async fn one_of_several_askers_may_leave() {
    let desk = Desk::open(
        &format!("sleep 0.5\n{DRAW}"),
        LOOSE,
        ROOMY,
    )
    .await;
    let first = desk.ask_aside("/a");
    until("开始办了", || desk.asked() == 1).await;
    let second = desk.ask_aside("/a");
    tokio::time::sleep(Duration::from_millis(100)).await;

    first.abort();

    assert_eq!(second.await.expect("没被取消"), drawn());
    assert_eq!(desk.runs(), 1);
}

/// 算得比客户端等得久:先答忙,活不停,再来问就有。
#[tokio::test]
async fn a_slow_map_is_ready_for_the_next_ask() {
    let patience = Patience {
        answer: Duration::from_millis(100),
        ..LOOSE
    };
    let desk = Desk::open(
        &format!("sleep 0.5\n{DRAW}"),
        patience,
        ROOMY,
    )
    .await;

    assert_eq!(desk.ask("/a").await, Err(Refusal::Busy));
    until("算完存好", || {
        desk.objects.get(&cover("/a").key()).is_some()
    })
    .await;
    assert_eq!(desk.ask("/a").await, drawn());
    assert_eq!(desk.runs(), 1);
}

/// 程序说图不对(65):记住,不再取也不再算。
#[tokio::test]
async fn an_unfit_picture_is_remembered() {
    let desk = Desk::open(
        "cat > /dev/null\necho run >> \"$0.runs\"\nexit 65",
        LOOSE,
        ROOMY,
    )
    .await;

    for _ in 0..2 {
        assert_eq!(
            desk.ask("/a").await,
            Err(Refusal::Unfit)
        );
    }
    assert_eq!((desk.runs(), desk.asked()), (1, 1));
}

/// 大过上限的封面不交给程序,也记住。
#[tokio::test]
async fn a_huge_cover_is_unfit() {
    let desk = Desk::open(DRAW, LOOSE, ROOMY).await;

    for _ in 0..2 {
        assert_eq!(
            desk.ask("/huge").await,
            Err(Refusal::Unfit)
        );
    }
    assert_eq!((desk.runs(), desk.asked()), (0, 1));
}

/// 没取到不算「算不了」:下次照样去取。跳转不跟,`/moved` 指着的那张没人去要。
#[tokio::test]
async fn a_failed_fetch_is_not_remembered() {
    let desk = Desk::open(DRAW, LOOSE, ROOMY).await;

    for path in ["/gone", "/gone", "/moved", "/moved"] {
        assert_eq!(
            desk.ask(path).await,
            Err(Refusal::Upstream)
        );
    }
    assert_eq!((desk.runs(), desk.asked()), (0, 4));
}

/// 程序自己出错、或者交出来的不是 PNG:不存,也不赖到图头上,修好了就能算。
#[tokio::test]
async fn a_faulty_program_does_not_condemn_the_cover() {
    let desk = Desk::open("", LOOSE, ROOMY).await;

    for fault in [
        "cat > /dev/null\necho boom >&2\nexit 70",
        "cat > /dev/null\nkill -ABRT $$",
        "cat > /dev/null\necho not a map",
        "cat > /dev/null",
        // 前面都对,只是没完没了
        "cat > /dev/null\nprintf '\\211PNG\\r\\n\\032\\n'\nexec cat /dev/zero",
    ] {
        desk.rewrite(fault);
        assert_eq!(
            desk.ask("/a").await,
            Err(Refusal::Broken),
            "{fault}"
        );
        assert_eq!(
            desk.objects.get(&cover("/a").key()),
            None
        );
    }
    desk.rewrite(DRAW);
    assert_eq!(desk.ask("/a").await, drawn());
}

/// 话再多也不会卡住:stderr 只留一截,其余读掉。管道一般只装得下 64 KB。
#[tokio::test]
async fn a_chatty_program_does_not_stall() {
    let desk = Desk::open(
        &format!("head -c 1000000 /dev/zero >&2\n{DRAW}"),
        LOOSE,
        ROOMY,
    )
    .await;

    assert_eq!(desk.ask("/a").await, drawn());
}

/// 到点就杀,答复回来时已经收完尸;之后照常算别的。
#[tokio::test]
async fn a_program_past_its_time_is_killed() {
    let bounds = Bounds {
        run: Duration::from_secs(2),
        ..ROOMY
    };
    let desk = Desk::open(HANG, LOOSE, bounds).await;

    assert_eq!(desk.ask("/a").await, Err(Refusal::Broken));
    let pid = desk.hanging().await;
    assert!(!alive(&pid), "{pid} 还在");

    desk.rewrite(DRAW);
    assert_eq!(desk.ask("/b").await, drawn());
}

/// 吃内存超限的只死它自己,服务端照样答话。
///
/// 脚本把一个串翻倍到 256 MiB,上限给 64 MiB。翻得完就会交出图来,测试因此会红。
#[tokio::test]
async fn a_program_past_its_memory_dies_alone() {
    let bounds = Bounds {
        memory: 64 * MIB as u64,
        ..ROOMY
    };
    let greedy = format!(
        r#"x=0123456789abcdef
i=0
while [ $i -lt 24 ]; do x="$x$x"; i=$((i + 1)); done
{DRAW}"#
    );
    // 上限要读到 stdin 之后才一定设好了
    let greedy = format!("cat > /dev/null\n{greedy}");
    let desk = Desk::open(&greedy, LOOSE, bounds).await;

    assert_eq!(desk.ask("/a").await, Err(Refusal::Broken));
    assert_eq!(desk.runs(), 0, "该在翻倍的路上就死");

    desk.rewrite(DRAW);
    assert_eq!(desk.ask("/a").await, drawn());
}

/// 从子进程那头看,几道闸都真的设上了,服务端的环境也没带过去。
#[tokio::test]
async fn the_program_is_confined_from_outside() {
    let desk = Desk::open(
        &format!(
            r#"{DRAW}
grep 'Max data size' /proc/$$/limits > "$0.data"
cat /proc/$$/oom_score_adj > "$0.oom"
cut -d' ' -f19 /proc/$$/stat > "$0.nice"
env > "$0.env"
"#
        ),
        LOOSE,
        ROOMY,
    )
    .await;
    assert_eq!(desk.ask("/a").await, drawn());

    let left =
        |name| desk.left(name).expect("脚本该留下它");
    let limits: Vec<String> = left("data")
        .split_whitespace()
        .skip(3)
        .take(2)
        .map(str::to_owned)
        .collect();
    assert_eq!(limits, ["536870912", "536870912"]);
    assert_eq!(left("oom").trim(), "1000");
    // 测试本身可能就跑在更低的优先级上(just agent-test)
    let nice: i32 =
        left("nice").trim().parse().expect("是个数");
    assert!(nice >= 10, "{nice}");

    let env = left("env");
    assert!(env.contains("MALLOC_ARENA_MAX=1"), "{env}");
    // cargo 给测试进程设的,拿它当服务端自己的变量
    assert!(
        std::env::var_os("CARGO_MANIFEST_DIR").is_some()
    );
    assert!(!env.contains("CARGO_MANIFEST_DIR"), "{env}");
}

/// 客户端按这两样分:503 的 `depth_busy` 再问,其余算没有。
#[test]
fn each_refusal_has_its_own_answer() {
    let said = |refusal| {
        let (status, Json(body)) = answer(refusal);
        (status.as_u16(), body.code)
    };
    assert_eq!(
        said(Refusal::Unfit),
        (404, "not_found".to_owned())
    );
    assert_eq!(
        said(Refusal::Busy),
        (503, "depth_busy".to_owned())
    );
    assert_eq!(
        said(Refusal::Upstream),
        (502, "upstream_failed".to_owned())
    );
    assert_eq!(
        said(Refusal::Broken),
        (500, "internal".to_owned())
    );
}

/// 走真的路由:没登录 401;登录了,别处的地址 400,算得出的给 PNG。
#[tokio::test]
async fn the_route_wants_a_login_and_a_netease_cover() {
    let desk = Desk::open(DRAW, LOOSE, ROOMY).await;
    let pool = testing::pool().await;
    let account =
        testing::fresh_account(&pool, "covers-depth").await;
    let state = AppState {
        depth: desk.maps.clone(),
        ..testing::state(
            pool,
            testing::unreachable_upstream(),
        )
    };
    let app = Router::new()
        .route("/covers/depth", get(depth))
        .with_state(state.clone());
    let base = testing::listen(app).await;

    let ours =
        "https%3A%2F%2Fp1.music.126.net%2Fa%3Fparam%3D3y3";
    let anonymous = reqwest::get(format!(
        "{base}/covers/depth?url={ours}"
    ))
    .await
    .expect("连不上被测服务");
    assert_eq!(anonymous.status().as_u16(), 401);
    assert_eq!(desk.asked(), 0);

    let ask = |url: &str| {
        depth(
            State(state.clone()),
            account.clone(),
            Query(Ask {
                url: url.to_owned(),
            }),
        )
    };
    let Err((status, _)) =
        ask("http://127.0.0.1:3000/health").await
    else {
        panic!("别处的地址不该被取");
    };
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let map = ask("https://p1.music.126.net/a?param=3y3")
        .await
        .expect("该给出图");
    assert_eq!(
        map.headers()[header::CONTENT_TYPE],
        "image/png"
    );
    let body = axum::body::to_bytes(map.into_body(), MIB)
        .await
        .expect("读得出响应体");
    assert_eq!(body, MAP);
}
