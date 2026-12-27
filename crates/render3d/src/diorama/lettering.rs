//! 一句字备好之后的样子:浓度图四周留一圈空,量出原文占多大。

use bevy::math::{Rect, UVec2, Vec2};
use slint::wgpu_29::wgpu;

use super::staging::Block;
use crate::canvas::Gpu;
use crate::lyric::type_setting::{Setting, TypeSpec};
use crate::seam::Verse;

/// 浓度过了它才算有墨。
const INKED: u8 = 110;

/// 没排版时估一个字多宽,按字号算:东亚的字,与其余的。
const WIDE: f32 = 1.0;
const NARROW: f32 = 0.55;
/// 第二行起每行多高,一行里墨占多高,按原文字号;译文连同上面的空多高,按译文字号。
const LEADING: f32 = 1.3;
const INK_TALL: f32 = 0.9;
const GLOSS_TALL: f32 = 2.0;

pub(super) struct Line {
    pub ink: wgpu::TextureView,
    pub sheet: Sheet,
}

/// 都是图里的像素。
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Sheet {
    pub size: Vec2,
    /// 原文墨迹的包围盒。
    pub words: Rect,
    /// 原文字号。
    pub em: f32,
    /// 字外面留了多宽的空。
    pub margin: f32,
}

impl Line {
    pub(super) fn new(
        gpu: &Gpu,
        setting: &Setting,
        spec: TypeSpec,
    ) -> Self {
        // 字的影子糊开之后比字大,图不留空会在边上切断。
        let widest = setting.width.max(setting.height);
        let spare = gpu.limit().saturating_sub(widest) / 2;
        let margin =
            (spec.size_px.ceil() as u32).min(spare);
        let (size, mask) = padded(setting, margin);
        Self {
            ink: gpu.upload_mipped(
                "diorama ink",
                size.into(),
                wgpu::TextureFormat::Rg8Unorm,
                &mask,
            ),
            sheet: Sheet {
                size: size.as_vec2(),
                words: words(setting, margin),
                em: spec.size_px,
                margin: margin as f32,
            },
        }
    }
}

impl Sheet {
    /// 在高 `tall` 像素的窗口里占多大。
    pub(super) fn block(&self, tall: f32) -> Block {
        let under = self.size.y - self.margin;
        Block {
            half: self.words.size() / tall,
            low: (under - self.words.max.y).max(0.0) * 2.0
                / tall,
        }
    }
}

/// 四周各留 `margin` 像素的空。
fn padded(
    setting: &Setting,
    margin: u32,
) -> (UVec2, Vec<u8>) {
    let size = UVec2::new(setting.width, setting.height)
        + 2 * margin;
    let mut mask =
        vec![0; size.x as usize * size.y as usize * 2];
    let rows = mask
        .chunks_exact_mut(size.x as usize * 2)
        .skip(margin as usize);
    let left = margin as usize * 2;
    let wide = setting.width as usize * 2;
    for (to, from) in
        rows.zip(setting.mask.chunks_exact(wide))
    {
        to[left..left + wide].copy_from_slice(from);
    }
    (size, mask)
}

/// 原文墨迹的包围盒。没有墨就当整张都是。
fn words(setting: &Setting, margin: u32) -> Rect {
    let wide = setting.width as usize;
    let mut low = [usize::MAX; 2];
    let mut high = [0; 2];
    for (y, row) in
        setting.mask.chunks_exact(wide * 2).enumerate()
    {
        let inked = |pixel: &[u8; 2]| pixel[0] > INKED;
        let pixels = row.as_chunks::<2>().0;
        let Some(left) = pixels.iter().position(inked)
        else {
            continue;
        };
        let right =
            pixels.iter().rposition(inked).unwrap_or(left);
        low = [low[0].min(left), low[1].min(y)];
        high = [high[0].max(right + 1), y + 1];
    }
    if high == [0; 2] {
        low = [0; 2];
        high = [wide, setting.height as usize];
    }
    let corner = |at: [usize; 2]| {
        Vec2::new(at[0] as f32, at[1] as f32)
            + margin as f32
    };
    Rect::from_corners(corner(low), corner(high))
}

/// 没排版之前估一句占多大。排整首歌太贵,而给一句挑地方要知道它前面几句大概站在哪。
pub(super) fn guess(
    verse: &Verse,
    spec: TypeSpec,
    tall: f32,
) -> Block {
    let em = spec.size_px;
    let letters: f32 = verse
        .text
        .trim()
        .chars()
        .map(|c| if c < '\u{2E80}' { NARROW } else { WIDE })
        .sum();
    let along = letters * em;
    let rows =
        if along > spec.width_px { 2.0 } else { 1.0 };
    let gloss = if verse.gloss.is_some() {
        spec.gloss_px * GLOSS_TALL
    } else {
        0.0
    };
    Block {
        half: Vec2::new(
            (along / rows).min(spec.width_px),
            ((rows - 1.0) * LEADING + INK_TALL) * em,
        ) / tall,
        low: gloss * 2.0 / tall,
    }
}

#[cfg(test)]
mod tests;
