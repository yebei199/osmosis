// 走进封面:封面是一扇窗,里面按远近排开,镜头往里走,字站在前景后面(docs/adr/0047)。两次绘制,同一趟:
//   scene   整张画布:沿视线找每个像素碰到的地方,连同两句字
//   mote    浮在景里的尘埃,一粒一个小方片,镜头一动就分得出前后
//
// 远近用「远近的倒数」表示:0 最远,1 最近。镜头动了,一条视线扫过封面的位置随它直线移动。
// 长度的单位是半个窗高,原点在窗口中心,y 朝上;封面上的位置是 -1..1,y 朝上。
// 颜色全程用编码后的 sRGB 值。封面外面是与化字同一块近黑的底(common.wgsl),画出来是不透明的。
//
// 字段顺序与 diorama/look.rs 的 `Uniforms` 手工对齐。

struct Diorama {
    // 画布宽高,像素。
    canvas: vec2<f32>,
    // 封面中心在哪;对着封面的哪一点看;镜头往旁边挪了多远。
    centre: vec2<f32>,
    focus: vec2<f32>,
    sway: vec2<f32>,
    // 封面半边长;镜头往里走了多远;0 看着整张、1 铺满整窗;没收起来几成。
    half_side: f32,
    push: f32,
    inside: f32,
    shown: f32,
    // 字身后的景乘多暗,从多近起不暗。
    dim: f32,
    dim_from: f32,
    time: f32,
    dust: f32,
    // 响度。
    energy: f32,
    // 离场的、上场的两句:原文正中在哪、放大几倍、多浓。
    place: array<vec4<f32>, 2>,
    // 浓度图里原文正中在哪,图多大,像素。
    sheet: array<vec4<f32>, 2>,
    // 两句各站多近;字号各多大,像素。
    lines: vec4<f32>,
}

@group(0) @binding(0) var<uniform> stage: Diorama;
// first 是封面。second 的 R 是前面一层的远近,G 是离断边多近,B 是后面一层的远近。
// 补好的背景,A 是这里照原图画;离场的、上场的两句的浓度图,R 原文、G 译文。
@group(0) @binding(4) var backdrop: texture_2d<f32>;
@group(0) @binding(5) var ink_was: texture_2d<f32>;
@group(0) @binding(6) var ink_now: texture_2d<f32>;

// 最远处跟着镜头动多少,最近处再多动多少。与 diorama/camera.rs 的同名常量一致。
const FAR: f32 = 0.3125;
const SPAN: f32 = 0.6875;
// 沿视线至多走几步,至少走几步;后面一层平缓,走几步就够。
const MOST_STEPS: i32 = 72;
const LEAST_STEPS: i32 = 4;
const BACK_STEPS: i32 = 12;
// 译文比原文淡一点。
const GLOSS: f32 = 0.86;

// 没有封面时的颜色,与 words/brush.rs 的 `BARE_PIXEL` 一致。
const BARE: vec3<f32> = vec3<f32>(104.0, 106.0, 112.0) / 255.0;

const FRONT_LAYER: vec3<f32> = vec3<f32>(1.0, 0.0, 0.0);
const BACK_LAYER: vec3<f32> = vec3<f32>(0.0, 0.0, 1.0);

fn uv_of(q: vec2<f32>) -> vec2<f32> {
    return vec2<f32>(q.x, -q.y) * 0.5 + 0.5;
}

// 封面上 `q` 处的远近、断边、后面一层的远近。
fn relief(q: vec2<f32>) -> vec3<f32> {
    return textureSampleLevel(second, smooth_sampler, uv_of(q), 0.0).rgb;
}

// 视线从最近处的 `near` 扫到最远处的 `far`,在多近的地方碰到 `layer` 那一层。
// 走 `steps` 步找到第一个碰上的,再对半分 `halvings` 次。
fn struck(far: vec2<f32>, near: vec2<f32>, layer: vec3<f32>, steps: i32, halvings: i32) -> f32 {
    var over = 1.0;
    var under = 1.0;
    if dot(relief(near), layer) >= 1.0 {
        return 1.0;
    }
    for (var i = 1; i <= steps; i++) {
        over = under;
        under = 1.0 - f32(i) / f32(steps);
        if dot(relief(mix(far, near, under)), layer) >= under {
            break;
        }
    }
    for (var i = 0; i < halvings; i++) {
        let middle = (over + under) * 0.5;
        if dot(relief(mix(far, near, middle)), layer) >= middle {
            under = middle;
        } else {
            over = middle;
        }
    }
    return under;
}

// 一句在窗口的 `s` 处:x 是字有多浓,y 是它糊开的影子有多浓。
fn lettered(ink: texture_2d<f32>, line: i32, s: vec2<f32>) -> vec2<f32> {
    let place = stage.place[line];
    if place.w <= 0.0 {
        return vec2<f32>(0.0);
    }
    let sheet = stage.sheet[line];
    let em = stage.lines[line + 2];
    let away = (s - place.xy) / place.z * stage.canvas.y * 0.5;
    let at = sheet.xy + vec2<f32>(away.x, -away.y);
    let inset = min(at, sheet.zw - at);
    let rim = min(inset.x, inset.y);
    if rim <= 0.0 {
        return vec2<f32>(0.0);
    }
    let uv = at / sheet.zw;
    let sharp = textureSampleLevel(ink, smooth_sampler, uv, 0.0).rg;
    let close = textureSampleLevel(ink, smooth_sampler, uv, log2(max(em * 0.27, 1.0))).rg;
    let wide = textureSampleLevel(ink, smooth_sampler, uv, log2(max(em * 0.76, 1.0))).rg;
    let shade = max(close.r, close.g * GLOSS) * 0.6 + max(wide.r, wide.g * GLOSS) * 0.8;
    // 影子到图边之前淡干净,不留一道直边。
    return vec2<f32>(max(sharp.r, sharp.g * GLOSS), shade * smoothstep(0.0, em * 0.5, rim)) * place.w;
}

// 站在 `deep` 处的字有没有被 `surface` 那么近的东西挡住:1 没挡。
fn ahead_of(surface: f32, deep: f32) -> f32 {
    return 1.0 - smoothstep(deep - 0.015, deep + 0.015, surface);
}

struct Seen {
    @location(0) color: vec4<f32>,
    @builtin(frag_depth) depth: f32,
}

// 封面里面,窗口的 `s`、封面的 `p` 处:颜色,与有多近。
fn within(s: vec2<f32>, p: vec2<f32>) -> vec4<f32> {
    let slide = stage.sway - (p - stage.focus) * stage.push;
    let far = p + slide * FAR;
    let near = p + slide * (FAR + SPAN);
    // 大约两个纹素一步:中间的像素几乎不挪,用不着走满。
    let texels = length(near - far) * 0.5 * f32(textureDimensions(second).x);
    let steps = clamp(i32(ceil(texels * 0.5)), LEAST_STEPS, MOST_STEPS);

    let front_at = mix(far, near, struck(far, near, FRONT_LAYER, steps, 6));
    let surface = relief(front_at);
    // 碰到的是前景的断边就当它不存在,改看后面那层补好的背景。
    let torn = smoothstep(0.1, 0.8, surface.g);
    let back = struck(far, near, BACK_LAYER, min(steps, BACK_STEPS), 5);
    let back_at = mix(far, near, back);

    let level = log2(max(f32(textureDimensions(first).x) / (stage.half_side * stage.canvas.y), 1.0));
    let front = textureSampleLevel(first, smooth_sampler, uv_of(front_at), level).rgb;
    let patched = textureSampleLevel(backdrop, smooth_sampler, uv_of(back_at), 0.0);
    let bare = textureSampleLevel(first, smooth_sampler, uv_of(back_at), level).rgb;
    let behind = mix(patched.rgb, bare, patched.a);

    // 字后面的景暗下去,越远越暗;前景不动。
    let lift = smoothstep(vec2<f32>(stage.dim_from * 0.55), vec2<f32>(stage.dim_from + 0.02), vec2<f32>(surface.r, back));
    let dims = mix(vec2<f32>(stage.dim), vec2<f32>(1.0), lift);
    let was = lettered(ink_was, 0, s);
    let now = lettered(ink_now, 1, s);
    let shade = clamp(now.y + was.y, 0.0, 1.0) * 0.62;
    let over_was = ahead_of(surface.r, stage.lines.x);
    let over_now = ahead_of(surface.r, stage.lines.y);

    var a = front * dims.x * (1.0 - shade * max(over_now, 0.25));
    var b = behind * dims.y * (1.0 - shade);
    a = mix(a, vec3<f32>(1.0), clamp(max(now.x * over_now, was.x * over_was), 0.0, 1.0));
    b = mix(b, vec3<f32>(1.0), clamp(max(now.x, was.x), 0.0, 1.0));
    return vec4<f32>(mix(a, b, torn), mix(surface.r, back, torn));
}

// 底。旧布景收起来时退回中性色:接着由化字从中性色拼起新封面,换手时底不跳。
fn around(in: Corner) -> vec3<f32> {
    let spot = night_spot(in.uv, stage.canvas, stage.time);
    let cover = textureSampleLevel(first, smooth_sampler, spot, cover_level(first, NIGHT_LEVEL)).rgb;
    let c = mix(BARE, cover, stage.shown);
    let dither = (grain(in.position.xy) - 0.5) / 255.0;
    return night(c, in.uv, stage.canvas, stage.energy) + dither;
}

@fragment
fn scene_fragment(in: Corner) -> Seen {
    let aspect = stage.canvas.x / stage.canvas.y;
    let s = (vec2<f32>(in.uv.x, 1.0 - in.uv.y) * 2.0 - 1.0) * vec2<f32>(aspect, 1.0);
    let p = (s - stage.centre) / stage.half_side + stage.focus;

    // 看着整张时是一张圆角的封面,走进去圆角与影子都没了。
    let framed = 1.0 - stage.inside;
    let radius = 0.045 * framed;
    let rim = abs(p) - (1.0 - radius);
    let outside = length(max(rim, vec2<f32>(0.0))) + min(max(rim.x, rim.y), 0.0) - radius;
    let pixel = 2.0 / (stage.canvas.y * stage.half_side);
    let open = 1.0 - smoothstep(-pixel, pixel, outside);
    let shadow = exp(-max(outside + 0.02, 0.0) * 7.0) * 0.45 * framed;

    var out: Seen;
    out.color = vec4<f32>(0.0, 0.0, 0.0, shadow * stage.shown);
    out.depth = 1.0;
    if open > 0.0 {
        let inner = within(s, p);
        let a = open + (1.0 - open) * shadow;
        out.color = vec4<f32>(inner.rgb * open, a) * stage.shown;
        out.depth = mix(1.0, depth_of(inner.a), open);
    }
    if out.color.a < 1.0 {
        out.color = vec4<f32>(out.color.rgb + around(in) * (1.0 - out.color.a), 1.0);
    }
    return out;
}

// 远近换成深度缓冲里的数:近的小。
fn depth_of(deep: f32) -> f32 {
    return 1.0 - clamp(deep, 0.0, 1.0) * 0.98;
}

// ── 尘埃 ──────────────────────────────────────────────────────────────

struct Mote {
    @builtin(position) position: vec4<f32>,
    @location(0) corner: vec2<f32>,
    @location(1) @interpolate(flat) light: f32,
}

@vertex
fn mote_vertex(@builtin(vertex_index) i: u32, @builtin(instance_index) id: u32) -> Mote {
    let n = id * 6u;
    let phase = f32(id);
    let deep = 0.12 + 0.88 * chance(n);
    let share = FAR + SPAN * deep;
    var q = vec2<f32>(chance(n + 1u), chance(n + 2u)) * 2.4 - 1.2;
    q += 0.06 * vec2<f32>(sin(stage.time * 0.21 + phase), cos(stage.time * 0.17 + phase * 1.7));
    // 慢慢往上飘,飘出顶从底下再来。
    let risen = q.y + stage.time * (0.008 + 0.012 * chance(n + 3u)) + 1.2;
    q.y = risen - 2.4 * floor(risen / 2.4) - 1.2;

    let nearer = 1.0 - stage.push * share;
    let p = (q - stage.sway * share - stage.focus * stage.push * share) / nearer;
    let s = (p - stage.focus) * stage.half_side + stage.centre;
    let size = (1.2 + 5.0 * deep * deep * chance(n + 4u)) / nearer * stage.canvas.y / 800.0;
    let kept = step(abs(p.x), 0.98) * step(abs(p.y), 0.98);
    let own = chance(n + 5u);
    let twinkle = 0.6 + 0.4 * sin(stage.time * (0.6 + own) + phase);

    var out: Mote;
    out.corner = vec2<f32>(f32(i & 1u), f32(i >> 1u)) * 2.0 - 1.0;
    let aspect = stage.canvas.x / stage.canvas.y;
    out.position = vec4<f32>(
        s / vec2<f32>(aspect, 1.0) + out.corner * size / stage.canvas,
        depth_of(deep),
        1.0,
    );
    out.light = stage.dust * kept * (0.25 + 0.55 * own) * twinkle;
    return out;
}

@fragment
fn mote_fragment(in: Mote) -> @location(0) vec4<f32> {
    let soft = 1.0 - smoothstep(0.1, 1.0, length(in.corner));
    return vec4<f32>(vec3<f32>(1.0, 0.96, 0.9) * in.light * soft, 0.0);
}
