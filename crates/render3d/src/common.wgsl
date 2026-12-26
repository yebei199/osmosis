// 各份着色器(press.wgsl、flow.wgsl、words.wgsl、terrain.wgsl)共用的部分,编译前拼在它们前面(canvas.rs)。
// 0 号绑定是各自的 uniform。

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

// 每趟最多两张贴图,是什么由各自说。
@group(0) @binding(1) var first: texture_2d<f32>;
@group(0) @binding(2) var second: texture_2d<f32>;
@group(0) @binding(3) var smooth_sampler: sampler;

// 先绕竖轴转 `turn.x`,再绕横轴转 `turn.y`,弧度。
fn leaned(p: vec3<f32>, turn: vec2<f32>) -> vec3<f32> {
    let c = cos(turn);
    let s = sin(turn);
    let q = vec3<f32>(c.x * p.x + s.x * p.z, p.y, c.x * p.z - s.x * p.x);
    return vec3<f32>(q.x, c.y * q.y - s.y * q.z, s.y * q.y + c.y * q.z);
}

// 盖住整块画布的一个大三角。
fn corner(i: u32) -> vec2<f32> {
    return vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
}

struct Corner {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

@vertex
fn vertex(@builtin(vertex_index) i: u32) -> Corner {
    let at = corner(i);
    var out: Corner;
    out.position = vec4<f32>(at * 2.0 - 1.0, 0.0, 1.0);
    out.uv = vec2<f32>(at.x, 1.0 - at.y);
    return out;
}
