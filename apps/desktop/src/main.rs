//! 桌面平台入口(linux / windows / macOS)。
//!
//! 职责:初始化日志、初始化渲染后端、把控制权交给 UI 层。
//!
//! `render3d` 先用共享 wgpu device 配好 Slint 的 wgpu 后端(必须在建窗口前),
//! 再把画三块显卡画面的 `Stage` 交给 `ui::run_with_renderers`。
//!
//! 运行:`nix-shell slint.nix --run "cargo run -p app-desktop"`

mod display_guard;
mod downloads;
mod log_file;
mod mpris;
mod single_instance;
#[path = "../../viz_seam.rs"]
mod viz_seam;

/// 与 `assets/io.github.osmosis.desktop` 的文件名 stem 同名(xdg 约定)。
const APP_ID: &str = "io.github.osmosis";

/// 入口装好落点后，共享下载链路才接受桌面下载请求。
fn install_downloads() {
    match downloads::Store::new() {
        Ok(store) => {
            ui::install_download_store(Box::new(store))
        }
        Err(err) => {
            log::warn!("桌面下载落点初始化失败: {err}")
        }
    }
}

/// 建窗口前报 app_id:窗口管理器靠它认出窗口、对上 .desktop。平台由 `Stage::new` 选定,
/// 所以排在它后面。
fn announce_app_id() {
    if let Err(err) = slint::set_xdg_app_id(APP_ID) {
        log::warn!("设置 xdg app_id 失败: {err}");
    }
}

fn main() {
    // 这里占下 log 的全局 logger 之后,bevy 的 LogPlugin 就装不上它那个 log 到
    // tracing 的桥接,启动时会报一条 "Could not set global logger",属于预期。
    // 两套日志都照常输出:wgpu 的 log:: 记录走 env_logger,bevy 自己的 tracing
    // 事件走 LogPlugin 的 subscriber。别照那条提示去 disable::<LogPlugin>(),
    // 它会把 bevy 的着色器编译与管线创建错误一起弄哑,见 Cargo.toml 里 bevy 那段。
    // 除了 stderr 还写一份进状态目录(#145),见 log_file.rs。
    // 下面每条退出路径都不跑析构,走之前要 drop 它,排队的日志才写得完。
    let log = log_file::init();

    // AI 会话里的 debug 实例只许开在无头显示里,不抢用户桌面的焦点(MEO-1900)。
    #[cfg(debug_assertions)]
    if let Err(msg) =
        display_guard::check(|k| std::env::var(k).ok())
    {
        eprintln!("{msg}");
        drop(log);
        std::process::exit(2);
    }

    // 启动锁在**一切之前**:两个实例会抢同一块声卡各放各的歌,而 MCP 那个固定
    // 端口只有先起来的抢得到 —— 调试时连上的可能是上次忘了关的那个实例。
    // `_lock` 要活到 main 结束,丢掉它就等于开门。
    let Ok(_lock) = single_instance::claim() else {
        eprintln!(
            "已经有一个 osmosis-desktop 在跑了。先关掉它,或者 just desktop-kill。"
        );
        drop(log);
        std::process::exit(1);
    };

    install_downloads();

    // Stage::new 会配置 Slint 的 wgpu 后端,必须在 ui 建窗口之前发生 —— 故先建它。
    let stage = viz_seam::Stage::new();
    announce_app_id();
    ui::run_with_renderers(
        stage,
        // 系统媒体控件:Linux 上是 MPRIS,别的桌面还没有(见 docs/adr/0020)。
        mpris::start,
    );

    // 事件循环已经返回,进程该走了 —— 但**不能让它自然返回**,否则 debug 构建关窗必崩
    // (exit 134,见 issue #15)。
    //
    // 链路:Slint 把它的 `SlintContext` 放在一个 thread_local 里,窗口、渲染器、以及我们
    // 挂上去的渲染通知闭包(连同 bevy `Scene`)都吊在它下面。main 返回后
    // glibc 跑 `__call_tls_dtors`,这棵图才开始析构,于是 `wgpu::Queue::drop` 落在 TLS
    // 析构阶段;它要取 `SnatchLock`,而那把锁的递归检测(wgpu-core 29 `snatch.rs`,
    // `#[cfg(debug_assertions)]`)自己也存在一个 thread_local 里,**那时已经析构了** ——
    // 读它 panic,drop 里 panic 直接 abort。两个 TLS 同在主线程,析构顺序不定,谁先没谁背锅。
    //
    // 两条走不通的路,别再试:
    //
    // - 提前放掉自己那份 wgpu 句柄。Slint 的渲染器还持着一份,最后一次释放仍落在 TLS 里。
    // - `std::process::exit`。它调的是 libc `exit()`,退出处理器与 TLS 析构器照样跑 ——
    //   实测退出码仍是 134,与不加时一字不差。
    //
    // 所以要 `_exit`:直接进 `exit_group`,谁的析构都不跑。代价是析构函数不执行 ——
    // GPU 与音频设备由内核回收。已完成的下载在发布前已 flush；未完成下载的
    // 待定文件不会析构清理，由下次初始化下载落点时回收。
    // 日志由单独的线程写(log_file.rs),这里先等它写完;磁盘卡死时约一秒后放弃剩下的。
    //
    // release 构建其实不受影响(那段递归检测只在 debug 下编进去),但开发全程跑的是
    // debug,core dump 会污染崩溃统计。
    //
    // 回归验收:`just desktop-exit-check`。
    drop(log);
    #[cfg(unix)]
    // SAFETY: `_exit` 无条件终止进程,没有可被破坏的不变量;此刻也没有别的线程在等我们。
    unsafe {
        libc::_exit(0)
    }
    #[cfg(not(unix))]
    std::process::exit(0);
}
