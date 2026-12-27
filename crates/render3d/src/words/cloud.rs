//! 伪 3D:从封面和它的远近图算出一片片带朝向的椭圆(docs/adr/0047 的「一张图怎么立体」)。
//!
//! 封面的每一格是一片:多近来自远近图,朝哪边由周围的起伏定,厚不厚看离轮廓多远。远近断开的
//! 地方把近的一侧卷圆,背后用远的一侧的颜色补一层,转过去、鼓起来时才不露窟窿。
//! 纯计算,一张一两百毫秒,放在后台线程里(见 [`Carver`])。

mod carver;
mod fill;
mod plate;

use bevy::math::{Vec2, Vec3, Vec4};

use super::casting::{GRID, Noise};
use crate::curve::smoothstep;
pub(crate) use carver::Carver;
use fill::{Dab, filled};
use plate::{Plate, shrunk};

/// 备选的几处沙从哪儿滑下来。与 `words.wgsl` 的 `CRESTS` 一致。
pub(crate) const CRESTS: usize = 256;

/// 眼睛离封面多远,最近、最远处离眼睛多远。与 `words.wgsl` 一致。
const EYE: f32 = 3.2;
const NEAREST: f32 = 2.35;
const FARTHEST: f32 = 5.2;
/// 算朝向时当作封面的半边长有这么大。
const HALF: f32 = 0.86;

/// 下面的格数都按每边这么多格说的,别的格数等比放缩。
const DRAWN_ON: f32 = 448.0;
/// 几格之内远近差出这么多,就是断开了。
const TORN: f32 = 0.10;
/// 轮廓往里几格卷完,最多卷进去多深。
const CURL: f32 = 26.0;
const CURLED: f32 = 0.045;
/// 离轮廓这么多格就算最厚。
const THICK: f32 = 70.0;
/// 看光时朝向糊几格,看往哪边鼓时糊几格。鼓只跟大块的面走:照细处鼓,鼻子眼眶各往各的方向撑,
/// 一涨脸就没了。
const FINE: f32 = 5.0;
const BROAD: f32 = 24.0;
/// 背后那一层从轮廓往里铺多少格。
const BEHIND: f32 = 34.0;
/// 每格远近变得比这还陡的不画:那是前后两层之间拉出来的幕。
const STEEP: f32 = 0.055;
/// 身体的中心离画面正中最多这么远(封面半边长的几成):偏得再多,涨起来像整张在推。
const CENTRED: f32 = 0.14;
/// 风朝哪边:往封面暗的那一侧吹,略往下。
const WIND: Vec2 = Vec2::new(0.82, -0.12);

const SEED: u64 = 0x5A4D;

/// 封面的像素,RGBA8。
pub(crate) struct Print {
    pub size: (u32, u32),
    pub rgba: Vec<u8>,
}

/// 封面每一处有多近,255 最近。
pub(crate) struct Depth {
    pub size: (u32, u32),
    pub near: Vec<u8>,
}

/// 算好的一张封面。
pub(crate) struct Cloud {
    /// 两份一片,逐格排:多近、法线的 x 与 y、在不在断口上(1 是,立起来之后不画);涨到顶时往哪边鼓、空。
    pub front: Vec<[f32; 4]>,
    /// 背后补的那一层,两份一片:在封面上哪儿(-1..1)、多近、空;颜色、空。
    pub behind: Vec<[f32; 4]>,
    pub shape: Shape,
}

/// 整张封面的几样事实。
#[derive(Clone, Copy, Debug)]
pub(crate) struct Shape {
    /// 身体的中心:x、y 以封面半边长计,z 是离封面平面多远。
    pub core: Vec3,
    /// 亮度的重心,以封面半边长计,y 朝上。镜头往这儿切近。
    pub heart: Vec2,
    pub wind: Vec2,
    /// 沙从哪儿滑下来:封面上哪儿(-1..1)、多近、有多像个坡顶(0 是没沙可滑)。
    pub crests: [Vec4; CRESTS],
}

impl Default for Shape {
    /// 没有远近图:一张平的,也不落沙。
    fn default() -> Self {
        Self {
            core: Vec3::ZERO,
            heart: Vec2::ZERO,
            wind: WIND,
            crests: [Vec4::ZERO; CRESTS],
        }
    }
}

/// 第几格的中心在封面上哪儿(-1..1,y 朝上)。
fn spot(at: usize, side: usize) -> Vec2 {
    let cell = |n: usize| {
        (n as f32 + 0.5) / side as f32 * 2.0 - 1.0
    };
    Vec2::new(cell(at % side), -cell(at / side))
}

/// `near`(1 最近)是离眼睛多远。远近图说的是距离的倒数。
fn away(near: f32) -> f32 {
    let (far, close) = (1.0 / FARTHEST, 1.0 / NEAREST);
    1.0 / (far + (close - far) * near)
}

/// 封面上 `spot` 处、`near` 那么近的一点在空间里哪。
fn stood(spot: Vec2, near: f32) -> Vec3 {
    let away = away(near);
    (spot * HALF * away / EYE).extend(EYE - away)
}

impl Cloud {
    pub(crate) fn of(print: &Print, depth: &Depth) -> Self {
        Self::on_grid(print, depth, GRID as usize)
    }

    fn on_grid(
        print: &Print,
        depth: &Depth,
        side: usize,
    ) -> Self {
        let colors = [0, 1, 2].map(|channel| {
            shrunk(
                print.size,
                &print.rgba,
                [channel, 4],
                side,
            )
        });
        let near =
            shrunk(depth.size, &depth.near, [0, 1], side);
        let contour = Contour::of(&near);
        let light = brightness(&colors);
        let heart = heart(&light);
        Self {
            front: contour.front(),
            behind: contour.behind(&colors),
            shape: Shape {
                core: contour.core(&light),
                heart,
                wind: if heart.x > 0.0 {
                    WIND * Vec2::new(-1.0, 1.0)
                } else {
                    WIND
                },
                crests: crests(&contour.near, &light),
            },
        }
    }
}

/// 与 `common.wgsl` 的同名函数一样的权重。
fn brightness([red, green, blue]: &[Plate; 3]) -> Plate {
    red.with(green, |r, g| 0.3 * r + 0.59 * g)
        .with(blue, |sum, b| sum + 0.11 * b)
}

/// 亮度的重心。全黑的在正中。
fn heart(light: &Plate) -> Vec2 {
    let mut sum = Vec2::ZERO;
    let mut total = 0.0;
    for (at, weight) in light.cells().iter().enumerate() {
        sum += spot(at, light.side()) * *weight;
        total += weight;
    }
    if total > 0.0 { sum / total } else { Vec2::ZERO }
}

/// 从远近图读出来的起伏。各张一样大。
struct Contour {
    /// 几格的长度换成这张的格数要乘多少。
    scale: f32,
    /// 去过噪的远近。
    near: Plate,
    /// 轮廓卷圆之后的远近。
    round: Plate,
    /// 是不是近的那一侧,`0..1`。
    fore: Plate,
    /// 离最近的断口几格。
    inside: Plate,
}

impl Contour {
    fn of(raw: &Plate) -> Self {
        let scale = raw.side() as f32 / DRAWN_ON;
        let reach = |cells: f32| {
            (cells * scale).round().max(1.0) as usize
        };
        let near = smoothed(raw);
        let drop = near
            .widest(reach(3.0))
            .with(&near.narrowest(reach(3.0)), |a, b| {
                a - b
            });
        let torn =
            drop.map(|d| if d > TORN { d } else { 0.0 });
        let inside = torn.distance();
        // 断得越深卷得越多;这一处断口管到卷完的地方。
        let deep = torn
            .widest(reach(CURL))
            .blurred(6.0 * scale)
            .map(|d| (d * 0.5).min(CURLED));
        let fore = near
            .with(&near.blurred(22.0 * scale), |a, b| {
                f32::from(a > b)
            })
            .blurred(3.0 * scale);
        let curl = inside.map(|d| {
            let left =
                1.0 - (d / (CURL * scale)).clamp(0.0, 1.0);
            1.0 - (1.0 - left * left).sqrt()
        });
        let sunk = curl
            .with(&deep, |a, b| a * b)
            .with(&fore, |a, b| a * b);
        let round = near
            .with(&sunk, |a, b| (a - b).clamp(0.02, 1.0));
        Self {
            scale,
            near,
            round,
            fore,
            inside,
        }
    }

    fn side(&self) -> usize {
        self.near.side()
    }

    fn front(&self) -> Vec<[f32; 4]> {
        let side = self.side();
        let [fine, broad] = [FINE, BROAD]
            .map(|cells| self.facing(cells * self.scale));
        let thick = self
            .inside
            .map(|d| {
                (d / (THICK * self.scale)).min(1.0).sqrt()
            })
            .blurred(FINE * self.scale);
        let steep = STEEP / self.scale;
        (0..side * side)
            .flat_map(|at| {
                let [across, up] = self.round.slope(at);
                let torn = across.hypot(up) >= steep;
                let push = broad[at] * thick.cells()[at];
                [
                    [
                        self.round.cells()[at],
                        fine[at].x,
                        fine[at].y,
                        f32::from(torn),
                    ],
                    push.extend(0.0).to_array(),
                ]
            })
            .collect()
    }

    /// 每格朝哪边,单位向量。前后压到四成再糊开 `sigma` 格:要的是一块块面,不是逐格的颗粒。
    fn facing(&self, sigma: f32) -> Vec<Vec3> {
        let side = self.side();
        let stood: Vec<Vec3> = (self.round.cells().iter())
            .enumerate()
            .map(|(at, near)| stood(spot(at, side), *near))
            .collect();
        let soft = [0, 1, 2].map(|axis| {
            let squash = if axis == 2 { 0.4 } else { 1.0 };
            Plate::from_fn(side, |x, y| {
                stood[y * side + x][axis] * squash
            })
            .blurred(sigma)
        });
        (0..side * side)
            .map(|at| {
                let [x, y, z] =
                    soft.each_ref().map(|p| p.slope(at));
                let across = Vec3::new(x[0], y[0], z[0]);
                let up = Vec3::new(x[1], y[1], z[1]);
                let normal =
                    across.cross(up).normalize_or(Vec3::Z);
                normal * normal.z.signum()
            })
            .collect()
    }

    /// 近的一侧沿轮廓往里的一条带子,背后垫上远的一侧接过来的颜色与远近。
    fn behind(&self, colors: &[Plate; 3]) -> Vec<[f32; 4]> {
        let side = self.side();
        let fore = self
            .fore
            .widest((2.0 * self.scale).round() as usize);
        let far: Vec<Option<Dab>> = (0..side * side)
            .map(|at| {
                let [r, g, b] = colors
                    .each_ref()
                    .map(|plate| plate.cells()[at]);
                (fore.cells()[at] <= 0.45).then(|| {
                    [r, g, b, self.near.cells()[at]]
                })
            })
            .collect();
        let far = filled(side, &far);
        let wide = BEHIND * self.scale;
        (0..side * side)
            .filter(|at| {
                self.inside.cells()[*at] < wide
                    && self.fore.cells()[*at] > 0.45
            })
            .flat_map(|at| {
                let [r, g, b, near] = far[at];
                let spot = spot(at, side);
                let back = near
                    .min(self.round.cells()[at] - 0.05)
                    .max(0.0);
                [
                    [spot.x, spot.y, back, 0.0],
                    [r, g, b, 0.0],
                ]
            })
            .collect()
    }

    /// 身体的中心:越近、越亮的地方越算数。
    fn core(&self, light: &Plate) -> Vec3 {
        let mut sum = Vec3::ZERO;
        let mut total = 0.0;
        let cells =
            self.round.cells().iter().zip(light.cells());
        for (at, (near, light)) in cells.enumerate() {
            let weight = near * near * (0.2 + light);
            sum += stood(spot(at, self.side()), *near)
                * weight;
            total += weight;
        }
        let core = sum / total.max(1e-6);
        let flat = (core.truncate() / HALF).clamp(
            Vec2::splat(-CENTRED),
            Vec2::splat(CENTRED),
        );
        flat.extend(core.z)
    }
}

/// 去掉远近图里一格一格的噪,断口照旧是断的:差得多的邻居不算数。
fn smoothed(raw: &Plate) -> Plate {
    const REACH: isize = 3;
    /// 隔开几格、差出多少还算邻居。
    const NEARBY: f32 = 4.0;
    const ALIKE: f32 = 0.08;
    let side = raw.side();
    let bell = |x: f32, wide: f32| {
        (-x * x / (2.0 * wide * wide)).exp()
    };
    let apart: Vec<(isize, isize, f32)> = (-REACH..=REACH)
        .flat_map(|y| (-REACH..=REACH).map(move |x| (x, y)))
        .map(|(x, y)| {
            let far = (x as f32).hypot(y as f32);
            (x, y, bell(far, NEARBY))
        })
        .collect();
    // 指数按差值查表:一张二十万格,每格四十九个邻居。
    let alike: Vec<f32> = (0..=256)
        .map(|step| bell(step as f32 / 256.0, ALIKE))
        .collect();
    let cells = raw.cells();
    let last = side as isize - 1;
    Plate::from_fn(side, |x, y| {
        let own = cells[y * side + x];
        let mut sum = 0.0;
        let mut total = 0.0;
        for (dx, dy, near) in &apart {
            let x =
                (x as isize + dx).clamp(0, last) as usize;
            let y =
                (y as isize + dy).clamp(0, last) as usize;
            let value = cells[y * side + x];
            let step =
                ((value - own).abs() * 256.0) as usize;
            let weight = near * alike[step.min(256)];
            sum += value * weight;
            total += weight;
        }
        sum / total
    })
}

/// 沙从哪儿滑下来:每处从九个随机的点里挑最像坡顶的。只和这张封面自己最像的那处比:
/// 远近糊成一片的、整张偏暗的,也总有沙可落。
fn crests(near: &Plate, light: &Plate) -> [Vec4; CRESTS] {
    let side = near.side();
    let soft = near.blurred(side as f32 / DRAWN_ON);
    let shine = light.blurred(3.0 * side as f32 / DRAWN_ON);
    let mut noise = Noise(SEED);
    let mut found: [Vec4; CRESTS] =
        std::array::from_fn(|_| {
            (0..9)
                .map(|_| {
                    let x = 0.03 + 0.94 * noise.unit(16);
                    let y = 0.03 + 0.94 * noise.unit(16);
                    let cell =
                        |v: f32| (v * side as f32) as usize;
                    let at = cell(y) * side + cell(x);
                    let score = crest(&soft, &shine, at);
                    spot(at, side)
                        .extend(soft.cells()[at])
                        .extend(score)
                })
                .max_by(|a, b| a.w.total_cmp(&b.w))
                .unwrap_or_default()
        });
    let best = found
        .iter()
        .map(|spot| spot.w)
        .fold(1e-6, f32::max);
    for spot in &mut found {
        spot.w /= best;
    }
    found
}

/// 有多像个坡顶:远近断开的地方最像,画里明暗的边、画的四边其次;亮的比暗的像。
fn crest(near: &Plate, light: &Plate, at: usize) -> f32 {
    let side = near.side();
    let step = (0.012 * side as f32).round() as usize;
    let last = side - 1;
    let (x, y) = (at % side, at / side);
    let break_in = |plate: &Plate| {
        let read = |x: usize, y: usize| {
            plate.cells()[y * side + x]
        };
        (read((x + step).min(last), y)
            - read(x.saturating_sub(step), y))
        .abs()
            + (read(x, (y + step).min(last))
                - read(x, y.saturating_sub(step)))
            .abs()
    };
    let own = near.cells()[at];
    let border = smoothstep(
        0.62,
        0.9,
        spot(at, side).abs().max_element(),
    );
    let shine = light.cells()[at];
    ((break_in(near) * 3.0).min(1.0)
        * smoothstep(0.05, 0.3, own)
        + 0.3 * (break_in(light) * 2.0).min(1.0)
        + 0.17 * border)
        * (0.06 + shine * shine * 1.6)
}

#[cfg(test)]
mod tests;
