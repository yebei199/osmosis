// 声音地形:贴着地面往前飞,刚发出的声音在地平线上隆起,朝人滚过来;封面是地平线上的太阳
// (docs/adr/0047)。两次绘制,同一趟:
//   sun     整张画布:太阳与它的光晕,别处透明
//   land    一条条横着的带子拼成的地面,从最远的画到最近的,近的自然盖住远的,不用深度
//
// 山有多高在 CPU 上算好(terrain/relief.rs),一行一个时刻存在贴图里,这里只管摆位与上色。
// 场景里往右 x、往上 y、往前 z,人在原点上方。屏幕上长度的单位是半个窗高,y 朝上。
// 颜色全程用编码后的 sRGB 值,输出预乘 alpha。
//
// 字段顺序与 terrain/look.rs 的 `Uniforms` 手工对齐。

struct Terrain {
    // 画布宽高,像素。
    canvas: vec2<f32>,
    // 太阳圆心离窗口中心多远。
    centre: vec2<f32>,
    // 镜头绕竖轴、横轴转了多少,弧度。
    turn: vec2<f32>,
    // 太阳半径;落下去几成;鼓点让它胀多少;有没有封面。
    radius: f32,
    sunk: f32,
    swell: f32,
    lit: f32,
    // 最新一行存在贴图的第几行,它之后又走了几成行;一行多深。
    row: f32,
    since: f32,
    stride: f32,
    // 地面横着伸多远,往外拉开得多快;窄屏上把两边的山收拢多少。
    reach: f32,
    bend: f32,
    gather: f32,
    // 贴图里的 1 是多高;响度。
    top: f32,
    energy: f32,
    // 从第几条带子起加密一倍。
    dense: f32,
    // 地平线在太阳圆心往下多少个半径。
    horizon: f32,
    // 地面最远到哪。
    far: f32,
    // 最近三下鼓:过去了几秒,有多强。
    ages: vec4<f32>,
    strengths: vec4<f32>,
    // 岩石、低处的线、坡上的线、山脊的线、太阳的光。
    paint: array<vec4<f32>, 5>,
}

@group(0) @binding(0) var<uniform> land: Terrain;

// 眼睛离谷底多高;镜头多长。
const EYE: f32 = 1.05;
const LENS: f32 = 1.75;

// 相邻两条等高线差多高。
const CONTOUR: f32 = 0.06;

fn brightest(c: vec3<f32>) -> f32 {
    return max(c.r, max(c.g, c.b));
}

// 转过镜头之后的位置。
// 主轴落在窗口的哪儿:没转镜头时,最远处的谷底正好压在地平线上。
fn axis() -> vec2<f32> {
    return land.centre + vec2<f32>(0.0, EYE * LENS / land.far - land.horizon * land.radius);
}

// 镜头转了,地平线与太阳在窗口里挪了多远。
fn swung() -> vec2<f32> {
    let ahead = leaned(vec3<f32>(0.0, -EYE, land.far), land.turn);
    return ahead.xy * LENS / ahead.z + vec2<f32>(0.0, EYE * LENS / land.far);
}

// ── 太阳 ──────────────────────────────────────────────────────────────

@fragment
fn sun(in: Corner) -> @location(0) vec4<f32> {
    let aspect = land.canvas.x / land.canvas.y;
    let at = (vec2<f32>(in.uv.x, 1.0 - in.uv.y) * 2.0 - 1.0) * vec2<f32>(aspect, 1.0);
    let home = at - land.centre - swung();
    let ground = -land.horizon * land.radius;
    // 离地平线多高,单位是太阳半径。
    let height = (home.y - ground) / land.radius;

    let radius = land.radius * (1.0 + 0.045 * land.swell);
    let drop = land.sunk * (1.12 + land.horizon) * land.radius;
    let p = (home + vec2<f32>(0.0, drop)) / radius;
    let r = length(p);
    let pixel = 2.0 / (land.canvas.y * radius);

    let uv = vec2<f32>(p.x, -p.y) * 0.5 + 0.5;
    let level = log2(max(f32(textureDimensions(first).x) / (radius * land.canvas.y), 1.0));
    var disc = textureSampleLevel(first, smooth_sampler, uv, level).rgb;
    let light = land.paint[4].rgb;
    // 圆边像烧着一样亮一圈,底下融进地平线的霾里。
    let limb = pow(clamp(r, 0.0, 1.0), 14.0);
    disc = mix(disc, mix(light, vec3<f32>(1.0), 0.45), limb * 0.6);
    disc = mix(disc, light, 0.55 * exp(-max(height, 0.0) * 5.0));
    let above = smoothstep(-0.06, 0.10, height);
    let body = land.lit * above * (1.0 - smoothstep(1.0 - pixel, 1.0 + pixel, r));

    // 光晕:贴着圆边的一圈,往外的一大片,加上压在地平线上的一道。没有封面时只剩后面这团光。
    let rise = land.lit * (1.0 - land.sunk);
    let out = max(r - 1.0, 0.0);
    let ring = rise * (0.62 * exp(-out * 13.0) + 0.34 * exp(-out * 3.2)) * (1.0 + 0.5 * land.swell);
    let low = vec2<f32>(home.x / land.radius, max(height, 0.0) * 2.1);
    let dawn = 0.42 * exp(-dot(low, low) * 0.55) + 0.20 * exp(-abs(low.x) * 0.55 - low.y * 2.6);
    let halo = clamp((ring + dawn * (1.0 + 0.35 * land.swell)) * smoothstep(-0.5, 0.05, height), 0.0, 1.0);
    let hot = mix(light, vec3<f32>(1.0), 0.35 * halo * halo);

    let color = mix(hot * halo, disc, body);
    let a = mix(max(halo * 0.9, brightest(color)), 1.0, body);
    let dither = (grain(in.position.xy) - 0.5) / 255.0 * a;
    return vec4<f32>(clamp(color + dither, vec3<f32>(0.0), vec3<f32>(a)), a);
}

// ── 地面 ──────────────────────────────────────────────────────────────

// 第 `column` 列、最新一行往前 `back` 行的高度。一个 16 位的数拆在两个字节里。
fn stored(column: i32, back: i32) -> f32 {
    let size = vec2<i32>(textureDimensions(second));
    let row = (i32(land.row) - clamp(back, 0, size.y - 1) + size.y) % size.y;
    let pair = textureLoad(second, vec2<i32>(clamp(column, 0, size.x - 1), row), 0).rg;
    return dot(pair, vec2<f32>(65280.0, 255.0)) / 65535.0 * land.top;
}

// 最新一行往前 `back` 行处的山,沿时间用三次 B 样条连起来:高度,与每老一行高度变多少。
fn ridge(column: i32, back: f32) -> vec2<f32> {
    let i = i32(floor(back));
    let t = back - floor(back);
    let u = 1.0 - t;
    let h = vec4<f32>(
        stored(column, i - 1),
        stored(column, i),
        stored(column, i + 1),
        stored(column, i + 2),
    );
    let weight = vec4<f32>(
        u * u * u,
        3.0 * t * t * t - 6.0 * t * t + 4.0,
        3.0 * u * u * u - 6.0 * u * u + 4.0,
        t * t * t,
    ) / 6.0;
    let slope = vec4<f32>(-u * u, 3.0 * t * t - 4.0 * t, -3.0 * u * u + 4.0 * u, t * t) * 0.5;
    // 刚发出来的还在隆起。
    let up = smoothstep(0.0, 6.0, back + land.since);
    return vec2<f32>(dot(h, weight), dot(h, slope)) * up;
}

// 第 `column` 列在正中往右多远。与 terrain/relief.rs 的 `across` 是同一条式子。
fn across(column: i32) -> f32 {
    let last = f32(textureDimensions(second).x) - 1.0;
    let u = clamp(f32(column) / last, 0.0, 1.0) * 2.0 - 1.0;
    return land.reach * sinh(land.bend * u) / sinh(land.bend) * land.gather;
}

struct Ground {
    @builtin(position) position: vec4<f32>,
    @location(0) at: vec3<f32>,
    @location(1) normal: vec3<f32>,
}

@vertex
fn land_vertex(@builtin(vertex_index) i: u32, @builtin(instance_index) strip: u32) -> Ground {
    let column = i32(i >> 1u);
    let line = f32(strip + (i & 1u));
    // 带子钉在行上,跟着行一起滚:山形不会在格子之间闪。
    let back = min(line, land.dense) + max(line - land.dense, 0.0) * 0.5;

    let here = ridge(column, back);
    let x = across(column);
    let run = across(column + 1) - across(column - 1);
    let slope_x = (ridge(column + 1, back).x - ridge(column - 1, back).x) / run;
    let slope_z = -here.y / land.stride;
    let at = vec3<f32>(x, here.x, land.far - (back + land.since) * land.stride);

    let seen = leaned(at - vec3<f32>(0.0, EYE, 0.0), land.turn);
    let aspect = land.canvas.x / land.canvas.y;
    var out: Ground;
    out.position = vec4<f32>(
        (seen.xy * LENS + axis() * seen.z) / vec2<f32>(aspect, 1.0),
        seen.z * 0.5,
        seen.z,
    );
    out.at = at;
    out.normal = vec3<f32>(-slope_x, 1.0, -slope_z);
    return out;
}

// 鼓点那道光扫到 `z` 时有多亮:从地平线出发,越近越快。
fn sweep(z: f32) -> f32 {
    var light = 0.0;
    for (var i = 0; i < 3; i++) {
        let gone = land.ages[i] / 0.95;
        let off = (z - land.far * (1.0 - gone * gone * 0.35 - gone * 0.65)) / (0.35 + 0.09 * z);
        light += land.strengths[i] * exp(-off * off) * step(gone, 1.1);
    }
    return min(light, 1.0);
}

// 等高线:x 是线本身,y 是它周围的光。`level` 是高度合第几条线,`width` 是线宽,像素。
fn contour(level: f32, width: f32) -> vec2<f32> {
    let per_pixel = max(fwidth(level), 1e-5);
    let off = abs(fract(level - 0.5) - 0.5) / per_pixel;
    let line = 1.0 - smoothstep(width * 0.5 - 0.5, width * 0.5 + 0.7, off);
    let glow = exp(-off / (width * 2.4));
    // 线挤到几个像素一条时换成淡淡一层平均亮度,不然远处全是摩尔纹。
    let crowd = smoothstep(0.12, 0.34, per_pixel);
    return mix(vec2<f32>(line, glow), vec2<f32>(0.10, 0.22), crowd);
}

@fragment
fn land_fragment(in: Ground) -> @location(0) vec4<f32> {
    let normal = normalize(in.normal);
    let view = normalize(vec3<f32>(0.0, EYE, 0.0) - in.at);
    let facing = dot(normal, view);
    // 山脊的轮廓拿朝向软化一个像素:没有多重采样,背着人的那面本来就看不见。
    let edge = clamp(facing / max(fwidth(facing), 1e-4) + 0.4, 0.0, 1.0);

    let z = in.at.z;
    let h = in.at.y;
    let tall = clamp(h / 2.4, 0.0, 1.0);
    let rise = 1.0 - land.sunk;
    let beat = sweep(z);

    // 逆光:太阳在地平线后面,朝它的坡亮,山脊擦着光有一道亮边。
    let to_sun = normalize(vec3<f32>(0.0, 3.0 * rise + 0.6, land.far + 4.0) - in.at);
    let sunny = max(dot(normal, to_sun), 0.0);
    let rim = pow(1.0 - clamp(facing, 0.0, 1.0), 4.0) * smoothstep(-0.4, 0.15, dot(normal, to_sun));
    let warmth = mix(0.45, 1.0, rise * land.lit);
    let light = land.paint[4].rgb;

    // 天光从谷里、从前上方漫过来,山的褶皱靠它分出明暗。
    let sky = dot(normal, normalize(vec3<f32>(-in.at.x * 0.5, 1.6, 1.0)));
    let form = pow(clamp(0.5 + 0.5 * sky, 0.0, 1.0), 3.0);
    var rock = land.paint[0].rgb * (0.25 + 1.25 * form) * (0.8 + 0.6 * tall);
    rock += light * sunny * (0.12 + 0.30 * tall) * warmth;
    // 谷底映着太阳的一道光。
    let lane = in.at.x / (0.20 + 0.065 * z);
    let path = exp(-lane * lane) * smoothstep(0.5, 11.0, z) * warmth;
    rock += light * path * 0.42;

    // 线:低处暗、山脊亮。每五条有一条粗的,远处细的先隐去。
    let level = h / CONTOUR;
    let scale = max(land.canvas.y / 800.0, 1.0);
    let fine = contour(level, scale * 1.0);
    let bold = contour(level / 5.0, scale * 1.9);
    let mark = max(fine * vec2<f32>(0.62, 0.45), bold);
    let low = mix(land.paint[1].rgb, land.paint[2].rgb, smoothstep(0.02, 0.30, tall));
    let ink = mix(low, land.paint[3].rgb, smoothstep(0.20, 0.62, tall));
    let shine = (0.34 + 0.85 * tall) * (0.75 + 0.35 * land.energy) * (0.55 + 0.75 * form);
    var color = rock + ink * (mark.x + mark.y * 0.22) * shine;
    color += mix(ink, light, 0.5) * beat * (0.34 + 0.95 * mark.x + 0.35 * mark.y);
    color += mix(light, land.paint[3].rgb, 0.4) * rim * (0.35 + 0.65 * tall) * warmth * 0.9;

    // 霾:越远越厚,低处更厚,被太阳染了色;最远处连同地面一起透明。
    let far = smoothstep(4.0, land.far, z);
    let mist = clamp(far * (0.30 + 0.55 * exp(-h * 1.6)), 0.0, 1.0);
    let aside = in.at.x / (3.5 + 0.35 * z);
    let haze = mix(land.paint[0].rgb * 1.6, light, 0.65 * exp(-aside * aside) * warmth);
    color = mix(color, haze, mist);
    let solid = 1.0 - smoothstep(land.far - 4.0, land.far - 0.2, z);
    let side = 1.0 - smoothstep(0.62, 0.98, abs(in.at.x) / (land.reach * land.gather));
    let a = edge * solid * side * (1.0 - 0.25 * far);
    let dither = (grain(in.position.xy) - 0.5) / 255.0;
    return vec4<f32>(clamp(color + dither, vec3<f32>(0.0), vec3<f32>(1.0)) * a, a);
}
