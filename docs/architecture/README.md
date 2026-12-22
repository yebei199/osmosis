# 整体架构

只写现状。为什么这样定看 [adr](../adr/README.md),术语看 [CONTEXT.md](../../CONTEXT.md)。

```text
桌面 / 安卓客户端 ──HTTP、信令 WebSocket──→ axum 后端(server)
   │                                         ├─ Postgres:账号、歌单与红心、队列、组状态、播放记录
   │                                         ├─ S3 兼容存储:红心歌曲的归档
   │                                         └─ gRPC → bang-dream(独立仓库)→ 网易云
   └──直链取音频──→ 网易云 CDN,红心歌曲先走归档
```

- **后端是自家数据的真相**,平台只是音源。客户端只见 HTTP/JSON,不认识 gRPC。
- **音频不经信令**。每台出声设备自己取流、解码、播放。
- **UI 与 3D 同在一个进程、一个 wgpu device 上**。Slint 管窗口、输入和界面,Bevy 离屏渲染出纹理交给它合成。

## 分部分

- [代码布局](layout.md):各 crate 的职责和依赖方向。
- [数据流](flows.md):点一首歌、几台设备一起放、画一帧、发一版各怎样走。

更细的职责在各目录自己的 README:[server](../../server/README.md)、[ui](../../crates/ui/README.md)、
[render3d](../../crates/render3d/README.md)、[audio](../../crates/audio/README.md)、
[app-core](../../crates/app-core/src/README.md)、[syncplay](../../crates/syncplay/src/README.md)。
