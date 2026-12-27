# 客户端与服务端只共享线上格式,不共享领域模型

服务端与客户端同处一个 workspace,共享一个 `contract` crate。它放请求体、响应体、错误码和协议版本号,
**默认不放领域规则**。两侧各自维护自己的领域模型(`crates/app-core` 与 `server/`),只在 `contract` 处相遇。

例外是两端必须同一个口径、且不做 IO 的纯函数,如屏蔽规则匹配 `block_hits`(连同它的 Unicode 规范化,#181)
和下载文件名 `download_file_name`。

## 为什么

共享领域模型会把两个截然不同的约束绑在一起:

- `app-core` 是纯规则层,不碰时钟、文件系统和线程(见 0002)。
- `server` 需要事务、连接池、DB 映射。

服务端往共享的领域 crate 里加一个 `sqlx::FromRow`,客户端就被拖进数据库依赖。这件事**不会在服务端那一侧暴露**,
只在客户端那一侧炸,而那个人还得回头去弄懂为什么一个领域规则里有数据库代码。

代价是接受一定的重复:有些规则两侧各写一遍。这是自觉支付的成本。

## 强制约束

`crates/contract` 只依赖 `serde` 生态与 Unicode 纯计算的 no-IO crate。
**永远不许出现 `tokio`、`sqlx`、`reqwest`、`axum`。**
`cargo xtask boundaries` 检查这一条(连 `hyper` 一起禁),CI 与 `just ci` 都跑。
