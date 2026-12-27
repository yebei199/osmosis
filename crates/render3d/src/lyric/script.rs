//! 此刻从哪一句去哪一句,哪几句连成一段。纯函数,只看行表与播放位置:
//! 暂停、拖动、跳转都不用另外处理(docs/adr/0047 规则 3)。

use crate::curve::smoothstep;
use crate::seam::Verse;

/// 一颗粒子飞过去要多久,秒。
pub(crate) const FLY: f32 = 1.15;
/// 一句从左到右写完,最左和最右那颗起飞差多久,秒。
pub(crate) const SPAN: f32 = 0.45;
/// 每颗粒子自己的那点先后,最多差这么久,秒。
pub(crate) const LAG: f32 = 0.5;
/// 一句从起飞到全部到位,秒。
pub(crate) const FLIGHT: f32 = FLY + SPAN + LAG;

/// 一句提前这么久起飞,开口时大半已经拼好。
pub(crate) const LEAD: f32 = 0.55;
const LEAD_MS: i64 = (LEAD * 1_000.0) as i64;
/// 下一句在这么久之内开始就直接接过去,不先飞回封面。
const BRIDGE_MS: i64 = 2_500;
/// 一句至少留这么久(从起飞算):平台给的结束时刻可能
/// 早得字还没拼齐。
const WRITTEN_MS: i64 = ((FLY + SPAN) * 1_000.0) as i64;
/// 还没有任何一句起飞:早已停稳,不是刚要动。
const SETTLED: f32 = 60.0;
/// 表里没说什么时候唱完的最后一句,当它唱这么久,秒。
const LINGER: f32 = 8.0;

/// 下一句开口前这么久挂出来,毫秒。
const HUNG_MS: i64 = 5_000;
/// 挂出来用几秒淡入。
const HUNG_FADE: f32 = 0.6;
/// 台上有字时,换场从几秒到几秒之间淡入下一句(按 [`Stage::since`])。
const HUNG_AFTER: [f32; 2] = [0.25, 0.9];

/// 空当至少这么长才旋开,毫秒。
const WHIRL_GAP_MS: i64 = 8_000;
/// 空当开始后多久起旋,毫秒;开头那段晚一些,先让人看清封面。
const WHIRL_WAIT_MS: i64 = 1_000;
const WHIRL_INTRO_MS: i64 = 3_000;
/// 旋开、收回各用几秒;下一句起飞前几秒开始收。
const WHIRL_SECS: f32 = 3.0;
const GATHER_AHEAD: f32 = 4.0;

/// 粒子从 `from` 去 `to`,`None` 是封面;已经走了 `since` 秒。
/// 快歌里句子隔得比 [`FLIGHT`] 近,这时 `since` 走得比钟快,赶在下一句起飞前到齐。
/// 两个下标都指进传给 [`stage`] 的那张表。
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Stage {
    pub from: Option<usize>,
    pub to: Option<usize>,
    pub since: f32,
}

/// 行表可以乱序、重叠,结束时刻可以缺席(等于开始时刻)或不可信。
/// 没有字的行不唱,只表示上一句到此为止。
pub(crate) fn stage(
    verses: &[Verse],
    position_ms: i64,
) -> Stage {
    let Some(now) = latest(verses, |start| {
        takeoff(start) <= position_ms
    }) else {
        return Stage {
            from: None,
            to: None,
            since: SETTLED,
        };
    };
    let start = verses[now].start_ms;
    if let Some(leave) = leaves(verses, now)
        && leave <= position_ms
        && next_after(verses, start)
            .is_none_or(|next| !bridged(leave, next))
    {
        return Stage {
            from: Some(now),
            to: None,
            since: seconds(leave, position_ms),
        };
    }
    let from = latest(verses, |other| other < start)
        .filter(|before| {
            leaves(verses, *before)
                .is_none_or(|leave| bridged(leave, start))
        });
    Stage {
        from,
        to: Some(now),
        since: seconds(takeoff(start), position_ms)
            * hurry(verses, start),
    }
}

/// 下一个起飞的句子;同时开始的取表里靠后的。
pub(crate) fn coming(
    verses: &[Verse],
    position_ms: i64,
) -> Option<usize> {
    verses
        .iter()
        .enumerate()
        .rev()
        .filter(|(_, verse)| {
            sung(verse)
                && takeoff(verse.start_ms) > position_ms
        })
        .min_by_key(|(_, verse)| verse.start_ms)
        .map(|(index, _)| index)
}

/// 提前挂出来的下一句,与挂出来几成(`0..=1`)。开口前太早时是 `None`。
pub(crate) fn hung(
    verses: &[Verse],
    position_ms: i64,
) -> Option<(usize, f32)> {
    let next = coming(verses, position_ms)?;
    let shows =
        verses[next].start_ms.saturating_sub(HUNG_MS);
    if position_ms < shows {
        return None;
    }
    let now = stage(verses, position_ms);
    let [from, to] = HUNG_AFTER;
    // 台上有字时等它让开,下一句原来那儿正要走一句过去。
    let clear = now
        .to
        .map_or(1.0, |_| smoothstep(from, to, now.since));
    let faded = smoothstep(
        0.0,
        HUNG_FADE,
        seconds(shows, position_ms),
    );
    Some((next, faded * clear))
}

/// 间奏里封面外圈旋开几成,`0..=1`。任何一句起飞时都是 0;没有能唱的句子恒为 0。
pub(crate) fn whirl(
    verses: &[Verse],
    position_ms: i64,
) -> f32 {
    if !verses.iter().any(sung) {
        return 0.0;
    }
    // 空当从哪起、从哪起旋。
    let last = latest(verses, |start| {
        takeoff(start) <= position_ms
    });
    let (from, opens) = match last {
        None => (0, WHIRL_INTRO_MS),
        Some(now) => match leaves(verses, now) {
            Some(leave) if leave <= position_ms => {
                (leave, leave.saturating_add(WHIRL_WAIT_MS))
            }
            _ => return 0.0,
        },
    };
    let opened = smoothstep(
        0.0,
        WHIRL_SECS,
        seconds(opens, position_ms),
    );
    let Some(next) = coming(verses, position_ms) else {
        return opened;
    };
    let until = takeoff(verses[next].start_ms);
    if until.saturating_sub(from) < WHIRL_GAP_MS {
        return 0.0;
    }
    let gathered = smoothstep(
        -GATHER_AHEAD,
        WHIRL_SECS - GATHER_AHEAD,
        seconds(until, position_ms),
    );
    opened * (1.0 - gathered)
}

/// 第 `at` 行是按开唱先后的第几个有字的句子,从 0 起。
pub(crate) fn ordinal(
    verses: &[Verse],
    at: usize,
) -> usize {
    let own = (verses[at].start_ms, at);
    verses
        .iter()
        .enumerate()
        .filter(|(index, verse)| {
            sung(verse) && (verse.start_ms, *index) < own
        })
        .count()
}

/// 一句在台上的起止:开唱与交给下一句(或散场),秒。
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Stay {
    /// 行表里的下标。
    pub verse: usize,
    pub from: f32,
    pub to: f32,
}

/// 连着唱的一段:句与句直接接过去,中间台上不空。
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Section {
    /// 按开唱先后排,至少一句。
    pub stays: Vec<Stay>,
    /// 末句会散场。表里没说的话它一直留在台上。
    pub ends: bool,
}

/// 整首歌分成几段,按先后排。哪几句算连着,与 [`stage`] 是同一条规矩。
pub(crate) fn sections(verses: &[Verse]) -> Vec<Section> {
    let mut order: Vec<usize> = (0..verses.len())
        .filter(|at| sung(&verses[*at]))
        .collect();
    order.sort_by_key(|at| verses[*at].start_ms);
    // 同时开始的只有表里靠后的那句上台。
    order.dedup_by(|later, kept| {
        let same = verses[*later].start_ms
            == verses[*kept].start_ms;
        if same {
            *kept = *later;
        }
        same
    });

    let mut sections = Vec::new();
    let mut stays = Vec::new();
    for (at, verse) in order.iter().copied().enumerate() {
        let leave = leaves(verses, verse);
        let next = order
            .get(at + 1)
            .map(|next| verses[*next].start_ms)
            .filter(|next| {
                leave.is_none_or(|leave| {
                    bridged(leave, *next)
                })
            });
        let from = seconds(0, verses[verse].start_ms);
        stays.push(Stay {
            verse,
            from,
            to: next
                .or(leave)
                .map_or(from + LINGER, |to| seconds(0, to)),
        });
        if next.is_none() {
            sections.push(Section {
                stays: std::mem::take(&mut stays),
                ends: leave.is_some(),
            });
        }
    }
    sections
}

fn sung(verse: &Verse) -> bool {
    !verse.text.trim().is_empty()
}

fn takeoff(start: i64) -> i64 {
    start.saturating_sub(LEAD_MS)
}

fn bridged(leave: i64, next: i64) -> bool {
    next.saturating_sub(leave) <= BRIDGE_MS
}

fn seconds(from: i64, to: i64) -> f32 {
    to.saturating_sub(from) as f32 / 1_000.0
}

/// `start` 那一句要飞得比平常快几倍,才赶得及下一句。
fn hurry(verses: &[Verse], start: i64) -> f32 {
    next_after(verses, start).map_or(1.0, |next| {
        (FLIGHT / seconds(start, next)).max(1.0)
    })
}

/// 开始时刻合条件的句子里最晚的一句;同时开始的取表里靠后的。
fn latest(
    verses: &[Verse],
    fits: impl Fn(i64) -> bool,
) -> Option<usize> {
    verses
        .iter()
        .enumerate()
        .filter(|(_, verse)| {
            sung(verse) && fits(verse.start_ms)
        })
        .max_by_key(|(_, verse)| verse.start_ms)
        .map(|(index, _)| index)
}

/// `start` 之后最早开始的一句。
fn next_after(verses: &[Verse], start: i64) -> Option<i64> {
    verses
        .iter()
        .filter(|verse| sung(verse))
        .map(|verse| verse.start_ms)
        .filter(|next| *next > start)
        .min()
}

/// 第 `index` 句什么时候该散。`None` 是表里没说,留到下一句。
fn leaves(verses: &[Verse], index: usize) -> Option<i64> {
    let start = verses[index].start_ms;
    let blank = verses
        .iter()
        .filter(|verse| !sung(verse))
        .map(|verse| verse.start_ms);
    let earliest =
        takeoff(start).saturating_add(WRITTEN_MS);
    std::iter::once(verses[index].end_ms)
        .chain(blank)
        .filter(|end| *end > start)
        .min()
        .map(|end| end.max(earliest))
}

#[cfg(test)]
mod tests;
