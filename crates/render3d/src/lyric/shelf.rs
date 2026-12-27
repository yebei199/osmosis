//! 备好的几句,按句留着。至多三句:正离场的、正在唱的、下一句。下一句提前备好,
//! 换句那一帧不用等。

use super::script::{self, FLIGHT};
use super::type_setting::{Setting, TypeSpec, Typesetter};
use crate::seam::Verse;

/// 提前多久备下一句,毫秒。
const AHEAD_MS: i64 = 1_500;

/// 动效停着时当作早已到位。
const LANDED: f32 = 60.0;

/// `L` 是一句备好之后的样子。
pub(crate) struct Shelf<L> {
    typesetter: Typesetter,
    verses: Vec<Verse>,
    spec: Option<TypeSpec>,
    lines: Vec<(usize, L)>,
}

impl<L> Shelf<L> {
    pub(crate) fn new(fonts: &[&'static [u8]]) -> Self {
        Self {
            typesetter: Typesetter::with_fonts(fonts),
            verses: Vec::new(),
            spec: None,
            lines: Vec::new(),
        }
    }

    /// 换了一份歌词。
    pub(crate) fn rehearse(&mut self, verses: &[Verse]) {
        self.verses = verses.to_vec();
        self.lines.clear();
    }

    pub(crate) fn verses(&self) -> &[Verse] {
        &self.verses
    }

    /// 备齐 `cue` 要的几句,用不上的放掉。`spec` 变了全部重来,`None` 是此刻没有字。
    ///
    /// `fits` 说还没上台的那句合不合用,不合用就重备;台上的照旧,半路换掉会跳。
    pub(crate) fn prepare(
        &mut self,
        spec: Option<TypeSpec>,
        cue: &Cue,
        fits: impl Fn(&L) -> bool,
        mut make: impl FnMut(&Setting, TypeSpec) -> L,
    ) {
        if std::mem::replace(&mut self.spec, spec) != spec {
            self.lines.clear();
        }
        let Some(spec) = spec else { return };
        self.lines.retain(|(verse, line)| {
            cue.plays(*verse)
                || (cue.ahead == Some(*verse) && fits(line))
        });
        let held: Vec<usize> =
            self.lines.iter().map(|(at, _)| *at).collect();
        for at in cue.missing(&held) {
            let verse = &self.verses[at];
            let setting = self.typesetter.set(
                &verse.text,
                verse.gloss.as_deref(),
                spec,
            );
            self.lines.push((at, make(&setting, spec)));
        }
    }

    /// 离场的与上场的,没有、没备好是 `None`。
    pub(crate) fn on_stage(
        &self,
        cue: &Cue,
    ) -> [Option<&L>; 2] {
        cue.stage.map(|verse| {
            let verse = verse?;
            self.lines
                .iter()
                .find(|(held, _)| *held == verse)
                .map(|(_, line)| line)
        })
    }
}

/// 这一帧要哪几句,都是行表里的下标。
#[derive(Debug, PartialEq)]
pub(crate) struct Cue {
    /// 离场的与上场的,`None` 是封面。
    pub stage: [Option<usize>; 2],
    /// 换场走了几秒。
    pub since: f32,
    /// 接下来那句。
    ahead: Option<usize>,
}

impl Cue {
    /// `still`:动效停着,当前句直接就位。
    pub(crate) fn read(
        verses: &[Verse],
        position_ms: i64,
        still: bool,
    ) -> Self {
        let now = script::stage(verses, position_ms);
        let next = script::stage(
            verses,
            position_ms.saturating_add(AHEAD_MS),
        );
        let since = if still { LANDED } else { now.since };
        Self {
            // 飞完了,从哪句来的就不相干了。
            stage: [
                now.from.filter(|_| since < FLIGHT),
                now.to,
            ],
            since,
            ahead: next.to,
        }
    }

    fn plays(&self, verse: usize) -> bool {
        self.stage.contains(&Some(verse))
    }

    /// 还没备好的。台上缺了就先备台上的,下一句留到台上不缺的那一帧:一帧里少备一句。
    fn missing(&self, held: &[usize]) -> Vec<usize> {
        let lacks = |verse: &usize| !held.contains(verse);
        let on_stage: Vec<usize> = self
            .stage
            .into_iter()
            .flatten()
            .filter(lacks)
            .collect();
        if on_stage.is_empty() {
            self.ahead.into_iter().filter(lacks).collect()
        } else {
            on_stage
        }
    }
}

#[cfg(test)]
mod tests;
