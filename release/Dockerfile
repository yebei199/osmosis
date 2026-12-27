# 编桌面安装包用的镜像,只装系统依赖与工具链;源码、cargo 缓存、产物都在运行时挂进来。
# 产物的 glibc 基线就是这张底图的(2.39),换底图等于换基线。
FROM ubuntu:24.04@sha256:541f4bc68ba6724c7bbf055e3f8e9fd1be134f690a5521a22e7904249ed82f09

# libfontconfig1-dev:femtovg 与 skia 链接期要;libasound2-dev:cpal→alsa。
RUN apt-get update && apt-get install -y --no-install-recommends \
        build-essential ca-certificates curl git pkg-config \
        libfontconfig1-dev libasound2-dev \
    && rm -rf /var/lib/apt/lists/*

ENV RUSTUP_HOME=/usr/local/rustup PATH=/usr/local/cargo/bin:$PATH
# 没有缺省值:版本只写在 rust-toolchain.toml,由 release/compile.ts 从要编的那个 tag 里读。
ARG TOOLCHAIN
RUN curl -fsSLo /tmp/rustup-init \
        https://static.rust-lang.org/rustup/archive/1.29.4/x86_64-unknown-linux-gnu/rustup-init \
    && echo "dd881cd289f588cae10e098b675fe77e2dc66cba7246a2ef2381f33a0f363c13  /tmp/rustup-init" | sha256sum -c \
    && chmod +x /tmp/rustup-init \
    && CARGO_HOME=/usr/local/cargo /tmp/rustup-init -y --no-modify-path \
        --profile minimal --default-toolchain "${TOOLCHAIN:?}" \
    && rm /tmp/rustup-init

# RUSTUP_TOOLCHAIN 盖过源码里的 rust-toolchain.toml:版本相同,只是不去补装编译用不到的组件与 target。
ENV RUSTUP_TOOLCHAIN=$TOOLCHAIN CARGO_HOME=/cache/cargo CARGO_TARGET_DIR=/cache/target

# 从这里连 GitHub,连接时不时僵住不动(2026-12-27 实测好几次),git 与 curl 缺省都会一直等。
# 20 秒没有数据就断开重试。curl 是 skia-bindings 的构建脚本拿来下预编译库的。
ENV GIT_HTTP_LOW_SPEED_LIMIT=1000 GIT_HTTP_LOW_SPEED_TIME=20 CARGO_NET_RETRY=10
RUN printf '%s\n' 'connect-timeout = 20' 'speed-limit = 1000' 'speed-time = 20' \
        'retry = 10' 'retry-all-errors' > /root/.curlrc
WORKDIR /src
