# Osmosis

Osmosis 是一个带 3D 视觉的音乐播放器:搜歌、边下边播、多设备遥控、封面点云与卡墙。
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
| 遥控                    | 能用。一台设备选另一台当输出,那台自己拉流出声       |
| 多设备同步出声          | 重做中(#137)。旧的 WebRTC 同播已删               |
| 3D 可视化               | 能用(desktop / android)。播放页的封面点云          |
| AI 助手                 | 未开工。形态已定:应用内助手,把播放器已有能力当工具调 |

最后一行是路线上的意图,一行代码都还没有;任务总账在 [`docs/TODO.md`](docs/TODO.md)。

界面有两种**版式**,由运行时窗口宽度切换(< 600px 导航在底部,否则在左侧竖栏),桌面上把窗口
拖窄就能看到移动端的样子,见 [`docs/adr/0007`](docs/adr/0007-layout-mode-by-width-not-by-platform.md)。

**提交前跑 `just ci`** —— 它逐字复述 `.github/workflows/ci.yml` 的命令序列。
CI 只在 PR 上跑,直接 push 的改动没有 CI,这是唯一的防线。

**发布**:推一个 `v*` tag(如 `v0.1.0`)触发 `.github/workflows/release.yml`,
产出 `osmosis-desktop-x86_64-linux.zst`(zstd -19 压缩)、`io.github.osmosis.desktop`、
`io.github.osmosis.svg` 与 `sha256sums.txt` 到该 tag 的 GitHub Release;
NixOS 侧由 `nixos_config` 的 `fetchurl` 钉住这份产物、解压后消费。

## 文档去哪找

| 想知道                         | 看                                                       |
|--------------------------------|----------------------------------------------------------|
| 术语的含义与边界               | [`CONTEXT.md`](CONTEXT.md)                               |
| 某个选择为什么是这样           | [`docs/adr/`](docs/adr/)                                 |
| 这套选型的能力上限             | [`docs/note/vision.md`](docs/note/vision.md)             |
| UI 的设计原则与硬规则          | [`docs/design.md`](docs/design.md)                       |
| 接下来要做什么                 | [`docs/TODO.md`](docs/TODO.md)                           |
| 怎么装机、调试、看界面、打 APK | [`docs/note/dev-workflow.md`](docs/note/dev-workflow.md) |
| AI 助手要先知道的结构与事实    | [`AGENTS.md`](AGENTS.md)                                 |

## 目录结构

Cargo workspace。依赖方向严格单向,反向永久禁止:

```
apps/*        ─→  ui  ─┬─→  app-core  ─┐
                       ├─→  api  ──────┼─→  contract
                       └─→  syncplay  ─┘
                                └─→  audio  ←─  ui

apps/desktop  ─→  render3d                     不经过 ui
apps/android  ─┘
```

```
crates/contract/   线上格式(响应体、协议版本号)。依赖只允许 serde
crates/app-core/   客户端领域:状态与改变状态的规则。不依赖 slint,不做 IO
crates/api/        HTTP 客户端。native/wasm 的差异在此吸收,不向上传播
crates/audio/      把一条直链变成声音,并吸收各端音频后端的差异
crates/syncplay/   设备之间的信令客户端:在线名册与遥控(crate 名是已删的同播留下的)
crates/render3d/   bevy 在共享 wgpu device 上离屏渲染,产出 slint::Image
crates/ui/         Slint 界面声明 + 组装点:把 api 注入 app-core
apps/desktop/      桌面平台入口(linux / windows / macOS)
apps/android/      Android 平台入口(cdylib)+ gradle/ 打包工程
apps/ios/          iOS 平台入口(staticlib)。冻结中(#105),打包需 macOS
apps/web/          Web 平台入口(cdylib + wasm-bindgen)。冻结中(#105)
server/            axum 后端:共享 contract,并把 bang-dream 的 gRPC 翻成 HTTP/JSON
server/proto/      那份 gRPC 契约的副本。上游在 bang-dream,它是独立仓库
assets/            图标源(一份 svg,三端都从它派生)与桌面的 .desktop
docker/            Docker 构建工作流(给没有 nix 的机器);见 docker/README.md
Android.nix        NixOS 本机原生工具链(nix-shell)
xtask/             构建逻辑(`cargo xtask android`),容器/本机通用
release/           把已发布的 release 推到各设备与 nixos_config(`just rollout`)
```

`app-core` 不知道 `api` 的存在:网络由 `ui` 注入。这既让领域逻辑能脱离网络单测,
也让 `Send` 约束被关在 `api` 内部,`app-core` 因此能原样编到 wasm。见
[`docs/adr/0002`](docs/adr/0002-send-boundary-lives-inside-api-crate.md)。

`audio` 与 `syncplay` 只在非 wasm 下挂进 `ui`:cpal 在 wasm 上不存在,无条件依赖会让
web 端编不过。`render3d` 则绕过 `ui` 直接挂在平台入口上 —— 它是 desktop 与 android
各自把 bevy 装进自己渲染循环的事,ui 只收一张 `slint::Image`。

裸 `cargo build` 只构建桌面链路(workspace 的 `default-members`)。
android / web / ios / server 一律靠 `-p` 显式构建 —— 因为 `android_main` 在宿主机
target 上根本编不过。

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
INVITE_CODE=... just server-dev   # 终端 2:axum,监听 127.0.0.1:3000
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

遥控走同账号的信令连接(`/signal`):选另一台设备当输出,本机不出声,那台自己拿直链
自己放(见 [`docs/adr/0030`](docs/adr/0030-remote-control-is-a-second-session-shape.md))。
axum 只转控制消息,不碰音频。原先的 WebRTC 同播已删(#137,
[`docs/adr/0008`](docs/adr/0008-syncplay-is-webrtc-media-p2p.md) 废止),多台设备同步出声
在 #137 里重做。

装机、调试、打 APK、让 AI 助手看见运行中的界面,都在
[`docs/note/dev-workflow.md`](docs/note/dev-workflow.md)。

## License

AGPL-3.0-only,外加 AGPL 第 7 条允许的附加条款:所有衍生作品(无论是否修改)须保留署名
`Based on Osmosis by yebei199 - https://github.com/yebei199/osmosis`,有界面的须在其「关于」或法律声明处显示;
修改版须标明已修改,且不得冒称原版 Osmosis。详见 [LICENSE](LICENSE) 和 [NOTICE](NOTICE)。
