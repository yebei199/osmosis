//! 备好的几句,按句留着。至多三句:正离场的、正在唱的、下一句。上一句一起飞就备下一句,
//! 早于它露面,换到它那一帧也不用等。

use super::script::{self, FLIGHT};
use super::type_setting::{Setting, TypeSpec, Typesetter};
use crate::seam::Verse;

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
    /// `make` 的第三个参数是这一句唱的次序(见 [`script::ordinal`])。
    pub(crate) fn prepare(
        &mut self,
        spec: Option<TypeSpec>,
        cue: &Cue,
        mut make: impl FnMut(&Setting, TypeSpec, usize) -> L,
    ) {
        if std::mem::replace(&mut self.spec, spec) != spec {
            self.lines.clear();
        }
        let Some(spec) = spec else { return };
        self.lines.retain(|(verse, _)| {
            cue.plays(*verse) || cue.ahead == Some(*verse)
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
            let nth = script::ordinal(&self.verses, at);
            self.lines
                .push((at, make(&setting, spec, nth)));
        }
    }

    /// 第 `verse` 行备好的那一份。
    pub(crate) fn line(&self, verse: usize) -> Option<&L> {
        self.lines
            .iter()
            .find(|(held, _)| *held == verse)
            .map(|(_, line)| line)
    }

    /// 离场的与上场的,没有、没备好是 `None`。
    pub(crate) fn on_stage(
        &self,
        cue: &Cue,
    ) -> [Option<&L>; 2] {
        cue.stage.map(|verse| self.line(verse?))
    }
}

/// 这一帧要哪几句,都是行表里的下标。
#[derive(Debug, PartialEq)]
pub(crate) struct Cue {
    /// 离场的与上场的,`None` 是封面。
    pub stage: [Option<usize>; 2],
    /// 换场走了几秒。
    pub since: f32,
    /// 挂出来的下一句与挂出来几成,见 [`script::hung`]。
    pub next: Option<(usize, f32)>,
    /// 下一个起飞的句子,先备着。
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
        let since = if still { LANDED } else { now.since };
        // 停着时只在换句那几下才画一帧,等不到开口前那一刻:从头就挂着。
        let next = if still {
            script::coming(verses, position_ms)
                .map(|verse| (verse, 1.0))
        } else {
            script::hung(verses, position_ms)
        };
        Self {
            // 飞完了,从哪句来的就不相干了。
            stage: [
                now.from.filter(|_| since < FLIGHT),
                now.to,
            ],
            since,
            next,
            ahead: script::coming(verses, position_ms),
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
