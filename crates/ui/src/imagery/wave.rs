//! 播放条上那排网点:一列列圆点从中线往上下长,这一段越响,这一列的点越大、越多(docs/adr/0050)。
//!
//! 画成一张只有透明度的图,颜色由界面上。放过的与没放到的各画一张,进度往前走时界面只挪
//! 两张图的裁剪边,图不重画。

use slint::{
    ComponentHandle as _, Image, Model as _, Rgba8Pixel,
    SharedPixelBuffer,
};

use super::halftone::stamp;
use crate::{MainWindow, Waveform};

/// 没有数据时每一列都是这么响。
const FLAT: f32 = 0.34;
/// 点最大占一格的多少(半径 / 格宽)。
const FULL: f32 = 0.46;
/// 正中那颗最小也有这么大(半径 / 格宽),静音处仍是一条看得见的点线。
const SEED: f32 = 0.2;
/// 没放到的点小一号。
const AHEAD: f32 = 0.78;
/// 比这还小的点只是灰尘,不画。
const DUST: f32 = 0.15;

/// 一排网点的格子:几列、几行(单数)、一格几个物理像素。
#[derive(Clone, Copy)]
struct Grid {
    columns: usize,
    rows: usize,
    cell: usize,
}

/// 接上界面取图的那个回调。
pub fn bind(ui: &MainWindow) {
    ui.global::<Waveform>().on_dots(
        |levels, columns, rows, cell, played, growth| {
            let side =
                |n: i32| usize::try_from(n).unwrap_or(0);
            let grid = Grid {
                columns: side(columns),
                rows: side(rows),
                cell: side(cell),
            };
            let levels: Vec<f32> = levels.iter().collect();
            Image::from_rgba8(print(
                &heights(&levels, grid.columns, growth),
                grid,
                played,
            ))
        },
    );
}

/// 每一列有多响。`growth` 从 0 到 1:从每列一样大长成这首歌的起伏。
fn heights(
    levels: &[f32],
    columns: usize,
    growth: f32,
) -> Vec<f32> {
    if levels.is_empty() {
        return vec![FLAT; columns];
    }
    audio::loudness::resample(levels, columns)
        .into_iter()
        .map(|level| FLAT + (level - FLAT) * growth)
        .collect()
}

/// 离中线 `step` 行的那颗点多大(半径 / 格宽)。响到这一行才有,越响越大。
fn radius(level: f32, step: usize, reach: usize) -> f32 {
    let filled = (level * reach as f32 - step as f32)
        .clamp(0.0, 1.0);
    let grown = FULL * (0.6 + 0.4 * level) * filled.sqrt();
    if step == 0 { grown.max(SEED) } else { grown }
}

fn print(
    heights: &[f32],
    grid: Grid,
    played: bool,
) -> SharedPixelBuffer<Rgba8Pixel> {
    let width = grid.columns * grid.cell;
    let mut mask = SharedPixelBuffer::new(
        width as u32,
        (grid.rows * grid.cell) as u32,
    );
    let pixels = mask.make_mut_slice();
    let middle = grid.rows / 2;
    let size = if played { 1.0 } else { AHEAD };
    for (column, level) in heights.iter().enumerate() {
        for row in 0..grid.rows {
            let radius = size
                * radius(
                    *level,
                    row.abs_diff(middle),
                    middle + 1,
                );
            if radius >= DUST {
                stamp(
                    pixels,
                    width,
                    grid.cell,
                    (column * grid.cell, row * grid.cell),
                    radius * grid.cell as f32,
                );
            }
        }
    }
    mask
}

#[cfg(test)]
mod tests {
    use super::*;

    const GRID: Grid = Grid {
        columns: 4,
        rows: 5,
        cell: 10,
    };

    /// 一列里各行印了多少墨。
    fn ink(
        mask: &SharedPixelBuffer<Rgba8Pixel>,
        column: usize,
    ) -> Vec<u32> {
        let width = mask.width() as usize;
        (0..GRID.rows)
            .map(|row| {
                (0..GRID.cell * GRID.cell)
                    .map(|spot| {
                        let x = column * GRID.cell
                            + spot % GRID.cell;
                        let y = row * GRID.cell
                            + spot / GRID.cell;
                        u32::from(
                            mask.as_slice()[y * width + x]
                                .a,
                        )
                    })
                    .sum()
            })
            .collect()
    }

    /// 越响的列点越多、越大,上下对称;静音处中线上仍有一颗。
    #[test]
    fn a_louder_column_has_more_and_bigger_dots() {
        let mask = print(&[0.0, 0.4, 0.8, 1.0], GRID, true);
        let columns: Vec<Vec<u32>> = (0..4)
            .map(|column| ink(&mask, column))
            .collect();
        let dots = |column: &[u32]| {
            column.iter().filter(|ink| **ink > 0).count()
        };
        assert_eq!(
            columns
                .iter()
                .map(|column| dots(column))
                .collect::<Vec<_>>(),
            [1, 3, 5, 5]
        );
        for column in &columns {
            assert_eq!(column[0], column[4]);
            assert_eq!(column[1], column[3]);
            assert!(column[2] >= column[1]);
        }
        for pair in columns.windows(2) {
            assert!(pair[0][2] < pair[1][2], "{columns:?}");
        }
    }

    /// 没放到的点小一号,位置不变。
    #[test]
    fn dots_ahead_are_smaller() {
        let heights = [1.0; 4];
        let played = ink(&print(&heights, GRID, true), 0);
        let ahead = ink(&print(&heights, GRID, false), 0);
        for (played, ahead) in played.iter().zip(&ahead) {
            assert!(*ahead > 0 && ahead < played);
        }
    }

    /// 没有数据:每一列一样大,与长到几成无关。
    #[test]
    fn without_data_every_column_is_the_same() {
        for growth in [0.0, 0.5, 1.0] {
            let heights = heights(&[], 4, growth);
            let mask = print(&heights, GRID, true);
            let first = ink(&mask, 0);
            assert!(first[2] > 0);
            for column in 1..4 {
                assert_eq!(ink(&mask, column), first);
            }
        }
    }

    /// 从平的长起:起点与没有数据时一模一样,终点就是这首歌的响度,半路在正中间。
    #[test]
    fn the_wave_grows_out_of_the_flat_line() {
        let song = [0.0, 0.0, 1.0, 1.0];
        assert_eq!(heights(&song, 4, 0.0), [FLAT; 4]);
        assert_eq!(heights(&song, 4, 1.0), song);
        let halfway = heights(&song, 2, 0.5);
        assert!((halfway[0] - FLAT / 2.0).abs() < 1e-6);
        assert!(
            (halfway[1] - (1.0 + FLAT) / 2.0).abs() < 1e-6
        );
    }

    /// 图正好是那么多格:一格占整数个物理像素,摆上去不缩放。
    #[test]
    fn the_picture_is_exactly_the_grid() {
        let mask = print(&[0.5; 4], GRID, true);
        assert_eq!((mask.width(), mask.height()), (40, 50));
        let empty = Grid {
            columns: 0,
            rows: 0,
            cell: 0,
        };
        assert_eq!(print(&[], empty, true).width(), 0);
    }
}
