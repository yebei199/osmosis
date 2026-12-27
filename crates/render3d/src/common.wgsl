// 各份着色器(press、flow、words、terrain、diorama)共用的部分,编译前拼在它们前面(canvas.rs)。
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

// 第 `n` 颗粒子自己的随机数,`0..1`。整数散列:各家显卡算出来都一样。
fn chance(n: u32) -> f32 {
    let state = n * 747796405u + 2891336453u;
    let mixed = ((state >> ((state >> 28u) + 4u)) ^ state) * 277803737u;
    return f32(((mixed >> 22u) ^ mixed) >> 8u) / 16777216.0;
}

// 每趟都有的两张贴图,是什么由各自说。还要更多的从 4 号起自己声明(canvas.rs 的 `Program::with_more`)。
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

fn brightness(c: vec3<f32>) -> f32 {
    return dot(c, vec3<f32>(0.3, 0.59, 0.11));
}

// 糊到第几级按边长 512 的封面数,换成 `cover` 自己的级数:封面多大,看着都一样糊。
fn cover_level(cover: texture_2d<f32>, level: f32) -> f32 {
    return max(level + log2(f32(textureDimensions(cover).x) / 512.0), 0.0);
}

// ── 近黑的底 ──────────────────────────────────────────────────────────
// 化字与走进封面自己铺它,别处不用。两者会来回接替,底必须是同一块。

// 取色时把封面糊到第几级,按 `cover_level` 数。
const NIGHT_LEVEL: f32 = 6.2;

// 离窗口中心多远,以窗高计,y 朝上。
fn from_middle(uv: vec2<f32>, canvas: vec2<f32>) -> vec2<f32> {
    return vec2<f32>(uv.x - 0.5, 0.5 - uv.y) * vec2<f32>(canvas.x / canvas.y, 1.0);
}

// 窗口的 `uv` 处用封面上哪一点的颜色,随时间慢慢流。
fn night_spot(uv: vec2<f32>, canvas: vec2<f32>, time: f32) -> vec2<f32> {
    let p = from_middle(uv, canvas);
    var q = p + 0.22 * vec2<f32>(sin(p.y * 2.6 + time * 0.17), cos(p.x * 2.1 - time * 0.13));
    q += 0.12 * vec2<f32>(cos(q.y * 4.1 - time * 0.21), sin(q.x * 3.7 + time * 0.19));
    return clamp(vec2<f32>(q.x, -q.y) * 0.55 + 0.5, vec2<f32>(0.04), vec2<f32>(0.96));
}

// 封面的颜色 `c` 压到近黑,四周更暗,响的时候稍亮。
fn night(c: vec3<f32>, uv: vec2<f32>, canvas: vec2<f32>, energy: f32) -> vec3<f32> {
    let rich = max(mix(vec3<f32>(brightness(c)), c, 1.7), vec3<f32>(0.0));
    let dim = (0.16 + 0.05 * energy) / max(brightness(c), 0.28) * 0.62;
    let wide = vec2<f32>(max(canvas.x / canvas.y, 1.0), 1.0);
    let edge = length(from_middle(uv, canvas) / wide) * 1.3;
    return rich * dim * (1.0 - 0.75 * smoothstep(0.25, 1.05, edge));
}
