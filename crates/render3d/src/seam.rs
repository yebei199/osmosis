//! render3d 与 ui 之间的契约类型:指针、封面更新、一帧可视化的入参。

// BSN(next-gen 场景系统,bevy_scene feature)的 bsn! 宏、Scene/SceneList、
// World::spawn_scene 都已在 bevy::prelude 里,无需额外 use。见 rebuild_content。
// 0.19 起相机相关类型拆到 bevy_camera,facade 以 `bevy::camera` 再导出。
use bevy::prelude::Vec2;
use slint::wgpu_29::wgpu;

/// bevy 与 slint 共享的 `wgpu::Texture` 类型别名(经 slint 的 wgpu_29 再导出,与 bevy 同一份 crate)。
pub type SharedTexture = wgpu::Texture;

/// 一帧里视觉区的指针状态,POD。镜像 `ui::VizPointer`,apps/* 在 seam 处平凡拷过来。
///
/// 位置归一到 0..1(左上原点)。`active` 为假表示指针不在视觉区里,这一帧不拖动。
#[derive(Clone, Copy, Debug, Default)]
pub struct Pointer {
    pub x: f32,
    pub y: f32,
    pub down: bool,
    pub active: bool,
}

/// 封面这一帧的去向。镜像 `ui::viz::CoverUpdate`。两个效果都收它,当前没在显示的那个也收 ——
/// 切过去时才不会挂着旧封面。
///
/// 三态而不是 `Option`:换歌与拿到新封面是两件事,中间隔着几百毫秒的网络,
/// 而封面常常根本拿不到。两者挤进一个 `Option`,画面就会一直挂着上一首
/// (见 `docs/adr/0014`)。
#[derive(Clone, Copy, Debug, Default)]
pub enum CoverUpdate<'a> {
    /// 没有新消息,保持现状。绝大多数帧都是这个。
    #[default]
    Unchanged,
    /// 换歌了,退回空白(点云是默认渐变,封面实物是一张没印字的空封套)。
    Clear,
    /// 新封面到了:(宽, 高, RGBA8)。
    Show(u32, u32, &'a [u8]),
}

/// 主体(封面)摆在窗口的哪儿、多大。镜像 `ui::VizPlacement`。
///
/// 版式由界面算,这里只照做:主轴对到 (x, y) 上,封套按 `side` 定尺寸。换版式时界面把这三个数
/// 连着变过去,画面上就是同一个镜头移过去、推拉过去。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    /// 封面中心,归一到 0..1(左上原点)。
    pub x: f32,
    pub y: f32,
    /// 封面边长是窗口高的几倍。点云不看它:方块的格距固定,才铺得满整窗。
    pub side: f32,
}

impl Default for Placement {
    fn default() -> Self {
        Self {
            x: 0.5,
            y: 0.5,
            side: 0.5,
        }
    }
}

impl Placement {
    /// 主轴落在窗口的哪儿。界面量出坏值(首帧宽高是 0)时回到正中,不带进投影矩阵。
    pub(crate) fn axis(&self) -> Vec2 {
        let at = Vec2::new(self.x, self.y);
        if at.is_finite() {
            at.clamp(Vec2::ZERO, Vec2::ONE)
        } else {
            Vec2::splat(0.5)
        }
    }
}

/// 驱动一帧播放页视觉要的全部输入,POD。镜像 `ui::VizControls` 加上视口尺寸。
///
/// 打包而不是摊成一串参数:这几样每加一件,`render_viz_frame` 的签名就长一截,
/// 调用处也看不出哪个位置是谁。apps/* 在 seam 处把 ui 那份平凡拷成这一份。
#[derive(Clone, Copy, Debug, Default)]
pub struct VizFrame<'a> {
    /// 播放页时钟,秒。门关即冻结。
    pub time: f32,
    /// `spectrum` 布局的载荷,频谱行在前。只用前 512 字节拆频段。
    pub audio: &'a [u8],
    /// 这一帧封面该怎么办。平帧恒为 [`CoverUpdate::Unchanged`]。
    pub cover: CoverUpdate<'a>,
    /// 视觉区里的指针。
    pub pointer: Pointer,
    /// 播放页效果的编号:0 封面实物(默认)、1 点云。越界回默认(见 `effect::Effect`)。
    pub effect: i32,
    /// 主体摆在哪、多大。由相机移轴做(见 `camera::lens`),场景图本身铺满整窗。
    pub placement: Placement,
    /// 窗口的物理像素尺寸。与当前纹理不同就按需重建(动态分辨率),0 尺寸忽略。
    pub width: u32,
    pub height: u32,
}
