//! 混在原文里的中文译文(ADR 0045)。单看一行分不出是译文还是唱词,
//! 要看整首的排法:译文一句跟一句,真唱的中文成段出现。

use super::language::Tally;
use crate::LyricLineDto;

/// 至少配上这么多对才谈得上「排法」,再少可能只是碰巧相邻。
const MIN_PAIRS: usize = 3;

/// 中文行里落单的(不紧跟在一句外文后面)最多占这个百分比。
const STRAY_PERCENT: usize = 20;

/// 一行在整首里是什么。
#[derive(Clone, Copy, PartialEq, Eq)]
enum Role {
    /// 原文。`glossed`:紧跟着它有一行译文。
    Original { glossed: bool },
    /// 紧跟在一行原文后面的中文行。
    Gloss,
    /// 没有原文可跟的中文行。
    Stray,
    /// 署名、空行、只有标点的行。
    Aside,
}

/// 整首是一行外文、一行中文地排的,去掉那些中文行,它们占的时间归原文 ——
/// 不然原文只亮到译文开始;不是这么排的,原样还回去。
pub(super) fn without_interleaved_glosses(
    lines: Vec<LyricLineDto>,
) -> Vec<LyricLineDto> {
    let tallies: Vec<Tally> = lines
        .iter()
        .map(|line| Tally::of(&line.text))
        .collect();
    let roles = roles(&lines, &tallies);
    if !is_bilingual(&roles, &tallies) {
        return lines;
    }

    let mut kept: Vec<LyricLineDto> = Vec::new();
    for (line, role) in lines.into_iter().zip(roles) {
        if role != Role::Gloss {
            kept.push(line);
            continue;
        }
        if let Some(original) = kept.last_mut() {
            // 译文没给结束时刻,原文的也就不知道:照契约写成与开始相同
            original.end_ms = if line.end_ms > line.start_ms
            {
                original.end_ms.max(line.end_ms)
            } else {
                original.start_ms
            };
        }
    }
    kept
}

/// 逐行认身份。日文歌的原文里有只含汉字的行,所以那里没有原文可跟的
/// 中文行先当成原文,看它后面有没有译文。
fn roles(
    lines: &[LyricLineDto],
    tallies: &[Tally],
) -> Vec<Role> {
    let han_originals =
        tallies.iter().sum::<Tally>().is_japanese();
    let labelled: Vec<bool> = lines
        .iter()
        .zip(tallies)
        .map(|(line, tally)| {
            tally.is_han() && has_label(&line.text)
        })
        .collect();
    // 「标签:内容」成片出现的是署名;单独一行、又跟着原文的是带冒号的译文
    let credit = |index: usize, follows: bool| {
        labelled[index]
            && (!follows
                || index
                    .checked_sub(1)
                    .is_some_and(|before| labelled[before])
                || labelled
                    .get(index + 1)
                    .is_some_and(|after| *after))
    };

    let mut roles: Vec<Role> =
        Vec::with_capacity(lines.len());
    // 上一行原文,还没配上译文
    let mut open: Option<usize> = None;
    for (index, tally) in tallies.iter().enumerate() {
        let role = if tally.total() == 0
            || credit(index, open.is_some())
        {
            open = None;
            Role::Aside
        } else if !tally.is_han() {
            open = Some(index);
            Role::Original { glossed: false }
        } else if let Some(original) = open.take() {
            roles[original] =
                Role::Original { glossed: true };
            Role::Gloss
        } else if han_originals {
            open = Some(index);
            Role::Original { glossed: false }
        } else {
            Role::Stray
        };
        roles.push(role);
    }

    for (role, tally) in roles.iter_mut().zip(tallies) {
        if tally.is_han()
            && *role == (Role::Original { glossed: false })
        {
            *role = Role::Stray;
        }
    }
    roles
}

/// 过半的外文行紧跟着一行中文,而中文行几乎都有外文可跟。第一行中文就没有
/// 外文可跟的不算:那多半是中文歌,隔行夹着外文的帮腔。
fn is_bilingual(roles: &[Role], tallies: &[Tally]) -> bool {
    let count = |wanted: &dyn Fn(Role, &Tally) -> bool| {
        roles
            .iter()
            .zip(tallies)
            .filter(|(role, tally)| wanted(**role, tally))
            .count()
    };
    let foreign = count(&|role, tally| {
        matches!(role, Role::Original { .. })
            && !tally.is_han()
    });
    let glossed = count(&|role, tally| {
        role == Role::Original { glossed: true }
            && !tally.is_han()
    });
    let stray = count(&|role, _| role == Role::Stray);
    let han = count(&|role, tally| {
        role != Role::Aside && tally.is_han()
    });
    let opens_with_stray = roles
        .iter()
        .find(|role| {
            matches!(role, Role::Gloss | Role::Stray)
        })
        .is_some_and(|role| *role == Role::Stray);

    glossed >= MIN_PAIRS
        && glossed * 2 > foreign
        && stray * 100 <= han * STRAY_PERCENT
        && !opens_with_stray
}

/// 「标签:内容」的样子,两边都有字。
fn has_label(text: &str) -> bool {
    text.split_once([':', '：']).is_some_and(
        |(label, content)| {
            !label.trim().is_empty()
                && !content.trim().is_empty()
        },
    )
}

#[cfg(test)]
mod tests;
