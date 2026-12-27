# wgpu-29 device 作全端统一基座

状态:已采纳。desktop 用哪个渲染器由 [0006](0006-desktop-renderer-skia.md) 定;
3D 不由 feature 门控,见 [0011](0011-bevy-is-a-hard-dependency-not-a-feature.md)。

在用的每个端(desktop、android)的 Slint 都跑在一个 **wgpu-29 device** 上。device 由 `crates/render3d`
自建,同一套 instance/adapter/device/queue 既交给 Slint(`require_wgpu_29` 的 `Manual`),也交给 bevy。
离屏画出的纹理因此能直接被 Slint 采样。web 与 iOS 已废弃,不受本条约束。

## 为什么

要让 bevy 与自有着色器的画面嵌进 Slint 界面,两边必须共享同一个 wgpu device(纹理类型同源)。
把它当全端基座,就不必为「哪些端有 3D」维护分叉。

[0003](0003-one-entry-crate-per-platform.md) 的「平台专属依赖别外溢」不适用于 wgpu:它是共同基座,
不是某端的专属依赖。其余依赖照旧按 0003。

## 连带约束

- **bevy 与 Slint 必须用同一个 wgpu 大版本**(现为 29),升级任一方前先核对。
- **`Stage::new` 会配置 Slint 后端,必须在建任何窗口之前调。** android 上还要排在 `slint::android::init` 之后。
- **桌面运行期要 Vulkan**(`slint.nix` 带 `vulkan-loader`)。拿不到 adapter 直接 panic,
  编进来的软件渲染器不是无 GPU 的兜底。
