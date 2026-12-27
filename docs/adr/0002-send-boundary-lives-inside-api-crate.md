# `Send` 边界关在 `api` crate 内部,`app-core` 的 future 不要求 `Send`

客户端用多线程 tokio runtime 跑 IO,但 `crates/app-core` 里的 `async fn` **不要求 `Send`**,
由 UI 线程上的 `spawn_local` 驱动。需要 `Send` 的只有 `crates/api` 内部丢给后台 runtime 的那些 future。

## 为什么

`Send` 不是「异步」带来的,是 `tokio::spawn`(多线程 runtime)带来的。让 `app-core` 的 future 直接被 spawn,
`Send` 就成了它每个 `async fn` 的隐含约束。

`app-core` 是纯规则层,不该有隐式的时间源和 IO:随机种子这类输入由调用方传进来(`Queue::next(seed)`),
网络由调用方注入闭包,同一份输入永远得出同一个答案。单测不必 sleep、不必 mock,测的就是规则本身。

`api` 对外的 `async fn` 不带平台差异(`pub async fn health() -> Result<HealthDto, ApiError>`),
差异到 `platform` 模块为止。`audio`、`syncplay` 同样各自把自己的 runtime 关在内部,彼此不共用。
`api` 里的 wasm 分支随 web 端废弃而冻结,新代码不必兼容它。

## 代价

`app-core` 的逻辑始终跑在 UI 线程上。重 CPU 的计算必须**显式**丢给线程池(`api::off_thread`),
不能指望多线程 runtime 自动帮忙。这是逐调用点的决定,我们认为这样更好。

## 连带约束

`api` 中跨线程边界的类型必须是 `Send`。`contract` 的 DTO 天然满足。
**不要在这些类型里放 `Rc`**,放了这条路当场断掉。

## `app-core` 不依赖 `api`

为了脱离网络单测,取数必须可注入:

```rust
pub async fn refresh<Fetch, Fut, Error>(health: &RefCell<Health>, fetch: Fetch)
where Fetch: FnOnce() -> Fut, Fut: Future<Output = Result<HealthDto, Error>>, Error: fmt::Display
```

一旦注入,`app-core` 只需要 `contract` 里的 DTO。`ui` 是把二者接起来的组装点:

```
apps/*  →  ui  →  ┬─ app-core ─┐
                  └─ api ──────┴─→ contract
```

## 检查

`cargo xtask boundaries` 的「app-core 不碰时钟、线程、文件系统」逐个源文件扫
`SystemTime`、`Instant::now`、`thread::spawn`、`std::fs`,注释行除外。
