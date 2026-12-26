//! 画出来印在海报上的图形(docs/adr/0044):每日推荐印今天的月与日;不讲某张封面的页,
//! 和这一批里一张封面都没有的页,各印自己的标志。
//!
//! 与封面走同一条路:交出一份 [`Halftone`],显卡照它实时印,没有显卡的端印成静止蒙版。
//! 图形直接在浓度网格上画,坐标以格计、原点在图形正中;宽版式一格约等于一颗点。

use super::halftone::Halftone;
use super::palette::Hue;
use super::tone::duotone;
use crate::ToneSet;

/// 图形的正中落在网格的哪里。竖向是印得出来的那一条的中线,横向靠右、躲开散开的那一段。
/// `hero.slint` 的 `figure-centre` 按它摆字与波纹,两处手工对齐。
const CENTRE: (f32, f32) = (49.0, 26.0);

/// 海报上印的一个图形。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Figure {
    Date { month: u32, day: u32 },
    Mark(Mark),
}

/// 哪一页的标志。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    Downloads,
    Profile,
    Settings,
    Blocked,
    Radio,
    Liked,
    Recent,
    Playlists,
}

impl Figure {
    pub fn halftone(self) -> Halftone {
        Halftone::drawn(|x, y| {
            let (x, y) = (x - CENTRE.0, y - CENTRE.1);
            match self {
                Self::Date { month, day } => {
                    date(month, day, x, y)
                }
                Self::Mark(mark) if mark.covers(x, y) => {
                    1.0
                }
                Self::Mark(_) => 0.0,
            }
        })
    }

    /// 图形自己带的颜色。日期没有:它跟着今天的歌走。
    pub fn tones(self) -> Option<ToneSet> {
        match self {
            Self::Date { .. } => None,
            Self::Mark(mark) => Some(mark.tones()),
        }
    }
}

// ── 日期 ──

const DIGIT_WIDE: usize = 10;
const DIGIT_TALL: usize = 13;
/// 两个数字之间、上下两行之间各空几格。
const GAP: usize = 2;
/// 月印得比日淡:两行一样重的话,读着像一个四位数。
const MONTH_INK: f32 = 0.55;

/// 月在上、日在下,各两位。竖着摞才放得下这么大的字,窄屏的海报上也认得出。
fn date(month: u32, day: u32, x: f32, y: f32) -> f32 {
    let half = GAP as f32 / 2.0;
    if y < 0.0 {
        let top = -half - DIGIT_TALL as f32;
        pair(month, x, y - top) * MONTH_INK
    } else {
        pair(day, x, y - half)
    }
}

/// 两位数。`x` 从正中算起,`y` 从字顶算起。
fn pair(number: u32, x: f32, y: f32) -> f32 {
    let half = GAP as f32 / 2.0;
    let (digit, column) = if x < 0.0 {
        (number / 10 % 10, x + half + DIGIT_WIDE as f32)
    } else {
        (number % 10, x - half)
    };
    let inside = (0.0..DIGIT_WIDE as f32).contains(&column)
        && (0.0..DIGIT_TALL as f32).contains(&y);
    if !inside {
        return 0.0;
    }
    let row = DIGITS[digit as usize][y as usize];
    if row.as_bytes()[column as usize] == b'#' {
        1.0
    } else {
        0.0
    }
}

/// 笔画三格粗、中间的空两格以上:再细,印成点就断了或者糊成一团。
#[rustfmt::skip]
const DIGITS: [[&str; DIGIT_TALL]; 10] = [
    [
        ".########.",
        "##########",
        "##########",
        "###....###",
        "###....###",
        "###....###",
        "###....###",
        "###....###",
        "###....###",
        "###....###",
        "##########",
        "##########",
        ".########.",
    ],
    [
        "...####...",
        ".######...",
        ".######...",
        "....###...",
        "....###...",
        "....###...",
        "....###...",
        "....###...",
        "....###...",
        "....###...",
        ".########.",
        ".########.",
        ".########.",
    ],
    [
        ".########.",
        "##########",
        "##########",
        ".......###",
        ".......###",
        ".#########",
        "##########",
        "#########.",
        "###.......",
        "###.......",
        "##########",
        "##########",
        "##########",
    ],
    [
        ".########.",
        "##########",
        "##########",
        ".......###",
        ".......###",
        "..########",
        "..########",
        "..########",
        ".......###",
        ".......###",
        "##########",
        "##########",
        ".########.",
    ],
    [
        "###....###",
        "###....###",
        "###....###",
        "###....###",
        "###....###",
        "##########",
        "##########",
        "##########",
        ".......###",
        ".......###",
        ".......###",
        ".......###",
        ".......###",
    ],
    [
        "##########",
        "##########",
        "##########",
        "###.......",
        "###.......",
        "#########.",
        "##########",
        ".#########",
        ".......###",
        ".......###",
        "##########",
        "##########",
        ".########.",
    ],
    [
        ".########.",
        "##########",
        "##########",
        "###.......",
        "###.......",
        "#########.",
        "##########",
        "##########",
        "###....###",
        "###....###",
        "##########",
        "##########",
        ".########.",
    ],
    [
        "##########",
        "##########",
        "##########",
        ".......###",
        "......####",
        "......###.",
        ".....####.",
        ".....###..",
        "....####..",
        "....###...",
        "...####...",
        "...###....",
        "...###....",
    ],
    [
        ".########.",
        "##########",
        "##########",
        "###....###",
        "###....###",
        "##########",
        ".########.",
        "##########",
        "###....###",
        "###....###",
        "##########",
        "##########",
        ".########.",
    ],
    [
        ".########.",
        "##########",
        "##########",
        "###....###",
        "###....###",
        "##########",
        "##########",
        ".#########",
        ".......###",
        ".......###",
        "##########",
        "##########",
        ".########.",
    ],
];

// ── 标志 ──

impl Mark {
    /// 铺底与印点的两个色相,OkLab 角度。铺底的那几个两两离得够远,一眼分得出是哪一页;
    /// 恒印标志的四页离得最远,其余的只在没有封面时露面,插在它们之间。
    fn hues(self) -> (f64, f64) {
        match self {
            Self::Downloads => (195.0, 150.0),
            Self::Settings => (250.0, 290.0),
            Self::Radio => (295.0, 350.0),
            Self::Profile => (335.0, 20.0),
            Self::Blocked => (28.0, 65.0),
            Self::Liked => (2.0, 45.0),
            Self::Recent => (70.0, 100.0),
            Self::Playlists => (115.0, 160.0),
        }
    }

    pub fn tones(self) -> ToneSet {
        let (field, print) = self.hues();
        duotone(Hue::new(field), Hue::new(print))
    }

    /// 离正中 `x` 格、`y` 格(往下为正)的那一点在不在图形里。
    fn covers(self, x: f32, y: f32) -> bool {
        match self {
            Self::Downloads => in_tray_arrow(x, y),
            Self::Profile => in_bust(x, y),
            Self::Settings => in_gear(x, y),
            Self::Blocked => in_ban(x, y),
            Self::Radio => in_waves(x, y),
            Self::Liked => in_heart(x, y),
            Self::Recent => in_clock(x, y),
            Self::Playlists => in_song_lines(x, y),
        }
    }
}

/// 箭头落进托盘。
fn in_tray_arrow(x: f32, y: f32) -> bool {
    let stem = x.abs() < 2.0 && (-11.0..0.0).contains(&y);
    let head =
        (-4.0..5.5).contains(&y) && x.abs() < 5.5 - y;
    let tray = x.abs() < 11.0
        && (3.5..11.0).contains(&y)
        && (y >= 7.5 || x.abs() >= 7.5);
    stem || head || tray
}

/// 圆头,半身从肩膀起被下沿切平。
fn in_bust(x: f32, y: f32) -> bool {
    let head = x.hypot(y + 5.5) < 5.0;
    let shoulders = y < 11.0
        && (x / 10.0).hypot((y - 11.0) / 9.0) < 1.0;
    head || shoulders
}

/// 八个齿,中间一个孔。
fn in_gear(x: f32, y: f32) -> bool {
    let tooth = ((y.atan2(x) * 8.0).cos() * 2.0 + 0.5)
        .clamp(0.0, 1.0);
    (3.8..8.0 + 3.0 * tooth).contains(&x.hypot(y))
}

/// 圆圈加一道斜杠。
fn in_ban(x: f32, y: f32) -> bool {
    let far = x.hypot(y);
    let slash =
        (x - y).abs() < 1.7 * std::f32::consts::SQRT_2;
    (7.8..11.2).contains(&far) || (far < 9.0 && slash)
}

/// 一个点往两边发出两道波。
fn in_waves(x: f32, y: f32) -> bool {
    let far = x.hypot(y);
    let sideways = x.abs() > y.abs() * 0.75;
    let wave = (5.0..7.4).contains(&far)
        || (9.4..11.8).contains(&far);
    far < 2.6 || (sideways && wave)
}

/// 心形线。正中往上挪一点,上下留的空才一样。
fn in_heart(x: f32, y: f32) -> bool {
    let (u, v) = (x / 9.8, 0.118 - y / 9.8);
    (u * u + v * v - 1.0).powi(3) < u * u * v * v * v
}

/// 表盘,指着三点。
fn in_clock(x: f32, y: f32) -> bool {
    let minute = x.abs() < 1.5 && (-6.0..1.5).contains(&y);
    let hour = y.abs() < 1.5 && (-1.5..5.5).contains(&x);
    (8.2..11.4).contains(&x.hypot(y)) || minute || hour
}

/// 三行字,右下角一个音符。
fn in_song_lines(x: f32, y: f32) -> bool {
    let line = |top: f32, end: f32| {
        (-11.0..end).contains(&x)
            && (top..top + 3.0).contains(&y)
    };
    line(-10.0, 11.0)
        || line(-2.5, 2.0)
        || line(5.0, -2.0)
        || in_note(x, y)
}

fn in_note(x: f32, y: f32) -> bool {
    let head = (x - 4.6).hypot(y - 6.6) < 3.6;
    let stem =
        (5.2..8.2).contains(&x) && (-2.5..6.6).contains(&y);
    let flag = (5.2..11.0).contains(&x)
        && (-2.5..0.5).contains(&y);
    head || stem || flag
}

#[cfg(test)]
mod tests {
    use similar_asserts::assert_eq;

    use super::*;

    const SIDE: usize = 64;
    const MARKS: [Mark; 8] = [
        Mark::Downloads,
        Mark::Profile,
        Mark::Settings,
        Mark::Blocked,
        Mark::Radio,
        Mark::Liked,
        Mark::Recent,
        Mark::Playlists,
    ];

    fn day(month: u32, day: u32) -> Vec<u8> {
        Figure::Date { month, day }.halftone().ink()
    }

    /// 有墨的那些格的 (列, 行, 浓度);淡底网不算。
    fn inked(ink: &[u8]) -> Vec<(usize, usize, u8)> {
        ink.iter()
            .enumerate()
            .filter(|(_, ink)| **ink > 40)
            .map(|(at, ink)| (at % SIDE, at / SIDE, *ink))
            .collect()
    }

    /// 整个图形都落在印得出来的那一块里:竖向是纸上那一条(第 10.24 到 42.24 格),
    /// 横向过了左边散开的那一段的大半,右边不出纸。
    #[test]
    fn every_figure_is_printed_whole() {
        let figures = MARKS
            .map(|mark| Figure::Mark(mark).halftone().ink())
            .into_iter()
            .chain([day(12, 26), day(3, 7), day(10, 30)]);
        for (index, ink) in figures.enumerate() {
            let cells = inked(&ink);
            assert!(
                cells.len() > 100,
                "第 {index} 个是空的"
            );
            for (column, row, _) in cells {
                assert!(
                    (36..63).contains(&column)
                        && (11..=41).contains(&row),
                    "第 {index} 个画到了第 {column} 列第 {row} 行"
                );
            }
        }
    }

    /// 图形摆在那一条的正中:上下留的空差不到两格。
    #[test]
    fn figures_sit_in_the_middle_of_the_band() {
        for mark in MARKS {
            let ink = Figure::Mark(mark).halftone().ink();
            let rows: Vec<usize> = inked(&ink)
                .into_iter()
                .map(|(_, row, _)| row)
                .collect();
            let top =
                *rows.iter().min().expect("有墨") as f32;
            let bottom = *rows.iter().max().expect("有墨")
                as f32
                + 1.0;
            let (above, below) =
                (top - 10.24, 42.24 - bottom);
            assert!(
                (above - below).abs() < 2.0,
                "{mark:?} 上面空 {above},下面空 {below}"
            );
        }
    }

    /// 十个数字两两差得出来:至少差出一段笔画(六格),印成点也不会认错。
    #[test]
    fn no_two_digits_look_alike() {
        let digits: Vec<_> =
            (0..10).map(|digit| day(1, digit)).collect();
        for (one, first) in digits.iter().enumerate() {
            for (other, second) in
                digits.iter().enumerate().skip(one + 1)
            {
                let apart = first
                    .iter()
                    .zip(second)
                    .filter(|(a, b)| a.abs_diff(**b) > 100)
                    .count();
                assert!(
                    apart >= 6,
                    "{one} 与 {other} 只差 {apart} 格"
                );
            }
        }
    }

    /// 上面是月、下面是日,十位在左;月印得淡,日印满。
    #[test]
    fn the_month_sits_above_the_day() {
        let changed = |was: Vec<u8>, now: Vec<u8>| {
            let cells: Vec<(usize, usize)> = was
                .iter()
                .zip(&now)
                .enumerate()
                .filter(|(_, (was, now))| was != now)
                .map(|(at, _)| (at % SIDE, at / SIDE))
                .collect();
            assert!(!cells.is_empty());
            cells
        };
        let all = |cells: &[(usize, usize)],
                   inside: &dyn Fn(
            usize,
            usize,
        ) -> bool| {
            cells.iter().all(|(x, y)| inside(*x, *y))
        };
        assert!(all(
            &changed(day(2, 22), day(12, 22)),
            &|x, y| x < 49 && y < 26
        ));
        assert!(all(
            &changed(day(2, 22), day(3, 22)),
            &|x, y| x >= 49 && y < 26
        ));
        assert!(all(
            &changed(day(2, 22), day(2, 12)),
            &|x, y| x < 49 && y >= 26
        ));
        assert!(all(
            &changed(day(2, 22), day(2, 23)),
            &|x, y| x >= 49 && y >= 26
        ));

        let ink = day(8, 8);
        let darkest = |rows: std::ops::Range<usize>| {
            ink[rows.start * SIDE..rows.end * SIDE]
                .iter()
                .max()
                .copied()
        };
        assert_eq!(darkest(26..64), Some(255));
        assert!(darkest(0..26) < Some(180));
    }

    /// 每一页的标志各有一个色相:恒印标志的四页两两隔开 45° 以上,全部算上也有 25°。
    #[test]
    fn each_page_has_a_colour_of_its_own() {
        let always = |mark: &Mark| {
            matches!(
                mark,
                Mark::Downloads
                    | Mark::Profile
                    | Mark::Settings
                    | Mark::Blocked
            )
        };
        for (index, one) in MARKS.iter().enumerate() {
            assert!(one.tones().tinted);
            for other in &MARKS[index + 1..] {
                let gap =
                    (one.hues().0 - other.hues().0).abs();
                let gap = gap.min(360.0 - gap);
                let least = if always(one) && always(other)
                {
                    45.0
                } else {
                    25.0
                };
                assert!(
                    gap >= least,
                    "{one:?} 与 {other:?} 只隔 {gap}°"
                );
            }
        }
    }

    /// 日期不带颜色,由今天的歌定;标志自己带。
    #[test]
    fn only_marks_bring_their_own_colour() {
        let date = Figure::Date { month: 1, day: 1 };
        assert!(date.tones().is_none());
        assert!(
            Figure::Mark(Mark::Blocked).tones().is_some()
        );
    }
}
