// 化字:封面是一片有远近的粒子,歌词从粒子里来、散回粒子里去(docs/adr/0047)。五步:
//   settled 近黑的底(backdrop)上画封面的粒子:按远近图摆在空间里,明暗靠疏密和大小说
//   loose   游离的粒子,光是加上去的:星尘、丝带,唱到一句就成股流进字里
//   blur    四分之一、十六分之一两级尺寸,横竖各一趟,近处的辉光与远处的晕
//   join    合起来,从线性的高动态压回屏幕
//   lettering 实字:离场的、当前的、挂在后面等着的下一句
//
// 位置只由这一帧的 uniform 算出来,不依赖上一帧;拖尾是同一颗此刻与片刻之前的两个位置连起来。
// 长度的单位是半个窗高,原点在封面中心,y 朝上,z 朝人。`grains` 里的颜色是线性的,可以大于 1。
//
// 字段顺序与 words/look.rs 的 `Uniforms` 手工对齐。

struct Words {
    // 画布宽高,像素。
    canvas: vec2<f32>,
    // 封面中心离窗口中心多远。
    centre: vec2<f32>,
    // 场景绕竖轴、横轴转了多少,弧度。
    turn: vec2<f32>,
    // 封面半边长;每边多少颗粒子。
    half_side: f32,
    grid: f32,
    time: f32,
    // 从上一句换到这一句,走了几秒;一颗飞完、一句从左到右写完各要几秒,每颗自己最多晚几秒。
    since: f32,
    fly: f32,
    span: f32,
    lag: f32,
    // 远近显出来几成:0 是一张平的封面。
    risen: f32,
    // 场景铺开几成:0 收成一张封面,给别的东西让地方。
    open: f32,
    // 换封面走到哪了;整片散成星系几成;封面中间留着、外圈旋开几成。
    swap: f32,
    scatter: f32,
    whirl: f32,
    // 响度。
    energy: f32,
    // 字背后那一带压暗多少,它的中线在哪。
    hush: f32,
    band: f32,
    // 丝带怎么走由它定,每首歌不一样。
    seed: u32,
    // 最近三下鼓:过去了几秒,有多强。
    ages: vec4<f32>,
    strengths: vec4<f32>,
    // 离场的、当前的、下一句:浓度图左上角在画布哪个像素,放大几倍,多浓。
    place: array<vec4<f32>, 3>,
    // 浓度图的宽高,原文墨迹的左右缘,像素。
    sheet: array<vec4<f32>, 3>,
    // 字号,像素;点亮到第几成;没点亮的多亮。
    ink: array<vec4<f32>, 3>,
    // 只有 blur 用:取样步长,与低于多亮的不要。
    stride: vec2<f32>,
    cut: f32,
}

@group(0) @binding(0) var<uniform> words: Words;
// 画粒子时是远近图(1 最近),合成时是远处的晕,写字时是下一句的浓度图。
@group(0) @binding(4) var third: texture_2d<f32>;

const PI: f32 = 3.14159265;
// 眼睛离封面多远;场景最近、最远处离眼睛多远;场景绕着封面后面多远的一点转;字浮在封面前面多远。
const EYE: f32 = 3.2;
const NEAREST: f32 = 2.35;
const FARTHEST: f32 = 7.0;
const PIVOT: f32 = -0.35;
const FRONT: f32 = 0.55;
// 尺寸按这么高的窗口定,别的窗高等比放缩。
const TALL: f32 = 900.0;
// 拖尾是多少秒里走过的路;飞着的更长。
const SHUTTER: f32 = 0.025;
const FLYING_SHUTTER: f32 = 0.04;
// 游离的粒子有几成是星尘,其余在丝带上;丝带几幅,一幅几缕。
const DUSTY: f32 = 0.4;
const RIBBONS: u32 = 5u;
const STRANDS: f32 = 26.0;
// 唱完的一句几秒化干净,最右边比最左边晚几成。
const FADING: f32 = 1.35;
const FADING_LAG: f32 = 0.22;
// 错开粒子的编号再取随机数,和别处不相干。
const CROWD: u32 = 1048576u;

fn brightest(c: vec3<f32>) -> f32 {
    return max(c.r, max(c.g, c.b));
}

// 两张封面在 `uv` 处的颜色,按 `part` 混起来,糊到第 `level` 级(见 `cover_level`)。
fn printed(uv: vec2<f32>, level: f32, part: f32) -> vec3<f32> {
    return mix(
        textureSampleLevel(first, smooth_sampler, uv, cover_level(first, level)).rgb,
        textureSampleLevel(second, smooth_sampler, uv, cover_level(second, level)).rgb,
        part,
    );
}

// ── 底 ────────────────────────────────────────────────────────────────

@fragment
fn backdrop(in: Corner) -> @location(0) vec4<f32> {
    let spot = night_spot(in.uv, words.canvas, words.time);
    let c = printed(spot, NIGHT_LEVEL, smoothstep(0.0, 1.0, words.swap));
    let dim = mix(1.0, 0.8, words.open);
    return vec4<f32>(to_linear(night(c, in.uv, words.canvas, words.energy) * dim), 1.0);
}

// ── 空间 ──────────────────────────────────────────────────────────────

// 一股缓慢的暗流。
fn stream(p: vec3<f32>, t: f32) -> vec3<f32> {
    return vec3<f32>(
        sin(p.z * 1.7 + t * 0.31) + cos(p.y * 2.3 - t * 0.23),
        sin(p.x * 1.9 - t * 0.27) + cos(p.z * 2.1 + t * 0.19),
        sin(p.y * 2.2 + t * 0.29) + cos(p.x * 1.6 - t * 0.21),
    );
}

// 从 `r` 处量,最近几下鼓推出来的波有多高;波往外走得多快、多宽、多久散由调用的说。
fn pulse(r: f32, pace: f32, wide: f32, decay: f32) -> f32 {
    var height = 0.0;
    for (var i = 0; i < 3; i++) {
        let off = (r - words.ages[i] * pace) / wide;
        height += words.strengths[i] * exp(-off * off) * exp(-words.ages[i] * decay);
    }
    return height;
}

fn turned(p: vec3<f32>) -> vec3<f32> {
    let pivot = vec3<f32>(0.0, 0.0, PIVOT);
    return leaned(p - pivot, words.turn) + pivot;
}

// 场景里的一点在屏幕上哪:像素,原点在窗口中心,y 朝上;z 是它离眼睛的距离与封面离眼睛的比。
fn seen(p: vec3<f32>) -> vec3<f32> {
    let away = max((EYE - p.z) / EYE, 0.06);
    return vec3<f32>((p.xy / away + words.centre) * words.canvas.y * 0.5, away);
}

// 窗口里 `at` 处(单位同场景,原点在窗口中心)离眼睛 `distance` 的一点。
fn through(at: vec2<f32>, distance: f32) -> vec3<f32> {
    return vec3<f32>((at - words.centre) * distance / EYE, EYE - distance);
}

struct Grain {
    @builtin(position) position: vec4<f32>,
    @location(0) light: vec3<f32>,
    @location(1) corner: vec2<f32>,
    // 拖尾是半径的几倍;半径里有几成是散焦。
    @location(2) @interpolate(flat) shape: vec2<f32>,
}

// 不画的那些粒子:挪到裁剪空间外面。
fn hidden() -> Grain {
    var out: Grain;
    out.position = vec4<f32>(2.0, 2.0, 2.0, 1.0);
    return out;
}

// 一颗粒子的小方片。`before` 是片刻之前的位置,`size` 是半径(窗高 `TALL` 时的像素),
// `blur` 是离焦散得多开。
fn grain_at(i: u32, p: vec3<f32>, before: vec3<f32>, size: f32, light: vec3<f32>, blur: f32) -> Grain {
    let scale = words.canvas.y / TALL;
    let now = seen(p);
    let moved = now.xy - seen(before).xy;
    let far = length(moved);
    // 焦点在封面略前;只有更近的才散开,飞着的不散。
    let loose = clamp((1.0 / now.z - EYE / (EYE - 0.2)) * blur, 0.0, 44.0) * scale / (1.0 + far * 0.12);
    let sharp = max(size * scale / now.z, 0.9);
    let r = sqrt(sharp * sharp + loose * loose);
    let long = min(far, 150.0 * scale);
    let along = select(vec2<f32>(1.0, 0.0), moved / max(far, 1e-4), long > 0.3);
    let tail = long * 0.5 / r;
    let q = vec2<f32>(f32(i & 1u), f32(i >> 1u)) * 2.0 - 1.0;
    let at = now.xy - along * long * 0.5
        + along * q.x * r * (1.0 + tail)
        + vec2<f32>(-along.y, along.x) * q.y * r;

    var out: Grain;
    out.position = vec4<f32>(
        at / words.canvas * 2.0 * now.z,
        clamp(1.0 - 0.09 / now.z, 0.0, 0.999) * now.z,
        now.z,
    );
    out.corner = vec2<f32>(q.x * (1.0 + tail), q.y);
    // 同样多的光摊到更大的面上就淡。
    out.light = light * (sharp * sharp) / (r * r) / (1.0 + tail * 0.55);
    out.shape = vec2<f32>(tail, loose / r);
    return out;
}

// 离粒子的轴线多远,1 是边上。
fn from_axis(in: Grain) -> f32 {
    return length(vec2<f32>(max(abs(in.corner.x) - in.shape.x, 0.0), in.corner.y));
}

struct Seed {
    a: f32,
    b: f32,
    c: f32,
    d: f32,
}

fn seed_of(id: u32) -> Seed {
    return Seed(chance(id * 4u), chance(id * 4u + 1u), chance(id * 4u + 2u), chance(id * 4u + 3u));
}

// ── 封面 ──────────────────────────────────────────────────────────────

fn nearness(uv: vec2<f32>) -> f32 {
    return textureSampleLevel(third, smooth_sampler, uv, 0.0).r;
}

struct Skin {
    // 线性的颜色。
    paint: vec3<f32>,
    // 该有多亮,`0..1`:越亮的地方粒子越密、越大。
    weight: f32,
}

fn skin(uv: vec2<f32>, near: f32, part: f32) -> Skin {
    let mean = brightness(printed(uv, 9.0, part));
    let raw = printed(uv, 0.0, part);
    let soft = printed(uv, 3.6, part);
    let crisp = clamp(raw + (raw - soft) * 0.7, vec3<f32>(0.0), vec3<f32>(1.0));

    // 整张的明暗拉到同一档:暗的提亮;亮的压中间调、留住高光,远处的亮底再沉一层。
    let power = clamp(log(0.34) / log(clamp(mean, 0.03, 0.97)), 0.72, 1.9);
    let level = min(0.36 / pow(max(mean, 0.05), power), 1.6);
    let tone = pow(max(brightness(crisp), 0.001), power) * level;
    let sunk = mix(1.0, mix(0.3, 1.0, smoothstep(0.1, 0.6, near)), smoothstep(0.74, 0.88, mean));
    let photo = crisp * tone / max(brightness(crisp), 0.02) * sunk;

    // 白纸上的画反过来:线条发光,白纸沉下去。
    let paper = smoothstep(0.8, 0.96, mean);
    let vivid = brightest(raw) - min(raw.r, min(raw.g, raw.b));
    let line = clamp(abs(brightness(raw) - brightness(soft)) * 5.0 + vivid * 1.3, 0.0, 1.0);
    let hue = raw / max(brightest(raw), 0.08);
    let drawing = mix(vec3<f32>(0.92, 0.95, 1.0), hue, clamp(vivid * 2.2, 0.0, 1.0)) * line;

    let paint = min(mix(photo, drawing, paper) * 1.15, vec3<f32>(1.0));
    let weight = mix(smoothstep(0.015, 0.5, tone) * sunk, 0.06 + 0.94 * line, paper);
    return Skin(to_linear(paint), weight * mix(0.55, 1.15, near));
}

// 旋臂:封面摊成一张朝人斜着的盘,越外转得越多,颜色顺着臂拉开;两条臂比别处密。
fn galaxy(at: vec2<f32>, s: Seed, t: f32) -> vec3<f32> {
    let far = 0.1 + length(at) * 1.4 + pow(s.a, 5.0) * 1.5;
    let own = atan2(at.y, at.x);
    let gathered = own - 0.46 * sin(own * 2.0) * smoothstep(0.3, 1.2, far);
    let angle = gathered - 3.4 * log(far + 0.35) - t * 0.22 / (0.4 + far) + (s.c - 0.5) * 0.16;
    let thick = (s.d - 0.5) * (0.05 + 0.3 * exp(-far * 1.6));
    let disc = vec3<f32>(cos(angle) * far * 1.12, thick, sin(angle) * far);
    let c = cos(0.5);
    let n = sin(0.5);
    let tipped = vec3<f32>(disc.x, disc.y * c + disc.z * n, disc.z * c - disc.y * n);
    return tipped * mix(words.half_side, 1.0, words.open) + vec3<f32>(0.0, 0.0, -0.4);
}

// 从边上往外散的程度。
fn frayed(at: vec2<f32>, s: Seed) -> f32 {
    let edge = max(abs(at.x), abs(at.y)) + (s.b - 0.5) * mix(0.1, 0.34, words.open);
    return smoothstep(mix(0.92, 0.66, words.open), 1.0, edge);
}

// 封面上 `at`(-1..1)那颗在 `lag` 秒之前的位置。
fn on_cover(at: vec2<f32>, near: f32, s: Seed, lag: f32) -> vec3<f32> {
    let t = words.time - lag;
    let r = length(at);
    // 远近图说的是距离的倒数。
    let deep = 1.0 / mix(1.0 / FARTHEST, 1.0 / NEAREST, near);
    let distance = mix(EYE, deep, words.risen) - pulse(r, 1.9, 0.15, 2.4) * 0.16;
    // 隔着透视摆:正面看去与平铺的封面一样。
    var p = vec3<f32>(at * words.half_side * distance / EYE, EYE - distance);
    p += stream(p * 1.4 + s.a * 0.6, t) * 0.006;

    let pace = 0.03 + 0.05 * s.a;
    let age = max(fract(s.c * 5.0 + words.time * pace) - lag * pace, 0.0);
    let rim = frayed(at, s);
    let outward = vec3<f32>(at / max(r, 0.4), 0.2) * (0.25 + 0.7 * s.d) + stream(p * 1.1, t) * 0.12;
    p += rim * rim * age * outward * mix(0.3, 1.0, words.open);

    let outer = smoothstep(0.42, 0.62, r + (s.b - 0.5) * 0.25);
    let gone = max(words.whirl * outer, words.scatter);
    let whirled = smoothstep(0.0, 1.0, clamp(gone * 1.5 - s.c * 0.5, 0.0, 1.0));
    return mix(p, galaxy(at, s, t), whirled);
}

@vertex
fn settled_vertex(@builtin(vertex_index) i: u32, @builtin(instance_index) id: u32) -> Grain {
    let side = u32(words.grid);
    let s = seed_of(id);
    // 点排得太齐会和像素格子打架:各自错开不到一格。
    let nudge = vec2<f32>(chance((id + CROWD) * 2u), chance((id + CROWD) * 2u + 1u)) - 0.5;
    let uv = (vec2<f32>(f32(id % side), f32(id / side)) + 0.5 + nudge * 0.8) / words.grid;
    let at = vec2<f32>(uv.x - 0.5, 0.5 - uv.y) * 2.0;
    let r = length(at);
    let near = nearness(uv);
    // 换封面:从中心往外一圈圈换过去,`swap` 走到 1 时四角也换完了。
    let part = smoothstep(0.0, 1.0, clamp((words.swap * 1.15 - r * 0.35 - s.a * 0.15) / 0.5, 0.0, 1.0));
    let look = skin(uv, mix(0.7, near, words.risen), part);
    let weight = look.weight * (1.0 - frayed(at, s) * 0.86);
    // 暗处的粒子稀,亮处的密:黑的地方真是黑的。
    if weight < 0.03 + s.d * 0.3 {
        return hidden();
    }

    let p = turned(on_cover(at, near, s, 0.0));
    let before = turned(on_cover(at, near, s, SHUTTER));
    // 前后两层之间的断边不画,免得拉出一道幕。
    let step_x = vec2<f32>(0.006, 0.0);
    let torn = abs(nearness(uv + step_x) - nearness(uv - step_x))
        + abs(nearness(uv + step_x.yx) - nearness(uv - step_x.yx));
    let whole = 1.0 - 0.85 * smoothstep(0.1, 0.3, torn) * words.risen;

    let away = abs(seen(p).y / (words.canvas.y * 0.5) - words.band) / 0.42;
    let hush = 1.0 - 0.6 * words.hush * exp(-away * away * away);
    let glint = 1.0 + 1.6 * step(0.985, s.a) * (0.5 + 0.5 * sin(words.time * 2.0 + s.b * 40.0));
    let light = look.paint * (0.62 + 0.58 * weight) * glint * whole * hush
        * (1.0 + 1.8 * pulse(r, 1.9, 0.15, 2.4));
    let pitch = words.half_side / words.grid * TALL;
    let size = pitch * mix(0.42, 0.86, clamp(weight, 0.0, 1.0)) * mix(0.8, 1.25, s.c)
        * mix(1.0, 1.15, near) * mix(1.0, 0.72, max(words.whirl, words.scatter));
    return grain_at(i, p, before, size, light, 0.8);
}

@fragment
fn settled_fragment(in: Grain) -> @location(0) vec4<f32> {
    let a = 1.0 - smoothstep(0.72, 1.0, from_axis(in));
    if a < 0.05 {
        discard;
    }
    return vec4<f32>(in.light * a, a);
}

// ── 游离的粒子 ────────────────────────────────────────────────────────

struct Adrift {
    p: vec3<f32>,
    // 取封面上哪儿的颜色。
    uv: vec2<f32>,
    light: f32,
}

// 星尘:铺满视野,慢慢朝人飘。多数是针尖,少数飘到眼前散成大光斑。
fn dust(s: Seed, lag: f32) -> Adrift {
    let wide = vec2<f32>(words.canvas.x / words.canvas.y, 1.0) * 1.15;
    let at = (vec2<f32>(s.a, s.b) * 2.0 - 1.0) * wide;
    let travel = max(fract(s.c + words.time * 0.008) - lag * 0.008, 0.0);
    let distance = 1.0 / mix(1.0 / 9.0, 1.0 / 0.8, pow(travel, 5.0));
    var p = through(at, distance);
    p += stream(p * 0.8 + s.d * 2.0, words.time - lag) * 0.05;
    // 出了封面的地方用镜像的颜色:像是画面还往外接着。
    let away = (at - words.centre) / words.half_side * 0.5 + 0.5;
    let folded = 1.0 - abs(fract(away * 0.5) * 2.0 - 1.0);
    let few = 1.0 - smoothstep(0.55, 0.75, travel) * step(s.d, 0.975);
    let light = few * smoothstep(0.0, 0.15, travel) * (1.0 - smoothstep(0.93, 1.0, travel));
    return Adrift(p, vec2<f32>(folded.x, 1.0 - folded.y), light * (0.35 + 2.2 * pow(s.d, 8.0)));
}

// 丝带:几幅薄纱横穿整个场景,有的从画里的人身后过,有的从身前过。`along` 是沿着带子往回多少。
fn silk(s: Seed, id: u32, along: f32) -> Adrift {
    let ribbon = u32(s.a * f32(RIBBONS));
    let own = seed_of(words.seed + ribbon);
    let t = words.time;
    let aspect = words.canvas.x / words.canvas.y;
    let strand = floor(s.b * STRANDS) / STRANDS * 2.0 - 1.0;
    let head = fract(s.c + t * (0.01 + 0.012 * own.a));
    let x = ((head - along) * 2.0 - 1.0) * select(-1.0, 1.0, ribbon % 2u == 0u);
    let phase = own.b * 2.0 * PI + t * 0.09;
    var p = vec3<f32>(
        x * (aspect + 0.7),
        (own.a - 0.5) * 1.1 + 0.42 * sin(x * (1.5 + 1.3 * own.b) + phase) + 0.16 * sin(x * 4.1 - phase * 1.3),
        -0.9 + 1.5 * sin(x * (1.2 + own.c) + phase * 0.7 + own.c * 2.0 * PI),
    );
    // 纱有宽度,一路拧着:拧到侧面收成一线,正面铺开。
    let twist = x * (2.2 + 1.6 * own.c) + phase * 1.4 + 0.5 * sin(x * 3.0 + t * 0.12);
    let wide = 0.1 + 0.2 * (0.5 + 0.5 * sin(x * 2.0 + own.c * 9.0 + t * 0.07));
    p += vec3<f32>(0.0, cos(twist), 1.3 * sin(twist)) * strand * wide;
    p += (vec3<f32>(chance(id + CROWD), chance(id + CROWD * 2u), chance(id + CROWD * 3u)) - 0.5) * 0.008;
    let uv = vec2<f32>(0.5 + 0.4 * clamp(p.x / aspect, -1.0, 1.0), 0.5 - 0.4 * clamp(p.y, -1.0, 1.0));
    p -= vec3<f32>(words.centre, 0.0);

    let ends = smoothstep(0.0, 0.12, head) * (1.0 - smoothstep(0.88, 1.0, head));
    let sheen = 0.35 + 0.65 * (0.5 + 0.5 * sin(x * 2.7 + own.b * 20.0 - t * 0.2));
    // 鼓点沿着丝往两头跑。
    let beat = 0.22 + 0.25 * words.energy + 1.3 * pulse(abs(x), 1.5, 0.12, 1.8);
    return Adrift(p, uv, ends * sheen * beat);
}

// 浓度图上的落点搬到场景里:隔着透视看过去,正好落在浓度图摆的那个像素上。
fn landing(goal: vec4<f32>, line: i32) -> vec3<f32> {
    let place = words.place[line];
    let share = (place.xy + goal.xy * place.z) / words.canvas;
    let aspect = words.canvas.x / words.canvas.y;
    return through(vec2<f32>((share.x * 2.0 - 1.0) * aspect, 1.0 - share.y * 2.0), EYE - FRONT);
}

// 飞去拼字:从窗外两侧成股流进来。走哪条线只看落点在哪,挨着的一起走,才连得成丝。
fn inbound(to: vec3<f32>, s: Seed, e: f32, t: f32) -> vec3<f32> {
    let left = 1.0 - e;
    let fan = left * left * (3.0 - 2.0 * left);
    let side = select(-1.0, 1.0, to.x + (s.d - 0.5) * 0.5 > 0.0);
    let lane = floor(s.a * 3.0);
    let strand = floor(s.b * 22.0) / 11.0 - 1.0;
    let twist = left * 4.2 + lane * 2.1 + side + t * 0.4;
    var p = to;
    p.x += side * 2.3 * left;
    p.y += fan * ((lane - 0.75) * 0.55 + 0.2 * sin(left * 5.0 + lane * 2.4 + side));
    p.z -= fan * 0.5 * lane;
    return p + vec3<f32>(0.0, cos(twist), 1.4 * sin(twist)) * strand * 0.2 * fan;
}

// 唱完了:像墨在水里化开,挨着的一起走,又各有快慢,拉成一缕缕。
fn outbound(origin: vec3<f32>, s: Seed, e: f32, t: f32) -> vec3<f32> {
    let own = e * (0.35 + 1.5 * s.a * s.a);
    let side = select(-1.0, 1.0, origin.x > 0.0);
    var p = origin + vec3<f32>(side * 0.3, 0.1, 0.45) * own;
    p += own * 0.2 * stream(vec3<f32>(p.xy * 5.5, own * 1.5), t);
    return p + own * own * 0.12 * stream(p * 9.0 + 3.0, t * 1.5);
}

// `was`、`now` 是离场的、当前的一句里它的落点:x、y,有没有(0 或 1),从左到右第几成。
@vertex
fn loose_vertex(
    @builtin(vertex_index) i: u32,
    @builtin(instance_index) id: u32,
    @location(0) was: vec4<f32>,
    @location(1) now: vec4<f32>,
) -> Grain {
    let s = seed_of(id + CROWD);
    var here: Adrift;
    var back: Adrift;
    if chance(id + CROWD * 4u) < DUSTY {
        here = dust(s, 0.0);
        back = dust(s, SHUTTER);
    } else {
        here = silk(s, id, 0.0);
        back = silk(s, id, 0.006);
    }
    let paint = printed(here.uv, 4.0, smoothstep(0.0, 1.0, words.swap));
    let hue = to_linear(pow(paint / max(brightest(paint), 0.06), vec3<f32>(1.35)));
    var p = turned(here.p);
    var before = turned(back.p);
    var light = hue * here.light * 0.5 * mix(0.15, 1.0, words.open);
    var size = mix(0.75, 1.35, s.d);
    var blur = 9.0;

    if now.z > 0.0 {
        let waited = words.since - now.w * words.span - (0.5 + 0.5 * s.c) * words.lag;
        // 先从原处淡出,到了窗外再亮起来流进来。
        light *= 1.0 - smoothstep(-0.25, 0.0, waited);
        if waited > 0.0 {
            let to = landing(now, 1);
            let e = 1.0 - pow(1.0 - clamp(waited / words.fly, 0.0, 1.0), 2.2);
            let f = 1.0 - pow(1.0 - clamp((waited - FLYING_SHUTTER) / words.fly, 0.0, 1.0), 2.2);
            p = inbound(to, s, e, words.time);
            before = inbound(to, s, f, words.time - FLYING_SHUTTER);
            // 落在笔画上的先亮一下,再缩下去,留在实字上微微发光。
            let landed = smoothstep(0.9, 1.0, e);
            let rested = smoothstep(0.0, 0.7, waited - words.fly);
            // 快到字边时大家挤在一起,各自暗下去,才不会堆成一块白。
            let flying = mix(hue, vec3<f32>(1.0), 0.1 + 0.2 * e) * 1.1 * smoothstep(0.0, 0.15, e)
                * mix(1.0, 0.3, smoothstep(0.45, 0.9, e));
            let sitting = mix(vec3<f32>(1.0), hue, 0.25) * mix(0.8, 0.5, rested);
            light = mix(flying, sitting, landed) * words.place[1].w;
            size = mix(0.8, mix(1.15, 0.95, rested), landed);
            blur = 0.6;
        }
    } else if was.z > 0.0 {
        let life = words.since / FADING - was.w * FADING_LAG;
        // 化完之后慢慢变回星尘和丝带,赶在这趟飞行算完之前。
        light *= smoothstep(FADING * (1.0 + was.w * FADING_LAG), words.fly + words.span + words.lag, words.since);
        if life < 1.0 {
            let origin = landing(was, 0);
            let e = 1.0 - pow(1.0 - max(life, 0.0), 1.8);
            let f = 1.0 - pow(1.0 - max(life - FLYING_SHUTTER / FADING, 0.0), 1.8);
            p = outbound(origin, s, e, words.time);
            before = outbound(origin, s, f, words.time - FLYING_SHUTTER);
            light = mix(vec3<f32>(1.0), hue, smoothstep(0.0, 0.4, e)) * 0.6 * pow(1.0 - max(life, 0.0), 1.6);
            size = mix(1.15, 0.75, e);
            blur = 1.0;
        }
    }
    if brightest(light) < 0.002 {
        return hidden();
    }
    return grain_at(i, p, before, size, light, blur);
}

@fragment
fn loose_fragment(in: Grain) -> @location(0) vec4<f32> {
    let d = from_axis(in);
    if d > 1.0 {
        discard;
    }
    // 在焦的是一颗光点,离焦的是一片软边的光斑。
    let spark = exp(-d * d * 3.2);
    let disc = (1.0 - smoothstep(0.55, 1.0, d)) * 0.62;
    return vec4<f32>(in.light * mix(spark, disc, smoothstep(0.5, 0.95, in.shape.y)), 0.0);
}

// ── 光晕与合成 ────────────────────────────────────────────────────────

@fragment
fn blur(in: Corner) -> @location(0) vec4<f32> {
    var light = vec3<f32>(0.0);
    var total = 0.0;
    for (var i = -6; i <= 6; i++) {
        let weight = exp(-f32(i * i) / 12.0);
        let c = textureSampleLevel(first, smooth_sampler, in.uv + words.stride * f32(i), 0.0).rgb;
        let peak = brightest(c);
        light += c * max(peak - words.cut, 0.0) / max(peak, 1e-4) * weight;
        total += weight;
    }
    return vec4<f32>(light / total, 1.0);
}

@fragment
fn join(in: Corner) -> @location(0) vec4<f32> {
    let grains = textureSampleLevel(first, smooth_sampler, in.uv, 0.0).rgb;
    let glow = textureSampleLevel(second, smooth_sampler, in.uv, 0.0).rgb;
    let halo = textureSampleLevel(third, smooth_sampler, in.uv, 0.0).rgb;
    let light = grains + glow * (0.42 + 0.25 * words.energy) + halo * 0.5;
    // 按最亮的那一路压,颜色不走样;亮过头的略微发白,像真的光。
    let peak = brightest(light);
    let held = 1.0 - exp(-peak * 1.35);
    let c = mix(light / max(peak, 1e-4) * held, vec3<f32>(held), smoothstep(1.2, 5.0, peak) * 0.6);
    let dither = (grain(in.position.xy) - 0.5) / 255.0;
    return vec4<f32>(to_srgb(c) + dither, 1.0);
}

// ── 实字 ──────────────────────────────────────────────────────────────

// 浓度图在 `at`(图里的像素)处的原文与译文,出了图是 0。
fn inked(mask: texture_2d<f32>, extent: vec2<f32>, at: vec2<f32>, level: f32) -> vec2<f32> {
    let uv = at / extent;
    let within = all(uv >= vec2<f32>(0.0)) && all(uv <= vec2<f32>(1.0));
    let found = textureSampleLevel(mask, smooth_sampler, uv, level).rg;
    return select(vec2<f32>(0.0), found, within);
}

// 一句在这个像素上:x 是字有多浓,y 是它后面压暗多少。
fn written(mask: texture_2d<f32>, line: i32, pixel: vec2<f32>) -> vec2<f32> {
    let place = words.place[line];
    let sheet = words.sheet[line];
    let em = words.ink[line].x;
    if place.w <= 0.0 || em <= 0.0 {
        return vec2<f32>(0.0);
    }
    let at = (pixel - place.xy) / place.z;
    if any(at < vec2<f32>(-em)) || any(at > sheet.xy + em) {
        return vec2<f32>(0.0);
    }
    // 从左往右点亮;没点亮的暗一些,但一直读得出来。
    let front = mix(sheet.z - em * 0.5, sheet.w + em * 0.5, words.ink[line].y);
    let lit = mix(words.ink[line].z, 1.0, 1.0 - smoothstep(-0.9 * em, 0.4 * em, at.x - front));
    let sharp = inked(mask, sheet.xy, at, max(-log2(place.z) - 0.35, 0.0));
    let body = max(sharp.x, sharp.y * 0.88) * lit;

    // 小一号的那句,暗影在屏幕上仍要一样宽。
    let spread = em * 0.32 / sqrt(place.z);
    let level = log2(max(spread * 0.65, 1.0));
    var soft = inked(mask, sheet.xy, at, level);
    for (var i = 0; i < 8; i++) {
        let angle = f32(i) * PI / 4.0;
        soft += inked(mask, sheet.xy, at + vec2<f32>(cos(angle), sin(angle)) * spread, level);
    }
    let shade = min(max(soft.x, soft.y) / 9.0 * 2.0, 0.8);
    return vec2<f32>(body, shade) * place.w;
}

@fragment
fn lettering(in: Corner) -> @location(0) vec4<f32> {
    let was = written(first, 0, in.position.xy);
    let now = written(second, 1, in.position.xy);
    let next = written(third, 2, in.position.xy);
    let all_ = 1.0 - (1.0 - was) * (1.0 - now) * (1.0 - next);
    return vec4<f32>(vec3<f32>(all_.x), all_.x + all_.y * (1.0 - all_.x));
}
