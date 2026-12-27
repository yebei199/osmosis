//! 前景挡在封面的哪些地方。问一块长方形里有几成被挡,只取四个数:给字挑地方时一句要问上百次。

use bevy::math::Vec2;

/// 每隔几格取一个。挑地方用不着更细。
const STRIDE: usize = 4;

/// 求和表:第 (x, y) 个数是左上角 x×y 那一块里被挡的格数。
#[derive(Clone, Debug)]
pub(super) struct Blocked {
    side: usize,
    sums: Vec<u32>,
}

impl Blocked {
    /// `deep` 是 `n`×`n` 的远近,比 `line` 近的算挡着。
    pub(super) fn of(
        deep: &[f32],
        n: usize,
        line: f32,
    ) -> Self {
        let side = n.div_ceil(STRIDE);
        let wide = side + 1;
        let mut sums = vec![0; wide * wide];
        for y in 0..side {
            let mut row = 0;
            for x in 0..side {
                let at = (y * n + x) * STRIDE;
                row += u32::from(deep[at] > line);
                sums[(y + 1) * wide + x + 1] =
                    sums[y * wide + x + 1] + row;
            }
        }
        Self { side, sums }
    }

    /// 从 `from` 到 `to` 那一块有几成被挡。单位是封面的边长,左上原点;封面外面的不算。
    pub(super) fn share(
        &self,
        from: Vec2,
        to: Vec2,
    ) -> f32 {
        let side = self.side as f32;
        let low = |v: f32| {
            (v * side).floor().clamp(0.0, side - 1.0)
                as usize
        };
        let high = |v: f32| {
            (v * side).ceil().clamp(1.0, side) as usize
        };
        let (x0, y0) = (low(from.x), low(from.y));
        let x1 = high(to.x).max(x0 + 1);
        let y1 = high(to.y).max(y0 + 1);
        let sum = |x: usize, y: usize| {
            self.sums[y * (self.side + 1) + x]
        };
        let blocked = sum(x1, y1) + sum(x0, y0)
            - sum(x0, y1)
            - sum(x1, y0);
        blocked as f32 / ((x1 - x0) * (y1 - y0)) as f32
    }
}

#[cfg(test)]
mod tests {
    use similar_asserts::assert_eq;

    use super::*;

    /// 32×32 的远近,(x, y) 处按 `near` 定近不近。
    fn blocked(
        near: impl Fn(usize, usize) -> bool,
    ) -> Blocked {
        let deep: Vec<f32> = (0..32 * 32)
            .map(|i| {
                if near(i % 32, i / 32) { 0.9 } else { 0.1 }
            })
            .collect();
        Blocked::of(&deep, 32, 0.5)
    }

    #[test]
    fn a_rectangle_knows_how_much_of_it_is_blocked() {
        let half = blocked(|x, _| x >= 16);
        let all = |from, to| half.share(from, to);
        assert_eq!(all(Vec2::ZERO, Vec2::ONE), 0.5);
        assert_eq!(
            all(Vec2::ZERO, Vec2::new(0.5, 1.0)),
            0.0
        );
        assert_eq!(
            all(Vec2::new(0.5, 0.0), Vec2::ONE),
            1.0
        );
        assert_eq!(
            all(
                Vec2::new(0.25, 0.25),
                Vec2::new(0.75, 0.5)
            ),
            0.5
        );
    }

    /// 与一格一格数的结果一样。
    #[test]
    fn the_table_agrees_with_counting() {
        let near =
            |x: usize, y: usize| (x * 7 + y * 5) % 11 < 4;
        let table = blocked(near);
        for (x0, y0, x1, y1) in
            [(0, 0, 8, 8), (1, 2, 4, 7), (6, 0, 7, 1)]
        {
            let counted = (y0..y1)
                .flat_map(|y| (x0..x1).map(move |x| (x, y)))
                .filter(|(x, y)| near(x * 4, y * 4))
                .count();
            let corner = |x: usize, y: usize| {
                Vec2::new(x as f32, y as f32) / 8.0
            };
            let share =
                table.share(corner(x0, y0), corner(x1, y1));
            let area = (x1 - x0) * (y1 - y0);
            assert_eq!(share, counted as f32 / area as f32);
        }
    }

    /// 出了封面、没有大小的长方形也有个数,不越界。
    #[test]
    fn rectangles_outside_the_cover_are_harmless() {
        let table = blocked(|_, _| true);
        for (from, to) in [
            (Vec2::splat(-3.0), Vec2::splat(-2.0)),
            (Vec2::splat(2.0), Vec2::splat(3.0)),
            (Vec2::splat(0.5), Vec2::splat(0.5)),
        ] {
            assert_eq!(table.share(from, to), 1.0);
        }
    }
}
