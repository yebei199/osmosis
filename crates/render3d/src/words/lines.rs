//! 台上的几句(见 [`crate::lyric::shelf`]):排好版的再分好落点、传上显卡。

use slint::wgpu_29::wgpu;

use bevy::math::{Rect, Vec2};

use super::brush::Brush;
use super::casting::Caster;
use super::look::{Room, Sheet};
use crate::canvas::Gpu;
use crate::lyric::shelf::{Cue, Shelf};
use crate::lyric::type_setting::{Setting, TypeSpec};
use crate::seam::{Verse, WordsFrame};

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
    shelf: Shelf<Line>,
    caster: Caster,
}

impl Lines {
    pub(crate) fn new(fonts: &[&'static [u8]]) -> Self {
        Self {
            shelf: Shelf::new(fonts),
            caster: Caster::default(),
        }
    }

    /// 换了一份歌词。
    pub(crate) fn rehearse(&mut self, verses: &[Verse]) {
        self.shelf.rehearse(verses);
    }

    /// 备齐这一帧要的几句,交回此刻该怎么演。
    pub(crate) fn act(
        &mut self,
        gpu: &Gpu,
        room: &Room,
        frame: &WordsFrame<'_>,
    ) -> Act<'_> {
        let Self { shelf, caster } = self;
        let cue = Cue::read(
            shelf.verses(),
            frame.position_ms,
            frame.still,
        );
        shelf.prepare(
            room.spec(),
            &cue,
            |line| line.fits(room),
            |setting, spec| {
                cast(caster, gpu, room, setting, spec)
            },
        );
        Act {
            lines: self.shelf.on_stage(&cue),
            since: cue.since,
        }
    }
}

fn cast(
    caster: &mut Caster,
    gpu: &Gpu,
    room: &Room,
    setting: &Setting,
    spec: TypeSpec,
) -> Line {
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
    let cast = caster.cast(setting, clearing);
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

impl Line {
    fn fits(&self, room: &Room) -> bool {
        let now = room.clearing(&self.sheet).centre;
        (now - self.clearing).abs() <= DRIFT
    }
}
