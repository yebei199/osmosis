// 两份整块着色器(press.wgsl、flow.wgsl)共用的颜色函数,编译前拼在它们前面(canvas.rs)。

fn to_linear(c: vec3<f32>) -> vec3<f32> {
    return select(
        pow((c + 0.055) / 1.055, vec3<f32>(2.4)),
        c / 12.92,
        c <= vec3<f32>(0.04045),
    );
}

fn to_srgb(c: vec3<f32>) -> vec3<f32> {
    let v = clamp(c, vec3<f32>(0.0), vec3<f32>(1.0));
    return select(
        1.055 * pow(v, vec3<f32>(1.0 / 2.4)) - 0.055,
        v * 12.92,
        v <= vec3<f32>(0.0031308),
    );
}

// 屏幕空间的蓝噪声近似,`0..1`。平滑的暗色渐变在 8 位里会断成条带,拿它抖掉。
fn grain(p: vec2<f32>) -> f32 {
    return fract(52.9829189 * fract(dot(p, vec2<f32>(0.06711056, 0.00583715))));
}

// 盖住整块画布的一个大三角。
fn corner(i: u32) -> vec2<f32> {
    return vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
}
