// 化字:封面由一层粒子铺成,唱到一句,字背后那片飞到前面拼成这句(docs/adr/0047)。四趟:
//   grain   先铺一层近黑的底(backdrop),再画粒子:每颗一个朝着镜头的小方片,片元里切成圆点
//   blur    四分之一尺寸,横竖各一趟高斯,只留亮的部分当光晕
//   join    粒子加上光晕
//   lettering 粒子到齐之后显出来的实字与译文,字后一层暗影
//
// 位置只由这一帧的 uniform 算出来,不依赖上一帧。长度的单位是半个窗高,原点在封面中心,
// y 朝上,z 朝人。颜色全程用编码后的 sRGB 值。底铺满整张画布,画出来是不透明的。
//
// 字段顺序与 words/look.rs 的 `Uniforms` 手工对齐。

struct Words {
    // 画布宽高,像素。
    canvas: vec2<f32>,
    // 封面中心离窗口中心多远。
    centre: vec2<f32>,
    // 封面绕竖轴、横轴转了多少,弧度。
    turn: vec2<f32>,
    // 封面半边长;每边多少颗粒子。
    half_side: f32,
    grid: f32,
    time: f32,
    // 从上一句飞向这一句,走了几秒;一句从左到右写完、一颗飞完各要几秒,每颗自己最多晚几秒。
    since: f32,
    span: f32,
    fly: f32,
    lag: f32,
    // 字有多显;换封面走到哪了;打散到什么程度;响度。
    presence: f32,
    swap: f32,
    scatter: f32,
    energy: f32,
    // 字背后那一带压暗多少,它的中线在哪。
    hush: f32,
    band: f32,
    // 最近三下鼓:过去了几秒,有多强。
    ages: vec4<f32>,
    strengths: vec4<f32>,
    // 上一句、这一句的浓度图:左上角与宽高,像素。
    spot: array<vec4<f32>, 2>,
    // 图里墨迹的左右缘、字号、一颗粒子该多大,像素。
    ink: array<vec4<f32>, 2>,
    // 写到第几成;原文、译文的不透明度。
    show: array<vec4<f32>, 2>,
    // 只有 blur 用:取样步长,与低于多亮的不要。
    stride: vec2<f32>,
    cut: f32,
}

@group(0) @binding(0) var<uniform> words: Words;

// 眼睛离封面多远,字浮在封面前面多远。
const EYE: f32 = 3.2;
const FRONT: f32 = 0.42;
// 比粒子总数大的一个数:错开它再取随机数,就和每颗自己的那两个不相干。
const CROWD: u32 = 1048576u;
const HALF_TURN: f32 = 3.14159265;

fn brightest(c: vec3<f32>) -> f32 {
    return max(c.r, max(c.g, c.b));
}

// ── 底 ────────────────────────────────────────────────────────────────

// 两张封面在 `uv` 处的颜色,按 `part` 混起来,糊到第 `level` 级(见 `cover_level`)。
fn printed(uv: vec2<f32>, level: f32, part: f32) -> vec3<f32> {
    return mix(
        textureSampleLevel(first, smooth_sampler, uv, cover_level(first, level)).rgb,
        textureSampleLevel(second, smooth_sampler, uv, cover_level(second, level)).rgb,
        part,
    );
}

@fragment
fn backdrop(in: Corner) -> @location(0) vec4<f32> {
    let spot = night_spot(in.uv, words.canvas, words.time);
    let c = printed(spot, NIGHT_LEVEL, smoothstep(0.0, 1.0, words.swap));
    return vec4<f32>(night(c, in.uv, words.canvas, words.energy), 1.0);
}

// ── 粒子 ──────────────────────────────────────────────────────────────

// 一股缓慢的暗流,飘散和飞行都顺着它走。
fn stream(p: vec3<f32>) -> vec3<f32> {
    let t = words.time;
    return vec3<f32>(
        sin(p.z * 1.7 + t * 0.31) + cos(p.y * 2.3 - t * 0.23),
        sin(p.x * 1.9 - t * 0.27) + cos(p.z * 2.1 + t * 0.19),
        sin(p.y * 2.2 + t * 0.29) + cos(p.x * 1.6 - t * 0.21),
    );
}

// 鼓点从中心推出的一圈波,在离中心 `r` 处有多高。
fn ripple(r: f32) -> f32 {
    var height = 0.0;
    for (var i = 0; i < 3; i++) {
        let age = words.ages[i];
        let off = (r - age * 1.7) / 0.16;
        height += words.strengths[i] * exp(-off * off) * exp(-age * 2.6);
    }
    return height;
}

struct Skin {
    paint: vec3<f32>,
    // 比整张封面的平均亮多少。
    relief: f32,
    // 整张有多偏白,`0..1`。
    pale: f32,
}

fn skin(uv: vec2<f32>, r: f32, seed: f32) -> Skin {
    // 换封面:从中心往外一圈圈换过去,`swap` 走到 1 时四角也换完了。
    let part = smoothstep(0.0, 1.0, clamp((words.swap * 1.15 - r * 0.35 - seed * 0.15) / 0.5, 0.0, 1.0));
    // 起伏用糊过的明暗,细线条不会把封面扯出裂缝。
    let mean = brightness(printed(uv, 9.0, part));
    // 偏亮的封面压中间调、留住高光:整张等比压暗会灰成一片。
    let raw = printed(uv, 0.0, part);
    let pale = smoothstep(0.46, 0.7, mean);
    let power = clamp(log(0.4) / log(clamp(mean, 0.02, 0.98)), 1.0, 2.4);
    let level = min(1.0, mix(0.46, 0.6, pale) / pow(mean, power));
    let paint = raw * pow(max(brightness(raw), 0.001), power - 1.0) * level * 1.08;
    return Skin(paint, brightness(printed(uv, 3.5, part)) - mean, pale);
}

// 浓度图上的落点搬到场景里:隔着透视看过去,正好落在浓度图摆的那个像素上。
fn landing(goal: vec4<f32>, spot: vec4<f32>) -> vec3<f32> {
    let share = (spot.xy + goal.xy) / words.canvas;
    let aspect = words.canvas.x / words.canvas.y;
    let at = vec2<f32>((share.x * 2.0 - 1.0) * aspect, 1.0 - share.y * 2.0);
    return vec3<f32>((at - words.centre) * (EYE - FRONT) / EYE, FRONT);
}

struct Grain {
    @builtin(position) position: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(1) corner: vec2<f32>,
    @location(2) @interpolate(flat) blurred: f32,
}

@vertex
fn grain_vertex(
    @builtin(vertex_index) i: u32,
    @builtin(instance_index) id: u32,
    @location(0) was: vec4<f32>,
    @location(1) now: vec4<f32>,
) -> Grain {
    let side = u32(words.grid);
    let uv = (vec2<f32>(f32(id % side), f32(id / side)) + 0.5) / words.grid;
    let seed = chance(id * 2u);
    let other = chance(id * 2u + 1u);
    let at = vec2<f32>(uv.x - 0.5, 0.5 - uv.y) * 2.0;
    let r = length(at);
    let face = skin(uv, r, seed);
    let hit = ripple(r);

    // 在封面上的位置:亮的地方凸起,鼓点推一圈波。
    var home = vec3<f32>(at, face.relief * 0.5 + hit * 0.28) * words.half_side;
    home.z += 0.05 * words.half_side * sin(at.x * 3.1 + words.time * 0.7) * cos(at.y * 2.7 - words.time * 0.5);
    // 点排得太齐会和像素格子打架,亮处起一片条纹:各自错开不到一格。
    let nudge = vec2<f32>(chance((id + CROWD) * 2u), chance((id + CROWD) * 2u + 1u)) - 0.5;
    home += vec3<f32>(nudge * mix(1.5, 2.0, face.pale) * words.half_side / words.grid, 0.0);
    home += stream(home * 2.0 + seed * 3.0) * words.scatter * (0.18 + 0.3 * seed);

    // 边上的粒子一直在往外飘散。
    let rim = smoothstep(0.8, 1.05, max(abs(at.x), abs(at.y)) + (other - 0.5) * 0.2);
    let loose = smoothstep(0.0, 0.05, rim * (0.2 + 0.3 * words.energy) - seed);
    let age = fract(other * 7.0 + words.time * (0.05 + 0.07 * seed));
    let outward = vec3<f32>(at / max(r, 0.3), 0.3);
    home += loose * age * (outward * (0.1 + 0.5 * other) + stream(home * 1.3) * (0.1 + 0.22 * age));
    let fade = mix(1.0, (1.0 - age) * (1.0 - age) * 0.85 * smoothstep(0.0, 0.08, age), loose);
    home = leaned(home, words.turn);

    // 从上一处飞到下一处,两头都可以是封面。
    let was_word = was.z * words.presence;
    let now_word = now.z * words.presence;
    let wait = mix(was.w, now.w, now.z) * words.span + seed * words.lag;
    let e = smoothstep(0.0, 1.0, (words.since - wait) / words.fly);
    let a = mix(home, landing(was, words.spot[0]), was_word);
    let b = mix(home, landing(now, words.spot[1]), now_word);
    let loft = sin(HALF_TURN * e) * max(was_word, now_word);
    var p = mix(a, b, e);
    p += stream(p * 1.8 + seed * 1.5) * loft * (0.07 + 0.16 * other);
    p.z += loft * (0.12 + 0.75 * seed * seed);

    // 字背后留在封面上的粒子压暗一点,字更好读。
    let word = mix(was_word, now_word, e);
    let away = (home.y - words.band) / (words.half_side * 0.3);
    // 散着的时候每颗明暗不一,有前有后。
    let shade = mix(1.0, 0.35 + 0.9 * other, words.scatter);
    let body = face.paint * shade * (1.0 + hit * mix(0.9, 0.2, face.pale))
        * (1.0 - words.hush * 0.72 * exp(-away * away));
    let lit = mix(vec3<f32>(1.0), face.paint / max(brightest(face.paint), 0.2), 0.22);
    let color = mix(mix(body, lit, word), face.paint * 1.5 + 0.22, loft * 0.8);

    // 字上的要填得满笔画;到了一阵之后缩小,留在实字上发亮。
    let near = max((EYE - p.z) / EYE, 0.1);
    let pitch = words.half_side / words.grid * words.canvas.y;
    let landed = now_word * smoothstep(0.0, 0.5, words.since - wait - words.fly);
    // 偏白的封面点收小,露出黑底:挤满了就是一块白板。打散之后也缩小,不然糊成一整块。
    let on_cover = max(pitch * mix(2.4, 1.35, face.pale), mix(3.0, 2.0, face.pale))
        * mix(1.0, 0.55, max(loose, words.scatter));
    let in_word = mix(words.ink[0].w, words.ink[1].w, now.z) * mix(1.0, 0.55, landed);
    // 少数几颗离镜头近,失了焦:又大又淡。
    let blob = loft * step(0.985, other) * 5.0 + loose * step(0.93, other) * 5.0 * age;
    let size = max(mix(on_cover, in_word, word) * (1.0 + blob) / near, 1.0 - landed);

    // 失焦的那几颗排到最远:它们是半透明的,挡住后来画的会在画面上留一个个黑洞。
    let depth = select(0.5 - p.z * 0.15, 0.999, blob > 0.0);

    var out: Grain;
    out.corner = vec2<f32>(f32(i & 1u), f32(i >> 1u)) * 2.0 - 1.0;
    let aspect = words.canvas.x / words.canvas.y;
    let middle = (p.xy + words.centre * near) / vec2<f32>(aspect, 1.0);
    out.position = vec4<f32>(
        middle + out.corner * size / words.canvas * near,
        depth * near,
        near,
    );
    out.color = vec4<f32>(min(color, vec3<f32>(1.0)), fade / (1.0 + blob * 0.55));
    out.blurred = min(1.0, blob);
    return out;
}

@fragment
fn grain_fragment(in: Grain) -> @location(0) vec4<f32> {
    let d = length(in.corner);
    // 软边是暗的,也写深度,挡住后面的点:一颗颗之间因此有一圈暗缝,看得出封面是粒子铺的。
    let crisp = 1.0 - smoothstep(0.8, 1.05, d);
    let soft = 1.0 - smoothstep(0.0, 1.0, d);
    let a = in.color.a * mix(crisp, soft, in.blurred);
    if a < 0.02 {
        discard;
    }
    return vec4<f32>(in.color.rgb * a, a);
}

// ── 光晕 ──────────────────────────────────────────────────────────────

@fragment
fn blur(in: Corner) -> @location(0) vec4<f32> {
    var light = vec4<f32>(0.0);
    var total = 0.0;
    for (var i = -6; i <= 6; i++) {
        let weight = exp(-f32(i * i) / 14.0);
        let c = textureSampleLevel(first, smooth_sampler, in.uv + words.stride * f32(i), 0.0);
        light += max(c - words.cut, vec4<f32>(0.0)) * weight;
        total += weight;
    }
    return light / total;
}

@fragment
fn join(in: Corner) -> @location(0) vec4<f32> {
    let grains = textureSampleLevel(first, smooth_sampler, in.uv, 0.0);
    let glow = textureSampleLevel(second, smooth_sampler, in.uv, 0.0) * (0.75 + 0.35 * words.energy);
    let light = min(grains.rgb + glow.rgb, vec3<f32>(1.0));
    // 光是加上去的,盖住底下多少由它有多亮定;预乘的颜色不许超过 alpha。
    let cover = 1.0 - (1.0 - grains.a) * (1.0 - clamp(brightest(glow.rgb), 0.0, 1.0));
    let a = max(cover, brightest(light));
    let dither = (grain(in.position.xy) - 0.5) / 255.0 * a;
    return vec4<f32>(clamp(light + dither, vec3<f32>(0.0), vec3<f32>(a)), a);
}

// ── 实字 ──────────────────────────────────────────────────────────────

// 浓度图在 `at`(图里的像素)处的原文与译文,出了图是 0。
fn inked(mask: texture_2d<f32>, extent: vec2<f32>, at: vec2<f32>, level: f32) -> vec2<f32> {
    let uv = at / extent;
    let within = all(uv >= vec2<f32>(0.0)) && all(uv <= vec2<f32>(1.0));
    let found = textureSampleLevel(mask, smooth_sampler, uv, level).rg;
    return select(vec2<f32>(0.0), found, within);
}

// 一句在这个像素上:x 是字有多浓,y 是译文后面的暗影有多浓。原文自己发光,后面不垫影子。
fn written(mask: texture_2d<f32>, line: i32, pixel: vec2<f32>) -> vec2<f32> {
    let spot = words.spot[line];
    let ink = words.ink[line];
    let show = words.show[line];
    let em = ink.z;
    let at = pixel - spot.xy;
    if em <= 0.0 || any(at < vec2<f32>(-em)) || any(at > spot.zw + em) {
        return vec2<f32>(0.0);
    }
    // 从左往右显出来,前沿是一段渐变。
    let front = mix(ink.x, ink.y, show.x);
    let words_now = show.y * (1.0 - clamp((at.x - front + em) / (1.6 * em), 0.0, 1.0));
    let sharp = inked(mask, spot.zw, at, 0.0) * vec2<f32>(words_now, show.z);

    let level = log2(max(em * 0.12, 1.0));
    var soft = inked(mask, spot.zw, at, level);
    for (var i = 0; i < 8; i++) {
        let angle = f32(i) * HALF_TURN / 4.0;
        let reach = vec2<f32>(cos(angle), sin(angle)) * em * 0.16;
        soft += inked(mask, spot.zw, at + reach, level);
    }
    let shade = soft.y / 9.0 * show.z * 1.4;
    return vec2<f32>(max(sharp.x, sharp.y), min(shade, 0.8));
}

@fragment
fn lettering(in: Corner) -> @location(0) vec4<f32> {
    let was = written(first, 0, in.position.xy);
    let now = written(second, 1, in.position.xy);
    let both = 1.0 - (1.0 - was) * (1.0 - now);
    return vec4<f32>(vec3<f32>(both.x), both.x + both.y * (1.0 - both.x));
}
