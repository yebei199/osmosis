//! 贴图的 mip 链:在 CPU 上逐级 2×2 求平均,随原图一起上传。
//!
//! 化字要「糊过的封面」定起伏、「糊过的字」当暗影:取高几级的 mip,一次采样就是一大片的
//! 平均。GPU 上生成要另起一条 blit pass;封面一首歌只传一次,长边不过 1024
//! (`ui::imagery::cover` 收过),一句歌词也只传一次,整条链只比原图多算三分之一的像素,
//! 不值得为它开一条 pass。
//!
//! 平均是直接对编码后的字节做的,不先换到线性:严格说偏暗一点,糊过之后看不出。

/// 原图后面接上整条 mip 链,返回 (全部字节, 级数)。级数含原图那一级。
/// `pixel` 是一个像素几个字节,每个字节一个通道。
///
/// 每级宽高是上一级的一半、至少 1(与 wgpu 的 `mip_level_size` 一致),各级首尾相接、
/// 每行紧排 —— 正是 `create_texture_with_data` 按 mip 顺序读的布局。奇数边的最后
/// 一列 / 一行与它前一个像素一起平均(下标夹在边内),不丢内容。
///
/// 调用方已核过 `bytes.len() == width × height × pixel`。
pub(crate) fn with_mips(
    (width, height): (u32, u32),
    pixel: usize,
    bytes: &[u8],
) -> (Vec<u8>, u32) {
    let levels =
        32 - width.max(height).max(1).leading_zeros();
    let mut data =
        Vec::with_capacity(bytes.len() * 4 / 3 + pixel);
    data.extend_from_slice(bytes);

    let (mut w, mut h) = (width as usize, height as usize);
    let mut from = 0;
    for _ in 1..levels {
        let (nw, nh) = ((w / 2).max(1), (h / 2).max(1));
        let at = data.len();
        data.resize(at + nw * nh * pixel, 0);
        for y in 0..nh {
            let rows = [
                (2 * y).min(h - 1),
                (2 * y + 1).min(h - 1),
            ];
            for x in 0..nw {
                let cols = [
                    (2 * x).min(w - 1),
                    (2 * x + 1).min(w - 1),
                ];
                for channel in 0..pixel {
                    let mut sum = 0u32;
                    for row in rows {
                        for col in cols {
                            sum += u32::from(
                                data[from
                                    + (row * w + col)
                                        * pixel
                                    + channel],
                            );
                        }
                    }
                    // 四个 u8 之和除 4 再四舍五入,落回 0..=255。
                    data[at
                        + (y * nw + x) * pixel
                        + channel] = ((sum + 2) / 4) as u8;
                }
            }
        }
        from = at;
        (w, h) = (nw, nh);
    }
    (data, levels)
}

#[cfg(test)]
mod tests;
