//! 台上的几句(见 [`crate::lyric::shelf`]):排好版的再分好落点、传上显卡。

use bevy::math::Vec2;
use slint::wgpu_29::wgpu;

use super::brush::Brush;
use super::casting::cast;
use super::look::Sheet;
use crate::canvas::Gpu;
use crate::lyric::shelf::{Cue, Shelf};
use crate::lyric::type_setting::{Setting, TypeSpec};
use crate::seam::{Verse, WordsFrame};

/// 备好的一句。
pub(crate) struct Line {
    pub sheet: Sheet,
    /// 游离粒子的落点,一颗一份实例数据。
    pub goals: wgpu::Buffer,
    pub mask: wgpu::TextureView,
}

/// 这一帧的台上。
pub(crate) struct Act<'a> {
    /// 离场的、当前的、挂着的下一句。
    pub lines: [Option<&'a Line>; 3],
    /// 换场走了几秒。
    pub since: f32,
    /// 下一句挂出来几成。
    pub shown: f32,
}

pub(crate) struct Lines {
    shelf: Shelf<Line>,
}

impl Lines {
    pub(crate) fn new(fonts: &[&'static [u8]]) -> Self {
        Self {
            shelf: Shelf::new(fonts),
        }
    }

    /// 换了一份歌词。
    pub(crate) fn rehearse(&mut self, verses: &[Verse]) {
        self.shelf.rehearse(verses);
    }

    pub(crate) fn verses(&self) -> &[Verse] {
        self.shelf.verses()
    }

    /// 备齐这一帧要的几句,交回此刻该怎么演。
    pub(crate) fn act(
        &mut self,
        gpu: &Gpu,
        spec: Option<TypeSpec>,
        frame: &WordsFrame<'_>,
    ) -> Act<'_> {
        let cue = Cue::read(
            self.shelf.verses(),
            frame.position_ms,
            frame.still,
        );
        self.shelf.prepare(
            spec,
            &cue,
            |setting, spec, nth| {
                line(gpu, setting, spec, nth)
            },
        );
        let [was, now] = self.shelf.on_stage(&cue);
        let next = cue
            .next
            .and_then(|(verse, _)| self.shelf.line(verse));
        Act {
            lines: [was, now, next],
            since: cue.since,
            shown: cue.next.map_or(0.0, |(_, shown)| shown),
        }
    }
}

fn line(
    gpu: &Gpu,
    setting: &Setting,
    spec: TypeSpec,
    nth: usize,
) -> Line {
    let cast = cast(setting, nth);
    Line {
        sheet: Sheet {
            size: Vec2::new(
                setting.width as f32,
                setting.height as f32,
            ),
            first_line_y: setting.first_line_y,
            ink: cast.ink,
            em: spec.size_px,
        },
        goals: Brush::goals(gpu, &cast.goals),
        mask: gpu.upload_mipped(
            "words mask",
            (setting.width, setting.height),
            wgpu::TextureFormat::Rg8Unorm,
            &setting.mask,
        ),
    }
}
