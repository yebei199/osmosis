//! 把听到的首拍修成一排小节。模型会漏拍、会在小节中间多听出一个首拍,
//! 没有稳定拍子的地方给出的小节全是乱的;这里拿整首歌的步子去对,对不上的如实说没有拍子。

use std::num::NonZeroU8;

use super::peaks::Heard;

/// 与平常的小节差多少还算同一种,按平常小节的长度算。拆开、并起来的也用它。
const TOLERANCE: f64 = 0.12;
/// 拍点离它该在的位置多远还算对得上,按一拍算。
const OFF_BEAT: f64 = 0.15;
/// 几成拍点对得上才算这种分法成立。
const AGREEING: f64 = 0.75;
/// 一个小节可能有几拍,从少到多地试。
const DIVISIONS: [u8; 7] = [2, 3, 4, 5, 6, 7, 8];
/// 并掉听错的首拍时,最多往后看几个小节。
const LOOK_AHEAD: f64 = 4.0;
/// 比较时刻时的余量,半帧。
const EPSILON: f64 = 0.01;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Span {
    pub(super) start: f64,
    pub(super) end: f64,
    /// 一个小节均分成几拍;没有稳定拍子的是 `None`。
    pub(super) beats: Option<NonZeroU8>,
}

/// 这首歌平常的小节:多长,几拍。
#[derive(Clone, Copy, Debug)]
struct Usual {
    length: f64,
    beats: NonZeroU8,
}

/// 从 0 到 `end` 首尾相接地铺满。
pub(super) fn repair(heard: &Heard, end: f64) -> Vec<Span> {
    let mut grid = Grid(Vec::new());
    if let Some(usual) = usual(heard) {
        walk(heard, usual, end, &mut grid);
    }
    grid.free(end);
    grid.0
}

/// 从一个首拍走到下一个信得过的首拍。
fn walk(
    heard: &Heard,
    usual: Usual,
    end: f64,
    grid: &mut Grid,
) {
    let Heard { beats, downs } = heard;
    let mut at = 0;
    while at + 1 < downs.len() {
        let start = downs[at];
        grid.free(start);
        // 只并乱的:碰到一个自己就正好的小节就停,不把它卷进来
        let found = (at + 1..downs.len())
            .take_while(|&next| {
                next == at + 1
                    || downs[next] - start
                        < LOOK_AHEAD * usual.length
                        && usual.bars(
                            downs[next - 1],
                            downs[next],
                        ) != Some(1)
            })
            .find_map(|next| {
                let bars =
                    usual.bars(start, downs[next])?;
                (bars == 1 && next == at + 1
                    || usual.agrees(
                        beats,
                        start,
                        downs[next],
                        bars,
                    ))
                .then_some((next, bars))
            });
        if let Some((next, bars)) = found {
            grid.bars(downs[next], bars, usual.beats);
            at = next;
        } else {
            at += 1;
        }
    }
    // 最后一个首拍后面没有首拍了,只能信它也是平常的一个小节
    if let Some(&last) = downs.last() {
        grid.free(last);
        if last + usual.length <= end {
            grid.bars(last + usual.length, 1, usual.beats);
        }
    }
}

impl Usual {
    /// 从 `start` 到 `end` 约等于几个小节。不接近整数个就是 `None`。
    fn bars(&self, start: f64, end: f64) -> Option<u32> {
        let ratio = (end - start) / self.length;
        let bars = ratio.round().max(1.0);
        ((ratio - bars).abs() <= TOLERANCE)
            .then_some(bars as u32)
    }

    /// 当成 `bars` 个小节均分之后,中间听到的拍点大多落在该在的地方。
    /// 分法不必就是这首歌的:同一首里模型常常一段报整拍、一段报半拍,或三拍四拍来回变。
    fn agrees(
        &self,
        heard: &[f64],
        start: f64,
        end: f64,
        bars: u32,
    ) -> bool {
        let bar = (end - start) / f64::from(bars);
        let inside =
            within(heard, start + 2.0 * EPSILON, end);
        let places: Vec<f64> = inside
            .iter()
            .map(|at| (at - start) / bar)
            .collect();
        let beats = f64::from(self.beats.get());
        [beats, 2.0 * beats, 3.0, 4.0]
            .into_iter()
            .any(|beats| on_grid(&places, beats))
    }
}

/// 平常的小节是占去这首歌最多时间的那一种。不用中位数:乱的地方小节碎、个数多,
/// 能把中位数拉到哪种小节都不是的长度上。
fn usual(heard: &Heard) -> Option<Usual> {
    let bars: Vec<Listened> = heard
        .downs
        .array_windows()
        .map(|&[start, end]| Listened {
            start,
            length: end - start,
            beats: within(&heard.beats, start, end),
        })
        .collect();
    let time = |bars: &[&Listened]| -> f64 {
        bars.iter().map(|bar| bar.length).sum()
    };
    bars.iter()
        .filter_map(|bar| {
            let same = alike(&bars, bar.length);
            // 漏听一个首拍就成了两倍长,也是旁证,但不如正好一个的硬
            let doubled = alike(&bars, 2.0 * bar.length);
            let support =
                time(&same) + time(&doubled) / 2.0;
            Some((support, settle(&same)?))
        })
        .max_by(|(a, _), (b, _)| a.total_cmp(b))
        .map(|(_, usual)| usual)
}

/// 两个相邻首拍之间的那一段。
struct Listened<'a> {
    start: f64,
    length: f64,
    beats: &'a [f64],
}

fn alike<'a>(
    bars: &'a [Listened<'a>],
    length: f64,
) -> Vec<&'a Listened<'a>> {
    bars.iter()
        .filter(|bar| {
            (bar.length - length).abs()
                <= TOLERANCE * length
        })
        .collect()
}

/// 从一批差不多长的小节定出长度与拍数。
fn settle(bars: &[&Listened]) -> Option<Usual> {
    // 一拍的小节不成小节:那是把每个拍点都当成了首拍
    let counted = median(
        bars.iter().map(|bar| bar.beats.len() as f64),
    )?;
    if counted < 2.0 {
        return None;
    }
    // 漏拍会把数出来的拍数拉低,所以先看拍点都落在几等分的格子上
    let places: Vec<f64> =
        bars.iter()
            .flat_map(|bar| {
                bar.beats.iter().skip(1).map(|beat| {
                    (beat - bar.start) / bar.length
                })
            })
            .collect();
    let beats = DIVISIONS
        .into_iter()
        .find(|&beats| on_grid(&places, f64::from(beats)))
        .unwrap_or(counted as u8);
    Some(Usual {
        length: median(bars.iter().map(|bar| bar.length))?,
        beats: NonZeroU8::new(beats)?,
    })
}

/// `places` 里的位置(一个小节是 1)大多落在 `beats` 等分的格子上。
fn on_grid(places: &[f64], beats: f64) -> bool {
    let fitting = places
        .iter()
        .map(|place| place * beats)
        .filter(|at| (at - at.round()).abs() <= OFF_BEAT)
        .count();
    fitting as f64 >= AGREEING * places.len() as f64
}

fn median(
    values: impl Iterator<Item = f64>,
) -> Option<f64> {
    let mut values: Vec<f64> = values.collect();
    values.sort_by(f64::total_cmp);
    values.get(values.len() / 2).copied()
}

/// `[from, to)` 里的那些拍点。
fn within(beats: &[f64], from: f64, to: f64) -> &[f64] {
    let first =
        beats.partition_point(|&at| at < from - EPSILON);
    let last =
        beats.partition_point(|&at| at < to - EPSILON);
    &beats[first.min(last)..last]
}

/// 正在铺的那一排,首尾相接。
struct Grid(Vec<Span>);

impl Grid {
    fn end(&self) -> f64 {
        self.0.last().map_or(0.0, |span| span.end)
    }

    /// 到 `until` 为止都没有稳定拍子。与前面没有拍子的连成一段。
    fn free(&mut self, until: f64) {
        let start = self.end();
        if until - start < EPSILON {
            return;
        }
        match self.0.last_mut() {
            Some(last) if last.beats.is_none() => {
                last.end = until;
            }
            _ => self.0.push(Span {
                start,
                end: until,
                beats: None,
            }),
        }
    }

    /// 到 `until` 为止均分成 `count` 个小节。
    fn bars(
        &mut self,
        until: f64,
        count: u32,
        beats: NonZeroU8,
    ) {
        let start = self.end();
        let length = (until - start) / f64::from(count);
        for bar in 0..count {
            let begin = self.end();
            self.0.push(Span {
                start: begin,
                end: if bar + 1 == count {
                    until
                } else {
                    start + length * f64::from(bar + 1)
                },
                beats: Some(beats),
            });
        }
    }
}

#[cfg(test)]
mod tests;
