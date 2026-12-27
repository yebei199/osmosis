// 化字:封面是立体的一团沙,跟着拍子涨落,歌词从沙里来、化回沙里去(docs/adr/0047)。五步:
//   settled 近黑的底(backdrop)上画封面:一格一片带朝向的椭圆,断口背后垫一层(behind)
//   flow、loose 游离的,光是加上去的:每拍从封面上滑下来的沙;星尘,唱到一句就流进字里
//   blur    四分之一、十六分之一两级尺寸,横竖各一趟,近处的辉光与远处的晕
//   join    合起来,从线性的高动态压回屏幕
//   lettering 实字:离场的、当前的、挂在后面等着的下一句
//
// 位置只由这一帧的 uniform 算出来,不依赖上一帧;拖尾是同一颗此刻与片刻之前的两个位置连起来。
// 长度的单位是半个窗高,原点在封面中心,y 朝上,z 朝人。`grains` 里的颜色是线性的,可以大于 1。
//
// 字段顺序与 words/look.rs 的 `Uniforms` 手工对齐。

// 空中最多几批沙;备选的几处沙从哪儿滑下来。
const POURS: u32 = 8u;
const CRESTS: u32 = 256u;

struct Crests {
    // 封面上哪儿(-1..1)、多近、有多像个坡顶。
    spots: array<vec4<f32>, CRESTS>,
}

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
    // 沙飘起来怎么打旋由它定,每首歌不一样。
    seed: u32,
    // 这一拍:开始鼓之后几拍,多重,几拍落完。静着时重是 0。
    pulse: vec4<f32>,
    // 身体的中心:x、y 以封面半边长计,z 离封面平面多远。
    core: vec4<f32>,
    // 沙顺着它飘。
    wind: vec2<f32>,
    // 空中的几批沙:放下来几秒,多少,全曲第几批。
    pours: array<vec4<f32>, POURS>,
    crests: Crests,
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
// 合成时是远处的晕,写字时是下一句的浓度图,画粒子时不用。
@group(0) @binding(4) var third: texture_2d<f32>;

const PI: f32 = 3.14159265;
// 眼睛离封面多远;场景最近、最远处离眼睛多远;场景绕着封面后面多远的一点转;字浮在封面前面多远。
const EYE: f32 = 3.2;
const NEAREST: f32 = 2.35;
const FARTHEST: f32 = 5.2;
const PIVOT: f32 = -0.35;
const FRONT: f32 = 0.55;
// 尺寸按这么高的窗口定,别的窗高等比放缩。
const TALL: f32 = 900.0;
// 拖尾是多少秒里走过的路。
const SHUTTER: f32 = 0.025;
// 游离的粒子有几成平时是星尘,其余唱到一句才出现。
const DUSTY: f32 = 0.08;
// 一批沙分成几缕。
const LANES: f32 = 34.0;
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

// 屏幕上的 `at`(像素,原点在窗口中心)、离眼睛 `away`(见 `seen`)的裁剪坐标。
fn on_screen(at: vec2<f32>, away: f32) -> vec4<f32> {
    return vec4<f32>(
        at / words.canvas * 2.0 * away,
        clamp(1.0 - 0.09 / away, 0.0, 0.999) * away,
        away,
    );
}

// 一颗粒子的小方片。`before` 是片刻之前的位置,`size` 是半径(窗高 `TALL` 时的像素),
// `blur` 是离焦散得多开。
fn grain_at(i: u32, p: vec3<f32>, before: vec3<f32>, size: f32, light: vec3<f32>, blur: f32) -> Grain {
    let scale = words.canvas.y / TALL;
    let now = seen(p);
    let moved = now.xy - seen(before).xy;
    let far = length(moved);
    // 焦点在封面略前;只有更近的才散开,飞着的不散。
    let loose = clamp((1.0 / now.z - EYE / (EYE - 0.2)) * blur, 0.0, 14.0) * scale / (1.0 + far * 0.12);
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
    out.position = on_screen(at, now.z);
    out.corner = vec2<f32>(q.x * (1.0 + tail), q.y);
    // 同样多的光摊到更大的面上就淡。
    out.light = light * (sharp * sharp) / (r * r) / (1.0 + tail * 0.55);
    out.shape = vec2<f32>(tail, loose / r);
    return out;
}

// 贴着面的一片椭圆:封面没转时面朝 `n`,`r` 是半径,像素。没转时处处刚好铺满,转过去之后,朝向镜头的那侧
// 拉长、背过去的压短,片与片之间才不露缝。算朝向时前后压到了四成,这里还原。
fn chip_at(i: u32, p: vec3<f32>, n: vec3<f32>, r: f32, light: vec3<f32>) -> Grain {
    let now = seen(p);
    let real = normalize(vec3<f32>(n.xy, n.z * 0.4));
    let facing = leaned(real, words.turn);
    let slant = normalize(facing.xy + vec2<f32>(1e-4, 0.0));
    let along = clamp(abs(facing.z) / max(real.z, 0.1), 0.6, 1.8);
    let q = vec2<f32>(f32(i & 1u), f32(i >> 1u)) * 2.0 - 1.0;
    let at = now.xy + max(r / now.z, 0.75)
        * (q.x * vec2<f32>(-slant.y, slant.x) + q.y * slant * along);
    var out: Grain;
    out.position = on_screen(at, now.z);
    out.corner = q;
    out.light = light;
    out.shape = vec2<f32>(0.0);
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

struct Skin {
    // 线性的颜色。
    paint: vec3<f32>,
    // 该有多亮,`0..1`:旋开之后越亮的地方粒子越密、越大。
    weight: f32,
}

// 两张封面混起来之后整张的平均亮度。
fn average(part: f32) -> f32 {
    return brightness(printed(vec2<f32>(0.5), 9.0, part));
}

// `raw` 是印在这里的颜色,`soft` 是它周围的,`mean` 是整张的平均亮度。
fn developed(raw: vec3<f32>, soft: vec3<f32>, near: f32, mean: f32) -> Skin {
    // 整张的明暗拉到同一档:暗的提亮;亮的压中间调、留住高光,远处的亮底再沉一层。
    let power = clamp(log(0.34) / log(clamp(mean, 0.03, 0.97)), 0.72, 1.9);
    let level = min(0.36 / pow(max(mean, 0.05), power), 1.6);
    let tone = pow(max(brightness(raw), 0.001), power) * level;
    let sunk = mix(1.0, mix(0.3, 1.0, smoothstep(0.1, 0.6, near)), smoothstep(0.74, 0.88, mean));
    let photo = raw * tone / max(brightness(raw), 0.02) * sunk;

    // 白纸上的画反过来:线条发光,白纸沉下去。
    let paper = smoothstep(0.8, 0.96, mean);
    let vivid = brightest(raw) - min(raw.r, min(raw.g, raw.b));
    let line = clamp(abs(brightness(raw) - brightness(soft)) * 5.0 + vivid * 1.3, 0.0, 1.0);
    let hue = raw / max(brightest(raw), 0.08);
    let drawing = mix(vec3<f32>(0.92, 0.95, 1.0), hue, clamp(vivid * 2.2, 0.0, 1.0)) * line;

    let paint = min(mix(photo, drawing, paper) * 1.1, vec3<f32>(1.0));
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

// 封面上 `at`(-1..1)、`near` 那么近的一点离眼睛多远。远近图说的是距离的倒数。
fn depth_of(near: f32) -> f32 {
    return mix(EYE, 1.0 / mix(1.0 / FARTHEST, 1.0 / NEAREST, near), words.risen);
}

// 静着时它在空间里哪。隔着透视摆:正面看去与平铺的封面一样。
fn home_of(at: vec2<f32>, near: f32) -> vec3<f32> {
    let away = depth_of(near);
    return vec3<f32>(at * words.half_side * away / EYE, EYE - away);
}

// 开始鼓之后 `u` 拍鼓到几成:不到两成拍鼓到顶,再用 `pulse.z` 拍落回去,余下的静着。
fn swell(u: f32) -> f32 {
    return smoothstep(0.0, 0.18, u) * (1.0 - smoothstep(0.18, 0.18 + words.pulse.z, u)) * words.pulse.y;
}

// 封面上的一片。
struct Chip {
    at: vec2<f32>,
    near: f32,
    // 朝哪边;涨到顶时往哪边鼓。
    n: vec3<f32>,
    push: vec3<f32>,
    s: Seed,
}

// 随拍子鼓开的位移,`w` 是鼓得多高。从身体的中心往外传;厚处鼓得多,近处比远处多,都是连续地变。
fn swollen(chip: Chip, home: vec3<f32>) -> vec4<f32> {
    let scale = words.half_side / 0.86;
    let out = home - words.core.xyz * vec3<f32>(words.half_side, words.half_side, words.risen);
    let late = min(length(out.xy) / words.half_side * 0.78, 1.0) * 0.07 + (chip.s.a - 0.5) * 0.02;
    let u = words.pulse.x - late;
    let share = mix(0.3, 1.15, smoothstep(0.1, 0.75, chip.near)) * words.risen;
    let high = swell(u) * share;
    // 鼓得不匀:一块一块地有高有低。
    let uneven = 0.4 * sin(chip.at.x * 8.0 + 2.0 * sin(chip.at.y * 6.0 + 1.0)) * cos(chip.at.y * 9.0 - chip.at.x * 3.0);
    var p = chip.push * (1.0 + uneven) * 0.135 * scale * high
        + vec3<f32>(out.xy, out.z * 0.35) * 0.104 * high;
    // 一成的沙脱开表面,各朝各的方向飞出一段,同一拍里落回来。
    if chip.s.b > 0.9 {
        let v = clamp(u / mix(0.55, 0.85, chip.s.a), 0.0, 1.0);
        let turn = chip.s.a * 40.0;
        let way = chip.n * 0.7 + vec3<f32>(cos(turn) * 0.7, sin(turn) * 0.7 + 0.35, 0.2);
        let far = 0.03 + 0.2 * pow(fract(chip.s.a * 13.7), 3.0);
        p += way * 4.0 * v * (1.0 - v) * far * words.pulse.y * mix(0.4, 1.0, chip.near) * words.risen * scale;
    }
    return vec4<f32>(p, high);
}

// 封面四边散成沙:越靠边散得越远,看不出方框。
fn astray(chip: Chip, home: vec3<f32>) -> vec3<f32> {
    let edge = frayed(chip.at, chip.s);
    let out = vec3<f32>(chip.at / max(length(chip.at), 0.4), 0.2) * (0.05 + 0.22 * chip.s.d * chip.s.d);
    return edge * edge * chip.s.c * (out + stream(home * 1.1, 3.0) * 0.03) * words.open;
}

// 字背后那一带压暗。`p` 是转过之后的位置。
fn hushed(p: vec3<f32>) -> f32 {
    let away = abs(seen(p).y / (words.canvas.y * 0.5) - words.band) / 0.42;
    return 1.0 - 0.62 * words.hush * exp(-away * away * away);
}

// 一片上的光:光从左上来,转过去的一侧暗下来,朝上的边留一线逆光;远处和画面底下沉一些。
fn lit(chip: Chip, paint: vec3<f32>, n: vec3<f32>) -> vec3<f32> {
    let shade = 0.5 + 0.7 * max(dot(n, vec3<f32>(-0.42, 0.52, 0.74)), 0.0);
    let rim = pow(1.0 - clamp(n.z, 0.0, 1.0), 3.0) * smoothstep(-0.1, 0.6, n.y) * smoothstep(0.15, 0.5, chip.near);
    let low = 1.0 - 0.72 * smoothstep(0.25, 0.95, -chip.at.y) * words.open;
    let deep = mix(1.0, mix(0.62, 1.0, smoothstep(0.02, 0.4, chip.near)), words.risen);
    return (paint * shade + (paint * 0.5 + vec3<f32>(0.05, 0.06, 0.08)) * rim) * low * deep;
}

// 静着时一片的半径,窗高 `TALL` 时的像素。隔着透视摆的,近处的不因此变大。
fn chip_size(near: f32) -> f32 {
    return 0.88 * words.half_side / words.grid * TALL * depth_of(near) / EYE;
}

// `form`:多近、法线的 x 与 y、在不在断口上(立起来之后不画,免得拉出一道幕);`push` 见 `Chip`。
@vertex
fn settled_vertex(
    @builtin(vertex_index) i: u32,
    @builtin(instance_index) id: u32,
    @location(0) form: vec4<f32>,
    @location(1) push: vec4<f32>,
) -> Grain {
    let side = u32(words.grid);
    let s = seed_of(id);
    let uv = (vec2<f32>(f32(id % side), f32(id / side)) + 0.5) / words.grid;
    // 排得太齐会和像素格子打架,也看不出是沙:各自错开大半格。
    let nudge = vec2<f32>(chance((id + CROWD) * 2u), chance((id + CROWD) * 2u + 1u)) - 0.5;
    let at = (vec2<f32>(uv.x - 0.5, 0.5 - uv.y) + nudge * 1.4 / words.grid) * 2.0;
    if (form.w > 0.5 && words.risen > 0.15) || s.c < frayed(at, s) * 0.92 {
        return hidden();
    }
    let flat_n = form.yz * words.risen;
    let n = vec3<f32>(flat_n, sqrt(max(1.0 - dot(flat_n, flat_n), 0.0)));
    let chip = Chip(at, form.x, n, push.xyz, s);

    // 换封面:从中心往外一圈圈换过去,`swap` 走到 1 时四角也换完了。
    let r = length(at);
    let part = smoothstep(0.0, 1.0, clamp((words.swap * 1.15 - r * 0.35 - s.a * 0.15) / 0.5, 0.0, 1.0));
    let look = developed(
        printed(uv, 0.0, part),
        printed(uv, 3.6, part),
        mix(0.7, form.x, words.risen),
        average(part),
    );

    // 近乎黑的不画,让底透上来:画了就是一块比底还黑的方块。
    if brightest(look.paint) < 0.02 * s.d {
        return hidden();
    }

    let home = home_of(at, form.x);
    let grown = swollen(chip, home);
    let settled = home + astray(chip, home) + grown.xyz;
    let facing = leaned(n, words.turn);
    let light = lit(chip, look.paint, facing);
    let size = chip_size(form.x) * (1.0 + 0.37 * min(grown.w, 1.2));

    let outer = smoothstep(0.42, 0.62, r + (s.b - 0.5) * 0.25);
    let gone = max(words.whirl * outer, words.scatter);
    let whirled = smoothstep(0.0, 1.0, clamp(gone * 1.5 - s.c * 0.5, 0.0, 1.0));
    if whirled <= 0.0 {
        let p = turned(settled);
        return chip_at(i, p, n, size * words.canvas.y / TALL, light * hushed(p));
    }
    // 旋开之后是一颗颗粒子:暗处的稀,亮处的密,黑的地方真是黑的。
    if look.weight < (0.03 + s.d * 0.3) * whirled {
        return hidden();
    }
    let p = turned(mix(settled, galaxy(at, s, words.time), whirled));
    let before = turned(mix(settled, galaxy(at, s, words.time - SHUTTER), whirled));
    let glint = 1.0 + 1.6 * step(0.985, s.a) * (0.5 + 0.5 * sin(words.time * 2.0 + s.b * 40.0));
    let loose = look.paint * (0.62 + 0.58 * look.weight) * glint;
    let small = words.half_side / words.grid * TALL * 0.72
        * mix(0.42, 0.86, clamp(look.weight, 0.0, 1.0)) * mix(0.8, 1.25, s.c);
    return grain_at(i, p, before, mix(size, small, whirled), mix(light, loose, whirled) * hushed(p), 0.8);
}

// 断口背后垫的一层,近处转开、鼓开时露出来的是它。`spot`:封面上哪儿、多近;`dab` 是颜色。
@vertex
fn behind_vertex(
    @builtin(vertex_index) i: u32,
    @builtin(instance_index) id: u32,
    @location(0) spot: vec4<f32>,
    @location(1) dab: vec4<f32>,
) -> Grain {
    let s = seed_of(id + CROWD * 3u);
    // 封面还是平的、或者散开了:后面没有东西可垫。
    let there = smoothstep(0.0, 0.5, words.risen) * (1.0 - smoothstep(0.0, 0.3, max(words.scatter, words.whirl)));
    if there <= 0.0 || s.c < frayed(spot.xy, s) * 0.92 {
        return hidden();
    }
    let at = spot.xy + (vec2<f32>(s.b, s.d) - 0.5) * 2.8 / words.grid;
    let chip = Chip(at, spot.z, vec3<f32>(0.0, 0.0, 1.0), vec3<f32>(0.0), s);
    let home = home_of(at, spot.z);
    let p = turned(home + swollen(chip, home).xyz);
    let look = developed(dab.rgb, dab.rgb, spot.z, average(1.0));
    let light = lit(chip, look.paint, leaned(chip.n, words.turn)) * hushed(p) * mix(0.75, 1.2, s.a);
    return chip_at(i, p, chip.n, chip_size(spot.z) * there * words.canvas.y / TALL, light);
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

// 每拍从封面上滑下来的一批沙:先被推一下,之后顺着风往下沉,越走越散。一缕里的先后离开,走同一条路。
@vertex
fn flow_vertex(@builtin(vertex_index) i: u32, @builtin(instance_index) id: u32) -> Grain {
    let pour = words.pours[id % POURS];
    let s = seed_of(id + CROWD * 13u);
    let more = seed_of(id + CROWD * 17u);
    let age = pour.x - s.a * 1.05 - 0.01;
    let life = mix(1.3, 3.4, more.a);
    if s.d >= pour.y || age <= 0.0 || age > life {
        return hidden();
    }
    let lane = u32(more.b * LANES) + u32(pour.z) * 151u;
    let crest = words.crests.spots[min(u32(chance(lane * 7u + CROWD) * f32(CRESTS)), CRESTS - 1u)];
    let shown = smoothstep(0.02, 0.2, crest.w) * words.risen * (1.0 - max(words.scatter, 0.7 * words.whirl));
    if shown <= 0.0 {
        return hidden();
    }
    // 从坡顶一小段上滑下来,不是从一个孔里漏出来。
    let slope = vec2<f32>(-words.wind.y, words.wind.x);
    let along = (s.b - 0.5) * abs(s.b - 0.5) * 0.18;
    let at = clamp(crest.xy + slope * along + (vec2<f32>(s.c, more.c) - 0.5) * 0.012, vec2<f32>(-0.99), vec2<f32>(0.99));
    var p = home_of(at, crest.z) + vec3<f32>(0.0, 0.0, 0.03);
    let out = vec3<f32>(at / max(length(at), 0.3), 0.35);
    let pace = mix(0.75, 1.25, chance(lane * 5u + 3u)) * (0.75 + 0.5 * pour.y);
    let own = vec3<f32>(0.0, 0.0, f32(words.seed % 97u));
    var last = p;
    let steps = 7;
    let span = age / f32(steps);
    for (var k = 1; k <= steps; k++) {
        let t = span * f32(k);
        let gust = 0.95 * exp(-t / 0.28);
        let swirl = stream(p * 1.25 + own, 3.0) * (0.075 + 0.1 * gust + 0.03 * t);
        let blown = vec3<f32>(words.wind, 0.0) * (gust * 0.45 + 0.2 + 0.03 * t);
        last = p;
        p += span * pace * (out * gust * 0.55 + blown + swirl - vec3<f32>(0.0, 0.05 + 0.13 * t, 0.0));
    }
    let spread = (vec3<f32>(more.c, more.d, s.c) - 0.5) * (0.004 + 0.045 * age * age / (1.0 + age));
    let here = turned(p + spread);
    let before = turned(p + spread - (p - last) / span * 0.015);

    let uv = vec2<f32>(at.x, -at.y) * 0.5 + 0.5;
    let paint = printed(uv, 2.0, smoothstep(0.0, 1.0, words.swap));
    let hue = to_linear(paint / max(brightest(paint), 0.12));
    // 上面比过了也要夹:显卡算 `age / life` 会略过 1,负数的 `pow` 是 NaN,光晕把它糊成一大块黑。
    let fade = smoothstep(0.0, 0.06, age) * pow(1.0 - clamp(age / life, 0.0, 1.0), 1.3);
    let light = mix(hue, vec3<f32>(1.0), 0.12) * (0.62 + 0.9 * pow(s.c, 6.0)) * fade * shown * hushed(here);
    return grain_at(i, here, before, mix(0.8, 1.4, more.d * more.d), light, 1.2);
}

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
    return Adrift(p, vec2<f32>(folded.x, 1.0 - folded.y), light * (0.18 + 1.1 * pow(s.d, 8.0)));
}

// 浓度图上的落点搬到场景里:隔着透视看过去,正好落在浓度图摆的那个像素上。
fn landing(goal: vec4<f32>, line: i32) -> vec3<f32> {
    let place = words.place[line];
    let share = (place.xy + goal.xy * place.z) / words.canvas;
    let aspect = words.canvas.x / words.canvas.y;
    return through(vec2<f32>((share.x * 2.0 - 1.0) * aspect, 1.0 - share.y * 2.0), EYE - FRONT);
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
    var here = Adrift(vec3<f32>(0.0), vec2<f32>(0.5), 0.0);
    var back = here;
    if chance(id + CROWD * 4u) < DUSTY {
        here = dust(s, 0.0);
        back = dust(s, SHUTTER);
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
        // 先从原处淡出,再从封面前亮起来流进字里。
        light *= 1.0 - smoothstep(-0.25, 0.0, waited);
        if waited > 0.0 {
            let to = landing(now, 1);
            let e = 1.0 - pow(1.0 - clamp(waited / words.fly * 1.5, 0.0, 1.0), 4.0);
            let f = 1.0 - pow(1.0 - clamp((waited - 0.005) / words.fly * 1.5, 0.0, 1.0), 4.0);
            let off = clamp(
                vec2<f32>(to.x / words.half_side * 0.65, 0.0) + (vec2<f32>(s.a, s.b) - 0.5) * vec2<f32>(0.5, 0.9),
                vec2<f32>(-0.9),
                vec2<f32>(0.9),
            );
            let start = vec3<f32>(off * words.half_side, 0.25);
            p = mix(start, to, e);
            before = mix(start, to, f);
            // 落在笔画上的先亮一下,再缩下去,留在实字上微微发光。
            let landed = smoothstep(0.9, 1.0, e);
            let rested = smoothstep(0.0, 0.7, waited - words.fly);
            // 快到字边时大家挤在一起,各自暗下去,才不会堆成一块白。
            let flying = mix(hue, vec3<f32>(1.0), 0.1 + 0.2 * e) * 0.42 * smoothstep(0.0, 0.5, e)
                * mix(1.0, 0.3, smoothstep(0.45, 0.9, e));
            let sitting = mix(vec3<f32>(1.0), hue, 0.25) * mix(0.8, 0.5, rested);
            light = mix(flying, sitting, landed) * words.place[1].w;
            size = mix(0.8, mix(1.15, 0.95, rested), landed);
            blur = 0.6;
        }
    } else if was.z > 0.0 {
        let life = words.since / FADING - was.w * FADING_LAG;
        // 化完之后慢慢变回星尘,赶在这趟飞行算完之前。
        light *= smoothstep(FADING * (1.0 + was.w * FADING_LAG), words.fly + words.span + words.lag, words.since);
        if life < 1.0 {
            let origin = landing(was, 0);
            let e = 1.0 - pow(1.0 - clamp(life, 0.0, 1.0), 1.8);
            let burst = normalize(vec3<f32>((s.a - 0.5) * 1.6, (s.b - 0.5) * 1.6, 0.5)) * (0.03 + 0.2 * s.c * s.c * s.c);
            let gone = max(life, 0.0) * FADING;
            p = origin + burst * (1.0 - exp(-gone / 0.12));
            before = origin + burst * (1.0 - exp(-max(gone - SHUTTER, 0.0) / 0.12));
            light = mix(vec3<f32>(1.0), hue, smoothstep(0.0, 0.4, e)) * 0.6 * pow(1.0 - clamp(life, 0.0, 1.0), 4.0);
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
    let disc = (1.0 - smoothstep(0.0, 1.0, d)) * 0.8;
    return vec4<f32>(in.light * mix(spark, disc, smoothstep(0.5, 0.95, in.shape.y)), 0.0);
}

// ── 光晕与合成 ────────────────────────────────────────────────────────

// 算坏的一个像素(NaN、无穷大)当成没有光,不然两趟模糊把它铺成一大块。按位认:
// `clamp` 遇到 NaN 得什么,WGSL 没有规定。
fn sound(light: vec3<f32>) -> vec3<f32> {
    let exponent = vec3<u32>(0x7f800000u);
    let finite = (bitcast<vec3<u32>>(light) & exponent) != exponent;
    return clamp(select(vec3<f32>(0.0), light, finite), vec3<f32>(0.0), vec3<f32>(64.0));
}

@fragment
fn blur(in: Corner) -> @location(0) vec4<f32> {
    var light = vec3<f32>(0.0);
    var total = 0.0;
    for (var i = -6; i <= 6; i++) {
        let weight = exp(-f32(i * i) / 12.0);
        let c = sound(textureSampleLevel(first, smooth_sampler, in.uv + words.stride * f32(i), 0.0).rgb);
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
