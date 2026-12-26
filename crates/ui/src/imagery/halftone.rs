//! 封面印成的网点:海报右边那一大片圆点,从右往左散开(docs/adr/0044)。
//!
//! 只交出一张白点的蒙版,颜色由界面按 `Theme.page.print` 上,换主题不必重印。
//! 浓度的取法移植自 Twilight Echo 的 `echo_kit.rs`(Apache-2.0,见 NOTICE)。

use slint::{Rgba8Pixel, SharedPixelBuffer};

use super::palette::oklab;

/// 浓度网格的边长。
const GRID: usize = 64;
/// 蒙版上几列、几行点,与每格几个像素。宽高比 2:1,界面按这个比例摆。
const COLUMNS: usize = 60;
const ROWS: usize = 30;
const CELL: usize = 18;
/// 点最大占一格的多少(半径 / 格宽)。相邻两点刚好不粘在一起。
const FULL: f32 = 0.47;
/// 比这还小的点只是灰尘,不印。
const DUST: f32 = 0.05;
/// 从左缘起多宽的一段是散开的:左边一颗都没有,过了这一段才印实。
const SCATTER: f32 = 0.8;

/// 一张封面上各处该印多浓,`0..=1`。
#[derive(Clone)]
pub struct Halftone(Vec<f32>);

impl Halftone {
    /// 尺寸对不上就没有。
    pub fn of(
        rgba: &[u8],
        width: u32,
        height: u32,
    ) -> Option<Self> {
        let (width, height) =
            (width as usize, height as usize);
        if width == 0
            || height == 0
            || rgba.len() < width * height * 4
        {
            return None;
        }
        let at = |step: usize, side: usize| {
            (step * 2 + 1) * side / (GRID * 2)
        };
        let light: Vec<f32> = (0..GRID * GRID)
            .map(|cell| {
                let offset = (at(cell / GRID, height)
                    * width
                    + at(cell % GRID, width))
                    * 4;
                let pixel = &rgba[offset..offset + 4];
                let [l, ..] =
                    oklab([pixel[0], pixel[1], pixel[2]]);
                l as f32 * f32::from(pixel[3]) / 255.0
            })
            .collect();
        Some(Self(levelled(light)))
    }

    /// 印成蒙版。取封面中间偏上的一条:人脸多在那里,而蒙版是横的。
    pub fn print(&self) -> SharedPixelBuffer<Rgba8Pixel> {
        const TOP: f32 = 0.16;
        const BAND: f32 = 0.5;
        let width = COLUMNS * CELL;
        let mut mask = SharedPixelBuffer::new(
            width as u32,
            (ROWS * CELL) as u32,
        );
        let pixels = mask.make_mut_slice();
        for row in 0..ROWS {
            for column in 0..COLUMNS {
                let along =
                    (column as f32 + 0.5) / COLUMNS as f32;
                let down = TOP
                    + BAND * (row as f32 + 0.5)
                        / ROWS as f32;
                let ink =
                    self.at(along, down) * scattered(along);
                // 浓度说的是占多大面积,半径取它的平方根
                let radius = ink.sqrt() * FULL;
                if radius >= DUST {
                    stamp(
                        pixels,
                        width,
                        (column * CELL, row * CELL),
                        radius * CELL as f32,
                    );
                }
            }
        }
        mask
    }

    /// 封面上 `u`、`v`(`0..1`)处的浓度,双线性。
    fn at(&self, u: f32, v: f32) -> f32 {
        let last = (GRID - 1) as f32;
        let place = |t: f32| {
            (t * GRID as f32 - 0.5).clamp(0.0, last)
        };
        let (x, y) = (place(u), place(v));
        let (left, top) = (x as usize, y as usize);
        let (right, bottom) = (
            (left + 1).min(GRID - 1),
            (top + 1).min(GRID - 1),
        );
        let across = |row: usize| {
            let from = self.0[row * GRID + left];
            let to = self.0[row * GRID + right];
            from + (to - from) * x.fract()
        };
        let (from, to) = (across(top), across(bottom));
        from + (to - from) * y.fract()
    }
}

/// 明度拉开成浓度:亮处印点,暗处留底。大半都亮的封面(白底插画)反过来印,
/// 不然印出来是一整块实心,画面反而成了窟窿。
fn levelled(light: Vec<f32>) -> Vec<f32> {
    let mut sorted = light.clone();
    sorted.sort_by(f32::total_cmp);
    let low = sorted[sorted.len() * 4 / 100];
    let high = sorted[sorted.len() * 96 / 100];
    // 几乎一片平的封面印成均匀的中间调,不把噪点拉成满幅
    let middle = f32::midpoint(low, high);
    let reach = ((high - low) / 2.0).max(0.06);
    let ink: Vec<f32> = light
        .iter()
        .map(|l| {
            ((l - middle) / reach / 2.0 + 0.5)
                .clamp(0.0, 1.0)
        })
        .collect();
    let mean = ink.iter().sum::<f32>() / ink.len() as f32;
    if mean > 0.55 {
        return ink.iter().map(|ink| 1.0 - ink).collect();
    }
    ink
}

/// 离左缘 `along`(`0..1`)处还剩几成浓:左边散尽,往右越来越实。
fn scattered(along: f32) -> f32 {
    let t = (along / SCATTER).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// 在左上角为 `corner` 的那一格正中印一颗点,边缘一个像素内过渡。
fn stamp(
    pixels: &mut [Rgba8Pixel],
    width: usize,
    corner: (usize, usize),
    radius: f32,
) {
    let middle = CELL as f32 / 2.0;
    for down in 0..CELL {
        for across in 0..CELL {
            let far = (across as f32 + 0.5 - middle)
                .hypot(down as f32 + 0.5 - middle);
            let cover =
                (radius - far + 0.5).clamp(0.0, 1.0);
            pixels[(corner.1 + down) * width
                + corner.0
                + across] = Rgba8Pixel::new(
                255,
                255,
                255,
                (cover * 255.0).round() as u8,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIDE: u32 = 128;

    /// 每个像素的灰度由 `shade(x, y)` 定,坐标是 `0..1`。
    fn picture(shade: impl Fn(f32, f32) -> u8) -> Halftone {
        let rgba: Vec<u8> = (0..SIDE * SIDE)
            .flat_map(|index| {
                let unit = |i: u32| i as f32 / SIDE as f32;
                let v = shade(
                    unit(index % SIDE),
                    unit(index / SIDE),
                );
                [v, v, v, 255]
            })
            .collect();
        Halftone::of(&rgba, SIDE, SIDE).expect("尺寸对得上")
    }

    /// 蒙版上一块区域(按 `0..1` 给左右、上下)平均有多实。
    fn density(
        halftone: &Halftone,
        x: std::ops::Range<f32>,
        y: std::ops::Range<f32>,
    ) -> f32 {
        let mask = halftone.print();
        let (width, height) =
            (mask.width() as f32, mask.height() as f32);
        let mut sum = 0.0;
        let mut seen = 0.0;
        for (index, pixel) in
            mask.as_slice().iter().enumerate()
        {
            let index = index as u32;
            let at = (
                (index % mask.width()) as f32 / width,
                (index / mask.width()) as f32 / height,
            );
            if x.contains(&at.0) && y.contains(&at.1) {
                sum += f32::from(pixel.a) / 255.0;
                seen += 1.0;
            }
        }
        sum / seen
    }

    /// 左上角一块亮、其余暗:印的是亮的那块。
    #[test]
    fn light_parts_are_printed() {
        let halftone =
            picture(|_, y| if y < 0.4 { 240 } else { 10 });
        assert!(
            density(&halftone, 0.8..1.0, 0.0..0.4) > 0.5
        );
        assert!(
            density(&halftone, 0.8..1.0, 0.6..1.0) < 0.02
        );
    }

    /// 白底上一条暗的:反过来印那条暗的,不印整片白底。
    #[test]
    fn a_mostly_white_cover_prints_its_dark_parts() {
        let halftone =
            picture(|_, y| if y < 0.3 { 10 } else { 250 });
        assert!(
            density(&halftone, 0.8..1.0, 0.0..0.2) > 0.5
        );
        assert!(
            density(&halftone, 0.8..1.0, 0.5..1.0) < 0.02
        );
    }

    /// 从右往左越来越散,最左边一颗都没有。
    #[test]
    fn the_print_scatters_to_the_left() {
        let flat = picture(|_, _| 128);
        let bands =
            [0.0..0.05, 0.2..0.35, 0.45..0.6, 0.85..1.0]
                .map(|x| density(&flat, x, 0.0..1.0));
        assert_eq!(bands[0], 0.0);
        assert!(
            bands.windows(2).all(|pair| pair[0] < pair[1]),
            "{bands:?}"
        );
    }

    #[test]
    fn a_broken_size_has_no_print() {
        assert!(Halftone::of(&[0; 16], 0, 4).is_none());
        assert!(Halftone::of(&[0; 16], 4, 4).is_none());
    }
}
