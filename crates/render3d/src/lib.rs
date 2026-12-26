//! 3D 桥:用 **bevy** 在**共享的** wgpu-29 device 上离屏渲染,产出一张 [`slint::Image`]
//! 交给 UI 层合成。桌面 / android 入口硬依赖本 crate;web / ios 永不碰它 ——
//! 由 `xtask boundaries` 守住这条边界。
//!
//! 架构约束(见计划 `bevy-serialized-dove`):
//! - device 由本 crate 自建(Manual),同一套 instance/adapter/device/queue
//!   既注入 Slint 的 `require_wgpu_29`,也注入 bevy 的 `RenderCreation::manual`。
//! - bevy 主线程无头运行,禁 `bevy_winit`,由 Slint 的 `Timer` 每帧驱动 `app.update()`,
//!   绝不调 `App::run()` —— 事件循环永远归 Slint。
//! - bevy 与 Slint 共享同一 wgpu 大版本(现为 29),纹理类型才是同一个,才能被 Slint 采样。
//!
//! 播放页每帧产出**一张**图:当前效果(封面实物或封面点云,见 `effect`)画在透明底上,
//! UI 侧把它铺满整窗、叠在糊封面背景之上。曾经还有一张「遮挡层」与一枚被标注的方块,
//! 已随 `docs/adr/0041` 删除。
//!
//! 不需要 3D 的整块画面不进 bevy:海报的底 [`Press`] 与播放页的流动背景 [`Flow`]
//! 在同一个 device 上各用一份片元着色器画完(见 `canvas`)。
//!
//! 用法(见 `apps/desktop`):先 [`Scene::new`](Scene::new) —— 它顺带配好 Slint 的 wgpu 后端,
//! 必须在建窗口**之前**调 —— 再把 `move || scene.render_viz_frame()` 交给
//! `ui::run_with_renderers`。

// AsBindGroup 的 SystemParam 推导经 wgpu 的 Send/Sync 链超过默认的 128 层。
#![recursion_limit = "256"]

mod cloud;
mod effect;
mod sleeve;

mod camera;
mod scene;
mod seam;

mod canvas;
mod flow;
mod press;

pub use canvas::{Gpu, Painted};
pub use flow::{Flow, FlowFrame};
pub use press::{
    Press, PressColors, PressFrame, PressLayout,
};
pub use scene::Scene;
pub use seam::{
    CoverUpdate, Placement, Pointer, SharedTexture,
    VizFrame,
};
