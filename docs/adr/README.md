# 决定记录(ADR)

记下为什么这样定、否决了什么、代价是什么。现在怎样运行看 [architecture](../architecture/README.md),
是否落实看 [changelog](../changelog/README.md),正在做什么看 [TODO.md](../../TODO.md)。

一篇一个决定,按编号排在本目录。代码注释按编号引用它们,所以不改名、不挪目录,职责只在这份索引里分。
正文只写现在有效的决定和理由,经过留给 git 与 changelog。
被取代的旧篇缩成几行留着,新旧两篇在状态行互相写明。操作步骤进 [note](../note/README.md),术语进 [CONTEXT.md](../../CONTEXT.md)。

没标状态的都已实现。

## 代码结构

- [0001 两端只共享线上格式](0001-contract-only-shares-wire-format.md)
- [0002 `Send` 边界关在 `api` 里](0002-send-boundary-lives-inside-api-crate.md)
- [0003 每个端一个入口 crate](0003-one-entry-crate-per-platform.md)
- [0004 xtask 管编译,工具链归 nix 与 docker](0004-xtask-owns-compilation-not-toolchains.md)
- [0026 模块按同名目录拆分](0026-modules-split-by-same-name-directory.md)
- [0027 Slint 状态住在 global 里](0027-slint-state-lives-in-globals.md)

## 渲染

- [0005 wgpu device 作共同基座](0005-wgpu-device-as-shared-base.md)(桌面渲染器由 0006 定,「3D 由 feature 门控」由 0011 取代)
- [0006 桌面渲染器用 Skia](0006-desktop-renderer-skia.md)
- [0011 bevy 是硬依赖](0011-bevy-is-a-hard-dependency-not-a-feature.md)
- [0035 按需渲染,唤醒只走一处](0035-render-on-demand-with-one-wake-path.md)

## 播放页效果

- [0010 装饰入 3D,功能留 2D](0010-play-page-decoration-in-3d-function-in-2d.md)(歌词怎么摆归 0046、0047)
- [0041 封面实物这个效果](0041-the-cover-as-an-object-is-the-default-effect.md)(背景与版式由 0046 修订,默认档由 0047 取代)
- [0046 封面与歌词同在一页,各占一块](0046-cover-and-lyrics-share-the-play-page.md)(由 0047 修订)
- [0047 歌词与封面同在一片粒子里](0047-lyrics-are-made-of-the-cover.md)(封面怎么立体、怎么动归 0052)
- [0052 封面跟着拍子涨落](0052-the-cover-swells-on-the-beat.md)
- [0045 中文歌词与中文译文不显示](0045-chinese-lyrics-are-not-shown.md)
- 已被 0041 取代:[0014 视觉预设只留一档](0014-one-visual-preset-with-the-seam-left-in-place.md)
- 已被 0047 取代:[0012 封面点云是一个 mesh](0012-cover-point-cloud-is-one-mesh-in-the-bevy-scene.md)

## 界面

- [0007 版式由窗口宽度决定](0007-layout-mode-by-width-not-by-platform.md)
- [0029 播放条是主条加抽屉](0029-player-bar-is-main-bar-plus-drawer.md)(主条归 0050,输出设备归 0054)
- [0036 十个一级目的地,一层导航](0036-one-level-of-music-destinations.md)
- [0040 日夜开关是 unicat-switch](0040-the-day-night-switch-is-unicat-switch.md)
- [0044 每一页是一张海报,颜色来自它的封面](0044-each-page-is-a-poster-coloured-by-its-cover.md)(播放条的材料由 0050 修订)
- [0050 播放条是一条海报,进度画成整首歌的波形](0050-the-bar-is-a-poster-strip-and-the-song-is-its-progress-track.md)
- 已被 0044 取代:[0023 绿是唯一的强调色](0023-green-is-the-only-accent.md)、
  [0025 卡墙是主视图](0025-card-wall-is-the-music-main-view.md)、
  [0039 强调色上的文字随明暗取对比](0039-accent-text-follows-the-accents-lightness.md)
- 部分取代:[0038 光带与变形退役](0038-the-play-key-is-a-cover-lens-not-a-shader.md)(播放键的透镜归 0044、0050)
- 已被 0036 取代:[0024 Home 是启动器](0024-home-is-the-shell-launcher.md)
- 三面轮换已被 0029 取代:[0028 播放条收成一个组件](0028-player-bar-is-one-component-with-three-faces.md)

## 播放与音源

- [0013 断流要报告](0013-a-broken-stream-is-a-reportable-ending.md)
- [0019 跳转异步,裁决有界等待](0019-a-seek-is-asynchronous-with-a-bounded-verdict.md)
- [0020 系统媒体控件住在平台入口](0020-media-controls-live-in-the-platform-entry.md)
- [0034 音质与音源无关](0034-quality-is-a-source-agnostic-layer.md)
- [0053 播放时不损伤声音,不调音色](0053-playback-returns-what-the-file-holds.md)
- [0037 服务端只归档红心歌曲](0037-audio-cache-lifecycle.md)

## 多设备

- [0009 设备身份是在线标识](0009-device-identity-is-presence-not-account.md)
- [0031 播放队列是服务端实体](0031-play-queue-is-a-server-side-versioned-entity.md)(由 0032 修订)
- [0032 组播放是服务端的一份全局状态](0032-group-playback-is-one-server-held-state.md)(洗牌由 0051 修订)
- [0054 在哪放由播放条上的一颗键说清](0054-one-key-says-where-the-sound-is.md)
- 已废止:[0008 同播走 WebRTC](0008-syncplay-is-webrtc-media-p2p.md)
- 已被 0032 取代:[0030 遥控是第二种会话](0030-remote-control-is-a-second-session-shape.md)

## 后端与数据

- [0015 后端搬到一台远端主机](0015-backend-moves-to-one-remote-host.md)
- [0017 账号自家,各绑网易云凭据](0017-accounts-with-per-user-platform-credentials.md)
- [0018 平台曲目只缓存](0018-platform-tracks-are-cached-not-mirrored.md)(次序由 0021、歌单与红心由 0033 修订)
- [0021 展示次序由后端定](0021-display-order-is-decided-by-the-backend.md)(红心归 0033,排序归 0042)
- [0022 bang-dream 只搬运平台字段](0022-bang-dream-passes-platform-fields-through.md)
- [0033 歌单与红心归我们](0033-playlists-and-likes-are-ours.md)
- [0042 喜爱度是一条有界的轴](0042-affinity-is-one-bounded-axis-anchored-by-what-you-said.md)
- [0051 随机播放偏向喜欢的歌](0051-shuffle-leans-towards-what-you-like.md)
- [0049 封面远近图由用完就退的子进程算](0049-cover-depth-is-computed-by-a-short-lived-process.md)
- 部分由 0033、0018 取代:[0016 歌单按数据主权切分](0016-playlist-split-by-data-ownership.md)

## 发布

- [0048 桌面安装包在自己的机器上编](0048-desktop-packages-are-built-on-our-own-machine.md)

## 方向

- 待定:[0043 播放之外还承载什么](0043-what-osmosis-carries-beyond-playback.md)
