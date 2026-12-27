//! 模型的输出到远近图:拉满 0 到 255,编成灰度 PNG。

use std::io::Cursor;

use image::{GrayImage, ImageFormat};

use crate::picture::SIDE;

/// 最远的拉到 0,最近的拉到 255。处处一样远就全是 0。
///
/// 有一个不是数就整张不要:那是模型算坏了,存下来就一直错下去。
fn stretch(depths: &[f32]) -> Option<Vec<u8>> {
    if !depths.iter().all(|v| v.is_finite()) {
        return None;
    }
    let far =
        depths.iter().copied().fold(f32::MAX, f32::min);
    let near =
        depths.iter().copied().fold(f32::MIN, f32::max);
    let span = if near > far { near - far } else { 1.0 };
    Some(
        depths
            .iter()
            .map(|v| {
                ((v - far) / span * 255.0).round() as u8
            })
            .collect(),
    )
}

pub fn to_png(depths: &[f32]) -> Result<Vec<u8>, String> {
    if depths.len() != (SIDE * SIDE) as usize {
        return Err(format!(
            "模型给了 {} 个数,不是一整张",
            depths.len()
        ));
    }
    let map = stretch(depths)
        .and_then(|near| {
            GrayImage::from_raw(SIDE, SIDE, near)
        })
        .ok_or("模型算出了不是数的东西")?;
    let mut png = Cursor::new(Vec::new());
    map.write_to(&mut png, ImageFormat::Png)
        .map_err(|err| err.to_string())?;
    Ok(png.into_inner())
}

#[cfg(test)]
mod tests {
    use similar_asserts::assert_eq;

    use super::*;

    const AREA: usize = 518 * 518;

    #[test]
    fn the_range_is_stretched_to_full() {
        assert_eq!(
            stretch(&[-1.0, 1.0, 3.0]),
            Some(vec![0, 128, 255])
        );
    }

    /// 处处一样远:不除以零,也不凭空造出起伏。
    #[test]
    fn a_flat_answer_stays_flat() {
        assert_eq!(stretch(&[4.2; 3]), Some(vec![0, 0, 0]));
    }

    #[test]
    fn a_broken_answer_is_not_a_map() {
        assert_eq!(stretch(&[1.0, f32::NAN]), None);
        assert_eq!(stretch(&[1.0, f32::INFINITY]), None);
        assert!(to_png(&vec![1.0; AREA - 1]).is_err());
        assert!(to_png(&vec![1.0; AREA + 1]).is_err());
    }

    /// 出来的是单通道 8 位的 PNG,左远右近各归各位。
    #[test]
    fn the_map_is_an_eight_bit_grey_png() {
        let depths: Vec<f32> =
            (0..AREA).map(|i| (i % 518) as f32).collect();
        let png = to_png(&depths).expect("编得出");

        let map =
            image::load_from_memory(&png).expect("读得回");
        assert_eq!(map.color(), image::ColorType::L8);
        let map = map.to_luma8();
        assert_eq!(map.dimensions(), (518, 518));
        assert_eq!(map.get_pixel(0, 300)[0], 0);
        assert_eq!(map.get_pixel(517, 300)[0], 255);
    }
}
