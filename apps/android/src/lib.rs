//! Android 平台入口:被 `NativeActivity` 加载的 cdylib。
//!
//! 职责只有三件:初始化日志、初始化渲染后端、把控制权交给 UI 层。
//!
//! 构建走 cargo-ndk(见 `cargo xtask android`),产物 `libosmosis.so`
//! 由 `MainActivity` 通过 manifest 里的 `android.app.lib_name` 加载。

/// Android 入口点,在 `MainActivity` 加载本库后由 android-activity
/// 胶水代码调用。
///
/// `unsafe(no_mangle)`:关掉名字修饰,把符号以裸名 `android_main` 暴露给链接层,
/// 供 android-activity 的 C 胶水按约定名字 + 签名调用。Rust 2024 要求这类属性
/// 显式标 `unsafe` —— 裸符号可能与其他库撞名,且调用方签名编译器无法校验,契约
/// 由本函数保证。
///
/// `cfg(target_os = "android")`:`slint::android` 只在 android target 下存在,
/// 少了这行,host 上解析 `slint::android::AndroidApp` 就是 E0433。cargo 那边靠
/// default-members 排除本 crate 绕开了,但 IDE 照样按 host cfg 解析这个文件,于是
/// 常年一片红。cfg 让整段在 host 上直接不存在,两边一起治。见 ADR 0003。
#[cfg(target_os = "android")]
mod controls;

#[cfg(target_os = "android")]
mod device;

#[cfg(target_os = "android")]
mod downloads;

#[cfg(target_os = "android")]
mod updater;

#[cfg(target_os = "android")]
#[path = "../../viz_seam.rs"]
mod viz_seam;

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
fn android_main(app: slint::android::AndroidApp) {
    android_logger::init_once(
        android_logger::Config::default()
            .with_max_level(log::LevelFilter::Info)
            // logcat 的过滤标签。取 crate 名(即 `[lib] name`,也就是
            // `libosmosis.so` 里的那个名字),而不是另写一遍字面量 ——
            // 改名时 `adb logcat -s <tag>` 才不会跟着失灵。
            .with_tag(env!("CARGO_CRATE_NAME")),
    );
    log::info!("{} starting", env!("CARGO_CRATE_NAME"));

    // 会话、设置、封面与设备 id 的落点。安卓上 XDG_STATE_HOME 与 HOME 都没有,
    // 应用私有目录只有这一层拿得到 —— 不给的话一样都不落盘,现象是每次冷启动
    // 都回到登录页、设备 id 也跟着换(#100)。必须赶在 ui::run_with_renderers
    // 之前(登录态在那里恢复),也要赶在 init 之前(它会把 app 吃掉)。
    match app.internal_data_path() {
        Some(dir) => ui::set_state_dir(dir),
        None => log::warn!(
            "拿不到应用私有目录,登录态与设备 id 存不下来"
        ),
    }

    // APK 由系统启动,拿不到运行时环境变量(桌面那边是 `SLINT_MCP_PORT=8090 cargo run`)。
    // 故把构建期的端口烧进二进制,再在这里塞回进程环境 —— 必须赶在下面 android::init
    // 之前,后端初始化时才会读到它并起 MCP server。端口真源见 justfile 的 mcp_port。
    // unsafe:set_var 要求调用时无其他线程在读写环境;此处是 android_main 头部,
    // slint 与 bevy 都还没起线程,契约成立。
    #[cfg(feature = "mcp")]
    if let Some(port) = option_env!("SLINT_MCP_PORT") {
        unsafe {
            std::env::set_var("SLINT_MCP_PORT", port)
        };
    }

    // 必须先 init 设好 android 平台;Stage::new 建 render3d::Scene 时的
    // require_wgpu_29(Manual).select() 是把共享 device 转发给这个已设好的平台,
    // 顺序反了就没平台可转发。见 i-slint-backend-selector 的 android 分支。
    //
    // MCP server 由 init 内部的 set_platform() 顺带起来 —— 这是我们自己 fork
    // (见根 Cargo.toml 的 [patch])里补的:上游只在 backend-selector 路径挂了这个钩子,
    // 而 android::init 直接调 set_platform 把 selector 绕过去了,于是 MCP 永远不启动。
    // 已上报 slint#12446。曾经在这里手动调 i_slint_backend_testing::mcp_server::init()
    // 补刀,fork 之后不再需要,那份内部依赖也一并删了。
    //
    // 注意:MCP 起没起来看不到日志 —— bind 发生在事件循环的异步任务里,失败只 eprintln!
    // 到 stderr,而 Android 把 native 的 stderr 丢进 /dev/null。「装上了却连不上」时
    // 别翻 logcat,直接 curl 那个端口。(踩过一次:manifest 缺 INTERNET 权限导致 bind
    // EACCES,全程零日志。)
    // 媒体控件要 JavaVM,而它只能从 `app` 上取;`init` 会把 `app` 吃掉,
    // 所以先克隆一份留着(`AndroidApp` 内部是 Arc,克隆是廉价的)。
    let media_app = app.clone();
    // 名册里叫什么。要赶在 ui 连上信令之前。
    device::announce(&app);
    // 下载落点。与媒体控件同一条理由要提前克隆:`init` 会把 `app` 吃掉,
    // 而这两样都要从它身上取 JavaVM。
    ui::install_download_store(downloads::start(&app));
    // 应用内升级的安装器(#129)。只有发行档会用上它,debug 档由 ui 自己挡掉。
    updater::start(&app);
    slint::android::init(app)
        .expect("slint android init failed");

    ui::run_with_renderers(
        viz_seam::Stage::new(),
        // 系统媒体控件:锁屏与通知栏那条播放条由 SystemUI 画,我们只负责报
        // 状态与接按键(见 docs/adr/0020)。`app` 是 JavaVM 的唯一来源。
        move |hooks| controls::start(&media_app, hooks),
    );
}
