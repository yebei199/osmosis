//! 图到模型的输入:解码、压成 518×518、归一化。

use std::io::Cursor;

use image::imageops::{self, FilterType};
use image::{ImageReader, ImageResult, Limits, RgbImage};

/// 模型的输入边长。Depth Anything V2 训练时就是 518(14 的倍数)。
pub const SIDE: u32 = 518;

/// 图的宽或高超过它就不解。
///
/// 服务端向网易云要的是 518 以内的图,给到四倍已是它没按参数缩。这么大时最费的解法
/// (16 位 RGBA,一个像素 8 字节)是 32 MiB,远低于模型自己要的两百多 MiB。
const MAX_SIDE: u32 = 2048;

/// 解码时最多分配多少:上面那 32 MiB 的两倍,给解码器自己的缓冲留一份。
const MAX_DECODE_BYTES: u64 = 64 * 1024 * 1024;

/// ImageNet 的均值与标准差,模型的 preprocessor_config.json 里就是这组。
const MEAN: [f32; 3] = [0.485, 0.456, 0.406];
const STD: [f32; 3] = [0.229, 0.224, 0.225];

/// 解开一张图。宽高只看文件头,超限的不会去解像素。
pub fn decode(bytes: &[u8]) -> ImageResult<RgbImage> {
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    limits.max_alloc = Some(MAX_DECODE_BYTES);

    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()?;
    reader.limits(limits);
    Ok(reader.decode()?.to_rgb8())
}

/// 模型的输入:三个通道各一整面,逐行排。
///
/// 不是正方形的图直接压成正方形。远近图按 0 到 1 的坐标贴回封面,压过的方向会再拉回去。
pub fn to_input(rgb: &RgbImage) -> Vec<f32> {
    let square = imageops::resize(
        rgb,
        SIDE,
        SIDE,
        FilterType::CatmullRom,
    );
    (0..3_usize)
        .flat_map(|channel| {
            square.pixels().map(move |pixel| {
                let value =
                    f32::from(pixel[channel]) / 255.0;
                (value - MEAN[channel]) / STD[channel]
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use image::{ImageFormat, Rgb};

    use super::*;

    const AREA: usize = 518 * 518;

    fn encoded(
        picture: &RgbImage,
        format: ImageFormat,
    ) -> Vec<u8> {
        let mut out = Cursor::new(Vec::new());
        picture
            .write_to(&mut out, format)
            .expect("内存里编码不该失败");
        out.into_inner()
    }

    /// 只有文件头的 PNG:说自己是 `width`×`height`,一个像素都没有。
    fn png_header(width: u32, height: u32) -> Vec<u8> {
        let mut header = b"IHDR".to_vec();
        header.extend(width.to_be_bytes());
        header.extend(height.to_be_bytes());
        header.extend([8, 2, 0, 0, 0]);
        let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
        png.extend(13_u32.to_be_bytes());
        png.extend(&header);
        png.extend(crc32(&header).to_be_bytes());
        png
    }

    /// PNG 规范附录里的 CRC,逐位算。
    fn crc32(bytes: &[u8]) -> u32 {
        !bytes.iter().fold(u32::MAX, |crc, byte| {
            (0..8).fold(crc ^ u32::from(*byte), |c, _| {
                (c >> 1) ^ (0xEDB8_8320 * (c & 1))
            })
        })
    }

    /// 纯白 (1 - 均值) / 标准差,手算出来的三个数;每个通道整面都是它。
    #[test]
    fn a_plain_picture_becomes_three_flat_planes() {
        let input = to_input(&RgbImage::from_pixel(
            518,
            518,
            Rgb([255; 3]),
        ));

        assert_eq!(input.len(), 3 * AREA);
        for (plane, expected) in input.chunks(AREA).zip([
            2.248_908_f32,
            2.428_571,
            2.64,
        ]) {
            assert!(
                plane
                    .iter()
                    .all(|v| (v - expected).abs() < 1e-4),
                "{} 不是 {expected}",
                plane[0]
            );
        }
    }

    /// 左红右蓝的横图压成正方形后,仍是左半红、右半蓝,一点没裁掉。
    #[test]
    fn a_wide_picture_is_squeezed_not_cropped() {
        let wide = RgbImage::from_fn(200, 50, |x, _| {
            if x < 100 {
                Rgb([255, 0, 0])
            } else {
                Rgb([0, 0, 255])
            }
        });
        let input = to_input(&wide);

        assert_eq!(input.len(), 3 * AREA);
        let row = &input[..518];
        let red = row.iter().filter(|v| **v > 0.0).count();
        assert!((257..=261).contains(&red), "{red}");
        assert!(row[0] > 2.0 && row[517] < -2.0);
        // 蓝在第三面,左右正好反过来
        let blue = &input[2 * AREA..][..518];
        assert!(blue[0] < -1.0 && blue[517] > 2.0);
    }

    #[test]
    fn the_three_formats_all_open() {
        let picture =
            RgbImage::from_pixel(30, 20, Rgb([9, 90, 200]));
        for format in [
            ImageFormat::Jpeg,
            ImageFormat::Png,
            ImageFormat::WebP,
        ] {
            let opened = decode(&encoded(&picture, format))
                .unwrap_or_else(|err| {
                    panic!("{format:?}: {err}")
                });
            assert_eq!(opened.dimensions(), (30, 20));
        }
    }

    /// 炸弹:几十个字节说自己有六万像素宽。看文件头就拒,不去要那十几个 GB。
    #[test]
    fn an_oversized_header_is_refused_unread() {
        for (width, height) in
            [(2049, 1), (1, 2049), (60_000, 60_000)]
        {
            let refused =
                decode(&png_header(width, height));
            assert!(
                matches!(
                    refused,
                    Err(image::ImageError::Limits(_))
                ),
                "{width}×{height}: {refused:?}"
            );
        }
    }

    /// 正好到上限的照解。
    #[test]
    fn the_largest_allowed_picture_opens() {
        let picture =
            RgbImage::from_pixel(2048, 3, Rgb([1; 3]));
        assert!(
            decode(&encoded(&picture, ImageFormat::Png))
                .is_ok()
        );
    }

    #[test]
    fn what_is_not_a_picture_is_refused() {
        assert!(decode(b"").is_err());
        assert!(decode(b"<html>busy</html>").is_err());
        let whole = encoded(
            &RgbImage::from_fn(64, 64, |x, y| {
                Rgb([((x * 37) ^ (y * 91)) as u8; 3])
            }),
            ImageFormat::Png,
        );
        assert!(decode(&whole).is_ok());
        assert!(decode(&whole[..whole.len() / 2]).is_err());
    }
}
