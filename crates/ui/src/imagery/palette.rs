//! 封面像素 → 至多三个分得开的色相。
//!
//! 只交出色相:明度与彩度由 `tone` 定,封面原本多亮多艳不往外传(docs/adr/0044)。
//! 算法移植自 Twilight Echo 的 `echo_kit.rs`(Apache-2.0,见 NOTICE)。

/// 取样网格的边长。一张封面看 1600 个点就够分出主次,与原图多大无关。
const GRID: usize = 40;
/// 色相直方图的格数,一格 15°。
const BINS: usize = 24;
/// 两个色相至少隔几格(45°)才算两种颜色。
const APART: usize = 3;
/// 彩度低于它的像素当灰的,不投票。
const GREY_CHROMA: f64 = 0.03;
/// 暗于它的像素不投票:看着就是黑的,色相只是噪点。
const NEAR_BLACK: f64 = 0.16;
/// 平均每个像素的票数低于它,整张封面算灰的。
const GREY_COVER: f64 = 0.006;
/// 得票不到第一名这个比例的色相不算数。
const MINOR_SHARE: f64 = 0.12;

/// 一个色相,OkLab 里的角度,`0..360`。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hue(f64);

impl Hue {
    pub fn new(degrees: f64) -> Self {
        Self(degrees.rem_euclid(360.0))
    }

    pub fn degrees(self) -> f64 {
        self.0
    }

    /// 转过一个角度的邻色。
    pub fn turned(self, degrees: f64) -> Self {
        Self::new(self.0 + degrees)
    }

    /// 黄与绿:要亮才好看,配色时明度往上提一档。
    pub fn is_sunny(self) -> bool {
        (70.0..165.0).contains(&self.0)
    }

    /// 这种颜色在暗处该是什么色相。黄直接压深是一片橄榄泥,而画里黄的暗部是棕;
    /// 黄绿的暗部是深绿。别的色相压深了仍是它自己。
    pub fn in_shadow(self) -> Self {
        match self.0 {
            70.0..112.0 => Self(58.0),
            112.0..150.0 => Self(150.0),
            _ => self,
        }
    }
}

/// 直方图的一格:票数,以及按票数加权的 OkLab a、b 之和。
#[derive(Clone, Copy, Default)]
struct Bin {
    votes: f64,
    a: f64,
    b: f64,
}

/// 一张 RGBA 图的色相,最强的在前。灰的、全透明的、尺寸对不上的都是空。
pub fn hues_of(
    rgba: &[u8],
    width: u32,
    height: u32,
) -> Vec<Hue> {
    let (width, height) = (width as usize, height as usize);
    if width == 0
        || height == 0
        || rgba.len() < width * height * 4
    {
        return Vec::new();
    }
    let (bins, seen) = histogram(rgba, width, height);
    let total: f64 = bins.iter().map(|bin| bin.votes).sum();
    if seen == 0 || total < GREY_COVER * f64::from(seen) {
        return Vec::new();
    }
    peaks(&bins)
        .into_iter()
        .map(|peak| hue_around(&bins, peak))
        .collect()
}

/// 按网格取样投票。第二项是数进来的(不透明的)像素数。
fn histogram(
    rgba: &[u8],
    width: usize,
    height: usize,
) -> ([Bin; BINS], u32) {
    let mut bins = [Bin::default(); BINS];
    let mut seen = 0;
    let at = |step: usize, side: usize| {
        (step * 2 + 1) * side / (GRID * 2)
    };
    for row in 0..GRID {
        for column in 0..GRID {
            let offset = (at(row, height) * width
                + at(column, width))
                * 4;
            let pixel = &rgba[offset..offset + 4];
            if pixel[3] < 128 {
                continue;
            }
            seen += 1;
            let [l, a, b] =
                oklab([pixel[0], pixel[1], pixel[2]]);
            let chroma = a.hypot(b);
            if l < NEAR_BLACK || chroma < GREY_CHROMA {
                continue;
            }
            // 越艳、明度越居中的像素越像「这张封面的颜色」
            let votes = chroma * (1.1 - (l - 0.6).abs());
            let degrees =
                Hue::new(b.atan2(a).to_degrees()).degrees();
            let bin = &mut bins[(degrees / 360.0
                * BINS as f64)
                as usize
                % BINS];
            bin.votes += votes;
            bin.a += a * votes;
            bin.b += b * votes;
        }
    }
    (bins, seen)
}

/// 至多三个峰,两两至少隔 [`APART`] 格。
fn peaks(bins: &[Bin; BINS]) -> Vec<usize> {
    // 邻格算一半:一种颜色常常正好跨在两格之间
    let score = |k: usize| {
        let [before, after] = neighbours(k);
        bins[k].votes
            + 0.5 * (bins[before].votes + bins[after].votes)
    };
    let apart = |x: usize, y: usize| {
        let gap = x.abs_diff(y);
        gap.min(BINS - gap) >= APART
    };
    let mut picked: Vec<usize> = Vec::new();
    while picked.len() < 3 {
        let Some(best) = (0..BINS)
            .filter(|k| {
                picked.iter().all(|p| apart(*k, *p))
            })
            .max_by(|x, y| score(*x).total_cmp(&score(*y)))
        else {
            break;
        };
        let floor = picked.first().map_or(0.0, |first| {
            score(*first) * MINOR_SHARE
        });
        if score(best) <= floor {
            break;
        }
        picked.push(best);
    }
    picked
}

/// 峰那一格连同左右两格的加权平均色相。
fn hue_around(bins: &[Bin; BINS], peak: usize) -> Hue {
    let [before, after] = neighbours(peak);
    let (a, b) = [before, peak, after]
        .iter()
        .fold((0.0, 0.0), |(a, b), k| {
            (a + bins[*k].a, b + bins[*k].b)
        });
    Hue::new(b.atan2(a).to_degrees())
}

fn neighbours(bin: usize) -> [usize; 2] {
    [(bin + BINS - 1) % BINS, (bin + 1) % BINS]
}

/// sRGB → OkLab。
pub fn oklab(rgb: [u8; 3]) -> [f64; 3] {
    let [r, g, b] = rgb.map(linear);
    let l = (0.412_221_470_8 * r
        + 0.536_332_536_3 * g
        + 0.051_445_992_9 * b)
        .cbrt();
    let m = (0.211_903_498_2 * r
        + 0.680_699_545_1 * g
        + 0.107_396_956_6 * b)
        .cbrt();
    let s = (0.088_302_461_9 * r
        + 0.281_718_837_6 * g
        + 0.629_978_700_5 * b)
        .cbrt();
    [
        0.210_454_255_3 * l + 0.793_617_785_0 * m
            - 0.004_072_046_8 * s,
        1.977_998_495_1 * l - 2.428_592_205_0 * m
            + 0.450_593_709_9 * s,
        0.025_904_037_1 * l + 0.782_771_766_2 * m
            - 0.808_675_766_0 * s,
    ]
}

/// sRGB 一个通道 → 线性光强 `0..=1`。
pub(super) fn linear(channel: u8) -> f64 {
    let c = f64::from(channel) / 255.0;
    if c <= 0.040_45 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// 合成封面,`palette`、`tone` 与 `cover` 的测试共用。
#[cfg(test)]
pub(super) mod swatches {
    pub const SIDE: u32 = 60;

    /// 竖条纹:每种颜色一样宽。
    pub fn stripes(colors: &[[u8; 4]]) -> Vec<u8> {
        let side = SIDE as usize;
        (0..side * side)
            .flat_map(|i| {
                colors[(i % side) * colors.len() / side]
            })
            .collect()
    }

    pub const GREY: [u8; 4] = [128, 128, 128, 255];
    pub const BLACK: [u8; 4] = [0, 0, 0, 255];
    pub const WHITE: [u8; 4] = [255, 255, 255, 255];
    pub const YELLOW: [u8; 4] = [255, 255, 0, 255];
    pub const NEON_GREEN: [u8; 4] = [0, 255, 0, 255];
    pub const NEON_PINK: [u8; 4] = [255, 0, 255, 255];
    pub const DEEP_BLUE: [u8; 4] = [0, 0, 139, 255];
    pub const RED: [u8; 4] = [255, 0, 0, 255];
    pub const CLEAR: [u8; 4] = [255, 0, 0, 0];
}

#[cfg(test)]
mod tests {
    use super::swatches::*;
    use super::*;

    fn found(colors: &[[u8; 4]]) -> Vec<f64> {
        hues_of(&stripes(colors), SIDE, SIDE)
            .into_iter()
            .map(Hue::degrees)
            .collect()
    }

    /// 找到的正好是这几个角度,次序不论,各差不到一度。
    #[track_caller]
    fn assert_hues(colors: &[[u8; 4]], expected: &[f64]) {
        let mut found = found(colors);
        found.sort_by(f64::total_cmp);
        assert_eq!(
            found.len(),
            expected.len(),
            "{found:?}"
        );
        for (found, expected) in found.iter().zip(expected)
        {
            assert!(
                (found - expected).abs() < 1.0,
                "认成了 {found}°,该是 {expected}°"
            );
        }
    }

    // 期望的角度是这几种颜色在 CSS `oklch()` 里公认的取值。

    #[test]
    fn a_single_colour_is_recognised() {
        assert_hues(&[YELLOW], &[109.8]);
        assert_hues(&[NEON_GREEN], &[142.5]);
        assert_hues(&[NEON_PINK], &[328.4]);
        assert_hues(&[DEEP_BLUE], &[264.1]);
    }

    #[test]
    fn two_and_three_colours_are_told_apart() {
        assert_hues(&[RED, DEEP_BLUE], &[29.2, 264.1]);
        assert_hues(
            &[RED, NEON_GREEN, DEEP_BLUE],
            &[29.2, 142.5, 264.1],
        );
    }

    /// 占得多的排在前面:它决定海报底。
    #[test]
    fn the_dominant_hue_comes_first() {
        let hues = found(&[RED, NEON_PINK, NEON_PINK]);
        assert!((hues[0] - 328.4).abs() < 1.0, "{hues:?}");
    }

    #[test]
    fn a_cover_without_colour_has_no_hue() {
        for color in [GREY, BLACK, WHITE, CLEAR] {
            assert!(
                found(&[color]).is_empty(),
                "{color:?}"
            );
        }
        assert!(found(&[BLACK, GREY, WHITE]).is_empty());
    }

    /// 像素数与宽高对不上时当没有颜色,不越界。
    #[test]
    fn a_truncated_buffer_has_no_hue() {
        assert!(
            hues_of(&[255, 0, 0, 255], 2, 2).is_empty()
        );
        assert!(hues_of(&[], 0, 0).is_empty());
    }

    /// 比取样网格还小的图照样认得出来。
    #[test]
    fn a_single_pixel_cover_works() {
        assert_eq!(hues_of(&RED, 1, 1).len(), 1);
    }
}
