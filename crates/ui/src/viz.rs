//! 显卡画面的 seam 数据:UI 侧攒好的一帧控制量,POD,不涉 wgpu 类型。
//!
//! 镜像分离:apps/* 在 seam 处把它平凡拷给 render3d,ui 与 render3d 互不依赖。画哪三块、
//! 由谁画见 [`painter`],这里是播放页场景那一块的控制量与三块共用的封面、音频。
//!
//! 用户选的是哪个效果、怎么记住,在 [`effect`] 里。

/// 音频载荷字节数:512 频谱 + 512 波形(`audio::spectrum` 的布局,
/// 与 render3d 的 `AUDIO_BYTES` 手工对齐 —— 三个 crate 互不依赖)。
pub const VIZ_AUDIO_BYTES: usize = 1024;

/// 一帧播放页视觉的控制量。
pub struct VizControls {
    /// 播放页时钟,秒。门关着时不走,重开门画面从定格处继续。
    pub time: f32,
    /// 歌放到第几毫秒。唱到哪一句由它定。
    pub position_ms: i64,
    /// 换句直接到位,不飞:动效停着或被关掉,或者暂停时跳转过。
    pub still: bool,
    /// 频谱行在前、波形行在后,共 [`VIZ_AUDIO_BYTES`] 字节。
    pub audio: [u8; VIZ_AUDIO_BYTES],
    /// 这一帧封面该怎么办。平帧恒为 [`CoverUpdate::Unchanged`] ——
    /// 一张封面是兆级的字节,每帧搬一次纯属白耗。
    pub cover: CoverUpdate,
    /// 封面的远近图。只有走进封面用得上。
    pub depth: DepthUpdate,
    /// 视觉区里的指针,驱动拖动(封面偏转、松手回弹)。
    pub pointer: VizPointer,
    /// 当前效果的编号,见 `.slint` 的 `viz-effect`。越界由消费方兜底。
    pub effect: i32,
    /// 整首歌词,换了一份才给。
    pub lyrics: VizLyrics,
    /// 整首歌的节奏,换了一份才给。
    pub rhythm: VizRhythm,
    /// 主体摆在窗口的哪儿、多大。版式由 `playpage.slint` 算,render3d 只管照做。
    pub placement: VizPlacement,
    /// 字摆在哪、多大、显几成。同样由 `playpage.slint` 算。
    pub words: VizWordStage,
}

/// 一句歌词。时刻是歌曲里的毫秒,照平台给的原样:会乱序、重叠,`end_ms` 不可信。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VizVerse {
    pub start_ms: i64,
    pub end_ms: i64,
    pub text: String,
    /// 译文。没有译文、或者译文开关关着是 `None`。
    pub gloss: Option<String>,
}

/// 歌词这一帧的去向。没有歌词 = 空的一份。
#[derive(Clone, Debug, Default)]
pub enum VizLyrics {
    #[default]
    Unchanged,
    Show(std::rc::Rc<[VizVerse]>),
}

/// 歌里的一段:有稳定拍子的一个小节,或一段没有的。时刻是歌曲里的秒。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VizStretch {
    pub start: f64,
    pub end: f64,
    /// 比这首歌响起来时高多少分贝:0 是一样响,轻的是负数。
    pub loudness: f32,
    /// 从首拍起均分成几拍;0 是没有稳定的拍子。
    pub beats: u8,
}

/// 节奏这一帧的去向。
#[derive(Clone, Debug, Default)]
pub enum VizRhythm {
    #[default]
    Unchanged,
    /// 换歌了;这首还没听出来是 `None`。
    Show(Option<std::sync::Arc<[VizStretch]>>),
    /// 还是那首歌,又多听了一截。
    Refine(std::sync::Arc<[VizStretch]>),
}

/// 字摆在哪。归一到窗口宽高(0..1,左上原点)。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct VizWordStage {
    /// 第一行字的中线,以窗口高计。
    pub line_y: f32,
    /// 原文与译文的字号,以窗口高计。
    pub size: f32,
    pub gloss_size: f32,
    /// 字最宽占到窗口宽的几成。
    pub width: f32,
    /// 字此刻有多显。展开整栏歌词时收到 0,粒子随之回到封面上。
    pub presence: f32,
    /// 字能站的上下界,以窗口高计。只有自己挑地方的走进封面看它。
    pub top: f32,
    pub bottom: f32,
    /// 下一句第一行的中线,以窗口高计。
    pub next_y: f32,
    /// 化字的场景铺开几成:只看一句与没有歌词时是 1,摆着整栏歌词时是 0。
    pub open: f32,
}

/// 播放页画歌词用的字体:内嵌的 700 那一份,与界面同一个字族。安卓那份只有拉丁,中日韩走系统字体。
pub static LYRIC_FONTS: &[&[u8]] =
    &[include_bytes!(concat!(
        env!("OSMOSIS_FONT_DIR"),
        "/osmosis-sans-700.ttf"
    ))];

/// 封面(3D 主体)摆在窗口的哪儿、多大。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct VizPlacement {
    /// 封面中心,归一到 0..1(左上原点)。
    pub x: f32,
    pub y: f32,
    /// 封面边长是窗口高的几倍。
    pub side: f32,
}

/// 播放页封面这一帧的去向。
///
/// 三态而不是 `Option`:换歌与拿到新封面**是两件事**,中间隔着几百毫秒的网络。
/// 两者挤进一个 `Option` 的话,「还没有新的」与「这一首没有」长得一样,
/// 于是播放页会一直挂着上一首的封面。
#[derive(Clone, Default)]
pub enum CoverUpdate {
    /// 没有新消息,保持现状。绝大多数帧都是这个。
    #[default]
    Unchanged,
    /// 换歌了,先退回空白 —— 旧封面配新歌比空着更误导。
    Clear,
    /// 新封面到了,换上并起一次切歌过渡。
    ///
    /// `Arc` 是因为这张图有三个去处:播放页的 3D 场景、它底下的流动背景,以及系统媒体
    /// 控件(安卓要拿它转 `Bitmap`)。兆级的字节拷几份没有意义 —— 都只读。
    Show(std::sync::Arc<VizCover>),
}

impl CoverUpdate {
    /// 有消息:换歌了,或新封面到了。
    pub(crate) fn is_news(&self) -> bool {
        !matches!(self, Self::Unchanged)
    }
}

/// 封面的远近图这一帧的去向。它总是属于最近一次 [`CoverUpdate::Show`] 的那张封面,
/// 换封面即作废。
#[derive(Clone, Default)]
pub enum DepthUpdate {
    #[default]
    Unchanged,
    Show(std::sync::Arc<DepthMap>),
}

/// 封面上每一处有多近:单通道,逐行紧排,255 最近。
pub struct DepthMap {
    pub width: u32,
    pub height: u32,
    pub near: Vec<u8>,
}

/// 视觉区指针的一帧状态,位置归一到 0..1(左上原点)。
///
/// `active` 为假表示指针不在视觉区里 —— 这一帧不拖动。
#[derive(Clone, Copy, Debug, Default)]
pub struct VizPointer {
    pub x: f32,
    pub y: f32,
    pub down: bool,
    pub active: bool,
}

/// 送给播放页场景的封面像素:RGBA8,行优先,长度恒为 `width × height × 4`。
///
/// 与 [`crate::SceneControls`] 同一个镜像分离模式:POD,不涉 wgpu 与 bevy 类型,
/// apps/* 在 seam 处平凡拷给 render3d。
pub struct VizCover {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// 解出来的封面裸像素,与 [`VizCover`] 是同一个东西 —— 解码的出口就是 seam 的入口,
/// 中间那一次逐字段拷贝没有意义。
///
/// 名字留两个,是因为两端说的是两件事:`cover` 模块产的是「这张封面的像素」,
/// seam 传的是「这一帧要送进播放页场景的封面」。类型别名而非新结构体,则是因为
/// **定义必须在 wasm 上也存在** —— `mod cover` 只在原生编译(它要 `image`),
/// 而 `CoverFeed` 是两端共用的。
pub type CoverPixels = VizCover;

/// 可视化的数据来源。原生是频谱分析器的句柄;wasm 没有原生音频栈,
/// 用 `Infallible` 占位 —— 恒为 `None`,取帧代码不必写平台判断。
#[cfg(not(target_arch = "wasm32"))]
pub(crate) type Source = Option<audio::spectrum::Analyzer>;
#[cfg(target_arch = "wasm32")]
pub(crate) type Source = Option<core::convert::Infallible>;

/// 取一帧音频载荷。没有分析器(wasm / 无声卡)给 `None`,这一帧不渲。
pub(crate) fn payload(
    source: &Source,
) -> Option<[u8; VIZ_AUDIO_BYTES]> {
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(analyzer) = source {
        let frame = analyzer.frame();
        let mut audio = [0u8; VIZ_AUDIO_BYTES];
        audio[..frame.spectrum.len()]
            .copy_from_slice(&frame.spectrum);
        audio[frame.spectrum.len()..]
            .copy_from_slice(&frame.waveform);
        return Some(audio);
    }
    #[cfg(target_arch = "wasm32")]
    let _ = source;
    None
}

pub(crate) mod effect;
mod painter;

pub use painter::{
    FlowControls, Painted, Painter, PressColors,
    PressControls, PressLayout,
};
