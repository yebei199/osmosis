// 播放页最底下的流动背景:正在放的封面化成几块大色斑,缓慢地转、漂、互相渗开(docs/adr/0046)。
//
// 移植自 Twilight Echo 的 `fluid_backdrop.hlsl`(Apache-2.0,见 NOTICE)。三趟:
//   scene   256×256,把封面按四块旋转的贴片叠起来,颜色打包成 OkLab
//   blur    横竖各一趟高斯,糊到认不出是什么图
//   present 整窗,扭曲着取上面那张,限住明度(字压在上面),解回 sRGB
//
// 字段顺序与 flow.rs 的 `Uniforms` 手工对齐。

struct Flow {
    // 五个锚色(OkLab):四块色斑各一个,最后一个是暗部。
    was: array<vec4<f32>, 5>,
    now: array<vec4<f32>, 5>,
    // 相位;低频涌起多少;换封面渐变走到哪了(0..1)。
    phase: f32,
    swell: f32,
    turn: f32,
    // 明度下限、上限;浓色可以比上限再亮多少。
    tone: vec4<f32>,
    // 封面自己的暗部与亮部落在哪(两个百分位的明度):之前那张、现在这张。
    span: vec4<f32>,
    // present:画布宽高。blur:取样步长。
    size: vec2<f32>,
}

@group(0) @binding(0) var<uniform> flow: Flow;
@group(0) @binding(1) var first: texture_2d<f32>;
@group(0) @binding(2) var second: texture_2d<f32>;
@group(0) @binding(3) var smooth_sampler: sampler;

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

// ── 颜色 ──────────────────────────────────────────────────────────────

fn to_oklab(srgb: vec3<f32>) -> vec3<f32> {
    let c = to_linear(srgb);
    let lms = pow(max(vec3<f32>(
        dot(c, vec3<f32>(0.4122214708, 0.5363325363, 0.0514459929)),
        dot(c, vec3<f32>(0.2119034982, 0.6806995451, 0.1073969566)),
        dot(c, vec3<f32>(0.0883024619, 0.2817188376, 0.6299787005)),
    ), vec3<f32>(1e-5)), vec3<f32>(1.0 / 3.0));
    return vec3<f32>(
        dot(lms, vec3<f32>(0.2104542553, 0.7936177850, -0.0040720468)),
        dot(lms, vec3<f32>(1.9779984951, -2.4285922050, 0.4505937099)),
        dot(lms, vec3<f32>(0.0259040371, 0.7827717662, -0.8086757660)),
    );
}

fn from_oklab(lab: vec3<f32>) -> vec3<f32> {
    let root = vec3<f32>(
        lab.x + 0.3963377774 * lab.y + 0.2158037573 * lab.z,
        lab.x - 0.1055613458 * lab.y - 0.0638541728 * lab.z,
        lab.x - 0.0894841775 * lab.y - 1.2914855480 * lab.z,
    );
    let lms = root * root * root;
    return vec3<f32>(
        dot(lms, vec3<f32>(4.0767416621, -3.3077115913, 0.2309699292)),
        dot(lms, vec3<f32>(-1.2684380046, 2.6097574011, -0.3413193965)),
        dot(lms, vec3<f32>(-0.0041960863, -0.7034186147, 1.7076147010)),
    );
}

// 屏幕显示不出的浓色:往同样亮的灰靠,靠到三个通道都落回 `0..1` 为止。
// 直接算出该靠多少,不逐步逼近:逼近的台阶在渐变里会显成一圈圈等高线。
fn in_gamut(lab: vec3<f32>) -> vec3<f32> {
    let color = from_oklab(lab);
    let grey = clamp(dot(color, vec3<f32>(0.2126, 0.7152, 0.0722)), 0.0, 1.0);
    let away = color - grey;
    let room = select(
        vec3<f32>(grey) / max(-away, vec3<f32>(1e-6)),
        vec3<f32>(1.0 - grey) / max(away, vec3<f32>(1e-6)),
        away > vec3<f32>(0.0),
    );
    return grey + away * min(1.0, min(room.x, min(room.y, room.z)));
}

// ── 第一趟:叠色斑 ────────────────────────────────────────────────────

// 封面上的一点调成背景里能用的样子:明度按这张封面自己的明暗拉开、压进上下限,
// 彩度往浓里推;白底和高光没有颜色可给,换成锚色。
fn mastered(srgb: vec3<f32>, span: vec2<f32>, anchor: vec3<f32>) -> vec3<f32> {
    let raw = to_oklab(srgb);
    let faint = length(raw.yz);
    let blank = (1.0 - smoothstep(0.038, 0.078, faint)) * smoothstep(0.66, 0.88, raw.x);
    let lab = mix(raw, anchor, blank);
    let chroma = length(lab.yz);
    let rich = 0.24 * tanh((chroma * 1.4 + 0.03 * smoothstep(0.014, 0.075, chroma)) / 0.24);
    let t = mix(smoothstep(0.05, 0.92, lab.x), smoothstep(span.x, span.y, lab.x), 0.68);
    let most = flow.tone.y + flow.tone.z * smoothstep(0.045, 0.155, rich);
    return vec3<f32>(mix(flow.tone.x, most, t), lab.yz * (rich / max(chroma, 1e-4)));
}

fn turned(p: vec2<f32>, angle: f32) -> vec2<f32> {
    let s = sin(angle);
    let c = cos(angle);
    return vec2<f32>(p.x * c - p.y * s, p.x * s + p.y * c);
}

// 一块贴片:从封面的 `from` 附近剪一块,转着摆到 `center`,边上羽化。
struct Patch {
    center: vec2<f32>,
    scale: f32,
    angle: f32,
    source: vec2<f32>,
    zoom: f32,
    // 往锚色靠多少;羽化多宽;多不透明。
    tint: f32,
    feather: f32,
    alpha: f32,
}

fn over(
    under: vec3<f32>,
    uv: vec2<f32>,
    piece: Patch,
    anchor: vec3<f32>,
    cover: texture_2d<f32>,
    span: vec2<f32>,
) -> vec3<f32> {
    let local = turned((uv - piece.center) / piece.scale, piece.angle);
    let outside = max(abs(local) - 0.30, vec2<f32>(0.0));
    let mask = (1.0 - smoothstep(0.0, piece.feather, length(outside))) * piece.alpha;
    let spot = clamp(piece.source + local * piece.zoom, vec2<f32>(0.02), vec2<f32>(0.98));
    let lab = mastered(textureSampleLevel(cover, smooth_sampler, spot, 0.0).rgb, span, anchor);
    return mix(under, mix(lab, anchor, piece.tint), mask);
}

fn stained(
    uv: vec2<f32>,
    t: f32,
    anchors: array<vec4<f32>, 5>,
    cover: texture_2d<f32>,
    span: vec2<f32>,
) -> vec3<f32> {
    let base = turned((uv - 0.5) / 1.38, t * 0.12) + 0.5;
    var lab = mix(
        anchors[4].xyz,
        mastered(
            textureSampleLevel(cover, smooth_sampler, clamp(base, vec2<f32>(0.02), vec2<f32>(0.98)), 0.0).rgb,
            span,
            anchors[4].xyz,
        ),
        0.72,
    );
    lab = over(lab, uv, Patch(
        vec2<f32>(0.26 + 0.13 * cos(t * 0.27), 0.32 + 0.13 * sin(t * 0.23)),
        0.92, -t * 0.24, vec2<f32>(0.30, 0.30), 0.65, 0.58, 0.24, 0.96,
    ), anchors[0].xyz, cover, span);
    lab = over(lab, uv, Patch(
        vec2<f32>(0.74 - 0.15 * cos(t * 0.31 + 0.8), 0.34 + 0.16 * sin(t * 0.25 + 0.5)),
        0.84, t * 0.29 + 0.7, vec2<f32>(0.70, 0.32), 0.62, 0.64, 0.24, 0.94,
    ), anchors[1].xyz, cover, span);
    lab = over(lab, uv, Patch(
        vec2<f32>(0.32 + 0.18 * sin(t * 0.35 + 1.7), 0.74 - 0.14 * cos(t * 0.29 + 1.2)),
        0.80, -t * 0.33 + 1.5, vec2<f32>(0.32, 0.70), 0.62, 0.62, 0.23, 0.92,
    ), anchors[2].xyz, cover, span);
    lab = over(lab, uv, Patch(
        vec2<f32>(0.68 - 0.18 * sin(t * 0.41 + 2.4), 0.68 + 0.16 * cos(t * 0.36 + 2.0)),
        0.66, t * 0.38 + 2.3, vec2<f32>(0.68, 0.68), 0.58, 0.68, 0.22, min(1.0, 0.90 + 0.06 * flow.swell),
    ), anchors[3].xyz, cover, span);

    let deep = vec2<f32>(0.82 - 0.16 * cos(t * 0.19), 0.82 - 0.14 * sin(t * 0.17));
    let shade = (1.0 - smoothstep(0.06, 0.46, distance(uv, deep))) * 0.76;
    return mix(lab, anchors[4].xyz, shade);
}

@fragment
fn scene(in: Corner) -> @location(0) vec4<f32> {
    let now = stained(in.uv, flow.phase, flow.now, second, flow.span.zw);
    let was = stained(in.uv, flow.phase - 0.35, flow.was, first, flow.span.xy);
    let lab = mix(was, now, clamp(flow.turn, 0.0, 1.0));
    return vec4<f32>(lab.x, lab.yz + 0.5, 1.0);
}

// ── 第二趟:糊开 ──────────────────────────────────────────────────────

// σ = 19 的高斯,两两合成一次双线性取样。
const REACH: i32 = 18;
const SIGMA: f32 = 19.0;

@fragment
fn blur(in: Corner) -> @location(0) vec4<f32> {
    var sum = textureSampleLevel(first, smooth_sampler, in.uv, 0.0);
    var weight = 1.0;
    for (var i = 0; i < REACH; i++) {
        let near = f32(i * 2 + 1);
        let a = exp(-near * near / (2.0 * SIGMA * SIGMA));
        let b = exp(-(near + 1.0) * (near + 1.0) / (2.0 * SIGMA * SIGMA));
        let w = a + b;
        let away = flow.size * (near + b / w);
        sum += w * (textureSampleLevel(first, smooth_sampler, in.uv + away, 0.0)
            + textureSampleLevel(first, smooth_sampler, in.uv - away, 0.0));
        weight += 2.0 * w;
    }
    return sum / weight;
}

// ── 第三趟:上屏 ──────────────────────────────────────────────────────

@fragment
fn present(in: Corner) -> @location(0) vec4<f32> {
    let p = (in.uv - 0.5) * flow.size / max(flow.size.x, flow.size.y) * 1.35;
    let t = flow.phase;
    let bend = 0.085 + 0.028 * flow.swell;
    let uv = in.uv + bend * vec2<f32>(
        sin(p.y * 3.4 + t * 0.48) * cos(p.x * 2.1 - t * 0.31) + 0.55 * cos((p.x + p.y) * 4.2 - t * 0.39),
        cos(p.x * 3.2 - t * 0.44) * sin(p.y * 2.3 + t * 0.29) + 0.55 * sin((p.x - p.y) * 3.9 + t * 0.36),
    );
    let packed = textureSampleLevel(first, smooth_sampler, clamp(uv, vec2<f32>(0.005), vec2<f32>(0.995)), 0.0);
    var lab = vec3<f32>(packed.x, packed.yz - 0.5);

    // 糊过之后颜色发灰,把彩度拉回来;越浓拉得越少。
    let chroma = length(lab.yz);
    lab = vec3<f32>(lab.x, lab.yz * (0.21 * tanh(chroma * 1.24 / 0.21) / max(chroma, 1e-4)));

    // 水面底下那种明暗,低音来时深一点。
    let caustic = sin(p.x * 2.8 + p.y * 2.2 + t * 0.45 + cos(p.y * 3.1 - t * 0.35));
    lab.x *= 1.0 + (0.038 + 0.018 * flow.swell) * caustic;

    let most = flow.tone.y + flow.tone.z * smoothstep(0.04, 0.145, length(lab.yz));
    let knee = most - 0.06;
    let excess = max(0.0, lab.x - knee);
    lab.x = clamp(min(lab.x, knee) + 0.06 * excess / (excess + 0.06), flow.tone.x, most);

    let speck = vec3<f32>(
        grain(in.position.xy),
        grain(in.position.xy + vec2<f32>(17.0, 59.0)),
        grain(in.position.xy + vec2<f32>(71.0, 23.0)),
    );
    return vec4<f32>(to_srgb(in_gamut(lab)) + (speck - 0.5) * (1.8 / 255.0), 1.0);
}
