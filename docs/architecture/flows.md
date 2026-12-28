# 数据流

## 点一首歌

1. 界面把这一批曲目发布成服务端的一版播放队列,本机按它的执行副本播放
   ([0031](../adr/0031-play-queue-is-a-server-side-versioned-entity.md))。
2. 播放器先查本机缓存。没有就调 `GET /play/{id}`:红心歌曲优先给自家归档的链接,其余给网易云直链。
   归档打不开时改走 `/play/{id}/direct`([0037](../adr/0037-audio-cache-lifecycle.md))。
3. `audio` 边下边播,同时算出频谱给播放页的效果用。

网易云的加密与登录都在 bang-dream。后端每次调用都带上账号,bang-dream 按账号取对应的网易云凭据。

## 几台设备一起放

1. 组里任何一台的操作都是一次 HTTP 意图(`/group/*`)。后端锁住这个账号的那一行组状态,改完落库。
2. 新状态经信令连接(`/signal`)广播给这个账号的在线设备。
3. 出声的设备各自取流,按与服务端校过的时钟对齐起播。最先真正放完的那台触发下一首。

不在组里的设备用自己的队列独奏,离线也能听。掉线、后加入和音量的规则见
[0032](../adr/0032-group-playback-is-one-server-held-state.md)。

## 画一帧

1. Slint 的渲染通知回调调用平台入口注入的渲染闭包。
2. `render3d` 在共享的 wgpu device 上离屏画,交回 `slint::Image`:播放页的 3D 效果由 Bevy 画,
   播放页的流动背景与海报的底各是一份片元着色器。
3. Slint 把它和界面合成一张画面。

有东西在动才要下一帧。不经 Slint 属性的变化(例如封面异步到货)都从 `crates/ui/src/runtime/pace.rs`
叫醒循环([0035](../adr/0035-render-on-demand-with-one-wake-path.md))。

## 发一版

1. 写好 `release/<tag>.md`,推 `v*` tag。GitHub Actions 出 arm64 服务端镜像,集群里的 flux 看到新版本就自动部署,
   见[镜像发布](../note/server-image-release.md)。
2. 在 pc3 上 `just release <tag>`:在容器里编桌面安装包,再在本机编同一提交的签名 APK,一起传到草稿 Release,对过哈希再公开,
   见 [ADR 0048](../adr/0048-desktop-packages-are-built-on-our-own-machine.md)。
3. `just rollout` 下载并校验 APK、装到名单上的设备、抬 nixos_config 里的版本,桌面随后自动更新。
