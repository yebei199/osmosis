# osmosis 后端(axum)的服务端镜像。
#
# **目标平台是 arm64**:唯一的部署目标 main-vps 是 aarch64 机器。开发机是 x86_64,
# 所以这里交叉编译。QEMU 模拟下编一遍这棵依赖树要几十分钟,交叉编译是几分钟,
# 代价只是多装一个 aarch64 的 gcc 当链接器。运行阶段刻意不含任何 RUN:在 arm64
# 阶段执行命令就需要 binfmt/QEMU,而开发机上没有注册。
#
# 从仓库根构建,不是从 server/ 构建 —— 它依赖 workspace 里的 contract crate:
#   docker buildx build --platform linux/arm64 -f server/Dockerfile \
#     -t ghcr.io/yebei199/osmosis-server:<tag> .
# 国内网络下 cargo 拉 crates.io 需要代理:
#   docker buildx build --network=host --build-arg HTTPS_PROXY=$HTTPS_PROXY ...
#
# 构建期不需要数据库:server 里全是运行时 sqlx::query(),没有编译期检查的宏,
# 所以不需要 .sqlx 离线目录。迁移由进程自己在启动时跑(server/src/db.rs)。
#
# 运行期环境变量:BIND、BANG_DREAM_ADDR、DATABASE_URL、INVITE_CODE。
# 可选的一组(#126,听过的歌存进 RustFS):S3_ENDPOINT(集群内端点,不设则整套不启用)、
# S3_PUBLIC_ENDPOINT(签给客户端的链接用,默认同上)、S3_BUCKET、S3_ACCESS_KEY_ID、
# S3_SECRET_ACCESS_KEY、S3_REGION(默认 us-east-1)。设了 S3_ENDPOINT 却缺桶或凭据,启动即失败。
# 同一组里的上限(#147,都有默认值):ARCHIVE_CAP_GB(桶的空间上限,十进制 GB,默认 85)、
# PREFETCH_WORKERS(预取同时存几首,默认 1)、PREFETCH_NETEASE_INTERVAL_SECS(两次问网易云
# 至少隔几秒,默认 180)。
# 封面远近图(docs/adr/0049):DEPTH_PROGRAM、DEPTH_MODEL 是算它的程序与模型在哪,
# 默认值就是下面 COPY 进来的位置,不必设。

# 模型单独一个阶段,自成一层。时间戳抹平、运行阶段用 --link 接上:这一层的内容只由模型决定,
# 发版时 registry 里已经有它,那 99 MB 不重推。
FROM --platform=$BUILDPLATFORM debian:bookworm-slim AS model
ADD --checksum=sha256:afb6a5c28f3b6bf1618c6e43f02073ef9dfdc70e937502d51603e57b0a1df10c \
    https://huggingface.co/onnx-community/depth-anything-v2-small/resolve/4472b7362082ad9968fee890ca0f1e5aca36b93d/onnx/model.onnx \
    /tree/usr/local/share/osmosis-depth/model.onnx
COPY depth/MODEL-LICENSE /tree/usr/local/share/osmosis-depth/LICENSE
# ADD 下来的文件是 0600,而服务以 10001 跑,读不了。
RUN chmod -R u=rwX,go=rX /tree && find /tree -exec touch -d @0 {} +

FROM --platform=$BUILDPLATFORM rust:1-bookworm AS builder
# protoc 生成 bang-dream 的 gRPC 客户端(server/build.rs);gcc-aarch64-linux-gnu 既是
# 交叉链接器,也是 cc crate 编译 C 依赖(rustls 的 ring/aws-lc)时用的编译器。
# .cargo/config.toml 不再指定 x86_64 链接器,宿主 build script 走默认 cc;clang 暂留未清。
# libc6-dev-arm64-cross 提供 aarch64 的 glibc 启动文件(Scrt1.o/crti.o):
# gcc-aarch64-linux-gnu 只有编译器,没有目标平台的 libc,少了它最后一步链接才报错。
RUN apt-get update && apt-get install -y --no-install-recommends \
        protobuf-compiler clang gcc-aarch64-linux-gnu libc6-dev-arm64-cross \
    && rm -rf /var/lib/apt/lists/*
# 这里给的是 aarch64 交叉目标自己那一份链接器。
ENV CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_LINKER=aarch64-linux-gnu-gcc \
    CC_aarch64_unknown_linux_gnu=aarch64-linux-gnu-gcc
WORKDIR /src
COPY . .
# 必须在 COPY 之后:rust-toolchain.toml 会把 rustup 切到它钉住的工具链,
# 那是与镜像自带的默认工具链不同的一份。装在 COPY 之前等于装给了没人用的那份,
# 报错是 E0463 找不到 core,离"少了个 target"很远。
RUN rustup target add aarch64-unknown-linux-gnu
# 只编 server 与它起的 osmosis-depth:workspace 里还有 Slint/Bevy 客户端,它们要 GPU 和 GUI 依赖,
# 与本镜像无关。
RUN cargo build --release -p server -p osmosis-depth --locked --target aarch64-unknown-linux-gnu \
    && aarch64-linux-gnu-strip /src/target/aarch64-unknown-linux-gnu/release/server \
        /src/target/aarch64-unknown-linux-gnu/release/osmosis-depth

FROM debian:bookworm-slim
COPY --link --from=model /tree/ /
# `/download` 把非 mp3 的源转成 mp3,转码器是 ffmpeg。
#
# 用 COPY 而不是 `RUN apt-get install ffmpeg`:本阶段是 arm64,在开发机(x86_64)上
# 执行任何命令都要 binfmt/QEMU,而那没有注册 —— 整个运行阶段因此刻意不含 RUN
# (见文件开头)。mwader/static-ffmpeg 发的是多架构的**静态**单文件,
# buildx 会按目标平台挑 arm64 那一份,依赖闭包为零。
#
# 版本钉到次版本,与本文件里 rust / debian 两个基础镜像同一档精度。
COPY --from=mwader/static-ffmpeg:8.1.2 /ffmpeg /usr/local/bin/ffmpeg
COPY --from=builder /etc/ssl/certs/ca-certificates.crt /etc/ssl/certs/ca-certificates.crt
COPY --from=builder /src/target/aarch64-unknown-linux-gnu/release/osmosis-depth /usr/local/bin/osmosis-depth
COPY --from=builder /src/target/aarch64-unknown-linux-gnu/release/server /usr/local/bin/osmosis-server
USER 10001:10001
# 默认绑 0.0.0.0:容器里绑回环等于谁也连不上。
ENV BIND=0.0.0.0:3000
ENTRYPOINT ["/usr/local/bin/osmosis-server"]
