//! 补洞:没有数的格子用它周围有数的补上,洞越大补得越糊。先一层层缩小、只平均有数的,
//! 再从最小的往回放大,洞里取上一层的。

/// 一格三样颜色加一样远近。
pub(crate) type Dab = [f32; 4];

/// 每边 `side` 格;`None` 是洞。全是洞就全补 0。
pub(crate) fn filled(
    side: usize,
    cells: &[Option<Dab>],
) -> Vec<Dab> {
    if side <= 1 {
        return cells
            .iter()
            .map(|cell| cell.unwrap_or_default())
            .collect();
    }
    let half = side.div_ceil(2);
    let coarse: Vec<Option<Dab>> = (0..half * half)
        .map(|at| {
            let (x, y) = (at % half * 2, at / half * 2);
            let block = [(0, 0), (1, 0), (0, 1), (1, 1)]
                .into_iter()
                .filter(|(dx, dy)| {
                    x + dx < side && y + dy < side
                })
                .filter_map(|(dx, dy)| {
                    cells[(y + dy) * side + x + dx]
                });
            mean(block)
        })
        .collect();
    let coarse = filled(half, &coarse);
    cells
        .iter()
        .enumerate()
        .map(|(at, cell)| {
            cell.unwrap_or_else(|| {
                between(&coarse, half, at % side, at / side)
            })
        })
        .collect()
}

fn mean(dabs: impl Iterator<Item = Dab>) -> Option<Dab> {
    let mut sum = Dab::default();
    let mut count = 0.0;
    for dab in dabs {
        for (sum, value) in sum.iter_mut().zip(dab) {
            *sum += value;
        }
        count += 1.0;
    }
    (count > 0.0).then(|| sum.map(|value| value / count))
}

/// 细的一层第 (`x`, `y`) 格落在粗的一层四格之间,按远近混。
fn between(
    coarse: &[Dab],
    half: usize,
    x: usize,
    y: usize,
) -> Dab {
    let near = |at: usize| {
        let own = at / 2;
        // 偶数格偏左,奇数格偏右,各借四分之一。
        let other = if at.is_multiple_of(2) {
            own.saturating_sub(1)
        } else {
            (own + 1).min(half - 1)
        };
        [(own, 0.75), (other, 0.25)]
    };
    let mut out = Dab::default();
    for (row, down) in near(y) {
        for (column, across) in near(x) {
            let dab = coarse[row * half + column];
            for (out, value) in out.iter_mut().zip(dab) {
                *out += value * down * across;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests;
