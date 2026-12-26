// 海报那块底:流动的底色,加上封面印成的网点(docs/adr/0044)。网点跟着音乐:
// 一行点管一段频率,响的那段往左伸;一下鼓从封面往外推一圈波纹;高频让零星几颗闪一下。
//
// 底色只在三种颜色之间取凸组合,线性光里最亮不超过其中最亮的那一种。压在上面的字
// 对这三种颜色都够对比度(ui 的 imagery/tone.rs 保证),所以流到哪里字都读得清。
//
// 长度一律是逻辑像素,颜色一律是线性的。字段顺序与 press.rs 的 `Uniforms` 手工对齐。

struct Press {
    field: vec4<f32>,
    deep: vec4<f32>,
    glow: vec4<f32>,
    // 网点的颜色,与它被推亮时的颜色。
    print: vec4<f32>,
    bright: vec4<f32>,
    // 蒙版那张纸摆在哪:x、y、宽、高。
    sheet: vec4<f32>,
    // 封面中心 x、y,半边长;字的右缘。
    art: vec4<f32>,
    // 指针 x、y,多强;换封面重印走到哪了(0..1)。
    pointer: vec4<f32>,
    // 低、中、高三段电平;在不在动(0..1)。
    level: vec4<f32>,
    // 一逻辑像素合几个物理像素;播放时钟,秒。
    scale: f32,
    time: f32,
    // 最近四下鼓:过了多少秒、多重。
    beats: array<vec4<f32>, 4>,
    // 三十二段频谱,低的在前。
    bands: array<vec4<f32>, 8>,
}

@group(0) @binding(0) var<uniform> press: Press;
// 封面各处该印多浓:正在用的,与重印之前的。
@group(0) @binding(1) var ink_now: texture_2d<f32>;
@group(0) @binding(2) var ink_was: texture_2d<f32>;
@group(0) @binding(3) var ink_sampler: sampler;

// 一格多大。行按六角错开,行距是它的 √3/2。
const CELL: f32 = 10.0;
const ROW: f32 = 8.660254;
// 点最大占一格的多少,相邻两点刚好不粘在一起。
const FULL: f32 = 0.47;
const DUST: f32 = 0.05;
// 从纸的左缘起多宽的一段是散开的。
const SCATTER: f32 = 0.62;
// 取封面中间偏上的一条:人脸多在那里,而纸是横的。
const BAND_TOP: f32 = 0.16;
const BAND_TALL: f32 = 0.5;

@vertex
fn vertex(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    return vec4<f32>(corner(i) * 2.0 - 1.0, 0.0, 1.0);
}

fn hash(p: vec2<f32>) -> f32 {
    var q = fract(p * vec2<f32>(0.1031, 0.1030));
    q += dot(q, q.yx + 33.33);
    return fract((q.x + q.y) * q.x);
}

// ── 底色 ──────────────────────────────────────────────────────────────

fn ground(at: vec2<f32>) -> vec3<f32> {
    let t = press.time * 0.55 + press.level.x * 0.5;
    var p = at / max(press.sheet.w, 1.0);
    p += 0.32 * vec2<f32>(
        sin(p.y * 2.3 + t * 0.43) + 0.6 * cos(p.x * 1.3 - t * 0.31),
        cos(p.x * 1.9 - t * 0.37) + 0.6 * sin((p.x + p.y) * 1.6 + t * 0.27),
    );
    let warm = 0.5 + 0.5 * sin(p.x * 1.9 + p.y * 2.4 + t * 0.35);
    let cold = 0.5 + 0.5 * sin(p.x * 1.4 - p.y * 2.9 - t * 0.29 + 1.7);
    let lit = mix(press.field.rgb, press.glow.rgb, smoothstep(0.05, 1.0, warm));
    return mix(lit, press.deep.rgb, 0.9 * smoothstep(0.25, 1.0, cold));
}

// ── 网点 ──────────────────────────────────────────────────────────────

// 离 `p` 最近的那颗点的圆心。
fn nearest(p: vec2<f32>) -> vec2<f32> {
    var best = vec2<f32>(0.0);
    var least = 1e9;
    let row = floor(p.y / ROW);
    for (var step = -1; step <= 1; step++) {
        let r = row + f32(step);
        let shift = 0.5 * (r - 2.0 * floor(r / 2.0));
        let spot = vec2<f32>(
            (round(p.x / CELL - 0.5 - shift) + 0.5 + shift) * CELL,
            (r + 0.5) * ROW,
        );
        let away = distance(p, spot);
        if away < least {
            least = away;
            best = spot;
        }
    }
    return best;
}

fn band(t: f32) -> f32 {
    let x = clamp(t, 0.0, 1.0) * 31.0;
    let i = u32(x);
    let j = min(i + 1u, 31u);
    return mix(press.bands[i / 4u][i % 4u], press.bands[j / 4u][j % 4u], fract(x));
}

// 一圈圈往外推的波纹,在离封面 `away`(以封面半边长计)处有多高。
fn rings(away: f32) -> f32 {
    var sum = 0.0;
    for (var i = 0u; i < 4u; i++) {
        let age = press.beats[i].x;
        let front = 0.75 + age * 3.4;
        let width = 0.26 + age * 0.30;
        let gap = (away - front) / width;
        sum += press.beats[i].y * exp(-gap * gap - age * 1.35);
    }
    return min(sum, 1.2);
}

struct Spot {
    // 半径,以格宽计。
    radius: f32,
    // 被推亮了多少。
    heat: f32,
}

fn spot_at(q: vec2<f32>) -> Spot {
    let along = (q.x - press.sheet.x) / press.sheet.z;
    let down = (q.y - press.sheet.y) / press.sheet.w;
    let motion = press.level.w;
    let seed = hash(q);

    let loud = band(1.0 - down) * motion;
    let t = clamp((along + 0.32 * loud) / SCATTER, 0.0, 1.0);
    let density = t * t * (3.0 - 2.0 * t);
    let uv = vec2<f32>(clamp(along, 0.0, 1.0), BAND_TOP + BAND_TALL * down);
    let now = textureSampleLevel(ink_now, ink_sampler, uv, 0.0).r;
    let was = textureSampleLevel(ink_was, ink_sampler, uv, 0.0).r;

    // 重印:从右往左,每颗点先收成零再按新封面长出来。
    let turn = clamp(press.pointer.w * 1.7 - (1.0 - along) * 0.5 - seed * 0.2, 0.0, 1.0);
    let ink = select(was, now, turn > 0.5) * density;
    let grown = abs(turn * 2.0 - 1.0);
    // 浓度说的是占多大面积,半径取它的平方根
    var radius = sqrt(ink) * FULL * smoothstep(0.0, 1.0, grown);

    let ring = rings(distance(q, press.art.xy) / max(press.art.z, 1.0));
    let near = q - press.pointer.xy;
    let hover = press.pointer.z * exp(-dot(near, near) / (70.0 * 70.0));
    let sheen = motion * pow(max(0.0, sin((along * 1.6 + down * 0.7) * 3.1416 - press.time * 0.9)), 14.0);
    let spark = motion * press.level.z * pow(0.5 + 0.5 * sin(press.time * 5.0 + seed * 251.0), 18.0) * step(0.72, seed);

    let lift = 0.55 * ring + 0.75 * hover + 0.22 * loud + 0.12 * sheen;
    radius *= 1.0 + lift;
    // 本来是空白的地方,波纹过去时也冒出一点
    radius += 0.16 * (ring + hover) * density;
    // 字底下只留细点
    let clear = smoothstep(press.art.w - 70.0, press.art.w + 50.0, q.x);
    radius *= mix(0.42, 1.0, clear);

    var spot: Spot;
    spot.radius = min(radius, 0.5);
    spot.heat = clear * clamp(0.62 * ring * ring + 0.7 * hover + 0.35 * sheen + 1.6 * spark + 0.12 * loud, 0.0, 1.0);
    return spot;
}

// `p` 处被 `q` 那颗点盖住多少。
fn cover(p: vec2<f32>, q: vec2<f32>, radius: f32) -> f32 {
    if radius < DUST {
        return 0.0;
    }
    return clamp((radius * CELL - distance(p, q)) * press.scale + 0.5, 0.0, 1.0);
}

@fragment
fn fragment(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let p = frag.xy / press.scale;
    var color = ground(p);

    // 先是错开一点的暗版,再是亮版:像两次过机没对齐的印刷。
    let under = p - vec2<f32>(2.2, 2.2);
    let shade = nearest(under);
    let below = spot_at(shade);
    color = mix(color, press.deep.rgb, 0.8 * cover(under, shade, below.radius));

    let q = nearest(p);
    let spot = spot_at(q);
    let ink = mix(press.print.rgb, press.bright.rgb, spot.heat);
    color = mix(color, ink, cover(p, q, spot.radius));

    return vec4<f32>(to_srgb(color) + (grain(frag.xy) - 0.5) / 255.0, 1.0);
}
