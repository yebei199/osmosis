//! render3d 与 ui 之间的契约类型:指针、封面更新、歌词,以及播放页各效果一帧的入参。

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

/// 封面这一帧的去向。镜像 `ui::viz::CoverUpdate`。每个效果都收它,当前没在显示的那个也收 ——
/// 切过去时才不会挂着旧封面。
///
/// 三态而不是 `Option`:换歌与拿到新封面是两件事,中间隔着几百毫秒的网络,
/// 而封面常常根本拿不到。两者挤进一个 `Option`,画面就会一直挂着上一首
/// (见 `docs/adr/0047` 规则 5)。
#[derive(Clone, Copy, Debug, Default)]
pub enum CoverUpdate<'a> {
    /// 没有新消息,保持现状。绝大多数帧都是这个。
    #[default]
    Unchanged,
    /// 换歌了,退回空白(化字是中性色的粒子,封面实物是一张没印字的空封套)。
    Clear,
    /// 新封面到了:(宽, 高, RGBA8)。
    Show(u32, u32, &'a [u8]),
}

/// 封面的字节数与宽高对得上、也没有 0 边。像素来自跨 crate 的 seam,
/// 坏载荷不该让 wgpu 校验崩掉。
pub(crate) fn is_whole(
    width: u32,
    height: u32,
    rgba: &[u8],
) -> bool {
    fills((width, height), 4, rgba)
}

/// 同 [`is_whole`],一个像素 `pixel` 个字节。
pub(crate) fn fills(
    (width, height): (u32, u32),
    pixel: usize,
    bytes: &[u8],
) -> bool {
    let expected = width as usize * height as usize * pixel;
    let whole = expected > 0 && bytes.len() == expected;
    if !whole {
        log::warn!(
            "render3d: 图的像素不合法({width}x{height},{} 字节),这一次不换",
            bytes.len()
        );
    }
    whole
}

/// 封面的远近图这一帧的去向。镜像 `ui::DepthUpdate`。
/// 它总是属于最近一次 [`CoverUpdate::Show`] 的那张封面;换封面(Clear 或 Show)即作废。
#[derive(Clone, Copy, Debug, Default)]
pub enum DepthUpdate<'a> {
    #[default]
    Unchanged,
    /// 宽、高、逐行紧排的单通道,255 最近。
    Show(u32, u32, &'a [u8]),
}

/// 一句歌词。时刻是歌曲里的毫秒。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Verse {
    pub start_ms: i64,
    pub end_ms: i64,
    pub text: String,
    pub gloss: Option<String>,
}

/// 换了一份歌词才给。没有歌词 = 空的一份。
#[derive(Clone, Copy, Debug, Default)]
pub enum LyricUpdate<'a> {
    #[default]
    Unchanged,
    Show(&'a [Verse]),
}

/// 歌里的一段:有稳定拍子的一个小节,或一段没有的。镜像 `ui::VizStretch`。时刻是歌曲里的秒。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stretch {
    pub start: f64,
    pub end: f64,
    /// 比这首歌响起来时高多少分贝:0 是一样响,轻的是负数。
    pub loudness: f32,
    /// 从首拍起均分成几拍;0 是没有稳定的拍子。
    pub beats: u8,
}

/// 换了一份节奏才给。
#[derive(Clone, Copy, Debug, Default)]
pub enum RhythmUpdate<'a> {
    #[default]
    Unchanged,
    /// 换歌了。首尾相接,从歌开头排到结尾;还没听出来是空的一份。
    Show(&'a [Stretch]),
    /// 还是那首歌,又多听了一截,排法同上。从下一个小节起接上。
    Refine(&'a [Stretch]),
}

/// 主体(封面)摆在窗口的哪儿、多大。镜像 `ui::VizPlacement`。
///
/// 版式由界面算,这里只照做:主轴对到 (x, y) 上,封面按 `side` 定尺寸。换版式时界面把这三个数
/// 连着变过去,画面上就是同一个镜头移过去、推拉过去。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    /// 封面中心,归一到 0..1(左上原点)。
    pub x: f32,
    pub y: f32,
    /// 封面边长是窗口高的几倍。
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

    /// 封面中心离窗口中心多远。单位是半个窗高,y 朝上。
    pub(crate) fn centre(&self, aspect: f32) -> Vec2 {
        let axis = self.axis();
        Vec2::new(
            (axis.x * 2.0 - 1.0) * aspect,
            1.0 - axis.y * 2.0,
        )
    }
}

/// 封面边长夹在一段画得出的范围里:0 会让变换矩阵不可逆,非有限的数
/// (窗口高还是 0 时除出来的)按半个窗高算。
pub(crate) fn drawable_side(side: f32) -> f32 {
    if side.is_finite() {
        side.clamp(0.01, 1.5)
    } else {
        0.5
    }
}

/// 字摆在哪。归一到窗口宽高(0..1,左上原点)。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WordStage {
    /// 第一行字的中线与原文、译文的字号(字号按窗口高归一);字最宽占到窗口宽的几成。
    pub line_y: f32,
    pub size: f32,
    pub gloss_size: f32,
    pub width: f32,
    /// 字此刻有多显:展开整栏时界面把它收到 0,粒子随之回到封面上。
    pub presence: f32,
    /// 挂在当前句下面的下一句第一行的中线。走进封面不看。
    pub next_y: f32,
    /// 化字的场景铺开几成:0 收成一张封面,给别的东西让地方。走进封面不看。
    pub open: f32,
    /// 字能站的上下界。走进封面自己挑地方,只在这中间挑;化字不看。
    pub top: f32,
    pub bottom: f32,
}

/// 封面实物一帧要的全部输入,POD。镜像 `ui::VizControls` 加上视口尺寸。
///
/// 打包而不是摊成一串参数:这几样每加一件,`render_viz_frame` 的签名就长一截,
/// 调用处也看不出哪个位置是谁。apps/* 在 seam 处把 ui 那份平凡拷成这一份。
#[derive(Clone, Copy, Debug, Default)]
pub struct VizFrame<'a> {
    /// 播放页时钟,秒。门关即冻结。
    pub time: f32,
    /// `spectrum` 布局的载荷,频谱行在前。只用频谱行拆频段。
    pub audio: &'a [u8],
    /// 这一帧封面该怎么办。平帧恒为 [`CoverUpdate::Unchanged`]。
    pub cover: CoverUpdate<'a>,
    /// 视觉区里的指针。
    pub pointer: Pointer,
    /// 主体摆在哪、多大。由相机移轴做(见 `camera::lens`),场景图本身铺满整窗。
    pub placement: Placement,
    /// 窗口的物理像素尺寸。与当前纹理不同就按需重建(动态分辨率),0 尺寸忽略。
    pub width: u32,
    pub height: u32,
}

/// 把歌词画进场景的效果这一帧收到的消息。没在显示的也要收。
#[derive(Clone, Copy, Debug, Default)]
pub struct News<'a> {
    pub cover: CoverUpdate<'a>,
    /// 属于最近的那张封面,所以先收封面再收它。
    pub depth: DepthUpdate<'a>,
    pub lyrics: LyricUpdate<'a>,
    /// 只有化字用得上。
    pub rhythm: RhythmUpdate<'a>,
}

/// 化字与走进封面一帧要的全部输入。
#[derive(Clone, Copy, Debug, Default)]
pub struct WordsFrame<'a> {
    /// 播放页时钟,同 [`VizFrame::time`]。
    pub time: f32,
    /// 歌曲放到哪,毫秒。
    pub position_ms: i64,
    /// 动效停着:换句直接到位,不飞。
    pub still: bool,
    /// 同 [`VizFrame::audio`]。
    pub audio: &'a [u8],
    pub pointer: Pointer,
    pub news: News<'a>,
    /// 封面摆在哪、多大,同 [`VizFrame::placement`]。
    pub placement: Placement,
    pub words: WordStage,
    /// 画布的物理像素尺寸。
    pub width: u32,
    pub height: u32,
}
