//! 一刻的声音是什么样的一行山:横向是频率,低频紧挨着中间的谷,越往两边越高。纯计算。
//!
//! 山形在这里连同起伏一起算好,着色器只管照着摆:一帧至多算一行,放在 CPU 上不值一提。

use crate::curve::smoothstep;
use crate::levels::SPECTRUM;

/// 一行有多少个点;正中那个落在谷底。
pub(super) const COLUMNS: usize = 153;
/// 从谷底到边上有多少个点,连谷底。
pub(super) const SIDE: usize = COLUMNS / 2 + 1;

/// 地面往一边伸多远,与往外拉开得多快:近处看得细的都在谷边,那里点最密。
pub(super) const REACH: f32 = 27.0;
pub(super) const BEND: f32 = 4.6;
/// 山最高到这儿。贴图里的 1 就是它。
pub(super) const TOP: f32 = 4.0;

/// 山从最低听到最高听到频谱的第几个 bin,中间按对数排。
const LOWEST: f32 = 1.5;
const HIGHEST: f32 = 330.0;
/// 这两头落在一行的几成处。
const FIRST: f32 = 0.2;
const LAST: f32 = 0.86;
/// 高频的电平天生低,最高处放大到 1 加这么多倍。
const TILT: f32 = 1.5;
/// 贴着谷的山只许长到往外那些的几成:太阳就在谷的尽头,高了会挡住它。
/// 往外从这儿起放开,到这儿全放开。
const NEAR: f32 = 0.45;
const OPENS: f32 = 1.6;
const OPEN: f32 = 5.0;
/// 与左右邻居匀几遍。
const SOFTENING: usize = 3;

/// 从谷底往外每一点的电平。
pub(super) type Bands = [f32; SIDE];

/// 第 `column` 个点在正中往右多远。与 terrain.wgsl 的 `across` 是同一条式子。
pub(super) fn across(column: usize) -> f32 {
    let last = (COLUMNS - 1) as f32;
    let u = column as f32 / last * 2.0 - 1.0;
    REACH * (BEND * u).sinh() / BEND.sinh()
}

/// 频谱行摊到一侧的山上。长度不足一行是坏载荷,当静音。
pub(super) fn bands(audio: &[u8]) -> Bands {
    let Some(spectrum) = audio.get(..SPECTRUM) else {
        return [0.0; SIDE];
    };
    let mut bands = std::array::from_fn(|i| {
        let out = i as f32 / (SIDE - 1) as f32;
        let pitch = ((out - FIRST) / (LAST - FIRST))
            .clamp(0.0, 1.0);
        let fade = 1.0 - 0.55 * smoothstep(LAST, 1.0, out);
        heard(spectrum, pitch) * (1.0 + TILT * pitch) * fade
    });
    for _ in 0..SOFTENING {
        bands = softened(&bands);
    }
    bands
}

/// 音高 `pitch`(0 最低,1 最高)附近那几个 bin 的加权平均,归一到 0..=1。
fn heard(spectrum: &[u8], pitch: f32) -> f32 {
    let centre = LOWEST * (HIGHEST / LOWEST).powf(pitch);
    let half = (centre * 0.16).max(0.8) + 1.0;
    let from = (centre - half).max(0.0) as usize;
    let to = (centre + half).ceil() as usize;
    let (sum, total) = (from..=to)
        .zip(&spectrum[from..])
        .map(|(bin, level)| {
            let off = (bin as f32 - centre).abs() / half;
            let weight = (1.0 - off).max(0.0);
            (weight * f32::from(*level), weight)
        })
        .fold((0.0, 0.0), |(s, t), (value, weight)| {
            (s + value, t + weight)
        });
    sum / (total * 255.0)
}

fn softened(bands: &Bands) -> Bands {
    std::array::from_fn(|i| {
        let left = bands[i.saturating_sub(1)];
        let right = bands[(i + 1).min(SIDE - 1)];
        (left + 2.0 * bands[i] + right) / 4.0
    })
}

/// 第 `column` 个点有多高。`along` 是这一行在地上的位置:岩石的纹理长在地上,跟着一起滚。
pub(super) fn height(
    bands: &Bands,
    column: usize,
    along: f32,
) -> f32 {
    let x = across(column);
    let wall = smoothstep(0.2, 1.7, x.abs());
    let level = bands[column.abs_diff(SIDE - 1)];
    let loud = level.clamp(0.0, 1.0).powf(1.35);
    let hill = 0.8 + 5.0 * crag(x, along);
    let room = NEAR
        + (1.0 - NEAR) * smoothstep(OPENS, OPEN, x.abs());
    (calm(x, along, wall) + wall * loud * hill * room)
        .clamp(0.0, TOP)
}

/// 没有声音时也留着的缓坡。
fn calm(x: f32, along: f32, wall: f32) -> f32 {
    let bent = 0.9 * (0.37 * along).sin();
    let curl = 1.1 * (0.5 * x + 0.2 * along).sin();
    let roll = 0.5
        + 0.25 * (0.9 * x + 0.55 * along + bent).sin()
        + 0.25 * (0.75 * along - 0.6 * x + curl).sin();
    let drift = (0.19 * along).sin();
    let swell =
        0.5 + 0.5 * (0.31 * x - 0.27 * along + drift).sin();
    roll * (0.24 + 0.5 * wall * swell)
}

/// 岩石:三层由大到小的山脊,小的只长在大的上面,谷里是平的。
fn crag(x: f32, along: f32) -> f32 {
    let warp =
        |shift| 1.1 * (field(x, along, 0.5, shift) - 0.5);
    let (x, along) = (x + warp(50.0), along + warp(90.0));
    let a = ridge(field(x, along, 0.46, 7.0));
    let b = ridge(field(x, along, 1.05, 31.0));
    let c = ridge(field(x, along, 2.1, 11.0));
    a * (0.42 * a + 0.40 * b * b + 0.24 * b * c)
}

/// 噪声走到一半处立起一道脊,脊背是圆的。
fn ridge(noise: f32) -> f32 {
    1.0 - (2.0 * noise - 1.0).hypot(0.14) + 0.02
}

/// 斜着铺的噪声:正着铺,谷底的线会拐出方角。
fn field(x: f32, along: f32, pace: f32, shift: f32) -> f32 {
    noise(
        (x * 0.8 + along * 0.6) * pace + shift,
        (along * 0.8 - x * 0.6) * pace - shift,
    )
}

/// 格点上随机、中间平滑连起来的噪声,`0..1`。
fn noise(x: f32, y: f32) -> f32 {
    let (left, low) = (x.floor(), y.floor());
    let ease =
        |t: f32| t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
    let (u, v) = (ease(x - left), ease(y - low));
    let (i, j) = (left as i32, low as i32);
    let mix = |a: f32, b: f32, t: f32| a + (b - a) * t;
    let line = |j| mix(chance(i, j), chance(i + 1, j), u);
    mix(line(j), line(j + 1), v)
}

/// 每个格点自己的随机数,`0..1`。
fn chance(i: i32, j: i32) -> f32 {
    let mut n = i.cast_unsigned().wrapping_mul(0x27d4_eb2d)
        ^ j.cast_unsigned().wrapping_mul(0x1656_67b1);
    n = (n ^ (n >> 15)).wrapping_mul(0x2c1b_3c6d);
    n = (n ^ (n >> 12)).wrapping_mul(0x297a_2d39);
    ((n ^ (n >> 15)) >> 8) as f32 / 16_777_216.0
}

#[cfg(test)]
mod tests;
