//! 显卡画面的接缝:这一端画得出的三块画面,与画每一块要的控制量。
//!
//! 字段与 render3d 的 `PressFrame`、`FlowFrame` 一一对应,由 `apps/viz_seam.rs` 平凡拷过去。

use super::{CoverUpdate, VIZ_AUDIO_BYTES, VizControls};

/// 画完一帧。
pub struct Painted {
    /// 空图(width == 0)= 还画不出来,循环会接着要帧。
    pub image: slint::Image,
    /// 停着也还要接着画:减速、重印、渐变、回弹还没走完。必须有尽头。
    pub settling: bool,
}

/// 这一端画得出的三块画面。桌面与安卓各给一份,web、iOS 没有。
///
/// 只在要画的那一帧才被调:什么时候画、停在哪由 `runtime::render_loop` 定,
/// 实现这一侧不读时钟、不判断该不该动。
pub trait Painter {
    /// 播放页的 3D 场景,`width`、`height` 是窗口的物理像素。画不了给 `None`。
    fn scene(
        &mut self,
        controls: &VizControls,
        width: u32,
        height: u32,
    ) -> Option<Painted>;

    /// 海报的底:流动的底色与跟着音乐动的网点(docs/adr/0044)。
    fn press(
        &mut self,
        controls: &PressControls,
    ) -> Painted;

    /// 播放页最底下的流动背景(docs/adr/0046)。
    fn flow(&mut self, controls: &FlowControls) -> Painted;
}

/// 画一帧海报要的全部输入。
pub struct PressControls {
    /// 离上一次画过了多少秒。停过、离过屏之后的第一帧是 0。
    pub delta: f32,
    pub playing: bool,
    /// 频谱行在前、波形行在后。`None` = 这一端没有声音可看。
    pub audio: Option<[u8; VIZ_AUDIO_BYTES]>,
    /// 换了封面才给:64×64、一格一字节的浓度。空的 = 没有封面,不印点。
    pub ink: Option<Vec<u8>>,
    pub colors: PressColors,
    pub layout: PressLayout,
    /// 指针在海报里的位置,逻辑像素;不在海报里是 `None`。
    pub pointer: Option<[f32; 2]>,
    /// 一逻辑像素合几个物理像素。
    pub scale: f32,
}

/// 海报用的五种颜色,sRGB `0..=1`。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PressColors {
    pub field: [f32; 3],
    pub deep: [f32; 3],
    pub glow: [f32; 3],
    /// 网点的颜色,与它被推亮时的颜色。
    pub print: [f32; 3],
    pub bright: [f32; 3],
}

/// 海报展开时各样东西摆在哪,逻辑像素。算法在 `hero.slint` 的 `geometry`。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PressLayout {
    pub width: f32,
    pub height: f32,
    /// 网点那张纸:x、y、宽、高。
    pub sheet: [f32; 4],
    /// 封面中心 x、y,半边长。
    pub art: [f32; 3],
    /// 字的右缘。
    pub text_edge: f32,
}

/// 画一帧流动背景要的全部输入。
pub struct FlowControls {
    /// 同 [`PressControls::delta`]。
    pub delta: f32,
    pub playing: bool,
    /// 同 [`PressControls::audio`]。
    pub audio: Option<[u8; VIZ_AUDIO_BYTES]>,
    pub cover: CoverUpdate,
    /// 这张封面是停画期间到的:直接到位,不从更早那张渐变过来。
    pub still: bool,
    /// 窗口的物理像素尺寸。
    pub width: u32,
    pub height: u32,
}
