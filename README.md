# Osmosis

Osmosis 是一个带 3D 视觉的音乐播放器:搜歌、边下边播、多设备遥控、歌词由封面的粒子拼成。
它建在「[Slint](https://slint.dev) UI + Bevy 3D + 同一个 wgpu device」这条多端融合
架构上:一个进程、一块显存、一条类型系统,UI 与 3D 之间什么都不隔,一份代码出
desktop / android。这条更贵的路买到了什么、还能长成什么,见
[`docs/note/vision.md`](docs/note/vision.md)。路线上还有一个应用内 AI 助手,
它也是音乐功能:把播放器已有的能力当工具调。

**端**:

| 端              | 状态                                |
|-----------------|-------------------------------------|
| linux           | 能构建、能运行                      |
| android         | 能构建、能运行(真机)                |
| web / iOS       | 冻结(2026-09-20,#105),解冻条件是用户开始用 |
| windows / macOS | 复用 `apps/desktop`,只差一个 target |

**功能**(与端正交 —— 安卓能跑不等于安卓上什么都有):

| 功能                    | 状态                                               |
|-------------------------|----------------------------------------------------|
| 音乐播放                | 能用。搜歌、边下边播、上下首、随机                 |
| 多设备播放              | 能用。几台设备一起放同一首,组里每台都能控制       |
| 3D 可视化               | 能用(desktop / android)。播放页的化字、封面实物与声音地形 |
| AI 助手                 | 未开工。形态已定:应用内助手,把播放器已有能力当工具调 |

最后一行是路线上的意图,一行代码都还没有;做不做还没定,见 [ADR 0043](docs/adr/0043-what-osmosis-carries-beyond-playback.md)。

界面有两种**版式**,由运行时窗口宽度切换(< 600px 导航在底部,否则在左侧竖栏),桌面上把窗口
拖窄就能看到移动端的样子,见 [`docs/adr/0007`](docs/adr/0007-layout-mode-by-width-not-by-platform.md)。

**提交前跑 `just ci`** —— 它逐字复述 `.github/workflows/ci.yml` 的命令序列。
CI 只在 PR 上跑,直接 push 的改动没有 CI,这是唯一的防线。

**发布**:推一个 `v*` tag(如 `v0.1.0`),再在自己的机器上 `just release <tag>`(见 [`release/`](release/README.md)),
产出 `osmosis-desktop-x86_64-linux.zst`(zstd -19 压缩)、`io.github.osmosis.desktop`、
`io.github.osmosis.svg` 与 `sha256sums.txt` 到该 tag 的 GitHub Release;
NixOS 侧由 `nixos_config` 的 `fetchurl` 钉住这份产物、解压后消费。

## 文档去哪找

| 想知道                         | 看                                                       |
|--------------------------------|----------------------------------------------------------|
| 术语的含义与边界               | [`CONTEXT.md`](CONTEXT.md)                               |
| 各部分怎样协作、代码在哪       | [`docs/architecture/`](docs/architecture/README.md)      |
| 某个选择为什么是这样           | [`docs/adr/`](docs/adr/README.md)                        |
| 哪些决定已经落实               | [`docs/changelog/`](docs/changelog/README.md)            |
| 这套选型的能力上限             | [`docs/note/vision.md`](docs/note/vision.md)             |
| UI 的设计原则与硬规则          | [`docs/design.md`](docs/design.md)                       |
| 正在做什么、接下来做什么       | [`TODO.md`](TODO.md)                                     |
| 怎么装机、调试、看界面、打 APK | [`docs/note/dev-workflow.md`](docs/note/dev-workflow.md) |
| AI 助手要先知道的结构与事实    | [`AGENTS.md`](AGENTS.md)                                 |

## 跑起来

只想看界面,一条命令,不需要后端:

```sh
just desktop-dev
```

想让它出声,四个终端。前置条件:另外 clone 一份
[bang-dream](https://github.com/yebei199/bang-dream)(把网易云等平台的加密与异构响应
收敛成统一 gRPC 接口的聚合层,协议实现取自开源播放器项目),用 `BANG_DREAM_REPO` 指向它(默认找同级目录的
`../bang-dream`),以及一次扫码登录。

```sh
just pg                      # 终端 0:Postgres(账号、本地歌单、播放事件)
just bang-dream-login        # 首次:扫码登录网易云,凭据按账号各存一份
just bang-dream              # 终端 1:gRPC,监听 127.0.0.1:50051
just server-dev              # 终端 2:axum,监听 127.0.0.1:3000;邀请码由 fnox.toml 给
just desktop-dev             # 终端 3:「Music」页搜歌、点一首出声
```

到 bang-dream 的连接是惰性的 —— 它没起来时后端照常启动,请求到来才失败并映射成 502,
两个进程因此没有启动顺序约束。**数据库不同**:连不上就不启动,因为没有它连登录都办不成,
带着一个必然 500 的服务活着只会更难查。

音乐相关的路由都要登录态(`Authorization: Bearer`),账号由 `/register` 与 `/login`
取得,注册需要 `INVITE_CODE` —— 服务面向公网,没有这道门任何人都能开户
(见 [`docs/adr/0017`](docs/adr/0017-accounts-with-per-user-platform-credentials.md))。
账号同时是网易云凭据的分片键:每个账号绑自己的网易云登录。

对客户端而言 gRPC 不存在:它只见到 `/search`、`/play/{id}` 这样的 HTTP/JSON,
形状由 `contract` crate 定义。歌单与红心归我们:`/playlists` 只给置顶的「我的喜欢」
与本地歌单,网易云只是音源
(见 [`docs/adr/0033`](docs/adr/0033-playlists-and-likes-are-ours.md))。gRPC 的价值在 axum↔bang-dream 那一段 ——
Go 与 Rust 两侧从同一份 `.proto` 生成,改了一边忘了另一边,构建直接失败。

客户端先查本地完整歌曲。未命中时，普通歌曲直连网易云，红心歌曲优先从自己的
RustFS 归档播放。归档缺失或打不开时再取网易云直链。服务端仅为红心歌曲归档，
日推、电台和播放记录只保留元数据。下一首由播放设备自己预加载。

客户端用 rodio 和 stream-download 边下边播。网速跟不上时，播放器根据剩余曲长和
实测下载速度决定等多久，控制条显示已缓冲的文件百分比。进度条在等待期间停在原位。
歌曲缓存按登录会话隔离，共用 256 MiB、最多 256 首的预算，超限先淘汰最久未用的歌曲。
播放和预取期间的临时文件另计。试听片段、未完成的文件和单首超过预算的歌曲不保留。

同账号的几台设备可以组成一组一起放,组里每台都能控制,也可以只当遥控器不出声。状态由服务端持有,
经信令连接(`/signal`)广播,音频由各台自己取(见 [`docs/adr/0032`](docs/adr/0032-group-playback-is-one-server-held-state.md))。

装机、调试、打 APK、让 AI 助手看见运行中的界面,都在
[`docs/note/dev-workflow.md`](docs/note/dev-workflow.md)。

## License

AGPL-3.0-only,外加 AGPL 第 7 条允许的附加条款:所有衍生作品(无论是否修改)须保留署名
`Based on Osmosis by yebei199 - https://github.com/yebei199/osmosis`,有界面的须在其「关于」或法律声明处显示;
修改版须标明已修改,且不得冒称原版 Osmosis。详见 [LICENSE](LICENSE) 和 [NOTICE](NOTICE)。
