fn main() {
    // debug 档一律带上元素调试信息。它是 ElementHandle / MCP 元素树的**前提**,
    // 而少了它两者都不报错,只是查不到任何元素 —— 看起来像界面写错了。
    // 原先只由 `just desktop-dev` 设的 SLINT_EMIT_DEBUG_INFO 供着,于是裸
    // `cargo run` 与 `cargo test` 都掉进这个坑(见 crates/ui/tests/banner.rs)。
    //
    // release 是否带,由 SLINT_EMIT_DEBUG_INFO 决定(见 #99):release.yml
    // 给 MCP 校验的发行包设它为真值,普通发布件不设,产物里就不嵌元素名。
    println!(
        "cargo:rerun-if-env-changed=SLINT_EMIT_DEBUG_INFO"
    );
    let debug_info = std::env::var("PROFILE")
        .is_ok_and(|profile| profile == "debug")
        || std::env::var("SLINT_EMIT_DEBUG_INFO")
            .is_ok_and(|v| v != "0" && !v.is_empty());

    // 字族按目标平台分两份(fonts/build.py):桌面带合并好的中日韩子集,安卓只带拉丁,
    // 中文由系统的 Noto Sans CJK 接 —— 同一个设计,不必再背十几兆。
    let target_os = std::env::var("CARGO_CFG_TARGET_OS")
        .unwrap_or_default();
    let side = if target_os == "android" {
        "android"
    } else {
        "desktop"
    };
    let fonts = std::path::Path::new(
        &std::env::var("CARGO_MANIFEST_DIR")
            .expect("cargo sets CARGO_MANIFEST_DIR"),
    )
    .join("fonts")
    .join(side);
    println!("cargo:rerun-if-changed={}", fonts.display());
    // 播放页的字由粒子拼(src/viz.rs 的 LYRIC_FONTS),用的是同一份字体文件。
    println!(
        "cargo:rustc-env=OSMOSIS_FONT_DIR={}",
        fonts.display()
    );

    let config = slint_build::CompilerConfiguration::new()
        .with_library_paths(
            std::collections::HashMap::from([
                ("osmosis-fonts".to_owned(), fonts),
                (
                    "unicat".to_owned(),
                    // unicat-switch-slint 的 build.rs 经 `links` 交过来的目录。不把它当
                    // build-dependency 引:那会另编一份 slint 特性不同的副本,
                    // SLINT_LIVE_PREVIEW=1 下那份生成热重载代码、自己却没开
                    // `live-preview`,`just desktop-dev` 编不过(17 个 E0433)。
                    std::env::var_os("DEP_UNICAT_SWITCH_LIBRARY_PATH")
                        .map(std::path::PathBuf::from)
                        .expect("unicat-switch-slint 经 links 给出 library_path"),
                ),
            ]),
        )
        // Material 风格在 Android 上缩放效果最好,且支持深色主题。
        // 注意:style 是编译期选定的,六端目前共用这一种。
        .with_style("material".into())
        .with_debug_info(debug_info);
    slint_build::compile_with_config(
        "slint/app.slint",
        config,
    )
    .expect("slint compilation failed");
}
