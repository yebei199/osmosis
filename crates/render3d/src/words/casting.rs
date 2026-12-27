//! 给一句的每颗粒子分配落点:字背后那片封面上的粒子去拼字,
//! 其余留在原位(docs/adr/0047 规则 1)。

use bevy::math::Rect;

use crate::lyric::type_setting::Setting;

/// 封面每边多少颗粒子。
pub(crate) const GRID: u32 = 320;

const CELLS: usize = (GRID * GRID) as usize;
/// 最多抽走多少颗:再多封面就空了。
const MOST: usize = 30_000;
/// 两边各分多少栏来配对。
const COLUMNS: usize = 48;
/// 浓度过了它才算有墨,字边上的半透明不落粒子。
const INKED: u8 = 110;
/// 一颗比它分到的那块地方大多少,叠着才没有缝。
const OVERLAP: f32 = 1.5;
const SEED: u64 = 0x0047;

/// 字背后是封面的哪一片,单位是封面的边长(0 顶 1 底)。
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Clearing {
    pub centre: f32,
    /// 边缘参差的幅度:远近最多差这么多的两颗,先后可以颠倒。
    pub spread: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Cast {
    /// 逐行排的 `GRID * GRID` 颗:x、y(浓度图里的像素)、
    /// 有没有落点(0 或 1)、从左到右第几成。
    pub goals: Vec<[f32; 4]>,
    /// 原文墨迹的包围盒,像素;没有墨是空的。
    pub ink: Rect,
    /// 一颗该多大才填得满,像素。
    pub dot: f32,
}

/// 按 `clearing` 排好的取用次序留着:整首歌通常只排一次。
#[derive(Default)]
pub(crate) struct Caster {
    clearing: Option<Clearing>,
    order: Vec<u32>,
}

impl Caster {
    /// 同样的输入总是同样的结果。译文不拼,只看原文那一路。
    pub(crate) fn cast(
        &mut self,
        setting: &Setting,
        clearing: Clearing,
    ) -> Cast {
        let mut goals = vec![[0.0; 4]; CELLS];
        let inked = inked(setting);
        let Some(ink) = bounds(&inked, setting.width)
        else {
            return Cast {
                goals,
                ink: Rect::default(),
                dot: OVERLAP,
            };
        };
        let mut points = scatter(&inked, setting.width);
        let mut movers =
            self.nearest(clearing)[..points.len()].to_vec();
        in_columns(
            &mut movers,
            |id| id % GRID * GRID + id / GRID,
            |id| id / GRID,
        );
        in_columns(
            &mut points,
            |point| (point[0] * 64.0) as u32,
            |point| (point[1] * 64.0) as u32,
        );
        let share =
            inked.len() as f32 / points.len() as f32;
        for (id, [x, y]) in movers.into_iter().zip(points) {
            let along = (x - ink.min.x) / ink.width();
            goals[id as usize] = [x, y, 1.0, along];
        }
        Cast {
            goals,
            ink,
            dot: share.sqrt() * OVERLAP,
        }
    }

    /// 全部粒子,离 `clearing` 近的在前。
    fn nearest(&mut self, clearing: Clearing) -> &[u32] {
        if self.clearing != Some(clearing) {
            self.order = ranked(clearing);
            self.clearing = Some(clearing);
        }
        &self.order
    }
}

fn ranked(clearing: Clearing) -> Vec<u32> {
    let mut noise = Noise(SEED);
    let mut keys: Vec<u64> = (0..GRID * GRID)
        .map(|id| {
            let row = (id / GRID) as f32 + 0.5;
            let away =
                (row / GRID as f32 - clearing.centre).abs();
            let far =
                away + noise.unit(24) * clearing.spread;
            // 非负浮点数的位模式与大小同序,拼上编号当整数排,
            // 比逐对比较浮点快。
            let rank = u64::from(far.max(0.0).to_bits());
            (rank << 32) | u64::from(id)
        })
        .collect();
    keys.sort_unstable();
    keys.into_iter().map(|key| key as u32).collect()
}

/// 有墨的像素,逐行编号。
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

fn bounds(inked: &[u32], width: u32) -> Option<Rect> {
    let top = inked.first()? / width;
    let bottom = inked.last()? / width + 1;
    let (left, right) = inked
        .iter()
        .map(|at| at % width)
        .fold((width, 0), |(left, right), x| {
            (left.min(x), right.max(x + 1))
        });
    Some(Rect::new(
        left as f32,
        top as f32,
        right as f32,
        bottom as f32,
    ))
}

/// 在墨上均匀撒点:墨分成一样多的几段,每段里随机取一个像素。
fn scatter(inked: &[u32], width: u32) -> Vec<[f32; 2]> {
    let mut noise = Noise(SEED);
    let count = inked.len().min(MOST);
    let stride = inked.len() as f64 / count as f64;
    (0..count)
        .map(|i| {
            let along = i as f64 + f64::from(noise.unit(8));
            let at = inked[(along * stride) as usize];
            // 像素内的偏移只取 8 位:加到坐标上不会进位到隔壁。
            [
                (at % width) as f32 + noise.unit(8),
                (at / width) as f32 + noise.unit(8),
            ]
        })
        .collect()
}

/// 按左右分栏、栏内按上下排。两份一样长的表各排一遍,同一位置
/// 上的两个配成一对,路径大多不交叉。
fn in_columns<T>(
    list: &mut [T],
    across: impl Fn(&T) -> u32,
    down: impl Fn(&T) -> u32,
) {
    list.sort_unstable_by_key(across);
    let size = list.len().div_ceil(COLUMNS).max(1);
    for column in list.chunks_mut(size) {
        column.sort_unstable_by_key(&down);
    }
}

/// splitmix64:同一个种子永远给同一串数。
struct Noise(u64);

impl Noise {
    /// `0..1`,分成 2 的 `bits` 次方档(不超过 24)。
    fn unit(&mut self, bits: u32) -> f32 {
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
