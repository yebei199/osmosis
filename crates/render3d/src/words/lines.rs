//! 台上的几句:排好版、分好落点、传上显卡,按句留着。至多三句:正离场的、正在唱的、
//! 下一句。下一句提前备好,换句那一帧不用等。

use slint::wgpu_29::wgpu;

use bevy::math::{Rect, Vec2};

use super::brush::Brush;
use super::casting::Caster;
use super::look::{Room, Sheet};
use super::script::{self, FLIGHT};
use super::type_setting::{TypeSpec, Typesetter};
use crate::canvas::Gpu;
use crate::seam::{Verse, WordsFrame};

/// 提前多久备下一句,毫秒。
const AHEAD_MS: i64 = 1_500;

/// 动效停着时当作早已到位。
const LANDED: f32 = 60.0;
/// 字背后那片挪开了封面边长的这么多,备好的落点就不合用了。
const DRIFT: f32 = 0.1;

/// 备好的一句。
pub(crate) struct Line {
    pub sheet: Sheet,
    /// 每颗粒子的落点,一颗一份实例数据。
    pub goals: wgpu::Buffer,
    pub mask: wgpu::TextureView,
    /// 落点是照封面的哪一片取的。
    clearing: f32,
}

/// 这一帧粒子从哪句去哪句,`None` 是封面;已经走了 `since` 秒。
pub(crate) struct Act<'a> {
    pub lines: [Option<&'a Line>; 2],
    pub since: f32,
}

pub(crate) struct Lines {
    typesetter: Typesetter,
    caster: Caster,
    verses: Vec<Verse>,
    spec: Option<TypeSpec>,
    shelf: Vec<(usize, Line)>,
}

impl Lines {
    pub(crate) fn new(fonts: &[&'static [u8]]) -> Self {
        Self {
            typesetter: Typesetter::with_fonts(fonts),
            caster: Caster::default(),
            verses: Vec::new(),
            spec: None,
            shelf: Vec::new(),
        }
    }

    /// 换了一份歌词。
    pub(crate) fn rehearse(&mut self, verses: &[Verse]) {
        self.verses = verses.to_vec();
        self.shelf.clear();
    }

    /// 备齐这一帧要的几句,交回此刻该怎么演。
    pub(crate) fn act(
        &mut self,
        gpu: &Gpu,
        room: &Room,
        frame: &WordsFrame<'_>,
    ) -> Act<'_> {
        let cue = Cue::read(&self.verses, frame);
        if let Some(spec) = room.spec() {
            self.prepare(gpu, room, spec, &cue);
        } else {
            self.shelf.clear();
        }
        Act {
            lines: cue.stage.map(|verse| self.held(verse)),
            since: cue.since,
        }
    }

    fn held(&self, verse: Option<usize>) -> Option<&Line> {
        let verse = verse?;
        self.shelf
            .iter()
            .find(|(held, _)| *held == verse)
            .map(|(_, line)| line)
    }

    fn prepare(
        &mut self,
        gpu: &Gpu,
        room: &Room,
        spec: TypeSpec,
        cue: &Cue,
    ) {
        if self.spec.replace(spec) != Some(spec) {
            self.shelf.clear();
        }
        self.tidy(room, cue);
        let held: Vec<usize> =
            self.shelf.iter().map(|(at, _)| *at).collect();
        for verse in cue.missing(&held) {
            let line = self.cast(gpu, room, spec, verse);
            self.shelf.push((verse, line));
        }
    }

    /// 只留用得上的。封面换了地方,没上台的重备;台上的照旧,半路换落点会跳。
    fn tidy(&mut self, room: &Room, cue: &Cue) {
        self.shelf.retain(|(verse, line)| {
            let waiting = cue.ahead == Some(*verse);
            cue.plays(*verse)
                || (waiting && line.fits(room))
        });
    }

    fn cast(
        &mut self,
        gpu: &Gpu,
        room: &Room,
        spec: TypeSpec,
        verse: usize,
    ) -> Line {
        let verse = &self.verses[verse];
        let setting = self.typesetter.set(
            &verse.text,
            verse.gloss.as_deref(),
            spec,
        );
        let mut sheet = Sheet {
            size: Vec2::new(
                setting.width as f32,
                setting.height as f32,
            ),
            first_line_y: setting.first_line_y,
            ink: Rect::default(),
            em: spec.size_px,
            dot: 0.0,
        };
        let clearing = room.clearing(&sheet);
        let cast = self.caster.cast(&setting, clearing);
        sheet.ink = cast.ink;
        sheet.dot = cast.dot;
        Line {
            sheet,
            goals: Brush::goals(gpu, &cast.goals),
            mask: gpu.upload_mipped(
                "words mask",
                (setting.width, setting.height),
                wgpu::TextureFormat::Rg8Unorm,
                &setting.mask,
            ),
            clearing: clearing.centre,
        }
    }
}

impl Line {
    fn fits(&self, room: &Room) -> bool {
        let now = room.clearing(&self.sheet).centre;
        (now - self.clearing).abs() <= DRIFT
    }
}

/// 这一帧要哪几句,都是行表里的下标。
#[derive(Debug, PartialEq)]
struct Cue {
    /// 离场的与上场的,`None` 是封面。
    stage: [Option<usize>; 2],
    since: f32,
    /// 接下来那句。
    ahead: Option<usize>,
}

impl Cue {
    fn read(
        verses: &[Verse],
        frame: &WordsFrame<'_>,
    ) -> Self {
        let now = script::stage(verses, frame.position_ms);
        let next = script::stage(
            verses,
            frame.position_ms.saturating_add(AHEAD_MS),
        );
        let since =
            if frame.still { LANDED } else { now.since };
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
