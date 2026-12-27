//! 整首歌的走位:哪句站哪儿。一句要躲开上一句,上一句又要躲开更前面的,所以从头排一遍记着;
//! 换了封面、窗口、歌词才重排。

use bevy::math::Vec2;

use super::camera::{Pose, singing};
use super::layers::Facts;
use super::lettering::guess;
use super::staging::{Block, Set, Spot};
use crate::lyric::script::{Section, Stay};
use crate::lyric::type_setting::TypeSpec;
use crate::seam::Verse;

/// 走位照着什么排的。
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Room {
    /// 第几轮封面。
    pub turn: u64,
    pub aspect: f32,
    /// 窗口多高,像素。
    pub tall: f32,
    pub span: [f32; 2],
    pub spec: TypeSpec,
}

#[derive(Default)]
pub(super) struct Blocking {
    sections: Vec<Section>,
    room: Option<Room>,
    /// 按开唱先后,每句(用估的大小)站在多高。
    heights: Vec<f32>,
}

impl Blocking {
    /// 换了一份歌词。
    pub(super) fn rehearse(
        &mut self,
        sections: Vec<Section>,
    ) {
        self.sections = sections;
        self.room = None;
    }

    pub(super) fn sections(&self) -> &[Section] {
        &self.sections
    }

    /// 照 `room` 排好。没变就不动。
    pub(super) fn arrange(
        &mut self,
        room: Room,
        facts: &Facts,
        verses: &[Verse],
    ) {
        if self.room.replace(room) == Some(room) {
            return;
        }
        let mut heights: Vec<f32> = Vec::new();
        for stay in stays(&self.sections) {
            let block = guess(
                &verses[stay.verse],
                room.spec,
                room.tall,
            );
            let set = self.set(&room, facts, stay);
            let before = heights.last().copied();
            heights.push(set.spot(block, before).at.y);
        }
        self.heights = heights;
    }

    /// 行表里第 `verse` 句的起止与站的地方。没排过、或不上台的是 `None`。
    pub(super) fn find(
        &self,
        verse: usize,
        block: Block,
        facts: &Facts,
    ) -> Option<(Stay, Spot)> {
        let room = self.room.as_ref()?;
        let (at, stay) = stays(&self.sections)
            .enumerate()
            .find(|(_, stay)| stay.verse == verse)?;
        let before = at
            .checked_sub(1)
            .and_then(|at| self.heights.get(at))
            .copied();
        let set = self.set(room, facts, stay);
        Some((*stay, set.spot(block, before)))
    }

    /// 唱到这句中间时的布景。那时镜头已经走进去了,界面把封面摆在哪不相干。
    fn set<'a>(
        &self,
        room: &Room,
        facts: &'a Facts,
        stay: &Stay,
    ) -> Set<'a> {
        let middle = (stay.from + stay.to) / 2.0;
        let mut walk = singing(&self.sections, middle);
        walk.inside = 1.0;
        Set {
            facts,
            pose: Pose::new(
                walk,
                room.aspect,
                (Vec2::ZERO, 1.0),
                facts.focus,
            ),
            aspect: room.aspect,
            span: room.span,
        }
    }
}

fn stays(
    sections: &[Section],
) -> impl Iterator<Item = &Stay> {
    sections.iter().flat_map(|section| &section.stays)
}

#[cfg(test)]
mod tests;
