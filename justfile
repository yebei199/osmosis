# 本机的 .env 进配方的环境(邀请码、测试账号)。文件不存在也不报错,
# CI 上就是这样跑的。它在 .gitignore 里 —— 邀请码进了历史就等于没有邀请码。
set dotenv-load := true

apk := "dist/osmosis-debug.apk"
# 应用内嵌 MCP server 的端口(见 mcp-* 配方与 .mcp.json)。桌面与真机**各占一个**:
# 同一时刻两边都可能开着,共用一个号的话 `adb forward` 一挂,桌面就起不来,而 AI
# 客户端连过去看到的是手机(踩过,见 mcp-port-free 的注释)。
#
# 真机那个是**烧进 APK 的**(apps/android/src/lib.rs 的 option_env!),改它要重出包,
# 所以让桌面让路、真机留在 8090。改任一个都要同步改 .mcp.json —— 那是 AI 客户端的地址。
mcp_port := "8090"
desktop_mcp_port := "8091"
# 发行构建烘进二进制的服务端地址(crates/api 的 option_env!,编译期生效)。
# 两个后端跑在 main-vps 的 k3s 上(infra#67);music.cryptorust.uk 经 Cloudflare Tunnel 公网可达(infra#83),
# music.k3s.cryptorust.uk:32443 是 tailnet 内的直连入口,两者同一 backend。
# 规则:**debug 连本机后端,release 连这里**,两者不能一样(AGENTS.md)。
# 只有 release 配方(android-build / desktop-install / release)读它;dev 配方(desktop-dev / mcp-android)
# 反而把这个变量清掉,落回 crates/api 的缺省 local_api。
production_api_base := "https://music.cryptorust.uk"
api_base := env('OSMOSIS_API_BASE', production_api_base)
# debug 构建连的本机后端,即 crates/api 里 base_url() 的缺省值。只给 local-backend-up 探活用,
# 不往构建里传:dev 配方反而要把 OSMOSIS_API_BASE 清掉(env -u),见 desktop-dev。
local_api := "http://127.0.0.1:3000"
# 带网易云凭据的那份 bang-dream;~/RustroverProjects/bang-dream 那份没有 data/,起来了也取不到歌。
bang_dream_repo := env('BANG_DREAM_REPO', home_directory() / "projects/bang_dream")
# 文件系统 socket 跨 Claude 的网络命名空间；父目录只允许当前用户访问。
pg_state := env('XDG_STATE_HOME', home_directory() / ".local/state") / "osmosis-postgres"
pg_socket := pg_state / "socket"
pg_url := "postgres://slint:devonly@localhost/osmosis?host=" + encode_uri_component(pg_socket)
# 生产平板的 ro.product.model。debug 包拒装到它上面,见 android-not-production。
production_tablet_model := "NP06J"
# rollout 要装 release 的设备(ro.product.model):努比亚平板、三星手机。开发机不在名单上。
rollout_models := env('ROLLOUT_MODELS', production_tablet_model + " SM-A376B")
# 上面那几台的无线 adb 主机。掉线时 rollout 扫端口重连(连接端口会变,IP 在路由器上固定)。
rollout_adb_hosts := env('ROLLOUT_ADB_HOSTS', "192.168.31.51 192.168.31.248")
# release APK 签名证书的 SHA-256,即设备上已装那把 key(pc1 的 debug keystore,#127 评论)。
# 证书指纹是公开信息;密钥文件本身不进版本库,见 release/README.md「签名」。
release_cert_sha256 := "030e9bc786079d54952b0f7f4cafacb6af6417776db69b2378921ca641717e72"
# web-dev 静态服务器的端口。刻意避开 8080/8000 这类烂大街的号:那些常年被别的项目
# 的 dev server 占着,撞上了只会得到一句 Address already in use。
web_port := "8073"

# 无参数时列出全部配方(按 group 分组),而非直接跑第一条
_default:
    @just --list

# 本地跑一遍 CI 会跑的全部检查。dev 上的 push 不触发 CI,提交前跑这个
# 与 .github/workflows/ci.yml 一一对应,命令逐字相同
[group('ci')]
ci: ci-fmt ci-test ci-cross ci-boundaries
    @echo "==> CI 全部通过"

# 不套 nix-shell:slint.nix 给的是 fontconfig、alsa 这类原生库,rustfmt 一个都不用,
# 而 Rust 工具链本来就来自外面的环境。CI 那个 fmt job 同样什么都不装
#
# 格式。放在 ci 的最前面 —— 它几秒出结果,后面每一条都要先编一遍整棵依赖树
[group('ci')]
ci-fmt:
    cargo fmt --all --check

# **一条命令都不设 RUSTFLAGS**。它进 cargo 的构建指纹,而且是整棵依赖树的 ——
# 设了它,`just ci` 与 `just desktop-dev` 各自维护一套 500 多个 crate 的产物,
# 来回切就是来回冷编。warning 的拦截改由 clippy 的 `-- -D warnings` 承担:
# 那是传给最终 crate 的参数,不进依赖指纹,且 clippy 本就涵盖全部 rustc lint。
#
# 依赖 pg:server 的集成测试打真库,容器停着这一条整片红,报的还是 PoolTimedOut。
# CI 那边给 test job 挂了同款 Postgres service,两边因此测的是同一件事。
# rustfs 同理:`server/tests/objects.rs` 打的是真 S3
#
# 桌面链路:单测 + clippy(-D warnings,和 CI 一致),外加 server 与 xtask
[group('ci')]
ci-test: pg rustfs
    # nextest 每条测试独立进程，UI 合并成一个产物后仍隔离 Slint 的全局状态。
    CARGO_BUILD_JOBS=4 nix-shell slint.nix --run 'nice -n 19 cargo nextest run --no-run --locked'
    CARGO_BUILD_JOBS=4 nix-shell slint.nix --run 'cargo nextest run --locked'
    CARGO_BUILD_JOBS=4 nix-shell slint.nix --run 'nice -n 19 cargo test --locked --doc'
    # 能力层与服务端都不在 default-members 里(它们由 ui 注入,不是它的依赖树入口),
    # 裸 `cargo test` 只编不测。不点名的话,同播那三条端到端测试一次都不会跑。
    CARGO_BUILD_JOBS=4 nix-shell slint.nix --run 'nice -n 19 cargo nextest run --no-run --locked -p audio -p syncplay -p server -p osmosis-depth -p xtask'
    CARGO_BUILD_JOBS=4 nix-shell slint.nix --run 'cargo nextest run --locked -p audio -p syncplay -p server -p osmosis-depth -p xtask'
    CARGO_BUILD_JOBS=4 nix-shell slint.nix --run 'nice -n 19 cargo test --locked --doc -p audio -p syncplay -p server -p xtask'
    CARGO_BUILD_JOBS=4 nix-shell slint.nix --run 'nice -n 19 cargo clippy --locked --all-targets -- -D warnings'
    CARGO_BUILD_JOBS=4 nix-shell slint.nix --run 'nice -n 19 cargo clippy --locked --all-targets -p audio -p syncplay -p server -p osmosis-depth -p xtask -- -D warnings'

# agent 的快速档(profile.agent,见 Cargo.toml):只验证编译和逻辑,不替代 `just ci`
agent-build *args:
    nix-shell slint.nix --run 'nice -n 19 cargo build --locked --profile agent {{args}}'

# 白天开发的唯一检查。--all-targets 不能省：单点 -p ui 时少了测试依赖带进来的 slint feature,
# 生成代码会报 load_image_from_embedded_data 找不到
agent-check *args:
    nix-shell slint.nix --run 'nice -n 19 cargo check --locked --profile agent --all-targets {{args}}'

agent-test *args:
    nix-shell slint.nix --run 'nice -n 19 cargo nextest run --locked --cargo-profile agent {{args}}'

# 本地跑不动的端,至少保证能编译。android 的 build.rs 要 platform jar,故走 Android.nix
# web / iOS 已冻结(#105),不在此列 —— 解冻前不再为它们付编译税
#
# 走 clippy 而不是 check:`cfg(target_os = "android")` 里的代码在桌面那条 clippy 上
# 根本不参与编译,lint 一条都报不到它 —— 这一条是它唯一的门
[group('ci')]
ci-cross:
    CARGO_BUILD_JOBS=4 nix-shell Android.nix --run 'nice -n 19 cargo clippy --locked -p app-android --target aarch64-linux-android -- -D warnings'

# 架构边界(docs/adr/0001、0002)。与 CI 调的是同一份 xtask 代码
[group('ci')]
ci-boundaries:
    CARGO_BUILD_JOBS=4 nix-shell slint.nix --run 'nice -n 19 cargo --locked xtask boundaries'

# 热重载 UI 开发:编辑 crates/ui/slint/*.slint 保存即刷新运行中的窗口(改 Rust 逻辑仍需重启)
# 左上角帧率读数:`OSMOSIS_FPS=1 just desktop-dev`(运行期开关,不必重编)
#
# **MCP 默认开着**。调试与验证一律走它 —— 读元素树、模拟点击、量真实尺寸,
# 都比对着截图猜可靠。三个开关缺一不可,所以焊在这条配方里而不是让人记:
# feature `mcp`、构建期 SLINT_EMIT_DEBUG_INFO、运行期 SLINT_MCP_PORT。
# 其中调试信息现在由 crates/ui/build.rs 在 debug 档一律打开(元素树少了它就是空的,
# 且不报错),这里保留显式设置只为把三样凑齐、一眼看得全。
# 发布产物不受影响:`cargo build --release` 与 APK 都不带 mcp(见 apps/desktop 的 features)。
#
# 连本机后端(local_api),没起就在编译前失败。`env -u OSMOSIS_API_BASE`:shell 里
# 残留的那个变量会被 option_env! 烘进去,悄悄连到别处;清掉而不是显式设成 local_api,
# 是为了和 `just shot`、裸 cargo build 共用同一份构建指纹,来回切不重编。
#
# 默认开在**看不见的无头显示**里(test/headless/,MEO-1900):用户桌面上不出窗口、不抢焦点,
# 和用户自己开着的实例并存。MCP 照旧转发到 8091,驱动和验证的方式不变;热重载照常
# (判据仍是日志里那行 `Reloaded component`)。要截当前画面:
# `bun test/headless/headless.ts capture --dir <启动时打印的会话目录> --out a.png`。
# 用户本人要看窗口时带 `OSMOSIS_SHOW_WINDOW=1 just desktop-dev`,开到真实桌面;
# debug 构建在 AI 会话里没带这个开关就拒绝开到真实桌面(apps/desktop/src/display_guard.rs)。
#
# 声音默认进虚拟声卡(test/null-sink.ts 建的 null sink),不从真实声卡出声
# (用户 2026-10-24:「测试的时候给我用虚拟声卡,别用真实发声」)。
# 要亲耳听,带 `OSMOSIS_REAL_AUDIO=1`。
[group('三端')]
[group('桌面')]
desktop-dev extra="": local-backend-up (mcp-port-free desktop_mcp_port)
    #!/usr/bin/env bash
    set -euo pipefail
    feats='mcp,slint/live-preview{{ if extra != "" { "," + extra } else { "" } }}'
    if [ "${OSMOSIS_SHOW_WINDOW:-}" = 1 ]; then
        node=$([ "${OSMOSIS_REAL_AUDIO:-}" = 1 ] || bun test/null-sink.ts)
        env -u OSMOSIS_API_BASE ${node:+PIPEWIRE_NODE=$node} SLINT_EMIT_DEBUG_INFO=1 SLINT_LIVE_PREVIEW=1 nix-shell slint.nix --run "SLINT_MCP_PORT={{desktop_mcp_port}} cargo run -p app-desktop --features $feats"
    else
        env -u OSMOSIS_API_BASE SLINT_EMIT_DEBUG_INFO=1 SLINT_LIVE_PREVIEW=1 nix-shell slint.nix --run "cargo build -p app-desktop --features $feats && exec bun test/headless/headless.ts run --mcp-port {{desktop_mcp_port}} --log -"
    fi

# 网页版:编译 wasm + 生成胶水代码 + 起静态服务器,浏览器开 http://127.0.0.1:8073(见 web_port)
# 已废弃(#110),现在跑不通:apps/web 不是 workspace 成员。配方留着当复活路径 ——
# 复活要把它加回 Cargo.toml 的 members、wasm32 target 加回 rust-toolchain.toml、
# wasm-bindgen-cli 加回 slint.nix。
# 本命令自带服务端,不必另开终端 —— 「Check server」开箱即通。
# 无热重载(浏览器加载的是打包产物),改完代码重跑本命令并刷新页面。
# 用 release:debug 的 wasm 有上百 MB,浏览器加载能等到天荒地老。
# 左上角帧率读数:`OSMOSIS_FPS=1 just web-dev` —— wasm 读不到运行期环境变量,
# 这个开关在**构建期**生效,故必须重跑本命令。
[group('三端')]
web-dev:
    nix-shell slint.nix --run 'cargo build -p app-web --target wasm32-unknown-unknown --release'
    nix-shell slint.nix --run 'wasm-bindgen target/wasm32-unknown-unknown/release/app_web.wasm --target web --no-typescript --out-dir dist/web'
    cp apps/web/index.html dist/web/
    # 手工排查用的静态页(见 test/README.md)。跟着一起发,省得每次另起服务器。
    cp test/*.html dist/web/
    # server 不在 default-members 里,裸 cargo build 从不编它。先编完再起,否则页面
    # 已经能开、按钮却要再等半分钟才通,报的还是「网络错误」,徒增困惑。
    nix-shell slint.nix --run 'cargo build -p server'
    # 上次 Ctrl-C 没杀干净的 server 还占着端口,先收尸。不自己 pkill:web-stop 带 curl 复核,
    # 端口没让出来就直接失败,免得新服务器绑不上静默退出、浏览器却还连着喂旧产物的老进程。
    just web-stop
    # server 放后台、静态服务器占前台,Ctrl-C 走 trap 把 server 一起带走。
    # 3000 被占说明已有一个 server 在跑(比如 android 调试用的那个),这个会 panic
    # 退出、不影响前端,那边的链路也毫发无伤。不为此发明端口探测。
    # 不用 `python -m http.server`:它不发 Cache-Control,浏览器会按启发式新鲜度缓存
    # 那个 36MB 的 wasm,重新构建后页面还在跑旧产物,症状与代码 bug 无法区分。
    # dev-server.py 只是在它基础上加了 no-store,其余行为一致(含绑回环的理由)。
    nix-shell slint.nix --run 'cargo run -p server & trap "kill %1 2>/dev/null" EXIT; python3 apps/web/dev-server.py {{ web_port }} dist/web'

# 只杀本项目这个端口上的 dev server,不误伤别人的 python。[.] 是为了让这行自己的命令行
# 不被这个正则匹配上 —— 否则 pkill 会连本 recipe 一起杀(见 pkill -f 打到自己那次)。
# 模式必须跟 web-dev 起服务那行**逐字对应**,对不上就杀不掉。
# 收掉 web-dev 留下的后台进程,并确认端口真的没人应答了
[group('三端')]
web-stop:
    pkill -f 'dev-server[.]py {{ web_port }}' || true
    # pkill 只发信号,不等进程退出,退出码也只说"匹配到了几个",不说端口有没有让出来。
    # 只有 curl 连不上才算真关掉:模式写错、还有第二个实例、进程赖着不死,都在这里现原形。
    for i in 1 2 3 4 5 6; do curl -sf -o /dev/null --max-time 1 http://127.0.0.1:{{ web_port }}/ || exit 0; sleep 0.5; done; echo "端口 {{ web_port }} 仍在应答,没关掉" >&2; exit 1

# 重新生成界面唯一的字族 Osmosis Sans(crates/ui/fonts/build.py,docs/design.md「字体」):
# 桌面三件 = Figtree + Noto Sans CJK SC 按标准字符集(GB2312、JIS X 0208、Big5 一级、
# KS X 1001 谚文)裁出的子集,合并成一个族名;安卓三件只有 Figtree,中文走系统字体。
# 末尾那行把开发缓存里的歌名、歌手名过一遍子集,漏了几个字以数字报出来。
# 中日韩那一半取自 nixpkgs 的 noto-fonts-cjk-sans(可变字体集),fc-match 找它。
[group('工具')]
font-subset:
    nix-shell -p python3Packages.fonttools -p noto-fonts-cjk-sans -p fontconfig --run "python3 crates/ui/fonts/build.py"
    @ls -la crates/ui/fonts/desktop crates/ui/fonts/android

# 起本地 Postgres(容器)。server-dev 与 `cargo test -p server` 都要它。
# 数据在命名卷里,容器删了也还在。
pg:
    @install -d -m 700 {{quote(pg_state)}}
    @mkdir -p {{quote(pg_socket)}}
    docker start osmosis-pg 2>/dev/null || \
      docker run -d --name osmosis-pg \
        -e POSTGRES_PASSWORD=devonly -e POSTGRES_USER=slint -e POSTGRES_DB=osmosis \
        -p 127.0.0.1:5432:5432 -v osmosis-pgdata:/var/lib/postgresql/data \
        -v {{quote(pg_socket + ":/var/run/postgresql")}} \
        postgres:17-alpine
    @timeout 30 docker exec osmosis-pg sh -c 'until pg_isready -U slint -d osmosis >/dev/null 2>&1; do sleep 0.2; done'
    @test -S {{quote(pg_socket / ".s.PGSQL.5432")}} || { echo 'Postgres 没有共享 socket；旧容器需保留 osmosis-pgdata 卷重建，见 docs/note/dev-workflow.md。' >&2; exit 1; }

# 裸 cargo / psql 用的开发库连接串；server-dev 自动使用，显式 DATABASE_URL 优先。
pg-url:
    @printf '%s\n' {{quote(pg_url)}}

# 起本地 RustFS(容器),听过的歌存在这里(#126)。`cargo test -p server` 要它;
# server-dev 只在设了 S3_ENDPOINT 时才用。镜像与 infra 那份钉同一个 digest,
# 本地测的与线上跑的是同一个版本。桶由测试自己建,凭据只在本机回环上有效。
# 绑 9900 而不是 S3 惯用的 9000:ClickHouse 的原生端口也是 9000,开发机上常被它占着。
rustfs:
    docker start osmosis-rustfs 2>/dev/null || \
      docker run -d --name osmosis-rustfs \
        -e RUSTFS_ACCESS_KEY=devonly -e RUSTFS_SECRET_KEY=devonly-secret \
        -e RUSTFS_VOLUMES=/data -e RUSTFS_ADDRESS=:9000 \
        -p 127.0.0.1:9900:9000 -v osmosis-rustfs:/data \
        rustfs/rustfs@sha256:fa19210ac4697c79d7ccca1ec9b0eb91aebacc6691991ffb14014bb3c67e6cc3
    @timeout 60 sh -c 'until curl -sf http://127.0.0.1:9900/health >/dev/null; do sleep 0.2; done'

# 开发服务端,监听 127.0.0.1:3000。「Check server」按钮打的就是它。
# 依赖 pg:容器停着直接跑会连不上库,报 PoolTimedOut。
[group('服务端')]
server-dev: pg
    DATABASE_URL="${DATABASE_URL:-{{pg_url}}}" cargo run -p server

# 一条命令起整套本地开发:bang-dream、服务端(连带 Postgres)、桌面端开到真实窗口。
# 已在应答的后端不重起;后端日志写到 target/dev-logs/,终端里只留桌面端。Ctrl-C 一起收掉。
# 先等服务端应答再编桌面端:两个 cargo 构建不并行(本机一次只跑一个构建)。
# 给人用的入口 —— 会开到真实显示上,AI 会话里用 `just desktop-dev`(无头)。
[group('三端')]
dev:
    #!/usr/bin/env bash
    set -euo pipefail
    logs=target/dev-logs
    mkdir -p "$logs"
    # 收整个进程组:`go run` 不保证把信号转给它起的 bang-dream,只杀直接子进程会留孤儿。
    # 进来之前就在跑的后端不在这个组里,不受影响。
    trap 'trap - EXIT; kill 0 2>/dev/null' EXIT
    if ! (exec 3<>/dev/tcp/127.0.0.1/50051) 2>/dev/null; then
        just bang-dream > "$logs/bang-dream.log" 2>&1 &
        echo "bang-dream 已在后台起,日志 $logs/bang-dream.log"
    fi
    if ! curl -sf -o /dev/null --max-time 2 {{local_api}}/health; then
        just server-dev > "$logs/server.log" 2>&1 &
        server=$!
        echo "服务端在后台编译、启动,日志 $logs/server.log"
        until curl -sf -o /dev/null --max-time 2 {{local_api}}/health; do
            if ! kill -0 "$server" 2>/dev/null; then
                echo "服务端没起来,日志最后几行:" >&2
                tail -n 20 "$logs/server.log" >&2
                exit 1
            fi
            sleep 2
        done
    fi
    echo "后端就绪,起桌面端"
    OSMOSIS_SHOW_WINDOW=1 just desktop-dev

# 起 bang-dream 音乐聚合层(gRPC,127.0.0.1:50051)。server-dev 依赖它。
# 它是独立仓库,位置用 BANG_DREAM_REPO 指出,默认是带网易云凭据(data/credentials)的那份。
#
# 在 Claude 的隔离网络里(只有回环网卡、唯一出口是代理)自动打开 bang-dream 的
# BANG_DREAM_NETEASE_PROXY:它默认直连网易、自己发 UDP DNS,那里一个请求都发不出去。
# 判据是当前网络命名空间就是 claude-network 记下的那一个;普通终端里行为不变。
[group('服务端')]
bang-dream repo=bang_dream_repo:
    #!/usr/bin/env bash
    set -euo pipefail
    ns_file="${XDG_RUNTIME_DIR:-/run/user/$(id -u)}/claude-network/namespace.json"
    if [ -r "$ns_file" ] && [ "$(jq -r .net "$ns_file")" = "$(readlink /proc/self/ns/net)" ]; then
        export BANG_DREAM_NETEASE_PROXY=1
    fi
    cd {{repo}} && exec go run ./cmd/bang-dream

# 网易云扫码登录,凭据写进 bang-dream 的 data/credentials.json。
# 登录态是全服务一份的,登一次就够,过期了再来
[group('服务端')]
bang-dream-login repo=bang_dream_repo:
    cd {{repo}} && go run ./cmd/qrlogin

# 见 release/README.md「发桌面安装包和 APK」。断在哪都可以重跑。
# 烘进去的地址不接受环境变量改写:发出去的包只连生产。
# 在本机编桌面安装包和 APK 并发到 GitHub Release。先推 tag、写好 release/<tag>.md
[group('发布')]
release tag: (_release "publish" tag)

# 只编桌面包不发,产物在 dist/release/<tag>/
[group('发布')]
release-build tag: (_release "build" tag)

# 同一时刻只许一个:两个一起跑会共用源码目录与 target 卷,也会同时改同一个 Release。退出码 75 就是另一个还在跑。
_release step tag:
    RELEASE_CERT_SHA256={{release_cert_sha256}} OSMOSIS_API_BASE={{production_api_base}} flock --nonblock --close --conflict-exit-code 75 \
        ~/.cache/osmosis-release-desktop.lock bun release/release.ts {{step}} {{tag}}

# 把一个已发布的 release 推到所有设备:旧版缺 APK 时由 pc3 补包、覆盖安装到
# rollout_models、抬 nixos_config、打印给 infra 的镜像引用。不给 tag 就取最新 release。
# 见 release/README.md。只装 release、只 -r 覆盖,不卸载;桌面端自动部署。
[group('安卓')]
rollout tag="":
    RELEASE_CERT_SHA256={{release_cert_sha256}} ROLLOUT_MODELS="{{rollout_models}}" \
        ROLLOUT_ADB_HOSTS="{{rollout_adb_hosts}}" OSMOSIS_API_BASE={{api_base}} \
        release/rollout.sh {{tag}}

# NixOS 本机原生编译 dist APK(更快、无镜像开销)。前提:已 `rustup default stable`
# ABIS 可选:ABIS="x86_64" just android-build
#
# native 库走 release 档,这条是**发布用**的。开发装机请用 `mcp-android`:
# release 包不带 slint 元素调试信息,手机上 MCP 查不到元素树,驱动界面只能量坐标
# (见 xtask 的 native_profile 与 crates/ui/build.rs)。
[group('三端')]
[group('安卓')]
android-build:
    OSMOSIS_API_BASE={{api_base}} nix-shell Android.nix --run 'CARGO_TARGET_DIR=target-android cargo xtask android'

# USB 直装到手机(推荐:不受移动热点/公司 WiFi 客户端隔离影响)
[group('安卓')]
android-install:
    {{just_executable()}} dev-adb install -r {{apk}}

# 把手机的 127.0.0.1:3000 转发到开发机的 server-dev
# 手机上的 127.0.0.1 指的是手机自己,不转发的话「Check server」永远失败。
# adb 重连后需要重新执行
# 连本机后端的包(mcp-android 出的 debug 包)才需要这条,mcp-android 已自带;
# release 包直连集群,装完即用。
[group('安卓')]
android-reverse:
    {{just_executable()}} dev-adb reverse tcp:3000 tcp:3000

# 装 APK、接通端口转发,然后看日志。前提:server-dev 已在另一个终端里跑
[group('安卓')]
android-run: android-install android-reverse
    {{just_executable()}} dev-adb shell am start -n io.github.osmosis/.MainActivity
    {{just_executable()}} dev-adb logcat -s osmosis

# 局域网 http 共享,手机扫码下载
# 可用前提:手机与电脑同一网络且无客户端隔离(如电脑自己开的热点)
# 连的是别人的移动热点/公司 WiFi 多半被隔离,手机连不上,请改用 android-install
[group('安卓')]
android-serve:
    miniserve dist --interfaces 0.0.0.0 --port 3070 --qrcode

# 带上设备序列号的 adb。安卓配方一律走它,不裸调 adb:开发机与生产平板常同时连着,
# 裸 adb 要么报 more than one device,要么装错台。
# 指定设备用 ANDROID_SERIAL(adb 自己也认这个变量);没指定且只有一台在线时就用那一台。
# 序列号在这里解析而不是 `adb -s "$(...)"`:命令替换失败不会让外层失败,
# 空的 -s 会让 adb 退回自己挑设备。
[private]
[positional-arguments]
dev-adb *args:
    #!/usr/bin/env bash
    set -euo pipefail
    online=$(adb devices | awk 'NR > 1 && $2 == "device" { print $1 }')
    if [ -n "${ANDROID_SERIAL:-}" ]; then
        grep -qxF "$ANDROID_SERIAL" <<< "$online" || { echo "ANDROID_SERIAL=$ANDROID_SERIAL 不在线" >&2; exit 1; }
        serial=$ANDROID_SERIAL
    elif [ "$(grep -c . <<< "$online")" -eq 1 ]; then
        serial=$online
    else
        echo "没设 ANDROID_SERIAL,而在线设备不是正好一台。挑一台:ANDROID_SERIAL=<序列号> just ..." >&2
        adb devices -l >&2
        exit 1
    fi
    exec adb -s "$serial" "$@"

# debug 包不进生产平板。平板是日常在用的生产端,只在发版时装 release 包;debug 包
# 连本机后端,装上去就点不了歌。认型号不认序列号:无线 adb 的序列号是 IP:端口,会变。
[private]
android-not-production:
    #!/usr/bin/env bash
    set -euo pipefail
    model=$({{just_executable()}} dev-adb shell getprop ro.product.model | tr -d '\r')
    [ "$model" != "{{production_tablet_model}}" ] && exit 0
    echo "目标设备是生产平板({{production_tablet_model}}),拒绝装 debug 包。换 ANDROID_SERIAL 指向开发机。" >&2
    exit 1

# 本机后端没在应答就**编译之前**失败,并说怎么起。形状同下面的 mcp-port-free。
# debug 构建连的是它(见 local_api),没起的话几分钟的编译之后界面照常出来,
# 点歌才报「同播失败:信令错误」—— 看着像代码坏了。
[private]
local-backend-up:
    #!/usr/bin/env bash
    set -euo pipefail
    if curl -sf -o /dev/null --max-time 2 {{local_api}}/health; then exit 0; fi
    echo "{{local_api}} 上没有 server 在应答,拒绝构建 —— debug 包连的就是它,起来了也点不了歌。" >&2
    echo "一条命令起整套(后端 + 桌面端开窗口):just dev" >&2
    echo "或者按顺序分开起(各占一个终端):" >&2
    echo "  just bang-dream     # gRPC 聚合层,127.0.0.1:50051。仓库位置取 BANG_DREAM_REPO," >&2
    echo "                      # 当前 {{bang_dream_repo}};要指向带 data/credentials 的那份 checkout" >&2
    echo "  just server-dev     # 连带起 Postgres 容器,监听 3000" >&2
    exit 1

# 传进来的端口被占就**立刻失败**,别让 app 起来。
#
# 这是在补一个静默失败:slint 绑不上端口时只在日志里留一行 "failed to bind ...
# Address already in use" 就继续跑,app 一切正常。而 .mcp.json 里 AI 客户端的地址是
# 写死的 —— 它会连上**占用者**,并把对方的界面当成你的。
#
# 桌面与真机分开占号之后(见文件头的两个变量),正常情况下不该再撞上;仍留着这道门,
# 因为撞上时的症状是纯静默的。真撞了多半是上一个桌面实例没退干净。
[private]
mcp-port-free port:
    #!/usr/bin/env bash
    set -euo pipefail
    if ! ss -ltn "sport = :{{port}}" | grep -q LISTEN; then exit 0; fi
    echo "端口 {{port}} 已被占用,拒绝启动 —— 否则 app 会静默跑在没有 MCP 的状态," >&2
    echo "而 AI 客户端会连到下面这个占用者身上,把它的界面当成你的:" >&2
    ss -ltnp "sport = :{{port}}" >&2 || true
    if adb forward --list 2>/dev/null | grep -q "tcp:{{port}}"; then
        echo "" >&2
        echo "是 adb forward 占着(mcp-forward / mcp-android 留下的),连过去看到的是**手机**。" >&2
        echo "真机现在该用 {{mcp_port}},撞到这里说明端口串了:adb forward --remove tcp:{{port}}" >&2
    else
        echo "" >&2
        echo "多半是上一个桌面实例没退干净:just desktop-kill" >&2
    fi
    exit 1

# 把开发机的 {{mcp_port}} 转发到手机上的同一端口。
# 方向与 android-reverse 相反:MCP server 跑在**手机**里,是开发机要连进去,故用 forward。
# adb 重连后需要重新执行
[group('mcp')]
mcp-forward:
    {{just_executable()}} dev-adb forward tcp:{{mcp_port}} tcp:{{mcp_port}}

# 真机 + MCP:烧入端口重编 APK、装机、接通转发、启动。**开发装机走这条**。
# 两个变量在这里**都是构建期**的:APK 由系统启动,进程读不到运行时环境变量,
# 端口只能靠 apps/android/src/lib.rs 里的 option_env! 编进二进制。
#
# native 库走 debug 档(PROFILE=debug):slint 的元素调试信息只在 debug 档生成,
# 而它是 MCP 元素树与 ElementHandle 的前提。装 release 包的话 MCP 只截得到图、
# 查不到任何元素,点按钮就得从全分辨率截图上量坐标 —— 慢且容易点空。
# 代价是编译更久、APK 更大,发布件请走 `android-build`(release)。
# 不带 logcat —— 终端要腾给 AI 会话;要看日志另开一个跑 `adb logcat -s osmosis`
#
# 顺带做 android-reverse:debug 包连手机上的 127.0.0.1:3000,不 reverse 到开发机就是
# 连手机自己,启动即「同播失败:信令错误」。forward 与 reverse 都挂在 adb 连接上,
# **adb 重连(无线 adb 换端口、拔插线)之后重跑本配方**,或单独补 mcp-forward 与 android-reverse。
[group('mcp')]
mcp-android: local-backend-up android-not-production mcp-forward android-reverse
    env -u OSMOSIS_API_BASE nix-shell Android.nix --run 'PROFILE=debug SLINT_EMIT_DEBUG_INFO=1 SLINT_MCP_PORT={{mcp_port}} FEATURES=mcp CARGO_TARGET_DIR=target-android cargo xtask android'
    {{just_executable()}} dev-adb install -r {{apk}}
    {{just_executable()}} dev-adb shell am start -n io.github.osmosis/.MainActivity

# 杀掉所有跑着的桌面实例。三处静默失败等着:
#
# 1. 进程名是 `osmosis-desktop`([[bin]] name),不是包名 `app-desktop`。拿包名去
#    pkill 不报错,只是没杀掉 —— 而你还在对着十几分钟前的老进程截图;
# 2. 用 `-x`(精确匹配进程名)而不是 `-f`(匹配整条命令行)。`-f` 会把本命令自己的
#    命令行也算作命中,连调用它的 shell 一起杀掉,留下退出码 144。
# 3. NixOS 装机版(osmosis.nix)走的是 nix 的 `wrapProgram`:`/etc/profiles/.../
#    osmosis-desktop` 只是个转发脚本,真正跑起来的进程是它 `exec` 出来的
#    `.osmosis-desktop-wrapped`,15 字符的 comm 截断成 `.osmosis-deskto`(前导点
#    是 wrapper 的命名惯例)。单独 `-x osmosis-desktop` 精确匹配不上它,进程
#    "杀了又在" —— 其实是从没真的杀掉过(2026-09-23,#114)。两个名字都要列,
#    dev 构建(`target/debug/osmosis-desktop`)走的是第一个,装机版走第二个。
#
# `-x` 对 dev 构建能用是因为名字正好 15 个字符,是 Linux comm 存得下的上限;再长
# 一个字就会被截断,`-x` 于是永远匹配不到,只吐一句 warning 就返回 0(改名前的
# `slint-study-desktop` 有 19 个字符,正是这样,只好绕道 `-f` 加方括号)。
# 改 [[bin]] name 时留意这条线。
[group('桌面')]
desktop-kill:
    -pkill -x 'osmosis-desktop|\.osmosis-deskto'

# 把 .desktop 与图标装进本用户的 XDG 目录,顺带在 PATH 上放一个启动 release 二进制的脚本。
#
# 装了才看得见的是桌面菜单、启动器、dock 那一类地方 —— 它们读 `.desktop` 的
# `Icon=` 再去 hicolor 取图。**媒体卡片上的图标不在此列**:本机这条 DMS bar
# 把那个图标写死成 Material 的 `music_note`,装不装都一样(见 mpris.rs 的
# `desktop_entry`)。
#
# 放脚本而不是软链(#112):wgpu 在运行期 dlopen libvulkan.so.1,winit 同样 dlopen
# wayland / libxkbcommon,而 NixOS 上它们不在 ld.so 的搜索路径里,只在 slint.nix 的
# LD_LIBRARY_PATH 上。菜单与干净登录 shell 都没有这个变量,裸二进制当场报「找不到可用的
# wgpu adapter」退出。脚本在安装时把那份库路径抄下来,exec 前设好。
# 不改 `.desktop` 的 `Exec=`:库路径是本机的 nix store 路径,不能写进版本库里的文件;
# 命令行直接跑 osmosis-desktop 也要同一份环境,放在脚本里两条路一起修好。
# 抄下来的 store 路径各挂一个 GC root,否则一次 nix-collect-garbage 菜单项就又起不来。
#
# 脚本 exec 的仍是仓库里的 target/release:开发机上重编一次就该是新的,拷过去的那份会
# 悄悄变成旧版本。因此这条 recipe 属于开发机自用,不是发行安装 —— 发行走 NixOS 包。
[group('桌面')]
desktop-install:
    #!/usr/bin/env bash
    set -euo pipefail
    apps="${XDG_DATA_HOME:-$HOME/.local/share}/applications"
    icons="${XDG_DATA_HOME:-$HOME/.local/share}/icons/hicolor/scalable/apps"
    bin="$HOME/.local/bin"
    mkdir -p "$apps" "$icons" "$bin"
    OSMOSIS_API_BASE={{api_base}} nix-shell slint.nix --run 'cargo build -p app-desktop --release'
    # 先把外面继承来的清掉:在 nix-shell 窗格里跑 install 时它会混进来。
    libs=$(env -u LD_LIBRARY_PATH nix-shell slint.nix --run 'printf %s "$LD_LIBRARY_PATH"')
    roots="${XDG_STATE_HOME:-$HOME/.local/state}/osmosis-desktop-install/gcroots"
    rm -rf "$roots" && mkdir -p "$roots"
    i=0
    for dir in ${libs//:/ }; do
        i=$((i + 1))
        nix-store --add-root "$roots/$i" --realise "${dir%/lib}" > /dev/null
    done
    # 旧版装的是指向二进制的软链,不先删的话 cat > 会顺着它把二进制本身覆盖掉。
    rm -f "$bin/osmosis-desktop"
    printf '#!/bin/sh\n# just desktop-install 生成(#112),重跑它会覆盖这个文件。\nexport LD_LIBRARY_PATH="%s${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"\nexec "%s" "$@"\n' \
        "$libs" "$PWD/target/release/osmosis-desktop" > "$bin/osmosis-desktop"
    chmod 755 "$bin/osmosis-desktop"
    install -m 644 assets/io.github.osmosis.desktop "$apps/"
    install -m 644 assets/io.github.osmosis.svg "$icons/"
    # 不刷新缓存的话,菜单里那一项要等下次登录才出现。两条命令都可能不在,
    # 失败无妨 —— 所以各自吞掉,别让 set -e 把整条 recipe 带走。
    update-desktop-database "$apps" 2>/dev/null || true
    gtk-update-icon-cache -f -t "${XDG_DATA_HOME:-$HOME/.local/share}/icons/hicolor" 2>/dev/null || true
    echo "==> 装好了。$bin 不在 PATH 上的话,菜单项能用但命令行调不到。"

# 关窗后进程是不是干净地走了(#15、#132):焦点与非焦点工作区各关一次,5 秒内要退、
# 退出码要 0 不要 134。判据在 test/desktop-close-exit.sh,会话锁着时它拒绝下结论。
#
# 这条不进 `just ci`:它要合成器给窗口、要显卡给 wgpu adapter,CI 里两样都没有。
# 但凡动过 apps/desktop 的收尾路径、或者升过 wgpu / slint,就跑一次(在哪跑见 test/README.md)。
[group('桌面')]
desktop-exit-check:
    just desktop-kill
    nix-shell slint.nix --run 'cargo build -p app-desktop'
    nix-shell slint.nix --run 'test/desktop-close-exit.sh target/debug/osmosis-desktop focused unfocused'

# 在看不见的无头显示里起一个干净的桌面实例,截下合成器输出的像素,存到 dist/shot.png。
#
# width 给逻辑像素宽度即可切版式:`just shot 420` 看紧凑版(底部导航),`just shot` 看宽版。
# dest 指定开局目的地(编号见 crates/ui/slint/musicnav.slint 的 Destinations,
# 0=每日推荐、8=设置):`just shot 420 8` 直接截紧凑版的设置页 —— 不必再靠 MCP 模拟点击切页。
# 窗口高固定 900。
#
# 无头 sway 借 GPU 渲染节点合成,wgpu 纹理是真的;应用在自己的网络命名空间里,单实例锁
# 不和用户开着的实例打架,所以不必先杀实例,也不抢用户桌面的焦点(MEO-1900,
# 细节见 test/headless/README.md)。MCP 的 take_screenshot 也采得到 wgpu 纹理
# (docs/note/dev-workflow.md「验证的坑」),判「画出来没有」够用;逐像素比对认这条。
[group('桌面')]
shot width="" dest="0":
    # 先编译再启动:否则「等窗口」会把几分钟的编译时间也等进去,看着像卡死。
    nix-shell slint.nix --run 'cargo build -p app-desktop'
    nix-shell slint.nix --run 'bun test/headless/headless.ts shot --out dist/shot.png --width "{{width}}" --dest "{{dest}}"'
