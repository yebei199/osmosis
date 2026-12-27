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
//! 播放页每帧产出**一张**图,画在透明底上,UI 侧把它铺满整窗、叠在流动背景之上。
//! 画的是哪个效果由入口选:封面实物在 bevy 场景里,见 [`Scene`];化字 [`Words`]、声音地形
//! [`Terrain`]、走进封面 [`Diorama`] 不进 bevy,
//! 显示它的时候 bevy 一帧不跑。没在显示的那个也收着封面(`keep`),切过去不等图。
//!
//! 不进 bevy 的画面还有海报的底 [`Press`] 与播放页的流动背景 [`Flow`],
//! 在同一个 device 上各用自己的着色器画完(见 `canvas`)。
//!
//! 用法(见 `apps/desktop`):先 [`Scene::new`](Scene::new) —— 它顺带配好 Slint 的 wgpu 后端,
//! 必须在建窗口**之前**调 —— 再把 `move || scene.render_viz_frame()` 交给
//! `ui::run_with_renderers`。

// AsBindGroup 的 SystemParam 推导经 wgpu 的 Send/Sync 链超过默认的 128 层。
#![recursion_limit = "256"]

mod drag;
mod levels;
mod sleeve;

mod camera;
mod scene;
mod seam;

mod canvas;
mod curve;
mod diorama;
mod flow;
mod lyric;
mod mips;
mod motion;
mod press;
mod stage;
mod terrain;
mod turnover;
mod words;

pub use canvas::{Gpu, Painted};
pub use diorama::{Diorama, Handover};
pub use flow::{Flow, FlowFrame};
pub use press::{
    Press, PressColors, PressFrame, PressLayout,
};
pub use scene::Scene;
pub use seam::{
    CoverUpdate, DepthUpdate, DioramaFrame, LyricUpdate,
    Placement, Pointer, SharedTexture, Verse, VizFrame,
    WordStage, WordsFrame,
};
pub use terrain::{Terrain, TerrainFrame};
pub use words::Words;
