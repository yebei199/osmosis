# 0011. bevy 是渲染层,不是可选页面

日期:2026-07-29
状态:已接受。取代 0005 中「3D 由 feature 门控」的部分,与 0010 同一条线。

## 决定

**桌面与 android 硬依赖 `render3d`(bevy 随它进来),没有开关它的 feature。**
`ui` 对 bevy 一无所知,画面经入口 crate 的 seam(`apps/viz_seam.rs`)接过去。

## 理由

- **可关的开关必须有人验证。** 一个从不被构建、从不被截图、从不被测试的 cfg 分支是负债不是灵活性。
  每端一份同名 feature,乘上 `mcp`,组合面没人跑得全。
- **降级路径名不副实。** 关掉之后剩下的不是「同样的应用,少个 3D 页」,而是缺了播放页视觉的半成品。
  与其维护一个假的降级形态,不如承认它是渲染层的一部分。
- **把 `render3d` 排除在 `default-members` 外拦不住什么。** `apps/desktop` 硬依赖它,裸 `cargo check`
  照编 bevy;排除只会让 `cargo test` 漏掉它的单测。

## 代价

- IDE 的 `cargo check` 每次都编 bevy。首次慢,之后走缓存;dev profile 把依赖编成优化版。
- 桌面开发需要 vulkan 运行期库(`slint.nix`),无 GPU 的机器跑不了桌面窗口。
