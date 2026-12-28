# 代码布局

Cargo workspace。依赖方向严格单向,反向永久禁止,
由 `cargo xtask boundaries` 检查:

```
apps/*        ─→  ui  ─┬─→  app-core  ─┐
                       ├─→  api  ──────┼─→  contract
                       ├─→  syncplay  ─┘
                       └─→  audio

apps/desktop  ─→  render3d                     不经过 ui
apps/android  ─┘
```

```
crates/contract/   线上格式(响应体、协议版本号)。依赖只允许 serde
crates/app-core/   客户端领域:状态与改变状态的规则。不依赖 slint,不做 IO
crates/api/        HTTP 客户端。native/wasm 的差异在此吸收,不向上传播
crates/audio/      把一条直链变成声音,并吸收各端音频后端的差异
crates/syncplay/   设备之间的信令客户端:在线名册、校时与组状态(crate 名是已删的同播留下的)
crates/render3d/   在共享 wgpu device 上离屏渲染(bevy 场景与整块着色器),产出 slint::Image
crates/ui/         Slint 界面声明 + 组装点:把 api 注入 app-core
apps/desktop/      桌面平台入口(linux / windows / macOS)
apps/android/      Android 平台入口(cdylib)+ gradle/ 打包工程
apps/ios/          iOS 平台入口(staticlib)。冻结中(#105),打包需 macOS
apps/web/          Web 平台入口(cdylib + wasm-bindgen)。冻结中(#105)
server/            axum 后端:共享 contract,并把 bang-dream 的 gRPC 翻成 HTTP/JSON
depth/             给一张封面算远近图的一次性程序(`osmosis-depth`),server 每算一张起它一次
server/proto/      那份 gRPC 契约的副本。上游在 bang-dream,它是独立仓库
assets/            图标源(一份 svg,三端都从它派生)与桌面的 .desktop
docker/            Docker 构建工作流(给没有 nix 的机器);见 docker/README.md
Android.nix        NixOS 本机原生工具链(nix-shell)
xtask/             构建逻辑(`cargo xtask android`),容器/本机通用
release/           出桌面安装包和 APK 并发布(`just release`),再推到各设备与 nixos_config(`just rollout`)
```

`app-core` 不知道 `api` 的存在:网络由 `ui` 注入。这既让领域逻辑能脱离网络单测,
也让 `Send` 约束被关在 `api` 内部。见
[`docs/adr/0002`](../adr/0002-send-boundary-lives-inside-api-crate.md)。

`render3d` 绕过 `ui` 直接挂在平台入口上 —— 它是 desktop 与 android
各自把 bevy 装进自己渲染循环的事,ui 只收一张 `slint::Image`。

裸 `cargo build` 只构建桌面链路(workspace 的 `default-members`)。
`server`、`osmosis-depth`、`audio`、`syncplay`、`xtask` 要 `-p` 点名。`apps/android` 在宿主 target 上编不过,
走 `cargo xtask android`。`apps/web` 与 `apps/ios` 已冻结,不是 workspace 成员。
