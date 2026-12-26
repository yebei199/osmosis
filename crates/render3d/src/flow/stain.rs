//! 从封面像素取流动背景的颜色:五个 OkLab 锚色
//! (四块色斑各一个,最后一个是暗部)与封面自己的明暗范围。
//!
//! 移植自 Twilight Echo 的 `fluid_backdrop.rs`
//! (Apache-2.0,见 NOTICE),只要深色档。逐像素的调色
//! 在 `flow.wgsl` 的 `mastered` 里做。

use std::f32::consts::{PI, TAU};

use bevy::color::{Oklaba, Srgba};

/// 明度下限、上限,浓色可以比上限再亮多少。
/// 字是白的,压在上面。
pub(crate) const MIN_LIGHTNESS: f32 = 0.135;
pub(crate) const MAX_LIGHTNESS: f32 = 0.465;
pub(crate) const RICH_EXTRA: f32 = 0.095;

/// 每边取多少个样。
const GRID: u32 = 64;
const HUE_BINS: usize = 18;
const TONE_BINS: usize = 32;
/// 彩度到这儿才算有颜色。
const COLORED: f32 = 0.032;
/// 有颜色的样本占到这么多,封面才算彩色的。
const COLORED_SHARE: f32 = 0.032;
/// 封面太少可量时的明暗范围。
const DEFAULT_SPAN: [f32; 2] = [0.14, 0.86];

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Stain {
    pub anchors: [Oklaba; 5],
    /// 封面暗部与亮部的明度(p12、p88)。
    pub span: [f32; 2],
}

/// 一个色相桶里颜色的加权和。
#[derive(Clone, Copy, Default)]
struct Bucket {
    l: f32,
    a: f32,
    b: f32,
    weight: f32,
    mass: f32,
}

#[derive(Clone, Copy)]
struct Cluster {
    lab: Oklaba,
    /// 在封面上占多大分量。
    mass: f32,
}

/// 扫一遍封面攒下的统计。
#[derive(Default)]
struct Survey {
    opaque: u32,
    colored: u32,
    hues: [Bucket; HUE_BINS],
    tones: [u32; TONE_BINS],
    toned: u32,
    a: f32,
    b: f32,
}

impl Stain {
    /// 没有封面时的中性深灰。
    pub(crate) fn neutral() -> Self {
        Self {
            anchors: grays(0.0, 0.0),
            span: DEFAULT_SPAN,
        }
    }

    /// `rgba` 逐行紧排。尺寸对不上或整张透明是 `None`。
    pub(crate) fn read(
        width: u32,
        height: u32,
        rgba: &[u8],
    ) -> Option<Self> {
        let bytes = (width as usize)
            .checked_mul(height as usize)?
            .checked_mul(4)?;
        if bytes == 0 || rgba.len() != bytes {
            return None;
        }
        let survey = Survey::of(width, height, rgba);
        if survey.opaque == 0 {
            return None;
        }
        let colored = survey.colored as f32
            >= survey.opaque as f32 * COLORED_SHARE;
        let span = survey.span();
        let picked = if colored {
            pick(survey.clusters())
        } else {
            Vec::new()
        };
        let anchors = if picked.is_empty() {
            let count = survey.opaque as f32;
            let (a, b) =
                (survey.a / count, survey.b / count);
            let chroma = a.hypot(b);
            let scale =
                (COLORED / chroma.max(COLORED)).min(1.0);
            grays(a * scale, b * scale)
        } else {
            tinted(&picked, span)
        };
        Some(Self { anchors, span })
    }
}

impl Survey {
    fn of(width: u32, height: u32, rgba: &[u8]) -> Self {
        let mut survey = Self::default();
        // 取每格中心的那个像素。
        let at = |i: u32, side: u32| {
            ((u64::from(i) * 2 + 1) * u64::from(side)
                / u64::from(GRID * 2)) as usize
        };
        for y in 0..GRID {
            for x in 0..GRID {
                let p = (at(y, height) * width as usize
                    + at(x, width))
                    * 4;
                survey.add(&rgba[p..p + 4]);
            }
        }
        survey
    }

    fn add(&mut self, pixel: &[u8]) {
        let alpha = f32::from(pixel[3]) / 255.0;
        if alpha < 0.4 {
            return;
        }
        let lab = Oklaba::from(Srgba::rgb_u8(
            pixel[0], pixel[1], pixel[2],
        ));
        let l = lab.lightness;
        let chroma = lab.a.hypot(lab.b);
        self.opaque += 1;
        self.a += lab.a;
        self.b += lab.b;

        // 白底高光与纯黑边不代表封面的明暗。
        let glare = chroma < 0.072 && l > 0.82;
        let dead = chroma < 0.022 && l < 0.055;
        if !glare && !dead {
            let bin = (l * TONE_BINS as f32) as usize;
            self.tones[bin.min(TONE_BINS - 1)] += 1;
            self.toned += 1;
        }

        if chroma < COLORED
            || !(0.06..=0.93).contains(&l)
            || glare
        {
            return;
        }
        self.colored += 1;
        let turn = (lab.b.atan2(lab.a) + PI) / TAU;
        let bin = (turn * HUE_BINS as f32) as usize;
        let bucket = &mut self.hues[bin % HUE_BINS];
        let weight = chroma.powf(2.1)
            * (0.35
                + 0.65 * (l.clamp(0.08, 0.9) * PI).sin())
            * (1.0 - smoothstep(0.8, 0.93, l))
            * alpha;
        bucket.l += l * weight;
        bucket.a += lab.a * weight;
        bucket.b += lab.b * weight;
        bucket.weight += weight;
        bucket.mass += chroma.powf(1.25)
            * (1.0 - 0.65 * smoothstep(0.8, 0.94, l))
            * alpha;
    }

    fn span(&self) -> [f32; 2] {
        if self.toned < 16 {
            return DEFAULT_SPAN;
        }
        // 累计份额第一次到 `share` 的那一档。
        let bin_at = |share: f32| {
            let mut seen = 0u32;
            self.tones
                .iter()
                .position(|count| {
                    seen += count;
                    seen as f32 >= self.toned as f32 * share
                })
                .unwrap_or(TONE_BINS - 1)
        };
        let low = bin_at(0.12) as f32 / TONE_BINS as f32;
        let high =
            (bin_at(0.88) + 1) as f32 / TONE_BINS as f32;
        if high - low >= 0.22 {
            return [low, high];
        }
        // 明暗太挤的封面撑开一些,免得放大噪点。
        let mid = (low + high) * 0.5;
        let low = (mid - 0.14).clamp(0.04, 0.72);
        [low, (mid + 0.14).clamp(low + 0.2, 0.96)]
    }

    /// 各色相的代表色,分量大的在前。
    fn clusters(&self) -> Vec<Cluster> {
        let mut clusters: Vec<_> = self
            .hues
            .iter()
            .filter(|bucket| bucket.weight > 1e-5)
            .map(|bucket| Cluster {
                lab: Oklaba::lab(
                    bucket.l / bucket.weight,
                    bucket.a / bucket.weight,
                    bucket.b / bucket.weight,
                ),
                mass: bucket.mass,
            })
            .collect();
        clusters.sort_by(|u, v| v.mass.total_cmp(&u.mass));
        clusters
    }
}

/// 挑至多四个:分量要大,彼此也要拉得开。
fn pick(mut rest: Vec<Cluster>) -> Vec<Cluster> {
    let mut picked = Vec::with_capacity(4);
    if rest.is_empty() {
        return picked;
    }
    picked.push(rest.remove(0));
    while picked.len() < 4 {
        let score = |c: &Cluster| {
            let nearest = picked
                .iter()
                .map(|p: &Cluster| apart(c.lab, p.lab))
                .fold(f32::INFINITY, f32::min);
            c.mass.powf(0.52) * (0.04 + nearest.powf(1.45))
        };
        let Some(best) =
            (0..rest.len()).max_by(|&i, &j| {
                score(&rest[i]).total_cmp(&score(&rest[j]))
            })
        else {
            break;
        };
        picked.push(rest.remove(best));
    }
    picked
}

/// 两色差多远,明度的分量轻一些。
fn apart(u: Oklaba, v: Oklaba) -> f32 {
    let l = (u.lightness - v.lightness) * 0.65;
    let a = u.a - v.a;
    let b = u.b - v.b;
    (l * l + a * a + b * b).sqrt()
}

/// 彩色封面的锚色。`picked` 非空。
fn tinted(
    picked: &[Cluster],
    [low, high]: [f32; 2],
) -> [Oklaba; 5] {
    let anchor = |i: usize| {
        let lab = picked[i % picked.len()].lab;
        let rich = enriched(lab);
        let t = smoothstep(low, high, lab.lightness) * 0.65
            + smoothstep(0.06, 0.92, lab.lightness) * 0.35;
        // 四块错开一点明度,同色的两块才分得出来。
        let stagger = [0.03, 0.055, -0.04, 0.01][i] * 0.85;
        let most = brightest(rich.a.hypot(rich.b));
        let l = (0.23 + (most - 0.23) * t + stagger)
            .clamp(0.19, most);
        Oklaba::lab(l, rich.a, rich.b)
    };
    let mut anchors = [
        anchor(0),
        anchor(1),
        anchor(2),
        anchor(3),
        shadow(picked),
    ];
    // 只有一个色相:在它两边派生邻色。
    if picked.len() == 1 {
        let main = anchors[0];
        let l = main.lightness;
        let chroma = main.a.hypot(main.b);
        let hue = main.b.atan2(main.a);
        let near = |l, turn: f32, share: f32| {
            polar(l, hue + turn, chroma * share)
        };
        anchors[1] =
            near((l + 0.06).clamp(0.19, 0.53), 0.32, 0.94);
        anchors[2] =
            near((l - 0.07).clamp(0.16, 0.49), -0.28, 0.90);
        anchors[3] =
            near((l + 0.02).clamp(0.19, 0.49), 0.16, 1.0);
    }
    anchors
}

/// 暗部取最暗那一色的色相,偏蓝的优先。
fn shadow(picked: &[Cluster]) -> Oklaba {
    let dim = |c: &&Cluster| {
        c.lab.lightness
            - if c.lab.b < 0.0 { 0.08 } else { 0.0 }
    };
    let darkest = picked
        .iter()
        .min_by(|u, v| dim(u).total_cmp(&dim(v)))
        .map_or(Oklaba::lab(0.0, 0.0, 0.0), |c| c.lab);
    polar(
        0.14,
        darkest.b.atan2(darkest.a),
        (darkest.a.hypot(darkest.b) * 1.15)
            .clamp(0.065, 0.145),
    )
}

/// 灰封面与无封面:只分明度,带一点原来的偏色。
fn grays(a: f32, b: f32) -> [Oklaba; 5] {
    [0.34, 0.29, 0.22, 0.31, 0.14]
        .map(|l| Oklaba::lab(l, a, b))
}

/// 把彩度往浓里推,有个顶。
fn enriched(lab: Oklaba) -> Oklaba {
    let chroma = lab.a.hypot(lab.b);
    if chroma <= 1e-5 {
        return lab;
    }
    let raw = chroma * 1.56
        + 0.042 * smoothstep(0.014, 0.075, chroma);
    let target = (0.305 * (raw / 0.305).tanh()).max(0.11);
    let scale = target / chroma;
    Oklaba::lab(lab.lightness, lab.a * scale, lab.b * scale)
}

/// 这个彩度的颜色最亮到哪。
fn brightest(chroma: f32) -> f32 {
    MAX_LIGHTNESS
        + RICH_EXTRA * smoothstep(0.045, 0.155, chroma)
}

fn polar(l: f32, hue: f32, chroma: f32) -> Oklaba {
    Oklaba::lab(l, hue.cos() * chroma, hue.sin() * chroma)
}

fn smoothstep(from: f32, to: f32, x: f32) -> f32 {
    let t = ((x - from) / (to - from).max(1e-6))
        .clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[cfg(test)]
mod tests;
