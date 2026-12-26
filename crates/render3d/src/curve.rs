//! 各处共用的曲线。

/// `x` 从 `from` 走到 `to`,值从 0 平滑走到 1,两头速度为 0。与 WGSL 的同名函数一致。
pub(crate) fn smoothstep(
    from: f32,
    to: f32,
    x: f32,
) -> f32 {
    let t = ((x - from) / (to - from).max(1e-6))
        .clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
