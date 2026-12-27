# 0020. 系统媒体控件的后端住在平台入口

日期:2026-08-06
状态:已接受。是 0003「一端一个入口 crate」在能力层上的一次具体应用。

## 背景

宿主系统要知道此刻在放什么、外面按下的键该落到哪。两端说法完全不同:Linux 桌面外壳只认 session
bus 上的 `org.mpris.MediaPlayer2.*`(D-Bus 接口),安卓是 `MediaSession` 加一条前台服务通知(Java
对象)。声音走 rodio → cpal,那条路上没有歌名,不另接这一层外面什么都看不到。

## 决定

`crates/ui` 只放接缝与调用点(`ui/src/media.rs`):`NowPlaying`、`MediaCommand`、`MediaHooks`、
`trait MediaControls`。**两个后端住平台入口 crate**:zbus 那份在 `apps/desktop`,JNI 那份在
`apps/android`。入口把实现交给 `ui::run_with_renderers`,形状是
`FnOnce(MediaHooks) -> Box<dyn MediaControls>`。没有后端的传 `NoControls`。

不新建能力层 crate,也不像 `audio` / `syncplay` 那样由 `ui` 直接持有。

## 理由

- **安卓那份别无选择。** `MediaSession`、`Service`、`Notification` 是 Java 框架类,要 JavaVM 与
  Activity 句柄,只在 `android_main` 里拿得到。`crates/ui` 不依赖 `android-activity`,也不该依赖。
- **入口本就是组合根。** 媒体控件与 render3d 是同一种东西:平台特有、入口注入、ui 只认接缝。
- **界面层不该认识 D-Bus。** zbus 是纯 Rust,放进 `ui` 技术上可行,但会多一条只有一端用的协议
  依赖。两个后端住同一类位置,下一个人只有一处要找。
- **不值得为一个 trait 开一个 crate。** 要改 workspace、`xtask boundaries`、justfile 与 CI,里面
  只有一个 trait,两份实现本来就该住入口。

## 接缝的形状

**换算全在 ui 侧,后端不记状态。** `Play`/`Pause` 与 `Toggle` 的区分、相对跳转换绝对位置、绝对位置
换成 `seek` 要的比例,都在 ui 做完。两个后端各记一份「在不在放」,迟早有一份是错的。

**封面给两份。** `art_url` 是平台 CDN 链接,MPRIS 的 `mpris:artUrl` 直接用;`art` 是 ui 解出来的
像素,安卓拿它转 `Bitmap`,那边的 `MediaMetadata` 不接受 http URL。两份 ui 本来都有,不必再下。

**命令只调 `.slint` 的回调。** 播放的规矩都在那一层,媒体控件另写一遍会长歪,也破坏投影的单一
写者(见 `crates/ui/src/notice.rs`)。

## 代价

- **安卓侧没有自动化测试**:gradle 里没有 `androidTest`/`testImplementation`,铺开会破掉「只用
  Android 框架 API」的现状,CI 也没有模拟器。回归靠下面几条命令加真机肉眼。这是个真缺口。
  Linux 侧有一条自己起 `dbus-daemon` 的真总线集成测。

      adb shell dumpsys media_session
      adb shell dumpsys activity services io.github.osmosis
      adb shell input keyevent 85
