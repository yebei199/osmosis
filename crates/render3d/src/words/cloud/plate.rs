//! 一张方的单通道图,与它的几样整张运算。边外按最靠边的那一格算。

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Plate {
    side: usize,
    /// 逐行排,`side` 的平方格。
    cells: Vec<f32>,
}

/// 一像素占三个或一个通道的图缩到每边 `side` 格,每格是它盖住的那块的平均。
/// `channel` 是取第几个通道,`pixel` 是一像素几个字节。`bytes` 逐行紧排。
pub(crate) fn shrunk(
    (width, height): (u32, u32),
    bytes: &[u8],
    [channel, pixel]: [usize; 2],
    side: usize,
) -> Plate {
    let columns = spans(width as usize, side);
    let rows: Vec<Vec<f32>> = bytes
        .chunks_exact(width as usize * pixel)
        .map(|row| {
            gathered(&columns, |x| {
                f32::from(row[x * pixel + channel]) / 255.0
            })
        })
        .collect();
    let mut cells = Vec::with_capacity(side * side);
    for span in spans(height as usize, side) {
        cells.extend((0..side).map(|x| {
            span.iter()
                .map(|(y, share)| rows[*y][x] * share)
                .sum::<f32>()
        }));
    }
    Plate { side, cells }
}

/// 一格盖住的那几个像素,与各占它的几成。
type Span = Vec<(usize, f32)>;

/// `from` 个像素分给 `to` 格。
fn spans(from: usize, to: usize) -> Vec<Span> {
    let step = from as f64 / to as f64;
    (0..to)
        .map(|cell| {
            let start = cell as f64 * step;
            let end = (start + step).min(from as f64);
            let last = (end.ceil() as usize).min(from);
            (start as usize..last)
                .map(|at| {
                    let (low, high) = (
                        start.max(at as f64),
                        end.min((at + 1) as f64),
                    );
                    let share = (high - low).max(0.0);
                    (at, (share / (end - start)) as f32)
                })
                .collect()
        })
        .collect()
}

fn gathered(
    spans: &[Span],
    read: impl Fn(usize) -> f32,
) -> Vec<f32> {
    spans
        .iter()
        .map(|span| {
            span.iter()
                .map(|(at, share)| read(*at) * share)
                .sum()
        })
        .collect()
}

impl Plate {
    /// `make` 按第几列、第几行给每一格的数。
    pub(crate) fn from_fn(
        side: usize,
        mut make: impl FnMut(usize, usize) -> f32,
    ) -> Self {
        let cells = (0..side * side)
            .map(|at| make(at % side, at / side))
            .collect();
        Self { side, cells }
    }

    pub(crate) fn side(&self) -> usize {
        self.side
    }

    pub(crate) fn cells(&self) -> &[f32] {
        &self.cells
    }

    pub(crate) fn map(
        &self,
        f: impl Fn(f32) -> f32,
    ) -> Self {
        Self {
            side: self.side,
            cells: self
                .cells
                .iter()
                .map(|v| f(*v))
                .collect(),
        }
    }

    /// 与一样大的 `other` 逐格合成一张。
    pub(crate) fn with(
        &self,
        other: &Self,
        f: impl Fn(f32, f32) -> f32,
    ) -> Self {
        Self {
            side: self.side,
            cells: self
                .cells
                .iter()
                .zip(&other.cells)
                .map(|(a, b)| f(*a, *b))
                .collect(),
        }
    }

    /// 右边减左边、上边减下边,各除以二:每走一格变多少。
    pub(crate) fn slope(&self, at: usize) -> [f32; 2] {
        let (x, y) = (at % self.side, at / self.side);
        let last = self.side - 1;
        let row = y * self.side;
        let across = self.cells[row + (x + 1).min(last)]
            - self.cells[row + x.saturating_sub(1)];
        let up = self.cells
            [y.saturating_sub(1) * self.side + x]
            - self.cells[(y + 1).min(last) * self.side + x];
        [across * 0.5, up * 0.5]
    }

    /// 糊开 `sigma` 格。三遍方框,与高斯差不到百分之几,耗时不随 `sigma` 涨。
    pub(crate) fn blurred(&self, sigma: f32) -> Self {
        reaches(sigma).into_iter().fold(
            self.clone(),
            |plate, reach| {
                plate.both_ways(|line, out| {
                    averaged(line, reach, out);
                })
            },
        )
    }

    /// 每格换成周围 `reach` 格的方窗里最大的那个。
    pub(crate) fn widest(&self, reach: usize) -> Self {
        self.both_ways(|line, out| {
            for (x, out) in out.iter_mut().enumerate() {
                let end = (x + reach + 1).min(line.len());
                *out = line[x.saturating_sub(reach)..end]
                    .iter()
                    .copied()
                    .fold(f32::MIN, f32::max);
            }
        })
    }

    /// 同 [`Self::widest`],取最小。
    pub(crate) fn narrowest(&self, reach: usize) -> Self {
        self.map(|v| -v).widest(reach).map(|v| -v)
    }

    /// 先逐行、再逐列做同一件事。
    fn both_ways(
        &self,
        f: impl Fn(&[f32], &mut [f32]),
    ) -> Self {
        let pass = |plate: &Self| {
            let mut out = plate.clone();
            for (line, into) in plate
                .cells
                .chunks_exact(plate.side)
                .zip(out.cells.chunks_exact_mut(plate.side))
            {
                f(line, into);
            }
            out.flipped()
        };
        pass(&pass(self))
    }

    /// 行列对调。
    fn flipped(&self) -> Self {
        Self::from_fn(self.side, |x, y| {
            self.cells[x * self.side + y]
        })
    }

    /// 每格离最近的一个不为 0 的格子有多远。按横竖走 1、斜着走 √2 量,比直线略长。
    /// 全是 0 时处处是很大的数。
    pub(crate) fn distance(&self) -> Self {
        const FAR: f32 = 1e6;
        const ASLANT: f32 = std::f32::consts::SQRT_2;
        let side = self.side;
        let mut out =
            self.map(|v| if v == 0.0 { FAR } else { 0.0 });
        let mut sweep =
            |order: &mut dyn Iterator<Item = usize>,
             ahead: isize| {
                for at in order {
                    let (x, y) = (at % side, at / side);
                    let mut best = out.cells[at];
                    for (dx, dy, cost) in [
                        (-ahead, 0, 1.0),
                        (0, -ahead, 1.0),
                        (-1, -ahead, ASLANT),
                        (1, -ahead, ASLANT),
                    ] {
                        let near = x
                            .checked_add_signed(dx)
                            .zip(y.checked_add_signed(dy))
                            .filter(|(x, y)| {
                                *x < side && *y < side
                            });
                        if let Some((x, y)) = near {
                            best = best.min(
                                out.cells[y * side + x]
                                    + cost,
                            );
                        }
                    }
                    out.cells[at] = best;
                }
            };
        sweep(&mut (0..side * side), 1);
        sweep(&mut (0..side * side).rev(), -1);
        out
    }
}

/// 三遍方框各往两边伸几格,合起来的方差最接近 `sigma` 的平方。
fn reaches(sigma: f32) -> [usize; 3] {
    let spread = |reach: f32| reach * (reach + 1.0) / 3.0;
    let wanted = sigma * sigma;
    let low =
        (((4.0 * wanted + 1.0).sqrt() - 1.0) * 0.5).floor();
    let step = spread(low + 1.0) - spread(low);
    let short =
        ((3.0 * spread(low + 1.0) - wanted) / step).round();
    [0.0, 1.0, 2.0].map(|nth| {
        let reach =
            if nth < short { low } else { low + 1.0 };
        reach as usize
    })
}

/// 一行里每格换成左右各 `reach` 格的平均。
fn averaged(line: &[f32], reach: usize, out: &mut [f32]) {
    let last = line.len() - 1;
    let at = |x: usize| line[x.min(last)];
    let mut sum = line[0] * (reach + 1) as f32
        + (1..=reach).map(at).sum::<f32>();
    let share = 1.0 / (2 * reach + 1) as f32;
    for (x, out) in out.iter_mut().enumerate() {
        *out = sum * share;
        sum += at(x + reach + 1)
            - line[x.saturating_sub(reach)];
    }
}

#[cfg(test)]
mod tests;
