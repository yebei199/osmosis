# 日夜开关是 unicat-switch,像素在 CPU 上画、按需出帧

日期:2026-11-11。状态:已采纳。遵循 [`0027`](0027-slint-state-lives-in-globals.md) 与
[`0035`](0035-render-on-demand-with-one-wake-path.md)。

## 背景

设置页主题区要一颗日夜开关作主视觉。用户自己的仓库 unicat-switch 有完整版本(猫、天色、弹簧、
拖动)和 Slint 移植 `unicat-switch-slint`。

## 决策

- 依赖 `unicat-switch-slint`,git 远程地址钉在一个 rev 上(`crates/ui/Cargo.toml`)。`Cargo.lock` 里
  必须只有一个 `slint`。
- `UnicatSwitch` 组件经 `build.rs` 的 library path `@unicat` 引入;`tick`、`render`、`input` 接到
  `DayNight` 全局(`slint/globals/daynight.slint`),Rust 侧在 `crates/ui/src/motion.rs` 绑 `Driver`。
- 出帧走它自己的定时器:弹簧在动时 16ms 一拍把 `DayNight.tick` 加一,停了定时器就停。不经
  `runtime::pace`,因为它从不在属性之外改画面。
- 「动态效果」关掉时 `Driver::set_reduced_motion(true)`,与 `Motion.calm` 同一个开关。
- 开关自己记着 `night`;设置页把它对回 `Theme.dark`,档位真相在 `api::settings`。

## 备选方案

**把 unicat 的画面翻成 Slint 图元。** 不选:天色、猫、玻璃逐像素算,翻成矩形与渐变只是又一个近似版,
两份实现从此各走各的。

## 后果

- 多一个 git 依赖;像素在 CPU 上算,只在弹簧动的那一小段有开销。
- 软件渲染器(无头测试)上没有阴影,开关周围的光晕只在 Skia 上可见。
