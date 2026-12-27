//! 布景的备料:一张封面加一张远近图,做成前后两层。前面一层照原图,断开的边标出来;
//! 后面一层把前景挖掉,从四周补上颜色。纯函数,一张几百毫秒,在后台线程上做(见 `workshop`)。

use bevy::math::Vec2;

use super::blocked::Blocked;
use crate::seam::{CoverUpdate, is_whole};

/// 两层的边长。远近图放大到这么大再抠边。
const SIDE: usize = 1036;

/// 四周这么宽(占边长的几成)以内比最远处近不少的,算前景,从后面那层挖掉。
const REACH: f32 = 0.066;
/// 前景的轮廓有这么多是真的断边,才算分得出远近。
const OUTLINED: f32 = 0.45;
/// 远近分成几档来找分界。
const BINS: usize = 64;

/// 一张图的像素,逐行紧排。
pub(super) struct Picture {
    pub size: (u32, u32),
    pub bytes: Vec<u8>,
}

/// 界面送来的封面换成什么:`None` 是不换,坏尺寸、边长超过显卡上限 `limit` 的当没来过;
/// `Some(None)` 是没有封面了。
pub(super) fn incoming(
    cover: CoverUpdate<'_>,
    limit: u32,
) -> Option<Option<Picture>> {
    match cover {
        CoverUpdate::Unchanged => None,
        CoverUpdate::Clear => Some(None),
        CoverUpdate::Show(width, height, rgba) => {
            let usable = is_whole(width, height, rgba)
                && width.max(height) <= limit;
            usable.then(|| {
                Some(Picture {
                    size: (width, height),
                    bytes: rgba.to_vec(),
                })
            })
        }
    }
}

/// 备好的两层与量出来的几样。
pub(super) struct Layers {
    pub side: u32,
    /// RGB 是补好的背景,A 是这里本来就是背景、照原图画。
    pub back: Vec<u8>,
    /// R 是前面一层的远近,G 是离断边多近,B 是后面一层的远近。
    pub depth: Vec<u8>,
    pub facts: Facts,
}

/// 镜头与字要知道的。
#[derive(Clone, Debug)]
pub(super) struct Facts {
    /// 前景与背景的分界,0 最远、1 最近。
    pub line: f32,
    /// 分得出远近。纯图案的封面只有一片缓坡,字插不进去。
    pub solid: bool,
    /// 前景的中间在封面的哪儿:-1..1,y 朝上。
    pub focus: Vec2,
    /// 背景平均多亮。
    pub bright: f32,
    pub blocked: Blocked,
}

/// `cover` 是 RGBA8,`depth` 单通道、255 最近,都已经核过大小。
pub(super) fn prepared(
    cover: &Picture,
    depth: &Picture,
) -> Layers {
    let paint = stretched::<4>(cover, SIDE);
    let deep: Vec<f32> = stretched::<1>(depth, SIDE)
        .into_iter()
        .map(|[near]| near / 255.0)
        .collect();
    layers(&paint, &deep, SIDE)
}

/// `paint` 是 0..=255 的 RGBA,`raw` 是 0..=1 的远近,都是 `n`×`n`。
fn layers(
    paint: &[[f32; 4]],
    raw: &[f32],
    n: usize,
) -> Layers {
    let part = |of: f32| (n as f32 * of).round() as usize;
    let light: Vec<f32> = paint.iter().map(luma).collect();
    let (deep, edge) = snapped(
        &guided(raw, &light, n, part(1.0 / 200.0), 0.006),
        n,
        part(1.0 / 130.0),
    );
    let kept = background(&deep, n, part);
    let whole: Vec<[f32; 4]> = paint
        .iter()
        .zip(&deep)
        .map(|([r, g, b, _], deep)| [*r, *g, *b, *deep])
        .collect();
    let behind = filled(&whole, &kept, n);

    let back = behind
        .iter()
        .zip(&kept)
        .flat_map(|([r, g, b, _], kept)| {
            [*r, *g, *b, kept * 255.0].map(|v| v as u8)
        })
        .collect();
    let depth = deep
        .iter()
        .zip(&edge)
        .zip(&behind)
        .flat_map(|((deep, edge), [.., far])| {
            [*deep, *edge, far.min(*deep), 1.0]
                .map(|v| (v * 255.0) as u8)
        })
        .collect();
    Layers {
        side: n as u32,
        back,
        depth,
        facts: facts(&light, &deep, &edge, n),
    }
}

fn luma([r, g, b, _]: &[f32; 4]) -> f32 {
    (r * 0.3 + g * 0.59 + b * 0.11) / 255.0
}

/// 哪些地方是背景:1 是,0 是要挖掉的。前景外面再让开一圈,免得颜色沾上它的边。
fn background(
    deep: &[f32],
    n: usize,
    part: impl Fn(f32) -> usize,
) -> Vec<f32> {
    let floor = sliding_min(deep, n, part(REACH));
    let open: Vec<f32> = deep
        .iter()
        .zip(&floor)
        .map(|(deep, floor)| flag(deep - floor < 0.12))
        .collect();
    let clear = sliding_min(&open, n, part(1.0 / 150.0));
    boxed(&clear, n, 1)
        .into_iter()
        .map(|share| flag(share > 0.99))
        .collect()
}

fn flag(on: bool) -> f32 {
    if on { 1.0 } else { 0.0 }
}

fn facts(
    light: &[f32],
    deep: &[f32],
    edge: &[f32],
    n: usize,
) -> Facts {
    let line = divide(deep);
    // 百万个数累加,f32 不够细。
    let (mut across, mut down) = (0.0_f64, 0.0_f64);
    let mut weight = 0.0_f64;
    let mut bright = 0.0_f64;
    let mut far = 0_u32;
    for (i, (deep, light)) in
        deep.iter().zip(light).enumerate()
    {
        let near = f64::from((deep - line).max(0.0));
        across += near * (i % n) as f64;
        down += near * (i / n) as f64;
        weight += near;
        if *deep < line {
            bright += f64::from(*light);
            far += 1;
        }
    }
    Facts {
        line,
        solid: outlined(deep, edge, line, n) > OUTLINED,
        focus: if weight > 0.0 {
            let at = |sum: f64| {
                (sum / weight / n as f64 * 2.0 - 1.0) as f32
            };
            Vec2::new(at(across), -at(down))
        } else {
            Vec2::ZERO
        },
        bright: if far > 0 {
            (bright / f64::from(far)) as f32
        } else {
            0.5
        },
        blocked: Blocked::of(deep, n, line),
    }
}

// ── 取样 ──────────────────────────────────────────────────────────────

/// 拉伸成 `n`×`n`,双线性。
fn stretched<const K: usize>(
    picture: &Picture,
    n: usize,
) -> Vec<[f32; K]> {
    let (width, height) =
        (picture.size.0 as usize, picture.size.1 as usize);
    let pixels = picture.bytes.as_chunks::<K>().0;
    (0..n * n)
        .map(|i| {
            blended(
                |x, y| pixels[y * width + x].map(f32::from),
                (width, height),
                [i % n, i / n],
                n,
            )
        })
        .collect()
}

/// 一张 `size` 大的图拉到 `n`×`n` 之后,第 `cell` 格是什么颜色。
fn blended<const K: usize>(
    at: impl Fn(usize, usize) -> [f32; K],
    size: (usize, usize),
    cell: [usize; 2],
    n: usize,
) -> [f32; K] {
    let along = |cell: usize, side: usize| {
        let x = (cell as f32 + 0.5) * side as f32
            / n as f32
            - 0.5;
        let x = x.clamp(0.0, (side - 1) as f32);
        let low = x as usize;
        (low, (low + 1).min(side - 1), x - low as f32)
    };
    let (x0, x1, u) = along(cell[0], size.0);
    let (y0, y1, v) = along(cell[1], size.1);
    let top = mixed(at(x0, y0), at(x1, y0), u);
    let bottom = mixed(at(x0, y1), at(x1, y1), u);
    mixed(top, bottom, v)
}

fn mixed<const K: usize>(
    a: [f32; K],
    b: [f32; K],
    part: f32,
) -> [f32; K] {
    std::array::from_fn(|k| a[k] + (b[k] - a[k]) * part)
}

// ── 横竖各一遍的几样 ──────────────────────────────────────────────────

/// 对每一行做一遍、结果转置着写,做两遍:横竖各一遍,方向也转了回来。
fn both_ways(
    grid: &[f32],
    n: usize,
    mut pass: impl FnMut(&[f32], &mut [f32]),
) -> Vec<f32> {
    let mut grid = grid.to_vec();
    let mut done = vec![0.0; n];
    for _ in 0..2 {
        let mut turned = vec![0.0; n * n];
        for (y, row) in grid.chunks_exact(n).enumerate() {
            pass(row, &mut done);
            for (x, value) in done.iter().enumerate() {
                turned[x * n + y] = *value;
            }
        }
        grid = turned;
    }
    grid
}

/// 每个点周围 `radius` 以内的最小值。每遍每点只比三次,与 `radius` 无关:每 `size` 个一组,
/// 从组头往后、从组尾往前各攒一遍最小值,任何一段窗口都是两截攒好的拼起来。
fn sliding_min(
    grid: &[f32],
    n: usize,
    radius: usize,
) -> Vec<f32> {
    let size = 2 * radius + 1;
    let mut line = vec![f32::INFINITY; n + 2 * radius];
    let mut fore = line.clone();
    let mut aft = line.clone();
    both_ways(grid, n, |row, done| {
        line[radius..radius + n].copy_from_slice(row);
        let mut least = f32::INFINITY;
        for (j, (fore, value)) in
            fore.iter_mut().zip(&line).enumerate()
        {
            let head = j.is_multiple_of(size);
            least = if head {
                *value
            } else {
                least.min(*value)
            };
            *fore = least;
        }
        least = f32::INFINITY;
        for (j, (aft, value)) in
            aft.iter_mut().zip(&line).enumerate().rev()
        {
            let tail = (j + 1).is_multiple_of(size);
            least = if tail {
                *value
            } else {
                least.min(*value)
            };
            *aft = least;
        }
        let ends = aft.iter().zip(&fore[size - 1..]);
        for (done, (aft, fore)) in done.iter_mut().zip(ends)
        {
            *done = aft.min(*fore);
        }
    })
}

fn sliding_max(
    grid: &[f32],
    n: usize,
    radius: usize,
) -> Vec<f32> {
    let flipped: Vec<f32> =
        grid.iter().map(|v| -v).collect();
    let mut least = sliding_min(&flipped, n, radius);
    for value in &mut least {
        *value = -*value;
    }
    least
}

/// 每个点周围 `radius` 以内的平均,出了边的不算。
fn boxed(
    grid: &[f32],
    n: usize,
    radius: usize,
) -> Vec<f32> {
    both_ways(grid, n, |row, done| {
        let ahead = &row[..radius.min(n)];
        let mut sum: f64 =
            ahead.iter().copied().map(f64::from).sum();
        let mut count = ahead.len();
        for (j, done) in done.iter_mut().enumerate() {
            if let Some(next) = row.get(j + radius) {
                sum += f64::from(*next);
                count += 1;
            }
            if let Some(gone) = j.checked_sub(radius + 1) {
                sum -= f64::from(row[gone]);
                count -= 1;
            }
            *done = (sum / count as f64) as f32;
        }
    })
}

// ── 抠边 ──────────────────────────────────────────────────────────────

/// 远近的边照着原图的边挪正(导向滤波,He 等 2010)。
fn guided(
    deep: &[f32],
    light: &[f32],
    n: usize,
    radius: usize,
    eps: f32,
) -> Vec<f32> {
    let mean_of = |a: &[f32], b: &[f32]| {
        let product: Vec<f32> =
            a.iter().zip(b).map(|(a, b)| a * b).collect();
        boxed(&product, n, radius)
    };
    let mean_light = boxed(light, n, radius);
    let mean_deep = boxed(deep, n, radius);
    let both = mean_of(light, deep);
    let square = mean_of(light, light);
    let (slope, base): (Vec<f32>, Vec<f32>) = (0..n * n)
        .map(|i| {
            let (l, d) = (mean_light[i], mean_deep[i]);
            let slope = (both[i] - l * d)
                / (square[i] - l * l + eps);
            (slope, d - slope * l)
        })
        .unzip();
    let slope = boxed(&slope, n, radius);
    let base = boxed(&base, n, radius);
    light
        .iter()
        .zip(slope.iter().zip(&base))
        .map(|(light, (slope, base))| {
            (slope * light + base).clamp(0.0, 1.0)
        })
        .collect()
}

/// 模型给的边是一段缓坡,照着摆前景会拖出一条斜面。落在坡上的点归到近的或远的那一头;
/// 交回归好的远近,与每个点离断边有多近。
fn snapped(
    deep: &[f32],
    n: usize,
    radius: usize,
) -> (Vec<f32>, Vec<f32>) {
    let low =
        boxed(&sliding_min(deep, n, radius), n, radius / 2);
    let high =
        boxed(&sliding_max(deep, n, radius), n, radius / 2);
    deep.iter()
        .zip(low.iter().zip(&high))
        .map(|(deep, (low, high))| {
            sided(*deep, *low, *high)
        })
        .unzip()
}

/// 一个点归到哪一头,与它离断边有多近。`low`、`high` 是周围最远与最近的。
fn sided(deep: f32, low: f32, high: f32) -> (f32, f32) {
    let range = high - low;
    let jump = ((range - 0.07) / 0.06).clamp(0.0, 1.0);
    if jump <= 0.0 {
        return (deep, 0.0);
    }
    let t = ((deep - low) / range).clamp(0.0, 1.0);
    let edge = jump
        * (1.6 - (t - 0.5).abs() * 5.5).clamp(0.0, 1.0);
    let side = ((t - 0.5) * 5.0 + 0.5).clamp(0.0, 1.0);
    (deep + (low + range * side - deep) * jump, edge)
}

/// 由粗到细补洞:`weight` 不满 1 的地方用下一级更糊的颜色。
fn filled(
    paint: &[[f32; 4]],
    weight: &[f32],
    n: usize,
) -> Vec<[f32; 4]> {
    let m = n.div_ceil(2);
    let (small, held) = halved(paint, weight, n, m);
    let coarse = if m > 1 {
        filled(&small, &held, m)
    } else {
        small
    };
    paint
        .iter()
        .zip(weight)
        .enumerate()
        .map(|(i, (own, weight))| {
            if *weight >= 1.0 {
                return *own;
            }
            let soft = blended(
                |x, y| coarse[y * m + x],
                (m, m),
                [i % n, i / n],
                n,
            );
            mixed(soft, *own, *weight)
        })
        .collect()
}

/// 缩小一半,只取有颜色的那些平均。
fn halved(
    paint: &[[f32; 4]],
    weight: &[f32],
    n: usize,
    m: usize,
) -> (Vec<[f32; 4]>, Vec<f32>) {
    let mut small = vec![[0.0; 4]; m * m];
    let mut held = vec![0.0; m * m];
    for (i, (own, weight)) in
        paint.iter().zip(weight).enumerate()
    {
        let at = (i / n / 2) * m + (i % n) / 2;
        held[at] += weight;
        for (sum, own) in small[at].iter_mut().zip(own) {
            *sum += own * weight;
        }
    }
    for (sum, held) in small.iter_mut().zip(&mut held) {
        if *held > 0.0 {
            *sum = sum.map(|v| v / *held);
        }
        *held = held.min(1.0);
    }
    (small, held)
}

// ── 量 ────────────────────────────────────────────────────────────────

/// 远近各半最分得开的那条线(大津法)。
fn divide(deep: &[f32]) -> f32 {
    let mut bins = [0.0_f64; BINS];
    for deep in deep {
        let bin = (deep * BINS as f32) as usize;
        bins[bin.min(BINS - 1)] += 1.0;
    }
    let total = deep.len() as f64;
    let sum: f64 = bins.iter().zip(0..).map(moment).sum();
    let (mut left, mut left_sum) = (0.0, 0.0);
    let (mut best, mut at) = (0.0, BINS / 2);
    for (i, bin) in bins.iter().enumerate().take(BINS - 1) {
        left += bin;
        left_sum += bin * i as f64;
        if left <= 0.0 || left >= total {
            continue;
        }
        let gap = left_sum / left
            - (sum - left_sum) / (total - left);
        let between = (left / total)
            * (1.0 - left / total)
            * gap
            * gap;
        if between > best {
            (best, at) = (between, i + 1);
        }
    }
    at as f32 / BINS as f32
}

fn moment((count, bin): (&f64, u32)) -> f64 {
    count * f64::from(bin)
}

/// 前景的轮廓有几成是真的断边。纯图案的封面只有一片缓坡,这里接近 0。
fn outlined(
    deep: &[f32],
    edge: &[f32],
    line: f32,
    n: usize,
) -> f32 {
    let (mut along, mut cut) = (0_u32, 0_u32);
    for i in 0..n * n.saturating_sub(1) {
        if i % n + 1 == n {
            continue;
        }
        let trio = [i, i + 1, i + n];
        let [here, right, below] =
            trio.map(|at| deep[at] > line);
        if here == right && here == below {
            continue;
        }
        along += 1;
        if trio.iter().any(|at| edge[*at] > 0.4) {
            cut += 1;
        }
    }
    if along > 0 {
        cut as f32 / along as f32
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests;
