//! UI 层:界面的声明,以及界面与客户端领域([`app_core`])之间的双向绑定。
//!
//! 本 crate 也是**组装点**:它把 [`api`] 的请求函数注入 [`app_core`],
//! 让二者互不相识。依赖方向单向,反向永久禁止。见 `docs/adr/0003`。
//! 各平台入口(`apps/*`)在初始化好渲染后端之后调用 [`run`]。

slint::include_modules!();

pub use media::{
    MediaCommand, MediaControls, MediaHooks, MediaStatus,
    NoControls, NowPlaying,
};
// 循环三态过 seam 原样透传:平台层(MPRIS/安卓)拿它翻成各自的方言。
pub use app_core::LoopMode;

mod viz;
pub use viz::{
    CoverUpdate, DepthMap, DepthUpdate, FlowControls,
    LYRIC_FONTS, Painted, Painter, PressColors,
    PressControls, PressLayout, VIZ_AUDIO_BYTES,
    VizControls, VizCover, VizLyrics, VizPlacement,
    VizPointer, VizRhythm, VizStretch, VizVerse,
    VizWordStage,
};

// 封面的解码与两套缓存。只在原生 target 上编,理由见模块开头。
#[cfg(not(target_arch = "wasm32"))]
mod imagery;

// 整页的绑定:登录、个人主页、搜索。
mod pages;
// 「我的库」:红心与歌单。
mod library;

// 播放进度的格式化。与列表里的时长同一条规矩:算在 Rust 侧,`.slint` 里只摆。
mod progress;
// 数怎么写:千分位。
mod numerals;

// 一次性提示的唯一出口。所有端都要 —— 报错的路各端都有。
mod notice;

mod media;
mod music;
// 下载的落点由平台入口注入,与系统媒体控件同一个接缝形状(docs/adr/0020)。
// 安卓那一份走 MediaStore;没人注入就是这一端不支持下载。
#[cfg(not(target_arch = "wasm32"))]
pub use music::{
    DownloadCommit, DownloadDeletion, DownloadEntry,
    DownloadListing, DownloadStore, install_download_store,
};

// 明暗主题。颜色在 slint/theme.slint,这里只管那一位布尔值住在哪。
mod theme;
// 「动态效果」开关与设置页的日夜开关(unicat-switch)。
mod motion;
// 设置页的档位与应用内升级。安装器由平台入口注入,同下载落点的接缝形状。
#[cfg(not(target_arch = "wasm32"))]
mod update;
#[cfg(not(target_arch = "wasm32"))]
pub use update::{
    Install, install_failed, install_updater,
};
// 信令连接与遥控。只在原生上有(见 `Cargo.toml` 的条件依赖)。
#[cfg(not(target_arch = "wasm32"))]
mod sync;

use slint::{ComponentHandle, RenderingState};

// 帧循环这一侧。
mod runtime;

pub use runtime::render_loop::run_with_renderers;

/// 帧率读数开不开。`OSMOSIS_FPS` 设成任意值即开,与 `OSMOSIS_DESTINATION` 同属调试开关。
///
/// 曾经是个 feature,但它不门控任何依赖 —— 关掉省下的只有一个 2Hz 定时器和每帧一次自增,
/// 却要在四个 manifest 里各声明一遍、还被三个 `bevy-3d` 隐含。开发时想不想看,本就不是
/// 编译期该管的事。
///
/// 两条路都要:桌面读运行期环境变量,拨开关不必重编;wasm 与 APK 读不到运行期环境变量
/// (页面由浏览器拉起、APK 由系统拉起),只能构建期烧进去 —— 同 `apps/android` 待
/// `SLINT_MCP_PORT` 的办法。
fn fps_enabled() -> bool {
    std::env::var("OSMOSIS_FPS").is_ok()
        || option_env!("OSMOSIS_FPS").is_some()
}

/// 主线程卡顿探针开不开,见 `runtime::frame_stats::stall`。两条路的理由同 [`fps_enabled`]。
fn stall_enabled() -> bool {
    std::env::var("OSMOSIS_STALL").is_ok()
        || option_env!("OSMOSIS_STALL").is_some()
}

/// 最大目的地编号:9 = 已屏蔽(编号表见 `musicnav.slint` 的 `Destinations`)。
///
/// 与那张表手工对齐 —— Slint 的全局属性不能当 Rust 常量用,加目的地时两处都要动。
/// 加漏了的症状是「`OSMOSIS_DESTINATION=9` 静默停在别的页」。
const MAX_DESTINATION: i32 = 9;

/// 创建窗口并完成所有领域状态绑定。[`run`] 与 [`run_with_renderers`] 的公共前半段。
///
/// 顺带交出按需渲染的节拍(`runtime::pace`)与显卡画面的几个取用口(频谱、歌词、封面、网点浓度):后者由 music 产出,
/// 而消费它们的渲染通知回调装在 [`run_with_renderers`] 里 —— 两处只在这里相遇。
///
/// 调用前平台入口必须已经初始化好 slint 的渲染后端。
fn build_ui(
    media: impl FnOnce(MediaHooks) -> Box<dyn MediaControls>,
) -> (
    MainWindow,
    std::rc::Rc<runtime::pace::Pace>,
    music::Feeds,
    runtime::trace::Frames,
) {
    let ui = MainWindow::new()
        .expect("failed to create main window");
    // 按需渲染的唤醒入口要赶在一切绑定之前接上:绑定里就有会叫醒循环的路
    // (封面、缩略图),接晚了那几下叫醒落空。
    let pace = runtime::pace::bind(&ui);

    // 先恢复上次的登录态,再绑界面 —— 绑定那一步会按登录与否决定先拉什么。
    // 恢复出来的 token 可能已被服务端吊销,那要等第一次请求 401 才知道。
    api::session::restore();
    // 接登录页。它按恢复出来的会话决定开局是登录页还是主界面。
    pages::account::bind(&ui);

    // 主题要在别的绑定之前恢复:颜色是全局的,晚一步会让开局那一帧
    // 用错配色闪一下。
    theme::bind(&ui);
    pages::profile::bind(&ui);
    #[cfg(not(target_arch = "wasm32"))]
    update::bind(&ui);
    motion::bind(&ui);
    // 播放页效果的选择跟着设备走,与主题、动态效果同一处落盘。
    viz::effect::bind(&ui);

    let (feeds, frames) = music::bind(&ui, media);

    ui.global::<Shell>().set_show_fps(fps_enabled());
    ui.global::<Shell>()
        .set_platform(platform_name().into());
    // web 用 femtovg，画不出背景模糊；其余各端都是 Skia。歌词栏的虚化看它。
    ui.global::<Glass>()
        .set_available(cfg!(not(target_arch = "wasm32")));
    // 设置页「关于」那一行。版本取本 crate 的(workspace 里同一个版本号)。
    ui.global::<Profile>().set_about_line(
        format!(
            "Osmosis {} · Slint + Bevy",
            env!("CARGO_PKG_VERSION")
        )
        .into(),
    );
    // 开局停在哪个目的地。默认每日推荐,`OSMOSIS_DESTINATION` 覆盖它 —— 那是调试开关,
    // 截图配方靠它直接截到某一页,不必再靠 MCP 模拟点击(那条路上有一串
    // 静默失败的坑,见 docs/note/dev-workflow.md「验证的坑」)。没设或设歪了就留在每日推荐。
    // 走 `go` 而不是直接写编号:那一页该取的数要跟着取。
    if let Ok(destination) =
        std::env::var("OSMOSIS_DESTINATION")
        && let Ok(destination) = destination.parse::<i32>()
    {
        ui.global::<Destinations>().invoke_go(
            destination.clamp(0, MAX_DESTINATION),
        );
    }
    (ui, pace, feeds, frames)
}

/// 会话、设置、封面与设备 id 的落点。与下载落点同一个接缝形状:
/// 安卓的应用私有目录只有平台入口那一层拿得到(`android_main` 的
/// `internal_data_path`),环境变量在那里给不出(#100)。
///
/// 必须赶在 [`run`] / [`run_with_renderers`] 之前 —— 登录态正是在那里恢复的。
/// 不调的端(桌面、web)照旧按 `XDG_STATE_HOME` / `HOME` / localStorage 走。
pub fn set_state_dir(dir: std::path::PathBuf) {
    api::set_state_dir(dir);
}

/// 平台入口报上这台设备的名字,在别的设备上照它显示。不报就读主机名。
///
/// 必须赶在 [`run_with_renderers`] 之前:信令在那里面连上。
#[cfg(not(target_arch = "wasm32"))]
pub fn set_device_name(name: String) {
    sync::link::set_device_name(name);
}

/// 创建窗口、绑定领域状态,然后运行事件循环直到窗口关闭。
///
/// 各平台入口在初始化好渲染后端后调用。不带 bevy 的端(web / ios)走这里:
/// 显卡画的三张图恒为空图,播放页退回糊封面背景与整栏歌词、海报退回静止的网点,`.slint` 里零平台判断。
pub fn run() {
    // 这条路上的端(web / iOS)还没有系统媒体控件的实现。
    let (ui, _pace, _feeds, _frames) =
        build_ui(|_| Box::new(NoControls));
    // 没有粒子可拼字,化字退回整栏歌词。
    ui.global::<Viz>().set_staged(false);
    // Timer 必须活到事件循环结束,否则会被立即析构、不再触发。
    // 关掉时连建都不建 —— 空转的 2Hz 唤醒在移动端是白耗电。
    let _fps_timer = fps_enabled().then(|| {
        let (frames, timer) =
            runtime::frame_stats::fps::start(&ui);
        // 无 bevy 的路径上没人装渲染通知,帧计数在这里自己接。
        ui.window()
            .set_rendering_notifier(move |state, _| {
                if matches!(
                    state,
                    RenderingState::BeforeRendering
                ) {
                    frames.set(frames.get() + 1);
                }
            })
            .ok();
        timer
    });

    ui.run().expect("event loop failed");
}

/// 当前编译目标的平台名,显示在标题里。
///
/// wasm 上 `std::env::consts::OS` 是 `"unknown"`,所以它得单独一支;其余各端
/// consts::OS 已经给出 android / ios / linux / windows / macos。
/// 全小写,与 cargo target 名对齐 —— 你看到的就是编译时选的那个 target。
fn platform_name() -> &'static str {
    if cfg!(target_arch = "wasm32") {
        "wasm"
    } else {
        std::env::consts::OS
    }
}
