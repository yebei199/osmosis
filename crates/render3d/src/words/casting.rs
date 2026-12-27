//! 给一句的字分落点。游离的粒子分两半,按这句唱的次序轮着用,上一句化开和这一句流进来
//! 互不抢;一句最多用一半(docs/adr/0047)。

use crate::lyric::type_setting::Setting;

/// 封面每边多少颗粒子。
pub(crate) const GRID: u32 = if cfg!(target_os = "android")
{
    320
} else {
    448
};
/// 从封面上滑下来的沙最多多少颗,空中的几批平分。
pub(crate) const SAND: u32 = if cfg!(target_os = "android")
{
    30_000
} else {
    90_000
};
/// 游离的粒子多少颗:一小部分是星尘,唱到一句就流进字里。
pub(crate) const LOOSE: u32 = if cfg!(target_os = "android")
{
    36_000
} else {
    60_000
};

/// 浓度过了它才算有墨,字边上的半透明不落粒子。
const INKED: u8 = 110;
const SEED: u64 = 0x0047;

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Cast {
    /// `LOOSE` 颗:x、y(浓度图里的像素)、有没有落点(0 或 1)、从左到右第几成。
    pub goals: Vec<[f32; 4]>,
    /// 原文墨迹的左右缘,像素;没有墨是两个 0。
    pub ink: [f32; 2],
}

/// 在原文的墨上均匀撒点:墨分成一样多的几段,每段里随机取一个像素。
/// `nth` 是这句唱的次序。同样的输入总是同样的结果。
pub(crate) fn cast(setting: &Setting, nth: usize) -> Cast {
    let mut goals = vec![[0.0; 4]; LOOSE as usize];
    let inked = inked(setting);
    let width = setting.width;
    let Some([left, right]) = edges(&inked, width) else {
        return Cast {
            goals,
            ink: [0.0; 2],
        };
    };
    let count = inked.len().min(LOOSE as usize / 2);
    let stride = inked.len() as f64 / count as f64;
    let mut noise = Noise(SEED);
    let own = goals.iter_mut().skip(nth % 2).step_by(2);
    for (i, goal) in own.take(count).enumerate() {
        let along = i as f64 + f64::from(noise.unit(8));
        let at = inked[(along * stride) as usize];
        // 像素内的偏移只取 8 位:加到坐标上不会进位到隔壁。
        let x = (at % width) as f32 + noise.unit(8);
        let y = (at / width) as f32 + noise.unit(8);
        *goal = [x, y, 1.0, (x - left) / (right - left)];
    }
    Cast {
        goals,
        ink: [left, right],
    }
}

/// 有墨的像素,逐行编号。译文不拼,只看原文那一路。
fn inked(setting: &Setting) -> Vec<u32> {
    setting
        .mask
        .as_chunks::<2>()
        .0
        .iter()
        .zip(0..)
        .filter(|(pixel, _)| pixel[0] > INKED)
        .map(|(_, at)| at)
        .collect()
}

/// 墨迹最左一列的左缘与最右一列的右缘。
fn edges(inked: &[u32], width: u32) -> Option<[f32; 2]> {
    let columns = inked.iter().map(|at| at % width);
    let left = columns.clone().min()?;
    let right = columns.max()? + 1;
    Some([left as f32, right as f32])
}

/// splitmix64:同一个种子永远给同一串数。
pub(super) struct Noise(pub u64);

impl Noise {
    /// `0..1`,分成 2 的 `bits` 次方档(不超过 24)。
    pub(super) fn unit(&mut self, bits: u32) -> f32 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30))
            .wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27))
            .wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^= z >> 31;
        (z >> (64 - bits)) as f32 / (1u32 << bits) as f32
    }
}

#[cfg(test)]
mod tests;
