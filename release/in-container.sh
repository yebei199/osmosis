#!/usr/bin/env bash
# 在构建容器里编桌面二进制(由 container.ts 起)。/src 只读,/cache 是命名卷,结果写进 /out。
set -euo pipefail

# target 卷只增不减:换过依赖的旧产物没人清。超过上限就整个清掉,代价是这次冷编。
if [ "$(du -sm /cache/target | cut -f1)" -gt "$TARGET_CAP_MIB" ]; then
    echo "target 卷超过 $TARGET_CAP_MIB MiB,清空后冷编"
    find /cache/target -mindepth 1 -delete
fi

# mcp feature 与 SLINT_EMIT_DEBUG_INFO 缺一不可,理由见 apps/desktop/Cargo.toml 的 [features]。
# OSMOSIS_API_BASE 与 OSMOSIS_BEAT_MODEL 由调用方给,都在编译期进二进制。
SECONDS=0
SLINT_EMIT_DEBUG_INFO=1 cargo build --locked --release -p app-desktop --features mcp
cp "$CARGO_TARGET_DIR/release/osmosis-desktop" /out/osmosis-desktop
printf '{"seconds":%d,"memoryPeakBytes":%d,"targetMiB":%d}\n' \
    "$SECONDS" "$(cat /sys/fs/cgroup/memory.peak)" "$(du -sm /cache/target | cut -f1)" \
    > /out/stats.json
